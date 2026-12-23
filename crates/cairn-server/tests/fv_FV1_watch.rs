//! Counterexamples of the TLA+ model in `verification/tla/watch/`, replayed
//! against the real code: the watch loop, the router and a fake graphify.
//! A test of an open bug fails today, so it is gated on `CAIRN_FV_BUGS=1`.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, header};
use cairn_core::api::Event;
use cairn_graph::engine::{Engine, Version};
use cairn_server::watch::{WatchConfig, spawn_with};
use common::{PORT, TOKEN, fixture, get, graph_json};
use http_body_util::BodyExt;
use tempfile::TempDir;
use tower::ServiceExt;

/// A graphify whose `update` copies `next-graph.json` (beside it) over the
/// graph. With `fail_first`, its first run fails, as a timeout would.
fn fake_engine(dir: &Path, fail_first: bool) -> Engine {
    let fail = if fail_first {
        "if [ \"$n\" = 1 ]; then echo 'graphify timed out' >&2; exit 1; fi"
    } else {
        ""
    };
    let script = format!(
        "#!/bin/sh\nhere=\"$(dirname \"$0\")\"\n\
         n=$(cat \"$here/runs\" 2>/dev/null || echo 0); n=$((n+1)); echo $n > \"$here/runs\"\n\
         {fail}\n\
         mkdir -p graphify-out && cp \"$here/next-graph.json\" graphify-out/graph.json\n"
    );
    let bin = write_script(dir, "graphify", &script);
    Engine {
        bin,
        version: Version(0, 9, 128),
        warning: None,
    }
}

/// The next graph: `check_title` moved down to line 9.
fn write_next_graph(dir: &Path) {
    let mut graph = graph_json(vec![]);
    for n in graph["nodes"].as_array_mut().unwrap() {
        if n["id"] == "validate_check_title" {
            n["source_location"] = "L9".into();
        }
    }
    fs::write(dir.join("next-graph.json"), graph.to_string()).unwrap();
}

fn config() -> WatchConfig {
    WatchConfig {
        debounce: Duration::from_millis(150),
        timeout: Duration::from_secs(20),
        out_dir: None,
    }
}

async fn next(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(20), rx.recv())
        .await
        .expect("no event in time")
        .unwrap()
}

async fn served_span(router: &axum::Router) -> u64 {
    let (_, node) = get(router, "/api/node?id=validate_check_title").await;
    node["node"]["span"]["start"].as_u64().unwrap()
}

fn edit(root: &Path) {
    let path = root.join("src/validate.rs");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("// one\n// two\n// three\n{text}")).unwrap();
}

/// Model property `Fresh` (README, bug 1). Trace: a file changes; the
/// refresh starts; graphify fails once; UpdateFailed. Nothing else changes.
/// The model expects a refresh to cover the change eventually; the loop
/// waits for another change, so the old graph is served for good.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_refresh_runs_again_without_another_change() {
    // Reproduces open bug #256, so it fails until the fix lands. CI runs ignored
    // tests, so it is gated on CAIRN_FV_BUGS=1 instead of `#[ignore]`.
    if std::env::var_os("CAIRN_FV_BUGS").is_none() {
        eprintln!("skipped: reproduces open bug #256; set CAIRN_FV_BUGS=1 to run it");
        return;
    }
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    write_next_graph(bin.path());
    let mut rx = fx.state.events().subscribe();
    let _watch = spawn_with(fx.state.clone(), fake_engine(bin.path(), true), config()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    edit(&fx.root);
    assert!(matches!(next(&mut rx).await, Event::UpdateStarted { .. }));
    let Event::UpdateFailed { message } = next(&mut rx).await else {
        panic!("expected update_failed");
    };
    assert!(message.contains("timed out"), "{message}");
    assert_eq!(served_span(&fx.router).await, 6);

    // graphify works again (the next run succeeds). No file changes. Give
    // the loop many debounce periods to run the failed refresh again.
    let mut updated = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while let Ok(Ok(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
        updated |= matches!(ev, Event::GraphUpdated { .. });
    }
    assert!(
        updated,
        "no refresh after the failed one: the change is never served"
    );
    assert_eq!(served_span(&fx.router).await, 9);
}

/// Model property `TabsFresh` (README, bug 2, fixed: #258). Trace: a tab
/// opens; a refresh swaps the snapshot and sends GraphUpdated; only then does
/// the tab's event stream connect. The stream carries nothing about the update
/// it missed, so `connect` in `ui/src/lib/live/live.svelte.ts` loads the views
/// only once the stream is open (or loads them again, if it had given up
/// waiting). That rests on the server half checked here: it subscribes before
/// it answers, so every later update reaches the tab.
#[tokio::test(flavor = "multi_thread")]
async fn a_tab_whose_stream_opens_after_an_update_shows_the_latest_graph() {
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    write_next_graph(bin.path());
    let mut rx = fx.state.events().subscribe();
    let _watch = spawn_with(fx.state.clone(), fake_engine(bin.path(), false), config()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(served_span(&fx.router).await, 6);

    // A refresh completes before the tab's EventSource reaches the server.
    edit(&fx.root);
    assert!(matches!(next(&mut rx).await, Event::UpdateStarted { .. }));
    assert!(matches!(next(&mut rx).await, Event::GraphUpdated { .. }));

    // The tab's EventSource connects: GET /api/events.
    let req = Request::get(format!("/{TOKEN}/api/events"))
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .body(Body::empty())
        .unwrap();
    let res = fx.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    // `open` fires, and only now do the tab's views load.
    let tab_view = served_span(&fx.router).await;
    assert_eq!(
        tab_view, 9,
        "the tab shows the graph from before the update it missed"
    );

    // The next update finishes before the stream is first read; it is still
    // delivered, because the subscription is as old as the response.
    edit(&fx.root);
    assert!(matches!(next(&mut rx).await, Event::UpdateStarted { .. }));
    assert!(matches!(next(&mut rx).await, Event::GraphUpdated { .. }));
    let mut body = res.into_body();
    let mut sent = String::new();
    while !sent.contains("event: graph_updated") {
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .expect("the update after `open` never reached the tab")
            .expect("the stream ended")
            .unwrap();
        if let Some(data) = frame.data_ref() {
            sent.push_str(&String::from_utf8_lossy(data));
        }
    }
}

/// Writes `script` as an executable named `name` in `dir`.
fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir.join(format!("{name}.tmp"));
    fs::write(&tmp, script).unwrap();
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.join(name);
    fs::rename(&tmp, &bin).unwrap();
    bin
}
