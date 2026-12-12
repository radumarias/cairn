use std::collections::{HashMap, VecDeque};

use cairn_core::{NodeId, NodeKind};
use cairn_core::api::Trace;
use petgraph::Direction::{Incoming, Outgoing};
use petgraph::graph::{EdgeIndex, NodeIndex};
use petgraph::visit::EdgeRef;

use crate::load::Graph;

/// The shortest chain of edges from `from` to `to` (fewest hops; among equal
/// chains, the one found first in file order; between parallel edges, the
/// strongest). `directed` follows edges from
/// source to target only; otherwise they may also be walked backwards, and an
/// edge in the result can point against the direction of travel.
///
/// In a system the chain never passes through an external node: graphify
/// keeps one stub for a name (`fmt`, `super`) that every repository imports,
/// and two unrelated repositories would be two hops apart through it. The
/// stub may still be either end. With one repository it may pass through.
///
/// No connection gives empty `nodes` and `edges`; `from == to` gives that one
/// node. `None` when either node is unknown.
pub fn trace(g: &Graph, from: &NodeId, to: &NodeId, directed: bool) -> Option<Trace> {
    let s = g.index_of(from)?;
    let t = g.index_of(to)?;
    let pg = g.graph();
    // Only the nodes of a system have a repository.
    let system = g.nodes().any(|n| g.repo_of(&n.id).is_some());
    let mut prev: HashMap<NodeIndex, (NodeIndex, EdgeIndex)> = HashMap::new();
    let mut queue = VecDeque::from([s]);
    'search: while let Some(u) = queue.pop_front() {
        if u == t {
            break;
        }
        if system && u != s && pg[u].kind == NodeKind::External {
            continue;
        }
        let mut steps: Vec<(EdgeIndex, NodeIndex)> = pg
            .edges_directed(u, Outgoing)
            .map(|e| (e.id(), e.target()))
            .collect();
        if !directed {
            steps.extend(pg.edges_directed(u, Incoming).map(|e| (e.id(), e.source())));
        }
        // Among parallel edges to one neighbour keep the strongest (then the
        // earliest), so the trace does not flag a hop weaker than it is.
        steps.sort_by(|&(ea, va), &(eb, vb)| {
            let (a, b) = (&pg[ea], &pg[eb]);
            va.cmp(&vb)
                .then_with(|| b.confidence.cmp(&a.confidence))
                .then_with(|| b.score.unwrap_or(0.0).total_cmp(&a.score.unwrap_or(0.0)))
                .then_with(|| ea.cmp(&eb))
        });
        steps.dedup_by_key(|(_, v)| *v);
        steps.sort_by_key(|(e, _)| *e);
        for (e, v) in steps {
            if v != s && !prev.contains_key(&v) {
                prev.insert(v, (u, e));
                if v == t {
                    break 'search;
                }
                queue.push_back(v);
            }
        }
    }
    if s != t && !prev.contains_key(&t) {
        return Some(Trace {
            nodes: vec![],
            edges: vec![],
            weakest: None,
        });
    }
    let mut node_ix = vec![t];
    let mut edge_ix = vec![];
    let mut cur = t;
    while cur != s {
        let (p, e) = prev[&cur];
        edge_ix.push(e);
        node_ix.push(p);
        cur = p;
    }
    node_ix.reverse();
    edge_ix.reverse();
    let edges: Vec<_> = edge_ix.iter().map(|&e| pg[e].clone()).collect();
    // Weakest confidence, then lowest score (none counts 0), then earliest.
    let weakest = edges
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            a.confidence
                .cmp(&b.confidence)
                .then_with(|| a.score.unwrap_or(0.0).total_cmp(&b.score.unwrap_or(0.0)))
        })
        .map(|(i, _)| i as u32);
    Some(Trace {
        nodes: node_ix.iter().map(|&n| pg[n].clone()).collect(),
        edges,
        weakest,
    })
}
