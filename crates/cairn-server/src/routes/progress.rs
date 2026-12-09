//! `getProgress` and `markProgress`: what the learner has read, kept in the
//! store (`.cairn/cairn.db`).
//!
//! Records go stale when the code behind a step changes. A snapshot swap does
//! not write anything itself: `getProgress` runs `mark_stale` against the
//! snapshot being served and stores what it finds, so a restart or a refresh
//! gives the same answer.

use std::sync::{Mutex, MutexGuard, PoisonError};

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::{Error, LOCAL_LEARNER, Progress, StepId};
use cairn_paths::progress::{coverage, mark_stale, record_read};
use cairn_store::Store;
use serde::{Deserialize, Serialize};

use super::paths::{Body, built};
use crate::error::ApiResult;
use crate::state::AppState;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/progress", get(get_progress).post(mark_progress))
}

/// Progress is read, changed and written back under this lock, so a stale mark
/// never overwrites a record written in between.
static WRITES: Mutex<()> = Mutex::new(());

pub(crate) fn lock() -> MutexGuard<'static, ()> {
    WRITES.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn store(root: &std::path::Path) -> Result<Store, Error> {
    Store::open(root).map_err(|e| Error::Internal(e.to_string()))
}

fn internal(e: impl ToString) -> Error {
    Error::Internal(e.to_string())
}

#[derive(Serialize)]
struct AreaCoverage {
    area: cairn_core::AreaId,
    size: u32,
    read: u32,
    stale: u32,
}

#[derive(Serialize)]
struct ProgressReport {
    progress: Vec<Progress>,
    coverage: Vec<AreaCoverage>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgressMark {
    step: StepId,
}

async fn get_progress(State(state): State<AppState>) -> ApiResult<ProgressReport> {
    let (snap, built) = built(&state).await?;
    let root = state.repo_root().to_owned();
    let report = tokio::task::spawn_blocking(move || -> Result<ProgressReport, Error> {
        let _guard = lock();
        let store = store(&root)?;
        let mut records = store.list_progress(LOCAL_LEARNER).map_err(internal)?;
        for stale in mark_stale(&records, &built.paths, &built.nodes) {
            // Best effort: the answer below is right even if the write fails.
            let _ = store.set_progress(&stale);
            if let Some(r) = records.iter_mut().find(|r| r.step == stale.step) {
                *r = stale;
            }
        }
        let coverage = coverage(snap.areas(), &built.nodes, &built.paths, &records)
            .into_iter()
            .map(|c| AreaCoverage {
                area: c.area,
                size: c.size,
                read: c.seen,
                stale: c.stale,
            })
            .collect();
        Ok(ProgressReport {
            progress: records,
            coverage,
        })
    })
    .await
    .map_err(internal)??;
    Ok(Json(report))
}

async fn mark_progress(
    State(state): State<AppState>,
    Body(mark): Body<ProgressMark>,
) -> ApiResult<Progress> {
    let (_, built) = built(&state).await?;
    let step = built
        .step(&mark.step)
        .ok_or_else(|| Error::NotFound(format!("step {}", mark.step)))?
        .clone();
    let root = state.repo_root().to_owned();
    let record = tokio::task::spawn_blocking(move || -> Result<Progress, Error> {
        let _guard = lock();
        let store = store(&root)?;
        let previous = store
            .list_progress(LOCAL_LEARNER)
            .map_err(internal)?
            .into_iter()
            .find(|r| r.step == step.id);
        let record = record_read(previous.as_ref(), &step, &built.nodes);
        store.set_progress(&record).map_err(internal)?;
        Ok(record)
    })
    .await
    .map_err(internal)??;
    Ok(Json(record))
}
