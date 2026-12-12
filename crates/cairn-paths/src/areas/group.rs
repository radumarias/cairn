//! Cutting the hierarchy into units and merging the units into areas.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use cairn_core::HierarchyLevel;
use cairn_graph::load::Graph;

use super::{MAX_AREAS, MIN_AREAS, has_code};
use crate::hierarchy::Hierarchy;

/// The most units the cut may hold. Merging is cubic in it, at worst.
pub(crate) const MAX_UNITS: usize = 64;

/// A unit is impure enough to open when at least this share of its nodes (as
/// 1 / N) lies outside its dominant community.
const IMPURE_SHARE: u64 = 5;

/// Two groups are coupled strongly enough to merge below [`MAX_AREAS`] when their
/// ties cover at least this share (as 1 / N) of the smaller group.
const STRONG_SHARE: u64 = 2;

/// A group is small when it holds less than this share (as 1 / N) of the
/// nodes: half of what each area would hold if there were [`MAX_AREAS`] equal ones.
const SMALL_SHARE: u64 = 2 * MAX_AREAS as u64;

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

/// Whether a unit stands on its own rather than folding into the code beside
/// it: it holds code or test code, it is no small part of the repository (a
/// large docs tree), or the repository has no code at all. `repo` is the item
/// of the repository being cut: the root for one repository.
fn unit_is_major(tree: &Hierarchy, unit: &[usize], repo: usize) -> bool {
    unit.iter().any(|&i| has_code(tree.item_at(i)))
        || unit
            .iter()
            .map(|&i| u64::from(tree.size_at(i)))
            .sum::<u64>()
            * SMALL_SHARE
            >= u64::from(tree.size_at(repo))
        || !has_code(tree.item_at(repo))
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

/// [`cut_at`] the root: the cut of one repository.
#[cfg(test)]
pub(crate) fn cut(graph: &Graph, tree: &Hierarchy) -> Vec<Unit> {
    cut_at(graph, tree, 0)
}

/// Cuts the subtree of the repository item `repo` (the root for one
/// repository) into units that together hold every code node in it, at most
/// [`MAX_UNITS`] of them.
///
/// The largest openable unit that stands on its own (see [`unit_is_major`])
/// is opened until there are [`MAX_AREAS`] such units; then the most impure
/// one (by graphify's communities) while it is impure enough and its children
/// fit. Files are never opened.
pub(crate) fn cut_at(graph: &Graph, tree: &Hierarchy, repo: usize) -> Vec<Unit> {
    let mut units: Vec<Unit> = vec![vec![repo]];
    // Small units with no code (manifests, CI files) fold into code later, so
    // they do not count towards the areas the first openings aim for, and are
    // not opened here.
    let major = |unit: &[usize]| unit_is_major(tree, unit, repo);
    while units.iter().filter(|u| major(u)).count() < MAX_AREAS && units.len() < MAX_UNITS {
        let best = (0..units.len())
            .filter(|&k| major(&units[k]))
            .filter_map(|k| openable(tree, &units[k]).map(|i| (k, i)))
            // Opening a docs section into its small files adds no area.
            .filter(|&(_, i)| tree.child_indices(i).into_iter().any(|c| major(&[c])))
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
    /// Whether it stands on its own (see [`unit_is_major`]); a minor group
    /// folds into the nearest major one before any other merge.
    major: bool,
}

/// Merges units into groups, returned as lists of unit positions (indices into
/// `units`), each list ascending and the lists ordered by their first unit.
///
/// Affinity of two groups: the community mass they share (per community, the
/// smaller count) plus the graph edges between them, `contains` and `method`
/// left out. A group is small below 1 / [`SMALL_SHARE`] of the nodes, and a
/// stray when it is small and has no affinity to any other group.
///
/// 1. A small unit with no code (a manifest, a CI file) joins the code nearest to
///    it in the module tree, so it never names or makes an area.
/// 2. Down to [`MAX_AREAS`] groups, the merging rolls up the module tree: a
///    pair inside the deepest directory or package goes first; at that depth
///    a pair with a small group, then the highest affinity over the product
///    of the sizes (average linkage), then the smallest pair.
/// 3. On towards [`MIN_AREAS`]: a stray joins the group nearest to it in the
///    tree; then the best-coupled pair merges while its affinity covers at
///    least half of its smaller group.
///
/// No merge makes a group of more than half the nodes while another pair
/// could merge instead, except step 1: a manifest is tiny and stays with its
/// own crate even when that crate is near half. Crates of a workspace call each other everywhere and
/// would otherwise fold into one area, while small files tied to nothing
/// (a `tsconfig.json`) would keep areas of their own (#73).
///
/// `units` are the cut of the repository item `repo` (the root for one
/// repository); an edge with an end outside it ties no two units.
pub(crate) fn merge(
    graph: &Graph,
    tree: &Hierarchy,
    units: &[Unit],
    repo: usize,
) -> Vec<Vec<usize>> {
    let mut unit_of = vec![usize::MAX; tree.len()];
    for (k, unit) in units.iter().enumerate() {
        for &i in unit {
            unit_of[i..tree.subtree_end(i)].fill(k);
        }
    }
    let n = units.len();
    let mut edges = vec![vec![0u64; n]; n];
    for e in graph.edges() {
        if e.relation.is_containment() {
            continue;
        }
        let (Some(a), Some(b)) = (tree.node_index(&e.source), tree.node_index(&e.target)) else {
            continue;
        };
        let (ua, ub) = (unit_of[a], unit_of[b]);
        if ua != ub && ua != usize::MAX && ub != usize::MAX {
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
            major: unit_is_major(tree, u, repo),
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

    let chains = chains(tree, units);
    let total: u64 = groups.iter().map(|g| g.size).sum();
    let too_big = |size: u64| size * 2 > total;
    let small = |size: u64| size * SMALL_SHARE < total;

    // Manifests, CI files and other small code-free units go with the code
    // beside them.
    if groups.iter().any(|g| g.major) {
        while let Some(f) = (0..groups.len()).find(|&g| !groups[g].major) {
            let pair = nearest_to(tree, &chains, &groups, f, true, too_big);
            join(&mut groups, &mut edges, pair);
        }
    }

    while groups.len() > MIN_AREAS {
        let n = groups.len();
        let aff: Vec<Vec<u64>> = (0..n)
            .map(|a| {
                (0..n)
                    .map(|b| {
                        if a == b {
                            0
                        } else {
                            affinity(&groups, &edges, a, b)
                        }
                    })
                    .collect()
            })
            .collect();
        // A stray: a small group tied to nothing.
        let stray: Vec<bool> = (0..n)
            .map(|g| small(groups[g].size) && (0..n).all(|o| aff[g][o] == 0))
            .collect();
        // Pairs that stay within half the nodes, when there are any.
        let capped = (0..n).any(|a| (a + 1..n).any(|b| !too_big(groups[a].size + groups[b].size)));
        let allowed = |a: usize, b: usize| !capped || !too_big(groups[a].size + groups[b].size);
        let tiny = |a: usize, b: usize| small(groups[a].size) || small(groups[b].size);
        let pair = if n > MAX_AREAS {
            // Inside the deepest directory or package first; there, a pair
            // with a small group, then the highest affinity / (size_a *
            // size_b), then the smallest pair.
            let anchors: Vec<&[usize]> = groups.iter().map(|g| anchor(&chains, g)).collect();
            let mut best: Option<(usize, usize, usize)> = None;
            for a in 0..n {
                for b in a + 1..n {
                    if !allowed(a, b) {
                        continue;
                    }
                    let depth = shared(anchors[a], anchors[b]);
                    let better = best.is_none_or(|(ba, bb, bdepth)| {
                        // aff / (size_a * size_b) against the best's, exactly.
                        let lhs = u128::from(aff[a][b])
                            * u128::from(groups[ba].size)
                            * u128::from(groups[bb].size);
                        let rhs = u128::from(aff[ba][bb])
                            * u128::from(groups[a].size)
                            * u128::from(groups[b].size);
                        depth
                            .cmp(&bdepth)
                            .then(tiny(a, b).cmp(&tiny(ba, bb)))
                            .then(lhs.cmp(&rhs))
                            .then_with(|| {
                                (groups[ba].size + groups[bb].size)
                                    .cmp(&(groups[a].size + groups[b].size))
                            })
                            == Ordering::Greater
                    });
                    if better {
                        best = Some((a, b, depth));
                    }
                }
            }
            let (a, b, _) = best.expect("more than one group");
            (a, b)
        } else if let Some(s) = (0..n)
            .filter(|&g| stray[g])
            .min_by_key(|&g| (groups[g].size, g))
        {
            // Towards MIN_AREAS: a stray joins its neighbour in the tree.
            nearest_to(tree, &chains, &groups, s, false, too_big)
        } else {
            // Then the best-tied pair by affinity / min(size_a, size_b),
            // while it is tied strongly enough.
            let mut best: Option<(usize, usize)> = None;
            for a in 0..n {
                for b in a + 1..n {
                    if aff[a][b] == 0 || !allowed(a, b) {
                        continue;
                    }
                    let better = best.is_none_or(|(ba, bb)| {
                        let lhs = u128::from(aff[a][b])
                            * u128::from(groups[ba].size.min(groups[bb].size));
                        let rhs = u128::from(aff[ba][bb])
                            * u128::from(groups[a].size.min(groups[b].size));
                        lhs > rhs
                    });
                    if better {
                        best = Some((a, b));
                    }
                }
            }
            match best {
                Some((a, b)) if aff[a][b] * STRONG_SHARE >= groups[a].size.min(groups[b].size) => {
                    (a, b)
                }
                _ => break,
            }
        };
        join(&mut groups, &mut edges, pair);
    }
    groups.into_iter().map(|g| g.units).collect()
}

/// Each unit's chain of items from the root down to its (first) item. A
/// bucket's items are siblings, so its first item stands for it.
fn chains(tree: &Hierarchy, units: &[Unit]) -> Vec<Vec<usize>> {
    units
        .iter()
        .map(|u| {
            let mut i = u[0];
            let mut c = vec![i];
            while let Some(p) = tree.parent_at(i) {
                c.push(p);
                i = p;
            }
            c.reverse();
            c
        })
        .collect()
}

/// How many items two chains share from the root down.
fn shared(a: &[usize], b: &[usize]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// The chain down to the deepest item that holds every unit of a group.
fn anchor<'a>(chains: &'a [Vec<usize>], group: &Group) -> &'a [usize] {
    let first = &chains[group.units[0]];
    let depth = group.units[1..]
        .iter()
        .map(|&u| shared(first, &chains[u]))
        .min()
        .unwrap_or(first.len());
    &first[..depth]
}

/// Group `small` and the group nearest to it in the module tree, the lower
/// index first. Without `fold` (a stray), joins that keep the group within
/// half the nodes (`too_big`) come first while there are any. With `fold` (a
/// small code-free unit), major groups come first, so it never makes an
/// area on its own and stays beside its own code. Then the deepest
/// common ancestor of any two of their units, and a group that sits inside it
/// before one spread above it, the nearest first. Among the rest, the largest
/// when that ancestor is a directory or package, so that the strays of one
/// directory do not gather into an area of their own; the smallest when the
/// two share only the repository or its root package; then the earliest.
fn nearest_to(
    tree: &Hierarchy,
    chains: &[Vec<usize>],
    groups: &[Group],
    small: usize,
    fold: bool,
    too_big: impl Fn(u64) -> bool,
) -> (usize, usize) {
    // The deepest item shared by a unit of `g` and a unit of `small`, as its
    // depth and the item.
    let near = |g: usize| -> (usize, Option<usize>) {
        let mut best = (0, None);
        for &u in &groups[g].units {
            for &s in &groups[small].units {
                let d = shared(&chains[u], &chains[s]);
                if d > best.0 {
                    best = (d, Some(chains[u][d - 1]));
                }
            }
        }
        best
    };
    // A group the join keeps within half the nodes, when there is one; groups
    // with code when asked; the deepest shared item; then a group that sits
    // inside that item before one spread above it, the nearest first.
    let any_fits =
        (0..groups.len()).any(|g| g != small && !too_big(groups[g].size + groups[small].size));
    let key = |g: usize| {
        let (depth, _) = near(g);
        let at = anchor(chains, &groups[g]).len();
        (
            // A code-free unit is tiny and belongs beside its code: for it
            // the tree comes before the cap.
            fold || !any_fits || !too_big(groups[g].size + groups[small].size),
            fold && groups[g].major,
            depth,
            at >= depth,
            // Inside: the shallowest anchor sits nearest; above: the deepest.
            if at >= depth { usize::MAX - at } else { at },
        )
    };
    let others = (0..groups.len()).filter(|&g| g != small);
    let at = others.clone().map(key).max().expect("more than one group");
    // Whether that item is only the repository or its root package.
    let top = others
        .clone()
        .find(|&g| key(g) == at)
        .and_then(|g| near(g).1)
        .is_none_or(|i| tree.is_top(tree.item_at(i)));
    let other = others
        .filter(|&g| key(g) == at)
        .max_by(|&x, &y| {
            let size = groups[x].size.cmp(&groups[y].size);
            let size = if top { size.reverse() } else { size };
            size.then(y.cmp(&x))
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
    ga.major |= gb.major;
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
