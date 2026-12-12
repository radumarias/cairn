//! Entry points: where execution starts.
//!
//! ```no_run
//! # use cairn_paths::entry::{Context, Detectors};
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("repo/graphify-out"))?;
//! for entry in Detectors::default().detect(&Context::new(&graph)) {
//!     println!("{} ({:?}): {}", entry.node, entry.kind, entry.why);
//! }
//! # Ok::<(), cairn_core::Error>(())
//! ```
//!
//! Entry points are found from the graph and, when there are any, the
//! enriched nodes, by a list of [`Detector`]s. The list is open: a detector
//! for HTTP routes, say, is one more [`Detector`] added with
//! [`Detectors::with`]. The default list holds, strongest first:
//!
//! | Kind | Detector | Finds |
//! | --- | --- | --- |
//! | [`EntryKind::Binary`] | [`BinaryTargets`] | the `main` of a binary target (`src/main.rs`, `src/bin/*.rs`, `main.go`), or the function a `__main__.py` imports and runs |
//! | [`EntryKind::Main`] | [`MainFunctions`] | any other function called `main` |
//! | [`EntryKind::LibraryApi`] | [`LibraryRoots`] | the public functions of a library root (`lib.rs`, `__init__.py`, `index.ts`) |
//! | [`EntryKind::Test`] | [`Tests`] | tests |
//!
//! A node found by several detectors is kept once, with its strongest kind.
//! Test code is never an entry point of another kind, and an external name
//! never is one at all. Code that only stands beside the program (fixtures
//! and test data, examples, benchmarks, build scripts; see
//! [`is_beside_the_program`]) gives no entry point, unless the repository has
//! nothing else.
//!
//! Every rule that reads a file's path reads it inside its repository
//! ([`Graph::file_in_repo`]): in a system, `cli/src/main.rs` is read as
//! `src/main.rs`, so a member named `fixtures` or `tests` is not taken for
//! fixtures or tests. The reasons still name the file as the graph does,
//! with its repository. [`Detectors::detect_in`] keeps one repository's
//! entry points.

mod detect;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;

use cairn_core::{Node, NodeId};
use cairn_graph::load::Graph;

use crate::generators::NodeLookup;

pub use detect::{
    BinaryTargets, LibraryRoots, MainFunctions, Tests, is_beside_the_program, main_rank,
};
pub(crate) use detect::{bare_name, is_test_node};

/// What kind of entry point a node is. Kinds are ordered from the one that
/// most surely means "execution starts here" to the one that least does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum EntryKind {
    /// The `main` of a binary target: what runs when the program is started.
    Binary,
    /// A function called `main` outside a binary target.
    Main,
    /// A public function of a library root: where a library's user calls in.
    LibraryApi,
    /// A test: it calls into the code the way a user would.
    Test,
}

impl EntryKind {
    /// The kind in a few words, for prose.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Binary => "the program's entry point",
            Self::Main => "a main function",
            Self::LibraryApi => "part of the library's public API",
            Self::Test => "a test",
        }
    }
}

/// A node where execution can start, and why it is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryPoint {
    /// The node.
    pub node: NodeId,
    /// What kind of entry point it is.
    pub kind: EntryKind,
    /// One line of plain text that says why the node is an entry point.
    pub why: String,
}

/// What a [`Detector`] reads: the graph and, when given, enriched nodes.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    graph: &'a Graph,
    lookup: Option<NodeLookup<'a>>,
}

impl fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Context")
            .field("nodes", &self.graph.nodes().count())
            .field("enriched", &self.lookup.is_some())
            .finish()
    }
}

impl<'a> Context<'a> {
    /// A context over the graph's own nodes.
    pub fn new(graph: &'a Graph) -> Self {
        Self {
            graph,
            lookup: None,
        }
    }

    /// Reads nodes through `lookup` first, for their enriched kinds,
    /// signatures and categories, and falls back to the graph's own node.
    pub fn with_nodes(mut self, lookup: NodeLookup<'a>) -> Self {
        self.lookup = Some(lookup);
        self
    }

    /// The graph.
    pub fn graph(&self) -> &'a Graph {
        self.graph
    }

    /// The node with this id: the enriched one when there is a lookup.
    pub fn node(&self, id: &NodeId) -> Option<&'a Node> {
        self.lookup
            .and_then(|f| f(id))
            .or_else(|| self.graph.node(id))
    }

    /// Every node of the graph, enriched when there is a lookup, in the
    /// order of their ids.
    pub fn nodes(&self) -> Vec<&'a Node> {
        let mut out: Vec<&'a Node> = self
            .graph
            .nodes()
            .filter_map(|n| self.node(&n.id))
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }
}

/// Finds entry points of one kind.
pub trait Detector: Send + Sync {
    /// A short name for the detector, for logs and tests.
    fn name(&self) -> &'static str;

    /// The entry points this detector finds, in any order.
    fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint>;
}

/// A list of [`Detector`]s run together.
pub struct Detectors {
    list: Vec<Box<dyn Detector>>,
}

impl fmt::Debug for Detectors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.list.iter().map(|d| d.name()))
            .finish()
    }
}

impl Default for Detectors {
    /// Binary targets, main functions, library roots and tests.
    fn default() -> Self {
        Self::empty()
            .with(BinaryTargets)
            .with(MainFunctions)
            .with(LibraryRoots)
            .with(Tests)
    }
}

impl Detectors {
    /// A list with no detector, which finds nothing.
    pub fn empty() -> Self {
        Self { list: Vec::new() }
    }

    /// The list with `detector` added at its end.
    pub fn with(mut self, detector: impl Detector + 'static) -> Self {
        self.list.push(Box::new(detector));
        self
    }

    /// The names of the detectors, in the order they run.
    pub fn names(&self) -> Vec<&'static str> {
        self.list.iter().map(|d| d.name()).collect()
    }

    /// Every entry point the detectors find, once each: strongest kind
    /// first, then, for a `main`, the surest file by [`main_rank`] (a
    /// package's `src/main.rs` before a `src/bin/` helper), then by node id. A node
    /// found more than once keeps its strongest kind and that finding's
    /// reason; a node that is not in the graph is dropped, and so is one in a
    /// file [beside the program](is_beside_the_program) when any entry point
    /// is not. The files are read as paths inside their repository
    /// ([`Graph::file_in_repo`]).
    pub fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint> {
        self.detect_in(cx, None)
    }

    /// The entry points of one repository of a system, named as
    /// [`Graph::repo_of`] names it, as [`Detectors::detect`] finds them
    /// when only that repository's nodes count: whether its files beside the
    /// program are dropped depends on its own other entry points. `None`
    /// is every entry point, as [`Detectors::detect`].
    pub fn detect_in(&self, cx: &Context<'_>, repo: Option<&str>) -> Vec<EntryPoint> {
        let mut best: BTreeMap<NodeId, EntryPoint> = BTreeMap::new();
        for found in self.list.iter().flat_map(|d| d.detect(cx)) {
            if cx.graph.node(&found.node).is_none()
                || repo.is_some_and(|r| cx.graph.repo_of(&found.node) != Some(r))
            {
                continue;
            }
            match best.get(&found.node) {
                Some(have) if (have.kind, &have.why) <= (found.kind, &found.why) => {}
                _ => {
                    best.insert(found.node.clone(), found);
                }
            }
        }
        let (beside, program): (Vec<EntryPoint>, Vec<EntryPoint>) =
            best.into_values().partition(|e| {
                cx.graph
                    .file_in_repo(&e.node)
                    .is_some_and(is_beside_the_program)
            });
        let mut out = if program.is_empty() { beside } else { program };
        // Only a `main` is ranked by its file; other kinds keep the id order.
        let rank = |e: &EntryPoint| match e.kind {
            EntryKind::Binary | EntryKind::Main => {
                cx.graph.file_in_repo(&e.node).map_or(u8::MAX, main_rank)
            }
            _ => 0,
        };
        out.sort_by(|a, b| {
            (a.kind, rank(a))
                .cmp(&(b.kind, rank(b)))
                .then_with(|| a.node.cmp(&b.node))
        });
        out
    }
}
