//! Orientation: a tour of the areas, the top level of the map.
//!
//! One step per area, in the learning order of the areas, so an area comes
//! after the areas it builds on. A step shows the area's hubs and the code of
//! the first one. The tour is sized for [`ORIENTATION_MINUTES`]: the minutes
//! are shared out by area size, at least one each, so the total is exactly
//! that while there are no more areas than minutes (areas are capped at
//! [`MAX_AREAS`](crate::areas::MAX_AREAS), well below it).
//!
//! For one repository of a system the tour holds that repository's areas,
//! in the order of the merged graph. An area it builds on in another
//! repository is not on the tour; the line names that repository instead.

use std::collections::BTreeSet;

use cairn_core::{AreaId, NarrationSlot, NodeId, Path, PathId, PathKind, SlotKind, Step, StepId};

use super::step::{dedup, list, placement, source_of, step_id};
use super::{Curriculum, GeneratedPath, ORIENTATION_ID, Scope};

/// The length the Orientation tour aims for, in minutes: inside the ten to
/// fifteen minutes the plan asks for, with room for reading the lesson.
pub const ORIENTATION_MINUTES: u32 = 12;

/// How many hubs one Orientation step names.
const FOCUS_PER_AREA: usize = 3;

pub(super) fn generate(c: &Curriculum<'_>, scope: Scope<'_>) -> GeneratedPath {
    let order = c.area_order();
    // Whether an area is on this tour: every area, or the repository's own.
    let here = |a: &AreaId| scope.is_none_or(|r| c.areas.repo_of(a) == Some(&r.id));
    let mut picked = Vec::new();
    for entry in order.entries() {
        let Some(area) = c.areas.get(&entry.id).filter(|a| here(&a.id)) else {
            continue;
        };
        // The area's hubs; an area with none (no edges at all) shows its
        // first nodes instead, so every step cites a node.
        let mut focus: Vec<NodeId> = area
            .hubs
            .iter()
            .filter(|n| c.node(n).is_some())
            .cloned()
            .collect();
        if focus.is_empty() {
            focus = area
                .members
                .iter()
                .flat_map(|m| c.tree.nodes_under(m))
                .filter(|n| c.node(n).is_some())
                .cloned()
                .collect();
        }
        let focus: Vec<NodeId> = dedup(focus).into_iter().take(FOCUS_PER_AREA).collect();
        if focus.is_empty() {
            continue;
        }
        picked.push((area, focus));
    }

    let minutes = share(
        &picked.iter().map(|(a, _)| a.size).collect::<Vec<_>>(),
        ORIENTATION_MINUTES,
    );
    let mut steps = Vec::with_capacity(picked.len());
    let mut why = Vec::with_capacity(picked.len());
    for ((area, focus), minutes) in picked.iter().zip(minutes) {
        let source = focus.iter().filter_map(|n| c.node(n)).find_map(source_of);
        steps.push(Step {
            id: StepId::new(step_id(ORIENTATION_ID, area.id.as_str())),
            title: format!("The {} area", area.name),
            focus: focus.clone(),
            source,
            slot: NarrationSlot {
                kind: SlotKind::Area,
                id: area.id.to_string(),
            },
            checkpoint: None,
            minutes,
            note: None,
        });
        let deps: Vec<&AreaId> = order
            .depends_on(&area.id)
            .into_iter()
            .filter(|d| !order.same_component(d, &area.id))
            .collect();
        let tied: Vec<&AreaId> = order
            .entries()
            .iter()
            .filter(|e| e.id != area.id && order.same_component(&e.id, &area.id))
            .map(|e| &e.id)
            .collect();
        let named = |ids: &[&AreaId]| -> Vec<String> {
            ids.iter()
                .filter(|d| here(d))
                .filter_map(|d| c.areas.get(d).map(|a| format!("\"{}\"", a.name)))
                .collect()
        };
        // Areas of other repositories, named by their repository: those it
        // builds on, and those it is in a cycle with.
        let repos_of = |ids: &[&AreaId]| -> Vec<String> {
            let names: BTreeSet<&str> = ids
                .iter()
                .filter(|d| !here(d))
                .filter_map(|d| c.tree.get(c.areas.repo_of(d)?))
                .map(|r| r.label.as_str())
                .collect();
            names.into_iter().map(str::to_owned).collect()
        };
        let (uses, with) = (repos_of(&deps), repos_of(&tied));
        let alone = if uses.is_empty() && with.is_empty() {
            "builds on no other area, so it can come first"
        } else {
            "builds on no other area of this repository"
        };
        let mut place = placement("builds on", &named(&deps), &named(&tied), alone);
        if !uses.is_empty() {
            place.push_str(&format!(
                "; outside this repository it builds on {}",
                list(&uses)
            ));
        }
        if !with.is_empty() {
            place.push_str(&format!(
                "; it is in a cycle with code in {}, read together",
                list(&with)
            ));
        }
        let plural = if area.size == 1 { "" } else { "s" };
        let line = format!("{} node{plural}; {place}.", area.size);
        why.push(line);
    }

    GeneratedPath {
        path: Path {
            id: PathId::new(ORIENTATION_ID),
            kind: PathKind::Orientation,
            title: "Orientation".to_owned(),
            steps,
            problems: Vec::new(),
        },
        why,
    }
}

/// Shares `total` minutes out by `sizes`: one each first, the rest in
/// proportion by largest remainder, ties to the earlier step. Every share is
/// at least 1, so past `total` steps the sum is the number of steps.
pub(super) fn share(sizes: &[u32], total: u32) -> Vec<u32> {
    let n = sizes.len() as u32;
    let mut out = vec![1u32; sizes.len()];
    if n == 0 || n >= total {
        return out;
    }
    let spare = u64::from(total - n);
    let sum: u64 = sizes.iter().map(|&s| u64::from(s.max(1))).sum();
    let mut given = 0u64;
    let mut rest: Vec<(u64, usize)> = Vec::with_capacity(sizes.len());
    for (i, &s) in sizes.iter().enumerate() {
        let exact = spare * u64::from(s.max(1));
        let whole = exact / sum;
        out[i] += whole as u32;
        given += whole;
        rest.push((exact % sum, i));
    }
    rest.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for &(_, i) in rest.iter().take((spare - given) as usize) {
        out[i] += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn minutes_add_up_to_the_budget() {
        assert_eq!(share(&[10, 10, 10], 12), vec![4, 4, 4]);
        assert_eq!(share(&[90, 5, 5], 12).iter().sum::<u32>(), 12);
        assert!(share(&[90, 5, 5], 12).iter().all(|&m| m >= 1));
        assert_eq!(share(&[1; 9], 12).iter().sum::<u32>(), 12);
        assert_eq!(share(&[0, 0], 12), vec![6, 6]);
        assert_eq!(share(&[], 12), Vec::<u32>::new());
        assert_eq!(share(&[1; 20], 12), vec![1; 20]);
    }
}
