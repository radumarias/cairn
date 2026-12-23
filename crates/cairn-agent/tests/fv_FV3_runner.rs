//! Counterexamples of the TLA+ model in `verification/tla/runner/`,
//! reproduced against the real runner with `fake-agent`. Each test asserts
//! the property the model checks, so it fails while the bug is there. Those
//! for bugs still open are gated on `CAIRN_FV_BUGS=1` with the bug's number.
//! The one for #261 asserts a documented limit instead, and is not gated.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::time::Duration;

use cairn_agent::runner::{self, Invocation};
use cairn_agent::{AgentError, ClaudeCode, Provider, Request};
use serde_json::{Value, json};
use tempfile::TempDir;

/// A copy of `fake-agent` named `claude` in its own directory, with its
/// scenario beside it.
fn fake_in(dir: &Path, config: Value) -> PathBuf {
    let mut config = config;
    config["record"] = json!(dir.join("calls.jsonl"));
    std::fs::write(dir.join("fake-agent.json"), config.to_string()).unwrap();
    let tmp = dir.join("claude.tmp");
    std::fs::copy(env!("CARGO_BIN_EXE_fake-agent"), &tmp).unwrap();
    let bin = dir.join("claude");
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}

fn calls(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn request(timeout: Duration) -> Request {
    Request::new(
        "Explain main.",
        json!({"type": "object", "properties": {"answer": {"type": "string"}}, "required": ["answer"]}),
    )
    .timeout(timeout)
}

/// Points the symlink `link` at `to` the way an updater does: a new link
/// renamed over the old one.
fn retarget(link: &Path, to: &Path) {
    let tmp = link.with_extension("new");
    std::os::unix::fs::symlink(to, &tmp).unwrap();
    std::fs::rename(&tmp, link).unwrap();
}

/// The control for the tests below (Runner.cfg): with no update, two calls
/// to one `claude`, a symlink, share one lock, so the second call waits and
/// times out.
#[tokio::test]
async fn calls_to_one_symlink_share_one_lock() {
    let v1 = TempDir::new().unwrap();
    let bin_dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let real = fake_in(v1.path(), json!({"call": "hang"}));
    let link = bin_dir.path().join("claude");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let one = ClaudeCode::with_binary(&link).scratch_root(scratch.path());
    let other = ClaudeCode::with_binary(&link).scratch_root(scratch.path());

    let first = one.complete(request(Duration::from_secs(30)));
    let second = async {
        while calls(v1.path()).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        other.complete(request(Duration::from_secs(1))).await
    };
    tokio::pin!(first);
    let second = tokio::select! {
        r = &mut first => panic!("the hanging call ended: {r:?}"),
        r = second => r,
    };
    assert!(
        matches!(second, Err(AgentError::Timeout { .. })),
        "{second:?}"
    );
    assert_eq!(calls(v1.path()).len(), 1, "the second call never started");
}

/// Model trace (UpdateCanonical.cfg, OneCallPerBinary), bug #259: call 1
/// locates `claude`, a symlink to version 1, and runs. An update points the
/// symlink at version 2. Call 2 locates the same `claude`. When the lock was
/// keyed on the canonical path, call 2 took version 2's lock and ran beside
/// call 1. Keyed on the path as located (Update.cfg), it waits.
#[tokio::test]
async fn one_call_per_binary_across_an_update_of_its_symlink() {
    let v1 = TempDir::new().unwrap();
    let v2 = TempDir::new().unwrap();
    let bin_dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let old = fake_in(v1.path(), json!({"call": "hang"}));
    let new = fake_in(v2.path(), json!({}));
    let link = bin_dir.path().join("claude");
    std::os::unix::fs::symlink(&old, &link).unwrap();
    let provider = ClaudeCode::with_binary(&link).scratch_root(scratch.path());

    let first = provider.complete(request(Duration::from_secs(30)));
    let second = async {
        while calls(v1.path()).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        retarget(&link, &new);
        provider.complete(request(Duration::from_secs(3))).await
    };
    tokio::pin!(first);
    let second = tokio::select! {
        r = &mut first => panic!("the hanging call ended: {r:?}"),
        r = second => r,
    };
    // The hanging call is dropped when the test returns, which kills its
    // process group.
    assert!(
        calls(v2.path()).is_empty(),
        "a second call to the same `claude` ran while the first still held its lock: {second:?}"
    );
    assert!(
        matches!(second, Err(AgentError::Timeout { .. })),
        "{second:?}"
    );
}

/// Bug #259 again, with the symlink one level up: `PATH` holds a directory
/// that is a symlink to an environment (a Nix profile, a `current` version
/// directory), and an update points it at a new one. Call 2, made after the
/// update, waits for call 1.
#[tokio::test]
async fn one_call_per_binary_across_an_update_of_its_directory() {
    let env_a = TempDir::new().unwrap();
    let env_b = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    fake_in(env_a.path(), json!({"call": "hang"}));
    fake_in(env_b.path(), json!({}));
    let profile = home.path().join("profile");
    std::os::unix::fs::symlink(env_a.path(), &profile).unwrap();
    let provider = ClaudeCode::with_binary(profile.join("claude")).scratch_root(scratch.path());

    let first = provider.complete(request(Duration::from_secs(30)));
    let second = async {
        while calls(env_a.path()).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        retarget(&profile, env_b.path());
        provider.complete(request(Duration::from_secs(3))).await
    };
    tokio::pin!(first);
    let second = tokio::select! {
        r = &mut first => panic!("the hanging call ended: {r:?}"),
        r = second => r,
    };
    assert!(
        calls(env_b.path()).is_empty(),
        "a second call to the same `claude` ran while the first still held its lock: {second:?}"
    );
    assert!(
        matches!(second, Err(AgentError::Timeout { .. })),
        "{second:?}"
    );
}

/// Model trace (Escape.cfg, NoOrphan): the agent starts a helper, the helper
/// calls `setsid()`, the agent exits; `run` kills the agent's process group,
/// which no longer holds the helper, and returns. The helper runs on.
///
/// This is a documented limit (#261, the runner's module docs and the FV3
/// README), not a bug to fix, so the test asserts it: the helper outlives
/// the call. If a change makes Cairn end such helpers, this fails; update the
/// docs, the README and Escape.cfg's expectation, then flip the assertion.
#[tokio::test]
async fn a_helper_that_leaves_the_group_outlives_the_call() {
    let Some(setsid) = ["/usr/bin/setsid", "/bin/setsid"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
    else {
        eprintln!("no setsid(1) here; nothing to check");
        return;
    };
    let scratch = runner::Scratch::create(&std::env::temp_dir(), &[]).unwrap();
    let pid_file = scratch.input().join("helper.pid");
    // The helper, detached from our pipes, calls setsid() (setsid(1)), then
    // writes its pid and becomes `sleep 30`. The agent exits only once the
    // pid file is there, so the helper has left the group before `run` kills
    // it, however slowly it starts.
    let script = format!(
        "{setsid} /bin/sh -c 'echo $$ > \"$0.tmp\" && mv \"$0.tmp\" \"$0\" && exec sleep 30' '{pid}' \
         </dev/null >/dev/null 2>&1 &\n\
         while [ ! -f '{pid}' ]; do sleep 0.01; done",
        setsid = setsid.display(),
        pid = pid_file.display()
    );
    let out = runner::run(Invocation {
        program: PathBuf::from("/bin/sh"),
        args: vec!["-c".into(), script.into()],
        stdin: Vec::new(),
        cwd: scratch.work().to_path_buf(),
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        timeout: Duration::from_secs(10),
    })
    .await
    .unwrap();
    assert!(out.success(), "{out:?}");
    let pid: i32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let alive = (0..50).all(|_| {
        std::thread::sleep(Duration::from_millis(20));
        process_runs(pid)
    });
    if alive {
        let helper_session = session(pid);
        // Do not leave it behind for the next test run. Only while it runs:
        // the pid of a process that has exited may be someone else's now.
        let _ = rustix::process::kill_process(
            rustix::process::Pid::from_raw(pid).unwrap(),
            rustix::process::Signal::KILL,
        );
        assert_ne!(
            helper_session,
            session(std::process::id() as i32),
            "the helper never left the session"
        );
    }
    assert!(
        alive,
        "helper {pid} no longer outlives the call: the documented limit #261 \
         is gone, so update the runner's docs, the FV3 README and Escape.cfg"
    );
}

/// The fields of `/proc/<pid>/stat` after the command name: the state
/// first, then the parent, the process group and the session.
fn stat(pid: i32) -> Option<Vec<String>> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    Some(rest.split_whitespace().map(str::to_owned).collect())
}

/// Whether `pid` names a process that has not exited (a zombie has).
fn process_runs(pid: i32) -> bool {
    stat(pid).is_some_and(|f| !matches!(f[0].as_str(), "Z" | "X"))
}

/// The session of `pid`, while it exists.
fn session(pid: i32) -> Option<String> {
    stat(pid).map(|f| f[3].clone())
}
