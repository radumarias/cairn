//! Loading the merged graph of a system.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::{Error, Result};
use serde_json::Value;

use super::graph::{Graph, check_schema_version};
use super::manifest::{Manifest, parse_manifest};
use super::paths::roots_for;
use super::raw;

/// A member's name to the roots that make its absolute paths relative.
pub(super) type MemberRoots = HashMap<String, Vec<String>>;

/// One repository of a system: the name it is declared under and its graphify
/// output directory. Its `manifest.json` is read from there; the graph comes
/// from the merged file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemMember {
    /// The declared name: the tag of its node ids and the first segment of its files.
    pub name: String,
    /// graphify's output directory in the member (`engine::MemberGraph::out_dir`).
    pub out_dir: PathBuf,
}

/// Loads a system's merged graph and each member's `manifest.json`.
///
/// Node ids are graphify's, verbatim. A node's file and its edges' files
/// become `<name>/<path in that repository>`, using the `repo` graphify wrote
/// on the node (an edge takes its source node's repository, the target's when
/// the source is external). Manifest keys are prefixed the same way. A
/// manifest that cannot be read does not fail the load; the reasons are
/// joined in `manifest_error` (a member with none is named there), and `manifest`
/// holds the members that did load.
pub fn load_system_graph(merged_graph: &Path, members: &[SystemMember]) -> Result<Graph> {
    let bytes = fs::read(merged_graph)
        .map_err(|e| Error::InvalidGraph(format!("cannot read {}: {e}", merged_graph.display())))?;
    let doc: Value = serde_json::from_slice(&bytes)
        .map_err(|e| Error::InvalidGraph(format!("graph.json: {e}")))?;
    check_schema_version(doc.get("graph").and_then(|g| g.get("schema_version")))?;
    for (i, m) in members.iter().enumerate() {
        if members[..i].iter().any(|o| o.name == m.name) {
            return Err(Error::InvalidGraph(format!(
                "the member `{}` is named twice",
                m.name
            )));
        }
    }
    let roots: MemberRoots = members
        .iter()
        .map(|m| (m.name.clone(), roots_for(&m.out_dir)))
        .collect();
    let mut graph = Graph::from_raw(raw::read_graph(doc)?, &[], Some(&roots))?;

    let mut files = std::collections::BTreeMap::new();
    let mut errors = Vec::new();
    let mut loaded = false;
    for m in members {
        let path = m.out_dir.join("manifest.json");
        if !path.is_file() {
            errors.push(format!("{}: no manifest.json", m.name));
            continue;
        }
        let read = fs::read(&path)
            .map_err(|e| Error::InvalidGraph(format!("cannot read {}: {e}", path.display())))
            .and_then(|b| parse_manifest(&b, &roots[&m.name]));
        match read {
            Ok(one) => {
                loaded = true;
                files.extend(
                    one.files
                        .into_iter()
                        .map(|(k, v)| (format!("{}/{k}", m.name), v)),
                );
            }
            Err(e) => errors.push(format!("{}: {e}", m.name)),
        }
    }
    if loaded {
        graph.manifest = Some(Manifest { files });
    }
    if !errors.is_empty() {
        graph.manifest_error = Some(errors.join("; "));
    }
    Ok(graph)
}
