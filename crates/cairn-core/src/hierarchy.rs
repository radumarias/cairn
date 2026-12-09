//! The readable tree Cairn builds over the graph, its named areas, and the
//! rolled-up edges the map draws between them.

use serde::{Deserialize, Serialize};

use crate::graph::{Confidence, Relation};
use crate::id::{AreaId, HierarchyId, NodeId};

/// How deep a hierarchy item sits.
///
/// The variants are ordered from the top down. A child sits at its parent's
/// level or below it; a method is a symbol under a symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HierarchyLevel {
    /// The repository itself; the root of the tree.
    Repo,
    /// A package in the repository, such as a crate.
    Package,
    /// A module or directory.
    Module,
    /// A source file.
    File,
    /// A symbol inside a file.
    Symbol,
}

/// One item of the hierarchy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HierarchyItem {
    /// The item's id.
    pub id: HierarchyId,
    /// How deep the item sits.
    pub level: HierarchyLevel,
    /// The name to show, for example a directory name or a symbol name.
    pub label: String,
    /// The item above this one. `None` for the repository root.
    pub parent: Option<HierarchyId>,
    /// The items directly below this one, in display order.
    pub children: Vec<HierarchyId>,
    /// The graph node this item stands for. `None` for an item with no node of
    /// its own, such as a directory.
    pub node: Option<NodeId>,
}

/// A named part of the codebase: graphify's communities rolled up along the
/// module tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Area {
    /// The area's id.
    pub id: AreaId,
    /// A readable name built from the module paths the area covers.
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
}

/// The graph edges between two items shown side by side on the map, rolled up.
/// There is one link for each source, target and relation.
///
/// `Id` is the id type of the items: [`AreaId`] between areas, [`HierarchyId`]
/// between the children of a hierarchy item.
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
