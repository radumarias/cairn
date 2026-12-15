//! The immutable [`Snapshot`] of one loaded graph and the shared [`AppState`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use cairn_agent::{Choice, Task, Tuning};
use cairn_core::api::{Event, GraphStats, RepoEntry, RepoSummary};
use cairn_core::{Error, Node, NodeId, NodeKind, Result};
use cairn_enrich::Enricher;
use cairn_graph::load::{Graph, SourceRoots};
use cairn_paths::areas::Areas;
use cairn_paths::hierarchy::Hierarchy;
use tokio::sync::broadcast;

use crate::source;

/// How many hubs the repository summary lists.
const REPO_HUBS: usize = 10;

/// How many characters of the README the summary carries.
const README_CHARS: usize = 1500;

/// Everything the M1 endpoints answer from: the graph, the enriched nodes, the
/// hierarchy and the areas, and where the graph's files are on disk. Built
/// once, never changed.
///
/// `cairn_graph::load::Graph` has no way to change a node, so the enriched
/// nodes live beside it and every response is lifted onto them (see
/// [`Snapshot::lift`]). Before that, crate-name imports are resolved and the
/// calls graphify misses are added (`Graph::resolve_crate_imports`,
/// `cairn_enrich::calls::infer`); the hierarchy and the areas are built over
/// that graph.
///
/// A snapshot is of one repository ([`Snapshot::build`]) or of a system, the
/// merged graph of several ([`Snapshot::build_system`]). The routes do not
/// tell the two apart: they read files through [`Snapshot::roots`].
///
/// The live refresh builds the next snapshot with [`Snapshot::rebuild`] or
/// [`Snapshot::rebuild_system`], which reuse what this one parsed: each
/// source file's outline, call sites and branch points, cached by a hash of
/// the file's bytes (`cairn_enrich::Enricher`). Every step still runs over
/// the whole graph, so the result is the snapshot a fresh build gives; only
/// the files whose bytes changed are parsed again. The cache lives as long
/// as the snapshot: at 50,000 nodes it is under a tenth of the snapshot.
#[derive(Debug)]
pub struct Snapshot {
    graph: Graph,
    nodes: HashMap<NodeId, Node>,
    hierarchy: Hierarchy,
    areas: Areas,
    summary: RepoSummary,
    files: HashSet<String>,
    roots: SourceRoots,
    /// What the build parsed, for the next one.
    parsed: Arc<Enricher>,
    /// How many file contents the build outlined itself.
    files_parsed: usize,
}

impl Snapshot {
    /// Enriches the nodes from the sources under `repo_root` and builds the
    /// hierarchy, the areas and the summary.
    pub fn build(repo_root: &Path, graph: Graph) -> Result<Self> {
        Self::build_with(repo_root, graph, Arc::default())
    }

    /// [`Snapshot::build`] of the repository's next graph, parsing only the
    /// files whose bytes differ from those this snapshot was built from.
    /// Equal to what [`Snapshot::build`] gives.
    pub fn rebuild(&self, repo_root: &Path, graph: Graph) -> Result<Self> {
        Self::build_with(repo_root, graph, Arc::clone(&self.parsed))
    }

    fn build_with(repo_root: &Path, graph: Graph, parsed: Arc<Enricher>) -> Result<Self> {
        if !repo_root.is_dir() {
            return Err(Error::Internal(format!(
                "{} is not a directory",
                repo_root.display()
            )));
        }
        let roots = SourceRoots::single(repo_root);
        Ok(Self::assemble(
            roots,
            graph,
            readme(repo_root),
            parsed,
            |graph| Hierarchy::build(graph, Some(repo_root)),
        ))
    }

    /// The snapshot of a system: `graph` is its merged graph (loaded with
    /// `cairn_graph::load::load_system_graph`), `roots` names each member's
    /// directory, `home` is the directory that holds the system's `.cairn/`
    /// and `label` names the root of the hierarchy.
    ///
    /// Files are `<name>/<path>` and are read from the member `name`. The
    /// summary's `readme` is that of `home`; each repository's is in `repos`.
    /// An error names a member, never its directory.
    pub fn build_system(
        home: &Path,
        label: &str,
        roots: SourceRoots,
        graph: Graph,
    ) -> Result<Self> {
        Self::build_system_with(home, label, roots, graph, Arc::default())
    }

    /// [`Snapshot::build_system`] of the system's next merged graph, parsing
    /// only the files whose bytes differ from those this snapshot was built
    /// from: after a save in one member, that member's changed files. Equal
    /// to what [`Snapshot::build_system`] gives.
    pub fn rebuild_system(
        &self,
        home: &Path,
        label: &str,
        roots: SourceRoots,
        graph: Graph,
    ) -> Result<Self> {
        Self::build_system_with(home, label, roots, graph, Arc::clone(&self.parsed))
    }

    fn build_system_with(
        home: &Path,
        label: &str,
        roots: SourceRoots,
        graph: Graph,
        parsed: Arc<Enricher>,
    ) -> Result<Self> {
        if !roots.is_system() {
            return Err(Error::Internal(
                "a system needs the roots of its repositories".into(),
            ));
        }
        for (name, root) in roots.roots() {
            if !root.is_dir() {
                return Err(Error::Internal(format!(
                    "repository `{}`: its directory is missing",
                    name.unwrap_or_default()
                )));
            }
        }
        let tree_roots = roots.clone();
        Ok(Self::assemble(
            roots,
            graph,
            readme(home),
            parsed,
            |graph| Hierarchy::build_system(graph, label, Some(&tree_roots)),
        ))
    }

    fn assemble(
        roots: SourceRoots,
        graph: Graph,
        readme: Option<String>,
        parsed: Arc<Enricher>,
        tree: impl FnOnce(&Graph) -> Hierarchy,
    ) -> Self {
        // Cairn's additions to graphify's graph (#69): crate-name imports
        // pointed at the symbol they name (in another repository of a system
        // too, as `INFERRED`), then the calls graphify misses, inferred from
        // the enriched nodes.
        let mut graph = graph;
        graph.resolve_crate_imports(&roots);
        let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
        let files_parsed = parsed.enrich(&roots, &mut nodes).files_parsed;
        graph.add_inferred_edges(parsed.infer_calls(&roots, &nodes, graph.edges()));
        // Grades and summaries count callers; a guess by name is not one.
        let sure = || graph.edges().filter(|e| !cairn_enrich::calls::is_guess(e));
        parsed.grade_nodes(&roots, &mut nodes, sure());
        cairn_enrich::summary::summarise_nodes(&mut nodes, sure());
        let nodes: HashMap<NodeId, Node> = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();

        let hierarchy = tree(&graph);
        let mut areas = Areas::build(&graph, &hierarchy);
        areas.describe(&nodes);

        let mut files: HashSet<String> = graph
            .nodes()
            .filter_map(|n| n.file.as_deref())
            .chain(graph.edges().filter_map(|e| e.file.as_deref()))
            .chain(
                graph
                    .manifest
                    .iter()
                    .flat_map(|m| m.files.keys().map(String::as_str)),
            )
            .filter_map(source::normalise)
            .collect();
        files.shrink_to_fit();

        let summary = summarise(&roots, readme, &graph, &nodes, &hierarchy, &areas);
        Self {
            graph,
            nodes,
            hierarchy,
            areas,
            summary,
            files,
            roots,
            parsed,
            files_parsed,
        }
    }

    /// How many distinct file contents this build outlined; the others were
    /// unchanged since the snapshot it was rebuilt from, and their parse was
    /// reused.
    pub fn files_parsed(&self) -> usize {
        self.files_parsed
    }

    /// The graph as graphify wrote it, nodes not enriched, with Cairn's
    /// resolved imports and inferred calls added.
    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// The hierarchy.
    pub fn hierarchy(&self) -> &Hierarchy {
        &self.hierarchy
    }

    /// The areas.
    pub fn areas(&self) -> &Areas {
        &self.areas
    }

    /// The `getRepo` answer.
    pub fn summary(&self) -> &RepoSummary {
        &self.summary
    }

    /// The enriched node with this id.
    pub fn node(&self, id: &NodeId) -> Option<&Node> {
        self.nodes.get(id)
    }

    /// The files `getSource` may serve: the ones the graph or manifest names.
    pub fn files(&self) -> &HashSet<String> {
        &self.files
    }

    /// Where the graph's files are on disk: the repository, or each member
    /// of a system. Every read of a source file goes through it.
    pub fn roots(&self) -> &SourceRoots {
        &self.roots
    }

    /// A node of the plain graph replaced by its enriched version.
    pub fn lift(&self, node: Node) -> Node {
        self.nodes.get(&node.id).cloned().unwrap_or(node)
    }
}

fn summarise(
    roots: &SourceRoots,
    readme_text: Option<String>,
    graph: &Graph,
    nodes: &HashMap<NodeId, Node>,
    hierarchy: &Hierarchy,
    areas: &Areas,
) -> RepoSummary {
    // Code nodes in file order, for stable output.
    let code = || {
        graph
            .nodes()
            .filter_map(|n| nodes.get(&n.id))
            .filter(|n| n.kind != NodeKind::External)
    };
    let mains: Vec<&Node> = code()
        .filter(|n| n.file.is_some() && label_name(&n.label) == "main")
        .filter(|n| !matches!(n.kind, NodeKind::File | NodeKind::Module | NodeKind::Test))
        .collect();

    // In a system each repository's entry points are chosen on their own,
    // and listed in the order of the repositories.
    let mut repos = Vec::new();
    let mut entry_ids: Vec<NodeId> = Vec::new();
    if hierarchy.is_system() {
        for item in hierarchy.repos() {
            let name = item.label.as_str();
            let own: Vec<&Node> = mains
                .iter()
                .copied()
                .filter(|n| graph.repo_of(&n.id) == Some(name))
                .collect();
            let entry_points = entry_points(graph, own);
            entry_ids.extend(entry_points.iter().cloned());
            repos.push(RepoEntry {
                name: name.to_owned(),
                item: item.id.clone(),
                readme: roots.root_of(name).and_then(readme),
                areas: areas.in_repo(&item.id).map(|a| a.id.clone()).collect(),
                entry_points,
            });
        }
    } else {
        entry_ids = entry_points(graph, mains);
    }

    // Degree without containment edges, as the areas count it.
    let mut degree: BTreeMap<&NodeId, u64> = BTreeMap::new();
    for e in graph.edges() {
        if e.relation.is_containment() || e.source == e.target {
            continue;
        }
        for n in [&e.source, &e.target] {
            *degree.entry(n).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(u64, &NodeId)> = degree
        .into_iter()
        // A name with no file (graphify's `Json` for an imported type) is
        // nowhere a reader can go (#73).
        .filter(|(id, _)| {
            nodes
                .get(*id)
                .is_some_and(|n| n.kind != NodeKind::External && n.file.is_some())
        })
        .map(|(id, d)| (d, id))
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let hubs: Vec<NodeId> = ranked
        .into_iter()
        .take(REPO_HUBS)
        .map(|(_, id)| id.clone())
        .collect();

    let mut seen = HashSet::new();
    let named: Vec<Node> = entry_ids
        .iter()
        .chain(&hubs)
        .chain(areas.areas.iter().flat_map(|a| &a.hubs))
        .filter(|id| seen.insert(*id))
        .filter_map(|id| nodes.get(id).cloned())
        .collect();

    RepoSummary {
        name: hierarchy.root().label.clone(),
        readme: readme_text,
        graphify_version: graph
            .graphify_version
            .clone()
            .unwrap_or_else(|| "unknown".to_owned()),
        stats: GraphStats {
            nodes: clamp(graph.node_count()),
            edges: clamp(graph.edge_count()),
            files: clamp(
                graph
                    .nodes()
                    .filter_map(|n| n.file.as_deref())
                    .collect::<HashSet<_>>()
                    .len(),
            ),
        },
        root: hierarchy.root().id.clone(),
        repos,
        areas: areas.areas.clone(),
        area_links: areas.links.clone(),
        entry_points: entry_ids,
        hubs,
        nodes: named,
    }
}

/// The entry points among the `main`s of one repository, surest first.
///
/// The rules read the path inside the repository (`Graph::file_in_repo`), so
/// a member of a system named `fixtures` or `examples` keeps its `main`.
fn entry_points(graph: &Graph, mut mains: Vec<&Node>) -> Vec<NodeId> {
    let inner = |n: &Node| -> String {
        graph
            .file_in_repo(&n.id)
            .or(n.file.as_deref())
            .unwrap_or_default()
            .to_owned()
    };
    // A fixture's, example's or build script's `main` is another program
    // (#114); keep them only when the repository has no other `main`.
    let beside = |n: &&Node| cairn_paths::entry::is_beside_the_program(&inner(n));
    if mains.iter().any(|n| !beside(n)) {
        mains.retain(|n| !beside(n));
    }
    // A package's `src/main.rs` before a `src/bin/` helper, then by place (#73).
    let key = |n: &Node| {
        (
            cairn_paths::entry::main_rank(&inner(n)),
            n.file.clone().unwrap_or_default(),
            n.span.map(|s| s.start),
            n.id.clone(),
        )
    };
    mains.sort_by_cached_key(|n| key(n));
    mains.into_iter().map(|n| n.id.clone()).collect()
}

fn clamp(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `main()`, `.main()` and `main` are all `main`.
fn label_name(label: &str) -> &str {
    label.trim_start_matches('.').trim_end_matches("()")
}

/// The opening of the README in `dir` (a repository's root, or a system's
/// directory), read through the same checks as any source file. The README
/// need not be in the graph.
fn readme(dir: &Path) -> Option<String> {
    let roots = SourceRoots::single(dir);
    for name in [
        "README.md",
        "README.markdown",
        "README.rst",
        "README.txt",
        "README",
        "readme.md",
    ] {
        let allowed = HashSet::from([name.to_owned()]);
        if let Some(text) = source::read_text(&roots, &allowed, name) {
            let text: String = text.trim().chars().take(README_CHARS).collect();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

/// The state every handler shares. Cheap to clone.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    repo_root: PathBuf,
    snapshot: RwLock<Arc<Snapshot>>,
    events: broadcast::Sender<Event>,
    tuning: OnceLock<Tuning>,
}

impl AppState {
    /// State over `repo_root` serving `snapshot`.
    ///
    /// `repo_root` is the directory that holds `.cairn/` (the database, the
    /// bundle, the plans): the repository, or for a system the system's own
    /// directory. The snapshot says where the source files are.
    pub fn new(repo_root: PathBuf, snapshot: Snapshot) -> Self {
        let (events, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(Inner {
                repo_root,
                snapshot: RwLock::new(Arc::new(snapshot)),
                events,
                tuning: OnceLock::new(),
            }),
        }
    }

    /// Sets the model and effort each agent is asked for (`[agent]` of the
    /// config). Set once, at start; a later call is ignored.
    pub fn set_tuning(&self, tuning: Tuning) {
        let _ = self.inner.tuning.set(tuning);
    }

    /// The model and effort to ask `provider` for when doing `task`: what
    /// the config sets, or the defaults ([`Tuning::choice`]).
    pub fn choice(&self, provider: &str, task: Task) -> Choice {
        match self.inner.tuning.get() {
            Some(t) => t.choice(provider, task),
            None => Tuning::new().choice(provider, task),
        }
    }

    /// Every agent's settings.
    pub fn tuning(&self) -> Tuning {
        self.inner.tuning.get().cloned().unwrap_or_default()
    }

    /// The directory that holds `.cairn/`, as given: the repository root, or
    /// in a system the system's directory, which is none of its members.
    /// Files of the code are read through [`Snapshot::roots`], never here.
    pub fn repo_root(&self) -> &Path {
        &self.inner.repo_root
    }

    /// Every directory an agent call must stay out of: the repository, or
    /// each member of a system and the system's own directory.
    pub fn analysed_dirs(&self) -> Vec<PathBuf> {
        let snap = self.snapshot();
        let mut dirs: Vec<PathBuf> = snap
            .roots()
            .roots()
            .into_iter()
            .map(|(_, root)| root.to_owned())
            .collect();
        if !dirs.iter().any(|d| d == self.repo_root()) {
            dirs.push(self.repo_root().to_owned());
        }
        dirs
    }

    /// The snapshot being served now. A request keeps the one it started with.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        let guard = self
            .inner
            .snapshot
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&guard)
    }

    /// Serves `snapshot` from the next request on.
    pub fn replace_snapshot(&self, snapshot: Snapshot) {
        let mut guard = self
            .inner
            .snapshot
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = Arc::new(snapshot);
    }

    /// The channel `streamEvents` reads. Send an [`Event`] to tell every open
    /// browser tab.
    pub fn events(&self) -> broadcast::Sender<Event> {
        self.inner.events.clone()
    }
}
