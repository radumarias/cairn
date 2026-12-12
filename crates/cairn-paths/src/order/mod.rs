//! Learning order: what to read before what.
//!
//! ```no_run
//! # use cairn_paths::{hierarchy::Hierarchy, order::{Granularity, LearningOrder}};
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("repo/graphify-out"))?;
//! let tree = Hierarchy::build(&graph, Some(std::path::Path::new("repo")));
//! let files = LearningOrder::build(&graph, &tree, Granularity::File);
//! for entry in files.order().entries() {
//!     println!("{} (layer {})", entry.id, entry.layer);
//! }
//! # Ok::<(), cairn_core::Error>(())
//! ```
//!
//! The order is computed from the graph with no model, in four steps. Each
//! choice is written down here because the paths inherit it.
//!
//! 1. **Units.** Nodes are ordered as hierarchy items at one [`Granularity`]:
//!    whole files, or top-level symbols (a type with its methods, an enum with
//!    its variants, a free function). Every code node is lifted to its unit, so
//!    a method that uses `Note` makes its type depend on `Note`. Reading a
//!    method before its type, or a variant before its enum, is never wanted,
//!    so smaller units would only add noise. External names have no unit.
//! 2. **Dependency.** An edge `a -> b` means "read `b` before `a`" when its
//!    relation is one of [`DEPENDENCY_RELATIONS`] and graphify did not mark it
//!    [`Confidence::Ambiguous`]: using a name (`calls`, `references`,
//!    `imports_from`, `imports`, `uses`) or building on a type (`implements`,
//!    `inherits`) needs the used thing first. Containment (`contains`,
//!    `method`, `case_of`) is not dependency: it is already inside the unit,
//!    and across units it only says where code lives. Relations Cairn does not
//!    know, and `rationale_for` (a comment explaining code), are left out
//!    rather than guessed at. `INFERRED` edges count from a score of
//!    [`MIN_INFERRED_SCORE`]: graphify infers every Rust call (at 0.85), so
//!    leaving them all out would give call chains no order, while a weak
//!    guess pointing backwards would close a cycle and fold a whole chain
//!    into one component. The threshold is the one checkpoints use (#71).
//!    An edge with no direction ([`Relation::is_undirected`], graphify's
//!    `same_type_as` between two repositories of a system) is never a
//!    dependency, whatever its relation list says: which end is the source
//!    is an accident. `crate_depends_on` is left out of this list too: it
//!    joins graphify's package nodes (a `Cargo.toml`), and the code of one
//!    package already depends on another's through the imports and calls
//!    between them, so it would add nothing to the order of symbols and
//!    would only tie manifests together. It orders repositories instead
//!    (step 5).
//! 3. **Cycles.** Units that depend on each other through a cycle form a
//!    strongly connected component (Tarjan) and are read together; no order
//!    inside a cycle can respect every edge, so none is claimed.
//! 4. **Layers and rank.** The components form a DAG. A component's layer is
//!    the length of its longest chain of dependencies, so a layer only depends
//!    on lower layers and reading layer by layer is a topological order.
//!    Inside a layer, components are ranked by the PageRank of their best
//!    member over the dependency edges (weighted by how many graph edges each
//!    stands for): rank flows towards what many things depend on, so the
//!    foundations a reader meets most often come first. Members of a component
//!    are ranked the same way. The last tie falls to the id.
//!
//!    An edge between two repositories of a system is never taken as
//!    `EXTRACTED` ([`is_dependency_in`]): the sibling checkout may not be the
//!    version the code is built against, so it counts as `INFERRED`, from a
//!    score of [`MIN_INFERRED_SCORE`], whatever it says; with no score it
//!    does not count.
//! 5. **Repositories.** In a system the repositories are ordered too
//!    ([`repo_order`]): a repository depends on another when an edge leads
//!    from a node of the first to a node of the second and it is a
//!    dependency as above, or a trusted `crate_depends_on` between their
//!    packages ([`is_repo_dependency`]). The rest is steps 3 and 4 over the
//!    repository items, so a repository others depend on comes first.
//!
//! Rejected: a plain Kahn sort with a PageRank priority queue keeps related
//! units closer but gives no layer to explain a position with, and the issue
//! and the architecture both name layers; raw degree instead of PageRank
//! cannot tell a unit used by one hub from a unit used by many leaves.
//!
//! The output never depends on the order of the nodes and edges in
//! `graph.json`.

mod rank;

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

use cairn_core::{
    AreaId, Confidence, Edge, HierarchyId, HierarchyItem, HierarchyLevel, NodeId, Relation,
};
use cairn_graph::load::Graph;

use crate::areas::Areas;
use crate::hierarchy::Hierarchy;

/// The relations that make the source depend on the target, in graphify's
/// spelling. See the module documentation for why each is in or out.
pub const DEPENDENCY_RELATIONS: [&str; 7] = [
    "calls",
    "references",
    "imports_from",
    "imports",
    "uses",
    "implements",
    "inherits",
];

/// The lowest score at which an `INFERRED` edge counts as a dependency: the
/// threshold checkpoints use. Name-only call guesses score below it.
pub const MIN_INFERRED_SCORE: f64 = 0.8;

/// Whether `edge` makes its source depend on its target: its relation is one
/// of [`DEPENDENCY_RELATIONS`], and it was extracted, or inferred with a score
/// of at least [`MIN_INFERRED_SCORE`] (an inferred edge with no score is
/// taken at its word, as graphify always gives one).
pub fn is_dependency(edge: &Edge) -> bool {
    is_trusted(edge)
        && !edge.relation.is_undirected()
        && DEPENDENCY_RELATIONS.contains(&edge.relation.as_str())
}

/// Whether `edge` makes the repository of its source depend on the
/// repository of its target: it [is a dependency](is_dependency), or it is
/// a trusted `crate_depends_on` between two packages. Only edges whose two
/// ends lie in different repositories are asked.
pub fn is_repo_dependency(edge: &Edge) -> bool {
    is_trusted(edge) && depends(edge)
}

/// [`is_dependency`] for an edge of `graph`: an edge that joins two
/// repositories of a system ([`crosses`]) is read as `INFERRED` whatever it
/// says, and counts only with a score of at least [`MIN_INFERRED_SCORE`]
/// (none is not enough).
pub fn is_dependency_in(graph: &Graph, edge: &Edge) -> bool {
    trusted_in(graph, edge)
        && !edge.relation.is_undirected()
        && DEPENDENCY_RELATIONS.contains(&edge.relation.as_str())
}

/// [`is_repo_dependency`] for an edge of `graph`, trusted as
/// [`is_dependency_in`] trusts it.
pub fn is_repo_dependency_in(graph: &Graph, edge: &Edge) -> bool {
    trusted_in(graph, edge) && depends(edge)
}

/// A relation that makes a repository depend on another: a dependency
/// relation, or `crate_depends_on`; never an undirected one.
fn depends(edge: &Edge) -> bool {
    !edge.relation.is_undirected()
        && (DEPENDENCY_RELATIONS.contains(&edge.relation.as_str())
            || edge.relation.as_str() == Relation::CRATE_DEPENDS_ON)
}

/// [`is_trusted`], but an edge between two repositories needs a score of
/// at least [`MIN_INFERRED_SCORE`] whatever its confidence says.
fn trusted_in(graph: &Graph, edge: &Edge) -> bool {
    if crosses(graph, edge) {
        trusted_across(edge.confidence, edge.score)
    } else {
        is_trusted(edge)
    }
}

/// Whether an edge between two repositories, with this confidence and
/// score, may be relied on: not `AMBIGUOUS`, and scored at least
/// [`MIN_INFERRED_SCORE`]. It is read as `INFERRED` whatever it says.
pub fn trusted_across(confidence: Confidence, score: Option<f64>) -> bool {
    confidence != Confidence::Ambiguous && score.is_some_and(|s| s >= MIN_INFERRED_SCORE)
}

/// Whether `edge` joins two repositories of a system: both ends lie in a
/// repository ([`Graph::repo_of`]), and not in the same one.
pub fn crosses(graph: &Graph, edge: &Edge) -> bool {
    matches!(
        (graph.repo_of(&edge.source), graph.repo_of(&edge.target)),
        (Some(a), Some(b)) if a != b
    )
}

/// The confidence an edge of `graph` is read at: at most `INFERRED` when it
/// joins two repositories, whatever it says, as its end in the other
/// repository is a checkout that may not be the version in use.
pub fn confidence_in(graph: &Graph, edge: &Edge) -> Confidence {
    if crosses(graph, edge) {
        edge.confidence.min(Confidence::Inferred)
    } else {
        edge.confidence
    }
}

/// Extracted, or inferred with a score of at least [`MIN_INFERRED_SCORE`]
/// (an inferred edge with no score is taken at its word).
fn is_trusted(edge: &Edge) -> bool {
    match edge.confidence {
        Confidence::Extracted => true,
        Confidence::Inferred => edge.score.is_none_or(|s| s >= MIN_INFERRED_SCORE),
        Confidence::Ambiguous => false,
    }
}

/// What one unit of a [`LearningOrder`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Granularity {
    /// A file, with everything in it.
    File,
    /// A top-level symbol of a file, with everything nested in it.
    Symbol,
}

/// One unit of an [`Order`], where it stands and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<Id> {
    /// The unit.
    pub id: Id,
    /// The unit's strongly connected component. Components are numbered in
    /// reading order, and the members of one are next to each other.
    pub component: usize,
    /// 0 when the unit's component depends on no other; else one more than
    /// the highest layer among the components it depends on.
    pub layer: u32,
    /// The unit's PageRank over the dependency edges, from 0 to 1. The ranks
    /// of one order sum to 1.
    pub rank: f64,
}

/// Units in reading order, each after what it depends on unless the two
/// share a component.
#[derive(Debug, Clone)]
pub struct Order<Id> {
    entries: Vec<Entry<Id>>,
    position: HashMap<Id, usize>,
    /// By position: the positions of the direct dependencies, ascending.
    deps: Vec<Vec<usize>>,
    /// By position: the positions of the direct dependents, ascending.
    dependents: Vec<Vec<usize>>,
    /// By position: how many graph edges leave for each dependency, by
    /// dependency position.
    weights: Vec<BTreeMap<usize, u32>>,
}

impl<Id: PartialEq> PartialEq for Order<Id> {
    /// Two orders are equal when they read the same units the same way and
    /// hold the same dependencies; the lookups follow from those.
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries && self.weights == other.weights
    }
}

impl<Id: Clone + Ord + Hash> Order<Id> {
    /// Orders `ids` by `deps`, where `(a, b)` means `a` depends on `b` and
    /// each pair stands for one graph edge. Ids not in `ids` and self loops
    /// are ignored.
    pub fn new(
        ids: impl IntoIterator<Item = Id>,
        deps: impl IntoIterator<Item = (Id, Id)>,
    ) -> Self {
        let mut keys: Vec<Id> = ids.into_iter().collect();
        keys.sort();
        keys.dedup();
        let index: HashMap<&Id, usize> = keys.iter().enumerate().map(|(i, k)| (k, i)).collect();
        let edges: Vec<(usize, usize, u32)> = deps
            .into_iter()
            .filter_map(|(a, b)| Some((*index.get(&a)?, *index.get(&b)?, 1)))
            .filter(|(a, b, _)| a != b)
            .collect();
        let ranked = rank::rank(keys.len(), &edges, &keys);

        let mut pos_of = vec![0usize; keys.len()];
        for (p, &u) in ranked.sequence.iter().enumerate() {
            pos_of[u] = p;
        }
        let mut weights: Vec<BTreeMap<usize, u32>> = vec![BTreeMap::new(); keys.len()];
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); keys.len()];
        for &(u, v, w) in &edges {
            let slot = weights[pos_of[u]].entry(pos_of[v]).or_insert(0);
            *slot = slot.saturating_add(w);
        }
        for (p, w) in weights.iter().enumerate() {
            for &q in w.keys() {
                dependents[q].push(p);
            }
        }
        let deps = weights
            .iter()
            .map(|w| w.keys().copied().collect())
            .collect();
        let entries: Vec<Entry<Id>> = ranked
            .sequence
            .iter()
            .map(|&u| Entry {
                id: keys[u].clone(),
                component: ranked.component[u],
                layer: ranked.layer[u],
                rank: ranked.rank[u],
            })
            .collect();
        let position = entries
            .iter()
            .enumerate()
            .map(|(p, e)| (e.id.clone(), p))
            .collect();
        Self {
            entries,
            position,
            deps,
            dependents,
            weights,
        }
    }

    /// Every unit, in reading order.
    pub fn entries(&self) -> &[Entry<Id>] {
        &self.entries
    }

    /// The number of units.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is no unit.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Where a unit stands, from 0. `None` for an unknown id.
    pub fn position(&self, id: &Id) -> Option<usize> {
        self.position.get(id).copied()
    }

    /// A unit's entry. `None` for an unknown id.
    pub fn get(&self, id: &Id) -> Option<&Entry<Id>> {
        self.position(id).map(|p| &self.entries[p])
    }

    /// The units `id` depends on directly, in reading order.
    pub fn depends_on(&self, id: &Id) -> Vec<&Id> {
        self.related(id, &self.deps)
    }

    /// The units that depend on `id` directly, in reading order.
    pub fn dependents(&self, id: &Id) -> Vec<&Id> {
        self.related(id, &self.dependents)
    }

    /// How many graph edges make `a` depend on `b` directly. 0 when it does not.
    pub fn weight(&self, a: &Id, b: &Id) -> u32 {
        match (self.position(a), self.position(b)) {
            (Some(p), Some(q)) => self.weights[p].get(&q).copied().unwrap_or(0),
            _ => 0,
        }
    }

    /// Whether `a` and `b` are in one cycle of dependencies, and so are read
    /// together in no order that respects every edge.
    pub fn same_component(&self, a: &Id, b: &Id) -> bool {
        match (self.get(a), self.get(b)) {
            (Some(x), Some(y)) => x.component == y.component,
            _ => false,
        }
    }

    fn related(&self, id: &Id, by_pos: &[Vec<usize>]) -> Vec<&Id> {
        self.position(id)
            .map(|p| by_pos[p].iter().map(|&q| &self.entries[q].id).collect())
            .unwrap_or_default()
    }
}

/// The learning order of the hierarchy items at one granularity, with the
/// lookup from a graph node to the unit that holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct LearningOrder {
    granularity: Granularity,
    order: Order<HierarchyId>,
    unit_of: HashMap<NodeId, HierarchyId>,
}

impl LearningOrder {
    /// Orders every unit of `tree` at `granularity`.
    pub fn build(graph: &Graph, tree: &Hierarchy, granularity: Granularity) -> Self {
        Self::build_within(graph, tree, granularity, |_| true)
    }

    /// Orders only the units for which `keep` is true, by the dependencies
    /// between them; an edge to a unit left out is ignored. Used for the
    /// internal order of one area.
    pub fn build_within(
        graph: &Graph,
        tree: &Hierarchy,
        granularity: Granularity,
        keep: impl Fn(&HierarchyItem) -> bool,
    ) -> Self {
        let mut unit_of: HashMap<NodeId, HierarchyId> = HashMap::new();
        let mut ids: Vec<HierarchyId> = Vec::new();
        for (i, item) in tree.items().enumerate() {
            if is_unit(tree, i, granularity) && keep(item) {
                ids.push(item.id.clone());
            }
        }
        let kept: std::collections::HashSet<&HierarchyId> = ids.iter().collect();
        for node in graph.nodes() {
            if let Some(u) = unit_index(tree, &node.id, granularity) {
                let id = &tree.item_at(u).id;
                if kept.contains(id) {
                    unit_of.insert(node.id.clone(), id.clone());
                }
            }
        }
        let deps: Vec<(HierarchyId, HierarchyId)> = graph
            .edges()
            .filter(|e| is_dependency_in(graph, e))
            .filter_map(|e| {
                Some((
                    unit_of.get(&e.source)?.clone(),
                    unit_of.get(&e.target)?.clone(),
                ))
            })
            .collect();
        Self {
            granularity,
            order: Order::new(ids, deps),
            unit_of,
        }
    }

    /// What one unit is.
    pub fn granularity(&self) -> Granularity {
        self.granularity
    }

    /// The units, by hierarchy id, in reading order.
    pub fn order(&self) -> &Order<HierarchyId> {
        &self.order
    }

    /// The unit that holds a node. `None` for an external name and for a node
    /// above the granularity, such as a file node when units are symbols.
    pub fn unit_of(&self, node: &NodeId) -> Option<&HierarchyId> {
        self.unit_of.get(node)
    }

    /// Where the unit that holds a node stands. Nodes of one unit share it.
    pub fn position_of_node(&self, node: &NodeId) -> Option<usize> {
        self.order.position(self.unit_of(node)?)
    }
}

/// The order of the areas, by the dependencies between their nodes.
pub fn area_order(graph: &Graph, areas: &Areas) -> Order<AreaId> {
    let deps: Vec<(AreaId, AreaId)> = graph
        .edges()
        .filter(|e| is_dependency_in(graph, e))
        .filter_map(|e| {
            Some((
                areas.area_of(&e.source)?.id.clone(),
                areas.area_of(&e.target)?.id.clone(),
            ))
        })
        .collect();
    Order::new(areas.areas.iter().map(|a| a.id.clone()), deps)
}

/// The order of the repositories of a system, by hierarchy id: a
/// repository comes after the repositories it depends on
/// ([`is_repo_dependency`]), unless they depend on each other. Each pair
/// stands for one edge between them. Empty for one repository.
pub fn repo_order(graph: &Graph, tree: &Hierarchy) -> Order<HierarchyId> {
    let repo_of = |n: &NodeId| {
        let item = tree.item_of_node(n)?;
        tree.repo_of(&item.id).map(|r| r.id.clone())
    };
    let deps: Vec<(HierarchyId, HierarchyId)> = if tree.is_system() {
        graph
            .edges()
            .filter(|e| is_repo_dependency_in(graph, e))
            .filter_map(|e| Some((repo_of(&e.source)?, repo_of(&e.target)?)))
            .filter(|(a, b)| a != b)
            .collect()
    } else {
        Vec::new()
    };
    Order::new(tree.repos().into_iter().map(|r| r.id.clone()), deps)
}

/// Whether item `i` is a unit at `granularity`.
fn is_unit(tree: &Hierarchy, i: usize, granularity: Granularity) -> bool {
    let level = tree.item_at(i).level;
    match granularity {
        Granularity::File => level == HierarchyLevel::File,
        Granularity::Symbol => {
            level == HierarchyLevel::Symbol
                && tree
                    .parent_at(i)
                    .is_some_and(|p| tree.item_at(p).level != HierarchyLevel::Symbol)
        }
    }
}

/// The index of the unit that holds a node: the item itself or its nearest
/// ancestor that is a unit.
fn unit_index(tree: &Hierarchy, node: &NodeId, granularity: Granularity) -> Option<usize> {
    std::iter::successors(tree.node_index(node), |&i| tree.parent_at(i))
        .find(|&i| is_unit(tree, i, granularity))
}
