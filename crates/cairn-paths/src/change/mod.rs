//! Change prep: what a change touches, what depends on it, which tests cover
//! it, and what to read first.
//!
//! ```no_run
//! # use cairn_paths::change::{prepare, ChangeInput, Options};
//! # fn demo(graph: &cairn_graph::load::Graph, order: &cairn_paths::order::LearningOrder, nodes: &[cairn_core::Node],
//! #         id: cairn_core::NodeId) {
//! let prep = prepare(graph, order, nodes, &ChangeInput::Symbol(id), &Options::default());
//! for d in &prep.dependents { println!("{} at distance {}", d.node, d.distance); }
//! # }
//! ```
//!
//! The input is a symbol, or the hunks of a `git diff` against a base
//! (`ChangeInput::from_git`) mapped to nodes by file and line. The blast
//! radius is a reverse traversal over dependency edges (`calls`,
//! `imports_from`, `references`, `implements`, `inherits`), nearest first.
//! Tests come from `cairn_graph::query::tests_for` on every changed or
//! affected node. The reading list is the changed files and what they depend
//! on, in the file-level learning order. No agent is involved.

mod diff;

use std::collections::{HashMap, HashSet};

use cairn_core::{HierarchyId, Node, NodeId, NodeKind, Relation};
use cairn_graph::load::Graph;
use cairn_graph::query::{affected, tests_for};

pub use cairn_graph::git::{Hunks, parse_patch};
pub use diff::ChangeError;

use crate::order::{Granularity, LearningOrder};

/// What changes.
#[derive(Debug, Clone)]
pub enum ChangeInput {
    /// One symbol, or a file (which stands for every node in it). An unknown
    /// id maps to no node: check it first when that matters.
    Symbol(NodeId),
    /// Edited line ranges by file.
    Diff(Hunks),
}

impl ChangeInput {
    /// The changes in the git work tree at `repo` since `base` (for example
    /// `main`), committed or not.
    pub fn from_git(repo: &std::path::Path, base: &str) -> Result<Self, ChangeError> {
        diff::git_hunks(repo, base).map(Self::Diff)
    }

    /// The nodes the input touches: the symbol itself, or each node whose file
    /// and span meet an edited range (a file node when its file changed), by
    /// file and line. `nodes` must be enriched (`cairn_enrich::enrich`): the
    /// graph alone gives a symbol one line, not its span.
    pub fn nodes(&self, nodes: &[Node]) -> Vec<NodeId> {
        match self {
            Self::Symbol(id) => match nodes.iter().find(|n| n.id == *id) {
                None => Vec::new(),
                // A file stands for everything in it: its callers and
                // importers point at the symbols inside.
                Some(f) if f.kind == NodeKind::File && f.file.is_some() => {
                    let mut v: Vec<&Node> = nodes.iter().filter(|n| n.file == f.file).collect();
                    v.sort_by_key(|n| (n.span.map_or(0, |s| s.start), &n.id));
                    v.into_iter().map(|n| n.id.clone()).collect()
                }
                Some(n) => vec![n.id.clone()],
            },
            Self::Diff(hunks) => diff::nodes_in(nodes, hunks),
        }
    }
}

/// Tuning of [`prepare`].
#[derive(Debug, Clone)]
pub struct Options {
    /// How far the blast radius reaches; `None` is no limit.
    pub max_depth: Option<u32>,
    /// How many steps of dependencies the reading list follows from each
    /// changed file.
    pub reading_depth: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_depth: None,
            reading_depth: 2,
        }
    }
}

/// A node the change reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependent {
    /// The affected node.
    pub node: NodeId,
    /// Edges from the nearest changed node.
    pub distance: u32,
    /// The changed node it was reached from.
    pub via: NodeId,
}

/// A test that covers part of the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoveringTest {
    /// The test node.
    pub test: NodeId,
    /// The changed or affected node it calls or references (for an in-file test
    /// found only as a dependent, the changed node it was reached from).
    pub covers: NodeId,
}

/// Why a file is in the reading list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The change is in it.
    Changed,
    /// The changed code depends on it.
    Dependency,
}

/// One file to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingItem {
    /// The unit of the learning order.
    pub unit: HierarchyId,
    /// The repo-relative file, when known.
    pub file: Option<String>,
    /// Why it is listed.
    pub role: Role,
    /// The changed nodes it holds (empty for a dependency).
    pub changed: Vec<NodeId>,
}

/// The result of [`prepare`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangePrep {
    /// The nodes the input maps to.
    pub changed: Vec<NodeId>,
    /// The blast radius, nearest first.
    pub dependents: Vec<Dependent>,
    /// The tests that cover the changed and affected nodes.
    pub tests: Vec<CoveringTest>,
    /// What to read, in learning order (dependencies first).
    pub reading_list: Vec<ReadingItem>,
}

const BLAST_RELATIONS: [&str; 5] = [
    Relation::CALLS,
    Relation::IMPORTS_FROM,
    Relation::REFERENCES,
    Relation::IMPLEMENTS,
    Relation::INHERITS,
];

/// Prepares a change. `nodes` are the graph's nodes after enrichment (see
/// [`ChangeInput::nodes`]). `order` must be a [`Granularity::File`] order of the
/// same graph; with a symbol order the reading list is empty.
pub fn prepare(
    graph: &Graph,
    order: &LearningOrder,
    nodes: &[Node],
    input: &ChangeInput,
    options: &Options,
) -> ChangePrep {
    let changed = input.nodes(nodes);
    let changed_set: HashSet<&NodeId> = changed.iter().collect();
    let relations: Vec<Relation> = BLAST_RELATIONS.iter().map(|r| Relation::new(*r)).collect();

    // Blast radius: the nearest distance over all changed nodes.
    let mut best: HashMap<NodeId, Dependent> = HashMap::new();
    for id in &changed {
        for a in affected(graph, id, options.max_depth, &relations).unwrap_or_default() {
            if changed_set.contains(&a.node.id) {
                continue;
            }
            let better = best.get(&a.node.id).is_none_or(|d| a.distance < d.distance);
            if better {
                best.insert(
                    a.node.id.clone(),
                    Dependent {
                        node: a.node.id.clone(),
                        distance: a.distance,
                        via: id.clone(),
                    },
                );
            }
        }
    }

    // Tests of everything that may break; a test that is itself affected is
    // listed as a test, not as a dependent.
    let mut tests: Vec<CoveringTest> = Vec::new();
    let mut seen_tests: HashSet<NodeId> = HashSet::new();
    let mut targets: Vec<&NodeId> = changed.iter().collect();
    let mut dependents: Vec<&Dependent> = best.values().collect();
    dependents.sort_by(|a, b| (a.distance, &a.node).cmp(&(b.distance, &b.node)));
    targets.extend(dependents.iter().map(|d| &d.node));
    for id in targets {
        for t in tests_for(graph, id) {
            if !changed_set.contains(&t.id) && seen_tests.insert(t.id.clone()) {
                tests.push(CoveringTest {
                    test: t.id.clone(),
                    covers: id.clone(),
                });
            }
        }
    }
    // Tests only the enriched kind knows (such as `#[test]` in a source file)
    // are tests too.
    let is_test: HashSet<&NodeId> = nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Test)
        .map(|n| &n.id)
        .collect();
    let mut kept: Vec<Dependent> = Vec::new();
    for d in dependents {
        if seen_tests.contains(&d.node) {
            continue;
        }
        if is_test.contains(&d.node) {
            seen_tests.insert(d.node.clone());
            tests.push(CoveringTest {
                test: d.node.clone(),
                covers: d.via.clone(),
            });
        } else {
            kept.push(d.clone());
        }
    }
    let dependents = kept;

    let reading_list = reading_list(nodes, order, &changed, options.reading_depth);
    ChangePrep {
        changed,
        dependents,
        tests,
        reading_list,
    }
}

fn reading_list(
    nodes: &[Node],
    order: &LearningOrder,
    changed: &[NodeId],
    depth: u32,
) -> Vec<ReadingItem> {
    if order.granularity() != Granularity::File {
        return Vec::new();
    }
    let o = order.order();
    let mut changed_in: HashMap<&HierarchyId, Vec<NodeId>> = HashMap::new();
    for id in changed {
        if let Some(u) = order.unit_of(id) {
            changed_in.entry(u).or_default().push(id.clone());
        }
    }
    // Changed units, then their dependencies breadth-first to `depth`.
    let mut role: HashMap<&HierarchyId, Role> =
        changed_in.keys().map(|u| (*u, Role::Changed)).collect();
    let mut frontier: Vec<&HierarchyId> = role.keys().copied().collect();
    for _ in 0..depth {
        let mut next = Vec::new();
        for u in frontier {
            for d in o.depends_on(u) {
                if !role.contains_key(d) {
                    role.insert(d, Role::Dependency);
                    next.push(d);
                }
            }
        }
        frontier = next;
    }
    let mut file_of: HashMap<&HierarchyId, &str> = HashMap::new();
    for n in nodes {
        if let (Some(u), Some(f)) = (order.unit_of(&n.id), n.file.as_deref())
            && role.contains_key(u)
            && (n.kind == NodeKind::File || !file_of.contains_key(u))
        {
            file_of.insert(u, f);
        }
    }
    let mut items: Vec<(usize, ReadingItem)> = role
        .into_iter()
        .filter_map(|(u, role)| {
            let pos = o.position(u)?;
            let mut ch = changed_in.get(u).cloned().unwrap_or_default();
            ch.sort();
            Some((
                pos,
                ReadingItem {
                    unit: u.clone(),
                    file: file_of.get(u).map(|f| (*f).to_owned()),
                    role,
                    changed: ch,
                },
            ))
        })
        .collect();
    items.sort_by_key(|(p, _)| *p);
    items.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests;
