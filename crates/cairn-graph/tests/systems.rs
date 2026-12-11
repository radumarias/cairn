//! The merged graphs of the two fixture systems (`fixtures/graphs/system-*`):
//! what graphify 0.9.128's `merge-graphs` links between repositories, and what
//! it leaves as external stubs. Later multi-repository tasks rely on both.

use std::fs;
use std::path::Path;

use serde_json::Value;

fn merged(system: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/graphs")
        .join(system)
        .join("0.9.128/merged-graph.json");
    serde_json::from_str(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap()
}

fn items<'a>(g: &'a Value, key: &str) -> &'a [Value] {
    g[key].as_array().unwrap_or_else(|| panic!("no {key}"))
}

fn repo_of<'a>(g: &'a Value, id: &str) -> Option<&'a str> {
    items(g, "nodes")
        .iter()
        .find(|n| n["id"] == id)
        .and_then(|n| n["repo"].as_str())
}

fn cross_repo_edges(g: &Value) -> Vec<&Value> {
    items(g, "links")
        .iter()
        .filter(|l| l["context"] == "cross_repo")
        .collect()
}

#[test]
fn typescript_pair_has_one_cross_repo_call() {
    let g = merged("system-shapes");
    let edges = cross_repo_edges(&g);
    assert_eq!(edges.len(), 1, "{edges:?}");
    let e = edges[0];
    assert_eq!(e["relation"], "calls");
    let (from, to) = (e["source"].as_str().unwrap(), e["target"].as_str().unwrap());
    assert_eq!(repo_of(&g, from), Some("app"));
    assert_eq!(repo_of(&g, to), Some("lib"));
    assert!(from.starts_with("app::") && to.starts_with("lib::"));
}

#[test]
fn rust_pair_has_no_link_between_repositories_and_keeps_stubs() {
    let g = merged("system-notes");
    assert!(cross_repo_edges(&g).is_empty());
    // No edge of any relation joins a `core` node and a `cli` node.
    for l in items(&g, "links") {
        let a = repo_of(&g, l["source"].as_str().unwrap());
        let b = repo_of(&g, l["target"].as_str().unwrap());
        assert!(
            !matches!((a, b), (Some(x), Some(y)) if x != y),
            "edge between repositories: {l}"
        );
    }
    for stub in ["store", "memorystore", "create_note"] {
        let n = items(&g, "nodes")
            .iter()
            .find(|n| n["id"] == stub)
            .unwrap_or_else(|| panic!("no stub {stub}"));
        assert_eq!(n["external"], true, "{stub}");
        assert!(n.get("repo").is_none(), "{stub} has a repository");
    }
}

#[test]
fn same_relative_path_gives_distinct_prefixed_nodes() {
    let g = merged("system-notes");
    for id in ["core::src_validate", "cli::src_validate"] {
        let n = items(&g, "nodes").iter().find(|n| n["id"] == id).unwrap();
        assert_eq!(n["source_file"], "src/validate.rs");
    }
}
