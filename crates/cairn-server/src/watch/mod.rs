//! Live refresh: watch the repository, run `graphify update` when files change,
//! swap the served snapshot and tell the open browser tabs.
//!
//! ```text
//! let _watch = cairn_server::watch::spawn(state.clone(), engine)?;
//! ```
//!
//! Keep the returned [`WatchHandle`] alive for as long as the server runs;
//! dropping it stops the watcher.
//!
//! In a system every member's directory is watched, with one debounce for
//! them all. A change in `cli` runs graphify for `cli` only, then the graphs
//! are staged and merged once (`engine::merge_current`), and the merged graph
//! is loaded (see [`system`]). Files in `UpdateStarted` are `<name>/<path>`.
//!
//! The snapshot is rebuilt over the whole graph after every update (of every
//! member in a system), so it is always what a full build gives, but from
//! the previous one ([`Snapshot::rebuild`], [`Snapshot::rebuild_system`]):
//! only the files whose bytes changed are parsed again (#226). If the
//! update, the merge, the load or the build fails, the previous snapshot
//! stays in place and `Event::UpdateFailed` is sent.
//!
//! A failed refresh runs again by itself, with no other change (#256): 1 s
//! after the failure, then 2 s, 4 s and so on after each failure in a row, at
//! most a minute apart, until one succeeds. The wait is never shorter than
//! the failed refresh took, so a graphify that times out runs at most half
//! the time. A new change starts the usual debounce at once and puts the
//! wait back to 1 s. So a graphify that fails quickly every time costs one
//! run, and one `UpdateStarted`/`UpdateFailed` pair, a minute once the first
//! few retries are over.

use std::collections::{BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use cairn_core::Node;
use cairn_core::NodeId;
use cairn_core::api::Event;
use cairn_graph::engine::{self, Engine};
use cairn_graph::load::load_graph;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::state::{AppState, Snapshot};

mod system;

// The watch loop under seeded schedules of changes and refreshes (FV6).
#[cfg(test)]
mod interleavings;

// Kani proofs, built only by `cargo kani`, which sets `cfg(kani)`.
#[cfg(kani)]
mod proofs;

/// Directories that are never watched, wherever they sit in the tree.
/// `.worktrees` is the usual home of git worktrees, which graphify skips too.
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "graphify-out",
    ".cairn",
    "target",
    "node_modules",
    ".worktrees",
];

/// How long a failed refresh waits before it runs again by itself. Each
/// failure in a row doubles the wait, up to [`RETRY_MAX`]; a success or a
/// new change puts it back to this. A refresh that took longer waits as long
/// as it took.
const RETRY_FIRST: Duration = Duration::from_secs(1);

/// The longest backoff before a failed refresh runs again by itself (a
/// refresh that took longer still waits as long as it took).
const RETRY_MAX: Duration = Duration::from_secs(60);

/// Why the watcher could not start.
#[derive(Debug, thiserror::Error)]
pub enum WatchError {
    /// The repository root cannot be resolved.
    #[error("cannot resolve {0}: {1}")]
    Root(PathBuf, std::io::Error),
    /// The operating system refused to watch the repository.
    #[error("cannot watch the repository: {0}")]
    Notify(#[from] notify::Error),
}

/// Timings of the watcher.
#[derive(Debug, Clone)]
pub struct WatchConfig {
    /// How long the repository (every member of a system) must be quiet
    /// before an update starts.
    pub debounce: Duration,
    /// How long one graphify run may take.
    pub timeout: Duration,
    /// Where graphify writes; `None` is `GRAPHIFY_OUT`, or `graphify-out`. A
    /// relative path is taken from the repository root, and in a system from
    /// each member's. It must be where graphify really writes (set
    /// `GRAPHIFY_OUT` to match).
    pub out_dir: Option<PathBuf>,
}

impl Default for WatchConfig {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(500),
            timeout: engine::DEFAULT_TIMEOUT,
            out_dir: None,
        }
    }
}

/// Keeps the watcher running; dropping it stops it.
#[derive(Debug)]
pub struct WatchHandle {
    _watchers: Vec<RecommendedWatcher>,
    task: JoinHandle<()>,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Starts watching the repository of `state`, or every member when it serves
/// a system, with the default timings. Must be called inside a tokio runtime.
pub fn spawn(state: AppState, engine: Engine) -> Result<WatchHandle, WatchError> {
    spawn_with(state, engine, WatchConfig::default())
}

/// [`spawn`] with explicit timings.
pub fn spawn_with(
    state: AppState,
    engine: Engine,
    config: WatchConfig,
) -> Result<WatchHandle, WatchError> {
    let snap = state.snapshot();
    // One repository: its root as given. A system: each member's directory
    // (the system's own directory is none of them and is not watched).
    let wanted: Vec<(Option<String>, PathBuf)> = if snap.roots().is_system() {
        snap.roots()
            .roots()
            .into_iter()
            .map(|(name, root)| (name.map(str::to_owned), root.to_path_buf()))
            .collect()
    } else {
        vec![(None, state.repo_root().to_path_buf())]
    };
    drop(snap);
    let mut members = Vec::with_capacity(wanted.len());
    for (name, given) in wanted {
        let root = given
            .canonicalize()
            .map_err(|e| WatchError::Root(given.clone(), e))?;
        let out_dir = match &config.out_dir {
            Some(o) => root.join(o),
            None => match std::env::var_os(engine::OUT_ENV).filter(|o| !o.is_empty()) {
                Some(o) => root.join(o),
                None => root.join("graphify-out"),
            },
        };
        let filter = Filter::new(&root, &out_dir);
        members.push(Watched {
            name,
            root,
            out_dir,
            filter,
        });
    }

    let (tx, rx) = mpsc::unbounded_channel::<Msg>();
    let mut watchers = Vec::with_capacity(members.len());
    for (i, m) in members.iter().enumerate() {
        let tx = tx.clone();
        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
                // A lost or failed watch may have missed changes: refresh to be safe.
                Err(_) => {
                    let _ = tx.send(Msg::Rescan(i));
                }
                Ok(ev) if ev.need_rescan() => {
                    let _ = tx.send(Msg::Rescan(i));
                }
                Ok(ev) if !matches!(ev.kind, EventKind::Access(_)) => {
                    for p in ev.paths {
                        let _ = tx.send(Msg::Path(i, p));
                    }
                }
                Ok(_) => {}
            })?;
        watcher.watch(&m.root, RecursiveMode::Recursive)?;
        watchers.push(watcher);
    }

    let task = tokio::spawn(run(state, Arc::new(engine), config, Arc::new(members), rx));
    Ok(WatchHandle {
        _watchers: watchers,
        task,
    })
}

/// One watched directory: the repository, or one member of a system.
struct Watched {
    /// The member's name; `None` for one repository.
    name: Option<String>,
    /// Canonical.
    root: PathBuf,
    /// Where graphify writes in it.
    out_dir: PathBuf,
    filter: Filter,
}

impl Watched {
    /// A path inside this directory as `UpdateStarted.files` names it. The
    /// directory itself (a rescan) is `.` in one repository and `<name>/.`
    /// in a system.
    fn shown(&self, rel: String) -> String {
        match &self.name {
            Some(name) => format!("{name}/{rel}"),
            None => rel,
        }
    }
}

async fn run(
    state: AppState,
    engine: Arc<Engine>,
    config: WatchConfig,
    members: Arc<Vec<Watched>>,
    rx: mpsc::UnboundedReceiver<Msg>,
) {
    let accept = |msg: Msg| -> Option<(usize, String)> {
        let (i, rel) = match msg {
            Msg::Path(i, p) => (i, members.get(i)?.filter.relative(&p)?),
            Msg::Rescan(i) => {
                // The events that were lost may have been the worktrees'.
                members.get(i)?.filter.forget_worktrees();
                (i, ".".to_owned())
            }
        };
        Some((i, members.get(i)?.shown(rel)))
    };
    let names: Vec<Option<String>> = members.iter().map(|m| m.name.clone()).collect();
    let timeout = config.timeout;
    let start = |changed_members: Vec<usize>| {
        let (st, eng, watched) = (state.clone(), Arc::clone(&engine), Arc::clone(&members));
        tokio::task::spawn_blocking(move || {
            let names: Vec<&str> = changed_members
                .iter()
                .filter_map(|&i| watched[i].name.as_deref())
                .collect();
            if names.is_empty() {
                let m = &watched[0];
                refresh(&st, &eng, &m.root, &m.out_dir, timeout).map_err(|message| {
                    system::Failure {
                        message,
                        stale: Vec::new(),
                    }
                })
            } else {
                system::refresh(&st, &eng, &names, timeout)
            }
        })
    };
    run_loop(state.events(), config.debounce, &names, accept, start, rx).await;
}

/// How a refresh ends: the ids of the nodes it changed, or why it failed.
type Refreshed = Result<Vec<NodeId>, system::Failure>;

/// The loop of [`run`], with what it needs from the world passed in, so that
/// `interleavings.rs` can drive it with scripted changes and refreshes under
/// paused time (FV6). `names` are the members' names (`None` for one
/// repository), `accept` turns a message into the member and the file it
/// names (`None`: ignore it), and `start` starts the refresh of the members
/// it is given, at least one, on a task of its own.
async fn run_loop(
    events: broadcast::Sender<Event>,
    debounce: Duration,
    names: &[Option<String>],
    accept: impl Fn(Msg) -> Option<(usize, String)>,
    start: impl Fn(Vec<usize>) -> JoinHandle<Refreshed>,
    mut rx: mpsc::UnboundedReceiver<Msg>,
) {
    let mut files: BTreeSet<String> = BTreeSet::new();
    let mut touched: BTreeSet<usize> = BTreeSet::new();
    // The members whose graphify run failed or did not happen in a refresh
    // that failed. Their graphs may still be old on disk, so they run again
    // with the next refresh: otherwise a change elsewhere would merge their
    // old graphs and report success.
    let mut retry: BTreeSet<usize> = BTreeSet::new();
    // After a failed refresh, how long to wait before it runs again by
    // itself (#256); `None` when nothing is pending. `backoff` is the wait
    // after the next failure: it doubles with each failure in a row, and a
    // success or an accepted change puts it back to the first.
    let mut again: Option<Duration> = None;
    let mut backoff = RETRY_FIRST;
    loop {
        let mut deadline = match again.take() {
            Some(wait) => tokio::time::Instant::now() + wait,
            None => {
                let Some(first) = rx.recv().await else {
                    return;
                };
                let Some((i, f)) = accept(first) else {
                    continue;
                };
                files.insert(f);
                touched.insert(i);
                backoff = RETRY_FIRST;
                tokio::time::Instant::now() + debounce
            }
        };
        // Debounce: wait until no relevant change has come for `debounce`, in
        // any member. Noise in ignored paths does not restart the wait. A
        // change during a retry's wait starts the debounce as usual.
        let mut closed = false;
        loop {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(msg)) => {
                    if let Some((i, f)) = accept(msg) {
                        files.insert(f);
                        touched.insert(i);
                        backoff = RETRY_FIRST;
                        deadline = tokio::time::Instant::now() + debounce;
                    }
                }
                // Every watcher is gone: run what is pending, then stop.
                Ok(None) => {
                    closed = true;
                    break;
                }
                Err(_) => break,
            }
        }
        let changed_files: Vec<String> = std::mem::take(&mut files).into_iter().collect();
        touched.append(&mut retry);
        let changed_members: Vec<usize> = std::mem::take(&mut touched).into_iter().collect();
        // If the task dies, none of them is known to be current.
        let attempted = changed_members.clone();
        let _ = events.send(Event::UpdateStarted {
            files: changed_files,
        });

        let began = tokio::time::Instant::now();
        let result = start(changed_members).await;
        let event = match result {
            Ok(Ok(changed)) => Event::GraphUpdated { changed },
            Ok(Err(failure)) => {
                retry.extend(names.iter().enumerate().filter_map(|(i, name)| {
                    let name = name.as_ref()?;
                    failure.stale.contains(name).then_some(i)
                }));
                Event::UpdateFailed {
                    message: failure.message,
                }
            }
            Err(e) => {
                retry.extend(attempted.iter().copied());
                Event::UpdateFailed {
                    message: format!("the update task failed: {e}"),
                }
            }
        };
        if matches!(event, Event::UpdateFailed { .. }) {
            // Run it again by itself after `backoff`: the members left in
            // `retry`, or, when the failure left none there (a failed load
            // or build, one repository), every member it attempted. Its
            // `UpdateStarted` lists only the files changed since this one
            // started (none, unless a change came meanwhile).
            if retry.is_empty() {
                touched.extend(attempted);
            }
            // Never shorter than the refresh took: a graphify that times out
            // every time then runs at most half the time.
            again = Some(backoff.max(began.elapsed()));
            backoff = (backoff * 2).min(RETRY_MAX);
        } else {
            backoff = RETRY_FIRST;
        }
        let _ = events.send(event);
        if closed {
            return;
        }
    }
}

/// Runs the update, loads the graph, swaps the snapshot and returns the ids of
/// the nodes that were added, changed or removed.
fn refresh(
    state: &AppState,
    engine: &Engine,
    root: &Path,
    out_dir: &Path,
    timeout: Duration,
) -> Result<Vec<NodeId>, String> {
    engine::update(engine, root, timeout).map_err(|e| e.to_string())?;
    let graph = load_graph(out_dir).map_err(|e| e.to_string())?;
    let old = state.snapshot();
    let new = old.rebuild(root, graph).map_err(|e| e.to_string())?;
    let changed = diff(&old, &new);
    state.replace_snapshot(new);
    Ok(changed)
}

/// Whether two versions of a node read the same. graphify renumbers the
/// communities of a whole repository on every update, so `community` says
/// nothing about the node itself and is left out.
fn same_content(a: &Node, b: &Node) -> bool {
    // Destructured, so a field added to `Node` fails to compile here until it
    // is decided whether it counts.
    let Node {
        id,
        label,
        kind,
        file,
        span,
        signature,
        doc,
        community: _,
        content_hash,
        category,
        complexity,
        summary,
    } = a;
    *id == b.id
        && *label == b.label
        && *kind == b.kind
        && *file == b.file
        && *span == b.span
        && *signature == b.signature
        && *doc == b.doc
        && *content_hash == b.content_hash
        && *category == b.category
        && *complexity == b.complexity
        && *summary == b.summary
}

/// The ids of the nodes that differ between two snapshots, sorted. A node whose
/// only difference is its community number is not listed.
fn diff(old: &Snapshot, new: &Snapshot) -> Vec<NodeId> {
    let mut ids: BTreeSet<NodeId> = BTreeSet::new();
    for n in new.graph().nodes() {
        let same = match (old.node(&n.id), new.node(&n.id)) {
            (Some(o), Some(m)) => same_content(o, m),
            _ => false,
        };
        if !same {
            ids.insert(n.id.clone());
        }
    }
    for n in old.graph().nodes() {
        if new.node(&n.id).is_none() {
            ids.insert(n.id.clone());
        }
    }
    ids.extend(regrouped(old, new));
    ids.into_iter().collect()
}

/// The nodes that graphify moved to another community, as opposed to the ones
/// that only got a new number with their whole community. Each old community is
/// matched to the new one that holds most of it, and the other way round; a node
/// is regrouped when its pair is not the best match of its old community or of
/// its new one, or when it gained or lost its community. A renumbering lists no
/// node; a merge or a split lists the smaller side. When two matches tie, the
/// lower number wins, so which side is listed can vary; the views reload either
/// way.
fn regrouped(old: &Snapshot, new: &Snapshot) -> Vec<NodeId> {
    let mut pairs: Vec<(NodeId, u32, u32)> = Vec::new();
    let mut lost: Vec<NodeId> = Vec::new();
    for n in new.graph().nodes() {
        if let (Some(o), Some(m)) = (old.node(&n.id), new.node(&n.id)) {
            match (o.community, m.community) {
                (Some(a), Some(b)) => pairs.push((n.id.clone(), a, b)),
                // Into or out of having a community at all.
                (None, Some(_)) | (Some(_), None) => lost.push(n.id.clone()),
                (None, None) => {}
            }
        }
    }
    let mut count: HashMap<(u32, u32), usize> = HashMap::new();
    for (_, a, b) in &pairs {
        *count.entry((*a, *b)).or_default() += 1;
    }
    let best = |key: fn(&(u32, u32)) -> u32| {
        let mut best: HashMap<u32, ((u32, u32), usize)> = HashMap::new();
        for (pair, c) in &count {
            let slot = best.entry(key(pair)).or_insert((*pair, 0));
            if *c > slot.1 || (*c == slot.1 && *pair < slot.0) {
                *slot = (*pair, *c);
            }
        }
        best
    };
    let by_old = best(|p| p.0);
    let by_new = best(|p| p.1);
    pairs
        .into_iter()
        .filter(|(_, a, b)| by_old[a].0 != (*a, *b) || by_new[b].0 != (*a, *b))
        .map(|(id, _, _)| id)
        .chain(lost)
        .collect()
}

/// What a watcher callback hands to the task: the index of the watched
/// directory it came from, and what happened there.
enum Msg {
    Path(usize, PathBuf),
    /// Changes may have been missed.
    Rescan(usize),
}

/// Decides which paths are worth an update.
struct Filter {
    root: PathBuf,
    out_dir: PathBuf,
    gitignore: Gitignore,
    /// `<root>/.git/worktrees`, where git lists the repository's worktrees.
    registry: PathBuf,
    worktrees: Mutex<Worktrees>,
}

/// The linked worktrees (`git worktree add`) of the repository that lie
/// inside it, wherever they are (`.claude/worktrees/<name>`, where Claude
/// Code works, is skipped by its name alone).
/// graphify leaves a worktree whose main checkout is the scanned directory
/// out of the graph, so an edit there changes nothing in it. Read from
/// `.git/worktrees/`, again whenever a change is seen there, so a worktree
/// added while Cairn runs is known from its first edit. The time of that
/// directory alone does not show every change: `git worktree add` writes an
/// entry's `gitdir` after it makes the entry, `git worktree move` rewrites
/// it in place, and two changes within one tick of a coarse clock leave the
/// time as it was. So an event from inside the registry reads it again too.
struct Worktrees {
    /// When `.git/worktrees/` last changed; `None` when it does not exist.
    stamp: Option<SystemTime>,
    /// The list must be read again although `stamp` did not move: an event
    /// came from the registry, events were lost, or a worktree was still
    /// being added when it was read.
    stale: bool,
    /// Canonical, each strictly inside the root: the worktrees listed whose
    /// `.git` file names their entry. A listed directory with no such file
    /// (none, or another repository's, as a submodule's) is no worktree to
    /// graphify, which scans it.
    roots: Vec<PathBuf>,
    /// Worktrees known before whose directory is gone, since the events of
    /// `git worktree remove` can come after git has forgotten the worktree.
    /// A directory made there anew is no worktree.
    gone: Vec<PathBuf>,
}

impl Worktrees {
    /// Reads `registry` again; `before` holds the worktrees known until now.
    fn read(registry: &Path, root: &Path, before: Vec<PathBuf>) -> Self {
        let stamp = modified(registry);
        let (roots, settled) = worktrees_in(registry, root);
        let mut gone: Vec<PathBuf> = Vec::new();
        for r in before {
            if !roots.contains(&r) && !gone.contains(&r) && r.symlink_metadata().is_err() {
                gone.push(r);
            }
        }
        Self {
            stamp,
            stale: !settled,
            roots,
            gone,
        }
    }
}

impl Filter {
    fn new(root: &Path, out_dir: &Path) -> Self {
        let mut b = GitignoreBuilder::new(root);
        // A missing or broken .gitignore only means fewer paths are ignored.
        let _ = b.add(root.join(".gitignore"));
        let _ = b.add(root.join(".git/info/exclude"));
        let registry = root.join(".git/worktrees");
        Self {
            root: root.to_path_buf(),
            out_dir: out_dir.to_path_buf(),
            gitignore: b.build().unwrap_or_else(|_| Gitignore::empty()),
            worktrees: Mutex::new(Worktrees::read(&registry, root, Vec::new())),
            registry,
        }
    }

    /// The path relative to the root with `/` separators, or `None` when a
    /// change to it must not start an update.
    fn relative(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.root).ok()?;
        if path.starts_with(&self.registry) {
            // `git worktree add`, `move` or `remove` at work.
            self.forget_worktrees();
            return None;
        }
        if rel.as_os_str().is_empty() || path.starts_with(&self.out_dir) {
            return None;
        }
        let mut parts = Vec::new();
        let mut parent = self.root.file_name().and_then(|n| n.to_str());
        for c in rel.components() {
            let Component::Normal(s) = c else { return None };
            let s = s.to_str()?;
            // graphify also skips a `worktrees` directory in a hidden one,
            // such as `.claude/worktrees/`, whatever it holds.
            if IGNORED_DIRS.contains(&s)
                || (s == "worktrees" && parent.is_some_and(|p| p.starts_with('.')))
            {
                return None;
            }
            parent = Some(s);
            parts.push(s);
        }
        if self
            .gitignore
            .matched_path_or_any_parents(path, path.is_dir())
            .is_ignore()
            || self.in_worktree(path)
        {
            return None;
        }
        Some(parts.join("/"))
    }

    /// Whether a change to `path` is one in a worktree of the repository:
    /// an edit in one, or a file gone from one, as when `git worktree remove`
    /// deletes it, or from one that is gone. A directory made anew where a
    /// worktree was is no worktree to graphify, which scans it, so an edit
    /// or a deletion there counts. One `stat` per call, and one more in a
    /// worktree; the worktrees are listed again only when they changed, or
    /// when a directory is made where one is or was: removed by hand, git
    /// still lists it, and the registry does not change.
    fn in_worktree(&self, path: &Path) -> bool {
        let stamp = modified(&self.registry);
        let mut known = self.worktrees.lock().unwrap_or_else(|e| e.into_inner());
        let remade = known.roots.iter().chain(&known.gone).any(|r| r == path)
            && path.symlink_metadata().is_ok();
        if remade || known.stale || known.stamp != stamp {
            let mut before = std::mem::take(&mut known.roots);
            before.append(&mut known.gone);
            *known = Worktrees::read(&self.registry, &self.root, before);
        }
        if let Some(wt) = known.roots.iter().find(|r| path.starts_with(r)) {
            return wt.join(".git").is_file() || path.symlink_metadata().is_err();
        }
        let Some(i) = known.gone.iter().position(|r| path.starts_with(r)) else {
            return false;
        };
        if known.gone[i].symlink_metadata().is_err() {
            return true;
        }
        // A directory made there since: no worktree, and a later deletion
        // of it is one graphify sees.
        known.gone.swap_remove(i);
        false
    }

    /// Makes the next call list the worktrees again.
    fn forget_worktrees(&self) {
        self.worktrees
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stale = true;
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The worktrees that `registry` (a repository's `.git/worktrees/`) lists
/// and that lie strictly inside `root`, and whether that list is settled:
/// an entry with no `gitdir` file yet is a `git worktree add` under way.
/// Each entry's `gitdir` file names the worktree's `.git`, as an absolute
/// path or one relative to the entry, and that `.git` file names the entry
/// back; a directory whose `.git` does not is scanned by graphify.
fn worktrees_in(registry: &Path, root: &Path) -> (Vec<PathBuf>, bool) {
    // graphify skips a worktree only when the repository's git directory,
    // resolved, is a `.git` inside the scanned directory. Through a `.git`
    // that links to one elsewhere, it scans the worktrees.
    let inside = registry
        .parent()
        .and_then(|g| g.canonicalize().ok())
        .is_some_and(|g| {
            g.file_name().is_some_and(|n| n == ".git")
                && g.parent().is_some_and(|p| p.starts_with(root))
        });
    if !inside {
        return (Vec::new(), true);
    }
    let Ok(entries) = std::fs::read_dir(registry) else {
        return (Vec::new(), true);
    };
    let mut settled = true;
    let mut roots = Vec::new();
    for e in entries.flatten() {
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let entry = e.path();
        let file = entry.join("gitdir");
        let dot_git = match small_file(&file) {
            Some(text) if !text.trim().is_empty() => text,
            // Not written yet, or being written. One that is no regular file
            // never will be.
            read => {
                if read.is_some() || file.symlink_metadata().is_err() {
                    settled = false;
                }
                continue;
            }
        };
        let dot_git = dot_git.trim();
        if is_remote(dot_git) {
            continue;
        }
        let dot_git = entry.join(dot_git);
        // A worktree whose directory is gone has nothing in it to skip.
        if let Some(Ok(wt)) = dot_git.parent().map(Path::canonicalize)
            && wt.starts_with(root)
            && wt != root
            && names_entry(&wt, &entry)
        {
            roots.push(wt);
        }
    }
    (roots, settled)
}

/// Whether the `.git` file of `wt` names `entry` as its git directory, as
/// the one `git worktree add` writes does. A submodule's names another.
fn names_entry(wt: &Path, entry: &Path) -> bool {
    let Some(text) = small_file(&wt.join(".git")) else {
        return false;
    };
    let Some(gitdir) = text.trim().strip_prefix("gitdir:").map(str::trim) else {
        return false;
    };
    if gitdir.is_empty() || is_remote(gitdir) {
        return false;
    }
    match (wt.join(gitdir).canonicalize(), entry.canonicalize()) {
        (Ok(named), Ok(entry)) => named == entry,
        _ => false,
    }
}

/// Whether a path read from a git file is on another host (`\\host\share`,
/// `//host/share`) or an NT object path (`\??\`). Reaching one makes Windows
/// sign in to the host it names (graphify refuses them for the same reason),
/// so it is never resolved: it names no worktree inside the repository.
fn is_remote(path: &str) -> bool {
    let path = path.replace('/', "\\");
    path.starts_with("\\\\") || path.starts_with("\\??\\")
}

/// The text of a small regular file, or `None`. A link, a FIFO or a device
/// (a `gitdir` or `.git` in a repository unpacked from an archive could be
/// one) is not read, and neither is more than any path takes.
fn small_file(path: &Path) -> Option<String> {
    use std::io::Read;
    const MAX: u64 = 64 * 1024;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `git worktree add <wt>` writes before its checkout: the entry
    /// `.git/worktrees/<name>/gitdir` naming the worktree's `.git` (absolute,
    /// or `relative` to the entry), and that `.git` file pointing back.
    fn add_worktree(root: &Path, name: &str, wt: &Path, relative: Option<&str>) {
        let entry = root.join(".git/worktrees").join(name);
        std::fs::create_dir_all(&entry).unwrap();
        std::fs::create_dir_all(wt).unwrap();
        let gitdir = match relative {
            Some(r) => r.to_owned(),
            None => git_path(&wt.join(".git")),
        };
        std::fs::write(entry.join("gitdir"), format!("{gitdir}\n")).unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", git_path(&entry))).unwrap();
    }

    /// `path` as git writes it in a `gitdir` or `.git` file. On Windows that
    /// is `C:/...`, never the `\\?\C:\...` that `canonicalize` gives, which
    /// `is_remote` refuses as it would refuse any path that starts `\\`.
    fn git_path(path: &Path) -> String {
        let text = path.display().to_string();
        if cfg!(windows) {
            text.strip_prefix(r"\\?\")
                .unwrap_or(&text)
                .replace('\\', "/")
        } else {
            text
        }
    }

    /// Writes `rel` under `root`, with its directories.
    fn touch(root: &Path, rel: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    #[test]
    fn filter_skips_worktrees_of_the_repository() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        add_worktree(&root, "feat", &root.join(".claude/worktrees/feat"), None);
        add_worktree(
            &root,
            "rel",
            &root.join("wt/rel"),
            Some("../../../wt/rel/.git"),
        );
        // A worktree outside the repository has nothing to skip in it.
        let outside = tempfile::tempdir().unwrap();
        add_worktree(&root, "outside", outside.path(), None);
        // An entry git still lists for a directory that is no longer a
        // worktree (removed by hand, then made again): graphify scans it.
        add_worktree(&root, "old", &root.join("old"), None);
        std::fs::remove_file(root.join("old/.git")).unwrap();
        // Another such entry, where a submodule now is: its `.git` names
        // another git directory, and graphify scans it.
        add_worktree(&root, "sub", &root.join("sub"), None);
        std::fs::write(root.join("sub/.git"), "gitdir: ../.git/modules/sub\n").unwrap();
        for f in [
            ".claude/worktrees/feat/src/lib.rs",
            "wt/rel/src/lib.rs",
            "old/a.rs",
            "sub/a.rs",
        ] {
            touch(&root, f);
        }

        let f = Filter::new(&root, &root.join("graphify-out"));
        for skipped in [
            ".claude/worktrees/feat/src/lib.rs",
            ".claude/worktrees/feat",
            "wt/rel/src/lib.rs",
            ".worktrees/b/src/lib.rs",
            // graphify skips these by name, worktrees or not.
            ".claude/worktrees/unlisted/a.rs",
            "a/.agents/worktrees/x/a.rs",
        ] {
            assert_eq!(f.relative(&root.join(skipped)), None, "{skipped}");
        }
        for kept in [
            ".claude/settings.json",
            "wt/other/a.rs",
            "wt/a.rs",
            "old/a.rs",
            "sub/a.rs",
            "src/worktrees/a.rs",
        ] {
            assert_eq!(f.relative(&root.join(kept)).as_deref(), Some(kept));
        }
        // graphify scans that directory, so a file gone from it counts too.
        std::fs::remove_file(root.join("old/a.rs")).unwrap();
        assert_eq!(
            f.relative(&root.join("old/a.rs")).as_deref(),
            Some("old/a.rs")
        );

        // A worktree added while the watcher runs is skipped from its first
        // edit, even with no event from the registry.
        let registry = root.join(".git/worktrees");
        let before = modified(&registry);
        add_worktree(&root, "other", &root.join("wt/other"), None);
        // On a file system with a coarse clock, change the registry again until its time moves.
        while modified(&registry) == before {
            std::thread::sleep(Duration::from_millis(50));
            std::fs::create_dir(registry.join("tick")).unwrap();
            std::fs::remove_dir(registry.join("tick")).unwrap();
        }
        assert_eq!(f.relative(&root.join("wt/other/a.rs")), None);
    }

    #[test]
    fn filter_follows_worktrees_as_git_adds_moves_and_removes_them() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let registry = root.join(".git/worktrees");
        let f = Filter::new(&root, &root.join("graphify-out"));

        // `git worktree add` makes the entry, then the worktree, and only
        // then writes the entry's `gitdir`: a read in between waits for it.
        std::fs::create_dir_all(registry.join("feat")).unwrap();
        std::fs::create_dir_all(root.join("feat")).unwrap();
        assert_eq!(f.relative(&root.join("feat")).as_deref(), Some("feat"));
        add_worktree(&root, "feat", &root.join("feat"), None);
        touch(&root, "feat/a.rs");
        assert_eq!(f.relative(&root.join("feat/a.rs")), None);

        // `git worktree move` renames the worktree and rewrites its `gitdir`
        // in place, which leaves the time of the registry as it was.
        std::fs::rename(root.join("feat"), root.join("moved")).unwrap();
        add_worktree(&root, "feat", &root.join("moved"), None);
        assert_eq!(f.relative(&registry.join("feat/gitdir")), None);
        assert_eq!(f.relative(&root.join("moved/a.rs")), None);
        // The old place, gone: its deletions are the worktree's...
        assert_eq!(f.relative(&root.join("feat/a.rs")), None);
        // ...but a directory made there anew is not a worktree.
        touch(&root, "feat/b.rs");
        assert_eq!(
            f.relative(&root.join("feat/b.rs")).as_deref(),
            Some("feat/b.rs")
        );
        // ...and neither is a file gone from it.
        std::fs::remove_file(root.join("feat/b.rs")).unwrap();
        assert_eq!(
            f.relative(&root.join("feat/b.rs")).as_deref(),
            Some("feat/b.rs")
        );

        // `git worktree remove` deletes the worktree, then forgets it; the
        // events of the deletion can come after.
        std::fs::remove_dir_all(root.join("moved")).unwrap();
        std::fs::remove_dir_all(registry.join("feat")).unwrap();
        assert_eq!(f.relative(&registry.join("feat")), None);
        assert_eq!(f.relative(&root.join("moved/a.rs")), None);
        assert_eq!(f.relative(&root.join("moved")), None);
    }

    #[test]
    fn a_directory_made_where_a_worktree_was_is_scanned() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let registry = root.join(".git/worktrees");
        add_worktree(&root, "feat", &root.join("feat"), None);
        add_worktree(&root, "old", &root.join("old"), None);
        touch(&root, "feat/a.rs");
        touch(&root, "old/a.rs");
        let f = Filter::new(&root, &root.join("graphify-out"));

        // `git worktree remove`, then a plain directory made there and
        // deleted whole: its deletions count.
        std::fs::remove_dir_all(root.join("feat")).unwrap();
        std::fs::remove_dir_all(registry.join("feat")).unwrap();
        assert_eq!(f.relative(&registry.join("feat")), None);
        assert_eq!(f.relative(&root.join("feat/a.rs")), None);
        touch(&root, "feat/b.rs");
        assert_eq!(f.relative(&root.join("feat")).as_deref(), Some("feat"));
        std::fs::remove_dir_all(root.join("feat")).unwrap();
        assert_eq!(
            f.relative(&root.join("feat/b.rs")).as_deref(),
            Some("feat/b.rs")
        );

        // Removed by hand, so git still lists it, then made again: a file
        // gone from it counts.
        std::fs::remove_dir_all(root.join("old")).unwrap();
        assert_eq!(f.relative(&root.join("old/a.rs")), None);
        touch(&root, "old/b.rs");
        assert_eq!(f.relative(&root.join("old")).as_deref(), Some("old"));
        std::fs::remove_file(root.join("old/b.rs")).unwrap();
        assert_eq!(
            f.relative(&root.join("old/b.rs")).as_deref(),
            Some("old/b.rs")
        );
    }

    #[test]
    fn a_gitdir_on_another_host_is_never_resolved() {
        for remote in [
            r"\\host\share\wt\.git",
            "//host/share/wt/.git",
            r"\\?\UNC\host\share\wt\.git",
            r"\??\UNC\host\share\wt\.git",
        ] {
            assert!(is_remote(remote), "{remote}");
        }
        for local in [
            "/home/a/repo/wt/.git",
            "C:/repo/wt/.git",
            "../../../wt/.git",
        ] {
            assert!(!is_remote(local), "{local}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_gitdir_that_is_no_regular_file_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let entry = root.join(".git/worktrees/zero");
        std::fs::create_dir_all(&entry).unwrap();
        std::os::unix::fs::symlink("/dev/zero", entry.join("gitdir")).unwrap();
        let (roots, settled) = worktrees_in(&root.join(".git/worktrees"), &root);
        assert!(roots.is_empty());
        assert!(settled);
    }

    #[cfg(unix)]
    #[test]
    fn worktrees_of_a_git_directory_elsewhere_are_scanned() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let git = elsewhere.path().canonicalize().unwrap().join(".git");
        std::fs::create_dir_all(&git).unwrap();
        std::os::unix::fs::symlink(&git, root.join(".git")).unwrap();
        // The entry is written through the link, as git does.
        add_worktree(&root, "feat", &root.join("wt/feat"), None);
        touch(&root, "wt/feat/a.rs");
        let f = Filter::new(&root, &root.join("graphify-out"));
        assert_eq!(
            f.relative(&root.join("wt/feat/a.rs")).as_deref(),
            Some("wt/feat/a.rs")
        );
    }

    #[test]
    fn filter_skips_generated_and_ignored_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join(".gitignore"), "*.log\nscratch/\n").unwrap();
        let f = Filter::new(&root, &root.join("graphify-out"));
        for skipped in [
            ".git/HEAD",
            "graphify-out/graph.json",
            ".cairn/cache",
            "target/debug/x",
            "a/node_modules/b.js",
            "run.log",
            "scratch/a.rs",
        ] {
            assert_eq!(f.relative(&root.join(skipped)), None, "{skipped}");
        }
        assert_eq!(
            f.relative(&root.join("src/main.rs")).as_deref(),
            Some("src/main.rs")
        );
        assert_eq!(f.relative(&root), None);
        assert_eq!(f.relative(Path::new("/elsewhere/x.rs")), None);
    }

    #[test]
    fn a_new_community_number_is_not_a_change() {
        let node = Node {
            id: NodeId::from("a"),
            label: "a".into(),
            kind: cairn_core::NodeKind::Function,
            file: Some("src/a.rs".into()),
            span: None,
            signature: None,
            doc: None,
            community: Some(1),
            content_hash: Some("h".into()),
            category: Default::default(),
            complexity: None,
            summary: None,
        };
        let mut renumbered = node.clone();
        renumbered.community = Some(2);
        assert!(same_content(&node, &renumbered));
        renumbered.content_hash = Some("other".into());
        assert!(!same_content(&node, &renumbered));
    }

    /// A graph of nodes `n0..`, one per entry: its community and the line it is on.
    fn snapshot(nodes: &[(u32, u32)]) -> Snapshot {
        let nodes: Vec<_> = nodes
            .iter()
            .enumerate()
            .map(|(i, (community, line))| {
                serde_json::json!({"id": format!("n{i}"), "label": format!("f{i}()"),
                    "source_file": format!("src/f{i}.rs"),
                    "source_location": format!("L{line}"), "community": community})
            })
            .collect();
        let graph = serde_json::json!({
            "directed": true,
            "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
            "nodes": nodes,
            "links": [],
        });
        let graph = cairn_graph::load::parse_graph(graph.to_string().as_bytes()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        Snapshot::build(dir.path(), graph).unwrap()
    }

    fn ids(v: Vec<NodeId>) -> Vec<String> {
        v.iter().map(|i| i.as_str().to_owned()).collect()
    }

    #[test]
    fn diff_lists_moved_nodes_and_not_renumbered_ones() {
        // Every community is renumbered. Only n1's code moved, then only n2's
        // community.
        let old = snapshot(&[(1, 1), (1, 5), (1, 1), (2, 1), (2, 1)]);
        assert_eq!(
            ids(diff(
                &old,
                &snapshot(&[(9, 1), (9, 6), (9, 1), (4, 1), (4, 1)])
            )),
            ["n1"]
        );
        assert!(diff(&old, &snapshot(&[(9, 1), (9, 5), (9, 1), (4, 1), (4, 1)])).is_empty());
        assert_eq!(
            ids(diff(
                &old,
                &snapshot(&[(9, 1), (9, 5), (4, 1), (4, 1), (4, 1)])
            )),
            ["n2"]
        );
    }

    #[test]
    fn diff_lists_added_and_removed_nodes() {
        let old = snapshot(&[(1, 1), (1, 1)]);
        assert_eq!(ids(diff(&old, &snapshot(&[(1, 1)]))), ["n1"]);
        assert_eq!(
            ids(diff(&old, &snapshot(&[(1, 1), (1, 1), (1, 1)]))),
            ["n2"]
        );
    }

    #[test]
    fn diff_lists_the_smaller_side_of_a_merge_or_split() {
        // Communities 1 (n0..n2) and 2 (n3) merge: n3 changed group.
        let old = snapshot(&[(1, 1), (1, 1), (1, 1), (2, 1)]);
        assert_eq!(
            ids(diff(&old, &snapshot(&[(5, 1), (5, 1), (5, 1), (5, 1)]))),
            ["n3"]
        );
        // Community 1 splits: n2 leaves.
        assert_eq!(
            ids(diff(&old, &snapshot(&[(7, 1), (7, 1), (8, 1), (9, 1)]))),
            ["n2"]
        );
    }
}
