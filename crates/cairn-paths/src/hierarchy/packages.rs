//! Package detection from manifest paths.

use std::collections::BTreeSet;
use std::path::Path;

use cairn_graph::load::Graph;

use super::build::{is_code, segments};

/// The file names that make their directory a package.
pub const PACKAGE_MANIFESTS: [&str; 3] = ["Cargo.toml", "pyproject.toml", "package.json"];

/// The directories that hold a package manifest ([`PACKAGE_MANIFESTS`]), as
/// repo-relative paths with `/` between segments; `""` is the root.
///
/// A directory counts when a graph node's `file` is a manifest in it, or, when
/// `repo_root` is given, when a manifest exists on disk in a directory that
/// holds a code file or one of its ancestors. Nothing else is read: there is no
/// directory walk, and a path that is absolute, names a drive (`C:`) or climbs
/// out with `..` is not looked up on disk.
pub fn detect_packages(graph: &Graph, repo_root: Option<&Path>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut checked = BTreeSet::new();
    for node in graph.nodes() {
        let Some(file) = node.file.as_deref() else {
            continue;
        };
        let segs = segments(file);
        let Some((name, dir)) = segs.split_last() else {
            continue;
        };
        if PACKAGE_MANIFESTS.contains(name) {
            found.insert(dir.join("/"));
        }
        let Some(root) = repo_root else {
            continue;
        };
        let outside = file.starts_with('/')
            || Path::new(file).is_absolute()
            || segs.iter().any(|s| *s == ".." || s.contains(':'));
        if !is_code(node) || outside {
            continue;
        }
        for depth in 0..=dir.len() {
            let rel = dir[..depth].join("/");
            if !checked.insert(rel.clone()) {
                continue;
            }
            let path = dir[..depth]
                .iter()
                .fold(root.to_path_buf(), |p, s| p.join(s));
            if PACKAGE_MANIFESTS.iter().any(|m| path.join(m).is_file()) {
                found.insert(rel);
            }
        }
    }
    found
}
