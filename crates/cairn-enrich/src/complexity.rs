//! Complexity grades without an agent: [`Complexity`] from size, branching and
//! fan-in/out, and the roll-up of grades into files and areas.
//!
//! # Thresholds
//!
//! Each of three measures earns 0, 1 or 2 points; the sum picks the grade.
//!
//! | measure | 0 points | 1 point | 2 points |
//! |---|---|---|---|
//! | lines (`span`) | below [`LINES_MID`] (20) | below [`LINES_HIGH`] (60) | 60 or more |
//! | branches | below [`BRANCHES_MID`] (4) | below [`BRANCHES_HIGH`] (10) | 10 or more |
//! | fan-in + fan-out | below [`FAN_MID`] (6) | below [`FAN_HIGH`] (12) | 12 or more |
//!
//! 0 or 1 points is [`Complexity::Simple`], 2 or 3 is [`Complexity::Moderate`],
//! 4 or more is [`Complexity::Complex`].
//!
//! *Branches* are counted by tree-sitter for Rust (`if`, `match` arms, `for`,
//! `while`, `loop`, `&&`, `||`, `?`); for other languages, which have no
//! outline yet, by a keyword scan of the node's lines (`if`, `elif`, `for`,
//! `while`, `case`, `catch`, `except`, `and`, `or`, `&&`, `||`). Only functions,
//! methods and tests have branches; other kinds count 0.
//!
//! *Fan-in* and *fan-out* are the numbers of distinct other nodes with an edge
//! to, or from, the node. Containment edges (`contains`, `method`, `case_of`)
//! do not count.
//!
//! A file is graded from its members and an area from its files' members; see
//! [`aggregate`] and [`rolls_up`]. A node enrichment could not match (today
//! every Python and TypeScript node) has no real size and is graded by its
//! links alone; the keyword scan for branches takes effect once those
//! languages have outlines.
//!
//! The result depends only on the sources and the graph, never on edge or node
//! order.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use cairn_core::{Complexity, Edge, Node, NodeId, NodeKind};

use std::sync::Arc;

use rayon::prelude::*;

use crate::{ContentHash, Memo, Roots, SourceRoots};

/// Lines at which a node starts to earn a point.
pub const LINES_MID: u32 = 20;
/// Lines at which a node earns two points.
pub const LINES_HIGH: u32 = 60;
/// Branches at which a node starts to earn a point.
pub const BRANCHES_MID: u32 = 4;
/// Branches at which a node earns two points.
pub const BRANCHES_HIGH: u32 = 10;
/// Fan-in plus fan-out at which a node starts to earn a point.
pub const FAN_MID: u32 = 6;
/// Fan-in plus fan-out at which a node earns two points.
pub const FAN_HIGH: u32 = 12;

/// What a node is graded from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Metrics {
    /// Lines the node covers.
    pub lines: u32,
    /// Branch points in its body.
    pub branches: u32,
    /// Distinct nodes that point at it.
    pub fan_in: u32,
    /// Distinct nodes it points at.
    pub fan_out: u32,
}

/// The grade for some metrics; see the module docs for the thresholds.
pub fn grade(m: &Metrics) -> Complexity {
    let points = |v: u32, mid: u32, high: u32| u32::from(v >= mid) + u32::from(v >= high);
    let total = points(m.lines, LINES_MID, LINES_HIGH)
        + points(m.branches, BRANCHES_MID, BRANCHES_HIGH)
        + points(m.fan_in.saturating_add(m.fan_out), FAN_MID, FAN_HIGH);
    match total {
        0 | 1 => Complexity::Simple,
        2 | 3 => Complexity::Moderate,
        _ => Complexity::Complex,
    }
}

/// The grade of a whole made of parts. `None` when there are no parts.
///
/// Complex when at least a quarter of the parts are complex. Otherwise
/// moderate when any part is complex or at least half are moderate or worse.
/// Otherwise simple.
pub fn aggregate(parts: impl IntoIterator<Item = Complexity>) -> Option<Complexity> {
    let (mut total, mut complex, mut moderate) = (0usize, 0usize, 0usize);
    for p in parts {
        total += 1;
        match p {
            Complexity::Complex => complex += 1,
            Complexity::Moderate => moderate += 1,
            Complexity::Simple => {}
        }
    }
    if total == 0 {
        None
    } else if complex * 4 >= total {
        Some(Complexity::Complex)
    } else if complex > 0 || (complex + moderate) * 2 >= total {
        Some(Complexity::Moderate)
    } else {
        Some(Complexity::Simple)
    }
}

/// The edges that join separate nodes, by node: who points at a node and whom
/// it points at. Containment edges and self loops are left out.
#[derive(Debug, Default)]
pub struct Links {
    /// Distinct sources of edges into a node.
    pub incoming: HashMap<NodeId, BTreeSet<NodeId>>,
    /// Distinct targets of edges out of a node.
    pub outgoing: HashMap<NodeId, BTreeSet<NodeId>>,
}

impl Links {
    /// Collects the links of `edges`.
    pub fn new<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> Self {
        let mut links = Self::default();
        for e in edges {
            if e.relation.is_containment() || e.source == e.target {
                continue;
            }
            links
                .incoming
                .entry(e.target.clone())
                .or_default()
                .insert(e.source.clone());
            links
                .outgoing
                .entry(e.source.clone())
                .or_default()
                .insert(e.target.clone());
        }
        links
    }

    /// Distinct nodes that point at `id`.
    pub fn fan_in(&self, id: &NodeId) -> u32 {
        count(self.incoming.get(id))
    }

    /// Distinct nodes `id` points at.
    pub fn fan_out(&self, id: &NodeId) -> u32 {
        count(self.outgoing.get(id))
    }
}

fn count(set: Option<&BTreeSet<NodeId>>) -> u32 {
    set.map_or(0, |s| u32::try_from(s.len()).unwrap_or(u32::MAX))
}

/// Whether a node stands for a whole file: kind `file`, or, when enrichment
/// could not match it, a label as graphify gives a file node: the file's name
/// or a path suffix of it (see [`cairn_core::labels_file`]).
pub fn is_file_node(node: &Node) -> bool {
    node.kind == NodeKind::File
        || (node.kind == NodeKind::Unknown
            && node
                .file
                .as_deref()
                .is_some_and(|f| cairn_core::labels_file(&node.label, f)))
}

/// Whether a node's grade counts towards its file's and area's: not the file
/// itself, and not a module or impl block, whose lines repeat their members'.
pub fn rolls_up(node: &Node) -> bool {
    !is_file_node(node) && !matches!(node.kind, NodeKind::Module | NodeKind::Impl)
}

/// Grades every node that has a file. Run after [`crate::enrich`], which sets
/// the spans.
///
/// A file node gets the [`aggregate`] of the other nodes in its file. A node
/// with no grade source (external, no file, an unreadable file for a function)
/// is left as it is, except that a previous grade is cleared, so stale data
/// never survives. Never fails; a file that cannot be read counts 0 branches.
pub fn grade_nodes<'a>(
    roots: &SourceRoots,
    nodes: &mut [Node],
    edges: impl IntoIterator<Item = &'a Edge>,
) {
    grade_with(&Memo::default(), roots, nodes, edges);
}

/// [`grade_nodes`], with each file's branch points taken from `memo` when
/// its content was counted before. Files are read and counted in parallel.
pub(crate) fn grade_with<'a>(
    memo: &Memo<BranchKey, BranchLines>,
    roots: &SourceRoots,
    nodes: &mut [Node],
    edges: impl IntoIterator<Item = &'a Edge>,
) {
    let links = Links::new(edges);
    let root = Roots::new(roots);
    let mut by_file: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, n) in nodes.iter_mut().enumerate() {
        n.complexity = None;
        if n.kind != NodeKind::External
            && let Some(f) = &n.file
        {
            by_file.entry(f.clone()).or_default().push(i);
        }
    }

    // Only a file with a callable node needs its branches counted.
    let view: &[Node] = nodes;
    let counted: Vec<(Option<BranchKey>, Arc<BranchLines>)> = by_file
        .par_iter()
        .map(|(file, indices)| {
            let callable = indices.iter().any(|&i| is_callable(&view[i]));
            match callable.then(|| crate::read_inside(&root, file)) {
                Some(Ok(bytes)) => {
                    let is_rust = crate::lang::for_path(file).is_some_and(|l| l.name() == "rust");
                    let key = (is_rust, crate::file_hash(&bytes));
                    let (lines, _) = memo.get_or(key, || {
                        let source = String::from_utf8_lossy(&bytes);
                        if is_rust {
                            BranchLines::rust(&source)
                        } else {
                            BranchLines::keywords(&source)
                        }
                    });
                    (Some(key), lines)
                }
                _ => (None, Arc::new(BranchLines::none())),
            }
        })
        .collect();
    memo.keep_only(&counted.iter().filter_map(|(key, _)| *key).collect());

    for ((_, indices), (_, counter)) in by_file.iter().zip(&counted) {
        for &i in indices {
            let n = &nodes[i];
            if is_file_node(n) {
                continue;
            }
            let span = n.span;
            let m = Metrics {
                // A node enrichment could not match has only a start line, no
                // real size: it is graded by its links alone.
                lines: match span {
                    Some(s) if n.kind != NodeKind::Unknown => s.end.saturating_sub(s.start) + 1,
                    _ => 0,
                },
                branches: match span {
                    Some(s) if is_callable(n) => counter.count(s.start, s.end),
                    _ => 0,
                },
                fan_in: links.fan_in(&n.id),
                fan_out: links.fan_out(&n.id),
            };
            nodes[i].complexity = Some(grade(&m));
        }
        let members: Vec<Complexity> = indices
            .iter()
            .filter(|&&i| rolls_up(&nodes[i]))
            .filter_map(|&i| nodes[i].complexity)
            .collect();
        // A file with nothing graded in it (only `mod` lines, say) is simple.
        let file_grade = aggregate(members).or(Some(Complexity::Simple));
        for &i in indices {
            if is_file_node(&nodes[i]) {
                nodes[i].complexity = file_grade;
            }
        }
    }
}

/// Whether a node has branches: a function, method or test that is not the
/// file itself.
fn is_callable(n: &Node) -> bool {
    matches!(
        n.kind,
        NodeKind::Function | NodeKind::Method | NodeKind::Test
    ) && !is_file_node(n)
}

/// What a file's branch points are cached by: whether it is Rust (counted
/// by tree-sitter, not by keywords) and the hash of its bytes.
pub(crate) type BranchKey = (bool, ContentHash);

/// Branch points of one file, by line.
#[derive(Debug)]
pub(crate) struct BranchLines(
    /// Lines (1-based) of each branch point, sorted.
    Vec<u32>,
);

impl BranchLines {
    fn none() -> Self {
        Self(Vec::new())
    }

    fn count(&self, start: u32, end: u32) -> u32 {
        let lines = &self.0;
        let from = lines.partition_point(|&l| l < start);
        let to = lines.partition_point(|&l| l <= end);
        u32::try_from(to.saturating_sub(from)).unwrap_or(u32::MAX)
    }

    /// Branch points of Rust source, by tree-sitter.
    fn rust(source: &str) -> Self {
        let mut parser = tree_sitter::Parser::new();
        if parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .is_err()
        {
            return Self::none();
        }
        let Some(tree) = parser.parse(source, None) else {
            return Self::none();
        };
        let mut lines = Vec::new();
        let mut cursor = tree.walk();
        // Pre-order walk without recursion, so deep source cannot overflow the stack.
        'walk: loop {
            let node = cursor.node();
            if is_rust_branch(&node, source) {
                lines.push(u32::try_from(node.start_position().row + 1).unwrap_or(u32::MAX));
            }
            if cursor.goto_first_child() {
                continue;
            }
            loop {
                if cursor.goto_next_sibling() {
                    continue 'walk;
                }
                if !cursor.goto_parent() {
                    break 'walk;
                }
            }
        }
        lines.sort_unstable();
        Self(lines)
    }

    /// Branch keywords of any source, counted by a scan of identifier-like words.
    fn keywords(source: &str) -> Self {
        const WORDS: [&str; 9] = [
            "if", "elif", "for", "while", "case", "catch", "except", "and", "or",
        ];
        let mut lines = Vec::new();
        for (i, text) in source.lines().enumerate() {
            let line = u32::try_from(i + 1).unwrap_or(u32::MAX);
            let words = text
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|w| WORDS.contains(w))
                .count();
            let ops = text.matches("&&").count() + text.matches("||").count();
            for _ in 0..words + ops {
                lines.push(line);
            }
        }
        Self(lines)
    }
}

fn is_rust_branch(node: &tree_sitter::Node<'_>, source: &str) -> bool {
    match node.kind() {
        "if_expression" | "match_arm" | "for_expression" | "while_expression"
        | "loop_expression" | "try_expression" => true,
        "binary_expression" => node
            .child_by_field_name("operator")
            .and_then(|op| source.get(op.byte_range()))
            .is_some_and(|op| op == "&&" || op == "||"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(lines: u32, branches: u32, fan: u32) -> Metrics {
        Metrics {
            lines,
            branches,
            fan_in: fan,
            fan_out: 0,
        }
    }

    #[test]
    fn thresholds_pick_the_grade() {
        assert_eq!(grade(&m(1, 0, 0)), Complexity::Simple);
        assert_eq!(grade(&m(19, 3, 5)), Complexity::Simple);
        // One measure at its top threshold earns two points: moderate.
        assert_eq!(grade(&m(60, 0, 0)), Complexity::Moderate);
        assert_eq!(grade(&m(20, 4, 0)), Complexity::Moderate);
        assert_eq!(grade(&m(20, 4, 6)), Complexity::Moderate);
        assert_eq!(grade(&m(60, 10, 0)), Complexity::Complex);
        assert_eq!(grade(&m(20, 4, 12)), Complexity::Complex);
        assert_eq!(grade(&m(60, 4, 6)), Complexity::Complex);
    }

    #[test]
    fn aggregate_rolls_members_up() {
        use Complexity::*;
        assert_eq!(aggregate([]), None);
        assert_eq!(aggregate([Simple, Simple, Simple]), Some(Simple));
        assert_eq!(aggregate([Simple, Moderate, Simple]), Some(Simple));
        assert_eq!(aggregate([Moderate, Moderate, Simple]), Some(Moderate));
        assert_eq!(
            aggregate([Complex, Simple, Simple, Simple, Simple]),
            Some(Moderate)
        );
        assert_eq!(aggregate([Complex, Simple, Simple, Simple]), Some(Complex));
    }

    #[test]
    fn rust_branches_are_counted_by_line() {
        let src = "fn f(x: i32) -> i32 {\n    if x > 1 && x < 5 {\n        return 1;\n    }\n    match x {\n        1 => 1,\n        _ => 2,\n    }\n}\n";
        let c = BranchLines::rust(src);
        // if, &&, two match arms
        assert_eq!(c.count(1, 9), 4);
        assert_eq!(c.count(5, 8), 2);
        assert_eq!(c.count(10, 20), 0);
    }

    #[test]
    fn keyword_branches_ignore_substrings() {
        let c = BranchLines::keywords(
            "def f(x):\n    if x and y:\n        notify(x)\n    for i in z: pass\n",
        );
        assert_eq!(c.count(1, 4), 3);
    }
}
