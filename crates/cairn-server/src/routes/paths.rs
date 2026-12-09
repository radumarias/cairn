//! `listPaths`, `getPath` and `answerCheckpoint`.
//!
//! The paths come from `cairn_paths::generators::Curriculum`; each step that
//! can have a question gets one from `cairn_paths::checkpoints::Generator`
//! (`INFERRED` calls at 0.8 or better are allowed, and the edges that back an
//! answer carry their confidence). They are built once for each snapshot and
//! kept until the snapshot is replaced. An answer is graded by
//! `cairn_paths::checkpoints::grade` and by nothing else, against the
//! checkpoint the server holds, not one the client sends.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::routing::{get, post};
use axum::{Json, Router};
use cairn_core::{Edge, Error, Node, NodeId, Path, PathId, Step, StepId};
use cairn_paths::checkpoints::{Generator, Options, grade};
use cairn_paths::generators::Curriculum;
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

fn build(snap: &Snapshot, root: &std::path::Path) -> Built {
    let nodes: Nodes = snap
        .graph()
        .nodes()
        .map(|n| {
            let n = snap.node(&n.id).unwrap_or(n);
            (n.id.clone(), n.clone())
        })
        .collect();
    let lookup = |id: &NodeId| snap.node(id);
    let curriculum = Curriculum::new(snap.graph(), snap.hierarchy(), snap.areas())
        .with_nodes(&lookup)
        .with_repo(root);
    let mut paths: Vec<Path> = curriculum.paths().into_iter().map(|g| g.path).collect();
    let generator = Generator::new(snap.graph(), Some(snap.areas()), Options::default());
    for step in paths.iter_mut().flat_map(|p| &mut p.steps) {
        if step.checkpoint.is_none() {
            let seed = fnv(step.id.as_str());
            step.checkpoint = step
                .focus
                .iter()
                .find_map(|f| generator.generate_any(f, seed));
        }
    }
    Built { paths, nodes }
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Paths built for the snapshots seen lately. A snapshot never changes, so its
/// paths are worked out once.
static BUILT: Mutex<Vec<(Weak<Snapshot>, Arc<Built>)>> = Mutex::new(Vec::new());

/// The paths of `snap`, built on a blocking thread the first time.
pub(crate) async fn built(state: &AppState) -> Result<(Arc<Snapshot>, Arc<Built>), Error> {
    let snap = state.snapshot();
    let root = state.repo_root().to_owned();
    let s = Arc::clone(&snap);
    let built = tokio::task::spawn_blocking(move || {
        // The lock is held across the build, so requests that arrive together
        // build once.
        let mut seen = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
        seen.retain(|(w, _)| w.strong_count() > 0);
        if let Some((_, b)) = seen.iter().find(|(w, _)| w.as_ptr() == Arc::as_ptr(&s)) {
            return Arc::clone(b);
        }
        let b = Arc::new(build(&s, &root));
        seen.push((Arc::downgrade(&s), Arc::clone(&b)));
        b
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))?;
    Ok((snap, built))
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
