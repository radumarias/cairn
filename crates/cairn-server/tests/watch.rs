//! Live refresh against a copy of the rust-notes fixture and a fake graphify.
//! On Windows the fake graphify runs under Git for Windows' `sh`.
#![cfg(any(unix, windows))]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use cairn_core::api::Event;
use cairn_graph::engine::{Engine, Version};
use cairn_server::watch::{WatchConfig, spawn_with};
use common::{fixture, get, graph_json};
use serde_json::Value;
use tempfile::TempDir;

/// A graphify whose `update` copies `next-graph.json` (kept next to the fake
/// binary, outside the watched repository) over the graph, or fails.
fn fake_engine(dir: &Path, fail: bool) -> Engine {
    let body = if fail {
        "echo 'extractor exploded' >&2; exit 1"
    } else {
        "mkdir -p graphify-out && cp \"$(dirname \"$0\")/next-graph.json\" graphify-out/graph.json"
    };
    let bin = write_script(dir, "graphify", &format!("#!/bin/sh\n{body}\n"));
    Engine {
        bin,
        version: Version(0, 9, 128),
        warning: None,
    }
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

fn span_start(node: &Value) -> u64 {
    node["node"]["span"]["start"].as_u64().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_produces_events_and_the_new_span_is_served() {
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    let (_, before) = get(&fx.router, "/api/node?id=validate_check_title").await;
    assert_eq!(span_start(&before), 6);

    // The next graph graphify will write: check_title moved down three lines.
    let mut graph = graph_json(vec![]);
    for n in graph["nodes"].as_array_mut().unwrap() {
        if n["id"] == "validate_check_title" {
            n["source_location"] = "L9".into();
        }
    }
    // Outside the watched root: FSEvents on macOS can report a write made just
    // before the watcher starts, which would pollute `UpdateStarted.files`.
    fs::write(bin.path().join("next-graph.json"), graph.to_string()).unwrap();

    let mut rx = fx.state.events().subscribe();
    let _watch = spawn_with(fx.state.clone(), fake_engine(bin.path(), false), config()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let path = fx.root.join("src/validate.rs");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("// one\n// two\n// three\n{text}")).unwrap();

    let Event::UpdateStarted { files } = next(&mut rx).await else {
        panic!("expected update_started");
    };
    assert!(files.contains(&"src/validate.rs".to_owned()), "{files:?}");
    let Event::GraphUpdated { changed } = next(&mut rx).await else {
        panic!("expected graph_updated");
    };
    assert!(
        changed
            .iter()
            .any(|id| id.as_str() == "validate_check_title"),
        "{changed:?}"
    );
    let (_, after) = get(&fx.router, "/api/node?id=validate_check_title").await;
    assert_eq!(span_start(&after), 9);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_update_keeps_the_previous_graph() {
    let fx = fixture(vec![]);
    let bin = TempDir::new().unwrap();
    let mut rx = fx.state.events().subscribe();
    let _watch = spawn_with(fx.state.clone(), fake_engine(bin.path(), true), config()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    fs::write(fx.root.join("src/new.rs"), "pub fn x() {}\n").unwrap();

    assert!(matches!(next(&mut rx).await, Event::UpdateStarted { .. }));
    let Event::UpdateFailed { message } = next(&mut rx).await else {
        panic!("expected update_failed");
    };
    assert!(message.contains("extractor exploded"), "{message}");
    let (status, node) = get(&fx.router, "/api/node?id=validate_check_title").await;
    assert_eq!(status, 200);
    assert_eq!(span_start(&node), 6);
}

/// Writes `script` as an executable named `name` in `dir` and returns its
/// path: a `/bin/sh` script, written under a temporary name, made executable,
/// then renamed.
#[cfg(unix)]
fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, script).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.join(name);
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}

/// Windows: the same script as `<name>.sh`, run by Git for Windows' `sh`
/// from a `<name>.cmd` that `PATHEXT` lookup finds. `CAIRN_TEST_SH` names
/// another `sh.exe`.
#[cfg(windows)]
fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    let sh = std::env::var_os("CAIRN_TEST_SH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Git\bin\sh.exe"));
    assert!(sh.is_file(), "no sh at {}; set CAIRN_TEST_SH", sh.display());
    std::fs::write(dir.join(format!("{name}.sh")), script).unwrap();
    let tmp = dir.join(format!("{name}.tmp"));
    let cmd = format!(
        "@\"{}\" \"%~dp0{name}.sh\" %*\r\n@exit /b %ERRORLEVEL%\r\n",
        sh.display()
    );
    std::fs::write(&tmp, cmd).unwrap();
    let bin = dir.join(format!("{name}.cmd"));
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}
