//! Package detection from manifest paths.

use std::collections::BTreeSet;
use std::path::Path;

use cairn_graph::load::{Graph, SourceRoots};

use super::build::{inner_file, is_code, placed_repo, segments};
use super::members_of;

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
///
/// Given a system's merged graph, this is [`detect_packages_in`] with one
/// root: only the manifests the graph names, with the member's name in front.
pub fn detect_packages(graph: &Graph, repo_root: Option<&Path>) -> BTreeSet<String> {
    let roots = repo_root.map(SourceRoots::single);
    detect_packages_in(graph, roots.as_ref())
}

/// [`detect_packages`] over the roots of one repository or of a system.
///
/// For a node of a system ([`Graph::repo_of`]) the manifest is looked for
/// with the node's path inside its repository, under the root `roots` gives
/// that repository, and the directory is returned with the repository's
/// name in front (`core`, `core/crates/x`), as the system's files are named.
/// A node of a system that is in no repository, or in one that is not a
/// member of system `roots` or is not one plain path segment, is skipped,
/// as it has no item. For a node
/// of one repository this is [`detect_packages`] with the single root.
pub fn detect_packages_in(graph: &Graph, roots: Option<&SourceRoots>) -> BTreeSet<String> {
    let single = roots.and_then(|r| {
        r.roots()
            .into_iter()
            .find_map(|(name, root)| name.is_none().then_some(root))
    });
    // A system's graph puts its nodes in repositories; one that is in none
    // has no item in its tree, and its path is not a repository's path.
    let system = roots.is_some_and(SourceRoots::is_system)
        || graph.nodes().any(|n| graph.repo_of(&n.id).is_some());
    let members = members_of(roots);
    let mut found = BTreeSet::new();
    let mut checked = BTreeSet::new();
    for node in graph.nodes() {
        let Some(file) = node.file.as_deref() else {
            continue;
        };
        let repo = placed_repo(graph, &node.id, members.as_ref());
        if repo.is_none() && system {
            continue;
        }
        let (file, root) = match repo {
            Some(r) => (
                inner_file(graph, node),
                roots.and_then(|roots| roots.root_of(r)),
            ),
            None => (file, single),
        };
        let prefixed = |dir: String| match repo {
            Some(r) if dir.is_empty() => r.to_owned(),
            Some(r) => format!("{r}/{dir}"),
            None => dir,
        };
        let segs = segments(file);
        let Some((name, dir)) = segs.split_last() else {
            continue;
        };
        if PACKAGE_MANIFESTS.contains(name) {
            found.insert(prefixed(dir.join("/")));
        }
        let Some(root) = root else {
            continue;
        };
        let outside = file.starts_with('/')
            || Path::new(file).is_absolute()
            || segs.iter().any(|s| *s == ".." || s.contains(':'));
        if !is_code(node) || outside {
            continue;
        }
        for depth in 0..=dir.len() {
            let rel = prefixed(dir[..depth].join("/"));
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
