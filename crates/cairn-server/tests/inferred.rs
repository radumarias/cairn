//! `Snapshot::build` adds what Cairn infers (#69) to the graph it serves.

use std::path::Path;

use cairn_core::NodeId;
use cairn_graph::load::load_graph;
use cairn_graph::query::trace;
use cairn_server::Snapshot;

#[test]
fn the_snapshot_resolves_imports_and_infers_calls_on_rust_notes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let graph = load_graph(&root.join("fixtures/graphs/rust-notes/0.9.128")).unwrap();
    let snap = Snapshot::build(&root.join("fixtures/repos/rust-notes"), graph).unwrap();
    let g = snap.graph();
    assert!(
        g.node(&NodeId::new("handle_request")).is_none(),
        "stub merged"
    );
    let t = trace(
        g,
        &NodeId::new("src_main_main"),
        &NodeId::new("src_validate_check_title"),
        true,
    )
    .unwrap();
    assert_eq!(t.nodes.len(), 7, "{t:#?}");
    assert_eq!(
        t.edges
            .iter()
            .filter(|e| cairn_enrich::calls::is_cairn_inferred(e))
            .count(),
        2
    );
}
