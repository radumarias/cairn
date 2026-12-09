//! Area deep dive: the files of one area, in the order of the dependencies
//! between them.
//!
//! The order is computed over the area alone, so an edge that leaves the area
//! does not push a file back: the reader is already past the other areas by
//! Orientation. A chain that leaves the area and comes back still orders its
//! two ends. A step shows the whole file and names the file node, then its
//! most depended-on top-level symbols that are not test code.
//!
//! A step's id names the file only, not the area, so progress on a file
//! survives the file moving to another area when the areas are re-cut.

use std::collections::HashSet;

use cairn_core::{
    Area, AreaId, HierarchyId, HierarchyLevel, NarrationSlot, NodeId, Path, PathId, PathKind,
    SlotKind, SourceSpan, Span, Step, StepId,
};

use super::step::{dedup, is_test, minutes_for_lines, placement, well_formed};
use super::{Curriculum, GeneratedPath, area_deep_dive_id, deep_dive_step_id};
use crate::order::Order;

/// How many symbols one step names after its file.
const SYMBOLS_PER_FILE: usize = 3;

/// The order of an area's files. A file depends on another file of the area
/// when it uses it directly or through files of other areas, so a chain that
/// leaves the area and comes back still orders the two ends.
pub(super) fn area_files_order(c: &Curriculum<'_>, area: &Area) -> Order<HierarchyId> {
    let mut files: HashSet<&HierarchyId> = HashSet::new();
    for m in &area.members {
        let Some(i) = c.tree.index_of(m) else {
            continue;
        };
        for j in i..c.tree.subtree_end(i) {
            let item = c.tree.item_at(j);
            if item.level == HierarchyLevel::File {
                files.insert(&item.id);
            }
        }
    }
    let global = c.file_order().order();
    let mut deps: Vec<(HierarchyId, HierarchyId)> = Vec::new();
    for &a in &files {
        let mut seen: HashSet<&HierarchyId> = HashSet::new();
        let mut todo = global.depends_on(a);
        while let Some(x) = todo.pop() {
            if !seen.insert(x) {
                continue;
            }
            if files.contains(x) {
                if x != a {
                    for _ in 0..global.weight(a, x).max(1) {
                        deps.push((a.clone(), x.clone()));
                    }
                }
            } else {
                todo.extend(global.depends_on(x));
            }
        }
    }
    Order::new(files.into_iter().cloned(), deps)
}

/// The repository path of a file item: its id without the `file:` prefix.
fn file_path(id: &HierarchyId) -> &str {
    id.as_str().strip_prefix("file:").unwrap_or(id.as_str())
}

pub(super) fn generate(c: &Curriculum<'_>, area: &AreaId) -> Option<GeneratedPath> {
    let area = c.areas.get(area)?;
    let path_id = area_deep_dive_id(&area.id);

    let order = area_files_order(c, area);
    let order = &order;
    let symbols = c.symbol_order().order();

    let mut steps = Vec::with_capacity(order.len());
    let mut why = Vec::with_capacity(order.len());
    for entry in order.entries() {
        let Some(file) = c.tree.get(&entry.id) else {
            continue;
        };
        // The file node, then its top-level symbols that something depends
        // on, most depended-on first; test code is left out.
        let mut top: Vec<(&HierarchyId, NodeId, bool)> = c
            .tree
            .children(&entry.id)
            .into_iter()
            .filter(|i| i.level == HierarchyLevel::Symbol)
            .filter_map(|i| {
                let node = c.node(i.node.as_ref()?)?;
                let wanted = !is_test(node) && !symbols.dependents(&i.id).is_empty();
                Some((&i.id, node.id.clone(), wanted))
            })
            .collect();
        top.sort_by(|(a, _, _), (b, _, _)| {
            let rank = |id| symbols.get(id).map_or(0.0, |e| e.rank);
            rank(b).total_cmp(&rank(a)).then_with(|| a.cmp(b))
        });
        let own = file.node.clone().filter(|n| c.node(n).is_some());
        let wanted = top.iter().filter(|t| t.2).take(SYMBOLS_PER_FILE);
        let mut focus: Vec<NodeId> = dedup(
            own.iter()
                .cloned()
                .chain(wanted.map(|t| t.1.clone()))
                .collect(),
        );
        if focus.is_empty() {
            // A file with no node of its own and no used symbol still cites
            // its symbols.
            focus = top
                .iter()
                .take(SYMBOLS_PER_FILE)
                .map(|t| t.1.clone())
                .collect();
        }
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
        let source = path.map(|file| {
            // The file's real length when it was counted; else as far as its
            // nodes reach.
            let end = c.file_lines(&file).unwrap_or(last).max(1);
            SourceSpan {
                file,
                span: Span { start: 1, end },
            }
        });
        let minutes = minutes_for_lines(source.as_ref().map_or(1, |s| s.span.end));
        let id = deep_dive_step_id(&entry.id);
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

        let label = |id: &HierarchyId| file_path(id).to_owned();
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
