use std::collections::HashMap;

use cairn_core::{Confidence, Edge, Error, Node, NodeId, NodeKind, Relation, Result, Span};
use petgraph::graph::{DiGraph, EdgeIndex, NodeIndex};
use serde_json::{Map, Value};

use super::SUPPORTED_SCHEMA_VERSION;
use super::manifest::Manifest;
use super::raw::{RawEdge, RawGraph, RawNode};

/// graphify's graph as petgraph, with lookup by [`NodeId`].
///
/// Node weights are [`Node`], edge weights [`Edge`]. Edge direction is
/// source to target as graphify wrote it.
#[derive(Debug)]
pub struct Graph {
    /// The underlying petgraph. Read it for traversals.
    pub graph: DiGraph<Node, Edge>,
    index: HashMap<NodeId, NodeIndex>,
    /// `graph.graphify_version` from the file, if present.
    pub graphify_version: Option<String>,
    /// Hash per file from `manifest.json`; `None` if there was no manifest.
    pub manifest: Option<Manifest>,
    /// Hyperedges, kept as written (Cairn does not use them yet).
    pub hyperedges: Vec<Value>,
    /// Graph-level attributes and top-level fields Cairn does not read.
    pub extra: Map<String, Value>,
    node_extra: HashMap<NodeId, Map<String, Value>>,
    edge_extra: HashMap<EdgeIndex, Map<String, Value>>,
    /// Node entries dropped because an earlier entry had the same id.
    pub duplicate_nodes: usize,
    /// Edges dropped because an endpoint is not a node of the graph.
    pub dangling_edges: usize,
}

/// Refuses any `graph.schema_version` other than [`SUPPORTED_SCHEMA_VERSION`].
///
/// `found` is the value as written; a string is shown quoted, so `"1"` (text)
/// is not reported as if it were the number 1.
pub(super) fn check_schema_version(found: Option<&Value>) -> Result<()> {
    if found.and_then(Value::as_u64) == Some(SUPPORTED_SCHEMA_VERSION) {
        return Ok(());
    }
    Err(Error::GraphSchemaUnsupported {
        found: found.map_or_else(|| "missing".into(), Value::to_string),
        supported: SUPPORTED_SCHEMA_VERSION.to_string(),
    })
}

impl Graph {
    pub(super) fn from_raw(raw: RawGraph) -> Result<Self> {
        check_schema_version(raw.graph.get("schema_version"))?;
        let graphify_version = raw
            .graph
            .get("graphify_version")
            .and_then(Value::as_str)
            .map(str::to_owned);

        let mut graph = DiGraph::with_capacity(raw.nodes.len(), raw.links.len());
        let mut index = HashMap::with_capacity(raw.nodes.len());
        let mut node_extra = HashMap::new();
        let mut duplicate_nodes = 0;
        for n in raw.nodes {
            let id = NodeId::new(n.id.as_str());
            if index.contains_key(&id) {
                duplicate_nodes += 1; // first entry wins
                continue;
            }
            let (node, extra) = convert_node(n);
            if !extra.is_empty() {
                node_extra.insert(id.clone(), extra);
            }
            index.insert(id, graph.add_node(node));
        }
        let mut dangling_edges = 0;
        let mut edge_extra = HashMap::new();
        for e in raw.links {
            let (Some(&s), Some(&t)) = (
                index.get(&NodeId::new(e.source.as_str())),
                index.get(&NodeId::new(e.target.as_str())),
            ) else {
                dangling_edges += 1;
                continue;
            };
            let (edge, extra) = convert_edge(e);
            let i = graph.add_edge(s, t, edge);
            if !extra.is_empty() {
                edge_extra.insert(i, extra);
            }
        }

        let mut extra = raw.extra;
        let mut graph_attrs = raw.graph;
        graph_attrs.remove("schema_version");
        graph_attrs.remove("graphify_version");
        if !graph_attrs.is_empty() {
            extra.insert("graph".into(), Value::Object(graph_attrs));
        }
        Ok(Self {
            graph,
            index,
            graphify_version,
            manifest: None,
            hyperedges: raw.hyperedges,
            extra,
            node_extra,
            edge_extra,
            duplicate_nodes,
            dangling_edges,
        })
    }

    /// Number of nodes.
    pub fn node_count(&self) -> usize {
        self.graph.node_count()
    }

    /// Number of edges.
    pub fn edge_count(&self) -> usize {
        self.graph.edge_count()
    }

    /// The petgraph index of a node.
    pub fn index_of(&self, id: &NodeId) -> Option<NodeIndex> {
        self.index.get(id).copied()
    }

    /// The node with this id.
    pub fn node(&self, id: &NodeId) -> Option<&Node> {
        self.index_of(id).map(|i| &self.graph[i])
    }

    /// Every node, in file order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.graph.node_weights()
    }

    /// Every edge, in file order.
    pub fn edges(&self) -> impl Iterator<Item = &Edge> {
        self.graph.edge_weights()
    }

    /// Fields of a node's JSON entry that Cairn does not read (`file_type`, ...).
    pub fn node_extra(&self, id: &NodeId) -> Option<&Map<String, Value>> {
        self.node_extra.get(id)
    }

    /// Fields of an edge's JSON entry that Cairn does not read (`weight`,
    /// `also_seen`, ...), by the edge's petgraph index.
    pub fn edge_extra(&self, edge: EdgeIndex) -> Option<&Map<String, Value>> {
        self.edge_extra.get(&edge)
    }
}

/// `"L609"` (or `"609"`) to 609. Anything else, and line 0, is no line.
pub(super) fn parse_line(loc: &str) -> Option<u32> {
    let t = loc.trim();
    let t = t.strip_prefix(['L', 'l']).unwrap_or(t);
    let digits: &str = t.split(['-', ':', ',']).next().unwrap_or("");
    digits.parse().ok().filter(|&n| n > 0)
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

fn convert_node(n: RawNode) -> (Node, Map<String, Value>) {
    let line = n.source_location.as_deref().and_then(parse_line);
    let node = Node {
        label: non_empty(n.label).unwrap_or_else(|| n.id.clone()),
        id: NodeId::new(n.id),
        kind: if n.external {
            NodeKind::External
        } else {
            NodeKind::Unknown
        },
        file: non_empty(n.source_file),
        span: line.map(|l| Span { start: l, end: l }),
        signature: None,
        doc: None,
        community: n.community,
        content_hash: None,
    };
    (node, n.extra)
}

fn convert_edge(e: RawEdge) -> (Edge, Map<String, Value>) {
    let confidence = match e
        .confidence
        .as_deref()
        .map(str::to_ascii_uppercase)
        .as_deref()
    {
        Some("EXTRACTED") => Confidence::Extracted,
        Some("AMBIGUOUS") => Confidence::Ambiguous,
        // INFERRED, missing or unrecognised: the middle value, never overstated.
        _ => Confidence::Inferred,
    };
    let edge = Edge {
        source: NodeId::new(e.source),
        target: NodeId::new(e.target),
        relation: Relation::new(e.relation.unwrap_or_default()),
        confidence,
        score: e.confidence_score,
        file: non_empty(e.source_file),
        line: e.source_location.as_deref().and_then(parse_line),
        context: non_empty(e.context),
    };
    (edge, e.extra)
}
