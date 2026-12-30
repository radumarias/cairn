//! `cairn trail write`, over a fake `graphify` that writes a saved fixture graph
//! and `fake-agent` standing in for Claude Code; no agent, no network.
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
        let release = (!cfg!(debug_assertions)).then_some("--release");
        let ok = std::process::Command::new(cargo)
            .args(["build", "-p", "cairn-agent", "--bin", "fake-agent"])
            .args(release)
            .status()
            .unwrap()
            .success();
        assert!(ok && fake.exists(), "cannot build fake-agent");
    }
    fake
}

/// A checkout of rust-notes, and an agent.
struct Fx {
    repo: TempDir,
    tools: TempDir,
    graphify: PathBuf,
}

impl Fx {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        copy_dir(&fixtures().join("repos/rust-notes"), repo.path());
        let tools = tempfile::tempdir().unwrap();
        let graph = fixtures().join("graphs/rust-notes/0.9.128/graph.json");
        let script = graphify(&graph);
        let graphify = write_script(tools.path(), "graphify", &script);
        std::fs::create_dir(tools.path().join("agent")).unwrap();
        std::fs::create_dir(tools.path().join("empty")).unwrap();
        std::fs::copy(fake_agent(), claude(tools.path())).unwrap();
        let fx = Fx {
            repo,
            tools,
            graphify,
        };
        fx.agent(json!({}));
        fx
    }

    /// Sets how the agent behaves, beside answering from what it is shown.
    fn agent(&self, more: Value) {
        let dir = self.tools.path().join("agent");
        let mut config = json!({"call": "cite", "record": dir.join("calls.jsonl")});
        for (key, value) in more.as_object().unwrap() {
            config[key] = value.clone();
        }
        std::fs::write(dir.join("fake-agent.json"), config.to_string()).unwrap();
    }

    /// The calls since the last time this was asked.
    fn calls(&self) -> Vec<Value> {
        let path = self.tools.path().join("agent/calls.jsonl");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        let calls = text.lines();
        calls.map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// Puts a repository of `packages` packages of eight files in place of the
    /// sample, too large for one request to show.
    fn grow(&self, packages: usize) {
        std::fs::remove_dir_all(self.repo.path().join("src")).unwrap();
        let (mut nodes, mut links) = (Vec::new(), Vec::new());
        for p in 0..packages {
            let dir = format!("packages/p{p:02}");
            std::fs::create_dir_all(self.repo.path().join(&dir)).unwrap();
            let write = |name: &str, text: &str| {
                std::fs::write(self.repo.path().join(&dir).join(name), text).unwrap();
            };
            write("package.json", &format!("{{\"name\": \"p{p:02}\"}}\n"));
            for f in 0..8 {
                let mut text = String::new();
                for i in 0..12 {
                    let name = format!("package{p:02}File{f}Function{i:02}");
                    text.push_str(&format!(
                        "/** Does the part of the work of this package that has number {i} here. */\n\
                         export function {name}() {{\n  return {i};\n}}\n"
                    ));
                    nodes.push(json!({"id": name, "label": format!("{name}()"),
                        "file_type": "code", "source_file": format!("{dir}/f{f}.ts"),
                        "source_location": format!("L{}", i * 4 + 2)}));
                }
                write(&format!("f{f}.ts"), &text);
                // Each file uses the next, and each package the one before it.
                let name = |p: usize, f: usize| format!("package{p:02}File{f}Function00");
                let to = if f == 0 {
                    name(p.saturating_sub(1), 1)
                } else {
                    name(p, f - 1)
                };
                links.push(
                    json!({"source": name(p, f), "target": to, "relation": "calls",
                    "confidence": "EXTRACTED"}),
                );
            }
        }
        let graph = json!({"directed": true, "multigraph": false,
            "graph": {"schema_version": 1}, "nodes": nodes, "links": links});
        let file = self.tools.path().join("graph.json");
        std::fs::write(&file, graph.to_string()).unwrap();
        self.graphify_writes(&file);
    }

    fn graphify_writes(&self, graph: &Path) {
        write_script(self.tools.path(), "graphify", &graphify(graph));
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        let mut cmd = std::process::Command::new(assert_cmd::cargo::cargo_bin("cairn"));
        cmd.env_remove("GRAPHIFY_OUT")
            .env("CAIRN_GRAPHIFY_BIN", &self.graphify)
            .env("CAIRN_CLAUDE_BIN", claude(self.tools.path()))
            // No other agent is found.
            .env("PATH", self.tools.path().join("empty"))
            .arg("trail")
            .args(args)
            .arg("--repo")
            .arg(self.repo.path());
        cmd
    }

    fn run(&self, args: &[&str]) -> (Option<i32>, String) {
        let o = Command::from_std(self.command(args)).output().unwrap();
        let out = String::from_utf8_lossy(&o.stdout);
        let err = String::from_utf8_lossy(&o.stderr);
        (o.status.code(), format!("{out}{err}"))
    }

    fn trail_file(&self) -> PathBuf {
        self.repo.path().join(".cairn/trail/agent.json")
    }

    fn trail(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.trail_file()).unwrap()).unwrap()
    }
}

/// A `graphify` that writes `graph`.
fn graphify(graph: &Path) -> String {
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  --version) echo graphify 0.9.128;;\n  *) PATH=/usr/bin:/bin; mkdir -p graphify-out && cp '{}' graphify-out/graph.json;;\nesac\n",
        graph.display()
    )
}

fn claude(tools: &Path) -> PathBuf {
    tools.join(format!("agent/claude{}", std::env::consts::EXE_SUFFIX))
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

#[test]
fn every_chapter_is_asked_for_checked_and_saved() {
    let fx = Fx::new();
    let (code, out) = fx.run(&["write", "--jobs", "1"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.contains("one request to plan the chapters, then at most 10 for them"),
        "{out}"
    );
    assert!(out.contains("one at a time"), "{out}");
    assert!(
        out.contains("  [1/1] Outline: 5 boxes, 4 parts, 1 flow"),
        "{out}"
    );
    assert!(out.contains("  [7/7] Your first change: "), "{out}");

    // Seven requests, and each answer had something in it to send back.
    let calls = fx.calls();
    assert_eq!(calls.len(), 14, "{out}");
    for (i, call) in calls.iter().enumerate() {
        let prompt = call["stdin"].as_str().unwrap();
        assert_eq!(prompt.contains("BEGIN PROBLEMS"), i % 2 == 1, "call {i}");
        assert!(!Path::new(call["cwd"].as_str().unwrap()).starts_with(fx.repo.path()));
        assert!(!prompt.contains(fx.repo.path().to_str().unwrap()));
    }
    let again = calls[1]["stdin"].as_str().unwrap();
    assert!(
        again.contains("has no symbol `FakeGone`; it has `"),
        "{again}"
    );
    assert!(
        again.contains("no link of the code goes this way"),
        "{again}"
    );

    let trail = fx.trail();
    let ids: Vec<&str> = trail["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["picture", "ask", "stack", "ideas", "find", "change"]);
    let text = trail.to_string();
    assert!(
        !text.contains("FakeGone") && !text.contains("FakeNever"),
        "{text}"
    );
    assert!(out.contains("left out: "), "{out}");
    assert!(
        out.contains(".cairn/trail/agent.json: 6 chapters, "),
        "{out}"
    );

    let (code, out) = fx.run(&["check"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("0 problems"), "{out}");
    assert!(out.contains("6 chapters"), "{out}");
}

#[test]
fn what_is_finished_is_kept_and_gone_on_with() {
    let fx = Fx::new();
    fx.agent(json!({"limit_after": 5}));
    let (code, out) = fx.run(&["write", "--jobs", "1"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("reached a usage limit"), "{out}");
    assert!(out.contains("goes on from here"), "{out}");
    assert_eq!(fx.calls().len(), 6);
    // The outline and one chapter took four calls. Of the next chapter the first
    // answer was there, and what held of it was kept.
    assert_eq!(fx.trail()["chapters"].as_array().unwrap().len(), 2, "{out}");

    fx.agent(json!({}));
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("not finished: 4 requests"), "{out}");
    assert_eq!(fx.calls().len(), 8);
    assert_eq!(fx.trail()["chapters"].as_array().unwrap().len(), 6);
}

/// All code is read first, in batches, and every flow found gets a chapter.
#[test]
fn a_large_repository_is_read_in_batches_and_chapters_are_written_side_by_side() {
    let fx = Fx::new();
    fx.grow(40);
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("4 at a time"), "{out}");
    assert!(out.contains("requests to read all the code"), "{out}");
    let calls = fx.calls();
    let read = |c: &&Value| {
        let system = c["system_prompt"].to_string();
        system.contains("Read one part of the codebase")
            && !c["stdin"].as_str().unwrap().contains("BEGIN PROBLEMS")
    };
    let batches: Vec<&Value> = calls.iter().filter(read).collect();
    assert!(batches.len() > 1, "{out}");
    for p in 0..40 {
        let line = format!("- packages/p{p:02}/f7.ts | ");
        let shown = batches
            .iter()
            .filter(|c| c["stdin"].as_str().unwrap().contains(&line));
        assert_eq!(shown.count(), 1, "{line}");
    }
    let trail = fx.trail();
    let flows = trail["flows"].as_array().unwrap().len();
    assert_eq!(flows, 1 + batches.len(), "{out}");
    // Every package is in a box.
    let boxes = trail["picture"]["boxes"].to_string();
    for p in 0..40 {
        assert!(
            boxes.contains(&format!("packages/p{p:02}/")),
            "{p}: {boxes}"
        );
    }
    let (code, out) = fx.run(&["check"]);
    assert_eq!(code, Some(0), "{out}");
}

#[test]
fn when_no_chapter_holds_the_next_run_begins_anew() {
    let fx = Fx::new();
    // The outline alone: one answer, and the one in which it was put right.
    fx.agent(json!({"limit_after": 2}));
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(1), "{out}");
    fx.calls();
    let notes = fx.repo.path().join(".cairn/cache/trail.json");
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&notes).unwrap()).unwrap();
    assert!(kept["draft"]["outline"].is_object(), "{kept}");
    // As it is after answers for the chapters of which nothing held.
    kept["draft"]["given_up"] = json!(["picture", {"flow": 0}, "stack", "ideas", "find", "change"]);
    std::fs::write(&notes, kept.to_string()).unwrap();

    fx.agent(json!({}));
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("no chapter that the agent wrote holds"),
        "{out}"
    );
    assert_eq!(fx.calls().len(), 0);

    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(fx.trail()["chapters"].as_array().unwrap().len(), 6);
}

/// What was kept because somebody changed the file is put in its place without
/// one more request, so no agent has to be there.
#[test]
fn what_is_only_left_to_save_needs_no_agent() {
    let fx = Fx::new();
    fx.agent(json!({"limit_after": 5}));
    let (code, out) = fx.run(&["write", "--jobs", "1"]);
    assert_eq!(code, Some(1), "{out}");
    let notes = fx.repo.path().join(".cairn/cache/trail.json");
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&notes).unwrap()).unwrap();
    kept["draft"]["given_up"] = json!(["stack", "ideas", "find", "change"]);
    std::fs::write(&notes, kept.to_string()).unwrap();
    std::fs::write(fx.trail_file(), "{}").unwrap();
    std::fs::remove_file(claude(fx.tools.path())).unwrap();

    let (code, out) = fx.run(&["write", "--replace"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(fx.trail()["chapters"].as_array().unwrap().len(), 2, "{out}");
}

#[test]
fn a_file_that_somebody_changed_stays_until_told_otherwise() {
    let fx = Fx::new();
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(0), "{out}");
    let calls = fx.calls().len();
    let written = std::fs::read_to_string(fx.trail_file()).unwrap();
    let changed = written.replace("The big picture", "What it is made of");
    std::fs::write(fx.trail_file(), &changed).unwrap();

    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("cairn trail write --replace"), "{out}");
    assert_eq!(fx.calls().len(), 0);
    assert_eq!(std::fs::read_to_string(fx.trail_file()).unwrap(), changed);

    let (code, out) = fx.run(&["write", "--replace"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(fx.calls().len(), calls);
    assert_eq!(std::fs::read_to_string(fx.trail_file()).unwrap(), written);
}

#[test]
fn an_older_trail_stays_until_the_new_one_is_whole() {
    let fx = Fx::new();
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(0), "{out}");
    fx.calls();
    let written = std::fs::read_to_string(fx.trail_file()).unwrap();

    fx.agent(json!({"limit_after": 4}));
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(std::fs::read_to_string(fx.trail_file()).unwrap(), written);
}

#[test]
fn a_trail_of_somebody_else_is_not_told_twice() {
    let fx = Fx::new();
    let dir = fx.repo.path().join(".cairn/trail");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        fixtures().join("trails/rust-notes.json"),
        dir.join("notes.json"),
    )
    .unwrap();
    let (code, out) = fx.run(&["write", "--replace"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("tells a trail already, in `notes.json`"),
        "{out}"
    );
    assert_eq!(fx.calls().len(), 0);
    assert!(!fx.trail_file().exists());
}

#[test]
fn with_no_agent_nothing_is_written() {
    let fx = Fx::new();
    std::fs::remove_file(claude(fx.tools.path())).unwrap();
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("no agent is ready"), "{out}");
    assert!(!fx.repo.path().join(".cairn/trail").exists());
}

/// Ctrl-C ends the call in flight, and the next run goes on where it was.
#[cfg(target_os = "linux")]
#[test]
fn ctrl_c_keeps_what_is_finished() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let fx = Fx::new();
    fx.agent(json!({"delay_ms": 300}));
    let mut child = fx
        .command(&["write"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let begun = Instant::now();
    while !fx.trail_file().exists() {
        let waits = begun.elapsed() < Duration::from_secs(60);
        assert!(
            waits && child.try_wait().unwrap().is_none(),
            "no chapter came"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let killed = std::process::Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    assert_eq!(child.wait().unwrap().code(), Some(130));
    let mut out = String::new();
    std::io::Read::read_to_string(child.stdout.as_mut().unwrap(), &mut out).unwrap();
    assert!(out.contains("trail: stopped"), "{out}");
    let chapters = fx.trail()["chapters"].as_array().unwrap().len();
    assert!((1..6).contains(&chapters), "{chapters} chapters: {out}");
    fx.calls();

    fx.agent(json!({}));
    let (code, out) = fx.run(&["write"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(fx.calls().len(), 2 * (6 - chapters));
}
