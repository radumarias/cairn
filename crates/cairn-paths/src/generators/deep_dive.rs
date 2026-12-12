//! Area deep dive: the files of one area, in the order of the dependencies
//! between them.
//!
//! The order is computed over the area alone, so an edge that leaves the area
//! does not push a file back: the reader is already past the other areas by
//! Orientation. A chain that leaves the area and comes back still orders its
//! two ends. A step shows the whole file and names the file node, then its
//! most depended-on top-level symbols that are not test code.
//!
//! A big area is not read whole in one sitting: the path holds at most
//! [`MAX_DEEP_DIVE_STEPS`] files, the most connected ones within the area
//! (test files last; then most files of the area, tests left out, using or
//! used by it; then the highest rank; then the id), still in dependency
//! order. A step names only files the tour shows as read before it or with
//! it, and counts the others; the last step's line says how many files are
//! left to the canvas.
//!
//! A step's id names the file only, not the area, so progress on a file
//! survives the file moving to another area when the areas are re-cut.

use std::collections::HashSet;

use cairn_core::{
    Area, AreaId, HierarchyId, HierarchyLevel, NarrationSlot, NodeCategory, NodeId, Path, PathId,
    PathKind, SlotKind, SourceSpan, Span, Step, StepId,
};
use cairn_graph::load::Graph;

use super::step::{dedup, is_test, minutes_for_lines, placement, well_formed};
use super::{Curriculum, GeneratedPath, area_deep_dive_id, deep_dive_step_id};
use crate::hierarchy::Hierarchy;
use crate::order::{Entry, Order};

/// How many symbols one step names after its file.
const SYMBOLS_PER_FILE: usize = 3;

/// The most files one area deep dive walks through.
pub const MAX_DEEP_DIVE_STEPS: usize = 12;

/// The files of `order` a deep dive walks through, in reading order: all of
/// them when there are at most [`MAX_DEEP_DIVE_STEPS`], else the most
/// connected ones. A file's links are the distinct files of the area that
/// use it or that it uses, test files left out: tests use much of the code
/// they test, so counting them would make what they call most look like a
/// hub. Test files come after every other file.
fn chosen(
    order: &Order<HierarchyId>,
    is_test_file: impl Fn(&HierarchyId) -> bool,
) -> Vec<&Entry<HierarchyId>> {
    let entries = order.entries();
    if entries.len() <= MAX_DEEP_DIVE_STEPS {
        return entries.iter().collect();
    }
    let test: Vec<bool> = entries.iter().map(|e| is_test_file(&e.id)).collect();
    let mut ranked: Vec<(usize, bool, usize)> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let links: HashSet<&HierarchyId> = order
                .depends_on(&e.id)
                .into_iter()
                .chain(order.dependents(&e.id))
                .filter(|x| !order.position(x).is_some_and(|p| test[p]))
                .collect();
            (i, test[i], links.len())
        })
        .collect();
    ranked.sort_by(|(a, ta, la), (b, tb, lb)| {
        ta.cmp(tb)
            .then_with(|| lb.cmp(la))
            .then_with(|| entries[*b].rank.total_cmp(&entries[*a].rank))
            .then_with(|| entries[*a].id.cmp(&entries[*b].id))
    });
    ranked.truncate(MAX_DEEP_DIVE_STEPS);
    ranked.sort_unstable_by_key(|&(i, ..)| i);
    ranked.into_iter().map(|(i, ..)| &entries[i]).collect()
}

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

/// The file a file item stands for, as the graph names it (`core/src/lib.rs`
/// in a system), and the same file inside its repository (`src/lib.rs`):
/// read from the item's node, or else from the first node under it that
/// has a file. Nothing is read out of the id.
fn file_of<'g>(graph: &'g Graph, tree: &Hierarchy, id: &HierarchyId) -> Option<(&'g str, &'g str)> {
    let item = tree.get(id)?;
    let file = |n: &NodeId| {
        let node = graph.node(n)?;
        let inner = crate::entry::repo_file_of(graph, n)?;
        Some((node.file.as_deref()?, inner))
    };
    // The item's own node first; the subtree only when that has no file.
    item.node
        .as_ref()
        .and_then(file)
        .or_else(|| tree.nodes_under(id).into_iter().find_map(file))
}

pub(super) fn generate(c: &Curriculum<'_>, area: &AreaId) -> Option<GeneratedPath> {
    let area = c.areas.get(area)?;
    let path_id = area_deep_dive_id(&area.id);

    let order = area_files_order(c, area);
    let order = &order;
    let symbols = c.symbol_order().order();

    let is_test_file = |id: &HierarchyId| {
        c.tree
            .get(id)
            .and_then(|i| i.node.as_ref())
            .and_then(|n| c.node(n))
            .map_or_else(
                || {
                    file_of(c.graph, c.tree, id)
                        .is_some_and(|(_, f)| cairn_enrich::classify(f) == NodeCategory::Test)
                },
                |n| is_test(c.graph, n),
            )
    };
    let chosen = chosen(order, is_test_file);
    let in_tour: HashSet<&HierarchyId> = chosen.iter().map(|e| &e.id).collect();
    let mut steps = Vec::with_capacity(chosen.len());
    let mut why = Vec::with_capacity(chosen.len());
    for &entry in &chosen {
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
                let wanted = !is_test(c.graph, node) && !symbols.dependents(&i.id).is_empty();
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
            note: None,
        });

        // Only files the tour shows are named as shown before it or read
        // together with it; the others are counted as left to the canvas.
        let label = |id: &HierarchyId| {
            file_of(c.graph, c.tree, id).map_or_else(
                || {
                    c.tree
                        .get(id)
                        .map_or_else(|| id.to_string(), |i| i.label.clone())
                },
                |(f, _)| f.to_owned(),
            )
        };
        let deps: Vec<&HierarchyId> = order
            .depends_on(&entry.id)
            .into_iter()
            .filter(|d| !order.same_component(d, &entry.id))
            .collect();
        let tied: Vec<&HierarchyId> = order
            .entries()
            .iter()
            .filter(|e| e.id != entry.id && order.same_component(&e.id, &entry.id))
            .map(|e| &e.id)
            .collect();
        let uses: Vec<String> = deps
            .iter()
            .filter(|d| in_tour.contains(**d))
            .map(|d| label(d))
            .collect();
        let cycle: Vec<String> = tied
            .iter()
            .filter(|d| in_tour.contains(**d))
            .map(|d| label(d))
            .collect();
        let off_tour = deps.len() + tied.len() - uses.len() - cycle.len();
        let used_by = order.dependents(&entry.id).len();
        let alone = if off_tour == 0 {
            "Uses no other file of this area, so it can come first"
        } else {
            "Uses no other file of this tour"
        };
        let mut place = placement("Uses", &uses, &cycle, alone);
        if off_tour > 0 {
            let (files, are) = if off_tour == 1 {
                ("file", "is")
            } else {
                ("files", "are")
            };
            place.push_str(&format!(
                "; {off_tour} more {files} it uses or shares a cycle with {are} left to the canvas"
            ));
        }
        let line = match used_by {
            0 => format!("{place}; no other file here uses it."),
            1 => format!("{place}; used by 1 other file here."),
            n => format!("{place}; used by {n} other files here."),
        };
        why.push(line);
    }

    // Counted from the steps made, so the two numbers add up to the area
    // even when a chosen file had nothing to cite.
    let left = order.len() - steps.len();
    if chosen.len() < order.len()
        && let Some(last) = why.last_mut()
    {
        let shown = steps.len();
        let shown_files = if shown == 1 { "file" } else { "files" };
        let (files, are) = if left == 1 {
            ("file", "is")
        } else {
            ("files", "are")
        };
        last.push_str(&format!(
            " The tour stops at the {shown} most connected {shown_files}; the other {left} {files} of this area {are} on the canvas."
        ));
    }

    Some(GeneratedPath {
        path: Path {
            id: PathId::new(path_id),
            kind: PathKind::AreaDeepDive,
            title: format!("Deep dive: {}", area.name),
            steps,
            problems: Vec::new(),
        },
        why,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(i: usize) -> HierarchyId {
        HierarchyId::new(format!("file:src/f{i:02}.rs"))
    }

    /// A big area keeps its most connected files: a hub every other file
    /// uses, then the files with the most links, never more than the cap
    /// (#114: "Deep dive: ui/src" had 172 steps).
    #[test]
    fn a_big_area_keeps_its_most_connected_files() {
        let n = 40;
        // f00 is used by every file; f01..f11 also use each other in a ring;
        // f12.. use only f00.
        let mut deps: Vec<(HierarchyId, HierarchyId)> = (1..n).map(|i| (id(i), id(0))).collect();
        for i in 1..12 {
            deps.push((id(i), id(i % 11 + 1)));
        }
        let order = Order::new((0..n).map(id), deps);
        let got: Vec<&HierarchyId> = chosen(&order, |_| false)
            .into_iter()
            .map(|e| &e.id)
            .collect();
        assert_eq!(got.len(), MAX_DEEP_DIVE_STEPS);
        for i in 0..12 {
            assert!(got.contains(&&id(i)), "f{i:02} missing from {got:?}");
        }
        // Still in reading order.
        let at = |x: &HierarchyId| order.position(x).unwrap();
        assert!(got.windows(2).all(|w| at(w[0]) < at(w[1])));
        // A small area is read whole.
        let small = Order::new((0..5).map(id), [(id(1), id(0))]);
        assert_eq!(chosen(&small, |_| false).len(), 5);
    }

    /// Test files neither fill the tour nor make what they use a hub: a
    /// file every test uses loses to production files with fewer links.
    #[test]
    fn tests_do_not_crowd_the_tour() {
        let n = 30;
        // f00..f13 are production files in a chain; f14..f29 are tests, each
        // using f13 and f00..f04.
        let is_test = |x: &HierarchyId| (14..n).any(|i| *x == id(i));
        let mut deps: Vec<(HierarchyId, HierarchyId)> =
            (1..14).map(|i| (id(i), id(i - 1))).collect();
        for t in 14..n {
            deps.push((id(t), id(13)));
            deps.extend((0..5).map(|j| (id(t), id(j))));
        }
        let order = Order::new((0..n).map(id), deps);
        let got: Vec<&HierarchyId> = chosen(&order, is_test).into_iter().map(|e| &e.id).collect();
        assert_eq!(got.len(), MAX_DEEP_DIVE_STEPS);
        assert!(got.iter().all(|x| !is_test(x)), "{got:?}");
    }

    /// Two files that use each other are one link each, not two: the inner
    /// files of a chain, with two neighbours each, fill the tour.
    #[test]
    fn a_link_counts_one_file_whichever_way_it_goes() {
        // f00 and f01 use each other; f03 uses f02, f04 uses f03, ... f15
        // uses f14, so f03..f14 have two neighbours each.
        let mut deps = vec![(id(0), id(1)), (id(1), id(0))];
        deps.extend((2..15).map(|i| (id(i + 1), id(i))));
        let order = Order::new((0..16).map(id), deps);
        let got: Vec<&HierarchyId> = chosen(&order, |_| false)
            .into_iter()
            .map(|e| &e.id)
            .collect();
        let inner: Vec<HierarchyId> = (3..15).map(id).collect();
        assert_eq!(got, inner.iter().collect::<Vec<_>>());
    }
}
