//! The bodies of the settled HTTP operations in `api/openapi.yaml`: the M1
//! operations and the workspace operations (`getDomains`, `getDiff`,
//! `exportGraph`).
//!
//! Where a response has a `nodes` list, the list holds each node the response
//! names by id, once, so a client needs no second request to label them.
//! [`NodeDetail`] names nodes only inside hierarchy items, which carry their
//! own label, so it has none. [`GraphExport`] is the exception: its `nodes`
//! are the graph itself, whether or not an edge names them.

use serde::{Deserialize, Serialize};

use crate::domain::{Domain, DomainFlow};
use crate::graph::{Complexity, Confidence, Edge, Node, NodeCategory, NodeKind, Span};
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

/// One repository of a system, in [`RepoSummary::repos`].
///
/// It says what belongs to the repository and nothing about where the
/// repository is on the machine. Its size is in the `counts` of its
/// hierarchy item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoEntry {
    /// The name the system gives the repository. It is unique in the system,
    /// it is the label of the repository's hierarchy item, and it is the
    /// first segment of the path of every file in the repository.
    ///
    /// It is one plain path segment: 1 to 64 characters of `a-z`, `0-9`,
    /// `-`, `_` and `.`, starting with a letter or a digit and not ending
    /// with `.`, and never a device name Windows reserves (`con`, `prn`,
    /// `aux`, `nul`, `com1` to `com9`, `lpt1` to `lpt9`) whole or before its
    /// first `.`.
    pub name: String,
    /// The hierarchy item for the repository: a child of
    /// [`RepoSummary::root`], at level
    /// [`HierarchyLevel::Repo`](crate::HierarchyLevel::Repo).
    pub item: HierarchyId,
    /// The opening of the repository's README, as plain text. `None` when
    /// there is none.
    pub readme: Option<String>,
    /// The repository's areas, in display order. Each is one of
    /// [`RepoSummary::areas`], and each of those is in one repository.
    pub areas: Vec<AreaId>,
    /// The nodes of the repository where execution starts. Each is one of
    /// [`RepoSummary::entry_points`], and each of those is in one repository.
    pub entry_points: Vec<NodeId>,
}

/// `getRepo`: what is being served, for the Start here page and the top of
/// the map: one repository, or a system of several.
///
/// With one repository `repos` is empty and everything here is about that
/// repository. In a system `repos` lists the repositories, and the other
/// fields are about the system as a whole.
///
/// `repos` came with systems. A summary written before it still reads, as
/// that of one repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepoSummary {
    /// The repository's name, taken from its directory. In a system, the
    /// system's name.
    pub name: String,
    /// The opening of the repository's README, as plain text. `None` when
    /// there is none. In a system, the README of the system's own directory;
    /// each repository's is in `repos`.
    pub readme: Option<String>,
    /// The version of the local graphify CLI that wrote the graph. In a
    /// system, of the one that merged the graphs of the repositories.
    pub graphify_version: String,
    /// The size of the graph. In a system, of the one graph that holds every
    /// repository.
    pub stats: GraphStats,
    /// The root of the hierarchy: the item for the repository itself, or in
    /// a system the item for the system.
    pub root: HierarchyId,
    /// The repositories of the system, in the order of the children of
    /// `root`. Empty when one repository is served: that is how a client
    /// tells the two apart.
    #[serde(default)]
    pub repos: Vec<RepoEntry>,
    /// The areas, in display order. In a system, the areas of every
    /// repository; `repos` says which are whose.
    pub areas: Vec<Area>,
    /// The edges between areas, rolled up. In a system, between the areas of
    /// two repositories too.
    pub area_links: Vec<Link<AreaId>>,
    /// The nodes where execution starts, such as `main`. In a system, those
    /// of every repository.
    pub entry_points: Vec<NodeId>,
    /// The most connected nodes of the whole graph, most connected first.
    pub hubs: Vec<NodeId>,
    /// Each node named by `entry_points`, `hubs` and the areas' `hubs`, once.
    /// The entry points in `repos` are among them.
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
    /// The hierarchy items from the root of the tree down to the item that
    /// stands for this node, which comes last. In a system the first is the
    /// system and the second the node's repository. Empty for a node outside
    /// the hierarchy, such as an external name.
    pub ancestors: Vec<HierarchyItem>,
}

/// `getSource`: lines of one source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSlice {
    /// The file the lines come from, relative to the repository root. In a
    /// system, the repository's name, `/`, then the path in that repository.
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
        /// The files that changed, relative to the repository root. In a
        /// system, each is the repository's name, `/`, then the path in
        /// that repository.
        files: Vec<String>,
    },
    /// A new graph is being served. Open views should load their data again.
    GraphUpdated {
        /// The nodes that were added, changed or removed.
        changed: Vec<NodeId>,
    },
    /// The update failed. The previous graph is still being served.
    UpdateFailed {
        /// What went wrong, for the reader. In a system it names the
        /// repository whose update failed by its name in the system, never
        /// by its directory.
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

/// Whether there is a domain view to show, and whether it is current.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DomainStatus {
    /// A local agent built the view for the graph being served.
    Ready,
    /// A view is kept, but it was built for an earlier graph. It is still
    /// shown: what cited a node that is gone has been dropped, and code added
    /// since is not in it.
    Stale,
    /// No view is kept and only a local agent can build one. It does not say
    /// whether an agent is installed. Everything else in the workspace works
    /// without the view.
    AgentRequired,
}

/// `getDomains`: what the product does, as domains and the flows through
/// them, each tied to the code it rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainView {
    /// Whether there is a view. With [`DomainStatus::AgentRequired`] the
    /// three lists are empty.
    pub status: DomainStatus,
    /// The domains, in display order.
    pub domains: Vec<Domain>,
    /// The flows, in display order. Every step is within one of `domains`.
    pub flows: Vec<DomainFlow>,
    /// Each node named by the domains' `entities` and the steps' `cites`, once.
    pub nodes: Vec<Node>,
}

/// Whether the repository could be compared with a commit. In a system, the
/// one repository the request named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffStatus {
    /// The comparison was made.
    Ready,
    /// The repository is not a git work tree with a commit in it, or git is
    /// not installed, so there is nothing to compare with.
    GitRequired,
}

/// `getDiff`: what changed in the repository since a commit, and what the
/// change touches, for the canvas to mark.
///
/// In a system each repository has a history of its own, so one request
/// compares one repository, the one it names. `changed` then lies in that
/// repository; `affected` can reach into the others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffOverlay {
    /// Whether the comparison was made. With [`DiffStatus::GitRequired`]
    /// `base` is `None` and every list is empty.
    pub status: DiffStatus,
    /// The commit the files on disk were compared with, as its full hash.
    pub base: Option<String>,
    /// The nodes with a changed line inside their span, or a place inside it
    /// where lines were removed, in the order of their files and lines. A
    /// file git does not track yet counts as changed in whole. A node that
    /// was removed is not in the graph, so it is not listed.
    pub changed: Vec<NodeId>,
    /// The blast radius: the nodes that depend on a changed node, directly or
    /// through other nodes, nearest first. A node depends on another when an
    /// edge leads from it to the other and the edge is not one of containment
    /// ([`Relation::is_containment`](crate::Relation::is_containment)), so
    /// callers, importers and implementers count, the tests among them. An
    /// edge with no direction
    /// ([`Relation::is_undirected`](crate::Relation::is_undirected)) is not
    /// followed either way. A changed node is not repeated here.
    pub affected: Vec<NodeId>,
    /// Every hierarchy item with a changed node in its subtree, the item of
    /// the node itself included, a parent before its children. It is what
    /// marks a card that stands for no node, such as a directory; an area is
    /// marked when one of its `members` is listed.
    pub changed_items: Vec<HierarchyId>,
    /// The same for `affected`. An item can be in both lists.
    pub affected_items: Vec<HierarchyId>,
    /// Each node named by `changed` and `affected`, once.
    pub nodes: Vec<Node>,
}

/// The request of `exportGraph`, and the record of it in the export: which
/// part of the graph to keep.
///
/// An empty list does not filter. A node is kept when it passes every list
/// about nodes. An edge is kept when both its ends are kept and it passes
/// `confidences`.
///
/// Every list must be written, and no other field may be: a request with a
/// misspelt list is refused, not read as "keep everything". The default is
/// the filter that keeps the whole graph.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphFilter {
    /// Keep nodes of these kinds.
    pub kinds: Vec<NodeKind>,
    /// Keep nodes of these categories.
    pub categories: Vec<NodeCategory>,
    /// Keep nodes with these grades. A node with no grade passes only when
    /// the list is empty.
    pub complexities: Vec<Complexity>,
    /// Keep nodes inside these areas. A node in no area, such as an external
    /// name, passes only when the list is empty.
    pub areas: Vec<AreaId>,
    /// Keep edges with these confidences.
    pub confidences: Vec<Confidence>,
}

/// The value of [`GraphExport::schema_version`] this build writes.
pub const EXPORT_SCHEMA_VERSION: u32 = 1;

/// `exportGraph`: the graph, or the part of it a filter keeps, as a file of
/// Cairn's own to hand to another tool. It is not graphify's `graph.json`
/// and Cairn does not read it back. An export of a system is one graph like
/// any other: its ids and files are those of the system, and it does not list
/// the repositories.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphExport {
    /// The version of this format, [`EXPORT_SCHEMA_VERSION`]. It goes up when
    /// a reader of the previous version would misread the file.
    pub schema_version: u32,
    /// The repository's name, taken from its directory. In a system, the
    /// system's name.
    pub name: String,
    /// The version of the local graphify CLI that wrote the graph.
    pub graphify_version: String,
    /// The filter that was applied. All lists empty means the whole graph.
    pub filter: GraphFilter,
    /// The nodes that passed the filter, in the order of the graph.
    pub nodes: Vec<Node>,
    /// The edges that passed the filter, in the order of the graph. Both ends
    /// of each are in `nodes`.
    pub edges: Vec<Edge>,
}
