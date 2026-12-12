use std::collections::HashSet;
use std::path::PathBuf;

use cairn_core::{Confidence, NodeId, QuestionTemplate as T, Relation};
use cairn_graph::load::{Graph, load_graph_file, parse_graph};
use serde_json::{Value, json};

use super::*;

fn fixture(tree: &str) -> Graph {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/graphs")
        .join(tree)
        .join("0.9.128/graph.json");
    load_graph_file(&p).expect("fixture graph")
}

/// A small graph: a trait with two implementors, and calls of every confidence.
fn synthetic() -> Graph {
    let file = |f: &str| json!({"id": f.replace('.', "_"), "label": f, "source_file": f, "source_location": "L1"});
    let sym = |id: &str, f: &str| json!({"id": id, "label": id, "source_file": f, "source_location": "L3"});
    let nodes = vec![
        file("a.rs"),
        file("b.rs"),
        file("c.rs"),
        file("d.rs"),
        file("e.rs"),
        file("f.rs"),
        sym("target", "a.rs"),
        sym("c_ext", "a.rs"),
        sym("c_hi", "b.rs"),
        sym("c_lo", "b.rs"),
        sym("c_amb", "b.rs"),
        sym("other1", "c.rs"),
        sym("other2", "c.rs"),
        sym("other3", "c.rs"),
        sym("deep", "c.rs"),
        sym("trait_t", "a.rs"),
        sym("trait_u", "a.rs"),
        sym("trait_v", "a.rs"),
        sym("trait_w", "a.rs"),
        sym("trait_x", "a.rs"),
        sym("imp", "b.rs"),
        sym("imp2", "b.rs"),
        sym("imp3", "b.rs"),
    ];
    let e = |s: &str, t: &str, rel: &str, conf: &str, score: Option<f64>| {
        let mut v = json!({"source": s, "target": t, "relation": rel, "confidence": conf,
                           "source_file": "x.rs", "source_location": "L9"});
        if let Some(sc) = score {
            v["confidence_score"] = json!(sc);
        }
        v
    };
    let links = vec![
        e("a_rs", "target", "contains", "EXTRACTED", Some(1.0)),
        e("target", "target", "calls", "EXTRACTED", Some(1.0)),
        e("c_ext", "target", "calls", "EXTRACTED", Some(1.0)),
        e("c_hi", "target", "calls", "INFERRED", Some(0.85)),
        e("c_lo", "target", "calls", "INFERRED", Some(0.5)),
        e("c_amb", "target", "calls", "AMBIGUOUS", Some(0.2)),
        e("deep", "c_ext", "calls", "EXTRACTED", Some(1.0)),
        e("other1", "other2", "calls", "EXTRACTED", Some(1.0)),
        e("other3", "other2", "calls", "EXTRACTED", Some(1.0)),
        e("imp", "trait_t", "implements", "EXTRACTED", Some(1.0)),
        e("imp", "trait_u", "implements", "INFERRED", Some(0.9)),
        e("trait_t", "trait_w", "implements", "EXTRACTED", Some(1.0)),
        e("imp2", "trait_v", "implements", "EXTRACTED", Some(1.0)),
        e("imp3", "trait_x", "implements", "EXTRACTED", Some(1.0)),
        e("b_rs", "target", "contains", "AMBIGUOUS", Some(0.2)),
        e("c_rs", "target", "contains", "INFERRED", Some(0.9)),
        e("other1", "target", "references", "EXTRACTED", Some(1.0)),
    ];
    let mut nodes: Vec<Value> = nodes;
    nodes.iter_mut().for_each(|n| {
        n["file_type"] = json!("code");
    });
    let g = json!({"graph": {"schema_version": 1}, "nodes": nodes, "links": links});
    parse_graph(g.to_string().as_bytes()).unwrap()
}

fn id(s: &str) -> NodeId {
    s.into()
}

fn set(v: &[NodeId]) -> HashSet<String> {
    v.iter().map(|n| n.to_string()).collect()
}

#[test]
fn who_calls_uses_extracted_and_confident_inferred_only() {
    let g = synthetic();
    let gen_ = Generator::new(&g, None, Options::default());
    let c = gen_.generate(&id("target"), T::WhoCalls, 1).unwrap();
    // c_ext (extracted) and c_hi (0.85); not c_lo (0.5), c_amb (ambiguous), self.
    assert_eq!(set(&c.expected), set(&[id("c_ext"), id("c_hi")]));
    assert!(
        c.edges
            .iter()
            .all(|e| e.confidence != Confidence::Ambiguous)
    );
    assert!(
        c.edges
            .iter()
            .all(|e| e.confidence == Confidence::Extracted || e.score >= Some(0.8))
    );
    // Distractors are never callers at any confidence.
    for n in &c.choices {
        if !c.expected.contains(n) {
            assert!(!["c_lo", "c_amb", "c_ext", "c_hi", "target"].contains(&n.as_str()));
        }
    }
    assert_eq!(
        weakest_confidence(&c.edges),
        Some((Confidence::Inferred, Some(0.85)))
    );
}

#[test]
fn threshold_is_configurable() {
    let g = synthetic();
    let opts = Options {
        min_inferred_score: 0.95,
        ..Options::default()
    };
    let c = Generator::new(&g, None, opts)
        .generate(&id("target"), T::WhoCalls, 1)
        .unwrap();
    assert_eq!(set(&c.expected), set(&[id("c_ext")]));
    assert_eq!(
        weakest_confidence(&c.edges).unwrap().0,
        Confidence::Extracted
    );
}

#[test]
fn affected_follows_callers_to_depth() {
    let g = synthetic();
    let c = Generator::new(&g, None, Options::default())
        .generate(&id("target"), T::AffectedByChange, 3)
        .unwrap();
    assert_eq!(
        set(&c.expected),
        set(&[id("c_ext"), id("c_hi"), id("deep")])
    );
    // A caller of the target at any confidence is never a distractor.
    assert!(!c.choices.contains(&id("c_amb")) && !c.choices.contains(&id("c_lo")));
}

#[test]
fn affected_falls_back_to_shallower_depth_when_too_large() {
    let g = synthetic();
    let opts = Options {
        max_expected: 2,
        ..Options::default()
    };
    let c = Generator::new(&g, None, opts)
        .generate(&id("target"), T::AffectedByChange, 3)
        .unwrap();
    assert_eq!(set(&c.expected), set(&[id("c_ext"), id("c_hi")]));
}

#[test]
fn implements_ignores_inferred_edges() {
    let g = synthetic();
    let c = Generator::new(&g, None, Options::default())
        .generate(&id("imp"), T::Implements, 1)
        .unwrap();
    assert_eq!(set(&c.expected), set(&[id("trait_t")]));
    assert!(!c.choices.contains(&id("trait_u")));
    // A supertype of the answer is related too, so it is never a wrong choice.
    for seed in 0..50 {
        let c = Generator::new(&g, None, Options::default())
            .generate(&id("imp"), T::Implements, seed)
            .unwrap();
        assert!(!c.choices.contains(&id("trait_w")) && !c.choices.contains(&id("trait_u")));
    }
}

#[test]
fn a_node_related_in_any_way_is_never_a_wrong_choice() {
    let g = synthetic();
    let gen_ = Generator::new(&g, None, Options::default());
    for seed in 0..50 {
        for t in [T::WhoCalls, T::AffectedByChange] {
            let c = gen_.generate(&id("target"), t, seed).unwrap();
            assert!(!c.choices.contains(&id("other1")), "references target");
        }
        // A weak or ambiguous `contains` still says the file may define it.
        let c = gen_.generate(&id("target"), T::DefinedIn, seed).unwrap();
        assert!(!c.choices.contains(&id("b_rs")) && !c.choices.contains(&id("c_rs")));
    }
}

#[test]
fn choices_have_distinct_labels() {
    let g = fixture("py-inventory");
    let gen_ = Generator::new(&g, None, Options::default());
    for n in g.nodes() {
        for t in TEMPLATES {
            if let Some(c) = gen_.generate(&n.id, t, 7) {
                let label = |i: &NodeId| g.node(i).unwrap().label.clone();
                let mut seen: HashSet<String> =
                    c.expected.iter().chain([&c.subject]).map(label).collect();
                for w in c.choices.iter().filter(|n| !c.expected.contains(n)) {
                    assert!(seen.insert(label(w)), "{t:?} {} {w}", n.id);
                }
            }
        }
    }
}

#[test]
fn too_few_distractors_gives_no_question() {
    let g = synthetic();
    let opts = Options {
        distractors: 0,
        ..Options::default()
    };
    assert!(
        Generator::new(&g, None, opts)
            .generate(&id("target"), T::DefinedIn, 1)
            .is_none()
    );
    // Three eligible files besides the answer and its related ones: asked.
    let opts = Options {
        distractors: 3,
        ..Options::default()
    };
    assert!(
        Generator::new(&g, None, opts)
            .generate(&id("target"), T::DefinedIn, 1)
            .is_some()
    );
}

#[test]
fn defined_in_names_the_file() {
    let g = synthetic();
    let c = Generator::new(&g, None, Options::default())
        .generate(&id("target"), T::DefinedIn, 1)
        .unwrap();
    assert_eq!(c.expected, vec![id("a_rs")]);
    assert!(c.choices.iter().all(|n| n.as_str().ends_with("_rs")));
    assert_eq!(c.choices.len(), 4);
}

#[test]
fn no_question_without_an_answer_or_distractors() {
    let g = synthetic();
    let gen_ = Generator::new(&g, None, Options::default());
    assert!(gen_.generate(&id("other1"), T::WhoCalls, 1).is_none());
    assert!(gen_.generate(&id("missing"), T::WhoCalls, 1).is_none());
    assert!(gen_.generate(&id("a_rs"), T::DefinedIn, 1).is_none());
}

#[test]
fn deterministic_for_a_seed_and_varies_with_it() {
    let g = synthetic();
    let gen_ = Generator::new(&g, None, Options::default());
    let a = gen_.generate(&id("target"), T::DefinedIn, 7).unwrap();
    let b = gen_.generate(&id("target"), T::DefinedIn, 7).unwrap();
    assert_eq!(a, b);
    let orders: HashSet<Vec<NodeId>> = (0..20)
        .map(|s| {
            gen_.generate(&id("target"), T::DefinedIn, s)
                .unwrap()
                .choices
        })
        .collect();
    assert!(orders.len() > 1);
    // Rebuilding the generator gives the same question too.
    let g2 = synthetic();
    let again = Generator::new(&g2, None, Options::default())
        .generate(&id("target"), T::DefinedIn, 7)
        .unwrap();
    assert_eq!(a, again);
}

#[test]
fn grader_accepts_expected_and_rejects_distractors() {
    let g = synthetic();
    let c = Generator::new(&g, None, Options::default())
        .generate(&id("target"), T::WhoCalls, 1)
        .unwrap();
    let mut right = c.expected.clone();
    right.reverse();
    right.push(right[0].clone());
    let v = grade(&c, &right);
    assert!(v.correct && v.missed.is_empty() && v.wrong.is_empty());
    assert_eq!(v.edges, c.edges);
    assert_eq!(v.confidence, Some((Confidence::Inferred, Some(0.85))));

    let distractor = c.choices.iter().find(|n| !c.expected.contains(n)).unwrap();
    let v = grade(&c, std::slice::from_ref(distractor));
    assert!(!v.correct);
    assert_eq!(v.wrong, vec![distractor.clone()]);
    assert_eq!(v.missed.len(), c.expected.len());

    // Right set plus one wrong choice is wrong; a strict subset is wrong.
    let mut plus = c.expected.clone();
    plus.push(distractor.clone());
    assert!(!grade(&c, &plus).correct);
    assert!(!grade(&c, &c.expected[..1]).correct);
    assert!(!grade(&c, &[]).correct);
}

/// Every generated question on a real graph has one answer set the grader
/// accepts, distractors it rejects, and no `AMBIGUOUS` or weak edge.
fn check_all(g: &Graph, min: f64) -> usize {
    let tree = crate::hierarchy::Hierarchy::build(g, None);
    let areas = Areas::build(g, &tree);
    check_all_in(g, &areas, Options::default(), min)
}

/// [`check_all`] with these areas and options. An edge between two
/// repositories of a system is checked to be at most `INFERRED`, a `calls`
/// edge at `min` or more, and there only while the options allow it.
fn check_all_in(g: &Graph, areas: &Areas, opts: Options, min: f64) -> usize {
    let across = opts.across_repositories;
    let gen_ = Generator::new(g, Some(areas), opts);
    let mut made = 0;
    for n in g.nodes() {
        for t in TEMPLATES {
            let Some(c) = gen_.generate(&n.id, t, 42) else {
                continue;
            };
            made += 1;
            assert!(grade(&c, &c.expected).correct);
            let ex: HashSet<_> = c.expected.iter().collect();
            assert_eq!(ex.len(), c.expected.len());
            let wrong: Vec<_> = c.choices.iter().filter(|n| !ex.contains(n)).collect();
            assert!(!wrong.is_empty());
            for w in wrong {
                assert!(!grade(&c, std::slice::from_ref(w)).correct);
                assert!(!c.expected.contains(w));
            }
            // Independent of `expected`: no wrong choice is joined to the
            // subject by any edge, at any confidence.
            let wrong_ids: HashSet<_> = c
                .choices
                .iter()
                .filter(|n| !c.expected.contains(n))
                .collect();
            for e in g.edges() {
                if e.source == c.subject {
                    assert!(!wrong_ids.contains(&e.target), "{t:?} {e:?}");
                }
                if e.target == c.subject {
                    assert!(!wrong_ids.contains(&e.source), "{t:?} {e:?}");
                }
            }
            let uniq: HashSet<_> = c.choices.iter().collect();
            assert_eq!(uniq.len(), c.choices.len());
            for e in &c.edges {
                assert_ne!(e.confidence, Confidence::Ambiguous);
                assert!(!e.relation.is_undirected(), "{e:?}");
                let crosses = matches!(
                    (g.repo_of(&e.source), g.repo_of(&e.target)),
                    (Some(a), Some(b)) if a != b
                );
                if crosses {
                    assert!(across, "{t:?} {e:?}");
                    assert_eq!(e.confidence, Confidence::Inferred, "{e:?}");
                }
                if e.confidence == Confidence::Inferred {
                    assert!(matches!(t, T::WhoCalls | T::AffectedByChange));
                    assert_eq!(e.relation.as_str(), Relation::CALLS);
                    assert!(e.score.unwrap() >= min);
                }
            }
            assert_eq!(c, gen_.generate(&n.id, t, 42).unwrap());
        }
    }
    made
}

#[test]
fn fixture_graphs_give_sound_questions() {
    let rust = check_all(&fixture("rust-notes"), 0.8);
    assert!(rust > 0);
    for tree in ["py-inventory", "ts-shapes"] {
        check_all(&fixture(tree), 0.8);
    }
    // On the real graph the calls are INFERRED at 0.85: usable, and shown.
    let g = fixture("rust-notes");
    let c = Generator::new(&g, None, Options::default())
        .generate(&id("src_validate_check_title"), T::WhoCalls, 1)
        .expect("three callers");
    assert_eq!(c.expected.len(), 3);
    assert_eq!(
        weakest_confidence(&c.edges),
        Some((Confidence::Inferred, Some(0.85)))
    );
}

#[test]
fn generate_any_picks_a_template_that_works() {
    let g = synthetic();
    let gen_ = Generator::new(&g, None, Options::default());
    for seed in 0..4 {
        assert!(gen_.generate_any(&id("target"), seed).is_some());
    }
}

#[test]
fn distractors_prefer_the_subjects_area() {
    use crate::hierarchy::Hierarchy;
    let g = fixture("rust-notes");
    let tree = Hierarchy::build(&g, None);
    let areas = Areas::build(&g, &tree);
    let gen_ = Generator::new(&g, Some(&areas), Options::default());
    let subject = id("src_validate_check_title");
    let c = gen_.generate(&subject, T::WhoCalls, 5).unwrap();
    let home = areas.area_of(&subject).map(|a| a.id.clone());
    let same = c
        .choices
        .iter()
        .filter(|n| !c.expected.contains(n))
        .filter(|n| areas.area_of(n).map(|a| a.id.clone()) == home)
        .count();
    let callers: HashSet<_> = g
        .edges()
        .filter(|e| e.target == subject && e.relation.as_str() == Relation::CALLS)
        .map(|e| e.source.clone())
        .collect();
    let in_calls: HashSet<_> = g
        .edges()
        .filter(|e| e.relation.as_str() == Relation::CALLS)
        .flat_map(|e| [e.source.clone(), e.target.clone()])
        .collect();
    let pool = g
        .nodes()
        .filter(|n| in_calls.contains(&n.id) && !callers.contains(&n.id) && n.id != subject)
        .filter(|n| areas.area_of(&n.id).map(|a| a.id.clone()) == home)
        .count();
    // The in-area candidates fill the choices before any other area does.
    assert_eq!(same, pool.min(3));
}

/// A system loaded as the server loads one.
fn system_notes() -> crate::generators::system_tests::SystemFixture {
    use crate::generators::system_tests::{NOTES, SystemFixture};
    SystemFixture::notes(&NOTES)
}

#[test]
fn fixture_systems_give_sound_questions() {
    use crate::generators::system_tests::SystemFixture;
    for s in [system_notes(), SystemFixture::shapes()] {
        for across in [true, false] {
            let opts = Options {
                across_repositories: across,
                ..Options::default()
            };
            assert!(check_all_in(&s.graph, &s.areas, opts, 0.8) > 0);
        }
    }
}

#[test]
fn a_caller_in_another_repository_is_asked_about_with_its_confidence() {
    let s = system_notes();
    let subject = id("core::src_lib_create_note");
    let run_app = id("cli::src_main_run_app");
    let c = Generator::new(&s.graph, Some(&s.areas), Options::default())
        .generate(&subject, T::WhoCalls, 1)
        .expect("three callers");
    assert!(c.expected.contains(&run_app), "{:?}", c.expected);
    let edge = c.edges.iter().find(|e| e.source == run_app).unwrap();
    assert_eq!(edge.confidence, Confidence::Inferred);
    assert_eq!(edge.score, Some(0.8));
    // The weakest edge is the one between repositories: shown with it.
    assert_eq!(
        weakest_confidence(&c.edges),
        Some((Confidence::Inferred, Some(0.8)))
    );
    assert_eq!(
        grade(&c, &c.expected).confidence,
        Some((Confidence::Inferred, Some(0.8)))
    );

    // The setting off: the caller in `cli` is no answer, and no wrong
    // choice either.
    let off = Options {
        across_repositories: false,
        ..Options::default()
    };
    let c = Generator::new(&s.graph, Some(&s.areas), off)
        .generate(&subject, T::WhoCalls, 1)
        .expect("the callers in core");
    assert!(!c.choices.contains(&run_app), "{:?}", c.choices);
    assert!(
        c.expected
            .iter()
            .all(|n| s.graph.repo_of(n) == Some("core"))
    );
    assert!(
        c.edges
            .iter()
            .all(|e| s.graph.repo_of(&e.source) == Some("core"))
    );
}

/// Two repositories, `a` calling into `b` over edges written as `EXTRACTED`
/// and scored `score`, and a `same_type_as` edge between their types.
fn crossing(score: f64) -> Graph {
    use crate::hierarchy::testing::{GraphJson, SystemJson};
    let mut a = GraphJson::new();
    let fa = a.file("src/main.rs", Some(0));
    for f in ["caller", "x1", "x2", "x3"] {
        let n = a.sym(
            &format!("src_main_{f}"),
            &format!("{f}()"),
            "src/main.rs",
            2,
            Some(0),
        );
        a.edge(&fa, &n, "contains", "EXTRACTED");
    }
    a.edge("src_main_x1", "src_main_x2", "calls", "EXTRACTED");
    a.edge("src_main_x3", "src_main_x2", "calls", "EXTRACTED");
    let mut b = GraphJson::new();
    let fb = b.file("src/lib.rs", Some(0));
    for f in ["target", "y1", "y2"] {
        let n = b.sym(
            &format!("src_lib_{f}"),
            &format!("{f}()"),
            "src/lib.rs",
            2,
            Some(0),
        );
        b.edge(&fb, &n, "contains", "EXTRACTED");
    }
    b.edge("src_lib_y1", "src_lib_y2", "calls", "EXTRACTED");
    let mut sys = SystemJson::new(vec![("a", a), ("b", b)]);
    sys.edge(
        "a::src_main_caller",
        "b::src_lib_target",
        "calls",
        "EXTRACTED",
    );
    sys.edge(
        "a::src_main_x1",
        "b::src_lib_target",
        "same_type_as",
        "INFERRED",
    );
    for l in &mut sys.links {
        if l["relation"] == "calls" {
            l["confidence_score"] = json!(score);
        }
    }
    let dir = tempfile::tempdir().unwrap();
    sys.graph_in(dir.path())
}

#[test]
fn an_edge_between_repositories_is_never_taken_as_extracted() {
    let strong = crossing(1.0);
    let gen_ = Generator::new(&strong, None, Options::default());
    let c = gen_
        .generate(&id("b::src_lib_target"), T::WhoCalls, 1)
        .expect("one caller");
    assert_eq!(c.expected, [id("a::src_main_caller")]);
    // Written `EXTRACTED`, shown as what it is: inferred.
    assert_eq!(
        weakest_confidence(&c.edges),
        Some((Confidence::Inferred, Some(1.0)))
    );
    // `same_type_as` backs nothing, and the type it joins is no wrong choice.
    assert!(
        !c.choices.contains(&id("a::src_main_x1")),
        "{:?}",
        c.choices
    );
    assert!(
        c.edges
            .iter()
            .all(|e| e.relation.as_str() == Relation::CALLS)
    );

    // Below the threshold it backs no question, whatever it says.
    let weak = crossing(0.5);
    let gen_ = Generator::new(&weak, None, Options::default());
    assert!(
        gen_.generate(&id("b::src_lib_target"), T::WhoCalls, 1)
            .is_none()
    );
    assert!(
        gen_.generate(&id("b::src_lib_target"), T::AffectedByChange, 1)
            .is_none()
    );
}
