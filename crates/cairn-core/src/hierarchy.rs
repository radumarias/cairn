//! The readable tree Cairn builds over the graph, its named areas, and the
//! rolled-up edges the map draws between them.

use serde::{Deserialize, Serialize};

use crate::graph::{Complexity, Confidence, NodeCategory, Relation, Summary};
use crate::id::{AreaId, HierarchyId, NodeId};

/// How deep a hierarchy item sits.
///
/// The variants are ordered from the top down. A child sits at its parent's
/// level or below it; a method is a symbol under a symbol.
///
/// The root of the tree is the one item at the topmost level present: the
/// repository when one repository is served, the system when several are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HierarchyLevel {
    /// A system: several repositories served together. It is the root of the
    /// tree of a system. A tree of one repository has no item at this level.
    System,
    /// A repository. It is the root of the tree when one repository is
    /// served, and a child of the system item in a system.
    Repo,
    /// A package in a repository, such as a crate.
    Package,
    /// A module or directory.
    Module,
    /// A source file.
    File,
    /// A symbol inside a file.
    Symbol,
}

/// How many files and symbols of one category lie in a hierarchy item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CategoryCount {
    /// The category that was counted.
    pub category: NodeCategory,
    /// How many files of the category the item holds. A file item counts
    /// itself.
    pub files: u32,
    /// How many symbols of the category the item holds, at any depth. A
    /// symbol item counts itself.
    pub symbols: u32,
}

/// One item of the hierarchy.
///
/// `counts` came with the workspace. An item written before it still reads,
/// with no counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HierarchyItem {
    /// The item's id.
    pub id: HierarchyId,
    /// How deep the item sits.
    pub level: HierarchyLevel,
    /// The name to show, for example a directory name or a symbol name.
    pub label: String,
    /// The item above this one. `None` for the root of the tree.
    pub parent: Option<HierarchyId>,
    /// The items directly below this one, in display order.
    pub children: Vec<HierarchyId>,
    /// The graph node this item stands for. `None` for an item with no node of
    /// its own, such as a directory, a repository or a system.
    pub node: Option<NodeId>,
    /// The files and symbols in the item's subtree, the item itself included,
    /// by category. There is one entry for each category that has a file or a
    /// symbol there, in the order of [`NodeCategory`]. Empty until the
    /// hierarchy has been counted.
    #[serde(default)]
    pub counts: Vec<CategoryCount>,
}

/// A named part of the codebase: graphify's communities rolled up along the
/// module tree.
///
/// In a system each repository has areas of its own, and an area never holds
/// items of two repositories.
///
/// `summary` and `complexity` came with the workspace. An area written before
/// them still reads, with both `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Area {
    /// The area's id.
    pub id: AreaId,
    /// A readable name built from the module paths the area covers. No two
    /// areas of one repository share a name; in a system two repositories can
    /// each have an area of the same name.
    pub name: String,
    /// The topmost hierarchy items that lie wholly inside the area. Everything
    /// below a member belongs to the area too. An item belongs to one area at
    /// most; external nodes belong to none.
    pub members: Vec<HierarchyId>,
    /// How many graph nodes the area holds.
    pub size: u32,
    /// The share of the area's edges that stay inside it, from 0 to 1. An
    /// area with no edges has 0; the value is never NaN, which JSON cannot
    /// carry.
    pub cohesion: f64,
    /// The area's most connected nodes, most connected first.
    pub hubs: Vec<NodeId>,
    /// One line that says what the area holds. `None` until one is written.
    #[serde(default)]
    pub summary: Option<Summary>,
    /// The grade of the area as a whole, worked out from the grades of the
    /// nodes it holds. `None` until they are graded.
    #[serde(default)]
    pub complexity: Option<Complexity>,
}

/// The graph edges between two items shown side by side on the map, rolled up.
/// There is one link for each source, target and relation.
///
/// `Id` is the id type of the items: [`AreaId`] between areas, [`HierarchyId`]
/// between the children of a hierarchy item. The children of the root of a
/// system are its repositories, so the links there are the edges between
/// repositories.
///
/// A link has a source and a target also when its relation has no direction
/// ([`Relation::is_undirected`]), and which is which says nothing. Its edges
/// are rolled up as they are written, like any others, so the edges of such
/// a relation between two items can be split over two links, one in each
/// order of the two. Whoever shows them adds the two up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link<Id> {
    /// The item the edges leave.
    pub source: Id,
    /// The item the edges reach.
    pub target: Id,
    /// The relation the edges share.
    pub relation: Relation,
    /// How many graph edges the link stands for.
    pub count: u32,
    /// The weakest confidence among those edges.
    pub confidence: Confidence,
}
