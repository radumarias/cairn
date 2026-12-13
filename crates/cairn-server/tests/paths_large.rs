//! The first `GET /api/paths` on a graph of 50,000 nodes (#227).
//!
//! `large_first_paths_request_is_timed` is ignored by default: it builds a
//! synthetic Rust repository on disk and prints how long the first request
//! takes with and without the paths warmed in the background (the cold case
//! first, in its own process: the build is cached per snapshot). Run it with
//! `cargo test --release -p cairn-server --test paths_large -- --ignored --nocapture --test-threads 1 <name>`, one test at a
//! time (they share the process's cache).

mod common;

use std::fmt::Write as _;
use std::time::Instant;

use cairn_graph::load::parse_graph;
use cairn_server::{AppState, Snapshot, app};
use common::*;
use serde_json::{Value, json};

const FILES: usize = 800;
const PER_FILE: usize = 62;

/// A repository of `FILES` files with `PER_FILE` functions each (about 50,000
/// nodes with the file nodes), in 40 communities, with calls inside a file,
/// between neighbouring files and a few across the repository.
fn synthetic(root: &std::path::Path) -> Value {
    let mut nodes: Vec<Value> = Vec::new();
    let mut links: Vec<Value> = Vec::new();
    let id = |f: usize, i: usize| format!("m{f}_f{i}");
    for f in 0..FILES {
        let dir = format!("src/d{}", f / 20);
        std::fs::create_dir_all(root.join(&dir)).unwrap();
        let file = format!("{dir}/m{f}.rs");
        let mut text = String::new();
        let community = f * 40 / FILES;
        nodes.push(
            json!({"id": format!("file_m{f}"), "label": format!("m{f}.rs"),
            "source_file": file, "source_location": "L1", "community": community}),
        );
        for i in 0..PER_FILE {
            let line = 1 + i * 3;
            writeln!(text, "pub fn f{i}(x: u32) -> u32 {{\n    x + {i}\n}}").unwrap();
            nodes.push(json!({"id": id(f, i), "label": format!("f{i}()"),
                "source_file": file, "source_location": format!("L{line}"),
                "community": community}));
            links.push(json!({"source": format!("file_m{f}"), "target": id(f, i),
                "relation": "contains", "confidence": "EXTRACTED", "confidence_score": 1.0}));
            let targets = [
                (f, (i + 1) % PER_FILE),
                ((f + 1) % FILES, i),
                ((f * 7 + i * 13) % FILES, (i * 5) % PER_FILE),
            ];
            for (tf, ti) in targets {
                links.push(
                    json!({"source": id(f, i), "target": id(tf, ti), "relation": "calls",
                    "confidence": "EXTRACTED", "confidence_score": 1.0,
                    "source_file": file, "source_location": format!("L{}", line + 1)}),
                );
            }
        }
        std::fs::write(root.join(&file), text).unwrap();
    }
    json!({"directed": true, "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
           "nodes": nodes, "links": links})
}

fn state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("big");
    std::fs::create_dir_all(&root).unwrap();
    let t = Instant::now();
    let graph = parse_graph(synthetic(&root).to_string().as_bytes()).unwrap();
    let snapshot = Snapshot::build(&root, graph).unwrap();
    eprintln!(
        "{} nodes; snapshot built in {:.1?}",
        snapshot.graph().node_count(),
        t.elapsed()
    );
    (dir, AppState::new(root, snapshot))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement; builds 50,000 nodes"]
async fn large_first_paths_request_is_timed() {
    let (_dir, state) = state();
    let router = app(state.clone(), TOKEN, PORT, None).unwrap();
    let t = Instant::now();
    let (status, v) = get(&router, "/api/paths").await;
    eprintln!(
        "first GET /api/paths: {:.2?} ({status}, {} paths)",
        t.elapsed(),
        v["paths"].as_array().map_or(0, Vec::len)
    );
    let t = Instant::now();
    let _ = get(&router, "/api/paths").await;
    eprintln!("second GET /api/paths: {:.2?}", t.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement; builds 50,000 nodes"]
async fn large_first_paths_request_after_the_background_build() {
    let (_dir, state) = state();
    let router = app(state.clone(), TOKEN, PORT, None).unwrap();
    let t = Instant::now();
    cairn_server::routes::paths::warm_in_background(&state);
    while cairn_server::routes::paths::BUILDS.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    // Asks while the build runs: waits for it, never starts a second.
    let (status, _) = get(&router, "/api/paths").await;
    eprintln!(
        "warm build, first request answered after {:.2?} ({status})",
        t.elapsed()
    );
    let t = Instant::now();
    let _ = get(&router, "/api/paths").await;
    eprintln!("next request: {:.2?}", t.elapsed());
}
