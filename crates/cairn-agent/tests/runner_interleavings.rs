//! FV6 (#251): the agent runner under seeded schedules of calls, with the
//! safety properties of the TLA+ model in `verification/tla/runner/` (FV3) as
//! assertions.
//!
//! The runner is tokio from end to end (`tokio::process`, and `call_lock` is
//! a `tokio::sync::Mutex`), so neither loom nor shuttle can run it. These
//! schedules run real `fake-agent` processes through the real
//! `ClaudeCode::complete` and `runner::run`, under a real multi-thread tokio
//! runtime. A seed decides how many calls there are, when each starts, what
//! its agent does when it spawns (exits at once or after a while, fails,
//! hangs with a helper, leaves a helper behind), its timeout, whether its
//! future is dropped and when, and whether and when `kill_running` (Ctrl-C in
//! `serve`) comes.
//!
//! Every call goes through one path, `bin/claude`, a symlink that each call
//! points at its own agent before it starts, the way a CLI that updates
//! itself does (#259). The agent a call runs is the one the link names when
//! it spawns.
//!
//! Checked, against the processes themselves (`/proc`) and the disk:
//!
//! - `OneCallPerBinary`: no two agents spawned through the link are alive at
//!   once (seen together twice, 20 ms apart, so a process that a `SIGKILL`
//!   is still ending does not count);
//! - `NoOrphan`: once every call has ended, no agent and no helper is left;
//! - `ScratchRemoved`: once every call has ended, no scratch directory is
//!   left;
//! - `EveryCallEnds`: every call ends within its timeout and the grace for
//!   its pipes.
//!
//! Not checked here: `KillOnlyLiveGroups` and `LockSane` are about the
//! runner's own state, which a test cannot see from outside; `WaiterRuns` is
//! covered by `EveryCallEnds` only in its bounded form. A helper that leaves
//! its process group (#261) is a documented limit, so no agent here does.
//!
//! A failure prints its seed:
//!
//! ```text
//! CAIRN_RUNNER_SEED=<seed> cargo test -p cairn-agent --test runner_interleavings
//! CAIRN_RUNNER_SCHEDULES=200 cargo test -p cairn-agent --test runner_interleavings
//! ```
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cairn_agent::runner;
use cairn_agent::{ClaudeCode, Provider, Request};
use serde_json::{Value, json};
use tempfile::TempDir;

/// SplitMix64: small, and the same everywhere, so a seed replays.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }
}

/// What an agent does, as a `fake-agent` scenario, by name.
fn agents() -> Vec<(&'static str, Value)> {
    vec![
        ("quick", json!({})),
        ("slow", json!({"delay_ms": 400})),
        ("fails", json!({"call": "limit"})),
        ("hangs", json!({"call": "hang"})),
        (
            "leaves-helper",
            json!({"call": "leave-behind", "delay_ms": 100}),
        ),
    ]
}

/// A copy of `fake-agent` named `claude` in `dir`, with its scenario beside
/// it.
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

/// Points the symlink `link` at `to` the way an updater does: a new link
/// renamed over the old one. `n` keeps the new links of concurrent calls
/// apart.
fn retarget(link: &Path, to: &Path, n: usize) {
    let tmp = link.with_extension(format!("new-{n}"));
    std::os::unix::fs::symlink(to, &tmp).unwrap();
    std::fs::rename(&tmp, link).unwrap();
}

/// The agents (`true`) and helpers (`false`) alive now whose binary is under
/// `root`, by pid. A zombie has exited and does not count.
fn alive_under(root: &Path) -> Vec<(i32, bool)> {
    let mut found = Vec::new();
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return found;
    };
    for entry in dir.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<i32>().ok())
        else {
            continue;
        };
        let proc = entry.path();
        let Ok(exe) = std::fs::read_link(proc.join("exe")) else {
            continue;
        };
        if !exe.starts_with(root) {
            continue;
        }
        let Ok(stat) = std::fs::read_to_string(proc.join("stat")) else {
            continue;
        };
        // The state follows the command name, which is in parentheses.
        let state = stat
            .rsplit_once(") ")
            .and_then(|(_, rest)| rest.chars().next());
        if matches!(state, Some('Z' | 'X') | None) {
            continue;
        }
        let cmdline = std::fs::read(proc.join("cmdline")).unwrap_or_default();
        let helper = cmdline.split(|b| *b == 0).any(|a| a == b"__sleep");
        found.push((pid, !helper));
    }
    found
}

/// One call of a schedule.
#[derive(Debug, Clone)]
struct Call {
    start: Duration,
    agent: usize,
    timeout: Duration,
    /// The caller drops the future after this long.
    drop_after: Option<Duration>,
}

#[derive(Debug, Clone)]
struct Schedule {
    calls: Vec<Call>,
    kill_running_at: Option<Duration>,
}

fn draw(seed: u64, agents: usize) -> Schedule {
    let mut rng = Rng(seed);
    let calls = (0..2 + rng.below(3))
        .map(|_| Call {
            start: Duration::from_millis(rng.pick(&[0, 0, 20, 80, 200, 500])),
            agent: rng.below(agents as u64) as usize,
            timeout: Duration::from_millis(rng.pick(&[300, 700, 1_200, 2_500])),
            drop_after: match rng.below(4) {
                0 => Some(Duration::from_millis(rng.pick(&[10, 100, 300, 600]))),
                _ => None,
            },
        })
        .collect();
    let kill_running_at = match rng.below(4) {
        0 => Some(Duration::from_millis(rng.pick(&[50, 250, 600]))),
        _ => None,
    };
    Schedule {
        calls,
        kill_running_at,
    }
}

fn request(timeout: Duration) -> Request {
    Request::new(
        "Explain main.",
        json!({"type": "object", "properties": {"answer": {"type": "string"}}, "required": ["answer"]}),
    )
    .timeout(timeout)
}

/// Runs schedule `seed`; returns what went wrong, and how many agents the
/// watcher saw running.
async fn run_schedule(seed: u64) -> (Vec<String>, usize) {
    let home = TempDir::new().unwrap();
    let root = home.path().canonicalize().unwrap();
    let kinds = agents();
    let versions: Vec<PathBuf> = kinds
        .iter()
        .map(|(name, config)| {
            let dir = root.join(name);
            std::fs::create_dir(&dir).unwrap();
            fake_in(&dir, config.clone())
        })
        .collect();
    std::fs::create_dir(root.join("bin")).unwrap();
    let link = root.join("bin").join("claude");
    std::os::unix::fs::symlink(&versions[0], &link).unwrap();
    let scratch = root.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let schedule = draw(seed, kinds.len());

    // OneCallPerBinary, watched from a thread of its own.
    let stop = Arc::new(AtomicBool::new(false));
    let monitor = {
        let (stop, root) = (Arc::clone(&stop), root.clone());
        std::thread::spawn(move || {
            let mut last: Option<(Instant, Vec<i32>)> = None;
            let mut seen: Vec<i32> = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                let agents: Vec<i32> = alive_under(&root)
                    .into_iter()
                    .filter_map(|(pid, agent)| agent.then_some(pid))
                    .collect();
                for p in &agents {
                    if !seen.contains(p) {
                        seen.push(*p);
                    }
                }
                if agents.len() > 1 {
                    // The same two (or more) agents, still alive since `last`.
                    let same = last.as_ref().is_some_and(|(_, before)| {
                        agents.iter().filter(|p| before.contains(p)).count() > 1
                    });
                    match &last {
                        Some((at, _)) if same && at.elapsed() >= Duration::from_millis(20) => {
                            let exes: Vec<String> = agents
                                .iter()
                                .filter_map(|p| std::fs::read_link(format!("/proc/{p}/exe")).ok())
                                .map(|e| e.display().to_string())
                                .collect();
                            return (
                                seen.len(),
                                Some(format!(
                                    "OneCallPerBinary: agents {agents:?} run at once through one `claude`: {exes:?}"
                                )),
                            );
                        }
                        Some(_) if same => {}
                        // First seen together, or another set than before.
                        _ => last = Some((Instant::now(), agents)),
                    }
                } else {
                    last = None;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            (seen.len(), None)
        })
    };

    let began = tokio::time::Instant::now();
    let mut tasks = Vec::new();
    for (n, call) in schedule.calls.clone().into_iter().enumerate() {
        let (link, to, scratch) = (link.clone(), versions[call.agent].clone(), scratch.clone());
        tasks.push(tokio::spawn(async move {
            tokio::time::sleep_until(began + call.start).await;
            retarget(&link, &to, n);
            let provider = ClaudeCode::with_binary(&link).scratch_root(&scratch);
            let fut = provider.complete(request(call.timeout));
            let started = tokio::time::Instant::now();
            match call.drop_after {
                Some(after) => {
                    let _ = tokio::time::timeout(after, fut).await;
                }
                None => {
                    let _ = fut.await;
                }
            }
            started.elapsed()
        }));
    }
    let killer = schedule.kill_running_at.map(|at| {
        tokio::spawn(async move {
            tokio::time::sleep_until(began + at).await;
            runner::kill_running();
        })
    });

    let mut problems = Vec::new();
    // Each call ends within its timeout plus the grace for its pipes; it may
    // first wait for every call before it.
    let bound: Duration = schedule
        .calls
        .iter()
        .map(|c| c.timeout + Duration::from_secs(3))
        .sum::<Duration>()
        + Duration::from_secs(1);
    for (i, task) in tasks.into_iter().enumerate() {
        match tokio::time::timeout_at(began + bound, task).await {
            Ok(Ok(took)) => {
                let call = &schedule.calls[i];
                let most = call.timeout + Duration::from_secs(3);
                if took > most {
                    problems.push(format!(
                        "EveryCallEnds: call {i} took {took:?}, more than its timeout and grace ({most:?})"
                    ));
                }
            }
            Ok(Err(e)) => problems.push(format!("call {i} panicked: {e}")),
            Err(_) => problems.push(format!(
                "EveryCallEnds: call {i} did not end within {bound:?}"
            )),
        }
    }
    if let Some(k) = killer {
        let _ = k.await;
    }
    stop.store(true, Ordering::SeqCst);
    let (seen, overlap) = monitor.join().unwrap();
    problems.extend(overlap);

    // A SIGKILL takes a moment to end a process.
    let mut left = alive_under(&root);
    for _ in 0..100 {
        if left.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        left = alive_under(&root);
    }
    if !left.is_empty() {
        problems.push(format!(
            "NoOrphan: processes outlived every call (pid, is agent): {left:?}"
        ));
        for (pid, _) in &left {
            let _ = std::process::Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
    }
    let dirs: Vec<PathBuf> = std::fs::read_dir(&scratch)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    if !dirs.is_empty() {
        problems.push(format!(
            "ScratchRemoved: scratch directories outlived every call: {dirs:?}"
        ));
    }
    if !problems.is_empty() {
        problems.push(format!("schedule: {schedule:?}"));
        problems.push(format!(
            "agents: {:?}",
            kinds.iter().map(|(n, _)| *n).collect::<Vec<_>>()
        ));
    }
    (problems, seen)
}

/// One test, so that no other test of this binary has a call in flight when
/// a schedule runs `kill_running`, which ends every call of the process.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_runner_holds_the_model_over_seeded_schedules() {
    let one: Option<u64> = std::env::var("CAIRN_RUNNER_SEED")
        .ok()
        .and_then(|s| s.parse().ok());
    let count: u64 = std::env::var("CAIRN_RUNNER_SCHEDULES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let seeds: Vec<u64> = match one {
        Some(seed) => vec![seed],
        None => (0..count).collect(),
    };
    let mut seen = 0;
    for &seed in &seeds {
        let (problems, agents) = run_schedule(seed).await;
        assert!(
            problems.is_empty(),
            "seed {seed} (replay: CAIRN_RUNNER_SEED={seed}):\n  {}",
            problems.join("\n  ")
        );
        seen += agents;
    }
    eprintln!("{} schedules, {seen} agents seen running", seeds.len());
    // The watcher must see the agents it is there to count.
    assert!(seen > 0, "no agent was ever seen running");
}
