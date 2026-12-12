//! The Orientation of a system: a tour of its repositories, the top level of
//! the map.
//!
//! One step per repository, in the [order of the repositories](crate::order::repo_order),
//! so a repository comes after the repositories it builds on. A step cites the
//! repository's most depended-on production symbols (types and functions, by
//! their PageRank over the merged graph, so what the other repositories use
//! counts), and the code of the first. A repository has no graph node of its own, so the step's
//! narration slot is the step. The minutes of [`ORIENTATION_MINUTES`] are
//! shared out by repository size, as the area tour shares them by area size.

use cairn_core::{
    HierarchyId, NarrationSlot, NodeId, NodeKind, Path, PathId, PathKind, SlotKind, Step, StepId,
};

use super::orientation::share;
use super::step::{dedup, is_test, placement, source_of, step_id};
use super::{Curriculum, GeneratedPath, ORIENTATION_ID, ORIENTATION_MINUTES};

/// How many symbols one repository step cites.
const FOCUS_PER_REPO: usize = 3;

pub(super) fn generate(c: &Curriculum<'_>) -> GeneratedPath {
    let order = c.repo_order();
    let symbols = c.symbol_order().order();
    let mut picked = Vec::new();
    for entry in order.entries() {
        let Some(repo) = c.tree.get(&entry.id) else {
            continue;
        };
        // The repository's top-level production symbols that are code (not
        // a file, a module or an external name), used ones before unused
        // ones, then by rank; a repository with none cites its first nodes.
        let mut top: Vec<_> = symbols
            .entries()
            .iter()
            .filter(|e| c.in_repo(&e.id, &repo.id))
            .filter_map(|e| {
                let node = c.node(c.tree.get(&e.id)?.node.as_ref()?)?;
                let code = !matches!(
                    node.kind,
                    NodeKind::External | NodeKind::File | NodeKind::Module
                );
                code.then_some((e, node.id.clone()))
            })
            .collect();
        top.sort_by(|(a, _), (b, _)| {
            let unused = |x: &HierarchyId| symbols.dependents(x).is_empty();
            unused(&a.id)
                .cmp(&unused(&b.id))
                .then_with(|| b.rank.total_cmp(&a.rank))
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut focus: Vec<NodeId> = top.into_iter().map(|(_, n)| n).collect();
        if focus.is_empty() {
            // Production code first, test code only when there is no other.
            let mut under: Vec<(bool, NodeId)> = c
                .tree
                .nodes_under(&repo.id)
                .into_iter()
                .filter_map(|n| c.node(n))
                .filter(|n| n.file.is_some())
                .map(|n| (is_test(c.graph, n), n.id.clone()))
                .collect();
            under.sort_by_key(|(test, _)| *test);
            focus = under.into_iter().map(|(_, n)| n).collect();
        }
        let focus: Vec<NodeId> = dedup(focus).into_iter().take(FOCUS_PER_REPO).collect();
        if focus.is_empty() {
            continue;
        }
        picked.push((repo, focus));
    }

    let minutes = share(
        &picked
            .iter()
            .map(|(r, _)| c.tree.size(&r.id))
            .collect::<Vec<_>>(),
        ORIENTATION_MINUTES,
    );
    let mut steps = Vec::with_capacity(picked.len());
    let mut why = Vec::with_capacity(picked.len());
    for ((repo, focus), minutes) in picked.iter().zip(minutes) {
        let id = step_id(ORIENTATION_ID, repo.id.as_str());
        let source = focus.iter().filter_map(|n| c.node(n)).find_map(source_of);
        steps.push(Step {
            id: StepId::new(id.clone()),
            title: format!("The {} repository", repo.label),
            focus: focus.clone(),
            source,
            slot: NarrationSlot {
                kind: SlotKind::Step,
                id,
            },
            checkpoint: None,
            minutes,
            note: None,
        });
        let label = |r: &HierarchyId| {
            c.tree
                .get(r)
                .map_or_else(|| r.to_string(), |i| i.label.clone())
        };
        let builds_on: Vec<String> = order
            .depends_on(&repo.id)
            .into_iter()
            .filter(|d| !order.same_component(d, &repo.id))
            .map(label)
            .collect();
        let cycle: Vec<String> = order
            .entries()
            .iter()
            .filter(|e| e.id != repo.id && order.same_component(&e.id, &repo.id))
            .map(|e| label(&e.id))
            .collect();
        let place = placement(
            "builds on",
            &builds_on,
            &cycle,
            "builds on no other repository, so it can come first",
        );
        let size = c.tree.size(&repo.id);
        let areas = c.areas.in_repo(&repo.id).count();
        let nodes = if size == 1 { "node" } else { "nodes" };
        let in_areas = if areas == 1 { "area" } else { "areas" };
        why.push(format!("{size} {nodes} in {areas} {in_areas}; {place}."));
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
