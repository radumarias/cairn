//! Core abstractions: the hubs of the graph, in dependency order.
//!
//! A hub is a top-level symbol (a type with its methods, a trait, a free
//! function) that other code depends on, picked by PageRank over the
//! dependency edges: it ranks what many things, and important things, depend
//! on. Test code is left out of that order altogether, so neither a test nor
//! a symbol only tests use is a hub, and tests do not lift what they call.
//! About half of the symbols, between 3 and [`MAX_CORE_STEPS`], are
//! picked, then read in learning order. A step shows the symbol with
//! everything nested in it in the same file, such as a type's methods.
//!
//! For one repository of a system only its own symbols are picked and
//! counted, ranked by PageRank over the merged graph: what the other
//! repositories use of it makes it more central, not less.

use std::collections::HashSet;

use cairn_core::{
    HierarchyId, NarrationSlot, Node, NodeKind, Path, PathId, PathKind, SlotKind, SourceSpan, Step,
    StepId,
};

use super::step::{
    is_test, lines, minutes_for_lines, name, placement, source_of, step_id, well_formed,
};
use super::{CORE_ABSTRACTIONS_ID, Curriculum, GeneratedPath, Scope};
use crate::order::Order;

/// The most steps the Core abstractions path has.
pub const MAX_CORE_STEPS: usize = 8;

/// The fewest steps it aims for, when there are that many hubs.
const MIN_CORE_STEPS: usize = 3;

/// The code of a unit: the top-level node's span widened to every node
/// nested in it in the same file, so a type is shown with its methods.
pub(crate) fn unit_source(
    c: &Curriculum<'_>,
    unit: &HierarchyId,
    node: &Node,
) -> Option<SourceSpan> {
    let mut source = source_of(node)?;
    for n in c
        .tree
        .nodes_under(unit)
        .into_iter()
        .filter_map(|n| c.node(n))
    {
        if n.file.as_deref() == Some(source.file.as_str())
            && let Some(span) = n.span.map(well_formed)
        {
            source.span.start = source.span.start.min(span.start);
            source.span.end = source.span.end.max(span.end);
        }
    }
    Some(source)
}

/// The units `from` depends on through any chain, in reading order.
fn reachable<'o>(order: &'o Order<HierarchyId>, from: &HierarchyId) -> Vec<&'o HierarchyId> {
    let mut seen: HashSet<&HierarchyId> = HashSet::new();
    let mut todo = order.depends_on(from);
    while let Some(id) = todo.pop() {
        if seen.insert(id) {
            todo.extend(order.depends_on(id));
        }
    }
    let mut out: Vec<_> = seen.into_iter().collect();
    out.sort_by_key(|id| order.position(id));
    out
}

pub(super) fn generate(c: &Curriculum<'_>, scope: Scope<'_>) -> GeneratedPath {
    let order = c.symbol_order().order();
    let in_scope = |id: &HierarchyId| c.in_scope(id, scope);
    let mut candidates: Vec<_> = order
        .entries()
        .iter()
        .filter(|e| in_scope(&e.id) && !order.dependents(&e.id).is_empty())
        .filter_map(|e| {
            let node = c.node(c.tree.get(&e.id)?.node.as_ref()?)?;
            let eligible = !is_test(c.graph, node)
                && !matches!(
                    node.kind,
                    NodeKind::External | NodeKind::File | NodeKind::Module
                );
            eligible.then_some((e, node))
        })
        .collect();
    // Rank of each pick among the symbols in scope, for the explanation.
    let mut by_rank: Vec<_> = order.entries().iter().filter(|e| in_scope(&e.id)).collect();
    let want = (by_rank.len() / 2).clamp(MIN_CORE_STEPS, MAX_CORE_STEPS);
    candidates.sort_by(|(a, _), (b, _)| b.rank.total_cmp(&a.rank).then_with(|| a.id.cmp(&b.id)));
    candidates.truncate(want);
    by_rank.sort_by(|a, b| b.rank.total_cmp(&a.rank).then_with(|| a.id.cmp(&b.id)));
    let place_of = |id| {
        by_rank
            .iter()
            .position(|e| &e.id == id)
            .map_or(0, |p| p + 1)
    };
    // Reading order.
    candidates.sort_by_key(|(e, _)| order.position(&e.id));

    let picked: Vec<_> = candidates.iter().map(|(e, _)| &e.id).collect();
    // A pick's name, with its file when another pick has the same name.
    let label_of = |id: &HierarchyId| {
        let Some((_, node)) = candidates.iter().find(|(e, _)| &e.id == id) else {
            return id.to_string();
        };
        let clash = candidates
            .iter()
            .any(|(e, n)| &e.id != id && name(n) == name(node));
        match (&node.file, clash) {
            (Some(file), true) => format!("{} in {file}", name(node)),
            _ => name(node).to_owned(),
        }
    };
    let mut steps = Vec::with_capacity(candidates.len());
    let mut why = Vec::with_capacity(candidates.len());
    for (entry, node) in &candidates {
        let source = unit_source(c, &entry.id, node);
        let minutes = minutes_for_lines(source.as_ref().map_or(1, |s| lines(s.span)));
        steps.push(Step {
            id: StepId::new(step_id(CORE_ABSTRACTIONS_ID, node.id.as_str())),
            title: label_of(&entry.id),
            focus: vec![node.id.clone()],
            source,
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: node.id.to_string(),
            },
            checkpoint: None,
            minutes,
            note: None,
        });

        // Every earlier pick this one reaches through any chain of
        // dependencies: what the reader has met that it builds on.
        let builds_on: Vec<String> = reachable(order, &entry.id)
            .into_iter()
            .filter(|d| picked.contains(d) && !order.same_component(d, &entry.id))
            .map(&label_of)
            .collect();
        let cycle: Vec<String> = picked
            .iter()
            .filter(|p| **p != &entry.id && order.same_component(p, &entry.id))
            .map(|p| label_of(p))
            .collect();
        let used_by = order.dependents(&entry.id).len();
        let place = placement(
            "builds on",
            &builds_on,
            &cycle,
            "builds on no other core abstraction, so it can come first",
        );
        let plural = if used_by == 1 { "" } else { "s" };
        let line = format!(
            "Used directly by {used_by} symbol{plural}, #{} of {} by PageRank; {place}.",
            place_of(&entry.id),
            by_rank.len(),
        );
        why.push(line);
    }

    GeneratedPath {
        path: Path {
            id: PathId::new(CORE_ABSTRACTIONS_ID),
            kind: PathKind::CoreAbstractions,
            title: "Core abstractions".to_owned(),
            steps,
            problems: Vec::new(),
        },
        why,
    }
}
