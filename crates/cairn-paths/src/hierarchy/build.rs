//! Building the tree from file paths and `contains` / `method` / `case_of` edges.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use cairn_core::{
    CategoryCount, HierarchyId, HierarchyItem, HierarchyLevel, Node, NodeCategory, NodeId, NodeKind,
};
use cairn_graph::load::Graph;

use super::{Hierarchy, ROOT_ID, ROOT_PACKAGE_ID, Rollup, SYSTEM_ID, repo_item_id};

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
    /// Target node to the sources of its incoming `contains` / `method` /
    /// `case_of` edges.
    containers: HashMap<&'g NodeId, Vec<&'g NodeId>>,
    items: Vec<HierarchyItem>,
    parent: Vec<Option<usize>>,
    by_node: HashMap<NodeId, usize>,
    /// Each item's path inside its repository: the directory of a package
    /// (`""` at the repository's root) or a module, the path of a file, the
    /// file of a symbol (what its category is read from). `None` for the
    /// system and repository items.
    paths: Vec<Option<String>>,
    /// The repository items of a system, with their names.
    repos: Vec<(usize, String)>,
}

/// One repository being emitted: its code nodes by file, its packages, and
/// the prefix of its ids.
struct Repo<'g, 'p> {
    /// `""` for one repository; the member's name in a system. Paths in
    /// `files` and `packages` are inside the repository; ids add the prefix.
    prefix: &'p str,
    packages: &'p BTreeSet<String>,
    /// Code nodes by file path key, each list sorted by id.
    files: BTreeMap<&'g str, Vec<&'g Node>>,
}

impl Repo<'_, '_> {
    /// A path inside the repository as ids name it.
    fn full(&self, path: &str) -> String {
        join(self.prefix, path)
    }

    fn is_package(&self, path: &str) -> bool {
        !path.is_empty() && self.packages.contains(path)
    }

    /// Whether `dir` holds a file outside the packages below it.
    fn has_content(&self, dir: &Dir<'_>, path: &str) -> bool {
        !dir.files.is_empty()
            || dir.dirs.iter().any(|(name, sub)| {
                let p = join(path, name);
                !self.is_package(&p) && self.has_content(sub, &p)
            })
    }

    /// The nearest packages below `dir`, in path order.
    fn packages_below<'d, 'x>(
        &self,
        dir: &'d Dir<'x>,
        path: &str,
        out: &mut Vec<(String, &'d Dir<'x>)>,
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
}

pub(super) fn build(graph: &Graph, root_label: &str, packages: &BTreeSet<String>) -> Hierarchy {
    let mut b = Builder::new(graph);
    let root = b.push(
        HierarchyId::new(ROOT_ID),
        HierarchyLevel::Repo,
        root_label.to_owned(),
        None,
        None,
    );
    let nodes = graph
        .nodes()
        .filter(|n| is_code(n))
        .map(|n| (n.file.as_deref().unwrap_or_default(), n));
    b.emit_repo(root, "", root_label, packages, nodes);
    b.finish()
}

/// The tree of a system: the system item, one item per repository in name
/// order, and under each what [`build`] makes for that repository.
///
/// `packages` maps a repository's name to its package directories, inside
/// the repository (`""` for its root). A repository is every name in
/// `members` that is one plain path segment, and every repository the graph
/// puts a code node in that [`placed_repo`] accepts.
pub(super) fn build_system(
    graph: &Graph,
    label: &str,
    members: Option<&BTreeSet<String>>,
    packages: &BTreeMap<String, BTreeSet<String>>,
) -> Hierarchy {
    let mut by_repo: BTreeMap<&str, Vec<(&str, &Node)>> = members
        .into_iter()
        .flatten()
        .filter(|m| is_plain_name(m))
        .map(|m| (m.as_str(), Vec::new()))
        .collect();
    for node in graph.nodes().filter(|n| is_code(n)) {
        // A node in no repository has no place in the tree.
        let Some(repo) = placed_repo(graph, &node.id, members) else {
            continue;
        };
        by_repo
            .entry(repo)
            .or_default()
            .push((inner_file(graph, node), node));
    }
    let none = BTreeSet::new();
    let mut b = Builder::new(graph);
    let root = b.push(
        HierarchyId::new(SYSTEM_ID),
        HierarchyLevel::System,
        label.to_owned(),
        None,
        None,
    );
    for (name, nodes) in by_repo {
        let at = b.push(
            repo_item_id(name),
            HierarchyLevel::Repo,
            name.to_owned(),
            Some(root),
            None,
        );
        b.repos.push((at, name.to_owned()));
        let packages = packages.get(name).unwrap_or(&none);
        b.emit_repo(at, name, name, packages, nodes);
    }
    b.finish()
}

/// The repository a node of a system is placed in: [`Graph::repo_of`], when
/// it is one plain path segment and, when the system's members are known,
/// one of them. The name is the first segment of every id below it, so a
/// name with a `/` (`a/b`) could give two items one id.
pub(crate) fn placed_repo<'g>(
    graph: &'g Graph,
    id: &NodeId,
    members: Option<&BTreeSet<String>>,
) -> Option<&'g str> {
    let repo = graph.repo_of(id)?;
    (is_plain_name(repo) && members.is_none_or(|m| m.contains(repo))).then_some(repo)
}

/// Whether a repository name is one plain path segment. The full rule for a
/// member's name is the config's; this is what keeps ids apart.
fn is_plain_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\'])
}

/// A code node's file inside its repository: [`Graph::file_in_repo`], or the
/// node's file when that is not under the repository's name.
pub(crate) fn inner_file<'g>(graph: &'g Graph, node: &'g Node) -> &'g str {
    graph
        .file_in_repo(&node.id)
        .filter(|f| !f.is_empty())
        .or(node.file.as_deref())
        .unwrap_or_default()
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
    fn new(graph: &'g Graph) -> Self {
        let mut containers: HashMap<&NodeId, Vec<&NodeId>> = HashMap::new();
        for e in graph.edges() {
            if e.relation.is_containment() {
                containers.entry(&e.target).or_default().push(&e.source);
            }
        }
        Self {
            graph,
            containers,
            items: Vec::new(),
            parent: Vec::new(),
            by_node: HashMap::new(),
            paths: Vec::new(),
            repos: Vec::new(),
        }
    }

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
        self.paths.push(None);
        i
    }

    /// Emits one repository under `at`: its root package, if it has one, then
    /// its packages, modules and files. `nodes` are its code nodes with their
    /// files inside the repository; `prefix` and `label` are `""` and the
    /// root's label for one repository, the member's name in a system.
    fn emit_repo(
        &mut self,
        at: usize,
        prefix: &str,
        label: &str,
        packages: &BTreeSet<String>,
        nodes: impl IntoIterator<Item = (&'g str, &'g Node)>,
    ) {
        let mut files: BTreeMap<&str, Vec<&Node>> = BTreeMap::new();
        for (file, node) in nodes {
            files.entry(file).or_default().push(node);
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
        let repo = Repo {
            prefix,
            packages,
            files,
        };
        // A manifest at the root makes the whole repository one package, as the
        // contract's examples show: `repo` > `pkg:.` > `mod:src`.
        let top = if packages.contains("") {
            let id = if prefix.is_empty() {
                ROOT_PACKAGE_ID.to_owned()
            } else {
                format!("pkg:{prefix}")
            };
            let i = self.push(
                HierarchyId::new(id),
                HierarchyLevel::Package,
                label.to_owned(),
                Some(at),
                None,
            );
            self.paths[i] = Some(String::new());
            i
        } else {
            at
        };
        self.emit_contents(&repo, &tree, "", top, Some(""));
    }

    /// Emits what lies in `dir` under `parent`: packages, then modules, then
    /// files. `base` is the path of the package (or `""` for the repo) that
    /// `parent` stands for; a package anywhere below it, outside a nested
    /// package, is its child, so a package never sits under a module. `None`
    /// when `parent` is a module, whose packages were already placed.
    fn emit_contents(
        &mut self,
        repo: &Repo<'g, '_>,
        dir: &Dir<'g>,
        path: &str,
        parent: usize,
        base: Option<&str>,
    ) {
        if let Some(base) = base {
            let mut packages = Vec::new();
            repo.packages_below(dir, path, &mut packages);
            for (p, sub) in packages {
                let label = p
                    .strip_prefix(base)
                    .map_or(p.as_str(), |rest| rest.trim_start_matches('/'))
                    .to_owned();
                let i = self.push(
                    HierarchyId::new(format!("pkg:{}", repo.full(&p))),
                    HierarchyLevel::Package,
                    label,
                    Some(parent),
                    None,
                );
                self.paths[i] = Some(p.clone());
                self.emit_contents(repo, sub, &p, i, Some(&p));
            }
        }
        for (name, sub) in &dir.dirs {
            let p = join(path, name);
            if !repo.is_package(&p) && repo.has_content(sub, &p) {
                self.emit_module(repo, name, sub, p, parent);
            }
        }
        for file in dir.files.values() {
            self.emit_file(repo, file, parent);
        }
    }

    fn emit_module(
        &mut self,
        repo: &Repo<'g, '_>,
        name: &str,
        mut dir: &Dir<'g>,
        mut path: String,
        parent: usize,
    ) {
        let mut label = name.to_owned();
        // A directory with no files and one subdirectory is shown as one item
        // with the subdirectory (`src/main/java`).
        while dir.files.is_empty() {
            let mut content = dir.dirs.iter().filter(|(n, sub)| {
                let p = join(&path, n);
                !repo.is_package(&p) && repo.has_content(sub, &p)
            });
            let (Some((sub_name, sub)), None) = (content.next(), content.next()) else {
                break;
            };
            label = format!("{label}/{sub_name}");
            path = join(&path, sub_name);
            dir = sub;
        }
        let i = self.push(
            HierarchyId::new(format!("mod:{}", repo.full(&path))),
            HierarchyLevel::Module,
            label,
            Some(parent),
            None,
        );
        self.paths[i] = Some(path.clone());
        self.emit_contents(repo, dir, &path, i, None);
    }

    fn emit_file(&mut self, repo: &Repo<'g, '_>, file: &'g str, parent: usize) {
        let segs = file_segments(file);
        let key = segs.join("/");
        let name = *segs.last().expect("at least one segment");
        let nodes = repo.files[file].clone();
        let file_node = pick_file_node(&key, &nodes);
        let fi = self.push(
            HierarchyId::new(format!("file:{}", repo.full(&key))),
            HierarchyLevel::File,
            name.to_owned(),
            Some(parent),
            file_node.map(|n| n.id.clone()),
        );
        self.paths[fi] = Some(key);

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
            // One repository reads the node's file as it is; a member of a
            // system reads it inside the member.
            self.paths[i] = if repo.prefix.is_empty() {
                node.file.clone()
            } else {
                Some(inner_file(self.graph, node).to_owned())
            };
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
            paths,
            repos,
            ..
        } = self;
        let mut items = items;
        count_categories(&mut items, &parent, &paths);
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
            repos,
            paths,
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
/// A file's category comes from its path inside its repository (`paths`),
/// as enrichment sets it, so the counts do not depend on whether the graph's
/// nodes were enriched, nor on a member's name.
fn count_categories(
    items: &mut [HierarchyItem],
    parent: &[Option<usize>],
    paths: &[Option<String>],
) {
    let mut totals = vec![[(0u32, 0u32); CATEGORIES.len()]; items.len()];
    for (i, item) in items.iter().enumerate() {
        let path = match item.level {
            HierarchyLevel::File | HierarchyLevel::Symbol => paths[i].as_deref(),
            _ => None,
        };
        let Some(path) = path else { continue };
        let category = cairn_enrich::classify(path);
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
