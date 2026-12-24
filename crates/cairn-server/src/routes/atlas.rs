//! `getAtlas` and `getIdeas`.
//!
//! The atlas comes from `cairn_paths::atlas`. It is built once for each
//! snapshot, and again when the trail files lay the map out in another way; [`warm_in_background`]
//! builds it when the server starts and after each `graph_updated`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::atlas::{Atlas, IdeaMark, LanguageIdeas};
use cairn_core::{Error, NodeCategory, NodeId};
use cairn_enrich::concepts::{Concept, tag_source};
use cairn_enrich::lang;
use cairn_paths::atlas::{self, Input, Plan, is_plain_file};
use cairn_paths::entry::Context;
use serde::Deserialize;

use super::explorer::Q;
use crate::error::{ApiError, ApiResult};
use crate::state::{AppState, Snapshot};
use crate::{git, source, trail_files};

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/atlas", get(get_atlas))
        .route("/api/ideas", get(get_ideas))
}

fn build(snap: &Snapshot, plan: &Plan) -> Atlas {
    let lookup = |id: &NodeId| snap.node(id);
    atlas::build(&Input {
        nodes: Context::new(snap.graph()).with_nodes(&lookup),
        hierarchy: snap.hierarchy(),
        areas: snap.areas(),
        roots: snap.roots(),
        entry_points: &snap.summary().entry_points,
        git: &git::facts(snap.roots()),
        plan,
    })
}

struct Cached {
    snap: Weak<Snapshot>,
    plan: Arc<Plan>,
    atlas: Arc<Atlas>,
}

/// The atlases of the snapshots seen lately.
static BUILT: Mutex<Vec<Cached>> = Mutex::new(Vec::new());

/// The atlas of `snap`, built the first time. It reads files and runs git, so
/// call it on a blocking thread.
pub(crate) fn built(state: &AppState, snap: &Arc<Snapshot>) -> Arc<Atlas> {
    built_by(&trail_files::now(state.repo_root()).plan, snap)
}

/// The atlas of the repository at `root` as `getAtlas` gives it, for a program
/// that starts no server. It reads files and runs git, so call it on a blocking
/// thread.
pub fn atlas_of(root: &Path, snap: &Arc<Snapshot>) -> Arc<Atlas> {
    built_by(&trail_files::now(root).plan, snap)
}

/// The atlas of `snap` as `plan` lays it out.
pub(crate) fn built_by(plan: &Arc<Plan>, snap: &Arc<Snapshot>) -> Arc<Atlas> {
    // The lock is held across the build, so requests that arrive together
    // build once.
    let mut seen = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
    seen.retain(|c| c.snap.strong_count() > 0);
    let at = seen
        .iter()
        .position(|c| c.snap.as_ptr() == Arc::as_ptr(snap));
    if let Some(at) = at {
        if seen[at].plan == *plan {
            return Arc::clone(&seen[at].atlas);
        }
        seen.swap_remove(at);
    }
    let atlas = Arc::new(build(snap, plan));
    seen.push(Cached {
        snap: Arc::downgrade(snap),
        plan: Arc::clone(plan),
        atlas: Arc::clone(&atlas),
    });
    atlas
}

/// Whether the atlas lists `file`, a normalised name, and it is still reached
/// through no symbolic link.
pub(crate) fn lists(state: &AppState, snap: &Arc<Snapshot>, file: &str) -> bool {
    let atlas = built(state, snap);
    let found = atlas.files.binary_search_by(|f| f.path.as_str().cmp(file));
    found.is_ok() && is_plain_file(snap.roots(), file)
}

async fn get_atlas(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let snap = state.snapshot();
    // Written here and not by `Json`: it can be several megabytes, which is
    // work for a blocking thread too, and the atlas is shared, not copied.
    let body = tokio::task::spawn_blocking(move || serde_json::to_vec(&*built(&state, &snap)))
        .await
        .map_err(|e| Error::Internal(e.to_string()))?
        .map_err(|e| Error::Internal(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "application/json")], body))
}

#[derive(Deserialize)]
struct IdeasQuery {
    file: String,
}

async fn get_ideas(State(state): State<AppState>, Q(q): Q<IdeasQuery>) -> ApiResult<LanguageIdeas> {
    let ideas = tokio::task::spawn_blocking(move || ideas(&state, &q.file))
        .await
        .map_err(|e| Error::Internal(e.to_string()))??;
    Ok(Json(ideas))
}

fn ideas(state: &AppState, asked: &str) -> Result<LanguageIdeas, Error> {
    let snap = state.snapshot();
    let not_found = || Error::NotFound(format!("file {asked}"));
    let file = source::normalise(asked).ok_or_else(not_found)?;
    let atlas = built(state, &snap);
    let entry = atlas
        .files
        .binary_search_by(|f| f.path.as_str().cmp(&file))
        .map(|i| &atlas.files[i])
        .map_err(|_| not_found())?;
    // The atlas lists the file, so it may be read; a link put in its place
    // since then may only lead where the graph's own files may.
    let allowed = HashSet::from([file.clone()]);
    if !snap.files().contains(&file) && !is_plain_file(snap.roots(), &file) {
        return Err(not_found());
    }
    let language = lang::for_path(&file).map(|l| l.name());
    let explained = language == Some("rust") && entry.category != NodeCategory::Test;
    let marks = if explained {
        let text = source::read_text(snap.roots(), &allowed, &file).ok_or_else(not_found)?;
        marks(&text)
    } else {
        Vec::new()
    };
    Ok(LanguageIdeas {
        file,
        language: language.map(display_name),
        marks,
    })
}

/// The first few places of each idea, at most one for a line: a reader needs
/// to meet an idea, not every use of it.
fn marks(text: &str) -> Vec<IdeaMark> {
    let mut met: HashMap<Concept, usize> = HashMap::new();
    let mut marks: Vec<IdeaMark> = Vec::new();
    for tag in tag_source(text).unwrap_or_default() {
        let most = match tag.concept {
            Concept::MacroUse | Concept::Closure => 1,
            _ => 4,
        };
        let count = met.entry(tag.concept).or_default();
        if *count == most || marks.last().is_some_and(|m| m.line == tag.span.start) {
            continue;
        }
        *count += 1;
        marks.push(IdeaMark {
            line: tag.span.start,
            title: tag.concept.title().to_owned(),
            text: tag.concept.explanation().to_owned(),
        });
    }
    marks
}

/// `Rust` for `rust`, as people write the names of languages.
fn display_name(name: &str) -> String {
    match name {
        "typescript" => "TypeScript".to_owned(),
        "javascript" => "JavaScript".to_owned(),
        _ => {
            let mut chars = name.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// Builds the atlas of the current snapshot now and again after each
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
