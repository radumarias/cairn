//! Entry-point detection on the fixture graphs, plain and enriched.

use std::collections::HashMap;

use cairn_core::{Node, NodeId};

use super::*;
use crate::order::testing::{TREES, graph, repo};

/// The entry points of a fixture, as `(node id, kind)`, from the graph alone
/// and with enriched nodes.
fn detected(tree: &str) -> [Vec<(String, EntryKind)>; 2] {
    let g = graph(tree);
    let mut nodes: Vec<Node> = g.nodes().cloned().collect();
    cairn_enrich::enrich(
        &cairn_graph::load::SourceRoots::single(repo(tree)),
        &mut nodes,
    );
    let enriched: HashMap<NodeId, Node> = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
    let lookup = |id: &NodeId| enriched.get(id);
    let flat = |v: Vec<EntryPoint>| {
        v.into_iter()
            .map(|e| (e.node.to_string(), e.kind))
            .collect::<Vec<_>>()
    };
    [
        flat(Detectors::default().detect(&Context::new(&g))),
        flat(Detectors::default().detect(&Context::new(&g).with_nodes(&lookup))),
    ]
}

fn own(v: &[(&str, EntryKind)]) -> Vec<(String, EntryKind)> {
    v.iter().map(|(n, k)| ((*n).to_owned(), *k)).collect()
}

#[test]
fn rust_notes_starts_at_main_then_its_tests() {
    let [plain, enriched] = detected("rust-notes");
    // Enrichment tells the unit test inside `src/validate.rs` apart; from
    // the graph alone only the tests under `tests/` are known.
    let mut want = own(&[
        ("src_main_main", EntryKind::Binary),
        ("src_validate_rejects_empty_title", EntryKind::Test),
        (
            "tests_flow_check_title_accepts_short_titles",
            EntryKind::Test,
        ),
        ("tests_flow_create_flow_reaches_the_store", EntryKind::Test),
        ("tests_flow_empty_title_is_a_400", EntryKind::Test),
        ("tests_flow_show_route_rejects_a_bad_id", EntryKind::Test),
        (
            "tests_flow_show_route_reports_missing_note",
            EntryKind::Test,
        ),
    ]);
    assert_eq!(enriched, want);
    want.remove(1);
    assert_eq!(plain, want);
}

#[test]
fn py_inventory_starts_where_dunder_main_points() {
    for found in detected("py-inventory") {
        assert_eq!(
            found[0],
            ("inventory_cli_main".to_owned(), EntryKind::Binary)
        );
        // `main` is found by name too, and keeps its stronger kind once.
        assert_eq!(
            found
                .iter()
                .filter(|(n, _)| n == "inventory_cli_main")
                .count(),
            1
        );
        assert!(
            found[1..].iter().all(|(_, k)| *k == EntryKind::Test),
            "{found:?}"
        );
    }
}

#[test]
fn ts_shapes_starts_at_the_index_exports() {
    for found in detected("ts-shapes") {
        assert_eq!(
            found,
            own(&[
                ("src_index_report", EntryKind::LibraryApi),
                ("test_total_test_testtotalarea", EntryKind::Test),
            ])
        );
    }
}

#[test]
fn entry_points_are_in_the_graph_and_never_external() {
    for tree in TREES {
        let g = graph(tree);
        for e in Detectors::default().detect(&Context::new(&g)) {
            let node = g.node(&e.node).expect("in the graph");
            assert!(node.file.is_some(), "{tree}: {}", e.node);
            assert!(!e.why.is_empty() && !e.why.contains('\n'));
        }
    }
}

#[test]
fn detectors_are_pluggable() {
    struct Fixed;
    impl Detector for Fixed {
        fn name(&self) -> &'static str {
            "fixed"
        }
        fn detect(&self, _: &Context<'_>) -> Vec<EntryPoint> {
            vec![
                EntryPoint {
                    node: NodeId::new("src_router_dispatch"),
                    kind: EntryKind::Main,
                    why: "A route.".to_owned(),
                },
                EntryPoint {
                    node: NodeId::new("not_in_the_graph"),
                    kind: EntryKind::Binary,
                    why: "Dropped.".to_owned(),
                },
                // A weaker finding of a node does not replace a stronger one.
                EntryPoint {
                    node: NodeId::new("src_main_main"),
                    kind: EntryKind::Test,
                    why: "Weaker.".to_owned(),
                },
            ]
        }
    }
    let g = graph("rust-notes");
    let list = Detectors::empty().with(BinaryTargets).with(Fixed);
    assert_eq!(list.names(), ["binary-targets", "fixed"]);
    let found = list.detect(&Context::new(&g));
    let ids: Vec<(&str, EntryKind)> = found.iter().map(|e| (e.node.as_str(), e.kind)).collect();
    assert_eq!(
        ids,
        [
            ("src_main_main", EntryKind::Binary),
            ("src_router_dispatch", EntryKind::Main),
        ]
    );
    assert!(Detectors::empty().detect(&Context::new(&g)).is_empty());
}

/// A graph where `pkg/__main__.py` relates to `pkg/app.py`'s functions by
/// `(relation, target)` edges.
fn dunder_main(edges: &[(&str, &str)]) -> cairn_graph::load::Graph {
    use serde_json::json;
    let mut links: Vec<serde_json::Value> = edges
        .iter()
        .map(|(rel, t)| {
            json!({"source": "pkg_main", "target": t, "relation": rel,
                   "confidence": "EXTRACTED", "confidence_score": 1.0})
        })
        .collect();
    links.push(
        json!({"source": "pkg_app_run", "target": "pkg_app_parse_args",
                      "relation": "calls", "confidence": "EXTRACTED", "confidence_score": 1.0}),
    );
    let node = |id: &str, label: &str, file: &str| {
        json!({"id": id, "label": label, "file_type": "code",
               "source_file": file, "source_location": "L1"})
    };
    let doc = json!({
        "directed": true, "multigraph": false,
        "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
        "nodes": [
            node("pkg_main", "__main__.py", "pkg/__main__.py"),
            node("pkg_app_parse_args", "parse_args()", "pkg/app.py"),
            node("pkg_app_run", "run()", "pkg/app.py"),
        ],
        "links": links,
    });
    cairn_graph::load::parse_graph(doc.to_string().as_bytes()).unwrap()
}

#[test]
fn dunder_main_runs_what_it_calls_not_any_import() {
    let binary = |g: &cairn_graph::load::Graph| {
        BinaryTargets
            .detect(&Context::new(g))
            .into_iter()
            .map(|e| (e.node.to_string(), e.why))
            .collect::<Vec<_>>()
    };
    // Two imports, neither called `main`: which one runs is not known.
    let g = dunder_main(&[
        ("imports", "pkg_app_parse_args"),
        ("imports", "pkg_app_run"),
    ]);
    assert!(binary(&g).is_empty());
    // A call says which.
    let g = dunder_main(&[
        ("imports", "pkg_app_parse_args"),
        ("imports", "pkg_app_run"),
        ("calls", "pkg_app_run"),
    ]);
    assert_eq!(
        binary(&g),
        [(
            "pkg_app_run".to_owned(),
            "`run` in pkg/app.py runs when the program starts: pkg/__main__.py calls it."
                .to_owned()
        )]
    );
    // A single import is what the root runs.
    let g = dunder_main(&[("imports", "pkg_app_run")]);
    assert_eq!(
        binary(&g)[0].1,
        "`run` in pkg/app.py runs when the program starts: pkg/__main__.py imports it to run it."
    );
}

/// In a workspace of several crates, the binary crate's `src/main.rs` comes
/// before a helper binary under another crate's `src/bin/`, whose id sorts
/// first; a fixture's, an example's and a build script's `main` are dropped
/// (#73).
#[test]
fn a_workspace_starts_at_the_binary_crates_main() {
    use serde_json::json;
    let node = |id: &str, file: &str| {
        json!({"id": id, "label": "main()", "file_type": "code",
               "source_file": file, "source_location": "L1"})
    };
    let doc = json!({
        "directed": true, "multigraph": false,
        "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
        "nodes": [
            node("a_agent_fake_main", "crates/agent/src/bin/fake-agent.rs"),
            node("b_cli_main", "crates/cli/src/main.rs"),
            node("a_build_main", "crates/server/build.rs"),
            node("a_example_main", "crates/graph/examples/timing.rs"),
            node("a_fixture_main", "fixtures/repos/notes/src/main.rs"),
            node("c_tool_main", "crates/core/src/tool.rs"),
        ],
        "links": [],
    });
    let g = cairn_graph::load::parse_graph(doc.to_string().as_bytes()).unwrap();
    let found: Vec<(String, EntryKind)> = Detectors::default()
        .detect(&Context::new(&g))
        .into_iter()
        .map(|e| (e.node.to_string(), e.kind))
        .collect();
    assert_eq!(
        found,
        own(&[
            ("b_cli_main", EntryKind::Binary),
            ("a_agent_fake_main", EntryKind::Binary),
            ("c_tool_main", EntryKind::Main),
        ])
    );
    assert_eq!(main_rank("crates/cli/src/main.rs"), 0);
    assert_eq!(main_rank("src/main.rs"), 0);
    assert_eq!(main_rank("cmd/serve/main.go"), 0);
    assert_eq!(main_rank("crates/agent/src/bin/fake-agent.rs"), 1);
    assert_eq!(main_rank("crates/agent/src/bin/x/main.rs"), 1);
    assert_eq!(main_rank("crates/core/src/tool.rs"), 2);
    assert_eq!(main_rank("crates/server/build.rs"), 3);
    assert_eq!(main_rank("fixtures/repos/notes/src/main.rs"), 3);
}
