//! Loads graphify's `graph.json` and `manifest.json` into the core graph model.
//!
//! ```no_run
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("graphify-out"))?;
//! println!("{} nodes, {} edges", graph.node_count(), graph.edge_count());
//! # Ok::<(), cairn_core::Error>(())
//! ```

mod graph;
mod manifest;
mod raw;

pub use graph::Graph;
pub use manifest::{Manifest, load_manifest};

use std::fs;
use std::path::Path;

use cairn_core::{Error, Result};

/// The `graph.schema_version` Cairn reads.
pub const SUPPORTED_SCHEMA_VERSION: u64 = 1;

/// Loads `<out_dir>/graph.json`, and `<out_dir>/manifest.json` when it exists.
///
/// `out_dir` is graphify's output directory (usually `<repo>/graphify-out`).
pub fn load_graph(out_dir: &Path) -> Result<Graph> {
    let mut graph = load_graph_file(&out_dir.join("graph.json"))?;
    let manifest = out_dir.join("manifest.json");
    if manifest.is_file() {
        graph.manifest = Some(load_manifest(&manifest)?);
    }
    Ok(graph)
}

/// Loads one `graph.json` file. The manifest is not read.
pub fn load_graph_file(path: &Path) -> Result<Graph> {
    let bytes = fs::read(path)
        .map_err(|e| Error::InvalidGraph(format!("cannot read {}: {e}", path.display())))?;
    parse_graph(&bytes)
}

/// Parses `graph.json` text. Checks `graph.schema_version` first, before the
/// nodes and edges are read, so a graph whose schema changed their shape is
/// refused as [`Error::GraphSchemaUnsupported`], not as an invalid graph.
pub fn parse_graph(bytes: &[u8]) -> Result<Graph> {
    let invalid = |e: serde_json::Error| Error::InvalidGraph(format!("graph.json: {e}"));
    let header: raw::RawHeader = serde_json::from_slice(bytes).map_err(invalid)?;
    graph::check_schema_version(header.graph.get("schema_version"))?;
    let raw: raw::RawGraph = serde_json::from_slice(bytes).map_err(invalid)?;
    Graph::from_raw(raw)
}

#[cfg(test)]
mod tests;
