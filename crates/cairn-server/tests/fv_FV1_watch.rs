//! Counterexamples of the TLA+ model in `verification/tla/watch/`, replayed
//! against the real code: the watch loop, the router and a fake graphify.
//! A test whose bug is still open is gated on `CAIRN_FV_BUGS=1` with the
//! number of its bug issue.
//!
//! The tests of the retry after a failure (#256) run in tokio's paused time,
//! so their waits of up to a minute take no real time. The watcher's events
//! come from a real `notify` thread, which paused time does not wait for:
//! after each file change the test blocks its runtime for a moment of real
//! time ([`settle`]), so every event is queued before the loop next runs.
#![cfg(unix)]

mod common;
mod multi;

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
use serde_json::Value;
use tempfile::TempDir;
use tokio::time::Instant;
use tower::ServiceExt;

/// A graphify whose `update` copies `next-graph.json` (beside it) over the
/// graph. With `fail_first`, its first run fails, as a timeout would.
fn fake_engine(dir: &Path, fail_first: bool) -> Engine {
    flaky_engine(dir, u32::from(fail_first))
}

/// [`fake_engine`] whose first `fail_runs` runs fail. It counts its runs in
/// `runs` beside it. While a file `slow` is beside it, a run takes 2 s.
fn flaky_engine(dir: &Path, fail_runs: u32) -> Engine {
    let fail = format!(
        "if [ -f \"$here/slow\" ]; then sleep 2; fi\n\
         if [ \"$n\" -le {fail_runs} ]; then echo 'graphify timed out' >&2; exit 1; fi"
    );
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

/// Model property `Fresh` (README, bug #256). Trace: a file changes; the
/// refresh starts; graphify fails once; UpdateFailed. Nothing else changes.
/// The model expects a refresh to cover the change eventually; before the
/// fix the loop waited for another change, so the old graph was served for
/// good. In real time: the retry comes 1 s after the failure.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_refresh_runs_again_without_another_change() {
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

/// How many runs `flaky_engine` made.
fn runs(dir: &Path) -> u32 {
    fs::read_to_string(dir.join("runs"))
        .map(|n| n.trim().parse().unwrap())
        .unwrap_or(0)
}

/// Lets the watcher's `notify` thread queue the events of a file change. It
/// blocks the (paused, single-threaded) runtime on purpose: no task runs and
/// no virtual time passes meanwhile.
fn settle() {
    std::thread::sleep(Duration::from_millis(300));
}

/// The next event in paused time, and the virtual instant it came at. A
/// retry may wait a minute, so the limit is long; it costs no real time.
async fn timed(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> (Event, Instant) {
    let ev = tokio::time::timeout(Duration::from_secs(600), rx.recv())
        .await
        .expect("no event in ten minutes")
        .unwrap();
    (ev, Instant::now())
}

async fn started_at(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> (Vec<String>, Instant) {
    match timed(rx).await {
        (Event::UpdateStarted { files }, at) => (files, at),
        (ev, _) => panic!("expected update_started, got {ev:?}"),
    }
}

async fn failed_at(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> Instant {
    match timed(rx).await {
        (Event::UpdateFailed { .. }, at) => at,
        (ev, _) => panic!("expected update_failed, got {ev:?}"),
    }
}

/// `got` is `want`, give or take the timer's millisecond.
fn assert_wait(got: Duration, want: Duration) {
    assert!(
        got >= want && got < want + Duration::from_millis(10),
        "waited {got:?}, expected {want:?}"
    );
}

/// #256: a graphify that fails every time is retried by itself, 1 s after
/// the first failure, then 2, 4, 8, 16 and 32 s, then once a minute: never
/// more often than once a second, and 14 retries in the first ten minutes.
/// Each retry is one UpdateStarted and one UpdateFailed.
#[tokio::test(start_paused = true)]
async fn a_failing_graphify_is_retried_less_and_less_often() {
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    write_next_graph(bin.path());
    let mut rx = fx.state.events().subscribe();
    let engine = flaky_engine(bin.path(), u32::MAX);
    let _watch = spawn_with(fx.state.clone(), engine, config()).unwrap();
    settle();

    edit(&fx.root);
    settle();
    let (files, _) = started_at(&mut rx).await;
    assert!(files.iter().any(|f| f == "src/validate.rs"), "{files:?}");
    let first = failed_at(&mut rx).await;
    let mut last = first;
    let mut waits = Vec::new();
    loop {
        let (files, at) = started_at(&mut rx).await;
        if at - first > Duration::from_secs(600) {
            break;
        }
        // `files` is what changed since the last UpdateStarted: nothing.
        assert!(files.is_empty(), "{files:?}");
        waits.push(at - last);
        last = failed_at(&mut rx).await;
    }
    let want = [1, 2, 4, 8, 16, 32, 60, 60, 60, 60, 60, 60, 60, 60];
    assert_eq!(waits.len(), want.len(), "{waits:?}");
    for (got, want) in waits.iter().zip(want) {
        assert_wait(*got, Duration::from_secs(want));
    }
    // The first run, 14 retries, and the one just after the window.
    failed_at(&mut rx).await;
    assert_eq!(runs(bin.path()), 16);
    assert_eq!(served_span(&fx.router).await, 6);
}

/// #256: the retry stops once a refresh succeeds; nothing runs after it
/// until the next change.
#[tokio::test(start_paused = true)]
async fn the_retry_stops_once_the_graph_is_current() {
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    write_next_graph(bin.path());
    let mut rx = fx.state.events().subscribe();
    let _watch = spawn_with(fx.state.clone(), flaky_engine(bin.path(), 1), config()).unwrap();
    settle();

    edit(&fx.root);
    settle();
    started_at(&mut rx).await;
    let failed = failed_at(&mut rx).await;
    let (_, again) = started_at(&mut rx).await;
    assert_wait(again - failed, Duration::from_secs(1));
    assert!(matches!(timed(&mut rx).await.0, Event::GraphUpdated { .. }));
    assert_eq!(served_span(&fx.router).await, 9);

    let quiet = tokio::time::timeout(Duration::from_secs(3600), rx.recv()).await;
    assert!(quiet.is_err(), "unexpected event: {quiet:?}");
    assert_eq!(runs(bin.path()), 2);
}

/// #256: a change during a retry's wait is not held back by the backoff: it
/// starts the usual debounce, and the wait after its failure is back to 1 s.
#[tokio::test(start_paused = true)]
async fn a_new_change_puts_the_retry_wait_back_to_one_second() {
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    write_next_graph(bin.path());
    let mut rx = fx.state.events().subscribe();
    let engine = flaky_engine(bin.path(), u32::MAX);
    let _watch = spawn_with(fx.state.clone(), engine, config()).unwrap();
    settle();

    edit(&fx.root);
    settle();
    started_at(&mut rx).await;
    let mut last = failed_at(&mut rx).await;
    for want in [1, 2, 4] {
        let (_, at) = started_at(&mut rx).await;
        assert_wait(at - last, Duration::from_secs(want));
        last = failed_at(&mut rx).await;
    }
    // The next retry would come 8 s from now. A file changes.
    fs::write(fx.root.join("src/new.rs"), "pub fn x() {}\n").unwrap();
    settle();
    let (files, at) = started_at(&mut rx).await;
    assert_wait(at - last, config().debounce);
    assert!(files.iter().any(|f| f == "src/new.rs"), "{files:?}");
    last = failed_at(&mut rx).await;
    let (_, at) = started_at(&mut rx).await;
    assert_wait(at - last, Duration::from_secs(1));
}

/// #256: a retry waits at least as long as the failed refresh took, so a
/// graphify that times out every time runs at most half the time (with the
/// 300 s default timeout: 300 s of graphify, then 300 s of quiet).
#[tokio::test(start_paused = true)]
async fn a_slow_failure_waits_as_long_as_it_took() {
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    write_next_graph(bin.path());
    fs::write(bin.path().join("slow"), "").unwrap();
    let mut rx = fx.state.events().subscribe();
    let engine = flaky_engine(bin.path(), u32::MAX);
    let _watch = spawn_with(fx.state.clone(), engine, config()).unwrap();
    settle();

    edit(&fx.root);
    settle();
    let (_, started) = started_at(&mut rx).await;
    // The run takes 2 s of real time; let 100 s of virtual time pass
    // meanwhile, as a graphify that times out would.
    tokio::time::advance(Duration::from_secs(100)).await;
    let failed = failed_at(&mut rx).await;
    assert_wait(failed - started, Duration::from_secs(100));
    fs::remove_file(bin.path().join("slow")).unwrap();
    let (_, again) = started_at(&mut rx).await;
    assert_wait(again - failed, Duration::from_secs(100));
    // The next failure was quick: the backoff (2 s) applies again.
    let failed = failed_at(&mut rx).await;
    let (_, again) = started_at(&mut rx).await;
    assert_wait(again - failed, Duration::from_secs(2));
}

/// A graphify for a system that logs its calls to `calls.log` beside itself.
/// `update <dir>` fails once while a file `fail-<basename of dir>` is beside
/// it (and removes that file); otherwise it adds a byte to the member's
/// graph. `merge-graphs` writes `next-merged.json` to its `--out` path.
const SYSTEM_FAKE: &str = r#"#!/bin/sh
here="$(dirname "$0")"
echo "$*" >> "$here/calls.log"
case "$1" in
  update)
    flag="$here/fail-$(basename "$2")"
    if [ -f "$flag" ]; then rm "$flag"; echo "cannot parse $2/src/main.rs" >&2; exit 1; fi
    printf ' ' >> graphify-out/graph.json ;;
  merge-graphs)
    out=""; prev=""
    for a in "$@"; do
      if [ "$prev" = "--out" ]; then out="$a"; fi
      prev="$a"
    done
    cp "$here/next-merged.json" "$out" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

/// #256 in a system: `cli` and `core` change in one window, graphify fails
/// for `cli` only, nothing is merged. The retry, with no other change, runs
/// graphify for `cli` alone (the graph of `core` is already current on
/// disk), merges both and serves both changes.
#[tokio::test(start_paused = true)]
async fn in_a_system_the_retry_runs_the_failed_member_and_merges_all() {
    const ADDED: &str = "cli::src_main_added";
    let sys = multi::notes();
    let bin = TempDir::new().unwrap();
    let mut merged = multi::notes_merged_graph();
    merged["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": ADDED, "label": "added()", "file_type": "code", "source_file": "src/main.rs",
            "source_location": "L16", "repo": "cli", "local_id": "src_main_added", "community": 0
        }));
    fs::write(bin.path().join("next-merged.json"), merged.to_string()).unwrap();
    fs::write(bin.path().join("fail-app-dir"), "").unwrap();
    let engine = Engine {
        bin: write_script(bin.path(), "graphify", SYSTEM_FAKE),
        version: Version(0, 9, 128),
        warning: None,
    };
    let mut rx = sys.state.events().subscribe();
    let _watch = spawn_with(sys.state.clone(), engine, config()).unwrap();
    settle();
    let calls = || -> Vec<String> {
        fs::read_to_string(bin.path().join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    };
    let has_added = || async {
        let (status, _) = get(&sys.router, &format!("/api/node?id={ADDED}")).await;
        status == axum::http::StatusCode::OK
    };

    for (member, file) in [("cli", "src/main.rs"), ("core", "src/lib.rs")] {
        let path = sys.root(member).join(file);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("// edited\n{text}")).unwrap();
    }
    settle();
    started_at(&mut rx).await;
    let failed = failed_at(&mut rx).await;
    let first = calls();
    assert_eq!(first.len(), 2, "{first:?}");
    assert!(first.iter().all(|c| c.starts_with("update ")), "{first:?}");
    assert!(!has_added().await);
    fs::remove_file(bin.path().join("calls.log")).unwrap();

    let (files, at) = started_at(&mut rx).await;
    assert_wait(at - failed, Duration::from_secs(1));
    assert!(files.is_empty(), "{files:?}");
    assert!(matches!(timed(&mut rx).await.0, Event::GraphUpdated { .. }));
    let again = calls();
    let updates: Vec<&String> = again.iter().filter(|c| c.starts_with("update ")).collect();
    assert_eq!(updates.len(), 1, "{again:?}");
    assert!(
        updates[0].trim_end_matches('/').ends_with("app-dir"),
        "{again:?}"
    );
    assert!(
        again.iter().any(|c| c.starts_with("merge-graphs")),
        "{again:?}"
    );
    assert!(has_added().await);

    let quiet = tokio::time::timeout(Duration::from_secs(3600), rx.recv()).await;
    assert!(quiet.is_err(), "unexpected event: {quiet:?}");
}

/// Model property `TabsFresh` (README, bug 2). Trace: a tab opens; its
/// first load reads the snapshot; a refresh swaps the snapshot and sends
/// GraphUpdated; only then does the tab's event stream connect. The stream
/// carries nothing about the update it missed, and `connect` in
/// `ui/src/lib/live/live.svelte.ts` reloads on every open but the first, so
/// the tab shows the old graph until some later update.
///
/// The server half is the real router; the tab's rule is transcribed from
/// live.svelte.ts (lines 38 to 48 and 54 to 58 at ca073a8).
#[tokio::test(flavor = "multi_thread")]
async fn a_tab_whose_stream_opens_after_an_update_shows_the_latest_graph() {
    // Reproduces open bug #258, so it fails until the fix lands. CI runs ignored
    // tests, so it is gated on CAIRN_FV_BUGS=1 instead of `#[ignore]`.
    if std::env::var_os("CAIRN_FV_BUGS").is_none() {
        eprintln!("skipped: reproduces open bug #258; set CAIRN_FV_BUGS=1 to run it");
        return;
    }
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    write_next_graph(bin.path());
    let mut rx = fx.state.events().subscribe();
    let _watch = spawn_with(fx.state.clone(), fake_engine(bin.path(), false), config()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    // The tab's first load (the open view's requests).
    let mut tab_view = served_span(&fx.router).await;
    assert_eq!(tab_view, 6);

    // A refresh completes before the tab's EventSource reaches the server.
    edit(&fx.root);
    assert!(matches!(next(&mut rx).await, Event::UpdateStarted { .. }));
    assert!(matches!(next(&mut rx).await, Event::GraphUpdated { .. }));
    assert_eq!(served_span(&fx.router).await, 9);

    // The tab's EventSource connects: GET /api/events.
    let req = Request::get(format!("/{TOKEN}/api/events"))
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .body(Body::empty())
        .unwrap();
    let res = fx.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    // `open` fires. live.svelte.ts: the first open does not reload.
    let first_open = true;
    let mut reload = !first_open;
    // Whatever the stream sends in the next second (keep-alive is every 15 s).
    let mut body = res.into_body();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    while let Ok(Some(Ok(frame))) = tokio::time::timeout_at(deadline, body.frame()).await {
        if let Some(data) = frame.data_ref() {
            let text = String::from_utf8_lossy(data);
            reload |= text.contains("event: graph_updated") && changed_any(&text);
        }
    }
    if reload {
        tab_view = served_span(&fx.router).await;
    }
    assert_eq!(
        tab_view,
        served_span(&fx.router).await,
        "the tab shows the graph from before the update it missed"
    );
}

/// Whether a `graph_updated` frame lists any changed node.
fn changed_any(frame: &str) -> bool {
    frame
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter_map(|d| serde_json::from_str::<Value>(d).ok())
        .any(|v| v["changed"].as_array().is_some_and(|c| !c.is_empty()))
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
