//! What Cairn adds to a loaded graph: calls graphify missed, and imports
//! through the crate's own name resolved to the symbol they name.
//!
//! A loaded [`Graph`] is graphify's graph as written. These two steps change
//! it, so they are explicit: the server runs them before it builds a snapshot
//! (`cairn_server::Snapshot::build`); a test of the loader does not.

use std::collections::{HashMap, HashSet};

use cairn_core::{Confidence, Edge, Node, NodeKind, Relation};
use petgraph::Direction::{Incoming, Outgoing};
use petgraph::graph::{DiGraph, EdgeIndex, NodeIndex};
use petgraph::visit::EdgeRef;
use serde_json::{Map, Value};

use super::Graph;

/// The value of `_origin` in the extras of an edge Cairn added
/// ([`Graph::add_inferred_edges`]); graphify writes `ast` there.
pub const CAIRN_ORIGIN: &str = "cairn";

/// The extras key, on an import edge that [`Graph::resolve_crate_imports`]
/// moved, that names the external stub it pointed at before.
pub const RESOLVED_FROM: &str = "cairn_resolved_from";

/// The edge extras key in which graphify 0.9.128 records a Rust `use` path.
const USE_PATH: &str = "_rust_use_module_path";

/// What [`Graph::resolve_crate_imports`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportResolution {
    /// Import edges moved from an external stub to the in-repo node.
    pub edges: usize,
    /// External stubs removed because no edge was left on them.
    pub stubs_removed: usize,
}

impl Graph {
    /// Adds edges Cairn inferred, such as the calls from
    /// `cairn_enrich::calls::infer`, and returns how many were added.
    ///
    /// An edge is skipped when an endpoint is not a node of the graph, or when
    /// the graph already has an edge with the same source, target and relation.
    /// An added edge is never stated stronger than [`Confidence::Inferred`],
    /// and its extras hold `_origin: "cairn"` (see [`Graph::is_cairn_edge`]).
    pub fn add_inferred_edges(&mut self, edges: impl IntoIterator<Item = Edge>) -> usize {
        let mut added = 0;
        for mut edge in edges {
            let (Some(s), Some(t)) = (self.index_of(&edge.source), self.index_of(&edge.target))
            else {
                continue;
            };
            if self
                .graph
                .edges_connecting(s, t)
                .any(|e| e.weight().relation == edge.relation)
            {
                continue;
            }
            edge.confidence = edge.confidence.min(Confidence::Inferred);
            let i = self.graph.add_edge(s, t, edge);
            let mut extra = Map::new();
            extra.insert("_origin".into(), Value::String(CAIRN_ORIGIN.into()));
            self.edge_extra.insert(i, extra);
            added += 1;
        }
        added
    }

    /// Whether Cairn added this edge ([`Graph::add_inferred_edges`]) rather
    /// than graphify writing it.
    pub fn is_cairn_edge(&self, edge: EdgeIndex) -> bool {
        self.edge_extra(edge)
            .and_then(|x| x.get("_origin"))
            .and_then(Value::as_str)
            == Some(CAIRN_ORIGIN)
    }

    /// Points imports through the crate's own name at the in-repo node.
    ///
    /// graphify 0.9.128 resolves `use crate::app::handle_request` but not
    /// `use notes_fixture::app::handle_request`: the second points at an
    /// `external`, file-less stub named `handle_request`. An `imports_from`
    /// edge to an external node is resolved when the root of its recorded `use`
    /// path is the name of a Cargo package node in the graph (graphify's
    /// `type: "package"` node of a `Cargo.toml`, labelled with the package
    /// name; `-` reads as `_`).
    /// The rest of the path names a module file under the package's `src/`
    /// (`app` is `src/app.rs` or `src/app/mod.rs`, nothing is `src/lib.rs`)
    /// and the last segment a symbol in it, or itself a module file. When
    /// exactly one node fits, the edge is moved to it, keeps its confidence,
    /// and records the stub's id under [`RESOLVED_FROM`]. A stub with no edge
    /// left is removed.
    pub fn resolve_crate_imports(&mut self) -> ImportResolution {
        let packages = self.packages();
        if packages.is_empty() {
            return ImportResolution::default();
        }
        let mut by_file: HashMap<&str, Vec<NodeIndex>> = HashMap::new();
        for i in self.graph.node_indices() {
            let n = &self.graph[i];
            if !self.is_external(i)
                && let Some(f) = n.file.as_deref()
            {
                by_file.entry(f).or_default().push(i);
            }
        }
        let mut moves: HashMap<EdgeIndex, NodeIndex> = HashMap::new();
        for e in self.graph.edge_references() {
            if e.weight().relation.as_str() != Relation::IMPORTS_FROM
                || !self.is_external(e.target())
            {
                continue;
            }
            let Some(path) = self.edge_extra(e.id()).and_then(|x| x.get(USE_PATH)) else {
                continue;
            };
            let segments: Vec<&str> = path
                .get("segments")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let Some((&root, rest)) = segments.split_first() else {
                continue;
            };
            if path.get("root").and_then(Value::as_str) != Some(root) || rest.is_empty() {
                continue;
            }
            let Some(dir) = packages.get(root) else {
                continue;
            };
            if let Some(target) = self.resolve_path(dir, rest, &by_file) {
                moves.insert(e.id(), target);
            }
        }
        if moves.is_empty() {
            return ImportResolution::default();
        }
        let stubs: HashSet<NodeIndex> = moves
            .keys()
            .filter_map(|&e| self.graph.edge_endpoints(e).map(|(_, t)| t))
            .collect();
        let removed: HashSet<NodeIndex> = stubs
            .into_iter()
            .filter(|&s| {
                self.graph
                    .edges_directed(s, Incoming)
                    .chain(self.graph.edges_directed(s, Outgoing))
                    .all(|e| moves.contains_key(&e.id()))
            })
            .collect();
        let result = ImportResolution {
            edges: moves.len(),
            stubs_removed: removed.len(),
        };
        self.rebuild(&moves, &removed);
        result
    }

    fn is_external(&self, i: NodeIndex) -> bool {
        self.graph[i].kind == NodeKind::External
    }

    /// Package name (with `_` for `-`) to the package's directory, `""` or
    /// ending in `/`: from the nodes graphify writes for a Cargo package
    /// (`type: "package"`, file `Cargo.toml`, labelled with the name).
    fn packages(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for n in self.graph.node_weights() {
            let Some(file) = n.file.as_deref() else {
                continue;
            };
            let (dir, base) = file.rsplit_once('/').map_or(("", file), |(d, b)| (d, b));
            let is_package = self
                .node_extra(&n.id)
                .and_then(|x| x.get("type"))
                .and_then(Value::as_str)
                == Some("package");
            if base != "Cargo.toml" || !is_package || n.label.is_empty() {
                continue;
            }
            let dir = if dir.is_empty() {
                String::new()
            } else {
                format!("{dir}/")
            };
            out.insert(n.label.replace('-', "_"), dir);
        }
        out
    }

    /// The one node a crate-relative path names, if exactly one does.
    fn resolve_path(
        &self,
        dir: &str,
        rest: &[&str],
        by_file: &HashMap<&str, Vec<NodeIndex>>,
    ) -> Option<NodeIndex> {
        let (name, module) = rest.split_last()?;
        let module_files = |m: &[&str]| -> Vec<String> {
            if m.is_empty() {
                vec![format!("{dir}src/lib.rs")]
            } else {
                let p = m.join("/");
                vec![format!("{dir}src/{p}.rs"), format!("{dir}src/{p}/mod.rs")]
            }
        };
        let symbols: Vec<NodeIndex> = module_files(module)
            .iter()
            .flat_map(|f| by_file.get(f.as_str()).into_iter().flatten().copied())
            .filter(|&i| {
                let n = &self.graph[i];
                !is_file_node(n) && symbol_name(&n.label) == *name
            })
            .collect();
        if let [one] = symbols[..] {
            return Some(one);
        }
        if !symbols.is_empty() {
            // A generic type has two nodes, the type `NoteService` and its
            // impl block `NoteService<S>`; a free function may share its name
            // with a method. The node labelled exactly so wins.
            let exact: Vec<NodeIndex> = symbols
                .into_iter()
                .filter(|&i| {
                    let l = self.graph[i].label.as_str();
                    l == *name || l.strip_suffix("()") == Some(name)
                })
                .collect();
            return match exact[..] {
                [one] => Some(one),
                _ => None,
            };
        }
        // `use krate::app` names the module itself: its file node.
        let files: Vec<NodeIndex> = module_files(rest)
            .iter()
            .flat_map(|f| by_file.get(f.as_str()).into_iter().flatten().copied())
            .filter(|&i| is_file_node(&self.graph[i]))
            .collect();
        match files[..] {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Rebuilds the petgraph with `moves` applied (edge to its new target) and
    /// `removed` nodes left out, keeping node and edge order and extras.
    fn rebuild(&mut self, moves: &HashMap<EdgeIndex, NodeIndex>, removed: &HashSet<NodeIndex>) {
        let old = std::mem::take(&mut self.graph);
        let mut old_extra = std::mem::take(&mut self.edge_extra);
        let mut graph = DiGraph::with_capacity(old.node_count() - removed.len(), old.edge_count());
        let mut map: HashMap<NodeIndex, NodeIndex> = HashMap::with_capacity(old.node_count());
        let mut index = HashMap::with_capacity(old.node_count());
        for i in old.node_indices() {
            let n = &old[i];
            if removed.contains(&i) {
                self.node_extra.remove(&n.id);
                continue;
            }
            let j = graph.add_node(n.clone());
            map.insert(i, j);
            index.insert(n.id.clone(), j);
        }
        for e in old.edge_references() {
            let target = moves.get(&e.id()).copied().unwrap_or(e.target());
            let (Some(&s), Some(&t)) = (map.get(&e.source()), map.get(&target)) else {
                continue;
            };
            let mut edge = e.weight().clone();
            let mut extra = old_extra.remove(&e.id()).unwrap_or_default();
            if moves.contains_key(&e.id()) {
                extra.insert(
                    RESOLVED_FROM.into(),
                    Value::String(edge.target.as_str().to_owned()),
                );
                edge.target = old[target].id.clone();
            }
            let k = graph.add_edge(s, t, edge);
            if !extra.is_empty() {
                self.edge_extra.insert(k, extra);
            }
        }
        self.graph = graph;
        self.index = index;
    }
}

/// Whether the node stands for its file: graphify labels a file node with the
/// file's path or a suffix of it (see [`cairn_core::labels_file`]).
fn is_file_node(n: &Node) -> bool {
    n.file
        .as_deref()
        .is_some_and(|f| cairn_core::labels_file(&n.label, f))
}

/// A graphify label as a bare name: `.save()` and `save()` are `save`,
/// `NoteService<S>` is `NoteService`.
fn symbol_name(label: &str) -> &str {
    let l = label.trim();
    let l = l.strip_prefix('.').unwrap_or(l);
    let l = l.strip_suffix("()").unwrap_or(l);
    l.split('<').next().unwrap_or(l).trim()
}
