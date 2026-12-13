//! Live refresh of a system: the `system-notes` fixture and a fake graphify
//! that logs its arguments. On Windows the fake graphify runs under Git for
//! Windows' `sh`.
#![cfg(any(unix, windows))]

mod common;
mod multi;

use std::fs;
use std::path::Path;
use std::time::Duration;

use axum::http::StatusCode;
use cairn_core::api::Event;
use cairn_graph::engine::{Engine, Version};
use cairn_server::watch::{WatchConfig, WatchHandle, spawn_with};
use common::get;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

/// Logs every call to `calls.log` beside itself. `update` (run in the
/// member's directory) adds a byte to the member's graph, so its staged copy
/// changes; `merge-graphs` writes `next-merged.json` (beside itself) to the
/// `--out` path. A file `fail-update` or `fail-merge` beside it makes that
/// command fail; the update's error names the directory it was given.
const FAKE: &str = r#"#!/bin/sh
here="$(dirname "$0")"
echo "$*" >> "$here/calls.log"
case "$1" in
  update)
    if [ -f "$here/fail-update" ]; then echo "cannot parse $2/src/main.rs" >&2; exit 1; fi
    printf ' ' >> graphify-out/graph.json ;;
  merge-graphs)
    if [ -f "$here/fail-merge" ]; then echo "merge exploded" >&2; exit 1; fi
    out=""; prev=""
    for a in "$@"; do
      if [ "$prev" = "--out" ]; then out="$a"; fi
      prev="$a"
    done
    cp "$here/next-merged.json" "$out" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

struct Bench {
    sys: multi::System,
    bin: TempDir,
    rx: Receiver<Event>,
    _watch: WatchHandle,
}

impl Bench {
    /// Every call the fake graphify got, one per line.
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.bin.path().join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    async fn next(&mut self) -> Event {
        tokio::time::timeout(Duration::from_secs(30), self.rx.recv())
            .await
            .expect("no event in time")
            .unwrap()
    }

    /// No event for `wait`.
    async fn quiet(&mut self, wait: Duration) {
        if let Ok(ev) = tokio::time::timeout(wait, self.rx.recv()).await {
            panic!("unexpected event: {ev:?}");
        }
    }
}

/// A node the next merged graph has and the served one does not.
const ADDED: &str = "cli::src_main_added";

/// The merged graph with [`ADDED`] in `cli`.
fn next_merged() -> Value {
    let mut graph = multi::notes_merged_graph();
    graph["nodes"].as_array_mut().unwrap().push(json!({
        "id": ADDED, "label": "added()", "file_type": "code", "source_file": "src/main.rs",
        "source_location": "L16", "repo": "cli", "local_id": "src_main_added", "community": 0
    }));
    graph
}

async fn start(debounce_ms: u64, fail: Option<&str>) -> Bench {
    let sys = multi::notes();
    let bin = TempDir::new().unwrap();
    // Outside the watched roots. Until the test starts, a merge writes the
    // served graph again.
    let next = bin.path().join("next-merged.json");
    fs::write(&next, multi::notes_merged_graph().to_string()).unwrap();
    let engine = Engine {
        bin: multi::write_script(bin.path(), "graphify", FAKE),
        version: Version(0, 9, 128),
        warning: None,
    };
    let config = WatchConfig {
        debounce: Duration::from_millis(debounce_ms),
        timeout: Duration::from_secs(20),
        out_dir: None,
    };
    let rx = sys.state.events().subscribe();
    let watch = spawn_with(sys.state.clone(), engine, config).unwrap();
    let mut b = Bench {
        sys,
        bin,
        rx,
        _watch: watch,
    };
    // FSEvents on macOS can report the fixture's copy, made just before the
    // watcher started. Let any such refresh run out (it succeeds and serves
    // the same graph, so no member is left to run again), then forget it.
    tokio::time::sleep(Duration::from_millis(300)).await;
    loop {
        match tokio::time::timeout(Duration::from_millis(500), b.rx.recv()).await {
            Ok(Ok(Event::UpdateStarted { .. })) => {
                let done = b.next().await;
                assert!(matches!(done, Event::GraphUpdated { .. }), "{done:?}");
            }
            Ok(Ok(_)) => {}
            _ => break,
        }
    }
    let _ = fs::remove_file(b.bin.path().join("calls.log"));
    fs::write(&next, next_merged().to_string()).unwrap();
    if let Some(flag) = fail {
        fs::write(b.bin.path().join(flag), "").unwrap();
    }
    b
}

fn edit(root: &Path, file: &str) {
    let path = root.join(file);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("// edited\n{text}")).unwrap();
}

/// `files` lists each of `expected`, and nothing else but the directories
/// that hold them: Windows also reports the directory of a changed file.
fn assert_files(files: &[String], expected: &[&str]) {
    for e in expected {
        assert!(files.iter().any(|f| f == e), "{e} not in {files:?}");
    }
    for f in files {
        let holds = |e: &&str| *e == f || e.starts_with(&format!("{f}/"));
        assert!(expected.iter().any(holds), "{f} in {files:?}");
    }
}

fn ends_with_dir(line: &str, dir: &str) -> bool {
    line.trim_end_matches(['/', '\\']).ends_with(dir)
}

/// Whether the served graph has the node [`ADDED`].
async fn has_added(router: &axum::Router) -> bool {
    let (status, _) = get(router, &format!("/api/node?id={ADDED}")).await;
    status == StatusCode::OK
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_in_one_member_updates_that_member_only_then_merges_and_swaps() {
    let mut b = start(150, None).await;
    assert!(!has_added(&b.sys.router).await);
    let cli = b.sys.root("cli").to_path_buf();
    edit(&cli, "src/validate.rs");

    let Event::UpdateStarted { files } = b.next().await else {
        panic!("expected update_started");
    };
    assert_files(&files, &["cli/src/validate.rs"]);
    let Event::GraphUpdated { changed } = b.next().await else {
        panic!("expected graph_updated");
    };
    assert!(changed.iter().any(|id| id.as_str() == ADDED), "{changed:?}");
    assert!(
        changed.iter().all(|id| id.as_str().contains("::")),
        "{changed:?}"
    );

    let calls = b.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].starts_with("update "), "{calls:?}");
    assert!(ends_with_dir(&calls[0], "app-dir"), "{calls:?}");
    assert!(calls[1].starts_with("merge-graphs "), "{calls:?}");
    // Staged: the member's graph, as graphify left it, copied under its name.
    let staged = b
        .sys
        .home
        .join(".cairn/system/graphs/cli/graphify-out/graph.json");
    assert_eq!(
        fs::read(staged).unwrap(),
        fs::read(cli.join("graphify-out/graph.json")).unwrap()
    );
    // Swapped: the new graph is served, and the system is still one.
    assert!(has_added(&b.sys.router).await);
    let (_, repo) = get(&b.sys.router, "/api/repo").await;
    assert_eq!(repo["name"], "notes");
    assert_eq!(repo["repos"].as_array().unwrap().len(), 2);

    // What graphify and the merge wrote starts no other update.
    b.quiet(Duration::from_millis(800)).await;
    assert_eq!(b.calls().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_failed_merge_the_changed_member_runs_again() {
    let mut b = start(150, Some("fail-merge")).await;
    let (cli, core) = (
        b.sys.root("cli").to_path_buf(),
        b.sys.root("core").to_path_buf(),
    );
    edit(&cli, "src/main.rs");
    assert!(matches!(b.next().await, Event::UpdateStarted { .. }));
    assert!(matches!(b.next().await, Event::UpdateFailed { .. }));

    // The graph graphify wrote for `cli` may be what the merge refused: it
    // runs again with the next change, wherever that is.
    fs::remove_file(b.bin.path().join("fail-merge")).unwrap();
    fs::remove_file(b.bin.path().join("calls.log")).unwrap();
    edit(&core, "src/lib.rs");
    assert!(matches!(b.next().await, Event::UpdateStarted { .. }));
    assert!(matches!(b.next().await, Event::GraphUpdated { .. }));
    let calls = b.calls();
    let updates: Vec<&String> = calls.iter().filter(|c| c.starts_with("update ")).collect();
    assert_eq!(updates.len(), 2, "{calls:?}");
    assert!(
        updates.iter().any(|c| ends_with_dir(c, "app-dir")),
        "{calls:?}"
    );
    assert!(has_added(&b.sys.router).await);
}

/// The live refresh rebuilds from what the previous snapshot parsed; what it
/// serves is what a full build of the new merged graph gives (#226).
#[tokio::test(flavor = "multi_thread")]
async fn the_refreshed_snapshot_equals_a_full_build() {
    let mut b = start(150, None).await;
    for round in 0..2 {
        // A body that grows (spans, branches) in one member; the other is
        // untouched and its files come from the cache.
        let path = b.sys.root("core").join("src/validate.rs");
        let text = fs::read_to_string(&path).unwrap().replace(
            "    let t = title.trim();\n",
            "    let t = title.trim();\n    if t.len() == 3 || t.is_empty() {\n        return Ok(());\n    }\n",
        );
        fs::write(&path, format!("// round {round}\n{text}")).unwrap();
        assert!(matches!(b.next().await, Event::UpdateStarted { .. }));
        let done = b.next().await;
        assert!(matches!(done, Event::GraphUpdated { .. }), "{done:?}");
        let served = b.sys.state.snapshot();
        let full = multi::fresh_build(&b.sys, "notes", served.roots().clone());
        multi::assert_same(&served, &full);
        assert_eq!(served.files_parsed(), 1, "only the edited file");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_in_two_members_in_one_window_merge_once() {
    let mut b = start(600, None).await;
    let (cli, core) = (
        b.sys.root("cli").to_path_buf(),
        b.sys.root("core").to_path_buf(),
    );
    edit(&core, "src/lib.rs");
    edit(&cli, "src/main.rs");

    let Event::UpdateStarted { files } = b.next().await else {
        panic!("expected update_started");
    };
    assert_files(&files, &["cli/src/main.rs", "core/src/lib.rs"]);
    assert!(matches!(b.next().await, Event::GraphUpdated { .. }));
    let calls = b.calls();
    let updates: Vec<&String> = calls.iter().filter(|c| c.starts_with("update ")).collect();
    assert_eq!(updates.len(), 2, "{calls:?}");
    assert!(
        updates.iter().any(|c| ends_with_dir(c, "app-dir")),
        "{calls:?}"
    );
    assert!(
        updates.iter().any(|c| ends_with_dir(c, "lib-dir")),
        "{calls:?}"
    );
    let merges = calls
        .iter()
        .filter(|c| c.starts_with("merge-graphs "))
        .count();
    assert_eq!(merges, 1, "{calls:?}");
    assert!(
        calls.last().unwrap().starts_with("merge-graphs "),
        "{calls:?}"
    );
    // Both staged copies are the members' current graphs.
    for (name, root) in [("cli", &cli), ("core", &core)] {
        let staged = b.sys.home.join(format!(
            ".cairn/system/graphs/{name}/graphify-out/graph.json"
        ));
        assert_eq!(
            fs::read(staged).unwrap(),
            fs::read(root.join("graphify-out/graph.json")).unwrap(),
            "{name}"
        );
    }
}

/// `UpdateFailed` names the member and no directory; the old graph stays.
async fn fails_and_keeps(flag: &str, said: &str) {
    let mut b = start(150, Some(flag)).await;
    let cli = b.sys.root("cli").to_path_buf();
    edit(&cli, "src/main.rs");

    assert!(matches!(b.next().await, Event::UpdateStarted { .. }));
    let Event::UpdateFailed { message } = b.next().await else {
        panic!("expected update_failed");
    };
    assert!(message.contains("`cli`"), "{message}");
    assert!(message.contains(said), "{message}");
    let tmp = b.sys.dir.path().to_string_lossy().into_owned();
    for dir in [
        cli.to_string_lossy().into_owned(),
        b.sys.home.to_string_lossy().into_owned(),
        tmp.clone(),
        tmp.replace('\\', "/"),
        "app-dir".to_owned(),
    ] {
        assert!(!message.contains(&dir), "{dir} in {message}");
    }
    assert!(!has_added(&b.sys.router).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_update_keeps_the_previous_snapshot() {
    fails_and_keeps("fail-update", "cannot parse cli/src/main.rs").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_merge_keeps_the_previous_snapshot() {
    fails_and_keeps("fail-merge", "merge exploded").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_and_graphify_output_never_start_an_update() {
    let mut b = start(150, None).await;
    let derived = b.sys.home.join(".cairn/system");
    fs::write(derived.join("scratch.json"), "{}").unwrap();
    fs::write(derived.join("merged-graph.json"), "{}").unwrap();
    for (_, root) in b.sys.members.clone() {
        fs::write(root.join("graphify-out/graph.json.tmp"), "{}").unwrap();
        fs::write(root.join("graphify-out/manifest.json"), "{}").unwrap();
        fs::create_dir_all(root.join(".cairn")).unwrap();
        fs::write(root.join(".cairn/x"), "").unwrap();
    }
    b.quiet(Duration::from_millis(800)).await;
    assert!(b.calls().is_empty(), "{:?}", b.calls());

    // A real change still does.
    edit(b.sys.root("core"), "src/store.rs");
    let Event::UpdateStarted { files } = b.next().await else {
        panic!("expected update_started");
    };
    assert_files(&files, &["core/src/store.rs"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_failing_member_does_not_stop_the_others() {
    let mut b = start(600, Some("fail-update")).await;
    let (cli, core) = (
        b.sys.root("cli").to_path_buf(),
        b.sys.root("core").to_path_buf(),
    );
    edit(&core, "src/lib.rs");
    edit(&cli, "src/main.rs");

    assert!(matches!(b.next().await, Event::UpdateStarted { .. }));
    let Event::UpdateFailed { message } = b.next().await else {
        panic!("expected update_failed");
    };
    assert!(
        message.contains("`cli`") && message.contains("`core`"),
        "{message}"
    );
    // graphify ran for both, nothing was merged, the old graph is served.
    let calls = b.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|c| c.starts_with("update ")), "{calls:?}");
    assert!(!has_added(&b.sys.router).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_that_failed_is_refreshed_again_with_the_next_change() {
    let mut b = start(150, Some("fail-update")).await;
    let (cli, core) = (
        b.sys.root("cli").to_path_buf(),
        b.sys.root("core").to_path_buf(),
    );
    edit(&cli, "src/main.rs");
    assert!(matches!(b.next().await, Event::UpdateStarted { .. }));
    assert!(matches!(b.next().await, Event::UpdateFailed { .. }));

    // Fixed; the next change is in the other member.
    fs::remove_file(b.bin.path().join("fail-update")).unwrap();
    fs::remove_file(b.bin.path().join("calls.log")).unwrap();
    edit(&core, "src/lib.rs");
    let Event::UpdateStarted { files } = b.next().await else {
        panic!("expected update_started");
    };
    assert_files(&files, &["core/src/lib.rs"]);
    assert!(matches!(b.next().await, Event::GraphUpdated { .. }));
    let calls = b.calls();
    let updates: Vec<&String> = calls.iter().filter(|c| c.starts_with("update ")).collect();
    assert_eq!(updates.len(), 2, "{calls:?}");
    assert!(
        updates.iter().any(|c| ends_with_dir(c, "app-dir")),
        "{calls:?}"
    );
    assert!(
        updates.iter().any(|c| ends_with_dir(c, "lib-dir")),
        "{calls:?}"
    );
    assert_eq!(
        calls.last().map(|c| c.starts_with("merge-graphs ")),
        Some(true)
    );
    assert!(has_added(&b.sys.router).await);
}
