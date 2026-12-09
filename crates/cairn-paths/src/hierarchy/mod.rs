//! The readable tree over the graph: repo, package, module, file, symbol.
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
//! Packages sit under the repository or under the package that holds them,
//! never under a module, labelled with their path from there
//! (`crates/cairn-core`). The output never depends on the order of
//! the nodes and edges in `graph.json`.

mod build;
mod packages;
mod rollup;

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use cairn_core::api::HierarchyView;
use cairn_core::{HierarchyId, HierarchyItem, Link, NodeId};
use cairn_graph::load::Graph;

pub use packages::{PACKAGE_MANIFESTS, detect_packages};
pub(crate) use rollup::Rollup;

/// The id of the repository root item.
pub const ROOT_ID: &str = "repo";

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

    /// The repository root item.
    pub fn root(&self) -> &HierarchyItem {
        &self.items[0]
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

    pub(crate) fn child_indices(&self, i: usize) -> Vec<usize> {
        self.items[i]
            .children
            .iter()
            .filter_map(|c| self.index_of(c))
            .collect()
    }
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
