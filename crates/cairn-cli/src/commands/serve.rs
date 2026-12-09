//! `cairn serve`: prepare the graph, then serve the UI.

use std::path::Path;

use anyhow::{Context, Result};
use cairn_graph::engine::Engine;
use cairn_server::{AppState, ServeConfig, Snapshot, bind};

use super::build::{Prepared, load};

/// The options of `cairn serve`.
#[derive(Debug, Clone, Default)]
pub struct ServeOptions {
    /// Port from `--port`; falls back to the config, then a free port.
    pub port: Option<u16>,
    /// `--no-open`.
    pub no_open: bool,
    /// `--dev <vite-url>`.
    pub dev: Option<String>,
}

/// Runs `serve`.
pub fn run(engine: &Engine, path: &Path, options: &ServeOptions) -> Result<()> {
    // `Snapshot::build` enriches, so serve skips the enrichment `build` does.
    let prepared = load(engine, path)?;
    run_serve(engine.clone(), prepared, options)
}

/// Builds the snapshot, binds, starts live refresh, prints the URL, opens the
/// browser and serves until Ctrl-C.
fn run_serve(engine: Engine, prepared: Prepared, options: &ServeOptions) -> Result<()> {
    let Prepared {
        repo,
        graph,
        config,
    } = prepared;
    let snapshot = Snapshot::build(&repo, graph).context("cannot build the server snapshot")?;
    let state = AppState::new(repo, snapshot);
    let serve_config = ServeConfig {
        port: options.port.or(config.serve.port),
        token: None,
        dev_proxy: options.dev.clone(),
    };
    let open_browser = config.serve.open && !options.no_open;

    let runtime = tokio::runtime::Runtime::new().context("cannot start the async runtime")?;
    runtime.block_on(async move {
        let running = bind(serve_config, state.clone()).await?;
        // Live refresh: keep the handle alive for as long as the server runs.
        let _watch = cairn_server::watch::spawn(state.clone(), engine)
            .context("cannot watch the repository for changes")?;
        println!("Cairn is running. Open this address (it contains your access token):");
        println!("{}", running.url);
        println!("Press Ctrl-C to stop.");
        if open_browser && let Err(e) = open::that(&running.url) {
            eprintln!("warning: could not open the browser: {e}");
        }
        tokio::select! {
            r = running.serve() => r.context("the server stopped")?,
            _ = tokio::signal::ctrl_c() => println!("Shutting down."),
        }
        Ok(())
    })
}
