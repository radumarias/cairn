use std::collections::HashMap;

use cairn_core::{
    Confidence, Edge, Error, Node, NodeCategory, NodeId, NodeKind, Relation, Result, Span,
};
use petgraph::graph::{DiGraph, EdgeIndex, NodeIndex};
use serde_json::{Map, Value};

use super::SUPPORTED_SCHEMA_VERSION;
use super::manifest::Manifest;
use super::paths::normalize;
use super::raw::{RawEdge, RawGraph, RawNode, read_edge};
use super::system::MemberRoots;

/// graphify's graph as petgraph, with lookup by [`NodeId`].
///
/// Node weights are [`Node`], edge weights [`Edge`].
///
/// Edge direction: graphify writes `graph.json` with `"directed": false`, but
/// the stored order of `source`/`target` is the true direction (graphify's own
/// readers rely on it), and legacy files carry it in `_src`/`_tgt` markers.
/// Cairn reads the markers when present, else `source` to `target`, and ignores
/// the `directed` flag (kept in [`Graph::extra`]). The petgraph is always directed.
///
/// `source_file` paths (nodes, edges, manifest keys) are normalised to
/// repo-relative `/` form: graphify writes them that way; a leading `./` is
/// stripped, `\` becomes `/`, and an absolute path under the repo root is made
/// relative when the root is known.
#[derive(Debug)]
pub struct Graph {
    pub(super) graph: DiGraph<Node, Edge>,
    pub(super) index: HashMap<NodeId, NodeIndex>,
    /// `graph.graphify_version` from the file, if present.
    pub graphify_version: Option<String>,
    /// Hash per file from `manifest.json`; `None` if there was no manifest or it
    /// could not be read (see [`Graph::manifest_error`]).
    pub manifest: Option<Manifest>,
    /// Why `manifest.json` was not loaded, when it exists but is unreadable.
    pub manifest_error: Option<String>,
    /// Hyperedges, kept as written (Cairn does not use them yet).
    pub hyperedges: Vec<Value>,
    /// Graph-level attributes and top-level fields Cairn does not read.
    pub extra: Map<String, Value>,
    pub(super) node_extra: HashMap<NodeId, Map<String, Value>>,
    pub(super) edge_extra: HashMap<EdgeIndex, Map<String, Value>>,
    /// Loaded from the merged graph of a system (see `load_system_graph`).
    pub(super) is_system: bool,
    /// Node entries dropped because an earlier entry had the same id.
    pub duplicate_nodes: usize,
    /// Edges dropped because an endpoint is not a node of the graph.
    pub dangling_edges: usize,
    /// Edges dropped because they are not objects, lack an endpoint, or have
    /// no relation.
    pub invalid_edges: usize,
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
    /// `system` is `None` for one repository. For a system it maps each member's
    /// name to the roots that make its absolute paths relative; a node's file
    /// and its edges' files then gain the member's name.
    pub(super) fn from_raw(
        raw: RawGraph,
        roots: &[String],
        system: Option<&MemberRoots>,
    ) -> Result<Self> {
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
            let (node, extra) = convert_node(n, roots, system);
            if !extra.is_empty() {
                node_extra.insert(id.clone(), extra);
            }
            index.insert(id, graph.add_node(node));
        }
        let mut dangling_edges = 0;
        let mut invalid_edges = raw.malformed_links;
        let mut edge_extra = HashMap::new();
        for e in raw.links {
            let e = read_edge(e);
            let (Some(src), Some(tgt)) = (e.source.clone(), e.target.clone()) else {
                invalid_edges += 1;
                continue;
            };
            if e.relation.as_deref().is_none_or(str::is_empty) {
                invalid_edges += 1;
                continue;
            }
            let (Some(&s), Some(&t)) = (
                index.get(&NodeId::new(src.as_str())),
                index.get(&NodeId::new(tgt.as_str())),
            ) else {
                dangling_edges += 1;
                continue;
            };
            let in_system = system.map(|m| {
                // The call site is in the source's repository; an external
                // source has none, so the target's is used.
                let repo_at = |i: NodeIndex, id: &str| {
                    (graph[i].kind != NodeKind::External)
                        .then(|| repo_extra(node_extra.get(&NodeId::new(id))))
                        .flatten()
                };
                let repo = repo_at(s, &src).or_else(|| repo_at(t, &tgt));
                (m, repo)
            });
            let (edge, extra) = convert_edge(e, src, tgt, roots, in_system);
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
            manifest_error: None,
            hyperedges: raw.hyperedges,
            extra,
            node_extra,
            edge_extra,
            is_system: system.is_some(),
            duplicate_nodes,
            dangling_edges,
            invalid_edges,
        })
    }

    /// The repository of a node of a system: its `repo` extra. `None` for an
    /// external node, an unknown id and every node of a single repository.
    pub fn repo_of(&self, id: &NodeId) -> Option<&str> {
        if !self.is_system || self.node(id)?.kind == NodeKind::External {
            return None;
        }
        repo_extra(self.node_extra.get(id))
    }

    /// The node's file as a path inside its repository: `src/validate.rs` for
    /// `core/src/validate.rs`. For one repository this is `Node.file`.
    pub fn file_in_repo(&self, id: &NodeId) -> Option<&str> {
        let file = self.node(id)?.file.as_deref()?;
        match self.repo_of(id) {
            Some(repo) => file.strip_prefix(repo)?.strip_prefix('/'),
            None => Some(file),
        }
    }

    /// The underlying petgraph, for traversals.
    pub fn graph(&self) -> &DiGraph<Node, Edge> {
        &self.graph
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

fn repo_extra(extra: Option<&Map<String, Value>>) -> Option<&str> {
    extra?.get("repo")?.as_str().filter(|r| !r.is_empty())
}

/// A file of a repository of a system: `<repo>/<normalised path>`.
fn in_member(file: &str, repo: &str, system: &MemberRoots) -> String {
    let roots = system.get(repo).map_or(&[][..], Vec::as_slice);
    let file = normalize(file, roots);
    // No path (the member's root itself) stays empty, so the caller drops it.
    if file.is_empty() {
        file
    } else {
        format!("{repo}/{file}")
    }
}

fn convert_node(
    n: RawNode,
    roots: &[String],
    system: Option<&MemberRoots>,
) -> (Node, Map<String, Value>) {
    // An external node has no repository, and its community is not one of a member's.
    let repo = if n.external {
        None
    } else {
        repo_extra(Some(&n.extra)).map(str::to_owned)
    };
    let community = if system.is_some() && n.external {
        None
    } else {
        n.community
    };
    let line = n.source_location.as_deref().and_then(parse_line);
    let node = Node {
        label: non_empty(n.label).unwrap_or_else(|| n.id.clone()),
        id: NodeId::new(n.id),
        kind: if n.external {
            NodeKind::External
        } else {
            NodeKind::Unknown
        },
        file: non_empty(n.source_file)
            .map(|f| match (system, &repo) {
                (Some(m), Some(r)) => in_member(&f, r, m),
                _ => normalize(&f, roots),
            })
            .filter(|f| !f.is_empty()),
        span: line.map(|l| Span { start: l, end: l }),
        signature: None,
        doc: None,
        community,
        content_hash: None,
        category: NodeCategory::default(),
        complexity: None,
        summary: None,
    };
    (node, n.extra)
}

fn convert_edge(
    e: RawEdge,
    source: String,
    target: String,
    roots: &[String],
    system: Option<(&MemberRoots, Option<&str>)>,
) -> (Edge, Map<String, Value>) {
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
        source: NodeId::new(source),
        target: NodeId::new(target),
        relation: Relation::new(e.relation.unwrap_or_default()),
        confidence,
        // A score outside 0..=1 is not a score.
        score: e.confidence_score.filter(|s| (0.0..=1.0).contains(s)),
        file: non_empty(e.source_file)
            .map(|f| match system {
                Some((m, Some(r))) => in_member(&f, r, m),
                _ => normalize(&f, roots),
            })
            .filter(|f| !f.is_empty()),
        line: e.source_location.as_deref().and_then(parse_line),
        context: non_empty(e.context),
    };
    (edge, e.extra)
}
