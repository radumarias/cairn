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
//! Every generator reads in [learning order](crate::order): a step never comes
//! before a step it depends on, unless the two are in one cycle. Ids are built
//! from what a step is about, not from its position, so progress on a step
//! survives a regenerated path: a path id is `orientation`,
//! `core-abstractions` or `area-deep-dive/<area id>`, and a step id is
//! `<path id>/<area, node or hierarchy id>`.
//!
//! | Generator | Module | State |
//! | --- | --- | --- |
//! | Orientation | `orientation` | here |
//! | Core abstractions | `core_abstractions` | here |
//! | Area deep dive | `deep_dive` | here |
//! | Follow a request | [`follow_request`] | T21, not implemented yet |
//! | Task | `crate::change` | T35, not implemented yet |

mod core_abstractions;
mod deep_dive;
pub mod follow_request;
mod orientation;
mod step;

#[cfg(test)]
mod tests;

use std::fmt;

use cairn_core::{AreaId, Node, NodeId, Path, PathKind};
use cairn_graph::load::Graph;

use crate::areas::Areas;
use crate::hierarchy::Hierarchy;
use crate::order::{Granularity, LearningOrder, Order, area_order};

pub use core_abstractions::MAX_CORE_STEPS;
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
        implemented: false,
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
pub type NodeLookup<'a> = &'a dyn Fn(&NodeId) -> Option<&'a Node>;

/// Everything the generators read, with the learning orders computed once.
pub struct Curriculum<'a> {
    graph: &'a Graph,
    tree: &'a Hierarchy,
    areas: &'a Areas,
    lookup: Option<NodeLookup<'a>>,
    symbols: LearningOrder,
    area_order: Order<AreaId>,
}

impl fmt::Debug for Curriculum<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Curriculum")
            .field("symbols", &self.symbols.order().len())
            .field("areas", &self.area_order.len())
            .field("enriched", &self.lookup.is_some())
            .finish_non_exhaustive()
    }
}

impl<'a> Curriculum<'a> {
    /// Computes the learning orders of `graph` over its hierarchy and areas.
    pub fn new(graph: &'a Graph, tree: &'a Hierarchy, areas: &'a Areas) -> Self {
        Self {
            graph,
            tree,
            areas,
            lookup: None,
            symbols: LearningOrder::build(graph, tree, Granularity::Symbol),
            area_order: area_order(graph, areas),
        }
    }

    /// Reads nodes through `lookup` first, for their enriched spans, kinds and
    /// categories, and falls back to the graph's own node. The order does not
    /// change: it comes from the graph's edges only.
    pub fn with_nodes(mut self, lookup: NodeLookup<'a>) -> Self {
        self.lookup = Some(lookup);
        self
    }

    /// Every path Cairn can generate today, in the order they are suggested:
    /// Orientation, Core abstractions, then an Area deep dive per area in
    /// Orientation's order. A path with no step is left out.
    pub fn paths(&self) -> Vec<GeneratedPath> {
        let mut out = vec![self.orientation(), self.core_abstractions()];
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
    /// dependencies between them. `None` for an unknown area.
    pub fn area_deep_dive(&self, area: &AreaId) -> Option<GeneratedPath> {
        deep_dive::generate(self, area)
    }

    /// The learning order of the top-level symbols.
    pub fn symbol_order(&self) -> &LearningOrder {
        &self.symbols
    }

    /// The learning order of the areas.
    pub fn area_order(&self) -> &Order<AreaId> {
        &self.area_order
    }

    /// The node with this id: the enriched one when there is a lookup.
    fn node(&self, id: &NodeId) -> Option<&'a Node> {
        self.lookup
            .and_then(|f| f(id))
            .or_else(|| self.graph.node(id))
    }
}
