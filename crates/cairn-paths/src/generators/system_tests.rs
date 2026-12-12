//! Paths of a system: the system's Orientation, each repository's own paths,
//! ids that survive another member joining or the list being reordered,
//! Follow a request across repositories, and the property tests of every
//! path on the fixture systems (`fixtures/graphs/system-notes`, where `cli`
//! depends on `core`, and `system-shapes`, where `app` calls into `lib`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::{Confidence, Edge, HierarchyId, Node, NodeId, PathKind, Relation, SlotKind};
use cairn_graph::load::{Graph, SourceRoots, SystemMember, load_system_graph};
use serde_json::{Value, json};

use super::follow_request::SideReason;
use super::*;
use crate::areas::Areas;
use crate::hierarchy::Hierarchy;
use crate::hierarchy::testing::Rng;

pub(crate) fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// A system loaded as the server will load it: the merged graph, the imports
/// and package dependencies between repositories resolved, enriched, and the
/// calls graphify misses inferred.
pub(crate) struct SystemFixture {
    pub(crate) graph: Graph,
    pub(crate) tree: Hierarchy,
    pub(crate) areas: Areas,
    pub(crate) enriched: HashMap<NodeId, Node>,
    pub(crate) roots: SourceRoots,
    _tmp: tempfile::TempDir,
}

/// One member: its declared name, its graphify output under
/// `fixtures/graphs/`, and its checkout under `fixtures/repos/`.
pub(crate) type Member<'a> = (&'a str, &'a str, &'a str);

/// The members of `system-notes`, `core` first.
pub(crate) const NOTES: [Member<'static>; 2] = [
    (
        "core",
        "system-notes/0.9.128/core",
        "system-notes/notes-core",
    ),
    ("cli", "system-notes/0.9.128/cli", "system-notes/notes-cli"),
];

/// The members of `system-shapes`.
pub(crate) const SHAPES: [Member<'static>; 2] = [
    (
        "app",
        "system-shapes/0.9.128/app",
        "system-shapes/shapes-app",
    ),
    (
        "lib",
        "system-shapes/0.9.128/lib",
        "system-shapes/shapes-lib",
    ),
];

impl SystemFixture {
    /// The fixture system `merged` (a merged graph under `fixtures/graphs/`)
    /// with `members` listed in the order given. `doc` may change the merged
    /// graph before it is loaded and `inferred` the calls Cairn infers
    /// before they are added.
    pub(crate) fn load(
        merged: &str,
        members: &[Member<'_>],
        doc: impl FnOnce(&mut Value),
        inferred: impl FnOnce(&mut Vec<Edge>),
    ) -> Self {
        let mut value: Value =
            serde_json::from_slice(&fs::read(fixtures().join("graphs").join(merged)).unwrap())
                .unwrap();
        doc(&mut value);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("merged-graph.json");
        fs::write(&path, value.to_string()).unwrap();
        let list: Vec<SystemMember> = members
            .iter()
            .map(|(name, out, _)| SystemMember {
                name: (*name).to_owned(),
                out_dir: fixtures().join("graphs").join(out),
            })
            .collect();
        let mut graph = load_system_graph(&path, &list).unwrap();
        let roots = SourceRoots::system(
            members
                .iter()
                .map(|(name, _, repo)| (*name, fixtures().join("repos").join(repo))),
        );
        graph.resolve_crate_imports(&roots);
        let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
        cairn_enrich::enrich(&roots, &mut nodes);
        let mut calls = cairn_enrich::calls::infer(&roots, &nodes, graph.edges());
        inferred(&mut calls);
        graph.add_inferred_edges(calls);
        let tree = Hierarchy::build_system(&graph, "notes", Some(&roots));
        let areas = Areas::build(&graph, &tree);
        let enriched = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
        Self {
            graph,
            tree,
            areas,
            enriched,
            roots,
            _tmp: tmp,
        }
    }

    /// `system-notes` with its members in the order given, as is.
    pub(crate) fn notes(members: &[Member<'_>]) -> Self {
        Self::load(
            "system-notes/0.9.128/merged-graph.json",
            members,
            |_| {},
            |_| {},
        )
    }

    /// `system-shapes`, as is.
    pub(crate) fn shapes() -> Self {
        Self::load(
            "system-shapes/0.9.128/merged-graph.json",
            &SHAPES,
            |_| {},
            |_| {},
        )
    }

    pub(crate) fn curriculum(&self) -> Curriculum<'_> {
        Curriculum::new(&self.graph, &self.tree, &self.areas)
    }

    /// The paths with the enriched nodes and the lines of each file.
    pub(crate) fn paths(&self) -> Vec<GeneratedPath> {
        let lookup = |id: &NodeId| self.enriched.get(id);
        self.curriculum()
            .with_nodes(&lookup)
            .with_repo(&self.roots)
            .paths()
    }

    fn repo(&self, name: &str) -> HierarchyId {
        self.tree
            .repos()
            .into_iter()
            .find(|r| r.label == name)
            .unwrap()
            .id
            .clone()
    }
}

fn nid(s: &str) -> NodeId {
    NodeId::new(s)
}

fn ids(paths: &[GeneratedPath]) -> Vec<&str> {
    paths.iter().map(|g| g.path.id.as_str()).collect()
}

/// The repository whose paths `g` is, by the ` (<name>)` its title ends with.
fn named_after<'a>(g: &GeneratedPath, names: &[&'a str]) -> Option<&'a str> {
    names
        .iter()
        .copied()
        .find(|n| g.path.title.ends_with(&format!(" ({n})")))
}

#[test]
fn a_system_starts_with_its_repositories_in_dependency_order() {
    let s = SystemFixture::notes(&NOTES);
    let c = s.curriculum();
    // `cli` declares and uses `core`: `core` is read first, on a layer below.
    let order = c.repo_order();
    let core = s.repo("core");
    let cli = s.repo("cli");
    assert_eq!(
        order.entries().iter().map(|e| &e.id).collect::<Vec<_>>(),
        [&core, &cli]
    );
    assert_eq!(order.depends_on(&cli), [&core]);
    assert!(order.get(&core).unwrap().layer < order.get(&cli).unwrap().layer);

    let paths = s.paths();
    let first = &paths[0];
    assert_eq!(first.path.id.as_str(), ORIENTATION_ID);
    assert_eq!(first.path.kind, PathKind::Orientation);
    let lookup = |id: &NodeId| s.enriched.get(id);
    let rich = s.curriculum().with_nodes(&lookup).with_repo(&s.roots);
    assert_eq!(first.path, rich.orientation().path);
    let steps: Vec<&str> = first.path.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(steps, ["orientation/repo:core", "orientation/repo:cli"]);
    assert_eq!(first.path.steps[0].title, "The core repository");
    assert_eq!(first.path.steps[1].title, "The cli repository");
    for st in &first.path.steps {
        assert_eq!(st.slot.kind, SlotKind::Step);
        assert_eq!(st.slot.id, st.id.as_str());
        let repo = if st.title.contains("core") {
            "core"
        } else {
            "cli"
        };
        for n in &st.focus {
            assert_eq!(s.graph.repo_of(n), Some(repo), "{n}");
        }
        assert!(st.source.is_some());
    }
    let total: u32 = first.path.steps.iter().map(|s| s.minutes).sum();
    assert_eq!(total, ORIENTATION_MINUTES);
    assert!(
        first.why[0].contains("builds on no other repository"),
        "{}",
        first.why[0]
    );
    assert!(
        first.why[1].contains("builds on core, shown before it"),
        "{}",
        first.why[1]
    );

    // Then each repository's own paths, `core`'s before `cli`'s, each named
    // after its repository in its id and its title.
    let names = ["core", "cli"];
    let owners: Vec<&str> = paths[1..]
        .iter()
        .map(|g| named_after(g, &names).unwrap_or_else(|| panic!("{}", g.path.id)))
        .collect();
    let split = owners.iter().position(|o| *o == "cli").unwrap();
    assert!(owners[..split].iter().all(|o| *o == "core"), "{owners:?}");
    assert!(owners[split..].iter().all(|o| *o == "cli"), "{owners:?}");
    for (g, owner) in paths[1..].iter().zip(&owners) {
        let prefix = format!("{owner}/");
        assert!(g.path.id.as_str().starts_with(&prefix), "{}", g.path.id);
        for st in &g.path.steps {
            assert!(st.id.as_str().starts_with(&prefix), "{}", st.id);
        }
    }
    for owner in names {
        let own: Vec<&GeneratedPath> = paths[1..]
            .iter()
            .filter(|g| named_after(g, &names) == Some(owner))
            .collect();
        assert_eq!(own[0].path.id.as_str(), format!("{owner}/orientation"));
        assert_eq!(own[0].path.title, format!("Orientation ({owner})"));
        assert_eq!(
            own[1].path.id.as_str(),
            format!("{owner}/core-abstractions")
        );
        // The repository's Orientation tours its own areas, all of them.
        let mine: HashSet<String> = s
            .areas
            .in_repo(&s.repo(owner))
            .map(|a| a.id.to_string())
            .collect();
        let toured: HashSet<String> = own[0]
            .path
            .steps
            .iter()
            .map(|st| st.slot.id.clone())
            .collect();
        assert_eq!(toured, mine, "{owner}");
        // Its Core abstractions are its own symbols.
        for st in &own[1].path.steps {
            assert_eq!(s.graph.repo_of(&st.focus[0]), Some(owner), "{}", st.id);
        }
        // `repo_paths` gives the same.
        let alone: Vec<GeneratedPath> = c.repo_paths(&s.repo(owner));
        let lookup_free: Vec<&str> = alone.iter().map(|g| g.path.id.as_str()).collect();
        assert!(
            lookup_free
                .iter()
                .all(|i| i.starts_with(&format!("{owner}/")))
        );
    }
    // `cli` has the program: its Follow a request; `core`'s starts at its
    // library API.
    assert!(ids(&paths).contains(&"cli/follow-request"));
    // An unknown repository has no paths.
    assert!(c.repo_paths(&HierarchyId::new("repo:nowhere")).is_empty());
    assert!(c.repo_paths(&s.tree.root().id).is_empty());
}

#[test]
fn an_area_that_builds_on_another_repository_names_it() {
    let s = SystemFixture::notes(&NOTES);
    let paths = s.paths();
    let cli = paths
        .iter()
        .find(|g| g.path.id.as_str() == "cli/orientation")
        .unwrap();
    // `cli/src/main.rs` uses `core`'s store and `create_note`.
    let main = cli
        .path
        .steps
        .iter()
        .position(|st| st.slot.id == "area:file:cli/src/main.rs")
        .unwrap();
    let line = &cli.why[main];
    assert!(
        line.contains("outside this repository it builds on core"),
        "{line}"
    );
    // Only `cli`'s own areas are named as shown before it.
    for a in s.areas.in_repo(&s.repo("core")) {
        if !s.areas.in_repo(&s.repo("cli")).any(|b| b.name == a.name) {
            assert!(!line.contains(&format!("\"{}\"", a.name)), "{line}");
        }
    }
}

#[test]
fn ids_are_unique_and_do_not_depend_on_the_list_or_the_input_order() {
    let base = SystemFixture::notes(&NOTES);
    let paths = base.paths();
    let mut path_ids = HashSet::new();
    let mut step_ids = HashSet::new();
    for g in &paths {
        assert!(path_ids.insert(g.path.id.clone()), "{}", g.path.id);
        for st in &g.path.steps {
            assert!(step_ids.insert(st.id.clone()), "{}", st.id);
        }
    }
    // The members listed the other way, and every node and edge of the
    // merged graph in another order: the same paths.
    let reversed = [NOTES[1], NOTES[0]];
    for seed in [1, 7, 42] {
        let shuffled = SystemFixture::load(
            "system-notes/0.9.128/merged-graph.json",
            &reversed,
            |doc| {
                let mut rng = Rng(seed);
                for key in ["nodes", "links"] {
                    rng.shuffle(doc[key].as_array_mut().unwrap());
                }
            },
            |_| {},
        );
        assert_eq!(shuffled.paths(), paths, "seed {seed}");
    }
}

/// `doc` with the graph of `fixtures/graphs/rust-notes` added as the member
/// `extra`, as `graphify merge-graphs` would add it: ids `extra::<id>`, a
/// `repo` and a `local_id` on each node; external names kept and shared.
fn with_extra(doc: &mut Value) {
    let g: Value = serde_json::from_slice(
        &fs::read(fixtures().join("graphs/rust-notes/0.9.128/graph.json")).unwrap(),
    )
    .unwrap();
    let external: HashSet<String> = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["external"] == true)
        .map(|n| n["id"].as_str().unwrap().to_owned())
        .collect();
    let have: HashSet<String> = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap().to_owned())
        .collect();
    let merged = |id: &str| {
        if external.contains(id) {
            id.to_owned()
        } else {
            format!("extra::{id}")
        }
    };
    for n in g["nodes"].as_array().unwrap() {
        let mut n = n.clone();
        let id = n["id"].as_str().unwrap().to_owned();
        if external.contains(&id) {
            if have.contains(&id) {
                continue;
            }
        } else {
            n["id"] = json!(merged(&id));
            n["repo"] = json!("extra");
            n["local_id"] = json!(id);
        }
        doc["nodes"].as_array_mut().unwrap().push(n);
    }
    for l in g["links"].as_array().unwrap() {
        let mut l = l.clone();
        for end in ["source", "target", "_src", "_tgt"] {
            if let Some(id) = l[end].as_str().map(str::to_owned) {
                l[end] = json!(merged(&id));
            }
        }
        doc["links"].as_array_mut().unwrap().push(l);
    }
}

#[test]
fn another_member_changes_no_id_of_the_others() {
    let base = SystemFixture::notes(&NOTES);
    let before = base.paths();
    let three = [
        NOTES[0],
        ("extra", "rust-notes/0.9.128", "rust-notes"),
        NOTES[1],
    ];
    let bigger = SystemFixture::load(
        "system-notes/0.9.128/merged-graph.json",
        &three,
        with_extra,
        |_| {},
    );
    assert_eq!(bigger.tree.repos().len(), 3);
    let after = bigger.paths();
    // The new member's paths are its own.
    assert!(
        after
            .iter()
            .any(|g| g.path.id.as_str() == "extra/orientation")
    );
    // Every path of `core` and `cli` is the same, ids and all, and the
    // system's Orientation has the same steps for them.
    for g in &before[1..] {
        let same = after
            .iter()
            .find(|h| h.path.id == g.path.id)
            .unwrap_or_else(|| panic!("{} is gone", g.path.id));
        assert_eq!(same, g);
    }
    let after_ids: HashSet<&str> = after[0].path.steps.iter().map(|s| s.id.as_str()).collect();
    for st in &before[0].path.steps {
        assert!(after_ids.contains(st.id.as_str()), "{}", st.id);
    }
}

/// The `calls` edges Cairn infers from `cli` into `core`.
fn into_core(calls: &mut [Edge]) -> Vec<&mut Edge> {
    calls
        .iter_mut()
        .filter(|e| {
            e.source.as_str().starts_with("cli::") && e.target.as_str().starts_with("core::")
        })
        .collect()
}

#[test]
fn follow_a_request_crosses_into_core_over_a_trusted_call() {
    let s = SystemFixture::notes(&NOTES);
    let lookup = |id: &NodeId| s.enriched.get(id);
    let c = s.curriculum().with_nodes(&lookup);
    let f = c.follow_request_in(&s.repo("cli")).unwrap();
    assert_eq!(f.entry.node, nid("cli::src_main_main"));
    assert_eq!(f.path.path.id.as_str(), "cli/follow-request");
    assert_eq!(f.path.path.title, "Follow a request (cli)");
    let chain: Vec<&str> = f
        .path
        .path
        .steps
        .iter()
        .map(|s| s.focus[0].as_str())
        .collect();
    assert_eq!(
        chain,
        [
            "cli::src_main_main",
            "cli::src_main_run_app",
            "core::src_lib_create_note",
            "core::src_validate_check_title",
        ]
    );
    let step: Vec<&str> = f.path.path.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(step[2], "cli/follow-request/core::src_lib_create_note");
    // The hop into `core` is Cairn's call at 0.8, shown with its confidence,
    // and its line says that it crosses.
    let hop = f.steps[2].via.as_ref().unwrap();
    assert_eq!(hop.confidence, Confidence::Inferred);
    assert_eq!(hop.score, Some(0.8));
    assert_eq!(
        f.path.path.steps[2].title,
        "run_app calls create_note (inferred, 0.80)"
    );
    assert!(
        f.path.why[2].contains("The call crosses from cli into core."),
        "{}",
        f.path.why[2]
    );
    assert!(!f.path.why[3].contains("crosses"), "{}", f.path.why[3]);
    // The same path is among `paths()`.
    let all = s.paths();
    assert_eq!(
        all.iter()
            .find(|g| g.path.id.as_str() == "cli/follow-request"),
        Some(&f.path)
    );

    // `core`'s own Follow a request starts at its library API, in `core`.
    let own = c.follow_request_in(&s.repo("core")).unwrap();
    assert_eq!(s.graph.repo_of(&own.entry.node), Some("core"));
    assert_eq!(own.path.path.id.as_str(), "core/follow-request");
    // Two paths cite `create_note`, under two step ids.
    assert!(
        own.path
            .path
            .steps
            .iter()
            .any(|s| s.focus[0] == nid("core::src_lib_create_note"))
    );
}

#[test]
fn follow_a_request_stops_at_a_call_into_core_below_the_threshold() {
    // Exactly 0.8 on `create_note`, just below on the others: it still
    // crosses, and only over `create_note`.
    let at = SystemFixture::load(
        "system-notes/0.9.128/merged-graph.json",
        &NOTES,
        |_| {},
        |calls| {
            for e in into_core(calls) {
                e.score = Some(if e.target.as_str() == "core::src_lib_create_note" {
                    0.8
                } else {
                    0.79
                });
            }
        },
    );
    let f = at.curriculum().follow_request_in(&at.repo("cli")).unwrap();
    let chain: Vec<&str> = f
        .path
        .path
        .steps
        .iter()
        .map(|s| s.focus[0].as_str())
        .collect();
    assert_eq!(chain[2], "core::src_lib_create_note");

    // Every call into `core` at 0.79: the request stays in `cli`, and the
    // calls into `core` are offered beside `run_app` as guesses.
    let below = SystemFixture::load(
        "system-notes/0.9.128/merged-graph.json",
        &NOTES,
        |_| {},
        |calls| {
            let mut n = 0;
            for e in into_core(calls) {
                e.score = Some(0.79);
                n += 1;
            }
            assert!(n >= 1);
        },
    );
    let f = below
        .curriculum()
        .follow_request_in(&below.repo("cli"))
        .unwrap();
    for st in &f.path.path.steps {
        assert_eq!(below.graph.repo_of(&st.focus[0]), Some("cli"), "{}", st.id);
    }
    let run_app = f
        .path
        .path
        .steps
        .iter()
        .position(|s| s.focus[0] == nid("cli::src_main_run_app"))
        .unwrap();
    let guess = f.steps[run_app]
        .side
        .iter()
        .find(|s| s.node == nid("core::src_lib_create_note"))
        .expect("create_note is a side step");
    assert_eq!(guess.reason, SideReason::Guess);
    assert_eq!(guess.hop.score, Some(0.79));
}

#[test]
fn same_type_as_orders_nothing() {
    // An edge with no direction from `core` into `cli`, as graphify writes
    // between two types of one namespace and name. Followed, it would make
    // `core` depend on `cli` and fold the two repositories into a cycle.
    let same = |calls: &mut Vec<Edge>| {
        for (a, b) in [
            (
                "core::src_validate_check_title",
                "cli::src_validate_check_args",
            ),
            ("core::src_store_store", "cli::src_main_run_app"),
            ("core::pkg_notes_core", "cli::pkg_notes_cli"),
        ] {
            calls.push(Edge {
                source: nid(a),
                target: nid(b),
                relation: Relation::new(Relation::SAME_TYPE_AS),
                confidence: Confidence::Inferred,
                score: Some(0.85),
                file: None,
                line: None,
                context: Some("cross_repo".into()),
            });
        }
    };
    let with = SystemFixture::load(
        "system-notes/0.9.128/merged-graph.json",
        &NOTES,
        |_| {},
        same,
    );
    let without = SystemFixture::notes(&NOTES);
    assert!(
        with.graph
            .edges()
            .any(|e| e.relation.as_str() == Relation::SAME_TYPE_AS)
    );
    let (a, b) = (with.curriculum(), without.curriculum());
    assert_eq!(a.repo_order(), b.repo_order());
    assert_eq!(a.symbol_order(), b.symbol_order());
    assert_eq!(a.file_order(), b.file_order());
    assert_eq!(a.area_order(), b.area_order());
    // The same paths with their steps in the same order. (An area's hubs
    // count every edge, so what a step cites may differ.)
    let steps = |paths: Vec<GeneratedPath>| -> Vec<(String, Vec<String>)> {
        paths
            .into_iter()
            .map(|g| {
                let ids = g.path.steps.iter().map(|s| s.id.to_string()).collect();
                (g.path.id.to_string(), ids)
            })
            .collect()
    };
    assert_eq!(steps(with.paths()), steps(without.paths()));
}

#[test]
fn a_package_dependency_alone_orders_the_repositories() {
    // Every edge between the two repositories dropped but the package
    // dependency: `core` still comes first.
    let s = SystemFixture::load(
        "system-notes/0.9.128/merged-graph.json",
        &NOTES,
        |_| {},
        |calls| {
            calls.retain(|e| {
                !(e.source.as_str().starts_with("cli::") && e.target.as_str().starts_with("core::"))
            })
        },
    );
    let crossing: Vec<&Edge> = s
        .graph
        .edges()
        .filter(|e| {
            matches!(
                (s.graph.repo_of(&e.source), s.graph.repo_of(&e.target)),
                (Some(x), Some(y)) if x != y
            )
        })
        .collect();
    assert!(
        crossing
            .iter()
            .any(|e| e.relation.as_str() == Relation::CRATE_DEPENDS_ON)
    );
    let order = s.curriculum().repo_order().clone();
    assert_eq!(order.depends_on(&s.repo("cli")), [&s.repo("core")]);
    // An edge between repositories is never `EXTRACTED`.
    assert!(
        crossing
            .iter()
            .all(|e| e.confidence != Confidence::Extracted)
    );
}

#[test]
fn a_member_named_like_a_test_or_fixture_directory_keeps_its_program() {
    // `cli` declared as `fixtures` and `core` as `tests`: their files are
    // `fixtures/src/main.rs` and `tests/src/lib.rs`, still the program.
    let rename = |doc: &mut Value| {
        let text = doc
            .to_string()
            .replace("\"cli::", "\"fixtures::")
            .replace("\"core::", "\"tests::")
            .replace("\"repo\":\"cli\"", "\"repo\":\"fixtures\"")
            .replace("\"repo\":\"core\"", "\"repo\":\"tests\"");
        *doc = serde_json::from_str(&text).unwrap();
    };
    let members = [
        (
            "tests",
            "system-notes/0.9.128/core",
            "system-notes/notes-core",
        ),
        (
            "fixtures",
            "system-notes/0.9.128/cli",
            "system-notes/notes-cli",
        ),
    ];
    let s = SystemFixture::load(
        "system-notes/0.9.128/merged-graph.json",
        &members,
        rename,
        |_| {},
    );
    let c = s.curriculum();
    let f = c.follow_request_in(&s.repo("fixtures")).unwrap();
    assert_eq!(f.entry.node, nid("fixtures::src_main_main"));
    assert_eq!(f.entry.kind, crate::entry::EntryKind::Binary);
    assert!(f.path.path.steps.len() >= 3);
    // Over the whole system too: `fixtures`' `main` is not taken for a
    // program beside this one, and comes first.
    let all = crate::entry::Detectors::default().detect(&c.entry_context());
    assert_eq!(all[0].node, nid("fixtures::src_main_main"), "{all:?}");
    assert!(all.iter().any(|e| e.node.as_str().starts_with("tests::")));
    // `tests`' code is not test code: it has core abstractions.
    let paths = s.paths();
    let core = paths
        .iter()
        .find(|g| g.path.id.as_str() == "tests/core-abstractions")
        .unwrap();
    assert!(core.path.steps.len() >= 3);
    for st in &core.path.steps {
        assert!(
            !st.focus[0].as_str().contains("creates_a_note"),
            "{}",
            st.id
        );
    }
}

#[test]
fn shapes_orders_the_library_first_over_graphify_s_call() {
    let s = SystemFixture::shapes();
    let order = s.curriculum().repo_order().clone();
    let first: Vec<&HierarchyId> = order.entries().iter().map(|e| &e.id).collect();
    assert_eq!(first, [&s.repo("lib"), &s.repo("app")]);
    let paths = s.paths();
    assert_eq!(
        paths[0]
            .path
            .steps
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["orientation/repo:lib", "orientation/repo:app"]
    );
}

#[test]
fn one_repository_is_not_named() {
    // `repo_paths` of the root of one repository is `paths()`, unprefixed.
    let g = crate::order::testing::graph("rust-notes");
    let tree = Hierarchy::build(&g, None);
    let areas = Areas::build(&g, &tree);
    let c = Curriculum::new(&g, &tree, &areas);
    assert!(c.repo_order().is_empty());
    let paths = c.paths();
    assert_eq!(c.repo_paths(&tree.root().id), paths);
    assert_eq!(paths[0].path.id.as_str(), ORIENTATION_ID);
    assert!(paths.iter().all(|g| !g.path.title.ends_with(')')));
    assert!(
        paths
            .iter()
            .flat_map(|g| &g.path.steps)
            .all(|s| !s.id.as_str().contains("/orientation/"))
    );
}

/// Two repositories: `a`'s `main` calls its own `helper` and, over an edge
/// graphify wrote `EXTRACTED` with `score`, `b`'s `target`, which calls on.
fn extracted_crossing(score: Option<f64>) -> (Graph, Hierarchy, Areas) {
    use crate::hierarchy::testing::{GraphJson, SystemJson};
    let mut a = GraphJson::new();
    let fa = a.file("src/main.rs", Some(0));
    for f in ["main", "helper"] {
        let n = a.sym(
            &format!("src_main_{f}"),
            &format!("{f}()"),
            "src/main.rs",
            2,
            Some(0),
        );
        a.edge(&fa, &n, "contains", "EXTRACTED");
    }
    a.edge("src_main_main", "src_main_helper", "calls", "EXTRACTED");
    let mut b = GraphJson::new();
    let fb = b.file("src/lib.rs", Some(0));
    for f in ["target", "deep"] {
        let n = b.sym(
            &format!("src_lib_{f}"),
            &format!("{f}()"),
            "src/lib.rs",
            2,
            Some(0),
        );
        b.edge(&fb, &n, "contains", "EXTRACTED");
    }
    b.edge("src_lib_target", "src_lib_deep", "calls", "EXTRACTED");
    let mut sys = SystemJson::new(vec![("a", a), ("b", b)]);
    sys.edge(
        "a::src_main_main",
        "b::src_lib_target",
        "calls",
        "EXTRACTED",
    );
    let link = sys.links.last_mut().unwrap();
    match score {
        Some(s) => link["confidence_score"] = json!(s),
        None => {
            link.as_object_mut().unwrap().remove("confidence_score");
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let g = sys.graph_in(dir.path());
    let tree = Hierarchy::build_system(&g, "sys", None);
    let areas = Areas::build(&g, &tree);
    (g, tree, areas)
}

#[test]
fn a_call_between_repositories_is_never_taken_as_extracted() {
    let chain_of = |f: &super::follow_request::FollowRequest| -> Vec<String> {
        f.path
            .path
            .steps
            .iter()
            .map(|s| s.focus[0].to_string())
            .collect()
    };
    // Weak, or with no score: not a hop, not a dependency, a guess beside
    // `main`.
    for score in [Some(0.5), None] {
        let (g, tree, areas) = extracted_crossing(score);
        let c = Curriculum::new(&g, &tree, &areas);
        let a = tree.repos()[0].id.clone();
        assert_eq!(tree.repos()[0].label, "a");
        let f = c.follow_request_in(&a).unwrap();
        assert_eq!(
            chain_of(&f),
            ["a::src_main_main", "a::src_main_helper"],
            "{score:?}"
        );
        let side = &f.steps[0].side[0];
        assert_eq!(side.node, nid("b::src_lib_target"));
        assert_eq!(side.reason, SideReason::Guess);
        assert_eq!(side.hop.confidence, Confidence::Inferred);
        assert!(c.repo_order().depends_on(&a).is_empty(), "{score:?}");
        let crossing = g
            .edges()
            .find(|e| {
                e.source.as_str() == "a::src_main_main" && e.target.as_str() == "b::src_lib_target"
            })
            .unwrap();
        assert_eq!(crossing.confidence, Confidence::Extracted);
        assert!(crate::order::is_dependency(crossing));
        assert!(!crate::order::is_dependency_in(&g, crossing));
    }

    // Strong: a hop, shown as inferred with its score, and `b` first.
    let (g, tree, areas) = extracted_crossing(Some(0.9));
    let c = Curriculum::new(&g, &tree, &areas);
    let a = tree.repos()[0].id.clone();
    let f = c.follow_request_in(&a).unwrap();
    assert_eq!(
        chain_of(&f),
        ["a::src_main_main", "b::src_lib_target", "b::src_lib_deep"]
    );
    assert_eq!(
        f.path.path.steps[1].title,
        "main calls target (inferred, 0.90)"
    );
    assert!(
        f.path.why[1].contains(
            "INFERRED: graphify linked the call between the repositories, confidence 0.90."
        ),
        "{}",
        f.path.why[1]
    );
    assert_eq!(c.repo_order().depends_on(&a).len(), 1);
}

#[test]
fn an_area_in_a_cycle_with_another_repository_says_so() {
    use crate::hierarchy::testing::{GraphJson, SystemJson};
    let member = |name: &str| {
        let mut g = GraphJson::new();
        let f = g.file("src/lib.rs", Some(0));
        let s = g.sym(
            "src_lib_f",
            &format!("{name}_f()"),
            "src/lib.rs",
            2,
            Some(0),
        );
        g.edge(&f, &s, "contains", "EXTRACTED");
        g
    };
    let mut sys = SystemJson::new(vec![("a", member("a")), ("b", member("b"))]);
    sys.edge("a::src_lib_f", "b::src_lib_f", "calls", "INFERRED");
    sys.edge("b::src_lib_f", "a::src_lib_f", "calls", "INFERRED");
    let dir = tempfile::tempdir().unwrap();
    let g = sys.graph_in(dir.path());
    let tree = Hierarchy::build_system(&g, "sys", None);
    let areas = Areas::build(&g, &tree);
    let paths = Curriculum::new(&g, &tree, &areas).paths();
    let a = paths
        .iter()
        .find(|p| p.path.id.as_str() == "a/orientation")
        .unwrap();
    assert_eq!(
        a.why[0],
        "2 nodes; builds on no other area of this repository; \
         it is in a cycle with code in b, read together."
    );
    // The system's Orientation reads the two together.
    assert!(
        paths[0].why[0].contains("in a cycle with"),
        "{}",
        paths[0].why[0]
    );
}
