//! Area deep dive: the files of one area, in the order of the dependencies
//! between them.
//!
//! The order is computed over the area alone, so an edge that leaves the area
//! does not push a file back: the reader is already past the other areas by
//! Orientation. A step shows the whole file and names the file node, then its
//! most depended-on top-level symbols.

use std::collections::HashSet;

use cairn_core::{
    AreaId, HierarchyId, HierarchyLevel, NarrationSlot, NodeId, Path, PathId, PathKind, SlotKind,
    SourceSpan, Span, Step, StepId,
};

use super::step::{dedup, minutes_for_lines, placement, step_id, well_formed};
use super::{Curriculum, GeneratedPath, area_deep_dive_id};
use crate::order::{Granularity, LearningOrder};

/// How many symbols one step names after its file.
const SYMBOLS_PER_FILE: usize = 3;

pub(super) fn generate(c: &Curriculum<'_>, area: &AreaId) -> Option<GeneratedPath> {
    let area = c.areas.get(area)?;
    let path_id = area_deep_dive_id(&area.id);

    let mut files: HashSet<HierarchyId> = HashSet::new();
    for m in &area.members {
        let Some(i) = c.tree.index_of(m) else {
            continue;
        };
        for j in i..c.tree.subtree_end(i) {
            let item = c.tree.item_at(j);
            if item.level == HierarchyLevel::File {
                files.insert(item.id.clone());
            }
        }
    }
    let order = LearningOrder::build_within(c.graph, c.tree, Granularity::File, |item| {
        files.contains(&item.id)
    });
    let order = order.order();
    let symbols = c.symbol_order().order();

    let mut steps = Vec::with_capacity(order.len());
    let mut why = Vec::with_capacity(order.len());
    for entry in order.entries() {
        let Some(file) = c.tree.get(&entry.id) else {
            continue;
        };
        // The file node, then its top-level symbols, most depended-on first.
        let mut top: Vec<(&HierarchyId, NodeId)> = c
            .tree
            .children(&entry.id)
            .into_iter()
            .filter(|i| i.level == HierarchyLevel::Symbol)
            .filter_map(|i| Some((&i.id, i.node.clone()?)))
            .filter(|(_, n)| c.node(n).is_some())
            .collect();
        top.sort_by(|(a, _), (b, _)| {
            let rank = |id| symbols.get(id).map_or(0.0, |e| e.rank);
            rank(b).total_cmp(&rank(a)).then_with(|| a.cmp(b))
        });
        let own = file.node.clone().filter(|n| c.node(n).is_some());
        let focus: Vec<NodeId> = dedup(
            own.iter()
                .cloned()
                .chain(top.into_iter().take(SYMBOLS_PER_FILE).map(|(_, n)| n))
                .collect(),
        );
        if focus.is_empty() {
            continue;
        }

        let nodes: Vec<_> = c
            .tree
            .nodes_under(&entry.id)
            .into_iter()
            .filter_map(|n| c.node(n))
            .collect();
        let path = nodes.iter().find_map(|n| n.file.clone());
        // The whole file, as far as its nodes reach; a file whose nodes have
        // no line (graphify gives none for an empty module) shows line 1.
        let last = nodes
            .iter()
            .filter_map(|n| n.span)
            .map(|s| well_formed(s).end)
            .max()
            .unwrap_or(1);
        let source = path.map(|file| SourceSpan {
            file,
            span: Span {
                start: 1,
                end: last,
            },
        });
        let minutes = minutes_for_lines(source.as_ref().map_or(1, |s| s.span.end));
        let id = step_id(&path_id, entry.id.as_str());
        let slot = match &own {
            Some(n) => NarrationSlot {
                kind: SlotKind::Node,
                id: n.to_string(),
            },
            None => NarrationSlot {
                kind: SlotKind::Step,
                id: id.clone(),
            },
        };
        let title = source
            .as_ref()
            .map_or_else(|| file.label.clone(), |s| s.file.clone());
        steps.push(Step {
            id: StepId::new(id),
            title,
            focus,
            source,
            slot,
            checkpoint: None,
            minutes,
        });

        let label = |id: &HierarchyId| {
            c.tree
                .get(id)
                .map_or_else(|| id.to_string(), |i| i.label.clone())
        };
        let uses: Vec<String> = order
            .depends_on(&entry.id)
            .into_iter()
            .filter(|d| !order.same_component(d, &entry.id))
            .map(label)
            .collect();
        let cycle: Vec<String> = order
            .entries()
            .iter()
            .filter(|e| e.id != entry.id && order.same_component(&e.id, &entry.id))
            .map(|e| label(&e.id))
            .collect();
        let used_by = order.dependents(&entry.id).len();
        let place = placement(
            "Uses",
            &uses,
            &cycle,
            "Uses no other file of this area, so it can come first",
        );
        let line = match used_by {
            0 => format!("{place}; no other file here uses it."),
            1 => format!("{place}; used by 1 other file here."),
            n => format!("{place}; used by {n} other files here."),
        };
        why.push(line);
    }

    Some(GeneratedPath {
        path: Path {
            id: PathId::new(path_id),
            kind: PathKind::AreaDeepDive,
            title: format!("Deep dive: {}", area.name),
            steps,
        },
        why,
    })
}
