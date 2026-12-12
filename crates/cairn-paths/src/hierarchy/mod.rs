//! The readable tree over the graph: repo, package, module, file, symbol; in
//! a system, a system item above one item per repository.
//!
//! ```no_run
//! # use cairn_paths::hierarchy::Hierarchy;
//! # use cairn_core::HierarchyId;
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("repo/graphify-out"))?;
//! let tree = Hierarchy::build(&graph, Some(std::path::Path::new("repo")));
//! let view = tree.view(&HierarchyId::new("repo"), &graph).expect("the root exists");
//! println!("{} children, {} links", view.children.len(), view.links.len());
//! # Ok::<(), cairn_core::Error>(())
//! ```
//!
//! Every *code node* (a node with a `file` that is not
//! [`NodeKind::External`](cairn_core::NodeKind::External)) has exactly one item,
//! so exactly one path from the root. External names have none.
//!
//! Ids are built from paths and graphify's node ids only, so they stay the same
//! while the code is unchanged: `repo`, `pkg:<dir>` (`pkg:.` for a manifest at
//! the root), `mod:<dir>`, `file:<path>` and `sym:<node id>`.
//!
//! In a system ([`Hierarchy::build_system`]) the root is `system`, its
//! children are `repo:<name>`, one per repository in name order, and below
//! each the tree is what one repository gets, with ids over the prefixed paths
//! and node ids: `pkg:core` (the package at the member's root), `mod:core/src`,
//! `file:core/src/lib.rs`, `sym:core::src_lib`. Which repository a node is in
//! is asked of the graph ([`Graph::repo_of`]), never read from an id.
//!
//! Packages sit under the repository or under the package that holds them,
//! never under a module, labelled with their path from there
//! (`crates/cairn-core`). The output never depends on the order of
//! the nodes and edges in `graph.json`.

mod build;
mod packages;
mod rollup;

#[cfg(test)]
mod system_tests;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use cairn_core::api::HierarchyView;
use cairn_core::{HierarchyId, HierarchyItem, HierarchyLevel, Link, NodeId};
use cairn_graph::load::{Graph, SourceRoots};

pub use packages::{PACKAGE_MANIFESTS, detect_packages, detect_packages_in};
pub(crate) use rollup::Rollup;

/// The id of the repository root item.
pub const ROOT_ID: &str = "repo";

/// The id of the root item of a system.
pub const SYSTEM_ID: &str = "system";

/// What the id of a repository item of a system starts with: `repo:<name>`.
pub const REPO_ID_PREFIX: &str = "repo:";

/// The id of the item of the repository `name` of a system: `repo:<name>`.
pub fn repo_item_id(name: &str) -> HierarchyId {
    HierarchyId::new(format!("{REPO_ID_PREFIX}{name}"))
}

/// The id of the package item for a manifest at the repository root.
pub const ROOT_PACKAGE_ID: &str = "pkg:.";

/// The label of the root when the repository's directory name is unknown.
pub const DEFAULT_ROOT_LABEL: &str = "repository";

/// The hierarchy of one graph, with lookups by id and by node.
///
/// Items are stored in pre-order (a parent before its children, children in
/// display order), so the items below one item are a contiguous run.
#[derive(Debug, Clone)]
pub struct Hierarchy {
    items: Vec<HierarchyItem>,
    parent: Vec<Option<usize>>,
    /// One past the last item of each item's subtree, in `items`.
    end: Vec<usize>,
    /// Code nodes in each item's subtree, its own node included.
    sizes: Vec<u32>,
    links: Vec<Vec<Link<HierarchyId>>>,
    index: HashMap<HierarchyId, usize>,
    by_node: HashMap<NodeId, usize>,
    /// The repository items of a system, in display order, with their
    /// names. Empty for one repository.
    repos: Vec<(usize, String)>,
    /// Each item's path inside its repository (see `build::Builder`).
    paths: Vec<Option<String>>,
}

impl Hierarchy {
    /// Builds the hierarchy of `graph`.
    ///
    /// `repo_root`, when given, names the root item after the directory and is
    /// searched for package manifests (see [`detect_packages`]).
    pub fn build(graph: &Graph, repo_root: Option<&Path>) -> Self {
        let label = repo_root
            .and_then(root_label)
            .unwrap_or_else(|| DEFAULT_ROOT_LABEL.to_owned());
        let packages = detect_packages(graph, repo_root);
        Self::build_with_packages(graph, &label, &packages)
    }

    /// Builds the hierarchy of `graph` with the package directories given:
    /// repo-relative paths with `/` between segments, `""` for the root.
    /// `root_label` is the label of the root item, and of the root package.
    pub fn build_with_packages(
        graph: &Graph,
        root_label: &str,
        package_dirs: &BTreeSet<String>,
    ) -> Self {
        build::build(graph, root_label, package_dirs)
    }

    /// Builds the hierarchy of a system's merged graph: the `system` item,
    /// labelled `label`, then one `repo:<name>` item per repository, in name
    /// order, each holding what [`Hierarchy::build`] makes for that repository.
    ///
    /// The repositories are the members of `roots`, when it is a system, and
    /// the repositories [`Graph::repo_of`] names for code nodes. A name must be
    /// one plain path segment and, when `roots` is a system, a member: a code
    /// node in any other repository, or in none, gets no item, like an
    /// external name (and so no area). Package manifests are looked up under
    /// each member's own root ([`detect_packages_in`]). The output does not
    /// depend on the order of the members in `roots`.
    pub fn build_system(graph: &Graph, label: &str, roots: Option<&SourceRoots>) -> Self {
        let members = members_of(roots);
        let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for dir in detect_packages_in(graph, roots) {
            let (name, inner) = dir.split_once('/').unwrap_or((dir.as_str(), ""));
            packages
                .entry(name.to_owned())
                .or_default()
                .insert(inner.to_owned());
        }
        build::build_system(graph, label, members.as_ref(), &packages)
    }

    /// The root item: the repository, or the system.
    pub fn root(&self) -> &HierarchyItem {
        &self.items[0]
    }

    /// Whether this is the tree of a system: its root is at level
    /// [`HierarchyLevel::System`].
    pub fn is_system(&self) -> bool {
        self.items[0].level == HierarchyLevel::System
    }

    /// The repository items of a system, in display order: the children of
    /// the root. Empty for one repository.
    pub fn repos(&self) -> Vec<&HierarchyItem> {
        self.repos.iter().map(|(i, _)| &self.items[*i]).collect()
    }

    /// The repository item an item lies in, the item itself for a
    /// repository item. For one repository that is the root. `None` for the
    /// system item and an unknown id.
    pub fn repo_of(&self, id: &HierarchyId) -> Option<&HierarchyItem> {
        let i = *self.index.get(id)?;
        self.repo_at(i).map(|r| &self.items[r])
    }

    /// The item with this id.
    pub fn get(&self, id: &HierarchyId) -> Option<&HierarchyItem> {
        self.index.get(id).map(|&i| &self.items[i])
    }

    /// Every item, in pre-order: the root first, a parent before its children.
    pub fn items(&self) -> impl ExactSizeIterator<Item = &HierarchyItem> {
        self.items.iter()
    }

    /// The number of items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Always `false`: there is at least the root.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The direct children of an item, in display order. Empty for an unknown id.
    pub fn children(&self, id: &HierarchyId) -> Vec<&HierarchyItem> {
        self.get(id)
            .map(|item| item.children.iter().filter_map(|c| self.get(c)).collect())
            .unwrap_or_default()
    }

    /// The item above this one. `None` for the root and for an unknown id.
    pub fn parent(&self, id: &HierarchyId) -> Option<&HierarchyItem> {
        let i = *self.index.get(id)?;
        self.parent[i].map(|p| &self.items[p])
    }

    /// The items from the root down to this one, which comes last; the shape
    /// of `NodeDetail.ancestors`. Empty for an unknown id.
    pub fn ancestors(&self, id: &HierarchyId) -> Vec<&HierarchyItem> {
        let Some(&i) = self.index.get(id) else {
            return Vec::new();
        };
        let mut chain: Vec<&HierarchyItem> = std::iter::successors(Some(i), |&j| self.parent[j])
            .map(|j| &self.items[j])
            .collect();
        chain.reverse();
        chain
    }

    /// The item that stands for a node. `None` for a node outside the
    /// hierarchy, such as an external name.
    pub fn item_of_node(&self, node: &NodeId) -> Option<&HierarchyItem> {
        self.by_node.get(node).map(|&i| &self.items[i])
    }

    /// How many code nodes lie in the item's subtree, its own node included.
    /// 0 for an unknown id.
    pub fn size(&self, id: &HierarchyId) -> u32 {
        self.index.get(id).map_or(0, |&i| self.sizes[i])
    }

    /// The graph nodes in the item's subtree, its own node included, in
    /// pre-order. Empty for an unknown id.
    pub fn nodes_under(&self, id: &HierarchyId) -> Vec<&NodeId> {
        let Some(&i) = self.index.get(id) else {
            return Vec::new();
        };
        self.items[i..self.end[i]]
            .iter()
            .filter_map(|item| item.node.as_ref())
            .collect()
    }

    /// The graph edges between the item's children, rolled up: one link for
    /// each source child, target child and relation, with the count and the
    /// weakest confidence. Sorted by source, then target in display order, then
    /// relation. Empty for an unknown id or a leaf.
    ///
    /// Each graph edge is counted at exactly one item: the lowest one that
    /// holds both ends in two different children. An edge between an item and
    /// its own descendant, a self loop and an edge to an external name are
    /// links nowhere.
    pub fn links_at(&self, id: &HierarchyId) -> &[Link<HierarchyId>] {
        self.index
            .get(id)
            .map_or(&[], |&i| self.links[i].as_slice())
    }

    /// The `getHierarchy` answer for one item: the item, its children, the
    /// links between them, and each node they name, once. `None` for an
    /// unknown id.
    pub fn view(&self, id: &HierarchyId, graph: &Graph) -> Option<HierarchyView> {
        let item = self.get(id)?.clone();
        let children: Vec<HierarchyItem> = self.children(id).into_iter().cloned().collect();
        let mut seen = HashSet::new();
        let nodes = std::iter::once(&item)
            .chain(&children)
            .filter_map(|i| i.node.as_ref())
            .filter(|n| seen.insert(*n))
            .filter_map(|n| graph.node(n).cloned())
            .collect();
        Some(HierarchyView {
            links: self.links_at(id).to_vec(),
            item,
            children,
            nodes,
        })
    }

    pub(crate) fn index_of(&self, id: &HierarchyId) -> Option<usize> {
        self.index.get(id).copied()
    }

    pub(crate) fn node_index(&self, node: &NodeId) -> Option<usize> {
        self.by_node.get(node).copied()
    }

    pub(crate) fn item_at(&self, i: usize) -> &HierarchyItem {
        &self.items[i]
    }

    pub(crate) fn parent_at(&self, i: usize) -> Option<usize> {
        self.parent[i]
    }

    pub(crate) fn size_at(&self, i: usize) -> u32 {
        self.sizes[i]
    }

    pub(crate) fn subtree_end(&self, i: usize) -> usize {
        self.end[i]
    }

    /// The index of the repository item that item `i` lies in: the root for
    /// one repository, `None` for the system item.
    pub(crate) fn repo_at(&self, i: usize) -> Option<usize> {
        if !self.is_system() {
            return Some(0);
        }
        self.system_repo(i).map(|(r, _)| *r)
    }

    /// The repository item of a system that item `i` lies in, with its name.
    fn system_repo(&self, i: usize) -> Option<&(usize, String)> {
        // Repository items are siblings in pre-order: the last that starts at
        // or before `i` holds it, if its subtree reaches `i`.
        let k = self.repos.partition_point(|(r, _)| *r <= i);
        let entry = self.repos.get(k.checked_sub(1)?)?;
        (i < self.end[entry.0]).then_some(entry)
    }

    /// Item `i`'s path inside its repository: the directory of a package
    /// (`""` at the repository's root) or a module, the path of a file, the
    /// file of a symbol. `None` for the system and repository items.
    pub(crate) fn path_at(&self, i: usize) -> Option<&str> {
        self.paths[i].as_deref()
    }

    /// Whether item `i` is the package at its repository's root: `pkg:.`
    /// for one repository, `pkg:<name>` in a system.
    pub(crate) fn is_root_package_at(&self, i: usize) -> bool {
        self.items[i].level == HierarchyLevel::Package && self.path_at(i) == Some("")
    }

    /// Whether an item is the system, a repository, or a repository's root
    /// package: items that name nothing inside a repository.
    pub(crate) fn is_top(&self, item: &HierarchyItem) -> bool {
        matches!(item.level, HierarchyLevel::System | HierarchyLevel::Repo)
            || self
                .index_of(&item.id)
                .is_some_and(|i| self.is_root_package_at(i))
    }

    pub(crate) fn child_indices(&self, i: usize) -> Vec<usize> {
        self.items[i]
            .children
            .iter()
            .filter_map(|c| self.index_of(c))
            .collect()
    }
}

/// The names of the members of a system's roots; `None` for no roots or one
/// repository's.
pub(crate) fn members_of(roots: Option<&SourceRoots>) -> Option<BTreeSet<String>> {
    let roots = roots.filter(|r| r.is_system())?;
    Some(
        roots
            .roots()
            .into_iter()
            .filter_map(|(n, _)| n)
            .map(str::to_owned)
            .collect(),
    )
}

/// The directory name of the repository root, if it has one.
fn root_label(root: &Path) -> Option<String> {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .or_else(|| {
            root.canonicalize()
                .ok()?
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })?;
    (!name.is_empty()).then_some(name)
}
