//! A counterexample of the TLA+ model in `verification/tla/runner/`
//! (Bake.cfg, ScratchRemoved), reproduced against the real `cairn bake` with a
//! fake `graphify` and `fake-agent`: no agent, no network.
//!
//! Trace: bake starts an agent call, which creates its scratch directory and
//! runs. SIGTERM arrives; the handler calls `kill_running` (the agent's group
//! dies) and then `std::process::exit`, which runs no destructor, so the
//! call's `Scratch` is never dropped and its directory stays on disk.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

/// `fake-agent`, built next to `cairn` when `cargo test` has not built it.
fn fake_agent() -> PathBuf {
    let cairn = assert_cmd::cargo::cargo_bin("cairn");
    let fake = cairn.with_file_name("fake-agent");
    if !fake.exists() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let ok = std::process::Command::new(cargo)
            .args(["build", "-p", "cairn-agent", "--bin", "fake-agent"])
            .args(if cfg!(debug_assertions) {
                None
            } else {
                Some("--release")
            })
            .status()
            .unwrap()
            .success();
        assert!(ok && fake.exists(), "cannot build fake-agent");
    }
    fake
}

fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, script).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.join(name);
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}

fn calls(agent_dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(agent_dir.join("calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[test]
fn sigterm_in_bake_removes_the_scratch_directory_of_the_call_in_flight() {
    // Reproduces open bug #260, so it fails until the fix lands. CI runs ignored
    // tests, so it is gated on CAIRN_FV_BUGS=1 instead of `#[ignore]`.
    if std::env::var_os("CAIRN_FV_BUGS").is_none() {
        eprintln!("skipped: reproduces open bug #260; set CAIRN_FV_BUGS=1 to run it");
        return;
    }
    let repo = tempfile::tempdir().unwrap();
    copy_dir(&fixtures().join("repos/rust-notes"), repo.path());
    let tools = tempfile::tempdir().unwrap();
    let json = fixtures().join("graphs/rust-notes/0.9.128/graph.json");
    let graphify = write_script(
        tools.path(),
        "graphify",
        &format!(
            "#!/bin/sh\ncase \"$1\" in\n  --version) echo graphify 0.9.128;;\n  *) PATH=/usr/bin:/bin; mkdir -p graphify-out && cp '{}' graphify-out/graph.json;;\nesac\n",
            json.display()
        ),
    );
    let agent_dir = tools.path().join("agent");
    std::fs::create_dir(&agent_dir).unwrap();
    std::fs::copy(fake_agent(), agent_dir.join("claude")).unwrap();
    let config = json!({"call": "hang", "record": agent_dir.join("calls.jsonl")});
    std::fs::write(agent_dir.join("fake-agent.json"), config.to_string()).unwrap();
    let empty_path = tools.path().join("empty");
    std::fs::create_dir(&empty_path).unwrap();
    // Cairn's scratch root is `$XDG_RUNTIME_DIR/cairn`: a directory of ours.
    let runtime_dir = tempfile::tempdir().unwrap();
    let scratch_root = runtime_dir.path().join("cairn");

    let mut cairn = std::process::Command::new(assert_cmd::cargo::cargo_bin("cairn"))
        .env_remove("GRAPHIFY_OUT")
        .env_remove("XDG_CACHE_HOME")
        .env("XDG_RUNTIME_DIR", runtime_dir.path())
        .env("CAIRN_GRAPHIFY_BIN", &graphify)
        .env("CAIRN_CLAUDE_BIN", agent_dir.join("claude"))
        .env("PATH", &empty_path)
        .arg("bake")
        .arg(repo.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while calls(&agent_dir).is_empty() {
        if let Some(status) = cairn.try_wait().unwrap() {
            panic!("cairn exited before the agent call started: {status}");
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the agent call never started"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let cwd = PathBuf::from(calls(&agent_dir)[0]["cwd"].as_str().unwrap());
    assert!(
        cwd.starts_with(&scratch_root),
        "{cwd:?} is not under {scratch_root:?}"
    );
    let killed = std::process::Command::new("kill")
        .args(["-TERM", &cairn.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let status = loop {
        if let Some(status) = cairn.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(60) {
            let _ = cairn.kill();
            panic!("cairn did not exit on SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(status.code(), Some(143), "{status}");
    let left: Vec<_> = std::fs::read_dir(&scratch_root)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    assert!(
        left.is_empty(),
        "the call's scratch directory outlived Cairn: {left:?}"
    );
}
