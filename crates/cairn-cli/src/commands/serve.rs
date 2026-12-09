//! `cairn serve`: prepare the graph, then serve the UI.

use std::path::Path;

use anyhow::{Result, bail};
use cairn_graph::engine::Engine;

use super::build::prepare;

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
    let prepared = prepare(engine, path)?;
    run_serve(&prepared, options)
}

/// Starts the server. A follow-up finishes this with
/// `cairn_server::{Snapshot, AppState, ServeConfig, bind}`: build the snapshot
/// from `prepared.repo` and `prepared.graph`, bind on `options.port` or
/// `prepared.config.serve.port`, print `running.url`, open it unless
/// `options.no_open` or `!prepared.config.serve.open`, then `running.serve()`.
fn run_serve(_prepared: &super::build::Prepared, _options: &ServeOptions) -> Result<()> {
    bail!("the server is not available yet in this build of cairn (cairn-server is not merged)")
}
