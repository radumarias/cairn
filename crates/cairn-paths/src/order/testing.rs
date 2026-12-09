//! The saved graphify outputs under `fixtures/graphs/`, for the order and the
//! generators to be tested on real graphs.

use std::path::PathBuf;

use cairn_graph::load::{Graph, parse_graph};
use serde_json::Value;

use crate::hierarchy::testing::Rng;

/// The graphify version the fixture graphs were saved with.
pub(crate) const GRAPHIFY_VERSION: &str = "0.9.128";

/// The fixture trees that have a saved graph.
pub(crate) const TREES: [&str; 3] = ["py-inventory", "rust-notes", "ts-shapes"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// The source tree of a fixture.
pub(crate) fn repo(tree: &str) -> PathBuf {
    root().join("repos").join(tree)
}

/// The saved `graph.json` of a fixture, as JSON.
pub(crate) fn graph_json(tree: &str) -> Value {
    let path = root()
        .join("graphs")
        .join(tree)
        .join(GRAPHIFY_VERSION)
        .join("graph.json");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_slice(&bytes).expect("a JSON graph")
}

/// The saved graph of a fixture.
pub(crate) fn graph(tree: &str) -> Graph {
    parse(&graph_json(tree))
}

/// The saved graph of a fixture with its nodes and edges in another order.
pub(crate) fn shuffled(tree: &str, seed: u64) -> Graph {
    let mut json = graph_json(tree);
    let mut rng = Rng(seed | 1);
    for key in ["nodes", "links"] {
        if let Some(Value::Array(list)) = json.get_mut(key) {
            rng.shuffle(list);
        }
    }
    parse(&json)
}

fn parse(json: &Value) -> Graph {
    parse_graph(json.to_string().as_bytes()).expect("a valid fixture graph")
}
