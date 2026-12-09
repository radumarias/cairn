//! What a learner has read, and which lessons the code has outgrown.
//!
//! The functions here are pure: they take the records already stored (see
//! `cairn_store::Store::list_progress`) and return the records to store, so
//! the caller decides when to write them.
//!
//! ```no_run
//! # use cairn_paths::progress::{record_read, mark_stale, Nodes};
//! # fn demo(step: &cairn_core::Step, graph: &Nodes) {
//! let p = record_read(None, step, graph); // store it with `set_progress`
//! // after a graph update:
//! let changed = mark_stale(&[p], &[], graph); // store each with `set_progress`
//! # let _ = changed; }
//! ```
//!
//! A step's *hash* is a digest of the `content_hash` of each node in its
//! `focus`, in order. A focus node that has left the graph, or lost its hash,
//! counts as changed. `content_hash` is opaque, so only equality is used.
//! A step with no focus node that has a hash has no hash and never goes stale.

use std::collections::{HashMap, HashSet};

use cairn_core::{
    AreaId, LOCAL_LEARNER, Node, NodeId, Path, Progress, ProgressState, Step, StepId,
};

use crate::areas::Areas;

/// The enriched nodes by id, as `cairn_server::Snapshot` holds them: only
/// enrichment fills `content_hash`.
pub type Nodes = HashMap<NodeId, Node>;

#[cfg(test)]
mod tests;

/// The hash of a step's code in `nodes`, or `None` when no focus node has one.
pub fn step_hash(step: &Step, nodes: &Nodes) -> Option<String> {
    let mut any = false;
    // FNV-1a, 64 bit: stable across Rust versions, unlike `DefaultHasher`.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    for id in &step.focus {
        feed(id.as_str().as_bytes());
        match nodes.get(id).and_then(|n| n.content_hash.as_deref()) {
            Some(c) => {
                any = true;
                feed(c.as_bytes());
            }
            None => feed(b"\0missing"),
        }
    }
    any.then(|| format!("{h:016x}"))
}

/// The record for a learner who has just read `step`. `previous` is the stored
/// record, if any: a `Passed` or `Failed` result is kept while the step's code
/// is the code that was answered about; anything else becomes `Read`.
pub fn record_read(previous: Option<&Progress>, step: &Step, nodes: &Nodes) -> Progress {
    let hash = step_hash(step, nodes);
    let keep = previous.filter(|p| {
        matches!(p.state, ProgressState::Passed | ProgressState::Failed) && p.content_hash == hash
    });
    keep.cloned().unwrap_or_else(|| Progress {
        learner: LOCAL_LEARNER.to_owned(),
        step: step.id.clone(),
        state: ProgressState::Read,
        content_hash: hash,
    })
}

/// The record for a learner who has answered `step`'s checkpoint.
pub fn record_checkpoint(step: &Step, passed: bool, nodes: &Nodes) -> Progress {
    Progress {
        learner: LOCAL_LEARNER.to_owned(),
        step: step.id.clone(),
        state: if passed {
            ProgressState::Passed
        } else {
            ProgressState::Failed
        },
        content_hash: step_hash(step, nodes),
    }
}

/// After a graph update: the records that must now be `Stale`, because the
/// hash of their step differs from the hash the learner saw. Records already
/// stale, records of steps not in `paths`, and unchanged steps are not
/// returned. The hash seen is kept, so the record says what was read.
pub fn mark_stale(records: &[Progress], paths: &[Path], nodes: &Nodes) -> Vec<Progress> {
    let steps: HashMap<&StepId, &Step> = paths
        .iter()
        .flat_map(|p| &p.steps)
        .map(|s| (&s.id, s))
        .collect();
    records
        .iter()
        .filter(|r| r.state != ProgressState::Stale)
        .filter(|r| {
            steps
                .get(&r.step)
                .is_some_and(|s| step_hash(s, nodes) != r.content_hash)
        })
        .map(|r| Progress {
            state: ProgressState::Stale,
            ..r.clone()
        })
        .collect()
}

/// How much of one area a learner has met. `seen + stale + unseen == size`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaCoverage {
    /// The area.
    pub area: AreaId,
    /// The area's size, as `Area::size`.
    pub size: u32,
    /// Nodes cited by a step that was read, passed or failed and is current.
    pub seen: u32,
    /// Nodes cited only by steps that have gone stale.
    pub stale: u32,
    /// Nodes no opened step cites.
    pub unseen: u32,
}

/// Coverage of every area, in the order of `areas.areas`. A node counts as
/// cited when it is in the `focus` of a step with a record. Where a node is
/// cited by both a current and a stale step it counts as seen.
pub fn coverage(
    areas: &Areas,
    nodes: &Nodes,
    paths: &[Path],
    records: &[Progress],
) -> Vec<AreaCoverage> {
    let state: HashMap<&StepId, ProgressState> =
        records.iter().map(|r| (&r.step, r.state)).collect();
    let mut seen: HashSet<&NodeId> = HashSet::new();
    let mut stale: HashSet<&NodeId> = HashSet::new();
    for step in paths.iter().flat_map(|p| &p.steps) {
        match state.get(&step.id) {
            Some(ProgressState::Stale) => stale.extend(&step.focus),
            Some(_) => seen.extend(&step.focus),
            None => {}
        }
    }
    let mut out: Vec<AreaCoverage> = areas
        .areas
        .iter()
        .map(|a| AreaCoverage {
            area: a.id.clone(),
            size: a.size,
            seen: 0,
            stale: 0,
            unseen: 0,
        })
        .collect();
    let index: HashMap<&AreaId, usize> = areas
        .areas
        .iter()
        .enumerate()
        .map(|(i, a)| (&a.id, i))
        .collect();
    for id in nodes.keys() {
        let Some(area) = areas.area_of(id) else {
            continue;
        };
        let c = &mut out[index[&area.id]];
        if seen.contains(id) {
            c.seen += 1;
        } else if stale.contains(id) {
            c.stale += 1;
        } else {
            c.unseen += 1;
        }
    }
    out
}
