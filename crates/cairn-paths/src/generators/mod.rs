//! Path generators: learning paths built from the graph with no model.
//!
//! ```no_run
//! # use cairn_paths::{areas::Areas, generators::Curriculum, hierarchy::Hierarchy};
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("repo/graphify-out"))?;
//! let tree = Hierarchy::build(&graph, Some(std::path::Path::new("repo")));
//! let areas = Areas::build(&graph, &tree);
//! let curriculum = Curriculum::new(&graph, &tree, &areas);
//! for generated in curriculum.paths() {
//!     println!("{}: {} steps", generated.path.title, generated.path.steps.len());
//! }
//! # Ok::<(), cairn_core::Error>(())
//! ```
//!
//! Every generator but Follow a request reads in [learning
//! order](crate::order): a step never comes before a step it depends on,
//! unless the two are in one cycle. Follow a request reads in call order
//! instead, caller first, as execution goes. Ids are built from what a step
//! is about, not from its position, so progress on a step survives a
//! regenerated path: a path id is `orientation`, `core-abstractions`,
//! `follow-request` or `area-deep-dive/<area id>`. A step id is
//! `orientation/<area id>`, `core-abstractions/<node id>`,
//! `follow-request/<node id>`, or `area-deep-dive/<file item id>` (the file
//! alone, not its area, so progress survives the areas being re-cut).
//!
//! | Generator | Module | State |
//! | --- | --- | --- |
//! | Orientation | `orientation` | here |
//! | Core abstractions | `core_abstractions` | here |
//! | Area deep dive | `deep_dive` | here |
//! | Follow a request | [`follow_request`] | here |
//! | Task | `crate::change` | T35, not implemented yet |

mod core_abstractions;
mod deep_dive;
pub mod follow_request;
mod orientation;
mod step;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;

use cairn_core::{AreaId, HierarchyId, Node, NodeId, Path, PathKind};
use cairn_graph::load::Graph;

use crate::areas::Areas;
use crate::hierarchy::Hierarchy;
use crate::order::{Granularity, LearningOrder, Order, area_order};

pub use core_abstractions::MAX_CORE_STEPS;
pub(crate) use core_abstractions::unit_source;
pub use deep_dive::MAX_DEEP_DIVE_STEPS;
pub use orientation::ORIENTATION_MINUTES;
pub use step::{MAX_STEP_MINUTES, minutes_for_lines};

/// A generator Cairn knows of, and whether it is built yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeneratorInfo {
    /// The kind of path the generator makes.
    pub kind: PathKind,
    /// Whether [`Curriculum::paths`] makes this kind of path yet.
    pub implemented: bool,
}

/// Every generator, in the order their paths are suggested.
pub const GENERATORS: [GeneratorInfo; 5] = [
    GeneratorInfo {
        kind: PathKind::Orientation,
        implemented: true,
    },
    GeneratorInfo {
        kind: PathKind::CoreAbstractions,
        implemented: true,
    },
    GeneratorInfo {
        kind: PathKind::FollowRequest,
        implemented: true,
    },
    GeneratorInfo {
        kind: PathKind::AreaDeepDive,
        implemented: true,
    },
    GeneratorInfo {
        kind: PathKind::Task,
        implemented: false,
    },
];

/// The id of the Orientation path.
pub const ORIENTATION_ID: &str = "orientation";

/// The id of the Core abstractions path.
pub const CORE_ABSTRACTIONS_ID: &str = "core-abstractions";

/// The id of the Area deep dive path for an area.
pub fn area_deep_dive_id(area: &AreaId) -> String {
    format!("area-deep-dive/{area}")
}

/// The id of the Area deep dive step for a file item. It names the file
/// alone, as a file lies in exactly one area, so the id survives the areas
/// being re-cut.
pub fn deep_dive_step_id(file: &HierarchyId) -> String {
    format!("area-deep-dive/{file}")
}

/// A generated path and, for each step, one line that says why the step is
/// in the path and why it stands where it does.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedPath {
    /// The path.
    pub path: Path,
    /// One line per step, in the order of `path.steps`. Plain text.
    pub why: Vec<String>,
}

/// Looks up the enriched version of a node.
pub type NodeLookup<'a> = &'a (dyn Fn(&NodeId) -> Option<&'a Node> + Sync);

/// Everything the generators read, with the learning orders computed once.
pub struct Curriculum<'a> {
    graph: &'a Graph,
    tree: &'a Hierarchy,
    areas: &'a Areas,
    lookup: Option<NodeLookup<'a>>,
    file_lines: HashMap<String, u32>,
    symbols: LearningOrder,
    files: LearningOrder,
    area_order: Order<AreaId>,
}

impl fmt::Debug for Curriculum<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Curriculum")
            .field("symbols", &self.symbols.order().len())
            .field("areas", &self.area_order.len())
            .field("enriched", &self.lookup.is_some())
            .field("files_counted", &self.file_lines.len())
            .finish_non_exhaustive()
    }
}

impl<'a> Curriculum<'a> {
    /// Computes the learning orders of `graph` over its hierarchy and areas.
    pub fn new(graph: &'a Graph, tree: &'a Hierarchy, areas: &'a Areas) -> Self {
        let mut c = Self {
            graph,
            tree,
            areas,
            lookup: None,
            file_lines: HashMap::new(),
            symbols: LearningOrder::build_within(graph, tree, Granularity::Symbol, |_| false),
            files: LearningOrder::build(graph, tree, Granularity::File),
            area_order: area_order(graph, areas),
        };
        c.symbols = c.production_symbols();
        c
    }

    /// The order of the top-level symbols outside test code. Tests depend on
    /// much of the code they test, so counting them would make whatever the
    /// tests call most look like a hub.
    fn production_symbols(&self) -> LearningOrder {
        LearningOrder::build_within(self.graph, self.tree, Granularity::Symbol, |item| {
            item.node
                .as_ref()
                .and_then(|n| self.node(n))
                .is_some_and(|n| !step::is_test(n))
        })
    }

    /// Reads nodes through `lookup` first, for their enriched spans, kinds and
    /// categories, and falls back to the graph's own node. The order still
    /// comes from the graph's edges only; enriched kinds and categories only
    /// tell more test code apart.
    pub fn with_nodes(mut self, lookup: NodeLookup<'a>) -> Self {
        self.lookup = Some(lookup);
        // Enrichment can tell more test code apart.
        self.symbols = self.production_symbols();
        self
    }

    /// Counts the lines of each file the graph names under `roots`, so a
    /// step that shows a whole file shows all of it. Without this, a file ends
    /// where its last node's span ends, which before enrichment is the line
    /// that node starts on. A file is read under the root of its own
    /// repository (`core/src/lib.rs` under the root of the member `core`), and
    /// only plain relative paths that stay inside that root are read.
    pub fn with_repo(mut self, roots: &cairn_graph::load::SourceRoots) -> Self {
        let files: std::collections::BTreeSet<&str> = self
            .graph
            .nodes()
            .filter_map(|n| n.file.as_deref())
            .collect();
        let roots = step::CanonicalRoots::new(roots);
        self.file_lines = files
            .into_iter()
            .filter_map(|f| {
                let (root, rest) = roots.locate(f)?;
                Some((f.to_owned(), step::count_lines(root, rest)?))
            })
            .collect();
        self
    }

    /// Every path Cairn can generate today, in the order they are suggested:
    /// Orientation, Core abstractions, Follow a request, then an Area deep
    /// dive per area in Orientation's order. A path with no step is left out.
    pub fn paths(&self) -> Vec<GeneratedPath> {
        let mut out = vec![self.orientation(), self.core_abstractions()];
        out.extend(self.follow_request().map(|f| f.path));
        out.extend(
            self.area_order
                .entries()
                .iter()
                .filter_map(|e| self.area_deep_dive(&e.id)),
        );
        out.retain(|g| !g.path.steps.is_empty());
        out
    }

    /// The Orientation path: one step per area, in dependency order, sized
    /// for [`ORIENTATION_MINUTES`].
    pub fn orientation(&self) -> GeneratedPath {
        orientation::generate(self)
    }

    /// The Core abstractions path: the most depended-on symbols, at most
    /// [`MAX_CORE_STEPS`], in dependency order.
    pub fn core_abstractions(&self) -> GeneratedPath {
        core_abstractions::generate(self)
    }

    /// The Area deep dive path for one area: its files in the order of the
    /// dependencies between them, at most [`MAX_DEEP_DIVE_STEPS`] (the most
    /// connected ones) when the area is bigger. `None` for an unknown area.
    pub fn area_deep_dive(&self, area: &AreaId) -> Option<GeneratedPath> {
        deep_dive::generate(self, area)
    }

    /// The learning order of the top-level symbols outside test code.
    pub fn symbol_order(&self) -> &LearningOrder {
        &self.symbols
    }

    /// The learning order of every file, tests included.
    pub fn file_order(&self) -> &LearningOrder {
        &self.files
    }

    /// The learning order of the areas.
    pub fn area_order(&self) -> &Order<AreaId> {
        &self.area_order
    }

    /// How many lines a file has, when [`Curriculum::with_repo`] counted it.
    pub(crate) fn file_lines(&self, file: &str) -> Option<u32> {
        self.file_lines.get(file).copied()
    }

    /// The node with this id: the enriched one when there is a lookup.
    pub(crate) fn node(&self, id: &NodeId) -> Option<&'a Node> {
        self.lookup
            .and_then(|f| f(id))
            .or_else(|| self.graph.node(id))
    }

    /// The hierarchy the paths are built over.
    pub(crate) fn tree(&self) -> &'a Hierarchy {
        self.tree
    }

    /// The areas the paths are built over.
    pub(crate) fn areas(&self) -> &'a Areas {
        self.areas
    }
}
