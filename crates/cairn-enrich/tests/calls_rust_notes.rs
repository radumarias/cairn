//! Calls Cairn infers on real graphify 0.9.128 output for
//! `fixtures/repos/rust-notes` (#69): the designed request flow traces end to
//! end with a directed path.

use std::path::{Path, PathBuf};

use cairn_core::{Confidence, Edge, NodeId};
use cairn_enrich::SourceRoots;
use cairn_enrich::calls::{self, CONTEXT_TYPED, SCORE_TYPED, is_cairn_inferred};
use cairn_graph::load::{Graph, load_graph};
use cairn_graph::query::trace;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes")
}

fn graph() -> (Graph, Vec<Edge>) {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs/rust-notes/0.9.128");
    let mut graph = load_graph(&dir).unwrap();
    graph.resolve_crate_imports(&SourceRoots::single(repo()));
    let mut nodes: Vec<_> = graph.nodes().cloned().collect();
    cairn_enrich::enrich(&SourceRoots::single(repo()), &mut nodes);
    let inferred = calls::infer(&SourceRoots::single(repo()), &nodes, graph.edges());
    (graph, inferred)
}

fn has(edges: &[Edge], s: &str, t: &str) -> Option<Edge> {
    edges
        .iter()
        .find(|e| e.source.as_str() == s && e.target.as_str() == t)
        .cloned()
}

#[test]
fn the_flow_traces_from_main_to_check_title() {
    let (mut graph, inferred) = graph();
    let main = NodeId::new("src_main_main");
    let leaf = NodeId::new("src_validate_check_title");
    let none = trace(&graph, &main, &leaf, true).unwrap();
    assert!(none.nodes.is_empty(), "graphify alone has no directed path");

    let added = graph.add_inferred_edges(inferred.clone());
    assert_eq!(added, inferred.len());
    let t = trace(&graph, &main, &leaf, true).unwrap();
    let ids: Vec<&str> = t.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "src_main_main",
            "src_app_handle_request",
            "src_router_dispatch",
            "src_handler_create_note",
            "src_service_noteservice_s_create",
            "src_store_memorystore_save",
            "src_validate_check_title",
        ]
    );
    // The two hops graphify misses are Cairn's, typed, at 0.8; the others
    // are graphify's own.
    for (i, e) in t.edges.iter().enumerate() {
        assert_eq!(e.relation.as_str(), "calls");
        assert_eq!(e.confidence, Confidence::Inferred);
        let ours = matches!(i, 3 | 4);
        assert_eq!(is_cairn_inferred(e), ours, "hop {i}: {e:?}");
        if ours {
            assert_eq!(e.score, Some(SCORE_TYPED));
            assert_eq!(e.context.as_deref(), Some(CONTEXT_TYPED));
        }
    }
    let weakest = t.weakest.expect("a weakest hop") as usize;
    assert!(
        is_cairn_inferred(&t.edges[weakest]),
        "the 0.8 hop is the weakest"
    );
}

#[test]
fn inferred_calls_on_rust_notes() {
    let (_, inferred) = graph();
    let typed = |s: &str, t: &str, line: u32| {
        let e = has(&inferred, s, t).unwrap_or_else(|| panic!("no {s} -> {t} in {inferred:#?}"));
        assert_eq!(
            (e.score, e.line),
            (Some(SCORE_TYPED), Some(line)),
            "{s} -> {t}"
        );
    };
    typed(
        "src_handler_create_note",
        "src_service_noteservice_s_create",
        10,
    );
    typed(
        "src_handler_show_note",
        "src_service_noteservice_s_fetch",
        18,
    );
    typed(
        "src_service_noteservice_s_create",
        "src_store_memorystore_save",
        16,
    );
    typed(
        "src_service_noteservice_s_fetch",
        "src_store_memorystore_load",
        20,
    );
    typed(
        "src_app_handle_request",
        "src_service_noteservice_s_with_store",
        8,
    );
    typed("src_app_handle_request", "src_store_memorystore_empty", 8);
    typed("src_main_main", "src_model_request_build", 5);
    // A test calls a constructor through the type.
    typed(
        "tests_flow_create_flow_reaches_the_store",
        "src_model_request_build",
        7,
    );
    // Nothing on std types (`title.trim()`, `self.notes.get(..)`).
    assert!(
        inferred
            .iter()
            .all(|e| e.target.as_str() != "src_store_memorystore_load"
                || e.source.as_str() == "src_service_noteservice_s_fetch")
    );
    // Each edge is Cairn's and new.
    for e in &inferred {
        assert!(
            is_cairn_inferred(e) && e.confidence == Confidence::Inferred,
            "{e:?}"
        );
    }
    let mut pairs: Vec<_> = inferred.iter().map(|e| (&e.source, &e.target)).collect();
    let n = pairs.len();
    pairs.sort();
    pairs.dedup();
    assert_eq!(pairs.len(), n, "one edge per caller and target");
}
