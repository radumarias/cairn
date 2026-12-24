//! `getTrail`, `getTrailProgress` and `saveTrailProgress`.
//!
//! The chapters come from `cairn_paths::trail`. They are built once for each
//! snapshot, in the background when the server starts and after each
//! `graph_updated`, and again when a trail file has changed.
//!
//! The reader's place in the trail is one value in the store
//! (`.cairn/cairn.db`). The page sends the whole of it after each change.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::extract::{DefaultBodyLimit, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::trail::{Trail, TrailDepth, TrailProgress};
use cairn_core::{Error, NodeId};
use cairn_paths::entry::{Context, Detectors, EntryKind};
use cairn_paths::trail::{self, Input};
use cairn_store::StoreError;

use super::atlas;
use super::paths::{Body, generated};
use super::progress::store;
use crate::error::{ApiError, ApiResult};
use crate::state::{AppState, Snapshot};
use crate::trail_files::{self, Now};

/// The most the reader's place may weigh: a few thousand stops and the notes
/// at the ends of the chapters.
const MAX_PROGRESS_BYTES: usize = 1024 * 1024;

/// The name of the setting that holds the reader's place.
const PROGRESS: &str = "trail_progress";

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/trail", get(get_trail)).route(
        "/api/trail/progress",
        get(get_progress)
            .post(save_progress)
            .layer(DefaultBodyLimit::max(MAX_PROGRESS_BYTES)),
    )
}

struct Cached {
    snap: Weak<Snapshot>,
    /// The trail files it is made from.
    fingerprint: u64,
    trail: Arc<Trail>,
}

/// The trails of the snapshots seen lately.
static BUILT: Mutex<Vec<Cached>> = Mutex::new(Vec::new());

/// The trail of `snap`, built the first time. It reads files and may build the
/// atlas and the paths, so call it on a blocking thread.
fn built(state: &AppState, snap: &Arc<Snapshot>) -> Arc<Trail> {
    let files = trail_files::now(state.repo_root());
    // The lock is held across the build, so requests that arrive together
    // build once.
    let mut seen = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
    seen.retain(|c| c.snap.strong_count() > 0);
    let at = seen
        .iter()
        .position(|c| c.snap.as_ptr() == Arc::as_ptr(snap));
    if let Some(at) = at {
        if seen[at].fingerprint == files.fingerprint {
            return Arc::clone(&seen[at].trail);
        }
        seen.swap_remove(at);
    }
    let trail = Arc::new(build(&files, snap));
    seen.push(Cached {
        snap: Arc::downgrade(snap),
        fingerprint: files.fingerprint,
        trail: Arc::clone(&trail),
    });
    trail
}

fn build(files: &Now, snap: &Arc<Snapshot>) -> Trail {
    let atlas = atlas::built_by(&files.plan, snap);
    let paths = generated(snap);
    let lookup = |id: &NodeId| snap.node(id);
    let entries: HashMap<NodeId, EntryKind> = Detectors::default()
        .detect(&Context::new(snap.graph()).with_nodes(&lookup))
        .into_iter()
        .map(|e| (e.node, e.kind))
        .collect();
    trail::build(&Input {
        atlas: &atlas,
        graph: snap.graph(),
        roots: snap.roots(),
        areas: snap.areas(),
        paths: &paths.paths,
        entries: &entries,
        files: &files.files,
    })
}

/// The trail of the repository at `root` as `getTrail` gives it, for a program
/// that starts no server. It reads files, so call it on a blocking thread.
pub fn trail_of(root: &Path, snap: &Arc<Snapshot>) -> Trail {
    build(&trail_files::now(root), snap)
}

/// [`trail_of`] with `text` as the trail file `name`, in place of the one of
/// that name: what the trail would be if the file was saved.
pub fn trail_with(root: &Path, snap: &Arc<Snapshot>, name: &str, text: &str) -> Trail {
    build(&trail_files::with(root, name, text), snap)
}

async fn get_trail(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let snap = state.snapshot();
    // Written on the blocking thread too: a trail can be a megabyte, and it is
    // shared, not copied.
    let body = tokio::task::spawn_blocking(move || serde_json::to_vec(&*built(&state, &snap)))
        .await
        .map_err(internal)?
        .map_err(internal)?;
    Ok(([(header::CONTENT_TYPE, "application/json")], body))
}

fn internal(e: impl ToString) -> Error {
    Error::Internal(e.to_string())
}

/// The place of a reader who has not begun.
fn beginning() -> TrailProgress {
    TrailProgress {
        read: Vec::new(),
        answers: Vec::new(),
        notes: Vec::new(),
        last: None,
        route: None,
        depth: TrailDepth::Learn,
    }
}

async fn get_progress(State(state): State<AppState>) -> ApiResult<TrailProgress> {
    let root = state.repo_root().to_owned();
    let progress = tokio::task::spawn_blocking(move || -> Result<TrailProgress, Error> {
        let kept = store(&root)?.get_setting(PROGRESS).map_err(internal)?;
        // A value that an older or newer version wrote in another form is as
        // good as none.
        Ok(kept
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(beginning))
    })
    .await
    .map_err(internal)??;
    Ok(Json(progress))
}

async fn save_progress(
    State(state): State<AppState>,
    Body(progress): Body<TrailProgress>,
) -> ApiResult<TrailProgress> {
    let root = state.repo_root().to_owned();
    let progress = tokio::task::spawn_blocking(move || -> Result<TrailProgress, Error> {
        let text = serde_json::to_string(&progress).map_err(internal)?;
        match store(&root)?.set_setting(PROGRESS, &text) {
            Ok(()) => Ok(progress),
            // Something in a note reads like a key. Cairn stores none (R3).
            Err(e @ StoreError::CredentialValue(_)) => Err(Error::InvalidRequest(e.to_string())),
            Err(e) => Err(internal(e)),
        }
    })
    .await
    .map_err(internal)??;
    Ok(Json(progress))
}

/// Builds the trail of the current snapshot now and again after each
/// `graph_updated`, so that the first request finds it done. The task lives as
/// long as the runtime; call it once per server.
pub fn warm_in_background(state: &AppState) {
    use tokio::sync::broadcast::error::RecvError;
    let state = state.clone();
    let mut events = state.events().subscribe();
    tokio::spawn(async move {
        loop {
            let (now, snap) = (state.clone(), state.snapshot());
            // A failure is the next request's to report.
            let _ = tokio::task::spawn_blocking(move || built(&now, &snap)).await;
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
