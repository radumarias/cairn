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
    cairn_enrich::enrich(&repo(tree), &mut nodes);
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
