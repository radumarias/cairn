//! `cairn build`: make sure the graph is current, enrich it and print counts.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use cairn_graph::engine::{self, Engine, GraphOutcome};
use cairn_graph::load::{Graph, SourceRoots, load_graph};
use cairn_paths::areas::Areas;
use cairn_paths::hierarchy::Hierarchy;

use super::out_dir;
use crate::config::Config;

/// Everything `build` and `serve` prepare before use.
#[derive(Debug)]
pub struct Prepared {
    /// The repository root, absolute.
    pub repo: PathBuf,
    /// The loaded graph.
    pub graph: Graph,
    /// The settings in effect.
    pub config: Config,
}

/// Runs `build`.
pub fn run(engine: &Engine, path: &Path) -> Result<()> {
    prepare(engine, path).map(|_| ())
}

/// Loads the config, ensures the graph (an existing graph is only updated) and
/// loads it. No enrichment: `serve` leaves that to the server's snapshot.
pub fn load(engine: &Engine, path: &Path) -> Result<Prepared> {
    let repo = path
        .canonicalize()
        .map(cairn_agent::runner::without_verbatim)
        .with_context(|| format!("cannot open repository {}", path.display()))?;
    let config = Config::load(&repo)?;
    if let Some(w) = &engine.warning {
        eprintln!("warning: {w}");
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
        repo,
        graph,
        config,
    })
}

/// [`load`], then enriches a copy of the nodes, builds the hierarchy and areas
/// and prints counts.
pub fn prepare(engine: &Engine, path: &Path) -> Result<Prepared> {
    let Prepared {
        repo,
        mut graph,
        config,
    } = load(engine, path)?;

    // Enrichment works on a copy of the nodes; the server's snapshot does it
    // for real. The imports and calls Cairn adds (#69) go into the graph here,
    // so the counts and areas match what `serve` shows; `Snapshot::build`
    // adding them again changes nothing.
    let roots = SourceRoots::single(&repo);
    graph.resolve_crate_imports(&roots);
    let mut nodes: Vec<_> = graph.nodes().cloned().collect();
    let report = cairn_enrich::enrich(&roots, &mut nodes);
    let inferred =
        graph.add_inferred_edges(cairn_enrich::calls::infer(&roots, &nodes, graph.edges()));
    let tree = Hierarchy::build(&graph, Some(&repo));
    let areas = Areas::build(&graph, &tree);

    println!("nodes: {}", graph.node_count());
    println!(
        "edges: {} ({inferred} calls inferred by Cairn)",
        graph.edge_count()
    );
    println!(
        "enriched: {}/{} code nodes ({:.0}%)",
        report.matched,
        report.code_nodes,
        report.coverage() * 100.0
    );
    println!("areas: {}", areas.areas.len());
    Ok(Prepared {
        repo,
        graph,
        config,
    })
}
