//! The paths are built in the background, at start and after each live
//! refresh, so that a request finds them done (#227). One test only: it reads
//! a process-wide counter.

mod common;

use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use cairn_core::api::Event;
use cairn_graph::load::parse_graph;
use cairn_server::Snapshot;
use cairn_server::routes::paths::{BUILDS, warm_in_background};
use common::*;

async fn builds_after(n: usize) -> usize {
    let start = Instant::now();
    while BUILDS.load(Relaxed) <= n {
        assert!(start.elapsed() < Duration::from_secs(20), "no build");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    BUILDS.load(Relaxed)
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_are_built_before_the_first_request_and_again_after_a_refresh() {
    let f = fixture(vec![]);
    assert_eq!(BUILDS.load(Relaxed), 0);
    warm_in_background(&f.state);
    let n = builds_after(0).await;
    assert_eq!(n, 1);

    // The request finds them done.
    let (_, v) = get(&f.router, "/api/paths").await;
    assert!(!v["paths"].as_array().unwrap().is_empty());
    assert_eq!(BUILDS.load(Relaxed), 1, "the request built them again");

    // A refresh swaps the snapshot and says so; the new one is built at once.
    let graph = parse_graph(graph_json(vec![]).to_string().as_bytes()).unwrap();
    f.state
        .replace_snapshot(Snapshot::build(&f.root, graph).unwrap());
    f.state
        .events()
        .send(Event::GraphUpdated { changed: vec![] })
        .unwrap();
    assert_eq!(builds_after(1).await, 2);
    let (_, v) = get(&f.router, "/api/paths").await;
    assert!(!v["paths"].as_array().unwrap().is_empty());
    assert_eq!(BUILDS.load(Relaxed), 2, "the request built them again");
}
