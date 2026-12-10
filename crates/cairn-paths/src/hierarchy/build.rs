//! Building the tree from file paths and `contains` / `method` / `case_of` edges.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use cairn_core::{
    CategoryCount, HierarchyId, HierarchyItem, HierarchyLevel, Node, NodeCategory, NodeId, NodeKind,
};
use cairn_graph::load::Graph;

use super::{Hierarchy, ROOT_ID, ROOT_PACKAGE_ID, Rollup};

/// A node that gets a hierarchy item: it has a file and is not external.
pub(crate) fn is_code(node: &Node) -> bool {
    node.kind != NodeKind::External && node.file.is_some()
}

/// The segments of a `/` path, without empty and `.` segments.
///
/// An absolute path keeps its leading `/` on its first segment (`/abs`), so a
/// file outside the repository never shares an item with a repository file of
/// the same relative text. `..` segments are kept as they are, for the same
/// reason.
pub(crate) fn segments(path: &str) -> Vec<&str> {
    let mut segs: Vec<&str> = path
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if path.starts_with('/')
        && let Some(first) = segs.first_mut()
    {
        // `first` is a slice of `path`; widen it back to the path's start.
        let end = first.as_ptr() as usize - path.as_ptr() as usize + first.len();
        *first = &path[..end];
    }
    segs
}

/// The line a node starts on, for ordering; unknown lines sort last.
fn line(node: &Node) -> u32 {
    node.span.map_or(u32::MAX, |s| s.start)
}

/// A directory of the file tree: subdirectories and files by name.
#[derive(Default)]
struct Dir<'g> {
    dirs: BTreeMap<&'g str, Dir<'g>>,
    /// File name to the file's path key.
    files: BTreeMap<&'g str, &'g str>,
}

struct Builder<'g> {
    graph: &'g Graph,
    packages: &'g BTreeSet<String>,
    /// Code nodes by file path key, each list sorted by id.
    files: BTreeMap<&'g str, Vec<&'g Node>>,
    /// Target node to the sources of its incoming `contains` / `method` /
    /// `case_of` edges.
    containers: HashMap<&'g NodeId, Vec<&'g NodeId>>,
    items: Vec<HierarchyItem>,
    parent: Vec<Option<usize>>,
    by_node: HashMap<NodeId, usize>,
}

pub(super) fn build(graph: &Graph, root_label: &str, packages: &BTreeSet<String>) -> Hierarchy {
    let mut files: BTreeMap<&str, Vec<&Node>> = BTreeMap::new();
    for node in graph.nodes().filter(|n| is_code(n)) {
        let file = node.file.as_deref().unwrap_or_default();
        files.entry(file).or_default().push(node);
    }
    let mut containers: HashMap<&NodeId, Vec<&NodeId>> = HashMap::new();
    for e in graph.edges() {
        if e.relation.is_containment() {
            containers.entry(&e.target).or_default().push(&e.source);
        }
    }

    // Files that normalise to the same path share one item.
    let mut tree = Dir::default();
    let mut keyed: BTreeMap<String, Vec<&Node>> = BTreeMap::new();
    let mut key_of: BTreeMap<String, &str> = BTreeMap::new();
    for (file, nodes) in &files {
        let key = path_key(file);
        keyed.entry(key.clone()).or_default().extend(nodes);
        key_of.entry(key).or_insert(file);
    }
    for nodes in keyed.values_mut() {
        nodes.sort_by(|a, b| a.id.cmp(&b.id));
    }
    // Re-key by a `&str` that lives as long as the graph: the first raw path.
    let files: BTreeMap<&str, Vec<&Node>> = keyed
        .into_iter()
        .map(|(key, nodes)| (key_of[&key], nodes))
        .collect();
    for file in files.keys() {
        let segs = file_segments(file);
        let (name, dirs) = segs.split_last().expect("at least one segment");
        let dir = dirs
            .iter()
            .fold(&mut tree, |d, s| d.dirs.entry(s).or_default());
        dir.files.insert(name, file);
    }

    let mut b = Builder {
        graph,
        packages,
        files,
        containers,
        items: Vec::new(),
        parent: Vec::new(),
        by_node: HashMap::new(),
    };
    let root = b.push(
        HierarchyId::new(ROOT_ID),
        HierarchyLevel::Repo,
        root_label.to_owned(),
        None,
        None,
    );
    // A manifest at the root makes the whole repository one package, as the
    // contract's examples show: `repo` > `pkg:.` > `mod:src`.
    let top = if packages.contains("") {
        b.push(
            HierarchyId::new(ROOT_PACKAGE_ID),
            HierarchyLevel::Package,
            root_label.to_owned(),
            Some(root),
            None,
        )
    } else {
        root
    };
    b.emit_contents(&tree, "", top, Some(""));
    b.finish()
}

/// The segments of a file path; a path with no usable segment is one segment.
fn file_segments(file: &str) -> Vec<&str> {
    let segs = segments(file);
    if segs.is_empty() { vec![file] } else { segs }
}

fn path_key(file: &str) -> String {
    file_segments(file).join("/")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

impl<'g> Builder<'g> {
    fn push(
        &mut self,
        id: HierarchyId,
        level: HierarchyLevel,
        label: String,
        parent: Option<usize>,
        node: Option<NodeId>,
    ) -> usize {
        let i = self.items.len();
        if let Some(p) = parent {
            self.items[p].children.push(id.clone());
        }
        if let Some(n) = &node {
            self.by_node.insert(n.clone(), i);
        }
        self.items.push(HierarchyItem {
            id,
            level,
            label,
            parent: parent.map(|p| self.items[p].id.clone()),
            children: Vec::new(),
            node,
            counts: Vec::new(),
        });
        self.parent.push(parent);
        i
    }

    fn is_package(&self, path: &str) -> bool {
        !path.is_empty() && self.packages.contains(path)
    }

    /// Whether `dir` holds a file outside the packages below it.
    fn has_content(&self, dir: &Dir<'g>, path: &str) -> bool {
        !dir.files.is_empty()
            || dir.dirs.iter().any(|(name, sub)| {
                let p = join(path, name);
                !self.is_package(&p) && self.has_content(sub, &p)
            })
    }

    /// The nearest packages below `dir`, in path order.
    fn packages_below<'d>(
        &self,
        dir: &'d Dir<'g>,
        path: &str,
        out: &mut Vec<(String, &'d Dir<'g>)>,
    ) {
        for (name, sub) in &dir.dirs {
            let p = join(path, name);
            if self.is_package(&p) {
                out.push((p, sub));
            } else {
                self.packages_below(sub, &p, out);
            }
        }
    }

    /// Emits what lies in `dir` under `parent`: packages, then modules, then
    /// files. `base` is the path of the package (or `""` for the repo) that
    /// `parent` stands for; a package anywhere below it, outside a nested
    /// package, is its child, so a package never sits under a module. `None`
    /// when `parent` is a module, whose packages were already placed.
    fn emit_contents(&mut self, dir: &Dir<'g>, path: &str, parent: usize, base: Option<&str>) {
        if let Some(base) = base {
            let mut packages = Vec::new();
            self.packages_below(dir, path, &mut packages);
            for (p, sub) in packages {
                let label = p
                    .strip_prefix(base)
                    .map_or(p.as_str(), |rest| rest.trim_start_matches('/'))
                    .to_owned();
                let i = self.push(
                    HierarchyId::new(format!("pkg:{p}")),
                    HierarchyLevel::Package,
                    label,
                    Some(parent),
                    None,
                );
                self.emit_contents(sub, &p, i, Some(&p));
            }
        }
        for (name, sub) in &dir.dirs {
            let p = join(path, name);
            if !self.is_package(&p) && self.has_content(sub, &p) {
                self.emit_module(name, sub, p, parent);
            }
        }
        for file in dir.files.values() {
            self.emit_file(file, parent);
        }
    }

    fn emit_module(&mut self, name: &str, mut dir: &Dir<'g>, mut path: String, parent: usize) {
        let mut label = name.to_owned();
        // A directory with no files and one subdirectory is shown as one item
        // with the subdirectory (`src/main/java`).
        while dir.files.is_empty() {
            let mut content = dir.dirs.iter().filter(|(n, sub)| {
                let p = join(&path, n);
                !self.is_package(&p) && self.has_content(sub, &p)
            });
            let (Some((sub_name, sub)), None) = (content.next(), content.next()) else {
                break;
            };
            label = format!("{label}/{sub_name}");
            path = join(&path, sub_name);
            dir = sub;
        }
        let i = self.push(
            HierarchyId::new(format!("mod:{path}")),
            HierarchyLevel::Module,
            label,
            Some(parent),
            None,
        );
        self.emit_contents(dir, &path, i, None);
    }

    fn emit_file(&mut self, file: &'g str, parent: usize) {
        let segs = file_segments(file);
        let key = segs.join("/");
        let name = *segs.last().expect("at least one segment");
        let nodes = self.files[file].clone();
        let file_node = pick_file_node(&key, &nodes);
        let fi = self.push(
            HierarchyId::new(format!("file:{key}")),
            HierarchyLevel::File,
            name.to_owned(),
            Some(parent),
            file_node.map(|n| n.id.clone()),
        );

        let symbols: Vec<&Node> = nodes
            .into_iter()
            .filter(|n| file_node.is_none_or(|f| f.id != n.id))
            .collect();
        let parents = self.symbol_parents(&symbols);
        let mut kids: HashMap<Option<&NodeId>, Vec<&Node>> = HashMap::new();
        for s in &symbols {
            kids.entry(parents[&s.id]).or_default().push(s);
        }
        for list in kids.values_mut() {
            list.sort_by(|a, b| (line(a), &a.label, &a.id).cmp(&(line(b), &b.label, &b.id)));
        }
        // Pre-order without recursion: nesting can be as deep as the graph says.
        let mut stack: Vec<(&Node, usize)> = Vec::new();
        let push_kids = |stack: &mut Vec<(&'g Node, usize)>, of: Option<&NodeId>, at: usize| {
            if let Some(list) = kids.get(&of) {
                stack.extend(list.iter().rev().map(|n| (*n, at)));
            }
        };
        push_kids(&mut stack, None, fi);
        while let Some((node, at)) = stack.pop() {
            let i = self.push(
                HierarchyId::new(format!("sym:{}", node.id)),
                HierarchyLevel::Symbol,
                node.label.clone(),
                Some(at),
                Some(node.id.clone()),
            );
            push_kids(&mut stack, Some(&node.id), i);
        }
    }

    /// The parent of each symbol of one file: the source of an incoming
    /// `contains`, `method` or `case_of` edge from another symbol of the same file (the
    /// earliest line, then the smallest id), else `None` for the file itself.
    /// Cycles are cut where they are found, walking the symbols in id order.
    fn symbol_parents(&self, symbols: &[&'g Node]) -> HashMap<&'g NodeId, Option<&'g NodeId>> {
        let by_id: HashMap<&NodeId, &Node> = symbols.iter().map(|n| (&n.id, *n)).collect();
        let mut parent: HashMap<&NodeId, Option<&NodeId>> = symbols
            .iter()
            .map(|n| {
                let p = self
                    .containers
                    .get(&n.id)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|s| **s != n.id)
                    .filter_map(|s| by_id.get(s).copied())
                    .min_by(|a, b| (line(a), &a.id).cmp(&(line(b), &b.id)))
                    .map(|p| &p.id);
                (&n.id, p)
            })
            .collect();
        for s in symbols {
            let mut seen = HashSet::new();
            let mut at = parent[&s.id];
            while let Some(p) = at {
                if p == &s.id {
                    parent.insert(&s.id, None);
                    break;
                }
                if !seen.insert(p) {
                    break; // a cycle above; cut when one of its members is walked
                }
                at = parent[p];
            }
        }
        parent
    }

    fn finish(self) -> Hierarchy {
        let Builder {
            graph,
            items,
            parent,
            by_node,
            ..
        } = self;
        let mut items = items;
        count_categories(&mut items, &parent, graph);
        let n = items.len();
        let mut depth = vec![0usize; n];
        for i in 1..n {
            depth[i] = parent[i].map_or(0, |p| depth[p] + 1);
        }
        let mut end: Vec<usize> = (1..=n).collect();
        let mut sizes: Vec<u32> = items
            .iter()
            .map(|it| u32::from(it.node.is_some()))
            .collect();
        for i in (1..n).rev() {
            if let Some(p) = parent[i] {
                end[p] = end[p].max(end[i]);
                sizes[p] = sizes[p].saturating_add(sizes[i]);
            }
        }

        let mut rollups: BTreeMap<usize, Rollup<usize>> = BTreeMap::new();
        for e in graph.edges() {
            let (Some(&a), Some(&b)) = (by_node.get(&e.source), by_node.get(&e.target)) else {
                continue;
            };
            if let Some((lca, ca, cb)) = split_at_lca(&parent, &depth, a, b) {
                rollups.entry(lca).or_insert_with(Rollup::new).add(
                    ca,
                    cb,
                    &e.relation,
                    e.confidence,
                );
            }
        }
        let mut links = vec![Vec::new(); n];
        for (at, rollup) in rollups {
            links[at] = rollup.into_links(|k| items[k].id.clone());
        }

        let index = items
            .iter()
            .enumerate()
            .map(|(i, it)| (it.id.clone(), i))
            .collect();
        Hierarchy {
            items,
            parent,
            end,
            sizes,
            links,
            index,
            by_node,
        }
    }
}

/// The graph node that stands for the file at `path`: kind `File`, or labelled
/// as graphify labels its file nodes (the file name, or a path suffix of it
/// when the file is nested or its name repeats); line 1 first, then the
/// smallest id. `nodes` is sorted by id.
fn pick_file_node<'g>(path: &str, nodes: &[&'g Node]) -> Option<&'g Node> {
    nodes
        .iter()
        .copied()
        .filter(|n| n.kind == NodeKind::File || cairn_core::labels_file(&n.label, path))
        .min_by_key(|n| (n.kind != NodeKind::File, line(n) != 1))
}

/// For items `a` and `b`, their lowest common ancestor and the two children of
/// it that hold `a` and `b`. `None` when `a == b` or one holds the other.
fn split_at_lca(
    parent: &[Option<usize>],
    depth: &[usize],
    a: usize,
    b: usize,
) -> Option<(usize, usize, usize)> {
    let (mut x, mut y) = (a, b);
    let (mut cx, mut cy) = (None, None);
    while depth[x] > depth[y] {
        cx = Some(x);
        x = parent[x]?;
    }
    while depth[y] > depth[x] {
        cy = Some(y);
        y = parent[y]?;
    }
    while x != y {
        cx = Some(x);
        cy = Some(y);
        x = parent[x]?;
        y = parent[y]?;
    }
    Some((x, cx?, cy?))
}

/// Every category, in the order of [`NodeCategory`].
const CATEGORIES: [NodeCategory; 6] = [
    NodeCategory::Code,
    NodeCategory::Config,
    NodeCategory::Docs,
    NodeCategory::Infra,
    NodeCategory::Data,
    NodeCategory::Test,
];

/// Fills `counts` of every item: its own file or symbol plus everything below.
/// A file's category comes from its path, as enrichment sets it, so the
/// counts do not depend on whether the graph's nodes were enriched.
fn count_categories(items: &mut [HierarchyItem], parent: &[Option<usize>], graph: &Graph) {
    let mut totals = vec![[(0u32, 0u32); CATEGORIES.len()]; items.len()];
    for (i, item) in items.iter().enumerate() {
        let path = match item.level {
            HierarchyLevel::File => item.id.as_str().strip_prefix("file:").map(str::to_owned),
            HierarchyLevel::Symbol => item
                .node
                .as_ref()
                .and_then(|n| graph.node(n))
                .and_then(|n| n.file.clone()),
            _ => None,
        };
        let Some(path) = path else { continue };
        let category = cairn_enrich::classify(&path);
        let Some(at) = CATEGORIES.iter().position(|c| *c == category) else {
            continue;
        };
        let slot = &mut totals[i][at];
        if item.level == HierarchyLevel::File {
            slot.0 = 1;
        } else {
            slot.1 = 1;
        }
    }
    // A parent comes before its children, so one pass from the end rolls up.
    for i in (1..items.len()).rev() {
        if let Some(p) = parent[i] {
            let row = totals[i];
            for (slot, (f, s)) in totals[p].iter_mut().zip(row) {
                slot.0 = slot.0.saturating_add(f);
                slot.1 = slot.1.saturating_add(s);
            }
        }
    }
    for (item, t) in items.iter_mut().zip(totals) {
        item.counts = CATEGORIES
            .iter()
            .zip(t)
            .filter(|(_, (f, s))| f + s > 0)
            .map(|(&category, (files, symbols))| CategoryCount {
                category,
                files,
                symbols,
            })
            .collect();
    }
}
