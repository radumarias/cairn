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
//!
//! ## A system of several repositories
//!
//! In a system ([`Hierarchy::is_system`]) the orders run over the merged
//! graph, and [`Curriculum::paths`] gives the system's Orientation first:
//! one step per repository, in the [order of the
//! repositories](crate::order::repo_order), so a repository others depend on
//! comes before the ones that depend on it. Its id is `orientation`, a step's
//! `orientation/<repository item id>`. Then come each repository's own paths
//! ([`Curriculum::repo_paths`]), repositories in the same order: the
//! generators above, kept to that repository, and named after it. The path
//! id is `<name>/<id it has alone>`, every step id `<name>/<step id it has
//! alone>`, and the title ends with ` (<name>)` ([`in_repo_id`]). A path's
//! ids so depend on the member's declared name and on what the step is
//! about, never on the other members or the order they are listed in. Two
//! repositories' Follow a request paths can cite the same node, which is why
//! the step ids carry the name too.
//!
//! Kept to a repository: Orientation tours its areas, Core abstractions picks
//! among its symbols, Follow a request starts at one of its entry points
//! ([`crate::entry::Detectors::detect_in`]) but follows a trusted call into
//! another repository, and a deep dive is about one of its areas. With one
//! repository nothing of this applies: no prefix, the same paths as before.

mod core_abstractions;
mod deep_dive;
pub mod follow_request;
mod orientation;
mod step;
mod system;

#[cfg(test)]
pub(crate) mod system_tests;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;

use cairn_core::{
    AreaId, HierarchyId, HierarchyItem, Node, NodeId, Path, PathId, PathKind, SlotKind, StepId,
};
use cairn_graph::load::Graph;

use crate::areas::Areas;
use crate::entry;
use crate::hierarchy::Hierarchy;
use crate::order::{Granularity, LearningOrder, Order, area_order, repo_order};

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

/// The id a path or step of a repository of a system has: `<repo>/<id>`,
/// with `id` the one it has when the repository is served alone.
pub fn in_repo_id(repo: &str, id: &str) -> String {
    format!("{repo}/{id}")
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
    repo_order: Order<HierarchyId>,
    /// The call graph Follow a request walks, built once on first use: in a
    /// system every repository's path walks the same one.
    calls: std::sync::OnceLock<follow_request::Calls<'a>>,
}

/// The repository a generator keeps to: its item in a system; `None` for
/// the whole graph.
pub(crate) type Scope<'t> = Option<&'t HierarchyItem>;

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
            repo_order: repo_order(graph, tree),
            calls: std::sync::OnceLock::new(),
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
                .is_some_and(|n| !step::is_test(self.graph, n))
        })
    }

    /// Reads nodes through `lookup` first, for their enriched spans, kinds and
    /// categories, and falls back to the graph's own node. The order still
    /// comes from the graph's edges only; enriched kinds and categories only
    /// tell more test code apart.
    pub fn with_nodes(mut self, lookup: NodeLookup<'a>) -> Self {
        self.lookup = Some(lookup);
        // The call graph reads the enriched nodes.
        self.calls = std::sync::OnceLock::new();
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
    ///
    /// In a system: the system's Orientation, then each repository's own
    /// paths ([`Curriculum::repo_paths`]), in the order of the repositories.
    pub fn paths(&self) -> Vec<GeneratedPath> {
        if !self.tree.is_system() {
            return self.paths_in(None);
        }
        let mut out = vec![self.orientation()];
        for entry in self.repo_order.entries() {
            out.extend(self.repo_paths(&entry.id));
        }
        out.retain(|g| !g.path.steps.is_empty());
        out
    }

    /// The paths of one repository, named after it in a system (see the
    /// module documentation). For one repository its id is the root's, and
    /// the paths are [`Curriculum::paths`]. Empty for any other id.
    pub fn repo_paths(&self, repo: &HierarchyId) -> Vec<GeneratedPath> {
        if !self.tree.is_system() {
            return if *repo == self.tree.root().id {
                self.paths_in(None)
            } else {
                Vec::new()
            };
        }
        match self.tree.repos().into_iter().find(|r| r.id == *repo) {
            Some(r) => self.paths_in(Some(r)),
            None => Vec::new(),
        }
    }

    /// The paths of the whole graph (`None`) or of one repository of a
    /// system, which are named after it.
    fn paths_in(&self, scope: Scope<'a>) -> Vec<GeneratedPath> {
        let mut out: Vec<GeneratedPath> = [
            orientation::generate(self, scope),
            core_abstractions::generate(self, scope),
        ]
        .into_iter()
        .map(|g| match scope {
            Some(r) => in_repo(g, &r.label),
            None => g,
        })
        .collect();
        // Follow a request and the deep dives name themselves.
        out.extend(
            self.follow_request_with_in(&entry::Detectors::default(), scope)
                .map(|f| f.path),
        );
        out.extend(
            self.area_order
                .entries()
                .iter()
                .filter(|e| scope.is_none_or(|r| self.areas.repo_of(&e.id) == Some(&r.id)))
                .filter_map(|e| self.area_deep_dive(&e.id)),
        );
        out.retain(|g| !g.path.steps.is_empty());
        out
    }

    /// The Orientation path: one step per area, in dependency order, sized
    /// for [`ORIENTATION_MINUTES`]. In a system, the top level of the map is
    /// the repositories: one step per repository, in the order of the
    /// repositories (each repository's own tour of its areas is among
    /// [`Curriculum::repo_paths`]).
    pub fn orientation(&self) -> GeneratedPath {
        if self.tree.is_system() {
            system::generate(self)
        } else {
            orientation::generate(self, None)
        }
    }

    /// The Core abstractions path: the most depended-on symbols, at most
    /// [`MAX_CORE_STEPS`], in dependency order. In a system this ranks the
    /// symbols of every repository together; each repository's own is among
    /// [`Curriculum::repo_paths`].
    pub fn core_abstractions(&self) -> GeneratedPath {
        core_abstractions::generate(self, None)
    }

    /// The Area deep dive path for one area: its files in the order of the
    /// dependencies between them, at most [`MAX_DEEP_DIVE_STEPS`] (the most
    /// connected ones) when the area is bigger. `None` for an unknown area.
    /// In a system the path is named after the area's repository.
    pub fn area_deep_dive(&self, area: &AreaId) -> Option<GeneratedPath> {
        let g = deep_dive::generate(self, area)?;
        Some(match self.repo_name(self.areas.repo_of(area)) {
            Some(name) => in_repo(g, name),
            None => g,
        })
    }

    /// The order of the repositories of a system, by their hierarchy items.
    /// Empty for one repository.
    pub fn repo_order(&self) -> &Order<HierarchyId> {
        &self.repo_order
    }

    /// The name of a repository of a system, by its item: the item's label.
    /// `None` for one repository, where nothing is named after it.
    pub(crate) fn repo_name(&self, repo: Option<&HierarchyId>) -> Option<&'a str> {
        if !self.tree.is_system() {
            return None;
        }
        self.tree
            .repos()
            .into_iter()
            .find(|r| Some(&r.id) == repo)
            .map(|r| r.label.as_str())
    }

    /// Whether the item `id` lies in the repository item `repo`.
    pub(crate) fn in_repo(&self, id: &HierarchyId, repo: &HierarchyId) -> bool {
        self.tree.repo_of(id).is_some_and(|r| r.id == *repo)
    }

    /// Whether the item `id` lies in `scope`: always for the whole graph.
    pub(crate) fn in_scope(&self, id: &HierarchyId, scope: Scope<'_>) -> bool {
        scope.is_none_or(|r| self.in_repo(id, &r.id))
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

    /// The call graph of Follow a request, built on first use.
    fn calls(&self) -> &follow_request::Calls<'a> {
        self.calls
            .get_or_init(|| follow_request::Calls::build(self))
    }

    /// The areas the paths are built over.
    pub(crate) fn areas(&self) -> &'a Areas {
        self.areas
    }
}

/// `g` named after the repository `name`: `<name>/` before its id and every
/// step id (and a step slot, which names the step), ` (<name>)` after its
/// title.
pub(crate) fn in_repo(mut g: GeneratedPath, name: &str) -> GeneratedPath {
    g.path.id = PathId::new(in_repo_id(name, g.path.id.as_str()));
    g.path.title = format!("{} ({name})", g.path.title);
    for s in &mut g.path.steps {
        let id = in_repo_id(name, s.id.as_str());
        if s.slot.kind == SlotKind::Step && s.slot.id == s.id.as_str() {
            s.slot.id = id.clone();
        }
        s.id = StepId::new(id);
    }
    g
}
