//! Loads graphify's `graph.json` and `manifest.json` into the core graph model.
//!
//! ```no_run
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("graphify-out"))?;
//! println!("{} nodes, {} edges", graph.node_count(), graph.edge_count());
//! # Ok::<(), cairn_core::Error>(())
//! ```

mod augment;
mod graph;
mod manifest;
mod paths;
mod raw;
mod roots;
mod system;

pub use augment::{CAIRN_ORIGIN, ImportResolution, RESOLVED_FROM};
pub use graph::Graph;
pub use manifest::{Manifest, load_manifest};
pub use roots::SourceRoots;
pub use system::{SystemMember, load_system_graph};

use std::fs;
use std::path::Path;

use cairn_core::{Error, Result};
use serde_json::Value;

/// The `graph.schema_version` Cairn reads.
pub const SUPPORTED_SCHEMA_VERSION: u64 = 1;

/// Loads `<out_dir>/graph.json`, and `<out_dir>/manifest.json` when it exists.
///
/// `out_dir` is graphify's output directory (usually `<repo>/graphify-out`);
/// its parent is taken as the repo root for making absolute paths relative.
/// A manifest that cannot be read or parsed does not fail the load: the
/// graph loads with `manifest` `None` and the reason in `manifest_error`.
pub fn load_graph(out_dir: &Path) -> Result<Graph> {
    let path = out_dir.join("graph.json");
    let bytes = fs::read(&path)
        .map_err(|e| Error::InvalidGraph(format!("cannot read {}: {e}", path.display())))?;
    let roots = paths::roots_for(out_dir);
    let mut graph = parse(&bytes, &roots)?;
    let manifest = out_dir.join("manifest.json");
    if manifest.is_file() {
        match load_manifest(&manifest) {
            Ok(m) => graph.manifest = Some(m),
            Err(e) => graph.manifest_error = Some(e.to_string()),
        }
    }
    Ok(graph)
}

/// Loads one `graph.json` file. The manifest is not read, and the repo root is
/// taken as unknown, so absolute paths are kept.
pub fn load_graph_file(path: &Path) -> Result<Graph> {
    let bytes = fs::read(path)
        .map_err(|e| Error::InvalidGraph(format!("cannot read {}: {e}", path.display())))?;
    parse_graph(&bytes)
}

/// Parses `graph.json` text (the document is parsed once). Checks
/// `graph.schema_version` before the nodes and edges are read, so a graph
/// whose schema changed their shape is refused as
/// [`Error::GraphSchemaUnsupported`], not as an invalid graph.
pub fn parse_graph(bytes: &[u8]) -> Result<Graph> {
    parse(bytes, &[])
}

fn parse(bytes: &[u8], roots: &[String]) -> Result<Graph> {
    let doc: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::InvalidGraph(format!("graph.json: {e}")))?;
    graph::check_schema_version(doc.get("graph").and_then(|g| g.get("schema_version")))?;
    Graph::from_raw(raw::read_graph(doc)?, roots, None)
}

#[cfg(test)]
mod system_tests;
#[cfg(test)]
pub(crate) mod tests;
