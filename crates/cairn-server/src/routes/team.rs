//! `getTeam`: the progress exports a lead saved under `.cairn/team/`, each
//! judged against the code being served. Nothing is merged, stored or sent.
//!
//! The files come from other people, so they are read as untrusted: at most
//! 200 files of at most 4 MiB, nothing through a link, and every string in
//! them is passed on as plain text. `.cairn/team/` gets a `.gitignore` that
//! ignores everything in it, at `cairn serve` start and again here, and never
//! through a link.

use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::{Error, Progress, ProgressExport, StepId};
use cairn_paths::progress::{Merged, judge_all, merge};
use serde::Serialize;

use super::paths::built;
use super::progress::{MAX_EXPORT_BYTES, ProgressReport, report};
use crate::error::ApiResult;
use crate::state::AppState;

/// The files read at most, by name.
const MAX_FILES: usize = 200;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/team", get(get_team))
}

#[derive(Serialize)]
struct TeamMember {
    file: String,
    learner: String,
    exported_on: String,
    report: ProgressReport,
    unknown: usize,
}

#[derive(Serialize)]
struct UnreadableFile {
    file: String,
    message: String,
}

#[derive(Serialize, Default)]
struct TeamView {
    members: Vec<TeamMember>,
    unreadable: Vec<UnreadableFile>,
    not_read: usize,
    message: Option<String>,
}

/// Makes `<root>/.cairn/team/` and the `.gitignore` in it, when missing, and
/// returns the directory. Fails, writing nothing, when `.cairn` or
/// `.cairn/team` is a link or not a directory. An existing `.gitignore` is
/// never touched (`create_new`); one that cannot be written does not fail it.
pub(crate) fn prepare(root: &Path) -> Result<PathBuf, String> {
    let cairn = root.join(".cairn");
    let team = cairn.join("team");
    for (dir, name) in [(&cairn, ".cairn"), (&team, ".cairn/team")] {
        match fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() => {}
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!("{name} is a symbolic link, so it is not used."));
            }
            Ok(_) => return Err(format!("{name} is not a directory.")),
            Err(e) if e.kind() == ErrorKind::NotFound => match fs::create_dir(dir) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(_) => return Err(format!("{name} cannot be created.")),
            },
            Err(_) => return Err(format!("{name} cannot be read.")),
        }
    }
    // Look again after creating: the directory may have been swapped for a link.
    if !fs::symlink_metadata(&team).is_ok_and(|m| m.is_dir()) {
        return Err(".cairn/team is not a directory.".to_owned());
    }
    // Best effort: a directory that cannot be written to (a read-only mount)
    // can still be read, so the files in it are shown. `create_new` never
    // overwrites a `.gitignore` that exists.
    if let Ok(mut f) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(team.join(".gitignore"))
    {
        // Ignores everything in the directory, this file included.
        let _ = f.write_all(b"*\n");
    }
    Ok(team)
}

/// Plain text for a message: control characters out, and short.
fn plain(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect()
}

fn read_export(path: &Path) -> Result<ProgressExport, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "The file cannot be read.".to_owned())?;
    if meta.file_type().is_symlink() {
        return Err("The file is a link, so it is not read.".to_owned());
    }
    if !meta.is_file() {
        return Err("This is not a file.".to_owned());
    }
    if meta.len() > MAX_EXPORT_BYTES as u64 {
        return Err("The file is larger than 4 MiB, so it is not read.".to_owned());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_EXPORT_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| "The file cannot be read.".to_owned())?;
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err("The file is larger than 4 MiB, so it is not read.".to_owned());
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("This is not a progress export: {}", plain(&e.to_string())))
}

/// The records of one file, judged; a step named twice keeps what `merge`
/// would keep, so the report holds a record for each step once.
fn fold(records: Vec<Progress>) -> Vec<Progress> {
    let mut by_step: HashMap<StepId, Progress> = HashMap::new();
    let mut order: Vec<StepId> = Vec::new();
    for r in records {
        match merge(by_step.get(&r.step), &r) {
            Merged::Added(p) => {
                order.push(p.step.clone());
                by_step.insert(p.step.clone(), p);
            }
            Merged::Updated(p) => {
                by_step.insert(p.step.clone(), p);
            }
            Merged::Kept => {}
        }
    }
    order
        .into_iter()
        .filter_map(|s| by_step.remove(&s))
        .collect()
}

async fn get_team(State(state): State<AppState>) -> ApiResult<TeamView> {
    let (snap, built) = built(&state).await?;
    let root = state.repo_root().to_owned();
    let view = tokio::task::spawn_blocking(move || -> TeamView {
        let dir = match prepare(&root) {
            Ok(d) => d,
            Err(m) => {
                return TeamView {
                    message: Some(m),
                    ..TeamView::default()
                };
            }
        };
        let mut names: Vec<String> = match fs::read_dir(&dir) {
            Ok(rd) => rd
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.to_ascii_lowercase().ends_with(".json"))
                .collect(),
            Err(_) => {
                return TeamView {
                    message: Some(".cairn/team cannot be read.".to_owned()),
                    ..TeamView::default()
                };
            }
        };
        names.sort();
        let mut view = TeamView {
            not_read: names.len().saturating_sub(MAX_FILES),
            ..TeamView::default()
        };
        names.truncate(MAX_FILES);
        for name in names {
            match read_export(&dir.join(&name)) {
                Err(message) => view.unreadable.push(UnreadableFile {
                    file: name,
                    message,
                }),
                Ok(export) => {
                    let judged = judge_all(&export.progress, &built.paths, &built.nodes);
                    let records = fold(judged.records)
                        .into_iter()
                        .map(|r| Progress {
                            learner: export.learner.clone(),
                            ..r
                        })
                        .collect();
                    view.members.push(TeamMember {
                        file: name,
                        learner: export.learner,
                        exported_on: export.exported_on,
                        report: report(&snap, &built, records),
                        unknown: judged.unknown,
                    });
                }
            }
        }
        view
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))?;
    Ok(Json(view))
}
