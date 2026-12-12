use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use cairn_core::api::{Direction, Subgraph};
use cairn_core::{Edge, Node, NodeId, NodeKind, Relation};
use petgraph::Direction::{Incoming, Outgoing};
use petgraph::graph::NodeIndex;
use petgraph::visit::EdgeRef;

use crate::load::Graph;

/// The edges that touch `id` (seen from it, by `direction`, optionally only
/// those with `relation`) and the nodes they name. `id` is always the first
/// node. Edges keep file order. `None` when `id` is not in the graph.
pub fn neighbours(
    g: &Graph,
    id: &NodeId,
    direction: Direction,
    relation: Option<&Relation>,
) -> Option<Subgraph> {
    let start = g.index_of(id)?;
    let pg = g.graph();
    let mut picked = BTreeSet::new(); // edge indices, sorted = file order
    for (dir, wanted) in [
        (Outgoing, direction != Direction::In),
        (Incoming, direction != Direction::Out),
    ] {
        if !wanted {
            continue;
        }
        for e in pg.edges_directed(start, dir) {
            if relation.is_none_or(|r| *r == e.weight().relation) {
                picked.insert(e.id());
            }
        }
    }
    let mut seen = HashSet::from([start]);
    let mut nodes = vec![pg[start].clone()];
    let mut edges = Vec::with_capacity(picked.len());
    for e in picked {
        let (s, t) = pg.edge_endpoints(e)?;
        for n in [s, t] {
            if seen.insert(n) {
                nodes.push(pg[n].clone());
            }
        }
        edges.push(pg[e].clone());
    }
    Some(Subgraph { nodes, edges })
}

fn related<'g>(g: &'g Graph, id: &NodeId, dir: petgraph::Direction, rel: &str) -> Vec<&'g Node> {
    let Some(start) = g.index_of(id) else {
        return Vec::new();
    };
    let pg = g.graph();
    let mut seen = HashSet::new();
    let mut edges: Vec<_> = pg
        .edges_directed(start, dir)
        .filter(|e| e.weight().relation.as_str() == rel)
        .collect();
    edges.sort_by_key(|e| e.id());
    edges
        .into_iter()
        .map(|e| {
            if dir == Incoming {
                e.source()
            } else {
                e.target()
            }
        })
        .filter(|n| *n != start && seen.insert(*n))
        .map(|n| &pg[n])
        .collect()
}

/// The nodes with a `calls` edge to `id`, once each, in file order.
/// Empty when `id` is unknown.
pub fn callers<'g>(g: &'g Graph, id: &NodeId) -> Vec<&'g Node> {
    related(g, id, Incoming, Relation::CALLS)
}

/// The nodes `id` has a `calls` edge to, once each, in file order.
/// Empty when `id` is unknown.
pub fn callees<'g>(g: &'g Graph, id: &NodeId) -> Vec<&'g Node> {
    related(g, id, Outgoing, Relation::CALLS)
}

/// Whether `n` is a test. The file rule reads the path inside the node's
/// repository ([`Graph::file_in_repo`]), so in a system a member called
/// `tests` does not make every function in it a test.
fn is_test(g: &Graph, n: &Node) -> bool {
    match n.kind {
        NodeKind::Test => return true,
        // Enrichment cannot tell a test function from another, so judge by
        // name and file; any other kind is not a test.
        NodeKind::Unknown | NodeKind::Function | NodeKind::Method => {}
        _ => return false,
    }
    let name = n.label.trim_start_matches('.').trim_end_matches("()");
    let name = name.rsplit("::").next().unwrap_or(name);
    let test_named = name.starts_with("test_")
        || name.eq_ignore_ascii_case("test")
        || name
            .strip_prefix("test")
            .or_else(|| name.strip_prefix("Test"))
            .and_then(|r| r.chars().next())
            .is_some_and(char::is_uppercase);
    let in_test_file = g.file_in_repo(&n.id).is_some_and(|f| {
        let f = f.to_ascii_lowercase();
        let base = f.rsplit('/').next().unwrap_or(&f);
        f.split('/')
            .any(|s| matches!(s, "tests" | "test" | "__tests__"))
            || matches!(base, "tests.rs" | "tests.py" | "conftest.py")
            || base.starts_with("test_")
            || base.contains("_test.")
            || base.contains(".test.")
            || base.contains(".spec.")
    });
    test_named || in_test_file
}

/// The tests that call or reference `id`: nodes with a `calls` or
/// `references` edge to it that are tests (kind `test`, a `test…` label, or
/// defined in a test file). Once each, in file order.
pub fn tests_for<'g>(g: &'g Graph, id: &NodeId) -> Vec<&'g Node> {
    let Some(start) = g.index_of(id) else {
        return Vec::new();
    };
    let pg = g.graph();
    let mut edges: Vec<_> = pg
        .edges_directed(start, Incoming)
        .filter(|e| {
            matches!(
                e.weight().relation.as_str(),
                Relation::CALLS | Relation::REFERENCES
            )
        })
        .collect();
    edges.sort_by_key(|e| e.id());
    let mut seen = HashSet::new();
    edges
        .into_iter()
        .map(|e| e.source())
        .filter(|n| *n != start && seen.insert(*n) && is_test(g, &pg[*n]))
        .map(|n| &pg[n])
        .collect()
}

/// The nodes defined in `file` (repo-relative, `/` separated, as in
/// [`Node::file`]; not normalised here), by start line;
/// nodes with no line come last. Empty for an unknown file.
pub fn outline<'g>(g: &'g Graph, file: &str) -> Vec<&'g Node> {
    let mut v: Vec<&Node> = g
        .nodes()
        .filter(|n| n.file.as_deref() == Some(file))
        .collect();
    v.sort_by(|a, b| {
        let key = |n: &Node| n.span.map_or(u32::MAX, |s| s.start);
        key(a).cmp(&key(b)).then_with(|| a.label.cmp(&b.label))
    });
    v
}

/// A node reached by [`affected`].
#[derive(Debug, Clone, PartialEq)]
pub struct Affected<'g> {
    /// The node that depends on the one asked about.
    pub node: &'g Node,
    /// The fewest edges between it and the one asked about, at least 1.
    pub distance: u32,
    /// The edge by which the traversal first reached it, the one nearer
    /// the start.
    pub via: &'g Edge,
}

/// What is affected by a change to `id`: the nodes that reach it by following
/// edges backwards (callers, importers, ...), nearest first (within one
/// distance, in the order the traversal found them). With no `relations`
/// filter, structural edges such as `contains` count too; pass the relations
/// you mean (for example `calls`).
/// `max_depth` limits the distance (`None` is no limit); `relations`
/// keeps only edges with one of these relations (empty is all). The start
/// node is not in the result, also on a cycle. `None` when `id` is unknown.
pub fn affected<'g>(
    g: &'g Graph,
    id: &NodeId,
    max_depth: Option<u32>,
    relations: &[Relation],
) -> Option<Vec<Affected<'g>>> {
    let start = g.index_of(id)?;
    let pg = g.graph();
    let mut dist: HashMap<NodeIndex, u32> = HashMap::from([(start, 0)]);
    let mut queue = VecDeque::from([start]);
    let mut out = Vec::new();
    while let Some(u) = queue.pop_front() {
        let d = dist[&u];
        if max_depth.is_some_and(|m| d >= m) {
            continue;
        }
        let mut incoming: Vec<_> = pg.edges_directed(u, Incoming).collect();
        incoming.sort_by_key(|e| e.id());
        for e in incoming {
            if !relations.is_empty() && !relations.contains(&e.weight().relation) {
                continue;
            }
            let n = e.source();
            if dist.contains_key(&n) {
                continue;
            }
            dist.insert(n, d + 1);
            queue.push_back(n);
            out.push(Affected {
                node: &pg[n],
                distance: d + 1,
                via: e.weight(),
            });
        }
    }
    Some(out)
}

#[cfg(test)]
mod system_tests {
    use std::path::Path;

    use super::*;
    use crate::load::{SystemMember, load_system_graph};

    /// The system-notes graph with the member `core` declared as `name`.
    fn system_notes(name: &str) -> Graph {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/graphs/system-notes/0.9.128");
        let mut merged: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("merged-graph.json")).unwrap()).unwrap();
        for n in merged["nodes"].as_array_mut().unwrap() {
            if n["repo"] == "core" {
                n["repo"] = name.into();
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("merged-graph.json");
        std::fs::write(&path, serde_json::to_vec(&merged).unwrap()).unwrap();
        let members = [
            SystemMember {
                name: name.into(),
                out_dir: dir.join("core"),
            },
            SystemMember {
                name: "cli".into(),
                out_dir: dir.join("cli"),
            },
        ];
        load_system_graph(&path, &members).unwrap()
    }

    #[test]
    fn a_member_called_tests_does_not_make_its_functions_tests() {
        let g = system_notes("tests");
        let check = NodeId::new("core::src_validate_check_title");
        assert_eq!(
            g.node(&check).unwrap().file.as_deref(),
            Some("tests/src/validate.rs")
        );
        // `create_note` (in `tests/src/lib.rs`) calls `check_title`; it is not a test.
        assert!(tests_for(&g, &check).is_empty());
        // The same graph with the member called `core` gives the same answers.
        let g = system_notes("core");
        assert!(tests_for(&g, &check).is_empty());
    }
}
