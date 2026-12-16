//! `cairn bake --narrate-plans`, over a fake `graphify` that writes a saved
//! fixture graph and `fake-agent` standing in for Claude Code; no agent, no
//! network.
//! On Windows the fake graphify runs under Git for Windows' `sh`.
#![cfg(any(unix, windows))]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};
use tempfile::TempDir;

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
    // Once, so tests running together do not build it at the same time.
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT.get_or_init(build_fake_agent).clone()
}

fn build_fake_agent() -> PathBuf {
    let cairn = assert_cmd::cargo::cargo_bin("cairn");
    let fake = cairn.with_file_name(format!("fake-agent{}", std::env::consts::EXE_SUFFIX));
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

const PLAN: &str = r#"format = 1
title = "Onboarding"

[[step]]
id = "intro"
title = "Welcome"
note = "Welcome. Read the next two steps."

[[step]]
id = "store-trait"
file = "src/store.rs"
symbol = "Store"
note = "Persist here."

[[step]]
id = "errors"
file = "src/error.rs"
note = "Errors."
"#;

/// A checkout of rust-notes with a plan, and an agent directory.
struct Fx {
    repo: TempDir,
    _tools: TempDir,
    graphify: PathBuf,
    agent_dir: PathBuf,
    empty_path: PathBuf,
}

impl Fx {
    /// `scenario` is fake-agent's `call`; `None` leaves no agent installed.
    fn new(scenario: Option<&str>) -> Self {
        let repo = tempfile::tempdir().unwrap();
        copy_dir(&fixtures().join("repos/rust-notes"), repo.path());
        std::fs::create_dir_all(repo.path().join(".cairn/plans")).unwrap();
        std::fs::write(repo.path().join(".cairn/plans/onboarding.toml"), PLAN).unwrap();
        let tools = tempfile::tempdir().unwrap();
        let json = fixtures().join("graphs/rust-notes/0.9.128/graph.json");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  --version) echo graphify 0.9.128;;\n  *) PATH=/usr/bin:/bin; mkdir -p graphify-out && cp '{}' graphify-out/graph.json;;\nesac\n",
            json.display()
        );
        let graphify = write_script(tools.path(), "graphify", &script);
        let agent_dir = tools.path().join("agent");
        std::fs::create_dir(&agent_dir).unwrap();
        let empty_path = tools.path().join("empty");
        std::fs::create_dir(&empty_path).unwrap();
        if let Some(call) = scenario {
            let claude = format!("claude{}", std::env::consts::EXE_SUFFIX);
            std::fs::copy(fake_agent(), agent_dir.join(claude)).unwrap();
            let config = json!({"call": call, "record": agent_dir.join("calls.jsonl")});
            std::fs::write(agent_dir.join("fake-agent.json"), config.to_string()).unwrap();
        }
        Fx {
            repo,
            _tools: tools,
            graphify,
            agent_dir,
            empty_path,
        }
    }

    fn bake(&self, flag: bool) -> (Option<i32>, String) {
        let mut cmd = Command::cargo_bin("cairn").unwrap();
        cmd.env_remove("GRAPHIFY_OUT")
            .env("CAIRN_GRAPHIFY_BIN", &self.graphify)
            .env(
                "CAIRN_CLAUDE_BIN",
                self.agent_dir
                    .join(format!("claude{}", std::env::consts::EXE_SUFFIX)),
            )
            // No other agent is found.
            .env("PATH", &self.empty_path)
            .arg("bake")
            .arg(self.repo.path());
        if flag {
            cmd.arg("--narrate-plans");
        }
        let o = cmd.output().unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        (o.status.code(), text)
    }

    /// Every `-p` call fake-agent recorded.
    fn calls(&self) -> Vec<Value> {
        std::fs::read_to_string(self.agent_dir.join("calls.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The calls that ask for a lesson: the ones that show source blocks.
    fn lesson_calls(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| c["stdin"].as_str().unwrap().contains("BEGIN SOURCE"))
            .count()
    }

    fn narrations(&self) -> usize {
        let file = self.repo.path().join(".cairn/bundle/narrations.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        v["narrations"].as_array().unwrap().len()
    }
}

#[test]
fn asks_for_each_missing_lesson_once_and_bakes_them() {
    let fx = Fx::new(Some("cite"));
    let (code, out) = fx.bake(true);
    assert_eq!(code, Some(0), "{out}");
    // Two steps have focus nodes; the note-only one has none.
    assert!(out.contains("asking the agent for 2 lessons"), "{out}");
    assert_eq!(fx.lesson_calls(), 2, "{out}");
    assert_eq!(fx.narrations(), 2, "{out}");
    let before = fx.calls().len();
    let (code, out) = fx.bake(true);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("asking the agent for 0 lessons"), "{out}");
    assert_eq!(fx.lesson_calls(), 2, "a second run asks for no lesson");
    // Only what bake asks for without the flag (the domain view) is left.
    assert!(fx.calls().len() - before < before, "{out}");
    assert_eq!(fx.narrations(), 2);
}

#[test]
fn lessons_written_under_the_agents_own_model_are_not_asked_for_again() {
    let fx = Fx::new(Some("cite"));
    // An earlier Cairn named no model, so its lessons are keyed under the
    // agent's own default; `explain_model = "default"` writes them there.
    let config = fx.repo.path().join(".cairn/config.toml");
    std::fs::write(
        &config,
        "[agent.claude-code]\nexplain_model = \"default\"\n",
    )
    .unwrap();
    let (code, out) = fx.bake(true);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(fx.lesson_calls(), 2, "{out}");
    // Now explanations ask for the fast default model; the lessons stay.
    std::fs::remove_file(&config).unwrap();
    let (code, out) = fx.bake(true);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("asking the agent for 0 lessons"), "{out}");
    assert_eq!(fx.lesson_calls(), 2, "{out}");
}

#[test]
fn without_the_flag_no_lesson_is_asked_for() {
    let fx = Fx::new(Some("cite"));
    let (code, out) = fx.bake(false);
    assert_eq!(code, Some(0), "{out}");
    assert!(!out.contains("narrate plans"), "{out}");
    assert_eq!(fx.lesson_calls(), 0);
    assert_eq!(fx.narrations(), 0);
}

#[test]
fn with_no_agent_it_says_so_and_bakes_the_cache() {
    let fx = Fx::new(None);
    let (code, out) = fx.bake(true);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("no agent is ready"), "{out}");
    assert!(
        fx.repo
            .path()
            .join(".cairn/bundle/narrations.json")
            .exists()
    );
    assert_eq!(fx.narrations(), 0);
}

#[test]
fn it_stops_at_the_first_limit_error_and_still_bakes() {
    let fx = Fx::new(Some("limit"));
    let (code, out) = fx.bake(true);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("asking the agent for 2 lessons"), "{out}");
    assert!(out.contains("stopped at the agent's usage limit"), "{out}");
    assert_eq!(fx.lesson_calls(), 1, "{out}");
    assert!(
        fx.repo
            .path()
            .join(".cairn/bundle/narrations.json")
            .exists()
    );
}

/// SIGTERM (a cancelled CI job, `timeout`) ends the agent call in flight
/// before Cairn exits, as Ctrl-C does: the agent runs in its own process
/// group, so the signal never reaches it.
#[cfg(unix)]
#[test]
fn sigterm_ends_the_agent_call_in_flight() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let fx = Fx::new(Some("hang"));
    let mut cairn = std::process::Command::new(assert_cmd::cargo::cargo_bin("cairn"))
        .env_remove("GRAPHIFY_OUT")
        .env("CAIRN_GRAPHIFY_BIN", &fx.graphify)
        .env("CAIRN_CLAUDE_BIN", fx.agent_dir.join("claude"))
        .env("PATH", &fx.empty_path)
        .arg("bake")
        .arg(fx.repo.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // The hanging domain-view call records itself once it has started.
    let started = Instant::now();
    while fx.calls().is_empty() {
        if let Some(status) = cairn.try_wait().unwrap() {
            panic!("cairn exited before the agent call started: {status}");
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the agent call never started"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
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
    let pid = fx.calls()[0]["grandchild"]
        .as_u64()
        .expect("grandchild pid")
        .to_string();
    for _ in 0..250 {
        let out = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&out.stdout);
        if stat.trim().is_empty() || stat.trim().starts_with('Z') {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the agent call's grandchild {pid} outlived Cairn");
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
