//! Progress as a file: writing an export, judging the records of one, and
//! merging them into a learner's own progress (design note `docs/design/teams.md`,
//! sections 3 and 4). Everything here is pure; the server reads and writes.
//!
//! A record that comes from a file is judged by its hash alone ([`judge`]):
//! the state it arrived with says what the other checkout saw, not this one.
//! A judged record is *current* when its state is not `Stale`.

use std::collections::HashMap;

use cairn_core::{
    LOCAL_LEARNER, PROGRESS_EXPORT_SCHEMA_VERSION, Path, Progress, ProgressExport, ProgressState,
    Step, StepId,
};

use super::{Nodes, step_hash};

/// The export of `records`, which are the learner's stored records after
/// `mark_stale` has run. They are sorted by step; a record whose step id holds
/// an absolute path is left out; a `Failed` record is written as `Read` unless
/// `wrong_answers`; every record gets the learner `local`.
pub fn export(
    records: &[Progress],
    learner: &str,
    exported_on: &str,
    wrong_answers: bool,
) -> ProgressExport {
    let mut progress: Vec<Progress> = records
        .iter()
        .filter(|r| !holds_absolute_path(r.step.as_str()))
        .map(|r| Progress {
            learner: LOCAL_LEARNER.to_owned(),
            state: if r.state == ProgressState::Failed && !wrong_answers {
                ProgressState::Read
            } else {
                r.state
            },
            ..r.clone()
        })
        .collect();
    progress.sort_by(|a, b| a.step.as_str().cmp(b.step.as_str()));
    ProgressExport {
        schema_version: PROGRESS_EXPORT_SCHEMA_VERSION,
        learner: learner.to_owned(),
        exported_on: exported_on.to_owned(),
        progress,
    }
}

/// Whether a step id holds an absolute path: it starts with a separator
/// (`/` or `\`), or a `:` is directly followed by one (`file:/home/x`,
/// `C:\x`). A doubled slash inside a relative path is not one.
fn holds_absolute_path(id: &str) -> bool {
    let b = id.as_bytes();
    let sep = |c: u8| matches!(c, b'/' | b'\\');
    b.first().is_some_and(|&c| sep(c)) || b.windows(2).any(|w| w[0] == b':' && sep(w[1]))
}

/// A record of a file, judged against the code now. `now` is the step's hash
/// now. The result has learner `local`. It is current (state not `Stale`) when
/// the hashes are equal, or, with nothing to compare, when it did not arrive
/// `Stale`; a current record that arrived `Stale` is `Read`. A record that is
/// not current is `Stale`.
pub fn judge(incoming: &Progress, now: Option<&str>) -> Progress {
    let current = match (incoming.content_hash.as_deref(), now) {
        (Some(seen), Some(now)) => seen == now,
        _ => incoming.state != ProgressState::Stale,
    };
    let state = match (current, incoming.state) {
        (false, _) => ProgressState::Stale,
        (true, ProgressState::Stale) => ProgressState::Read,
        (true, s) => s,
    };
    Progress {
        learner: LOCAL_LEARNER.to_owned(),
        state,
        ..incoming.clone()
    }
}

/// The records of a file for steps that `paths` has, judged by [`judge`], and
/// the number of records for steps it has not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    /// One entry for each known record, in file order.
    pub records: Vec<Progress>,
    /// Records for a step in no path.
    pub unknown: usize,
}

/// Judges every record of `records` against `paths` and `nodes`.
pub fn judge_all(records: &[Progress], paths: &[Path], nodes: &Nodes) -> Judged {
    let steps: HashMap<&StepId, &Step> = paths
        .iter()
        .flat_map(|p| &p.steps)
        .map(|s| (&s.id, s))
        .collect();
    let mut out = Judged {
        records: Vec::with_capacity(records.len()),
        unknown: 0,
    };
    for r in records {
        match steps.get(&r.step) {
            Some(step) => out
                .records
                .push(judge(r, step_hash(step, nodes).as_deref())),
            None => out.unknown += 1,
        }
    }
    out
}

/// What [`merge`] decided for one record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merged {
    /// Store this record; the learner had none for the step.
    Added(Progress),
    /// Store this record in place of the learner's own.
    Updated(Progress),
    /// The learner's own record stays.
    Kept,
}

fn rank(s: ProgressState) -> u8 {
    match s {
        ProgressState::Passed => 3,
        ProgressState::Failed => 2,
        ProgressState::Read => 1,
        ProgressState::Stale => 0,
    }
}

/// Merges one judged record of a file into the learner's own record for the
/// step (`local`, after `mark_stale`). Current means the state is not `Stale`.
///
/// 1. No local record: the incoming one is stored (stale when not current).
/// 2. One is current and the other is not: the current one stays or is stored.
/// 3. Both are current: a record with a hash beats one without; between
///    records alike in that, `passed` beats `failed` beats `read`, and equal
///    states keep the local record.
/// 4. Neither is current: the local record stays.
///
/// One rule on top, decided by the lead: a record with no content hash never
/// replaces the learner's own record that has one. Without it a hashless
/// `passed` record, current because there is nothing to compare, would win
/// rule 2 over a local record that went `stale`, and an import could clear a
/// stale mark for good.
pub fn merge(local: Option<&Progress>, incoming: &Progress) -> Merged {
    let Some(local) = local else {
        return Merged::Added(incoming.clone());
    };
    if incoming.content_hash.is_none() && local.content_hash.is_some() {
        return Merged::Kept;
    }
    let (l_cur, i_cur) = (
        local.state != ProgressState::Stale,
        incoming.state != ProgressState::Stale,
    );
    let replace = match (l_cur, i_cur) {
        (false, true) => true,
        (true, false) | (false, false) => false,
        (true, true) => {
            match (
                local.content_hash.is_some(),
                incoming.content_hash.is_some(),
            ) {
                (false, true) => true,
                (true, false) => false,
                _ => rank(incoming.state) > rank(local.state),
            }
        }
    };
    if replace {
        Merged::Updated(incoming.clone())
    } else {
        Merged::Kept
    }
}

/// The day of `unix_secs` in UTC as `YYYY-MM-DD`; no time of day.
pub fn utc_date(unix_secs: u64) -> String {
    // Days since 1970-01-01 to a civil date (H. Hinnant's algorithm).
    let z = i64::try_from(unix_secs / 86_400).unwrap_or(i64::MAX / 2) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
