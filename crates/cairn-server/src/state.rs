//! The immutable [`Snapshot`] of one loaded graph and the shared [`AppState`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use cairn_core::api::{Event, GraphStats, RepoSummary};
use cairn_core::{Error, Node, NodeId, NodeKind, Result};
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
/// hierarchy and the areas. Built once, never changed.
///
/// `cairn_graph::load::Graph` has no way to change a node, so the enriched
/// nodes live beside it and every response is lifted onto them (see
/// [`Snapshot::lift`]). Before that, crate-name imports are resolved and the
/// calls graphify misses are added (`Graph::resolve_crate_imports`,
/// `cairn_enrich::calls::infer`); the hierarchy and the areas are built over
/// that graph.
#[derive(Debug)]
pub struct Snapshot {
    graph: Graph,
    nodes: HashMap<NodeId, Node>,
    hierarchy: Hierarchy,
    areas: Areas,
    summary: RepoSummary,
    files: HashSet<String>,
}

impl Snapshot {
    /// Enriches the nodes from the sources under `repo_root` and builds the
    /// hierarchy, the areas and the summary.
    pub fn build(repo_root: &Path, graph: Graph) -> Result<Self> {
        if !repo_root.is_dir() {
            return Err(Error::Internal(format!(
                "{} is not a directory",
                repo_root.display()
            )));
        }
        // Cairn's additions to graphify's graph (#69): crate-name imports
        // pointed at the in-repo symbol, then the calls graphify misses,
        // inferred from the enriched nodes.
        let mut graph = graph;
        let roots = SourceRoots::single(repo_root);
        graph.resolve_crate_imports(&roots);
        let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
        cairn_enrich::enrich(&roots, &mut nodes);
        graph.add_inferred_edges(cairn_enrich::calls::infer(&roots, &nodes, graph.edges()));
        // Grades and summaries count callers; a guess by name is not one.
        let sure = || graph.edges().filter(|e| !cairn_enrich::calls::is_guess(e));
        cairn_enrich::complexity::grade_nodes(&roots, &mut nodes, sure());
        cairn_enrich::summary::summarise_nodes(&mut nodes, sure());
        let nodes: HashMap<NodeId, Node> = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();

        let hierarchy = Hierarchy::build(&graph, Some(repo_root));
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

        let summary = summarise(repo_root, &graph, &nodes, &hierarchy, &areas);
        Ok(Self {
            graph,
            nodes,
            hierarchy,
            areas,
            summary,
            files,
        })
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

    /// A node of the plain graph replaced by its enriched version.
    pub fn lift(&self, node: Node) -> Node {
        self.nodes.get(&node.id).cloned().unwrap_or(node)
    }
}

fn summarise(
    repo_root: &Path,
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
    let mut entry_points: Vec<&Node> = code()
        .filter(|n| n.file.is_some() && label_name(&n.label) == "main")
        .filter(|n| !matches!(n.kind, NodeKind::File | NodeKind::Module | NodeKind::Test))
        .collect();
    // A fixture's, example's or build script's `main` is another program
    // (#114); keep them only when the repository has no other `main`.
    let beside = |n: &&Node| {
        n.file
            .as_deref()
            .is_some_and(cairn_paths::entry::is_beside_the_program)
    };
    if entry_points.iter().any(|n| !beside(n)) {
        entry_points.retain(|n| !beside(n));
    }
    // A package's `src/main.rs` before a `src/bin/` helper, then by place (#73).
    let key = |n: &Node| {
        let file = n.file.as_deref().unwrap_or_default();
        (
            cairn_paths::entry::main_rank(file),
            file.to_owned(),
            n.span.map(|s| s.start),
            n.id.clone(),
        )
    };
    entry_points.sort_by_cached_key(|n| key(n));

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

    let entry_ids: Vec<NodeId> = entry_points.iter().map(|n| n.id.clone()).collect();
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
        readme: readme(repo_root),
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
        repos: Vec::new(),
        areas: areas.areas.clone(),
        area_links: areas.links.clone(),
        entry_points: entry_ids,
        hubs,
        nodes: named,
    }
}

fn clamp(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `main()`, `.main()` and `main` are all `main`.
fn label_name(label: &str) -> &str {
    label.trim_start_matches('.').trim_end_matches("()")
}

/// The opening of the README at the repository root, read through the same
/// checks as any source file. The README need not be in the graph.
fn readme(repo_root: &Path) -> Option<String> {
    for name in [
        "README.md",
        "README.markdown",
        "README.rst",
        "README.txt",
        "README",
        "readme.md",
    ] {
        let allowed = HashSet::from([name.to_owned()]);
        if let Some(text) = source::read_text(repo_root, &allowed, name) {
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
    ollama_model: OnceLock<String>,
}

impl AppState {
    /// State over `repo_root` serving `snapshot`.
    pub fn new(repo_root: PathBuf, snapshot: Snapshot) -> Self {
        let (events, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(Inner {
                repo_root,
                snapshot: RwLock::new(Arc::new(snapshot)),
                events,
                ollama_model: OnceLock::new(),
            }),
        }
    }

    /// Names the model Ollama is asked for (`[agent] ollama_model` of the
    /// config). Only requests to Ollama carry it. Set once, at start; a later
    /// call is ignored.
    pub fn set_ollama_model(&self, model: Option<String>) {
        if let Some(m) = model {
            let _ = self.inner.ollama_model.set(m);
        }
    }

    /// The model to ask `provider` for, when the config names one for it.
    pub fn model_for(&self, provider: &str) -> Option<String> {
        self.inner
            .ollama_model
            .get()
            .filter(|_| provider == "ollama")
            .cloned()
    }

    /// The repository root, as given.
    pub fn repo_root(&self) -> &Path {
        &self.inner.repo_root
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
