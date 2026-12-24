//! `listPaths`, `getPath` and `answerCheckpoint`.
//!
//! The paths come from `cairn_paths::generators::Curriculum`; each step that
//! can have a question gets one from `cairn_paths::checkpoints::Generator`
//! (`INFERRED` calls at 0.8 or better are allowed, and the edges that back an
//! answer carry their confidence). They are built once for each snapshot and
//! kept until the snapshot is replaced; `warm_in_background` builds them when the
//! server starts and after each `graph_updated`. An answer is graded by
//! `cairn_paths::checkpoints::grade` and by nothing else, against the
//! checkpoint the server holds, not one the client sends.

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::routing::{get, post};
use axum::{Json, Router};
use cairn_core::{Edge, Error, Node, NodeId, Path, PathId, Step, StepId};
use cairn_paths::checkpoints::{Generator, Options, grade};
use cairn_paths::generators::Curriculum;
use cairn_paths::plans::{Composer, MAX_DIR_ENTRIES, MAX_PLAN_BYTES, MAX_PLAN_FILES, read_plans};
use cairn_paths::progress::{Nodes, record_checkpoint};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::state::{AppState, Snapshot};

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/paths", get(list_paths))
        .route("/api/path", get(get_path))
        .route("/api/checkpoint", post(answer_checkpoint))
}

/// The paths of one snapshot, checkpoints attached, and the enriched nodes the
/// progress functions read.
#[derive(Debug)]
pub(crate) struct Built {
    pub paths: Vec<Path>,
    pub nodes: Nodes,
}

impl Built {
    pub fn step(&self, id: &StepId) -> Option<&Step> {
        self.paths
            .iter()
            .flat_map(|p| &p.steps)
            .find(|s| &s.id == id)
    }
}

/// The generated paths of one snapshot, checkpoints attached.
fn build(snap: &Snapshot) -> Built {
    BUILDS.fetch_add(1, Ordering::Relaxed);
    let nodes: Nodes = snap
        .graph()
        .nodes()
        .map(|n| {
            let n = snap.node(&n.id).unwrap_or(n);
            (n.id.clone(), n.clone())
        })
        .collect();
    let lookup = |id: &NodeId| snap.node(id);
    let curriculum = curriculum(snap, &lookup);
    let mut paths: Vec<Path> = curriculum.paths().into_iter().map(|g| g.path).collect();
    attach_checkpoints(snap, &mut paths);
    Built { paths, nodes }
}

/// The curriculum of `snap`, reading files through its roots.
fn curriculum<'a>(
    snap: &'a Snapshot,
    lookup: &'a (dyn Fn(&NodeId) -> Option<&'a Node> + Sync),
) -> Curriculum<'a> {
    Curriculum::new(snap.graph(), snap.hierarchy(), snap.areas())
        .with_nodes(lookup)
        .with_repo(snap.roots())
}

/// The most threads that attach checkpoints, so that a build after a save leaves
/// cores for the editor and the server's own requests.
const MAX_THREADS: usize = 4;

fn attach_checkpoints(snap: &Snapshot, paths: &mut [Path]) {
    let generator = Generator::new(snap.graph(), Some(snap.areas()), Options::default());
    let mut steps: Vec<&mut Step> = paths
        .iter_mut()
        .flat_map(|p| &mut p.steps)
        .filter(|s| s.checkpoint.is_none())
        .collect();
    // Each question reads the graph and nothing else, and its seed comes from
    // the step's id, so the steps can be shared between threads and the result
    // does not depend on how. A large graph has hundreds of steps and each
    // question scans all the nodes for wrong choices, and some steps cost far
    // more than others, so threads take the next step as they finish one.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(MAX_THREADS));
    let queue = Mutex::new(steps.drain(..));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().unwrap_or_else(PoisonError::into_inner).next();
                    let Some(step) = next else { break };
                    let seed = fnv(step.id.as_str());
                    step.checkpoint = step
                        .focus
                        .iter()
                        .find_map(|f| generator.generate_any(f, seed));
                }
            });
        }
    });
}

/// The plans of the repository composed over `base`, then `base`'s paths:
/// plans come first, in the order of their file names.
fn with_plans(snap: &Snapshot, root: &std::path::Path, base: &Arc<Built>) -> Arc<Built> {
    let inputs = read_plans(root);
    if inputs.is_empty() {
        // No plans: serve the generated paths as they are, with no second copy.
        return Arc::clone(base);
    }
    COMPOSED.fetch_add(1, Ordering::Relaxed);
    let lookup = |id: &NodeId| snap.node(id);
    let curriculum = curriculum(snap, &lookup);
    // `Composer` is not `Sync`: one is built here, on this thread.
    let composer = Composer::new(&curriculum, &base.paths);
    let mut paths: Vec<Path> = composer
        .compose_all(&inputs)
        .into_iter()
        .map(|p| p.path)
        .collect();
    attach_checkpoints(snap, &mut paths);
    paths.extend(base.paths.iter().cloned());
    Arc::new(Built {
        paths,
        nodes: base.nodes.clone(),
    })
}

/// How many times the generated paths of a snapshot were built since the
/// process began. Read by the tests: a request after the background build must
/// not add to it.
#[doc(hidden)]
pub static BUILDS: AtomicUsize = AtomicUsize::new(0);

/// How many times plans were composed since the process began. Read by the
/// tests: an unchanged plan directory must not add to it.
#[doc(hidden)]
pub static COMPOSED: AtomicUsize = AtomicUsize::new(0);

/// What [`plan_fingerprint`] read.
#[doc(hidden)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Reads {
    /// Files opened.
    pub files: usize,
    /// Bytes read from them.
    pub bytes: u64,
    /// The most bytes read from one file.
    pub largest: u64,
}

fn is_real_dir(path: &std::path::Path) -> Option<bool> {
    std::fs::symlink_metadata(path).ok().map(|m| m.is_dir())
}

/// A hash of the plan directory that changes when a plan file's bytes do, even
/// when its size and modification time do not. It is bounded as composing is:
/// the first [`MAX_PLAN_FILES`] `*.toml` names and the count of the rest; for
/// each its name and a hash of its bytes when it is a regular file of at most
/// [`MAX_PLAN_BYTES`], else its name and size only; a directory of more than
/// [`MAX_DIR_ENTRIES`] entries is not listed further. No link is followed.
#[doc(hidden)]
pub fn plan_fingerprint(root: &std::path::Path, reads: &mut Reads) -> u64 {
    let mut h = DefaultHasher::new();
    let cairn = root.join(".cairn");
    let dir = cairn.join("plans");
    let state = (is_real_dir(&cairn), is_real_dir(&dir));
    state.hash(&mut h);
    if state != (Some(true), Some(true)) {
        return h.finish();
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        "unreadable".hash(&mut h);
        return h.finish();
    };
    let mut names = Vec::new();
    for (i, entry) in entries.enumerate() {
        if i == MAX_DIR_ENTRIES {
            "too large".hash(&mut h);
            return h.finish();
        }
        let Ok(entry) = entry else {
            "unreadable".hash(&mut h);
            return h.finish();
        };
        let name = entry.file_name();
        let b = name.as_encoded_bytes();
        if b.len() >= 5 && b[b.len() - 5..].eq_ignore_ascii_case(b".toml") {
            names.push(name);
        }
    }
    names.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
    names.len().saturating_sub(MAX_PLAN_FILES).hash(&mut h);
    names.truncate(MAX_PLAN_FILES);
    for name in names {
        name.as_encoded_bytes().hash(&mut h);
        let path = dir.join(&name);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            "gone".hash(&mut h);
            continue;
        };
        meta.len().hash(&mut h);
        if !meta.file_type().is_file() || meta.len() > MAX_PLAN_BYTES {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            "unopened".hash(&mut h);
            continue;
        };
        let mut bytes = Vec::new();
        // Never past the limit, whatever the file grew to since the check.
        let Ok(n) = file.take(MAX_PLAN_BYTES + 1).read_to_end(&mut bytes) else {
            "read error".hash(&mut h);
            continue;
        };
        reads.files += 1;
        reads.bytes += n as u64;
        reads.largest = reads.largest.max(n as u64);
        bytes.hash(&mut h);
    }
    h.finish()
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What is kept for one snapshot: its generated paths, and the paths with the
/// plans over them for the plan directory as `fingerprint` saw it.
struct Cached {
    snap: Weak<Snapshot>,
    base: Arc<Built>,
    full: Option<(u64, Arc<Built>)>,
}

/// Paths built for the snapshots seen lately. A snapshot never changes, so its
/// generated paths are worked out once; the plans are composed again only when
/// the plan directory's fingerprint changes (the watcher ignores `.cairn/`, so
/// an edit to a plan makes no new snapshot).
static BUILT: Mutex<Vec<Cached>> = Mutex::new(Vec::new());

/// Where the paths of `snap` are in `seen`, built the first time. Call it with
/// the lock on [`BUILT`], so requests that arrive together build once.
fn position(seen: &mut Vec<Cached>, snap: &Arc<Snapshot>) -> usize {
    seen.retain(|c| c.snap.strong_count() > 0);
    match seen
        .iter()
        .position(|c| c.snap.as_ptr() == Arc::as_ptr(snap))
    {
        Some(at) => at,
        None => {
            seen.push(Cached {
                snap: Arc::downgrade(snap),
                base: Arc::new(build(snap)),
                full: None,
            });
            seen.len() - 1
        }
    }
}

/// The paths of the current snapshot, built on a blocking thread the first
/// time.
pub(crate) async fn built(state: &AppState) -> Result<(Arc<Snapshot>, Arc<Built>), Error> {
    let snap = state.snapshot();
    let root = state.repo_root().to_owned();
    let s = Arc::clone(&snap);
    let built = tokio::task::spawn_blocking(move || {
        let mut seen = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
        // Inside the lock, so a slow request never stores an older fingerprint
        // over a newer one.
        let fingerprint = plan_fingerprint(&root, &mut Reads::default());
        let at = position(&mut seen, &s);
        let c = &mut seen[at];
        match &c.full {
            Some((f, full)) if *f == fingerprint => Arc::clone(full),
            _ => {
                let full = with_plans(&s, &root, &c.base);
                c.full = Some((fingerprint, Arc::clone(&full)));
                full
            }
        }
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))?;
    Ok((snap, built))
}

/// The generated paths of `snap` alone, without the plans. Call it on a
/// blocking thread.
pub(crate) fn generated(snap: &Arc<Snapshot>) -> Arc<Built> {
    let mut seen = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
    let at = position(&mut seen, snap);
    Arc::clone(&seen[at].base)
}

/// Builds the paths of the current snapshot now and again after each
/// `graph_updated`, so that the first request finds them done. On a graph of
/// 50,000 nodes the build takes seconds, and a save would otherwise make the
/// next reader wait for it. A request that arrives meanwhile waits for the
/// build under way; nothing is built twice. The task lives as long as the
/// runtime (the state it holds owns the event channel), so call it once per
/// server. A save during a build does not stop it: the new snapshot is built
/// when it ends.
pub fn warm_in_background(state: &AppState) {
    use tokio::sync::broadcast::error::RecvError;
    let state = state.clone();
    let mut events = state.events().subscribe();
    tokio::spawn(async move {
        loop {
            // A failure is the next request's to report.
            let _ = built(&state).await;
            loop {
                match events.recv().await {
                    Ok(cairn_core::api::Event::GraphUpdated { .. }) | Err(RecvError::Lagged(_)) => {
                        break;
                    }
                    Ok(_) => {}
                    Err(RecvError::Closed) => return,
                }
            }
        }
    });
}

/// `Query` whose failure is an `invalid_request` `ErrorBody`.
pub(crate) struct Q<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Q<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|q| Self(q.0))
            .map_err(|e| Error::InvalidRequest(e.body_text()).into())
    }
}

/// `Json` whose failure is an `invalid_request` `ErrorBody`.
pub(crate) struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        Json::<T>::from_request(req, state)
            .await
            .map(|j| Self(j.0))
            .map_err(|e: JsonRejection| Error::InvalidRequest(e.body_text()).into())
    }
}

#[derive(Serialize)]
struct PathList {
    paths: Vec<Path>,
}

#[derive(Serialize)]
struct PathView {
    path: Path,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct PathQuery {
    id: PathId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckpointAnswer {
    step: StepId,
    answer: Vec<NodeId>,
}

#[derive(Serialize)]
struct CheckpointResult {
    correct: bool,
    expected: Vec<NodeId>,
    edges: Vec<Edge>,
}

async fn list_paths(State(state): State<AppState>) -> ApiResult<PathList> {
    let (_, built) = built(&state).await?;
    Ok(Json(PathList {
        paths: built.paths.clone(),
    }))
}

async fn get_path(State(state): State<AppState>, Q(q): Q<PathQuery>) -> ApiResult<PathView> {
    let (_, built) = built(&state).await?;
    let path = built
        .paths
        .iter()
        .find(|p| p.id == q.id)
        .ok_or_else(|| Error::NotFound(format!("path {}", q.id)))?;
    // Every node the steps and their checkpoints name, once.
    let mut seen = HashSet::new();
    let nodes = path
        .steps
        .iter()
        .flat_map(|s| {
            let cp = s.checkpoint.iter().flat_map(|c| {
                std::iter::once(&c.subject)
                    .chain(&c.choices)
                    .chain(&c.expected)
            });
            let edges = s
                .checkpoint
                .iter()
                .flat_map(|c| &c.edges)
                .flat_map(|e| [&e.source, &e.target]);
            s.focus.iter().chain(cp).chain(edges)
        })
        .filter(|id| seen.insert(*id))
        .filter_map(|id| built.nodes.get(id).cloned())
        .collect();
    Ok(Json(PathView {
        path: path.clone(),
        nodes,
    }))
}

async fn answer_checkpoint(
    State(state): State<AppState>,
    Body(req): Body<CheckpointAnswer>,
) -> ApiResult<CheckpointResult> {
    let (_, built) = built(&state).await?;
    let step = built
        .step(&req.step)
        .ok_or_else(|| Error::NotFound(format!("step {}", req.step)))?;
    let checkpoint = step
        .checkpoint
        .as_ref()
        .ok_or_else(|| Error::NotFound(format!("checkpoint of step {}", req.step)))?;
    // The latest answer wins: a retry replaces an earlier result.
    let verdict = grade(checkpoint, &req.answer);
    let record = record_checkpoint(step, verdict.correct, &built.nodes);
    let root = state.repo_root().to_owned();
    tokio::task::spawn_blocking(move || -> Result<(), Error> {
        let _guard = super::progress::lock();
        super::progress::store(&root)?
            .set_progress(&record)
            .map_err(|e| Error::Internal(e.to_string()))
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))??;
    Ok(Json(CheckpointResult {
        correct: verdict.correct,
        expected: checkpoint.expected.clone(),
        edges: verdict.edges,
    }))
}
