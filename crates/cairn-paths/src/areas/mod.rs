//! Five to nine named areas: graphify's communities rolled up along the
//! module tree.
//!
//! ```no_run
//! # use cairn_paths::{areas::Areas, hierarchy::Hierarchy};
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("repo/graphify-out"))?;
//! let tree = Hierarchy::build(&graph, Some(std::path::Path::new("repo")));
//! let areas = Areas::build(&graph, &tree);
//! for area in &areas.areas {
//!     println!("{} ({} nodes)", area.name, area.size);
//! }
//! # Ok::<(), cairn_core::Error>(())
//! ```
//!
//! 1. The hierarchy is cut into units, whole subtrees: the largest items are
//!    opened until there are enough units with code, then the items whose
//!    nodes are spread over several Leiden communities. Files are never
//!    opened.
//! 2. Units merge into at most [`MAX_AREAS`] areas, rolled up along the
//!    module tree: inside the deepest directory or package first, and there
//!    by shared community mass and the edges between them. A small unit with
//!    no code (a manifest) goes with the code beside it, a small unit tied to nothing
//!    takes no area of its own, and no area grows past half the nodes while
//!    another merge is possible. Then, while pairs are strongly coupled, on
//!    towards [`MIN_AREAS`]. Fewer than five areas happen only when the
//!    repository has fewer than five files with code or nothing else can be
//!    opened.
//! 3. An area's members are the topmost items wholly inside it; its name comes
//!    from their paths and its id from its largest member, members with code
//!    before any without (never a config file while it holds code), so both
//!    stay the same while the code is unchanged.
//!
//! Every code node of the hierarchy lies in exactly one area; external names
//! lie in none. The output never depends on the order of `graph.json`.
//!
//! In a system ([`Hierarchy::build_system`]) the three steps run for each
//! repository on its own subtree, so each repository has its own five to
//! nine areas and no area spans two. Names are unique within a repository;
//! ids, built from member ids, are unique across the system. Cohesion and
//! hubs are counted over the whole graph, so an edge that leaves the
//! repository leaves the area.

mod group;
mod name;
mod summary;

#[cfg(test)]
mod system_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use cairn_core::{Area, AreaId, HierarchyId, HierarchyItem, Link, NodeCategory, NodeId};
use cairn_graph::load::Graph;

use crate::hierarchy::{Hierarchy, Rollup};

/// The fewest areas aimed for.
pub const MIN_AREAS: usize = 5;

/// The most areas there can be.
pub const MAX_AREAS: usize = 9;

/// How many hubs an area lists.
pub const HUBS_PER_AREA: usize = 5;

/// The areas of one graph and the rolled-up edges between them.
#[derive(Debug, Clone)]
pub struct Areas {
    /// The areas in display order: largest first, then by id. In a system,
    /// by repository in the order of the hierarchy root's children, and
    /// inside each repository largest first, then by id.
    pub areas: Vec<Area>,
    /// The graph edges between areas, rolled up: one link per source area,
    /// target area and relation, sorted in the order of `areas`, then by
    /// relation. In a system, between areas of any two repositories too.
    pub links: Vec<Link<AreaId>>,
    by_node: HashMap<NodeId, AreaId>,
    /// The repository item of each area, by area id.
    repo_of: HashMap<AreaId, HierarchyId>,
}

impl Areas {
    /// Computes the areas of `graph` over its hierarchy `tree`: of the one
    /// repository, or of each repository of a system on its own.
    pub fn build(graph: &Graph, tree: &Hierarchy) -> Self {
        let mut drafts: Vec<Draft> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut repos: Vec<HierarchyId> = Vec::new();
        let subtrees: Vec<usize> = if tree.is_system() {
            tree.repos()
                .into_iter()
                .filter_map(|r| tree.index_of(&r.id))
                .collect()
        } else {
            vec![0]
        };
        for r in subtrees {
            if tree.size_at(r) == 0 {
                continue;
            }
            let repo_drafts = drafts_of(graph, tree, r);
            names.extend(name::names(tree, &repo_drafts));
            let repo = tree.item_at(r).id.clone();
            repos.extend(repo_drafts.iter().map(|_| repo.clone()));
            drafts.extend(repo_drafts);
        }

        let mut by_node = HashMap::new();
        for (a, d) in drafts.iter().enumerate() {
            for m in &d.members {
                let i = tree.index_of(m).expect("a member is an item");
                for j in i..tree.subtree_end(i) {
                    if let Some(n) = &tree.item_at(j).node {
                        by_node.insert(n.clone(), a);
                    }
                }
            }
        }

        let stats = Stats::compute(graph, &by_node, drafts.len());
        let mut rollup = Rollup::new();
        for e in graph.edges() {
            if let (Some(&a), Some(&b)) = (by_node.get(&e.source), by_node.get(&e.target))
                && a != b
            {
                rollup.add(a, b, &e.relation, e.confidence);
            }
        }
        let ids: Vec<AreaId> = drafts.iter().map(|d| d.id.clone()).collect();
        let links = rollup.into_links(|a| ids[a].clone());
        let by_node = by_node
            .into_iter()
            .map(|(n, a)| (n, ids[a].clone()))
            .collect();
        let repo_of = ids.iter().cloned().zip(repos).collect();

        let areas = drafts
            .into_iter()
            .zip(names)
            .enumerate()
            .map(|(a, (d, name))| Area {
                id: d.id,
                name,
                members: d.members,
                size: d.size,
                cohesion: stats.cohesion(a),
                hubs: stats.hubs(a),
                summary: None,
                complexity: None,
            })
            .collect();
        Self {
            areas,
            links,
            by_node,
            repo_of,
        }
    }

    /// The area that holds a node. `None` for a node outside the hierarchy.
    pub fn area_of(&self, node: &NodeId) -> Option<&Area> {
        self.get(self.by_node.get(node)?)
    }

    /// The area with this id.
    pub fn get(&self, id: &AreaId) -> Option<&Area> {
        self.areas.iter().find(|a| &a.id == id)
    }

    /// The hierarchy item of the repository an area belongs to: a
    /// `repo:<name>` item in a system, the root for one repository. `None`
    /// for an unknown id.
    pub fn repo_of(&self, id: &AreaId) -> Option<&HierarchyId> {
        self.repo_of.get(id)
    }

    /// The areas of one repository, given by its hierarchy item, in display
    /// order. For one repository, the root's id gives every area.
    pub fn in_repo<'a>(&'a self, repo: &HierarchyId) -> impl Iterator<Item = &'a Area> + use<'a> {
        let repo = repo.clone();
        self.areas
            .iter()
            .filter(move |a| self.repo_of.get(&a.id) == Some(&repo))
    }
}

/// The areas of the subtree of item `r` (a repository), before they are
/// named, in display order: largest first, then by id.
fn drafts_of(graph: &Graph, tree: &Hierarchy, r: usize) -> Vec<Draft> {
    let units = group::cut_at(graph, tree, r);
    let groups = group::merge(graph, tree, &units, r);

    // Area of every item, by group, from the units down.
    let mut group_of_item = vec![None; tree.len()];
    for (g, list) in groups.iter().enumerate() {
        for &k in list {
            for &u in &units[k] {
                group_of_item[u..tree.subtree_end(u)].fill(Some(g));
            }
        }
    }
    let members = topmost(tree, &group_of_item, groups.len(), r);

    let mut drafts: Vec<Draft> = members
        .into_iter()
        .map(|members| Draft::new(tree, members))
        .collect();
    drafts.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.id.cmp(&b.id)));
    drafts
}

/// Whether an item holds code or test code, not only config, docs, infra or
/// data.
pub(crate) fn has_code(item: &HierarchyItem) -> bool {
    item.counts
        .iter()
        .any(|c| matches!(c.category, NodeCategory::Code | NodeCategory::Test))
}

/// An area before it is named.
#[derive(Debug)]
pub(crate) struct Draft {
    pub(crate) id: AreaId,
    /// Topmost items, in pre-order.
    pub(crate) members: Vec<HierarchyId>,
    pub(crate) size: u32,
}

impl Draft {
    fn new(tree: &Hierarchy, members: Vec<HierarchyId>) -> Self {
        let size = members
            .iter()
            .map(|m| tree.size(m))
            .fold(0u32, u32::saturating_add);
        // The largest member with code names the area, before any without;
        // the earliest wins a tie.
        let largest = members
            .iter()
            .rev()
            .max_by_key(|m| (tree.get(m).is_some_and(has_code), tree.size(m)))
            .expect("an area has a member");
        Self {
            id: AreaId::new(format!("area:{largest}")),
            members,
            size,
        }
    }
}

/// For each group, the topmost items in the subtree of item `r` whose code
/// nodes all lie in it, in pre-order. Groups that end up with no item are
/// dropped.
fn topmost(
    tree: &Hierarchy,
    group_of_item: &[Option<usize>],
    groups: usize,
    r: usize,
) -> Vec<Vec<HierarchyId>> {
    // Whole[i]: the one group all of item i's subtree lies in, if there is one.
    let mut whole: Vec<Option<usize>> = group_of_item.to_vec();
    let mut mixed = vec![false; tree.len()];
    for i in (r + 1..tree.subtree_end(r)).rev() {
        let Some(p) = tree.parent_at(i) else { continue };
        if group_of_item[p].is_some() {
            continue; // inside a unit: whole already
        }
        match (whole[p], whole[i], mixed[i]) {
            (_, _, true) => {
                whole[p] = None;
                mixed[p] = true;
            }
            (None, Some(g), false) if !mixed[p] => whole[p] = Some(g),
            (Some(a), Some(b), false) if a != b => {
                whole[p] = None;
                mixed[p] = true;
            }
            _ => {}
        }
    }
    let mut out: Vec<Vec<HierarchyId>> = vec![Vec::new(); groups];
    for i in r..tree.subtree_end(r) {
        let Some(g) = whole[i] else { continue };
        let top = i == r || tree.parent_at(i).is_none_or(|p| whole[p].is_none());
        if top {
            out[g].push(tree.item_at(i).id.clone());
        }
    }
    out.retain(|m| !m.is_empty());
    out
}

/// Cohesion and hubs per area. Both leave out `contains` and `method` edges:
/// they join a file to its own symbols, never split across areas, and would
/// make every area look cohesive and every file node a hub.
struct Stats {
    inside: Vec<u64>,
    touching: Vec<u64>,
    hubs: Vec<Vec<NodeId>>,
}

impl Stats {
    fn compute(graph: &Graph, by_node: &HashMap<NodeId, usize>, areas: usize) -> Self {
        let mut inside = vec![0u64; areas];
        let mut touching = vec![0u64; areas];
        let mut degree: BTreeMap<&NodeId, u64> = BTreeMap::new();
        for e in graph.edges() {
            if e.relation.is_containment() {
                continue; // a file is never split, so these always stay inside
            }
            let (a, b) = (by_node.get(&e.source), by_node.get(&e.target));
            match (a, b) {
                (Some(&x), Some(&y)) if x == y => {
                    inside[x] += 1;
                    touching[x] += 1;
                }
                _ => {
                    for &x in a.into_iter().chain(b) {
                        touching[x] += 1;
                    }
                }
            }
            if e.source != e.target {
                for n in [&e.source, &e.target] {
                    if by_node.contains_key(n) {
                        *degree.entry(n).or_insert(0) += 1;
                    }
                }
            }
        }
        let mut ranked: Vec<Vec<(u64, &NodeId)>> = vec![Vec::new(); areas];
        for (n, d) in degree {
            ranked[by_node[n]].push((d, n));
        }
        let hubs = ranked
            .into_iter()
            .map(|mut r| {
                r.sort_by(|x, y| y.0.cmp(&x.0).then_with(|| x.1.cmp(y.1)));
                r.into_iter()
                    .take(HUBS_PER_AREA)
                    .map(|(_, n)| n.clone())
                    .collect()
            })
            .collect();
        Self {
            inside,
            touching,
            hubs,
        }
    }

    fn cohesion(&self, a: usize) -> f64 {
        if self.touching[a] == 0 {
            0.0
        } else {
            self.inside[a] as f64 / self.touching[a] as f64
        }
    }

    fn hubs(&self, a: usize) -> Vec<NodeId> {
        self.hubs[a].clone()
    }
}
