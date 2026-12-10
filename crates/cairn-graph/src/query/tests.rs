use std::fs;

use cairn_core::api::Direction;
use cairn_core::{Confidence, NodeId, NodeKind, Relation};
use serde_json::{Value, json};

use super::*;
use crate::load::{Graph, load_graph_file, parse_graph};

fn node(id: &str, label: &str, file: &str, line: u32) -> Value {
    json!({"id": id, "label": label, "source_file": file, "source_location": format!("L{line}")})
}

fn edge(s: &str, t: &str, rel: &str, conf: &str, score: f64) -> Value {
    json!({"source": s, "target": t, "relation": rel, "confidence": conf,
           "confidence_score": score})
}

/// Modelled on fixtures/repos/rust-notes.
fn notes() -> Graph {
    let x = "EXTRACTED";
    let doc = json!({
        "graph": {"schema_version": 1},
        "nodes": [
            node("main", "main()", "src/main.rs", 3),
            node("handle_request", "handle_request()", "src/app.rs", 5),
            node("dispatch", "dispatch()", "src/router.rs", 8),
            node("create_note", "create_note()", "src/handler.rs", 10),
            node("note_service", "NoteService", "src/service.rs", 4),
            node("create", ".create()", "src/service.rs", 12),
            node("save", ".save()", "src/store.rs", 20),
            node("check_title", "check_title()", "src/validate.rs", 2),
            node("list", ".list()", "src/store.rs", 30),
            node("create_other", ".create()", "src/store.rs", 40),
            node("test_create", "test_create_note()", "tests/flow.rs", 6),
            node("island", "island()", "src/island.rs", 1),
        ],
        "links": [
            edge("main", "handle_request", "calls", x, 1.0),
            edge("handle_request", "dispatch", "calls", x, 1.0),
            edge("dispatch", "create_note", "calls", "INFERRED", 0.6),
            edge("create_note", "create", "calls", x, 1.0),
            edge("note_service", "create", "method", x, 1.0),
            edge("create", "save", "calls", x, 1.0),
            edge("save", "check_title", "calls", "AMBIGUOUS", 0.3),
            edge("create", "check_title", "calls", x, 1.0),
            edge("test_create", "create_note", "calls", x, 1.0),
            edge("test_create", "save", "references", x, 1.0),
            edge("save", "dispatch", "calls", x, 1.0), // cycle
        ],
    });
    parse_graph(doc.to_string().as_bytes()).unwrap()
}

fn id(s: &str) -> NodeId {
    NodeId::new(s)
}

fn ids<'a>(v: impl IntoIterator<Item = &'a cairn_core::Node>) -> Vec<&'a str> {
    v.into_iter().map(|n| n.id.as_str()).collect()
}

#[test]
fn neighbours_by_direction_and_relation() {
    let g = notes();
    let both = neighbours(&g, &id("create"), Direction::Both, None).unwrap();
    assert_eq!(
        ids(&both.nodes),
        [
            "create",
            "create_note",
            "note_service",
            "save",
            "check_title"
        ]
    );
    assert_eq!(both.edges.len(), 4);
    let out = neighbours(&g, &id("create"), Direction::Out, None).unwrap();
    assert_eq!(ids(&out.nodes), ["create", "save", "check_title"]);
    let inn = neighbours(
        &g,
        &id("create"),
        Direction::In,
        Some(&Relation::new("method")),
    )
    .unwrap();
    assert_eq!(ids(&inn.nodes), ["create", "note_service"]);
    assert_eq!(inn.edges.len(), 1);
}

#[test]
fn neighbours_always_includes_the_node() {
    let g = notes();
    let s = neighbours(&g, &id("island"), Direction::Both, None).unwrap();
    assert_eq!(ids(&s.nodes), ["island"]);
    assert!(s.edges.is_empty());
    let s = neighbours(&g, &id("main"), Direction::In, None).unwrap();
    assert_eq!(ids(&s.nodes), ["main"]);
    assert!(neighbours(&g, &id("nope"), Direction::Both, None).is_none());
}

#[test]
fn callers_callees_tests_outline() {
    let g = notes();
    assert_eq!(ids(callers(&g, &id("check_title"))), ["save", "create"]);
    assert_eq!(ids(callees(&g, &id("create"))), ["save", "check_title"]);
    assert!(callers(&g, &id("nope")).is_empty());
    assert_eq!(ids(tests_for(&g, &id("create_note"))), ["test_create"]);
    assert_eq!(ids(tests_for(&g, &id("save"))), ["test_create"]); // via references
    assert!(tests_for(&g, &id("check_title")).is_empty());
    assert_eq!(
        ids(outline(&g, "src/service.rs")),
        ["note_service", "create"]
    );
    assert!(outline(&g, "src/none.rs").is_empty());
}

#[test]
fn trace_directed_and_undirected() {
    let g = notes();
    let t = trace(&g, &id("main"), &id("check_title"), true).unwrap();
    assert_eq!(
        ids(&t.nodes),
        [
            "main",
            "handle_request",
            "dispatch",
            "create_note",
            "create",
            "check_title"
        ]
    );
    assert_eq!(t.edges.len(), t.nodes.len() - 1);
    for (i, e) in t.edges.iter().enumerate() {
        assert_eq!(e.source, t.nodes[i].id);
        assert_eq!(e.target, t.nodes[i + 1].id);
    }
    // dispatch -> create_note is INFERRED 0.6, the weakest of the chain
    assert_eq!(t.weakest, Some(2));

    // directed: nothing runs from the leaf back to main
    let none = trace(&g, &id("check_title"), &id("main"), true).unwrap();
    assert!(none.nodes.is_empty() && none.edges.is_empty() && none.weakest.is_none());
    // undirected finds it, and an edge may point against travel
    let u = trace(&g, &id("check_title"), &id("main"), false).unwrap();
    assert_eq!(u.edges.len(), 4); // via the save -> dispatch back edge
    assert_eq!(u.nodes.first().unwrap().id, id("check_title"));
    assert_eq!(u.nodes.last().unwrap().id, id("main"));
    assert_eq!(u.edges[0].source, id("save"));
    assert_eq!(u.edges[0].target, id("check_title"));
}

#[test]
fn trace_edge_cases() {
    let g = notes();
    let same = trace(&g, &id("main"), &id("main"), true).unwrap();
    assert_eq!(ids(&same.nodes), ["main"]);
    assert!(same.edges.is_empty() && same.weakest.is_none());
    let none = trace(&g, &id("main"), &id("island"), false).unwrap();
    assert!(none.nodes.is_empty());
    assert!(trace(&g, &id("main"), &id("nope"), true).is_none());
    assert!(trace(&g, &id("nope"), &id("main"), true).is_none());
}

#[test]
fn weakest_prefers_lower_score_then_earliest() {
    let doc = json!({
        "graph": {"schema_version": 1},
        "nodes": [node("a","a","a.rs",1), node("b","b","a.rs",2), node("c","c","a.rs",3), node("d","d","a.rs",4)],
        "links": [
            edge("a","b","calls","INFERRED",0.9),
            edge("b","c","calls","INFERRED",0.5),
            edge("c","d","calls","INFERRED",0.5),
        ],
    });
    let g = parse_graph(doc.to_string().as_bytes()).unwrap();
    let t = trace(&g, &id("a"), &id("d"), true).unwrap();
    assert_eq!(t.weakest, Some(1));
    assert_eq!(t.edges[0].confidence, Confidence::Inferred);
}

#[test]
fn affected_depth_and_relations() {
    let g = notes();
    let all = affected(&g, &id("check_title"), None, &[]).unwrap();
    let names: Vec<_> = all
        .iter()
        .map(|a| (a.node.id.as_str(), a.distance))
        .collect();
    assert_eq!(names[..2], [("save", 1), ("create", 1)]);
    assert!(names.contains(&("main", 5)));
    assert!(
        !names.iter().any(|(n, _)| *n == "check_title"),
        "start excluded despite the cycle"
    );
    assert!(all.windows(2).all(|w| w[0].distance <= w[1].distance));

    let one = affected(&g, &id("check_title"), Some(1), &[]).unwrap();
    assert_eq!(ids(one.iter().map(|a| a.node)), ["save", "create"]);
    let zero = affected(&g, &id("check_title"), Some(0), &[]).unwrap();
    assert!(zero.is_empty());

    let only_method = affected(&g, &id("create"), None, &[Relation::new("method")]).unwrap();
    assert_eq!(ids(only_method.iter().map(|a| a.node)), ["note_service"]);
    assert!(affected(&g, &id("nope"), None, &[]).is_none());
}

#[test]
fn search_ranks_and_returns_all_ambiguous_candidates() {
    let g = notes();
    let r = search(&g, "create", None, 20);
    // two ".create()" labels are both returned, exact before partial
    let got = ids(&r.nodes);
    assert_eq!(got[..2], ["create", "create_other"]);
    assert!(got.contains(&"create_note") && got.contains(&"test_create"));
    assert!(r.nodes.len() >= 2);

    assert_eq!(
        ids(&search(&g, "NOTESERVICE", None, 5).nodes),
        ["note_service"]
    );
    // path match
    assert_eq!(ids(&search(&g, "router.rs", None, 5).nodes), ["dispatch"]);
    // fuzzy letters in order
    assert_eq!(ids(&search(&g, "chtl", None, 5).nodes), ["check_title"]);
    // multi-word: label and path
    assert_eq!(ids(&search(&g, "save store", None, 5).nodes), ["save"]);
    assert!(search(&g, "zzzz", None, 5).nodes.is_empty());
    // A word may match the signature, read from enrichment (#115).
    assert!(search(&g, "save title", None, 5).nodes.is_empty());
    let sig = |n: &cairn_core::Node| {
        (n.id.as_str() == "save").then(|| "fn save(&mut self, title: &str)".to_owned())
    };
    assert_eq!(
        ids(&search_with(&g, "save title", None, 5, &sig).nodes),
        ["save"]
    );
    assert!(search(&g, "   ", None, 5).nodes.is_empty());
    assert_eq!(search(&g, "create", None, 1).nodes.len(), 1);
    assert!(
        search(&g, "create", Some(NodeKind::Test), 5)
            .nodes
            .is_empty()
    );
}

#[test]
fn search_accepts_labels_as_displayed() {
    let g = notes();
    assert_eq!(ids(&search(&g, "main()", None, 5).nodes), ["main"]);
    assert_eq!(search(&g, ".create()", None, 5).nodes.len(), 2 + 2);
    assert_eq!(ids(&search(&g, "MAIN()", None, 5).nodes), ["main"]);
}

#[test]
fn search_puts_repository_symbols_before_import_stubs() {
    // graphify 0.9.128 adds an external, file-less node for an import it does
    // not resolve, labelled with the bare name: `handle_request` beside the
    // real `handle_request()`. Typing the name must open the real one.
    let doc = json!({
        "graph": {"schema_version": 1},
        "nodes": [
            {"id": "handle_request", "label": "handle_request", "source_file": "", "external": true},
            {"id": "formatter", "label": "Formatter"},
            node("src_app_handle_request", "handle_request()", "src/app.rs", 7),
            node("src_fmt_formatter", "Formatter()", "src/fmt.rs", 1),
        ],
        "links": [],
    });
    let g = parse_graph(doc.to_string().as_bytes()).unwrap();
    assert_eq!(
        ids(&search(&g, "handle_request", None, 5).nodes),
        ["src_app_handle_request", "handle_request"]
    );
    assert_eq!(
        ids(&search(&g, "formatter", None, 5).nodes),
        ["src_fmt_formatter", "formatter"]
    );
}

#[test]
fn tests_for_is_strict() {
    let doc = json!({
        "graph": {"schema_version": 1},
        "nodes": [
            node("foo", "foo()", "src/web.rs", 1),
            node("testimonial", "testimonial_page()", "src/web.rs", 5),
            node("in_file", "creates_note()", "src/query/tests.rs", 3),
            node("camel", "TestFoo", "src/web.rs", 9),
            {"id": "typed", "label": "test_helper()", "kind": "x", "source_file": "src/web.rs"},
        ],
        "links": [
            edge("testimonial", "foo", "calls", "EXTRACTED", 1.0),
            edge("in_file", "foo", "calls", "EXTRACTED", 1.0),
            edge("camel", "foo", "calls", "EXTRACTED", 1.0),
            edge("foo", "foo", "calls", "EXTRACTED", 1.0),
        ],
    });
    let g = parse_graph(doc.to_string().as_bytes()).unwrap();
    assert_eq!(ids(tests_for(&g, &id("foo"))), ["in_file", "camel"]);
    assert!(
        callers(&g, &id("foo")).iter().all(|n| n.id != id("foo")),
        "no self-caller"
    );
}

#[test]
fn trace_prefers_the_strongest_parallel_edge() {
    let doc = json!({
        "graph": {"schema_version": 1},
        "nodes": [node("a","a","a.rs",1), node("b","b","a.rs",2)],
        "links": [
            edge("a","b","references","INFERRED",0.4),
            edge("a","b","calls","EXTRACTED",1.0),
        ],
    });
    let g = parse_graph(doc.to_string().as_bytes()).unwrap();
    let t = trace(&g, &id("a"), &id("b"), true).unwrap();
    assert_eq!(t.edges[0].relation, Relation::new("calls"));
}

#[test]
fn outline_puts_nodes_without_a_line_last_and_affected_names_the_edge() {
    let doc = json!({
        "graph": {"schema_version": 1},
        "nodes": [
            {"id": "z", "label": "z", "source_file": "f.rs"},
            node("b", "b", "f.rs", 9), node("a", "a", "f.rs", 2),
        ],
        "links": [edge("a", "b", "calls", "EXTRACTED", 1.0)],
    });
    let g = parse_graph(doc.to_string().as_bytes()).unwrap();
    assert_eq!(ids(outline(&g, "f.rs")), ["a", "b", "z"]);
    let aff = affected(&g, &id("b"), None, &[]).unwrap();
    assert_eq!(
        (aff[0].node.id.as_str(), aff[0].via.relation.as_str()),
        ("a", "calls")
    );
}

#[test]
fn queries_do_not_mutate() {
    let g = notes();
    let (n, e) = (g.node_count(), g.edge_count());
    let _ = neighbours(&g, &id("create"), Direction::Both, None);
    let _ = trace(&g, &id("main"), &id("save"), false);
    let _ = affected(&g, &id("save"), None, &[]);
    let _ = search(&g, "create", None, 5);
    assert_eq!((g.node_count(), g.edge_count()), (n, e));
}

/// Cross-check against graphify's own answers, recorded by
/// `scripts/make-fixtures.sh`.
///
/// Each `fixtures/graphs/<tree>/<graphify version>/` holds `graph.json` and
/// `queries.txt`. The format read here, one per line (`#` comments, which hold
/// graphify's raw answers, and blank lines skipped):
/// `path <from> <to> <hops>` (undirected hop count, `-` for no path) and
/// `callers <id> <id,id,...>` (`-` for none). Any other line fails the test.
#[test]
fn matches_recorded_graphify_queries() {
    let mut checked = 0;
    for graph_json in crate::load::tests::fixture_graphs() {
        let queries = graph_json.with_file_name("queries.txt");
        let g = load_graph_file(&graph_json).unwrap();
        let text =
            fs::read_to_string(&queries).unwrap_or_else(|e| panic!("{}: {e}", queries.display()));
        let before = checked;
        for line in text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let f: Vec<&str> = line.split_whitespace().collect();
            match f.as_slice() {
                ["path", from, to, hops] => {
                    let t = trace(&g, &id(from), &id(to), false).unwrap();
                    let got = if t.nodes.is_empty() {
                        "-".to_owned()
                    } else {
                        t.edges.len().to_string()
                    };
                    assert_eq!(got, *hops, "{line}");
                    checked += 1;
                }
                ["callers", of, want] => {
                    let mut got: Vec<_> = callers(&g, &id(of))
                        .iter()
                        .map(|n| n.id.to_string())
                        .collect();
                    got.sort();
                    let mut want: Vec<_> = want
                        .split(',')
                        .filter(|s| *s != "-")
                        .map(str::to_owned)
                        .collect();
                    want.sort();
                    assert_eq!(got, want, "{line}");
                    checked += 1;
                }
                _ => panic!("unrecognised line in {}: {line}", queries.display()),
            }
        }
        // Each recording must be used; zero means the format drifted.
        assert!(checked > before, "{}: no query checked", queries.display());
    }
    eprintln!("checked {checked} recorded queries");
}
