//! Cutting the hierarchy into units and merging the units into areas.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use cairn_core::{HierarchyLevel, Relation};
use cairn_graph::load::Graph;

use super::{MAX_AREAS, MIN_AREAS};
use crate::hierarchy::Hierarchy;

/// The most units the cut may hold. Merging is cubic in it, at worst.
pub(crate) const MAX_UNITS: usize = 64;

/// A unit is impure enough to open when at least this share of its nodes (as
/// 1 / N) lies outside its dominant community.
const IMPURE_SHARE: u64 = 5;

/// Two groups are coupled strongly enough to merge below [`MAX_AREAS`] when their
/// ties cover at least this share (as 1 / N) of the smaller group.
const STRONG_SHARE: u64 = 2;

/// Community counts of the code nodes in each item's subtree, keyed by item.
fn histogram(graph: &Graph, tree: &Hierarchy, item: usize) -> BTreeMap<u32, u64> {
    let mut h = BTreeMap::new();
    for i in item..tree.subtree_end(item) {
        let community = tree
            .item_at(i)
            .node
            .as_ref()
            .and_then(|n| graph.node(n))
            .and_then(|n| n.community);
        if let Some(c) = community {
            *h.entry(c).or_insert(0) += 1;
        }
    }
    h
}

/// Nodes with a community, minus those in the item's dominant community.
fn impurity(h: &BTreeMap<u32, u64>) -> u64 {
    let total: u64 = h.values().sum();
    total - h.values().copied().max().unwrap_or(0)
}

fn opens(tree: &Hierarchy, item: usize) -> bool {
    matches!(
        tree.item_at(item).level,
        HierarchyLevel::Repo | HierarchyLevel::Package | HierarchyLevel::Module
    ) && !tree.item_at(item).children.is_empty()
}

/// A unit of the cut: one item, or a bucket of sibling items when an item has
/// more children than the cut has room for. Item indices, ascending.
pub(crate) type Unit = Vec<usize>;

/// The item a unit can open into its children, if any: a bucket never opens.
fn openable(tree: &Hierarchy, unit: &Unit) -> Option<usize> {
    match unit.as_slice() {
        [item] if opens(tree, *item) => Some(*item),
        _ => None,
    }
}

fn unit_size(tree: &Hierarchy, unit: &Unit) -> u64 {
    unit.iter().map(|&i| u64::from(tree.size_at(i))).sum()
}

fn unit_histogram(graph: &Graph, tree: &Hierarchy, unit: &Unit) -> BTreeMap<u32, u64> {
    let mut h = BTreeMap::new();
    for &i in unit {
        for (c, x) in histogram(graph, tree, i) {
            *h.entry(c).or_insert(0) += x;
        }
    }
    h
}

/// Replaces the unit at `at` with its item's children, each a unit of its own
/// when they fit within [`MAX_UNITS`], else in buckets of siblings that share
/// their dominant community as far as possible.
fn open(graph: &Graph, tree: &Hierarchy, units: &mut Vec<Unit>, at: usize) {
    let kids = tree.child_indices(units[at][0]);
    let room = MAX_UNITS - (units.len() - 1);
    let new: Vec<Unit> = if kids.len() <= room {
        kids.into_iter().map(|k| vec![k]).collect()
    } else {
        let mut keyed: Vec<(u32, usize)> = kids
            .into_iter()
            .map(|k| {
                let h = histogram(graph, tree, k);
                let dominant = h
                    .iter()
                    .max_by(|x, y| x.1.cmp(y.1).then(y.0.cmp(x.0)))
                    .map_or(u32::MAX, |(&c, _)| c);
                (dominant, k)
            })
            .collect();
        keyed.sort_unstable();
        let per = keyed.len().div_ceil(room);
        keyed
            .chunks(per)
            .map(|chunk| {
                let mut unit: Unit = chunk.iter().map(|&(_, k)| k).collect();
                unit.sort_unstable();
                unit
            })
            .collect()
    };
    units.splice(at..=at, new);
}

/// Cuts the tree into units that together hold every code node, at most
/// [`MAX_UNITS`] of them.
///
/// The largest openable unit is opened until there are [`MAX_AREAS`] units;
/// then the most impure one (by graphify's communities) while it is impure
/// enough and its children fit. Files are never opened.
pub(crate) fn cut(graph: &Graph, tree: &Hierarchy) -> Vec<Unit> {
    let mut units: Vec<Unit> = vec![vec![0]];
    while units.len() < MAX_AREAS {
        let best = (0..units.len())
            .filter_map(|k| openable(tree, &units[k]).map(|i| (k, i)))
            .max_by(|&(_, a), &(_, b)| tree.size_at(a).cmp(&tree.size_at(b)).then(b.cmp(&a)));
        let Some((at, _)) = best else { break };
        open(graph, tree, &mut units, at);
    }
    loop {
        let best = (0..units.len())
            .filter_map(|k| openable(tree, &units[k]).map(|i| (k, i)))
            .filter(|&(_, i)| units.len() - 1 + tree.child_indices(i).len() <= MAX_UNITS)
            .map(|(k, i)| (k, i, impurity(&histogram(graph, tree, i))))
            .filter(|&(_, i, imp)| imp >= 2 && imp * IMPURE_SHARE >= u64::from(tree.size_at(i)))
            .max_by(|&(_, a, ia), &(_, b, ib)| ia.cmp(&ib).then(b.cmp(&a)));
        let Some((at, _, _)) = best else { break };
        open(graph, tree, &mut units, at);
    }
    units
}

/// A set of units on its way to becoming an area.
struct Group {
    units: Vec<usize>,
    size: u64,
    hist: BTreeMap<u32, u64>,
}

/// Merges units into groups, returned as lists of unit positions (indices into
/// `units`), each list ascending and the lists ordered by their first unit.
///
/// Affinity of two groups: the community mass they share (per community, the
/// smaller count) plus the graph edges between them, `contains` and `method`
/// left out. Average linkage picks the pair: affinity over the product of the
/// sizes. When no pair has any affinity, the smallest group joins the one
/// nearest to it in the module tree. Merging runs to [`MAX_AREAS`] groups, then
/// on to [`MIN_AREAS`] while the best-coupled pair's affinity covers at least
/// half of its smaller group.
pub(crate) fn merge(graph: &Graph, tree: &Hierarchy, units: &[Unit]) -> Vec<Vec<usize>> {
    let mut unit_of = vec![usize::MAX; tree.len()];
    for (k, unit) in units.iter().enumerate() {
        for &i in unit {
            unit_of[i..tree.subtree_end(i)].fill(k);
        }
    }
    let n = units.len();
    let mut edges = vec![vec![0u64; n]; n];
    for e in graph.edges() {
        let r = e.relation.as_str();
        if r == Relation::CONTAINS || r == Relation::METHOD {
            continue;
        }
        let (Some(a), Some(b)) = (tree.node_index(&e.source), tree.node_index(&e.target)) else {
            continue;
        };
        let (ua, ub) = (unit_of[a], unit_of[b]);
        if ua != ub {
            edges[ua][ub] += 1;
            edges[ub][ua] += 1;
        }
    }
    let mut groups: Vec<Group> = units
        .iter()
        .enumerate()
        .map(|(k, u)| Group {
            units: vec![k],
            size: unit_size(tree, u),
            hist: unit_histogram(graph, tree, u),
        })
        .collect();

    let affinity = |groups: &[Group], edges: &[Vec<u64>], a: usize, b: usize| -> u64 {
        let shared: u64 = groups[a]
            .hist
            .iter()
            .filter_map(|(c, &x)| groups[b].hist.get(c).map(|&y| x.min(y)))
            .sum();
        shared + edges[a][b]
    };

    while groups.len() > MIN_AREAS {
        let forced = groups.len() > MAX_AREAS;
        let mut best: Option<(usize, usize, u64)> = None;
        for a in 0..groups.len() {
            for b in a + 1..groups.len() {
                let aff = affinity(&groups, &edges, a, b);
                if aff == 0 {
                    continue;
                }
                let better = match best {
                    None => true,
                    Some((ba, bb, baff)) => {
                        if forced {
                            // Higher affinity / (size_a * size_b), exactly.
                            let lhs = u128::from(aff)
                                * u128::from(groups[ba].size)
                                * u128::from(groups[bb].size);
                            let rhs = u128::from(baff)
                                * u128::from(groups[a].size)
                                * u128::from(groups[b].size);
                            lhs.cmp(&rhs).then_with(|| {
                                (groups[ba].size + groups[bb].size)
                                    .cmp(&(groups[a].size + groups[b].size))
                            }) == Ordering::Greater
                        } else {
                            // Higher affinity / min(size_a, size_b).
                            let lhs =
                                u128::from(aff) * u128::from(groups[ba].size.min(groups[bb].size));
                            let rhs =
                                u128::from(baff) * u128::from(groups[a].size.min(groups[b].size));
                            lhs > rhs
                        }
                    }
                };
                if better {
                    best = Some((a, b, aff));
                }
            }
        }
        let pair = match best {
            Some((a, b, aff)) => {
                let smaller = groups[a].size.min(groups[b].size);
                if !forced && aff * STRONG_SHARE < smaller {
                    break;
                }
                (a, b)
            }
            None if forced => nearest_pair(tree, units, &groups),
            None => break,
        };
        join(&mut groups, &mut edges, pair);
    }
    groups.into_iter().map(|g| g.units).collect()
}

/// The smallest group (then the earliest) and the group nearest to it in the
/// module tree: the deepest common ancestor of any two of their units, then the
/// smallest, then the earliest.
/// A bucket's items are siblings, so its first item stands for it.
fn nearest_pair(tree: &Hierarchy, units: &[Unit], groups: &[Group]) -> (usize, usize) {
    let small = (0..groups.len())
        .min_by_key(|&g| (groups[g].size, g))
        .expect("more than one group");
    let depth_of_lca = |a: usize, b: usize| -> usize {
        let chain = |mut i: usize| {
            let mut c = vec![i];
            while let Some(p) = tree.parent_at(i) {
                c.push(p);
                i = p;
            }
            c.reverse();
            c
        };
        let (ca, cb) = (chain(a), chain(b));
        ca.iter().zip(&cb).take_while(|(x, y)| x == y).count()
    };
    let other = (0..groups.len())
        .filter(|&g| g != small)
        .max_by(|&x, &y| {
            let near = |g: usize| {
                groups[g]
                    .units
                    .iter()
                    .flat_map(|&u| {
                        groups[small]
                            .units
                            .iter()
                            .map(move |&s| depth_of_lca(units[u][0], units[s][0]))
                    })
                    .max()
                    .unwrap_or(0)
            };
            near(x)
                .cmp(&near(y))
                .then(groups[y].size.cmp(&groups[x].size))
                .then(y.cmp(&x))
        })
        .expect("more than one group");
    (small.min(other), small.max(other))
}

/// Merges group `b` into group `a` (`a < b`).
fn join(groups: &mut Vec<Group>, edges: &mut Vec<Vec<u64>>, (a, b): (usize, usize)) {
    let gb = groups.remove(b);
    let ga = &mut groups[a];
    ga.units.extend(gb.units);
    ga.units.sort_unstable();
    ga.size += gb.size;
    for (c, x) in gb.hist {
        *ga.hist.entry(c).or_insert(0) += x;
    }
    let row_b = edges.remove(b);
    for row in edges.iter_mut() {
        let x = row.remove(b);
        row[a] += x;
    }
    for (k, x) in row_b.into_iter().enumerate().filter(|&(k, _)| k != b) {
        let k = if k > b { k - 1 } else { k };
        edges[a][k] += x;
    }
    edges[a][a] = 0;
}
