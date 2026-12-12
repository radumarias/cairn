//! `cairn build`: make sure the graph is current, enrich it and print counts.
//!
//! A directory whose `.cairn/config.toml` has a `[system]` table is a system:
//! every member's graph is made current, the graphs are merged
//! (`engine::merge_system`) and the merged graph is loaded
//! (`load_system_graph`). Without `[system]` a directory is one repository,
//! as it always was.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use cairn_graph::engine::{self, Engine, GraphOutcome, System};
use cairn_graph::load::{Graph, SourceRoots, SystemMember, load_graph, load_system_graph};
use cairn_paths::areas::Areas;
use cairn_paths::hierarchy::Hierarchy;
use cairn_server::Snapshot;

use super::out_dir;
use super::plan::escape;
use crate::config::Config;

/// The label of a system's root when neither `[system] name` nor the
/// directory gives one.
const DEFAULT_SYSTEM_LABEL: &str = "system";

/// Everything `build` and `serve` prepare before use.
#[derive(Debug)]
pub struct Prepared {
    /// The directory that holds `.cairn/`, absolute: the repository root, or
    /// a system's own directory.
    pub repo: PathBuf,
    /// The loaded graph: the repository's, or a system's merged graph.
    pub graph: Graph,
    /// The settings in effect.
    pub config: Config,
    /// Where the graph's files are: the repository, or each member of a system.
    pub roots: SourceRoots,
    /// The label of a system's root; `None` for one repository.
    pub system: Option<String>,
}

/// A [`Prepared`] graph built into the server's snapshot.
#[derive(Debug)]
pub struct Served {
    /// The directory that holds `.cairn/` (see [`Prepared::repo`]).
    pub repo: PathBuf,
    /// The settings in effect.
    pub config: Config,
    /// The snapshot: of one repository, or of a system.
    pub snapshot: Snapshot,
}

impl Served {
    /// Every directory an agent call must stay out of: the repository, or
    /// each member of a system and the system's directory.
    pub fn analysed_dirs(&self) -> Vec<PathBuf> {
        analysed_dirs(&self.repo, self.snapshot.roots())
    }
}

impl Prepared {
    /// Builds the server's snapshot of the graph: of one repository, or of a
    /// system.
    pub fn into_served(self) -> Result<Served> {
        let snapshot = match &self.system {
            Some(label) => Snapshot::build_system(&self.repo, label, self.roots, self.graph),
            None => Snapshot::build(&self.repo, self.graph),
        }
        .context("cannot build the snapshot")?;
        Ok(Served {
            repo: self.repo,
            config: self.config,
            snapshot,
        })
    }
}

/// The directories of `roots`, and `home` when it is none of them.
pub fn analysed_dirs(home: &Path, roots: &SourceRoots) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = roots
        .roots()
        .into_iter()
        .map(|(_, r)| r.to_owned())
        .collect();
    if !dirs.iter().any(|d| d == home) {
        dirs.push(home.to_owned());
    }
    dirs
}

/// Runs `build`.
pub fn run(engine: &Engine, path: &Path) -> Result<()> {
    prepare(engine, path).map(|_| ())
}

/// Loads the config, ensures the graph (an existing graph is only updated) and
/// loads it. No enrichment: `serve` leaves that to the server's snapshot.
///
/// For a system it prints each member's name and directory before graphify
/// runs, then what graphify did for each and whether the graphs were merged.
pub fn load(engine: &Engine, path: &Path) -> Result<Prepared> {
    let repo = path
        .canonicalize()
        .map(cairn_agent::runner::without_verbatim)
        .with_context(|| format!("cannot open repository {}", path.display()))?;
    let config = Config::load(&repo)?;
    if let Some(w) = &engine.warning {
        eprintln!("warning: {w}");
    }
    if let Some(system) = config.system(&repo)? {
        return load_system(engine, repo, config, &system);
    }
    let outcome = engine::ensure_graph(engine, &repo, config.graph_timeout())?;
    println!(
        "graph: {}",
        match outcome {
            GraphOutcome::Extracted => "extracted",
            GraphOutcome::Updated => "existing graph updated",
        }
    );
    let graph = load_graph(&out_dir(&repo))?;
    Ok(Prepared {
        roots: SourceRoots::single(&repo),
        repo,
        graph,
        config,
        system: None,
    })
}

/// [`load`] for a system.
fn load_system(
    engine: &Engine,
    home: PathBuf,
    config: Config,
    system: &System,
) -> Result<Prepared> {
    let label = system_label(&config, &home);
    let mut members: Vec<_> = system.members.iter().collect();
    members.sort_by(|a, b| a.name.cmp(&b.name));
    println!("system {}: {} repositories", escape(&label), members.len());
    // Before graphify runs: the config decides where it runs and writes.
    for m in &members {
        println!("  {}: {}", m.name, escape(&m.root.display().to_string()));
    }
    let merged = engine::merge_system(engine, system, config.graph_timeout())?;
    for m in &merged.members {
        println!(
            "graph {}: {}",
            m.name,
            match m.ran {
                Some(GraphOutcome::Extracted) => "extracted",
                Some(GraphOutcome::Updated) => "existing graph updated",
                None => "reused",
            }
        );
    }
    println!(
        "merged graph: {}",
        if merged.merged {
            "merged"
        } else {
            "current, reused"
        }
    );
    let loaded: Vec<SystemMember> = merged
        .members
        .iter()
        .map(|m| SystemMember {
            name: m.name.clone(),
            out_dir: m.out_dir.clone(),
        })
        .collect();
    let graph = load_system_graph(&merged.graph, &loaded)?;
    let roots = SourceRoots::system(
        merged
            .members
            .iter()
            .map(|m| (m.name.clone(), m.root.clone())),
    );
    Ok(Prepared {
        repo: home,
        graph,
        config,
        roots,
        system: Some(label),
    })
}

/// `[system] name`, else the directory's name.
fn system_label(config: &Config, home: &Path) -> String {
    config
        .system
        .as_ref()
        .and_then(|s| s.name.as_ref())
        .map(|n| n.get_ref().trim().to_owned())
        .or_else(|| home.file_name().map(|n| n.to_string_lossy().into_owned()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| DEFAULT_SYSTEM_LABEL.to_owned())
}

/// [`load`], then enriches a copy of the nodes, builds the hierarchy and areas
/// and prints counts: for a system one line per repository, then the totals.
pub fn prepare(engine: &Engine, path: &Path) -> Result<Prepared> {
    let mut prepared = load(engine, path)?;
    let Prepared {
        repo,
        graph,
        roots,
        system,
        ..
    } = &mut prepared;

    // Enrichment works on a copy of the nodes; the server's snapshot does it
    // for real. The imports and calls Cairn adds (#69) go into the graph here,
    // so the counts and areas match what `serve` shows; `Snapshot::build`
    // adding them again changes nothing.
    graph.resolve_crate_imports(roots);
    let mut nodes: Vec<_> = graph.nodes().cloned().collect();
    let report = cairn_enrich::enrich(roots, &mut nodes);
    let inferred =
        graph.add_inferred_edges(cairn_enrich::calls::infer(roots, &nodes, graph.edges()));
    let tree = match system {
        Some(label) => Hierarchy::build_system(graph, label, Some(roots)),
        None => Hierarchy::build(graph, Some(repo)),
    };
    let areas = Areas::build(graph, &tree);

    for item in tree.repos() {
        let name = item.label.as_str();
        let own = || graph.nodes().filter(|n| graph.repo_of(&n.id) == Some(name));
        let files: HashSet<&str> = own().filter_map(|n| n.file.as_deref()).collect();
        println!(
            "repository {name}: {} nodes, {} files, {} areas",
            own().count(),
            files.len(),
            areas.in_repo(&item.id).count()
        );
    }
    println!("nodes: {}", graph.node_count());
    println!(
        "edges: {} ({inferred} calls inferred by Cairn)",
        graph.edge_count()
    );
    if tree.is_system() {
        let between = graph
            .edges()
            .filter(|e| {
                let (a, b) = (graph.repo_of(&e.source), graph.repo_of(&e.target));
                a.is_some() && b.is_some() && a != b
            })
            .count();
        println!("edges between repositories: {between}");
    }
    println!(
        "enriched: {}/{} code nodes ({:.0}%)",
        report.matched,
        report.code_nodes,
        report.coverage() * 100.0
    );
    println!("areas: {}", areas.areas.len());
    Ok(prepared)
}
