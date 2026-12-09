//! The response bodies of the M1 HTTP operations in `api/openapi.yaml`.
//!
//! Where a response has a `nodes` list, the list holds each node the response
//! names by id, once, so a client needs no second request to label them.
//! [`NodeDetail`] names nodes only inside hierarchy items, which carry their
//! own label, so it has none.

use serde::{Deserialize, Serialize};

use crate::graph::{Edge, Node, Span};
use crate::hierarchy::{Area, HierarchyItem, Link};
use crate::id::{AreaId, HierarchyId, NodeId};

/// The size of the loaded graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphStats {
    /// The number of nodes.
    pub nodes: u32,
    /// The number of edges.
    pub edges: u32,
    /// The number of source files the graph names.
    pub files: u32,
}

/// `getRepo`: what the analysed repository is, for the Start here page and the
/// top of the map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepoSummary {
    /// The repository's name, taken from its directory.
    pub name: String,
    /// The opening of the repository's README, as plain text. `None` when
    /// there is none.
    pub readme: Option<String>,
    /// The version of the local graphify CLI that wrote the graph.
    pub graphify_version: String,
    /// The size of the graph.
    pub stats: GraphStats,
    /// The hierarchy item for the repository itself.
    pub root: HierarchyId,
    /// The areas, in display order.
    pub areas: Vec<Area>,
    /// The edges between areas, rolled up.
    pub area_links: Vec<Link<AreaId>>,
    /// The nodes where execution starts, such as `main`.
    pub entry_points: Vec<NodeId>,
    /// The most connected nodes of the whole graph, most connected first.
    pub hubs: Vec<NodeId>,
    /// Each node named by `entry_points`, `hubs` and the areas' `hubs`, once.
    pub nodes: Vec<Node>,
}

/// `getHierarchy`: one hierarchy item opened one level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HierarchyView {
    /// The item that was asked for.
    pub item: HierarchyItem,
    /// The item's direct children, in the order of `item.children`.
    pub children: Vec<HierarchyItem>,
    /// The edges between the children, rolled up.
    pub links: Vec<Link<HierarchyId>>,
    /// Each node named by `item.node` and the children's `node`, once.
    pub nodes: Vec<Node>,
}

/// `getNode`: one node and where it sits in the hierarchy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeDetail {
    /// The node.
    pub node: Node,
    /// The hierarchy items from the repository root down to the item that
    /// stands for this node, which comes last. Empty for a node outside the
    /// hierarchy, such as an external name.
    pub ancestors: Vec<HierarchyItem>,
}

/// `getSource`: lines of one source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSlice {
    /// The file the lines come from, relative to the repository root.
    pub file: String,
    /// The lines actually returned. The server caps the size of a slice, so
    /// this can end before the line that was asked for.
    pub span: Span,
    /// How many lines the whole file has. A line feed at the very end of the
    /// file does not start another line, so `a\nb\n` has two. A file with no
    /// text counts as one empty line, so this is never 0 and `span` always
    /// lies inside the file.
    pub total_lines: u32,
    /// The lines, joined with a line feed and with no line feed after the last.
    pub text: String,
}

/// `searchNodes`: the answer to a search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResults {
    /// The matching nodes, best match first. An ambiguous name gives several.
    pub nodes: Vec<Node>,
}

/// `getNeighbours`: a piece of the graph, as some edges and the nodes they name.
///
/// For `getNeighbours` the requested node is always in `nodes`, also when no
/// edge matches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subgraph {
    /// Each node the response is about, once. Every endpoint of `edges` is
    /// among them.
    pub nodes: Vec<Node>,
    /// The edges.
    pub edges: Vec<Edge>,
}

/// `getTrace`: the shortest chain of edges between two nodes.
///
/// With n edges there are n + 1 nodes, and edge i joins node i to node i + 1.
/// No connection gives empty `nodes` and `edges`; a trace from a node to
/// itself gives that one node and no edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    /// The nodes along the trace, from the start node to the end node.
    pub nodes: Vec<Node>,
    /// The edges along the trace, in order. In an undirected trace an edge can
    /// point against the direction of travel.
    pub edges: Vec<Edge>,
    /// The position in `edges`, counted from 0, of the hop to trust least: the
    /// weakest confidence, then the lowest score, then the earliest. An edge
    /// with no score counts as a score of 0. `None` when there is no edge.
    pub weakest: Option<u32>,
}

/// Which edges of a node to follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Edges that reach the node.
    In,
    /// Edges that leave the node.
    Out,
    /// All of the node's edges.
    #[default]
    Both,
}

/// `streamEvents`: one live-refresh event.
///
/// On the wire the variant is named by a `type` property, and the `event`
/// field of the server-sent event carries the same name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// Files changed on disk and `graphify update` is running.
    UpdateStarted {
        /// The files that changed, relative to the repository root.
        files: Vec<String>,
    },
    /// A new graph is being served. Open views should load their data again.
    GraphUpdated {
        /// The nodes that were added, changed or removed.
        changed: Vec<NodeId>,
    },
    /// The update failed. The previous graph is still being served.
    UpdateFailed {
        /// What went wrong, for the reader.
        message: String,
    },
}

impl Event {
    /// The name of the variant on the wire, for the `event` field of the
    /// server-sent event.
    pub fn name(&self) -> &'static str {
        match self {
            Self::UpdateStarted { .. } => "update_started",
            Self::GraphUpdated { .. } => "graph_updated",
            Self::UpdateFailed { .. } => "update_failed",
        }
    }
}
