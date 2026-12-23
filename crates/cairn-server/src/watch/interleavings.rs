//! FV6 (#251): the real watch loop, [`run_loop`], under thousands of seeded
//! schedules of file changes, failures and slow refreshes, with tokio's clock
//! paused, and the safety properties of the TLA+ model in
//! `verification/tla/watch/` (FV1) as assertions.
//!
//! What is real: the loop, its debounce, its `retry` and `attempted`
//! bookkeeping, the re-run of a failed refresh with its backoff (#256), and
//! the events it sends. What is scripted, through the seam of [`run_loop`]:
//!
//! - the messages of the notify callbacks: an edit, an edit whose event was
//!   lost (`Msg::Rescan`), noise in an ignored path. `accept` stands for
//!   `Filter::relative`, which the model abstracts the same way;
//! - the refresh: graphify per member, preflight, merge, load and build, each
//!   of which may fail, and a panic (a `JoinError`), mirroring
//!   `system::refresh` in a system and `refresh` in one repository. It keeps
//!   the model's state: the source version of each member, its graph on
//!   disk (or a broken one a failed run left), and the served snapshot.
//!
//! Every schedule runs on a fresh current-thread runtime with paused time,
//! so a seed replays exactly. A failure prints its seed:
//!
//! ```text
//! CAIRN_WATCH_SEED=<seed> cargo test -p cairn-server --lib watch::interleavings
//! CAIRN_WATCH_SCHEDULES=100000 cargo test -p cairn-server --release --lib watch::interleavings
//! ```
//!
//! Left out, as in the model: the content of files and graphs, `diff`, the
//! tabs and the paths warmer (`TabsFresh`, `WarmFresh`, and so #258, are not
//! the loop's: they are the event stream's and the UI's).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cairn_core::api::Event;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

use super::{Msg, Refreshed, run_loop, system};

/// The debounce of every schedule (the default of `WatchConfig`).
const DEBOUNCE: Duration = Duration::from_millis(500);

/// How long a schedule is left alone after its last step: long enough for
/// every retry the failure budget allows (backoffs of 1, 2, 4 ... 60 s, each
/// at least as long as the slow refresh it follows).
const SETTLE: Duration = Duration::from_secs(30 * 60);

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

    /// A number in `0..n`.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// A member's graph on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Graph {
    /// Built from this version of the member's sources.
    At(u32),
    /// What a failed or killed graphify left.
    Broken,
}

/// How one refresh goes, drawn when it starts.
#[derive(Debug, Clone)]
enum Plan {
    Ok,
    /// graphify fails for these members (in one repository, member 0); a
    /// failed run may leave a broken graph.
    Graphify(Vec<(usize, bool)>),
    /// `preflight` or `check_system` refuses (system only).
    Preflight,
    /// `merge_current` fails (system only).
    Merge,
    /// The load or the build fails.
    Build,
    /// The blocking task panics after graphify ran for this many members;
    /// the run it was in may leave a broken graph.
    Panic(usize, bool),
}

/// The scripted world and the ghost state the assertions read.
#[derive(Debug)]
struct World {
    system: bool,
    names: Vec<Option<String>>,
    /// The version of each member's sources.
    src: Vec<u32>,
    disk: Vec<Graph>,
    /// The served snapshot, as the graph version of each member it was
    /// built from.
    snap: Vec<u32>,
    /// Members handed to a refresh whose graphify has not succeeded since:
    /// their graph may be stale on disk (the model's `handed`).
    handed: BTreeSet<usize>,
    /// Refresh tasks alive.
    running: usize,
    refreshes: usize,
    fails_left: usize,
    rng: Rng,
    violations: Vec<String>,
    /// Messages sent since the last refresh ended.
    sent: usize,
    seen: Seen,
}

/// What the schedules exercised, so a pass is known not to be vacuous.
#[derive(Debug, Default, Clone, Copy)]
struct Seen {
    /// Plans drawn: ok, graphify, preflight, merge, build, panic.
    plans: [usize; 6],
    /// A message sent while a refresh ran.
    during: usize,
    /// A refresh that started with no message since the last one ended: a
    /// failed refresh running again by itself.
    by_itself: usize,
    /// A refresh that took longer than the first backoff.
    slow: usize,
}

impl Seen {
    fn add(&mut self, o: Seen) {
        for (a, b) in self.plans.iter_mut().zip(o.plans) {
            *a += b;
        }
        self.during += o.during;
        self.by_itself += o.by_itself;
        self.slow += o.slow;
    }
}

impl World {
    fn plan(&mut self, members: &[usize]) -> Plan {
        if self.fails_left == 0 || self.rng.chance(50) {
            return Plan::Ok;
        }
        self.fails_left -= 1;
        let kinds: &[u8] = if self.system {
            &[0, 0, 1, 2, 3, 4]
        } else {
            &[0, 0, 3, 4]
        };
        match self.rng.pick(kinds) {
            0 => {
                let mut failed: Vec<(usize, bool)> = members
                    .iter()
                    .filter(|_| self.rng.chance(50))
                    .map(|&m| (m, false))
                    .collect();
                if failed.is_empty() {
                    failed.push((members[self.rng.below(members.len())], false));
                }
                for f in &mut failed {
                    f.1 = self.rng.chance(50);
                }
                Plan::Graphify(failed)
            }
            1 => Plan::Preflight,
            2 => Plan::Merge,
            3 => Plan::Build,
            _ => Plan::Panic(self.rng.below(members.len() + 1), self.rng.chance(50)),
        }
    }

    /// One graphify run for `m`, which read the sources as `read` holds
    /// them.
    fn graphify(&mut self, read: &[u32], m: usize, ok: bool, broken: bool) {
        if ok {
            self.disk[m] = Graph::At(read[m]);
            self.handed.remove(&m);
        } else if broken {
            self.disk[m] = Graph::Broken;
        }
    }

    fn failure(&self, stale: &[usize]) -> Refreshed {
        Err(system::Failure {
            message: "scripted failure".to_owned(),
            stale: stale
                .iter()
                .filter_map(|&m| self.names[m].clone())
                .collect(),
        })
    }

    /// The end of a refresh of `members` that went as `plan`: `None` for a
    /// panic.
    fn finish(&mut self, members: &[usize], plan: Plan, read: &[u32]) -> Option<Refreshed> {
        if self.system && members.is_empty() {
            // `system::refresh` given no member returns at once.
            return Some(Ok(Vec::new()));
        }
        match plan {
            Plan::Preflight => return Some(self.failure(members)),
            Plan::Panic(ran, broken) => {
                for (n, &m) in members.iter().enumerate().take(ran + 1) {
                    if n < ran {
                        self.graphify(read, m, true, false);
                    } else {
                        self.graphify(read, m, false, broken);
                    }
                }
                return None;
            }
            Plan::Graphify(failed) => {
                for &m in members {
                    match failed.iter().find(|(f, _)| *f == m) {
                        Some(&(_, broken)) => self.graphify(read, m, false, broken),
                        None => self.graphify(read, m, true, false),
                    }
                }
                let stale: Vec<usize> = failed.iter().map(|(m, _)| *m).collect();
                // One repository: `refresh` maps every error to `stale: []`.
                return Some(self.failure(if self.system { &stale } else { &[] }));
            }
            Plan::Ok | Plan::Merge | Plan::Build => {
                for &m in members {
                    self.graphify(read, m, true, false);
                }
            }
        }
        match plan {
            Plan::Merge => Some(self.failure(members)),
            Plan::Build => Some(self.failure(&[])),
            _ => {
                // A build reads every member's graph, changed or not.
                if self.disk.contains(&Graph::Broken) {
                    self.violations.push(format!(
                        "CompleteBuild: a build succeeded over a broken graph (disk {:?})",
                        self.disk
                    ));
                }
                if !self.handed.is_empty() {
                    self.violations.push(format!(
                        "StaleRunsAgain: a build succeeded while members {:?} may be stale",
                        self.handed
                    ));
                }
                self.snap = self
                    .disk
                    .iter()
                    .map(|g| match g {
                        Graph::At(v) => *v,
                        Graph::Broken => u32::MAX,
                    })
                    .collect();
                Some(Ok(Vec::new()))
            }
        }
    }
}

/// The scripted `start` of [`run_loop`]: checks what must hold when a
/// refresh starts, then runs it on a task that takes `duration` of paused
/// time. graphify reads the sources when the refresh starts or when it
/// ends (seeded): an edit after the read is not in the graph, and only its
/// own message can bring it in.
fn start(world: &Arc<Mutex<World>>, members: Vec<usize>) -> JoinHandle<Refreshed> {
    let (plan, duration, read, members) = {
        let mut w = world.lock().unwrap();
        // One repository: `run` refreshes the repository whatever members
        // it is given.
        let members = if w.system { members } else { vec![0] };
        w.refreshes += 1;
        w.running += 1;
        if w.running > 1 {
            w.violations
                .push("OneRefresh: two refresh tasks alive".to_owned());
        }
        if members.is_empty() {
            w.violations
                .push("StaleRunsAgain: a refresh started with no member".to_owned());
        }
        let left: Vec<usize> = w
            .handed
            .iter()
            .copied()
            .filter(|m| !members.contains(m))
            .collect();
        if !left.is_empty() {
            w.violations.push(format!(
                "StaleRunsAgain: a refresh of {members:?} leaves out {left:?}, whose graphs may be stale"
            ));
        }
        w.handed.extend(members.iter().copied());
        if w.refreshes > 1 && w.sent == 0 {
            w.seen.by_itself += 1;
        }
        let plan = w.plan(&members);
        let i = match plan {
            Plan::Ok => 0,
            Plan::Graphify(_) => 1,
            Plan::Preflight => 2,
            Plan::Merge => 3,
            Plan::Build => 4,
            Plan::Panic(..) => 5,
        };
        w.seen.plans[i] += 1;
        let duration = Duration::from_millis(w.rng.pick(&[0, 0, 50, 300, 1_500, 4_000, 90_000]));
        if duration > super::RETRY_FIRST {
            w.seen.slow += 1;
        }
        let early = w.rng.next() % 2 == 0;
        let read = early.then(|| w.src.clone());
        (plan, duration, read, members)
    };
    let world = Arc::clone(world);
    tokio::spawn(async move {
        tokio::time::sleep(duration).await;
        let result = {
            let mut w = world.lock().unwrap();
            w.running -= 1;
            w.sent = 0;
            let read = read.unwrap_or_else(|| w.src.clone());
            w.finish(&members, plan, &read)
        };
        match result {
            Some(r) => r,
            // A panic in the blocking task. `resume_unwind` skips the panic
            // hook, so thousands of schedules print nothing.
            None => std::panic::resume_unwind(Box::new("scripted panic")),
        }
    })
}

/// One step of a schedule.
#[derive(Debug, Clone, Copy)]
enum Step {
    Edit(usize),
    /// An edit whose event is lost: notify reports a rescan.
    Lost(usize),
    /// A change in an ignored path.
    Noise(usize),
}

/// Runs schedule `seed`; returns what went wrong, and what it exercised.
fn schedule(seed: u64) -> (Vec<String>, Seen) {
    let mut rng = Rng(seed);
    let system = rng.chance(60);
    let members = if system { 2 + rng.below(2) } else { 1 };
    let names: Vec<Option<String>> = (0..members)
        .map(|i| system.then(|| format!("m{i}")))
        .collect();
    let steps: Vec<(Duration, Step)> = (0..1 + rng.below(8))
        .map(|_| {
            let wait = rng.pick(&[0, 0, 100, 400, 500, 600, 1_200, 3_000, 10_000, 70_000]);
            let m = rng.below(members);
            let step = match rng.below(10) {
                0 | 1 => Step::Noise(m),
                2 => Step::Lost(m),
                _ => Step::Edit(m),
            };
            (Duration::from_millis(wait), step)
        })
        .collect();
    let world = Arc::new(Mutex::new(World {
        system,
        names: names.clone(),
        src: vec![0; members],
        disk: vec![Graph::At(0); members],
        snap: vec![0; members],
        handed: BTreeSet::new(),
        running: 0,
        refreshes: 0,
        fails_left: rng.below(4),
        rng: Rng(rng.next()),
        violations: Vec::new(),
        sent: 0,
        seen: Seen::default(),
    }));

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    let mut problems = runtime.block_on(async {
        let (events, mut seen) = broadcast::channel::<Event>(4096);
        let (tx, rx) = mpsc::unbounded_channel::<Msg>();
        let accept = |msg: Msg| -> Option<(usize, String)> {
            match msg {
                Msg::Path(_, p) if p.starts_with("graphify-out") => None,
                Msg::Path(i, p) => Some((i, p.display().to_string())),
                Msg::Rescan(i) => Some((i, ".".to_owned())),
            }
        };
        let w = Arc::clone(&world);
        let looped = tokio::spawn(async move {
            run_loop(events, DEBOUNCE, &names, accept, |m| start(&w, m), rx).await;
        });
        let mut n = 0;
        for (wait, step) in &steps {
            tokio::time::sleep(*wait).await;
            n += 1;
            let msg = match *step {
                Step::Edit(m) => {
                    world.lock().unwrap().src[m] += 1;
                    Msg::Path(m, PathBuf::from(format!("src/f{n}.rs")))
                }
                Step::Lost(m) => {
                    world.lock().unwrap().src[m] += 1;
                    Msg::Rescan(m)
                }
                Step::Noise(m) => Msg::Path(m, PathBuf::from("graphify-out/graph.json")),
            };
            {
                let mut w = world.lock().unwrap();
                w.sent += 1;
                if w.running > 0 {
                    w.seen.during += 1;
                }
            }
            tx.send(msg).unwrap();
        }
        tokio::time::sleep(SETTLE).await;

        let mut problems = Vec::new();
        let mut open = false;
        let mut started = 0;
        while let Ok(event) = seen.try_recv() {
            match event {
                Event::UpdateStarted { .. } => {
                    if open {
                        problems.push("StartedThenOneEnd: UpdateStarted while one is open".into());
                    }
                    open = true;
                    started += 1;
                }
                Event::GraphUpdated { .. } | Event::UpdateFailed { .. } => {
                    if !open {
                        problems.push("StartedThenOneEnd: an end with no UpdateStarted".into());
                    }
                    open = false;
                }
            }
        }
        let w = world.lock().unwrap();
        if open {
            problems.push("StartedEnds: an UpdateStarted has no end".into());
        }
        if started != w.refreshes {
            problems.push(format!(
                "{started} UpdateStarted for {} refreshes",
                w.refreshes
            ));
        }
        if w.running != 0 {
            problems.push("a refresh is still running after the schedule settled".into());
        }
        if w.snap != w.src {
            problems.push(format!(
                "Fresh: the served snapshot {:?} does not cover the sources {:?} once all is quiet",
                w.snap, w.src
            ));
        }
        drop(w);
        drop(tx);
        looped.abort();
        problems
    });
    let mut w = world.lock().unwrap();
    problems.append(&mut w.violations);
    if !problems.is_empty() {
        problems.push(format!("schedule: {steps:?}"));
    }
    (problems, w.seen)
}

#[test]
fn the_watch_loop_holds_the_model_over_seeded_schedules() {
    let one: Option<u64> = std::env::var("CAIRN_WATCH_SEED")
        .ok()
        .and_then(|s| s.parse().ok());
    let count: u64 = std::env::var("CAIRN_WATCH_SCHEDULES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10_000);
    let seeds: Vec<u64> = match one {
        Some(seed) => vec![seed],
        None => (0..count).collect(),
    };
    let mut seen = Seen::default();
    for &seed in &seeds {
        let (problems, s) = schedule(seed);
        assert!(
            problems.is_empty(),
            "seed {seed} (replay: CAIRN_WATCH_SEED={seed}):\n  {}",
            problems.join("\n  ")
        );
        seen.add(s);
    }
    eprintln!("{} schedules: {seen:?}", seeds.len());
    if one.is_none() && count >= 1_000 {
        assert!(
            seen.plans.iter().all(|&n| n > 0)
                && seen.during > 0
                && seen.by_itself > 0
                && seen.slow > 0,
            "the schedules missed a case: {seen:?}"
        );
    }
}
