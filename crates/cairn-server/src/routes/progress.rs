//! `getProgress` and `markProgress`: what the learner has read, kept in the
//! store (`.cairn/cairn.db`).
//!
//! Records go stale when the code behind a step changes. A snapshot swap does
//! not write anything itself: `getProgress` runs `mark_stale` against the
//! snapshot being served and stores what it finds, so a restart or a refresh
//! gives the same answer.

use std::sync::{Mutex, MutexGuard, PoisonError};

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{DefaultBodyLimit, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use cairn_core::{Error, LOCAL_LEARNER, Progress, ProgressExport, StepId};
use cairn_paths::progress::{
    Merged, coverage, export, judge_all, mark_stale, merge, record_read, utc_date,
};
use cairn_store::Store;
use serde::{Deserialize, Serialize};

use super::paths::{Body, built};
use crate::error::ApiResult;
use crate::state::AppState;

/// The most an export may weigh, for `importProgress` and for `getTeam`. The
/// server's own default body limit is lower, so the import route sets this one.
pub(crate) const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/progress", get(get_progress).post(mark_progress))
        .route("/api/progress/export", post(export_progress))
        .route(
            "/api/progress/import",
            post(import_progress).layer(DefaultBodyLimit::max(MAX_EXPORT_BYTES)),
        )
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
pub(crate) struct AreaCoverage {
    pub area: cairn_core::AreaId,
    pub size: u32,
    pub read: u32,
    pub stale: u32,
}

#[derive(Serialize)]
pub(crate) struct ProgressReport {
    pub progress: Vec<Progress>,
    pub coverage: Vec<AreaCoverage>,
}

/// The report on `records`: coverage per area against the paths being served.
pub(crate) fn report(
    snap: &crate::state::Snapshot,
    built: &super::paths::Built,
    records: Vec<Progress>,
) -> ProgressReport {
    let coverage = coverage(snap.areas(), &built.nodes, &built.paths, &records)
        .into_iter()
        .map(|c| AreaCoverage {
            area: c.area,
            size: c.size,
            read: c.seen,
            stale: c.stale,
        })
        .collect();
    ProgressReport {
        progress: records,
        coverage,
    }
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
        Ok(report(&snap, &built, records))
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportOptions {
    learner: String,
    wrong_answers: bool,
}

#[derive(Serialize)]
struct ImportResult {
    added: usize,
    updated: usize,
    kept: usize,
    unknown: usize,
}

/// `exportProgress`: the stored records as `getProgress` would report them,
/// written as a [`ProgressExport`]. Nothing is stored, not even a stale mark.
async fn export_progress(
    State(state): State<AppState>,
    Body(options): Body<ExportOptions>,
) -> ApiResult<ProgressExport> {
    let (_, built) = built(&state).await?;
    let root = state.repo_root().to_owned();
    let doc = tokio::task::spawn_blocking(move || -> Result<ProgressExport, Error> {
        let _guard = lock();
        let mut records = store(&root)?
            .list_progress(LOCAL_LEARNER)
            .map_err(internal)?;
        for stale in mark_stale(&records, &built.paths, &built.nodes) {
            if let Some(r) = records.iter_mut().find(|r| r.step == stale.step) {
                *r = stale;
            }
        }
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Ok(export(
            &records,
            &options.learner,
            &utc_date(secs),
            options.wrong_answers,
        ))
    })
    .await
    .map_err(internal)??;
    Ok(Json(doc))
}

/// `importProgress`: the records of an export, merged into the learner's own
/// progress by [`merge`] under the write lock, once for the whole file. The
/// body is read as a [`ProgressExport`], which refuses an unknown version and
/// a record cut short.
async fn import_progress(
    State(state): State<AppState>,
    Body(file): Body<ProgressExport>,
) -> ApiResult<ImportResult> {
    let (_, built) = built(&state).await?;
    let root = state.repo_root().to_owned();
    let result = tokio::task::spawn_blocking(move || -> Result<ImportResult, Error> {
        let judged = judge_all(&file.progress, &built.paths, &built.nodes);
        let _guard = lock();
        let store = store(&root)?;
        let mut own: HashMap<StepId, Progress> = HashMap::new();
        let stored = store.list_progress(LOCAL_LEARNER).map_err(internal)?;
        let stale = mark_stale(&stored, &built.paths, &built.nodes);
        for r in stored {
            own.insert(r.step.clone(), r);
        }
        for s in stale {
            store.set_progress(&s).map_err(internal)?;
            own.insert(s.step.clone(), s);
        }
        let mut out = ImportResult {
            added: 0,
            updated: 0,
            kept: 0,
            unknown: judged.unknown,
        };
        for incoming in &judged.records {
            let (p, counter) = match merge(own.get(&incoming.step), incoming) {
                Merged::Added(p) => (p, &mut out.added),
                Merged::Updated(p) => (p, &mut out.updated),
                Merged::Kept => {
                    out.kept += 1;
                    continue;
                }
            };
            store.set_progress(&p).map_err(internal)?;
            own.insert(p.step.clone(), p);
            *counter += 1;
        }
        Ok(out)
    })
    .await
    .map_err(internal)??;
    Ok(Json(result))
}
