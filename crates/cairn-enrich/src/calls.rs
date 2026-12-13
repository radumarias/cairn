//! Calls graphify misses, resolved from the Rust source.
//!
//! graphify 0.9.128 writes a `calls` edge for a plain function call but none
//! for a method called on a value (`svc.create(..)`, `self.store.save(..)`) or
//! for a function called through a type (`MemoryStore::empty()`) or through a
//! module path (`commands::serve::run()`). [`infer`]
//! reads each Rust file's [`call_sites`](crate::lang::rust::call_sites) and
//! resolves them against the graph's `method` and `implements` edges.
//!
//! Every edge it returns is a `calls` edge, [`Confidence::Inferred`], with a
//! `context` that starts with [`CONTEXT_PREFIX`], so it can be told apart from
//! graphify's own:
//!
//! | Receiver | Target | Score |
//! | --- | --- | --- |
//! | a type in the repository | that type's method of the name, or else the method of a trait the type implements | [`SCORE_TYPED`] when one method fits, [`SCORE_BY_NAME`] each when several do |
//! | a generic or `dyn` bounded by a trait | the method of each type that implements the trait, plus the trait's own method when some implementer has none of that name | as above |
//! | `x` after `let x = T::f(..)` | as for type `T` when `T::f` returns `Self` or `T`; by name when it returns something else | as above |
//! | a module path (`commands::serve::run()`), through the file's `use` items, from `crate`, `self`, `super`, a child module or a workspace crate | the free function of that name in the module's file (`serve.rs` or `serve/mod.rs`), not one nested in a function or an inline module | [`SCORE_TYPED`] when one fits, [`SCORE_BY_NAME`] each when several do |
//! | a type outside the repository (`String`, `std::process::Command`) | none | |
//! | unknown | every method of that name in the caller's own Cargo package, when there are one to [`MAX_BY_NAME`] and the name is not one std types commonly have ([`STD_METHOD_NAMES`]) | [`SCORE_BY_NAME`] |
//! | none, a plain `f()` that a `use` at the top of the file binds from a crate by its name (`use notes_core::create_note`), in a system, unless the file has its own function of the name it writes | the free function of that name in that crate's module, in another repository (graphify links a plain call inside its own scan) | as for a module path |
//!
//! A type or trait is matched by its bare name only where the caller can mean
//! it: it is in the caller's Cargo package, or the caller's file imports it.
//!
//! In a system (files are `<repository>/<path>`) a call never reaches into
//! another repository by name alone, and a crate's name in a path means the
//! caller's own repository's crate when it has one, else the one crate of
//! that name in another repository. A call whose target is in another
//! repository needs evidence that the caller's package sees the target's,
//! and is scored no higher than it: a `crate_depends_on` edge between the two
//! packages ([`SCORE_TYPED`]), or else an import from the caller's file
//! resolved into the target's package (that import's score, 0.5 without a
//! declared dependency). Without either the call is left out.
//!
//! graphify scores its own `calls` edges 0.85, so a threshold of 0.8 (the
//! checkpoint rule of #71) admits a typed Cairn call and refuses a name-only one.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use cairn_core::{Confidence, Edge, Node, NodeId, NodeKind, Relation};
use rayon::prelude::*;

use crate::lang::rust::{CallSite, FileCalls, Receiver, declared_modules, file_calls};
use crate::{ContentHash, Memo, Roots, SourceRoots, file_hash, match_keys, read_inside};

/// The start of the `context` of every edge [`infer`] returns.
pub const CONTEXT_PREFIX: &str = "cairn:";
/// The `context` of a call resolved through the receiver's type.
pub const CONTEXT_TYPED: &str = "cairn: call inferred from the receiver's type";
/// The `context` of a call to a free function through a module path.
pub const CONTEXT_PATH: &str = "cairn: call inferred from the module path";
/// The `context` of a call resolved by the method's name alone.
pub const CONTEXT_BY_NAME: &str = "cairn: call inferred by name only";
/// The score of a call resolved through the receiver's type to one method.
pub const SCORE_TYPED: f64 = 0.8;
/// The score of a call resolved by name, or to one of several methods.
pub const SCORE_BY_NAME: f64 = 0.5;
/// A call on an unknown receiver is linked by name only when at most this
/// many methods in the repository have the name.
pub const MAX_BY_NAME: usize = 3;

/// Method names that std types commonly provide. A call to one of them on a
/// receiver of unknown type is most likely a call on a std value
/// (`map.get(..)`, `path.parent()`), so it is never matched by name.
pub const STD_METHOD_NAMES: &[&str] = &[
    "add",
    "all",
    "and_then",
    "any",
    "as_bytes",
    "as_deref",
    "as_mut",
    "as_ref",
    "as_slice",
    "as_str",
    "borrow",
    "borrow_mut",
    "build",
    "chars",
    "children",
    "clear",
    "clone",
    "cloned",
    "cmp",
    "collect",
    "contains",
    "contains_key",
    "copied",
    "count",
    "default",
    "display",
    "drain",
    "ends_with",
    "entry",
    "enumerate",
    "eq",
    "err",
    "exists",
    "expect",
    "extend",
    "file_name",
    "filter",
    "filter_map",
    "find",
    "first",
    "flat_map",
    "flush",
    "fmt",
    "for_each",
    "from",
    "get",
    "get_mut",
    "hash",
    "insert",
    "into",
    "into_iter",
    "is_empty",
    "is_err",
    "is_none",
    "is_ok",
    "is_some",
    "iter",
    "iter_mut",
    "join",
    "keys",
    "kind",
    "last",
    "len",
    "lines",
    "lock",
    "map",
    "map_err",
    "map_or",
    "max",
    "min",
    "new",
    "next",
    "ok",
    "ok_or",
    "or_default",
    "or_insert",
    "output",
    "parent",
    "parse",
    "partial_cmp",
    "pop",
    "position",
    "push",
    "push_str",
    "read",
    "recv",
    "remove",
    "replace",
    "retain",
    "rev",
    "send",
    "sort",
    "sort_by",
    "split",
    "starts_with",
    "status",
    "sum",
    "take",
    "to_owned",
    "to_path_buf",
    "to_string",
    "to_vec",
    "trim",
    "unwrap",
    "unwrap_or",
    "unwrap_or_default",
    "unwrap_or_else",
    "values",
    "wait",
    "write",
    "zip",
];

/// Whether Cairn, not graphify, inferred this edge: its `context` starts with
/// [`CONTEXT_PREFIX`].
pub fn is_cairn_inferred(edge: &Edge) -> bool {
    edge.context
        .as_deref()
        .is_some_and(|c| c.starts_with(CONTEXT_PREFIX))
}

/// Whether this edge is a Cairn guess: inferred by Cairn at a score below
/// [`SCORE_TYPED`] (by name, or one of several methods). Such an edge is
/// shown, but measures such as complexity grades should not count it.
pub fn is_guess(edge: &Edge) -> bool {
    is_cairn_inferred(edge) && edge.score.is_none_or(|s| s < SCORE_TYPED)
}

/// The `calls` edges graphify left out, resolved from the Rust files under
/// `roots`.
///
/// `nodes` must be enriched (see [`crate::enrich`]): a call's caller is the
/// innermost function, method or test node whose span holds the call's line,
/// and a trait is told from a type by its kind. `edges` are the graph's edges;
/// a call graphify already records is not returned again. Files are read with
/// the same confinement to each file's repository as enrichment, and a file that cannot be
/// read or parsed adds nothing. The result is sorted by file, line and target
/// and holds at most one edge per caller and target.
pub fn infer<'a>(
    roots: &SourceRoots,
    nodes: &[Node],
    edges: impl IntoIterator<Item = &'a Edge>,
) -> Vec<Edge> {
    infer_with(&Memo::default(), roots, nodes, edges)
}

/// [`infer`], with each file's call sites taken from `memo` when its content
/// was parsed before.
pub(crate) fn infer_with<'a>(
    memo: &Memo<ContentHash, FileCalls>,
    roots: &SourceRoots,
    nodes: &[Node],
    edges: impl IntoIterator<Item = &'a Edge>,
) -> Vec<Edge> {
    let root = Roots::new(roots);
    let mut index = Index::build(&root, nodes, edges);
    let files: BTreeSet<&str> = nodes
        .iter()
        .filter(|n| n.kind != NodeKind::External)
        .filter_map(|n| n.file.as_deref())
        .filter(|f| f.ends_with(".rs"))
        .collect();
    let read: Vec<(&str, Option<ContentHash>, Arc<FileCalls>)> = files
        .into_par_iter()
        .map(|file| match read_inside(&root, file) {
            Ok(bytes) => {
                let key = file_hash(&bytes);
                let (calls, _) = memo.get_or(key, || {
                    file_calls(&String::from_utf8_lossy(&bytes)).unwrap_or_default()
                });
                (file, Some(key), calls)
            }
            Err(_) => (file, None, Arc::default()),
        })
        .collect();
    memo.keep_only(&read.iter().filter_map(|(_, key, _)| *key).collect());
    let parsed: Vec<(&str, Arc<FileCalls>)> = read
        .into_iter()
        .map(|(file, _, calls)| (file, calls))
        .collect();
    index.drop_nested(&parsed);
    let mut found: Vec<Edge> = parsed
        .par_iter()
        .flat_map_iter(|(file, calls)| {
            calls
                .sites
                .iter()
                .flat_map(|site| index.resolve(file, site))
                .collect::<Vec<_>>()
        })
        .collect();
    found.sort_by(|a, b| {
        (&a.file, a.line, &a.source, &a.target).cmp(&(&b.file, b.line, &b.source, &b.target))
    });
    // One edge per caller and target: the first call, at the best score.
    let mut best: HashMap<(NodeId, NodeId), usize> = HashMap::new();
    let mut out: Vec<Edge> = Vec::new();
    for e in found {
        let key = (e.source.clone(), e.target.clone());
        if index.existing.contains(&key) {
            continue;
        }
        match best.get(&key) {
            Some(&i) => {
                // The edge points at the call that gave its score.
                if e.score > out[i].score {
                    out[i] = e;
                }
            }
            None => {
                best.insert(key, out.len());
                out.push(e);
            }
        }
    }
    out
}

/// The graph, indexed for resolving calls.
struct Index<'n> {
    by_id: HashMap<&'n NodeId, &'n Node>,
    /// Callable nodes (functions, methods, tests) by file, for finding callers.
    callers: HashMap<&'n str, Vec<&'n Node>>,
    /// Types and traits that own methods, by name.
    owners: HashMap<String, Vec<&'n NodeId>>,
    /// Each owner's methods, by method name.
    owned: HashMap<&'n NodeId, BTreeMap<String, Vec<&'n NodeId>>>,
    /// Every method by name.
    by_name: HashMap<String, Vec<&'n NodeId>>,
    /// Trait nodes, by name.
    traits: HashMap<String, Vec<&'n NodeId>>,
    /// Trait node to the type nodes that implement it.
    implementers: HashMap<&'n NodeId, Vec<&'n NodeId>>,
    /// Type name to its type nodes and the trait node each implements.
    implemented: HashMap<String, Vec<(&'n NodeId, &'n NodeId)>>,
    /// What each file imports from the repository: the target's file and name.
    imports: HashMap<&'n str, HashSet<(&'n str, String)>>,
    /// `calls` edges already in the graph.
    existing: HashSet<(NodeId, NodeId)>,
    /// The directories of the Cargo packages in the graph, each `""` or
    /// ending in `/`, longest first.
    packages: Vec<String>,
    /// Each package's library crate name, as code writes it, to its root file,
    /// for the packages whose root file is in the graph. Two packages may
    /// share a name (a copy under `fixtures/`), so a name may have several.
    crates: HashMap<String, Vec<&'n str>>,
    /// The Rust files in the graph.
    rust_files: HashSet<&'n str>,
    /// The Rust files that are crate roots, judged by the path inside their
    /// repository (see [`is_crate_root`]).
    crate_root_files: HashSet<&'n str>,
    /// Free functions by file and name, for calls through a module path.
    functions: HashMap<(&'n str, String), Vec<&'n NodeId>>,
    /// Whether the files are a system's, `<repository>/<path>`.
    system: bool,
    /// The `crate_depends_on` edges between packages, by the directories of
    /// the package that depends and of its dependency, with their score.
    depends: HashMap<(String, String), f64>,
    /// The best score of the imports from a file into a package of another
    /// repository, by the file and the package's directory.
    imports_across: HashMap<(&'n str, String), f64>,
    /// For a `lib.rs` or `main.rs` with the other one beside it, the modules
    /// it declares with `mod x;`, to tell which crate a module file is in.
    declared: HashMap<&'n str, HashSet<String>>,
}

/// The Cargo packages among the files of `nodes`: each `Cargo.toml` with a
/// `[package]` table, read under `root`. Returns their directories, each `""`
/// or ending in `/`, longest first, and each package's library crate name as
/// code writes it (`cairn_graph` for `cairn-graph`, or the `[lib]` table's
/// `name`) with the path of its root file (`src/lib.rs`, or the `[lib]`
/// table's `path`). Two packages may give the same name.
fn packages(root: &Roots, nodes: &[Node]) -> (Vec<String>, Vec<(String, String)>) {
    let manifests: BTreeSet<&str> = nodes
        .iter()
        .filter_map(|n| n.file.as_deref())
        .filter(|f| *f == "Cargo.toml" || f.ends_with("/Cargo.toml"))
        .collect();
    let mut dirs = Vec::new();
    let mut libs = Vec::new();
    for f in manifests {
        let Ok(bytes) = read_inside(root, f) else {
            continue;
        };
        let manifest = String::from_utf8_lossy(&bytes);
        if !manifest.lines().any(|l| l.trim() == "[package]") {
            continue;
        }
        let dir = f.strip_suffix("Cargo.toml").unwrap_or("").to_owned();
        let name = manifest_string(&manifest, "[lib]", "name")
            .or_else(|| manifest_string(&manifest, "[package]", "name"));
        if let Some(name) = name {
            let path = manifest_string(&manifest, "[lib]", "path");
            let path = path.as_deref().unwrap_or("src/lib.rs");
            let path = path.trim_start_matches("./");
            libs.push((name.replace('-', "_"), format!("{dir}{path}")));
        }
        dirs.push(dir);
    }
    dirs.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    (dirs, libs)
}

/// The value of `key` in a manifest's `table` (`[package]`), when it is
/// written as a plain string (`"x"` or `'x'`).
fn manifest_string(manifest: &str, table: &str, key: &str) -> Option<String> {
    let mut in_table = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_table = line == table;
        } else if in_table
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            let v = v.trim();
            let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            return v[1..].split_once(q).map(|(n, _)| n.to_owned());
        }
    }
    None
}

/// The directory a Rust file's child modules live in: its own directory for
/// `mod.rs` and a crate root (`root`, see [`is_crate_root`]), else the file's
/// path without `.rs` (`src/commands.rs` keeps `src/commands/serve.rs`).
fn child_dir(file: &str, root: bool) -> &str {
    let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
    if root || name == "mod.rs" {
        dir
    } else {
        file.strip_suffix(".rs").unwrap_or(file)
    }
}

/// Whether a Rust file is the root of a crate, by Cargo's layout: `lib.rs`,
/// `main.rs`, a `build.rs` outside `src` (inside, `build.rs` is a module such
/// as `commands::build`), or a file directly under `src/bin`, or under
/// `tests`, `examples` or `benches` outside `src`. `file` is the path inside
/// its repository, so a member called `src` or `examples` does not count.
fn is_crate_root(file: &str) -> bool {
    let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
    let parent = dir.rsplit('/').next().unwrap_or(dir);
    let in_src =
        dir == "src" || dir.starts_with("src/") || dir.ends_with("/src") || dir.contains("/src/");
    matches!(name, "lib.rs" | "main.rs")
        || (name == "build.rs" && !in_src)
        || (dir == "src/bin" || dir.ends_with("/src/bin"))
        || (!in_src && matches!(parent, "tests" | "examples" | "benches"))
}

/// The name of the module a non-root Rust file defines: `serve` for
/// `a/serve.rs` and for `a/serve/mod.rs`.
fn module_name(file: &str) -> &str {
    let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
    if name == "mod.rs" {
        dir.rsplit('/').next().unwrap_or(dir)
    } else {
        name.strip_suffix(".rs").unwrap_or(name)
    }
}

fn join_path(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// The last name [`match_keys`] gives: `MemoryStore` for
/// `impl Store for MemoryStore`, `save` for `.save()`.
fn key(label: &str) -> Option<String> {
    match_keys(label).pop()
}

/// Whether a signature's return type is `Self` or the type `ty`. The `where`
/// clause is cut off first, then the last `->` outside brackets is taken, so a
/// closure bound such as `F: Fn() -> u8` is not read as the return type.
fn returns_type(signature: &str, ty: &str) -> bool {
    let head = cut_where(signature);
    let bytes = head.as_bytes();
    let mut depth = 0i32;
    let mut arrow = None;
    for (i, &c) in bytes.iter().enumerate() {
        match c {
            b'(' | b'[' | b'<' => depth += 1,
            b')' | b']' => depth -= 1,
            b'>' if i > 0 && bytes[i - 1] == b'-' => {
                if depth == 0 {
                    arrow = Some(i + 1);
                }
            }
            b'>' => depth -= 1,
            _ => {}
        }
    }
    let Some(at) = arrow else {
        return false;
    };
    let ret = head[at..].trim();
    ret == "Self" || ret == ty || ret.starts_with(&format!("{ty}<"))
}

/// A signature without its `where` clause: up to the first `where` that
/// stands as a word.
fn cut_where(signature: &str) -> &str {
    let bytes = signature.as_bytes();
    let word =
        |i: usize| i >= bytes.len() || !(bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_');
    let mut from = 0;
    while let Some(k) = signature[from..].find("where") {
        let i = from + k;
        if (i == 0 || word(i - 1)) && word(i + 5) {
            return &signature[..i];
        }
        from = i + 5;
    }
    signature
}

impl<'n> Index<'n> {
    fn build<'a>(
        root: &Roots,
        nodes: &'n [Node],
        edges: impl IntoIterator<Item = &'a Edge>,
    ) -> Self {
        let by_id: HashMap<&NodeId, &Node> = nodes.iter().map(|n| (&n.id, n)).collect();
        let mut callers: HashMap<&str, Vec<&Node>> = HashMap::new();
        let mut functions: HashMap<(&str, String), Vec<&NodeId>> = HashMap::new();
        let mut rust_files = HashSet::new();
        for n in nodes {
            if let Some(f) = n.file.as_deref().filter(|f| f.ends_with(".rs")) {
                rust_files.insert(f);
                if n.kind == NodeKind::Function
                    && let Some(name) = key(&n.label)
                {
                    functions.entry((f, name)).or_default().push(&n.id);
                }
            }
            if matches!(
                n.kind,
                NodeKind::Function | NodeKind::Method | NodeKind::Test
            ) && let (Some(f), Some(_)) = (n.file.as_deref(), n.span)
            {
                callers.entry(f).or_default().push(n);
            }
        }
        let crate_root_files = rust_files
            .iter()
            .copied()
            .filter(|f| is_crate_root(root.in_repo(f)))
            .collect();
        let (packages, libs) = packages(root, nodes);
        let mut crates: HashMap<String, Vec<&str>> = HashMap::new();
        for (name, path) in libs {
            if let Some(&lib) = rust_files.get(path.as_str()) {
                add_once(crates.entry(name).or_default(), lib);
            }
        }
        let mut declared = HashMap::new();
        for &f in &rust_files {
            let Some(dir) = f
                .strip_suffix("lib.rs")
                .filter(|d| d.is_empty() || d.ends_with('/'))
            else {
                continue;
            };
            let Some(&main) = rust_files.get(format!("{dir}main.rs").as_str()) else {
                continue;
            };
            for root_file in [f, main] {
                let mods = read_inside(root, root_file)
                    .ok()
                    .and_then(|b| declared_modules(&String::from_utf8_lossy(&b)).ok())
                    .unwrap_or_default();
                declared.insert(root_file, mods);
            }
        }
        let mut index = Index {
            by_id,
            callers,
            owners: HashMap::new(),
            owned: HashMap::new(),
            by_name: HashMap::new(),
            traits: HashMap::new(),
            implementers: HashMap::new(),
            implemented: HashMap::new(),
            imports: HashMap::new(),
            existing: HashSet::new(),
            packages,
            crates,
            rust_files,
            crate_root_files,
            functions,
            declared,
            system: root.system,
            depends: HashMap::new(),
            imports_across: HashMap::new(),
        };
        let mut seen_methods: HashSet<&NodeId> = HashSet::new();
        for e in edges {
            let (Some(&src), Some(&tgt)) = (index.by_id.get(&e.source), index.by_id.get(&e.target))
            else {
                continue;
            };
            match e.relation.as_str() {
                Relation::METHOD => {
                    let (Some(o), Some(m)) = (key(&src.label), key(&tgt.label)) else {
                        continue;
                    };
                    if src.kind == NodeKind::Trait {
                        add_once(index.traits.entry(o.clone()).or_default(), &src.id);
                    }
                    add_once(index.owners.entry(o).or_default(), &src.id);
                    let list = index
                        .owned
                        .entry(&src.id)
                        .or_default()
                        .entry(m.clone())
                        .or_default();
                    add_once(list, &tgt.id);
                    if seen_methods.insert(&tgt.id) {
                        index.by_name.entry(m).or_default().push(&tgt.id);
                    }
                }
                Relation::IMPLEMENTS => {
                    let (Some(ty), Some(tr)) = (key(&src.label), key(&tgt.label)) else {
                        continue;
                    };
                    add_once(index.traits.entry(tr).or_default(), &tgt.id);
                    add_once(index.implementers.entry(&tgt.id).or_default(), &src.id);
                    index
                        .implemented
                        .entry(ty)
                        .or_default()
                        .push((&src.id, &tgt.id));
                }
                Relation::IMPORTS_FROM => {
                    if let (Some(from), Some(to), Some(name)) =
                        (src.file.as_deref(), tgt.file.as_deref(), key(&tgt.label))
                        && tgt.kind != NodeKind::External
                    {
                        index.imports.entry(from).or_default().insert((to, name));
                        if index.system
                            && repo_of(from) != repo_of(to)
                            && let Some(dir) = index.package_of(to)
                        {
                            let score = e.score.unwrap_or(SCORE_BY_NAME);
                            let best = index
                                .imports_across
                                .entry((from, dir.to_owned()))
                                .or_insert(score);
                            *best = best.max(score);
                        }
                    }
                }
                Relation::CRATE_DEPENDS_ON => {
                    let dir = |n: &Node| {
                        n.file
                            .as_deref()
                            .and_then(|f| f.strip_suffix("Cargo.toml"))
                            .map(str::to_owned)
                    };
                    if let (Some(a), Some(b)) = (dir(src), dir(tgt)) {
                        let score = e.score.unwrap_or(SCORE_TYPED);
                        let best = index.depends.entry((a, b)).or_insert(score);
                        *best = best.max(score);
                    }
                }
                Relation::CALLS => {
                    index.existing.insert((e.source.clone(), e.target.clone()));
                }
                _ => {}
            }
        }
        index
    }

    /// Whether `file` is a crate root: for a file of the graph, by the path
    /// inside its repository.
    fn is_crate_root(&self, file: &str) -> bool {
        if self.rust_files.contains(file) {
            self.crate_root_files.contains(file)
        } else {
            is_crate_root(file)
        }
    }

    /// The innermost callable node of `file` whose span holds `line`.
    fn caller(&self, file: &str, line: u32) -> Option<&'n Node> {
        self.callers
            .get(file)?
            .iter()
            .copied()
            .filter(|n| n.span.is_some_and(|s| s.start <= line && line <= s.end))
            .min_by_key(|n| {
                n.span
                    .map(|s| (s.end - s.start, std::cmp::Reverse(s.start)))
            })
    }

    /// The directory of the package that holds `file`: the longest package
    /// directory it is under, or `None` outside every package.
    fn package_of(&self, file: &str) -> Option<&str> {
        self.packages
            .iter()
            .find(|d| file.starts_with(d.as_str()))
            .map(String::as_str)
    }

    fn file_of(&self, id: &NodeId) -> Option<&'n str> {
        self.by_id.get(id).and_then(|n| n.file.as_deref())
    }

    /// Whether two files are in one Cargo package of one repository.
    fn same_package(&self, a: &str, b: &str) -> bool {
        self.package_of(a) == self.package_of(b) && self.same_repo(a, b)
    }

    /// Whether two files are in one repository: always, outside a system.
    fn same_repo(&self, a: &str, b: &str) -> bool {
        !self.system || repo_of(a) == repo_of(b)
    }

    /// The highest score a call from `file` to `target` may have: `None` when
    /// the target is in another repository and nothing shows that the
    /// caller's package sees the target's (see the module documentation).
    fn cap(&self, file: &str, target: &NodeId) -> Option<f64> {
        let Some(to) = self.file_of(target) else {
            return Some(1.0);
        };
        if self.same_repo(file, to) {
            return Some(1.0);
        }
        let there = self.package_of(to)?;
        let declared = self
            .package_of(file)
            .and_then(|here| self.depends.get(&(here.to_owned(), there.to_owned())))
            .copied();
        let imported = self.imports_across.get(&(file, there.to_owned())).copied();
        match (declared, imported) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    /// Whether code in `file` can mean `owner` by its bare name: the owner is
    /// in the same Cargo package, or the file imports a node of that name
    /// from the owner's file. Without it, `Command::new()` in one crate would
    /// resolve to another crate's unrelated `Command`.
    fn visible(&self, file: &str, owner: &NodeId) -> bool {
        let Some(owner_file) = self.file_of(owner) else {
            return false;
        };
        if self.same_package(file, owner_file) {
            return true;
        }
        let name = self.by_id.get(owner).and_then(|n| key(&n.label));
        name.is_some_and(|name| {
            self.imports
                .get(file)
                .is_some_and(|i| i.contains(&(owner_file, name)))
        })
    }

    /// The methods named `name` of the owners called `owner` that `file` can
    /// see.
    fn methods_of(&self, file: &str, owner: &str, name: &str) -> Vec<&'n NodeId> {
        self.owners
            .get(owner)
            .into_iter()
            .flatten()
            .filter(|o| self.visible(file, o))
            .flat_map(|o| self.methods_of_node(o, name))
            .collect()
    }

    /// The methods named `name` of one owner node.
    fn methods_of_node(&self, owner: &NodeId, name: &str) -> Vec<&'n NodeId> {
        self.owned
            .get(owner)
            .and_then(|m| m.get(name))
            .cloned()
            .unwrap_or_default()
    }

    /// The trait nodes called `name` that `file` can see.
    fn visible_traits(&self, file: &str, name: &str) -> Vec<&'n NodeId> {
        self.traits
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|t| self.visible(file, t))
            .collect()
    }

    /// The methods named `name` of a type node, wherever its methods hang:
    /// on it, or on an `impl` node of the same name in the same package.
    fn methods_of_type(&self, ty: &NodeId, name: &str) -> Vec<&'n NodeId> {
        let (Some(ty_name), Some(ty_file)) = (
            self.by_id.get(ty).and_then(|n| key(&n.label)),
            self.file_of(ty),
        ) else {
            return Vec::new();
        };
        self.owners
            .get(&ty_name)
            .into_iter()
            .flatten()
            .filter(|o| {
                self.file_of(o)
                    .is_some_and(|f| self.same_package(f, ty_file))
            })
            .flat_map(|o| self.methods_of_node(o, name))
            .collect()
    }

    /// The methods a call to `name` on a value bounded by `traits` can reach:
    /// each implementer's own method, and the trait's method (its default
    /// body, or its declaration) when some implementer has none of its own
    /// or no type implements the trait. Only traits `file` can see count, and
    /// only the types that implement those very trait nodes.
    fn through_traits(&self, file: &str, traits: &[String], name: &str) -> Vec<&'n NodeId> {
        let mut out = Vec::new();
        for tr in traits.iter().flat_map(|t| self.visible_traits(file, t)) {
            let mut needs_trait_method = true;
            if let Some(types) = self.implementers.get(tr) {
                needs_trait_method = false;
                for ty in types {
                    let own = self.methods_of_type(ty, name);
                    needs_trait_method |= own.is_empty();
                    out.extend(own);
                }
            }
            if needs_trait_method {
                out.extend(self.methods_of_node(tr, name));
            }
        }
        out
    }

    /// The targets of a call on a value of type `ty`, and whether they were
    /// resolved through the type.
    fn on_type(&self, file: &str, ty: &str, name: &str) -> Vec<&'n NodeId> {
        if !self.visible_traits(file, ty).is_empty() {
            return self.through_traits(file, std::slice::from_ref(&ty.to_owned()), name);
        }
        let mut found = self.methods_of(file, ty, name);
        if found.is_empty() {
            // A default method of a trait the type implements.
            for &(t, tr) in self.implemented.get(ty).into_iter().flatten() {
                if self.visible(file, t) {
                    found.extend(self.methods_of_node(tr, name));
                }
            }
        }
        found
    }

    /// The files that define the module a child of the module of `file`
    /// named `name`: `<dir>/name.rs` or `<dir>/name/mod.rs`, where they exist.
    fn child_module(&self, file: &str, name: &str) -> Vec<&'n str> {
        let dir = child_dir(file, self.is_crate_root(file));
        self.existing([
            join_path(dir, &format!("{name}.rs")),
            join_path(dir, &format!("{name}/mod.rs")),
        ])
    }

    /// The paths among `paths` that are Rust files of the graph.
    fn existing(&self, paths: impl IntoIterator<Item = String>) -> Vec<&'n str> {
        paths
            .into_iter()
            .filter_map(|f| self.rust_files.get(f.as_str()).copied())
            .collect()
    }

    /// Drops from [`Self::functions`] each function that starts strictly
    /// inside a function body or an inline module of its file (a nested `fn`,
    /// a helper in `mod tests { .. }`): no module path names it.
    fn drop_nested(&mut self, parsed: &[(&str, Arc<FileCalls>)]) {
        let nested: HashMap<&str, &[(u32, u32)]> = parsed
            .iter()
            .map(|(f, c)| (*f, c.nested.as_slice()))
            .collect();
        let by_id = &self.by_id;
        for ((file, _), ids) in &mut self.functions {
            let Some(ranges) = nested.get(file) else {
                continue;
            };
            ids.retain(|id| {
                let start = by_id.get(id).and_then(|n| n.span).map(|s| s.start);
                !start.is_some_and(|l| ranges.iter().any(|&(a, b)| a < l && l < b))
            });
        }
        self.functions.retain(|_, ids| !ids.is_empty());
    }

    /// The files of the module that holds the module of `file` (`super`):
    /// for `a/b.rs` or `a/b/mod.rs`, `a.rs`, `a/mod.rs`, or a crate root in
    /// `a/`, where they exist. None for a crate root. When `a/` holds both
    /// `lib.rs` and `main.rs`, only the one that declares `mod b;` counts,
    /// unless neither or both do.
    fn parent_module(&self, file: &str) -> Vec<&'n str> {
        if self.is_crate_root(file) {
            return Vec::new();
        }
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        let dir = if name == "mod.rs" {
            dir.rsplit_once('/').map_or("", |(d, _)| d)
        } else {
            dir
        };
        let mut out: Vec<String> = ["mod.rs", "lib.rs", "main.rs"]
            .iter()
            .map(|n| join_path(dir, n))
            .collect();
        if !dir.is_empty() {
            out.push(format!("{dir}.rs"));
        }
        let mut found = self.existing(out);
        let module = module_name(file);
        let declares = |f: &str| self.declared.get(f).is_some_and(|m| m.contains(module));
        if found.iter().filter(|f| declares(f)).count() == 1 {
            found.retain(|f| !self.declared.contains_key(f) || declares(f));
        }
        found
    }

    /// The crate roots `crate::` can mean in `file`: the roots reached by
    /// going up through [`Self::parent_module`], or `file` itself when it is
    /// one. A way up that ends at a file that is not a crate root (its parent
    /// module is not in the graph) gives none.
    fn crate_roots(&self, file: &'n str) -> Vec<&'n str> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut todo = vec![file];
        while let Some(f) = todo.pop() {
            if !seen.insert(f) {
                continue;
            }
            let up = self.parent_module(f);
            if up.is_empty() && self.is_crate_root(f) {
                out.push(f);
            }
            todo.extend(up);
        }
        out.sort_unstable();
        out
    }

    /// The free functions named `name` in the module that `path` names from
    /// `file` (see [`Receiver::Module`]). The path starts at `crate`, `self`,
    /// `super`, a child module of the file's module, or a crate of the
    /// workspace (its `src/lib.rs`), and goes down through child modules.
    /// Modules declared inline (`mod x { .. }`) and re-exports are not
    /// followed.
    fn through_module(&self, file: &str, path: &[String], name: &str) -> Vec<&'n NodeId> {
        let Some(file) = self.rust_files.get(file).copied() else {
            return Vec::new();
        };
        let Some((first, rest)) = path.split_first() else {
            return Vec::new();
        };
        let step = |f: &'n str, seg: &str| match seg {
            "super" => self.parent_module(f),
            "self" => vec![f],
            m => self.child_module(f, m),
        };
        let mut at: Vec<&'n str> = match first.as_str() {
            "crate" => self.crate_roots(file),
            m => {
                let at = step(file, m);
                if at.is_empty() {
                    self.crate_named(file, m)
                } else {
                    at
                }
            }
        };
        for seg in rest {
            at = at.iter().flat_map(|f| step(f, seg)).collect();
            at.sort_unstable();
            at.dedup();
        }
        at.into_iter()
            .flat_map(|f| {
                self.functions
                    .get(&(f, name.to_owned()))
                    .into_iter()
                    .flatten()
                    .copied()
            })
            .collect()
    }

    /// The free functions called `name` that `file`'s imports point at in
    /// another repository: a function a crate re-exports
    /// (`pub use store::open;` in its `lib.rs`), whose import
    /// [`Receiver::Imported`] names through the crate root, once
    /// `resolve_crate_imports` has moved that import to it.
    fn imported_functions(&self, file: &str, name: &str) -> Vec<&'n NodeId> {
        self.imports
            .get(file)
            .into_iter()
            .flatten()
            .filter(|(to, n)| n == name && !self.same_repo(to, file))
            .flat_map(|(to, _)| {
                self.functions
                    .get(&(*to, name.to_owned()))
                    .into_iter()
                    .flatten()
                    .copied()
            })
            .collect()
    }

    /// Whether `file`'s module has a free function called `name` (not one
    /// nested in a function or an inline module, see [`Self::drop_nested`]).
    fn defines_function(&self, file: &str, name: &str) -> bool {
        self.functions.contains_key(&(file, name.to_owned()))
    }

    /// The root files of the crates called `name` that a path in `file` can
    /// mean. In a system: the caller's own repository's when it has one, else
    /// the one crate of that name in another repository, else none.
    fn crate_named(&self, file: &str, name: &str) -> Vec<&'n str> {
        let all = self.crates.get(name).cloned().unwrap_or_default();
        if !self.system {
            return all;
        }
        let (own, other): (Vec<&str>, Vec<&str>) =
            all.into_iter().partition(|f| self.same_repo(f, file));
        if !own.is_empty() {
            own
        } else if other.len() == 1 {
            other
        } else {
            Vec::new()
        }
    }

    /// The targets of a call on a value whose type is unknown: the methods of
    /// that name in the caller's package, when few enough and not a std name.
    fn by_name(&self, file: &str, name: &str) -> Vec<&'n NodeId> {
        if STD_METHOD_NAMES.contains(&name) {
            return Vec::new();
        }
        let found: Vec<&NodeId> = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|m| self.file_of(m).is_some_and(|f| self.same_package(f, file)))
            .collect();
        if found.len() > MAX_BY_NAME {
            Vec::new()
        } else {
            found
        }
    }

    /// The targets of one call and the `context` that says how they were
    /// found: [`CONTEXT_TYPED`], [`CONTEXT_PATH`] or [`CONTEXT_BY_NAME`].
    fn targets(&self, file: &str, site: &CallSite) -> (Vec<&'n NodeId>, &'static str) {
        let name = site.name.as_str();
        let mut out = match &site.receiver {
            Receiver::Type(ty) => (self.on_type(file, ty, name), CONTEXT_TYPED),
            Receiver::Bounds(traits) => (self.through_traits(file, traits, name), CONTEXT_TYPED),
            Receiver::Returned { ty, func } => {
                let makers = self.methods_of(file, ty, func);
                let returns_ty = !makers.is_empty()
                    && makers.iter().all(|m| {
                        self.by_id
                            .get(m)
                            .and_then(|n| n.signature.as_deref())
                            .is_some_and(|s| returns_type(s, ty))
                    });
                if returns_ty {
                    (self.on_type(file, ty, name), CONTEXT_TYPED)
                } else if makers.is_empty() {
                    // Made by a type outside the repository.
                    (Vec::new(), CONTEXT_TYPED)
                } else {
                    (self.by_name(file, name), CONTEXT_BY_NAME)
                }
            }
            Receiver::Module(path) => (self.through_module(file, path, name), CONTEXT_PATH),
            // The file's own function of the name wins (a glob import
            // brought the `use`d one, or the code does not compile).
            Receiver::Imported { written, .. } if self.defines_function(file, written) => {
                (Vec::new(), CONTEXT_PATH)
            }
            Receiver::Imported { path, .. } => {
                let mut found = self.through_module(file, path, name);
                if found.is_empty() {
                    found = self.imported_functions(file, name);
                }
                found.retain(|t| self.file_of(t).is_some_and(|f| !self.same_repo(f, file)));
                (found, CONTEXT_PATH)
            }
            Receiver::External => (Vec::new(), CONTEXT_TYPED),
            Receiver::Unknown => (self.by_name(file, name), CONTEXT_BY_NAME),
        };
        out.0.sort();
        out.0.dedup();
        out
    }

    fn resolve(&self, file: &str, site: &CallSite) -> Vec<Edge> {
        let Some(caller) = self.caller(file, site.line) else {
            return Vec::new();
        };
        let (targets, context) = self.targets(file, site);
        // A target in another repository with no evidence is not one.
        let targets: Vec<(&NodeId, f64)> = targets
            .into_iter()
            .filter_map(|t| Some((t, self.cap(file, t)?)))
            .collect();
        let score = if context != CONTEXT_BY_NAME && targets.len() == 1 {
            SCORE_TYPED
        } else {
            SCORE_BY_NAME
        };
        targets
            .into_iter()
            .map(|(t, cap)| Edge {
                source: caller.id.clone(),
                target: t.clone(),
                relation: Relation::new(Relation::CALLS),
                confidence: Confidence::Inferred,
                score: Some(score.min(cap)),
                file: Some(file.to_owned()),
                line: Some(site.line),
                context: Some(context.to_owned()),
            })
            .collect()
    }
}

/// The repository of a system's file: its first segment.
fn repo_of(file: &str) -> Option<&str> {
    file.split_once('/').map(|(r, _)| r)
}

fn add_once<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cairn_core::{NodeCategory, Span};

    fn node(id: &str, label: &str, kind: NodeKind, file: &str, span: (u32, u32)) -> Node {
        Node {
            id: NodeId::new(id),
            label: label.into(),
            kind,
            file: Some(file.into()),
            span: Some(Span {
                start: span.0,
                end: span.1,
            }),
            signature: None,
            doc: None,
            community: None,
            content_hash: None,
            category: NodeCategory::default(),
            complexity: None,
            summary: None,
        }
    }

    fn edge(s: &str, t: &str, rel: &str) -> Edge {
        Edge {
            source: NodeId::new(s),
            target: NodeId::new(t),
            relation: Relation::new(rel),
            confidence: Confidence::Extracted,
            score: Some(1.0),
            file: None,
            line: None,
            context: None,
        }
    }

    fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let p = dir.path().join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        dir
    }

    fn found(edges: &[Edge]) -> Vec<(&str, &str, f64)> {
        edges
            .iter()
            .map(|e| (e.source.as_str(), e.target.as_str(), e.score.unwrap()))
            .collect()
    }

    const SRC: &str = "\
trait Shape { fn area(&self) -> u32; fn twice(&self) -> u32 { 2 } }
struct Sq;
impl Shape for Sq { fn area(&self) -> u32 { 1 } }
struct Ci;
impl Shape for Ci { fn area(&self) -> u32 { 3 } }
fn one(s: &Sq) -> u32 { s.area() + s.twice() }
fn many<T: Shape>(t: T) -> u32 { t.area() }
fn guess(x: Thing) -> u32 { x.len(); y().area() }
";

    fn shapes() -> (Vec<Node>, Vec<Edge>) {
        let f = "src/lib.rs";
        let nodes = vec![
            node("shape", "Shape", NodeKind::Trait, f, (1, 1)),
            node("shape_area", ".area()", NodeKind::Method, f, (1, 1)),
            node("shape_twice", ".twice()", NodeKind::Method, f, (1, 1)),
            node("sq", "Sq", NodeKind::Struct, f, (2, 2)),
            node("sq_area", ".area()", NodeKind::Method, f, (3, 3)),
            node("ci", "Ci", NodeKind::Struct, f, (4, 4)),
            node("ci_area", ".area()", NodeKind::Method, f, (5, 5)),
            node("one", "one()", NodeKind::Function, f, (6, 6)),
            node("many", "many()", NodeKind::Function, f, (7, 7)),
            node("guess", "guess()", NodeKind::Function, f, (8, 8)),
            node("ext", "len", NodeKind::External, "", (1, 1)),
        ];
        let edges = vec![
            edge("shape", "shape_area", "method"),
            edge("shape", "shape_twice", "method"),
            edge("sq", "sq_area", "method"),
            edge("ci", "ci_area", "method"),
            edge("sq", "shape", "implements"),
            edge("ci", "shape", "implements"),
        ];
        (nodes, edges)
    }

    #[test]
    fn resolves_by_type_by_bound_and_by_name() {
        let dir = repo(&[("src/lib.rs", SRC)]);
        let (nodes, edges) = shapes();
        let got = infer(&SourceRoots::single(dir.path()), &nodes, &edges);
        assert_eq!(
            found(&got),
            [
                ("one", "shape_twice", SCORE_TYPED),
                ("one", "sq_area", SCORE_TYPED),
                ("many", "ci_area", SCORE_BY_NAME),
                ("many", "sq_area", SCORE_BY_NAME),
                ("guess", "ci_area", SCORE_BY_NAME),
                ("guess", "shape_area", SCORE_BY_NAME),
                ("guess", "sq_area", SCORE_BY_NAME),
            ]
        );
        for e in &got {
            assert!(is_cairn_inferred(e), "{e:?}");
            assert_eq!(e.confidence, Confidence::Inferred);
            assert_eq!(e.relation.as_str(), Relation::CALLS);
            assert_eq!(e.file.as_deref(), Some("src/lib.rs"));
        }
        let ctx = |s: &str, t: &str| {
            got.iter()
                .find(|e| e.source.as_str() == s && e.target.as_str() == t)
                .and_then(|e| e.context.as_deref())
        };
        assert_eq!(ctx("one", "sq_area"), Some(CONTEXT_TYPED));
        assert_eq!(ctx("many", "ci_area"), Some(CONTEXT_TYPED));
        assert_eq!(ctx("guess", "ci_area"), Some(CONTEXT_BY_NAME));
        assert!(!is_cairn_inferred(&edge("a", "b", "calls")));
        let guesses: Vec<_> = got
            .iter()
            .filter(|e| is_guess(e))
            .map(|e| e.source.as_str())
            .collect();
        assert_eq!(guesses, ["many", "many", "guess", "guess", "guess"]);
    }

    /// Calls through a module path (#113): from a child module, `use`
    /// aliases, `super`, `self`, `crate` and another crate of the workspace;
    /// never into `std` or a crate outside the workspace, and never into a
    /// module of the same name elsewhere in the repository.
    #[test]
    fn calls_through_a_module_path_resolve_to_the_module_file() {
        let main = "\
mod commands;
use crate::commands::serve as srv;
use std::fs;
fn run() {
    commands::serve::run();
    commands::require_engine();
    srv::run();
    my_util::helper();
    fs::read(\"x\");
    std::fs::write(\"x\", \"\");
    serde_json::to_string(&1);
}
";
        let serve = "\
pub fn run() {
    super::require_engine();
    self::local();
    crate::commands::require_engine();
}
fn local() {}
";
        let dir = repo(&[
            ("app/Cargo.toml", "[package]\nname = \"my-app\"\n"),
            ("util/Cargo.toml", "[package]\nname = \"my-util\"\n"),
            ("app/src/main.rs", main),
            (
                "app/src/commands/mod.rs",
                "pub mod serve;\npub fn require_engine() {}\n",
            ),
            ("app/src/commands/serve.rs", serve),
            ("util/src/lib.rs", "pub fn helper() {}\n"),
            ("fixtures/x/src/commands/serve.rs", "pub fn run() {}\n"),
        ]);
        let f = NodeKind::Function;
        let nodes = vec![
            node(
                "app_toml",
                "Cargo.toml",
                NodeKind::Unknown,
                "app/Cargo.toml",
                (1, 1),
            ),
            node(
                "util_toml",
                "Cargo.toml",
                NodeKind::Unknown,
                "util/Cargo.toml",
                (1, 1),
            ),
            node("main_run", "run()", f, "app/src/main.rs", (4, 12)),
            node(
                "require",
                "require_engine()",
                f,
                "app/src/commands/mod.rs",
                (2, 2),
            ),
            node("serve_run", "run()", f, "app/src/commands/serve.rs", (1, 5)),
            node(
                "serve_local",
                "local()",
                f,
                "app/src/commands/serve.rs",
                (6, 6),
            ),
            node("helper", "helper()", f, "util/src/lib.rs", (1, 1)),
            node(
                "decoy",
                "run()",
                f,
                "fixtures/x/src/commands/serve.rs",
                (1, 1),
            ),
        ];
        let got = infer(&SourceRoots::single(dir.path()), &nodes, &[]);
        let mut pairs: Vec<_> = found(&got);
        pairs.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        assert_eq!(
            pairs,
            [
                ("main_run", "helper", SCORE_TYPED),
                ("main_run", "require", SCORE_TYPED),
                ("main_run", "serve_run", SCORE_TYPED),
                ("serve_run", "require", SCORE_TYPED),
                ("serve_run", "serve_local", SCORE_TYPED),
            ]
        );
        assert!(
            got.iter()
                .all(|e| e.context.as_deref() == Some(CONTEXT_PATH))
        );
    }

    /// A module file called `build.rs` is not a build script; `super` in an
    /// inline `mod tests` is the file's module; with `lib.rs` and `main.rs`
    /// side by side, `crate` is the one that declares the module.
    #[test]
    fn module_paths_follow_cargo_layout_and_inline_modules() {
        let a = "\
pub mod b;
pub fn parse() {}
pub fn helper() {}
#[cfg(test)]
mod tests {
    use super::b;
    fn helper() {}
    fn t() {
        super::parse();
        b::h();
        self::helper();
    }
}
";
        let dir = repo(&[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            (
                "src/lib.rs",
                "pub mod commands;\npub mod a;\npub fn top() {}\npub fn parse() {}\n",
            ),
            ("src/main.rs", "fn top() {}\nfn main() {}\n"),
            (
                "src/commands/mod.rs",
                "pub mod build;\npub fn require_engine() {}\n",
            ),
            (
                "src/commands/build.rs",
                "pub fn run() {\n    super::require_engine();\n    crate::top();\n}\n",
            ),
            ("src/a.rs", a),
            ("src/a/b.rs", "pub fn h() {}\n"),
            ("src/b.rs", "pub fn h() {}\n"),
        ]);
        let f = NodeKind::Function;
        let nodes = vec![
            node(
                "toml",
                "Cargo.toml",
                NodeKind::Unknown,
                "Cargo.toml",
                (1, 1),
            ),
            node("lib_top", "top()", f, "src/lib.rs", (3, 3)),
            node("lib_parse", "parse()", f, "src/lib.rs", (4, 4)),
            node("main_top", "top()", f, "src/main.rs", (1, 1)),
            node("req", "require_engine()", f, "src/commands/mod.rs", (2, 2)),
            node("build_run", "run()", f, "src/commands/build.rs", (1, 4)),
            node("a_parse", "parse()", f, "src/a.rs", (2, 2)),
            node("a_helper", "helper()", f, "src/a.rs", (3, 3)),
            node("tests_helper", "helper()", f, "src/a.rs", (7, 7)),
            node("t", "t()", f, "src/a.rs", (8, 12)),
            node("ab_h", "h()", f, "src/a/b.rs", (1, 1)),
            node("b_h", "h()", f, "src/b.rs", (1, 1)),
        ];
        let got = infer(&SourceRoots::single(dir.path()), &nodes, &[]);
        let mut pairs = found(&got);
        pairs.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        assert_eq!(
            pairs,
            [
                ("build_run", "lib_top", SCORE_TYPED),
                ("build_run", "req", SCORE_TYPED),
                ("t", "a_parse", SCORE_TYPED),
                ("t", "ab_h", SCORE_TYPED),
            ]
        );
    }

    /// No module path reaches a function nested in another or in an inline
    /// module; a `[lib]` name is the crate's name; two packages of one name
    /// split the call; `crate` from a module with no known root means nothing.
    #[test]
    fn module_paths_skip_nested_functions_and_unknown_roots() {
        let main = "\
mod m;
fn main() {
    m::run();
    util_core::helper();
    shared::go();
    m::inner();
}
";
        let m = "\
pub use self::imp::run;
mod imp;
pub fn outer() {
    fn inner() {}
    inner();
}
#[cfg(test)]
mod tests {
    fn run() {}
}
";
        let dir = repo(&[
            ("app/Cargo.toml", "[package]\nname = \"app\"\n"),
            (
                "util/Cargo.toml",
                "[package]\nname = \"my-util\"\n\n[lib]\nname = \"util_core\"\n",
            ),
            ("shared/Cargo.toml", "[package]\nname = \"shared\"\n"),
            ("copy/Cargo.toml", "[package]\nname = \"shared\"\n"),
            ("app/src/main.rs", main),
            ("app/src/m.rs", m),
            ("util/src/lib.rs", "pub fn helper() {}\n"),
            ("shared/src/lib.rs", "pub fn go() {}\n"),
            ("copy/src/lib.rs", "pub fn go() {}\n"),
            (
                "tests/common/mod.rs",
                "pub mod util;\npub fn g() {\n    crate::util::h();\n}\n",
            ),
            ("tests/common/util.rs", "pub fn h() {}\n"),
        ]);
        let f = NodeKind::Function;
        let toml = |id: &str, file: &str| node(id, "Cargo.toml", NodeKind::Unknown, file, (1, 1));
        let nodes = vec![
            toml("app_toml", "app/Cargo.toml"),
            toml("util_toml", "util/Cargo.toml"),
            toml("shared_toml", "shared/Cargo.toml"),
            toml("copy_toml", "copy/Cargo.toml"),
            node("main_fn", "main()", f, "app/src/main.rs", (2, 7)),
            node("outer", "outer()", f, "app/src/m.rs", (3, 6)),
            node("inner", "inner()", f, "app/src/m.rs", (4, 4)),
            node("test_run", "run()", f, "app/src/m.rs", (9, 9)),
            node("helper", "helper()", f, "util/src/lib.rs", (1, 1)),
            node("shared_go", "go()", f, "shared/src/lib.rs", (1, 1)),
            node("copy_go", "go()", f, "copy/src/lib.rs", (1, 1)),
            node("g", "g()", f, "tests/common/mod.rs", (2, 4)),
            node("h", "h()", f, "tests/common/util.rs", (1, 1)),
        ];
        let got = infer(&SourceRoots::single(dir.path()), &nodes, &[]);
        let mut pairs = found(&got);
        pairs.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        assert_eq!(
            pairs,
            [
                ("main_fn", "copy_go", SCORE_BY_NAME),
                ("main_fn", "helper", SCORE_TYPED),
                ("main_fn", "shared_go", SCORE_BY_NAME),
            ]
        );
    }

    #[test]
    fn a_call_graphify_records_is_not_added_again() {
        let dir = repo(&[("src/lib.rs", SRC)]);
        let (nodes, mut edges) = shapes();
        edges.push(edge("one", "sq_area", "calls"));
        let got = infer(&SourceRoots::single(dir.path()), &nodes, &edges);
        assert!(
            !found(&got)
                .iter()
                .any(|&(s, t, _)| (s, t) == ("one", "sq_area"))
        );
    }

    #[test]
    fn too_many_methods_of_one_name_give_no_guess() {
        let mut src = String::from("fn guess(x: X) { y().run(); }\n");
        let mut nodes = vec![node(
            "guess",
            "guess()",
            NodeKind::Function,
            "src/lib.rs",
            (1, 1),
        )];
        let mut edges = Vec::new();
        for i in 0..=MAX_BY_NAME {
            src.push_str(&format!(
                "struct T{i};\nimpl T{i} {{ fn run(&self) {{}} }}\n"
            ));
            let (t, m) = (format!("t{i}"), format!("t{i}_run"));
            nodes.push(node(
                &t,
                &format!("T{i}"),
                NodeKind::Struct,
                "src/lib.rs",
                (2, 2),
            ));
            nodes.push(node(&m, ".run()", NodeKind::Method, "src/lib.rs", (3, 3)));
            edges.push(edge(&t, &m, "method"));
        }
        let dir = repo(&[("src/lib.rs", &src)]);
        assert!(infer(&SourceRoots::single(dir.path()), &nodes, &edges).is_empty());
    }

    #[test]
    fn unreadable_files_and_outside_paths_add_nothing() {
        let dir = repo(&[]);
        let mut nodes = shapes().0;
        nodes[7].file = Some("../escape.rs".into());
        assert!(infer(&SourceRoots::single(dir.path()), &nodes, &shapes().1).is_empty());
    }

    #[test]
    fn name_only_stays_in_the_callers_package_and_skips_std_names() {
        let a = "fn guess() { y().area(); y().len(); }\n";
        let b = "struct Sq;\nimpl Sq { fn area(&self) {} fn len(&self) {} }\n";
        let nodes = vec![
            node("pa", "a", NodeKind::Unknown, "a/Cargo.toml", (1, 1)),
            node("pb", "b", NodeKind::Unknown, "b/Cargo.toml", (1, 1)),
            node(
                "guess",
                "guess()",
                NodeKind::Function,
                "a/src/lib.rs",
                (1, 1),
            ),
            node("sq", "Sq", NodeKind::Struct, "b/src/lib.rs", (1, 1)),
            node(
                "sq_area",
                ".area()",
                NodeKind::Method,
                "b/src/lib.rs",
                (2, 2),
            ),
            node("sq_len", ".len()", NodeKind::Method, "b/src/lib.rs", (2, 2)),
            node(
                "a_area",
                ".area()",
                NodeKind::Method,
                "a/src/lib.rs",
                (1, 1),
            ),
            node("a_len", ".len()", NodeKind::Method, "a/src/lib.rs", (1, 1)),
        ];
        let edges = vec![
            edge("sq", "sq_area", "method"),
            edge("sq", "sq_len", "method"),
            edge("guess", "a_area", "method"),
            edge("guess", "a_len", "method"),
        ];
        let dir = repo(&[
            ("a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("b/Cargo.toml", "[package]\nname = \"b\"\n"),
            ("a/src/lib.rs", a),
            ("b/src/lib.rs", b),
        ]);
        assert_eq!(
            found(&infer(&SourceRoots::single(dir.path()), &nodes, &edges)),
            [("guess", "a_area", SCORE_BY_NAME)]
        );
    }

    #[test]
    fn a_member_called_examples_is_not_a_crate_root_directory() {
        // In a system the member `examples` holds `lib.rs` and its module
        // `util.rs`; `util.rs` is a module of the library, not an example.
        let nodes = vec![
            node(
                "helper",
                "helper()",
                NodeKind::Function,
                "examples/lib.rs",
                (1, 1),
            ),
            node(
                "run",
                "run()",
                NodeKind::Function,
                "examples/util.rs",
                (1, 1),
            ),
        ];
        let dir = repo(&[
            ("ex/lib.rs", "pub fn helper() {}\nmod util;\n"),
            ("ex/util.rs", "pub fn run() { crate::helper(); }\n"),
        ]);
        let roots = SourceRoots::system([("examples", dir.path().join("ex"))]);
        assert_eq!(
            found(&infer(&roots, &nodes, &[])),
            [("run", "helper", SCORE_TYPED)]
        );
    }

    #[test]
    fn the_innermost_callable_is_the_caller() {
        let src = "fn outer() {\n    fn inner(s: Sq) { s.area(); }\n}\nstruct Sq;\nimpl Sq { fn area(&self) {} }\n";
        let f = "src/lib.rs";
        let nodes = vec![
            node("outer", "outer()", NodeKind::Function, f, (1, 3)),
            node("inner", "inner()", NodeKind::Function, f, (2, 2)),
            node("sq", "Sq", NodeKind::Struct, f, (4, 4)),
            node("sq_area", ".area()", NodeKind::Method, f, (5, 5)),
        ];
        let edges = vec![edge("sq", "sq_area", "method")];
        let dir = repo(&[(f, src)]);
        assert_eq!(
            found(&infer(&SourceRoots::single(dir.path()), &nodes, &edges)),
            [("inner", "sq_area", SCORE_TYPED)]
        );
    }

    #[test]
    fn a_type_of_another_crate_is_matched_only_when_imported() {
        let a = "pub struct Command;\nimpl Command { pub fn new() -> Self { Command } }\n";
        let b = "use std::process::Command;\nfn run() { Command::new(); }\n";
        let c = "use a::Command;\nfn go() { Command::new(); }\n";
        let mut nodes = vec![
            node("pa", "a", NodeKind::Unknown, "a/Cargo.toml", (1, 1)),
            node("pb", "b", NodeKind::Unknown, "b/Cargo.toml", (1, 1)),
            node("pc", "c", NodeKind::Unknown, "c/Cargo.toml", (1, 1)),
            node("cmd", "Command", NodeKind::Struct, "a/src/lib.rs", (1, 1)),
            node(
                "cmd_new",
                ".new()",
                NodeKind::Method,
                "a/src/lib.rs",
                (2, 2),
            ),
            node("run", "run()", NodeKind::Function, "b/src/lib.rs", (2, 2)),
            node("go", "go()", NodeKind::Function, "c/src/lib.rs", (2, 2)),
            node("c_file", "lib.rs", NodeKind::File, "c/src/lib.rs", (1, 1)),
        ];
        nodes[4].signature = Some("pub fn new() -> Self".into());
        let edges = vec![
            edge("cmd", "cmd_new", "method"),
            edge("c_file", "cmd", "imports_from"),
        ];
        let dir = repo(&[
            ("a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("b/Cargo.toml", "[package]\nname = \"b\"\n"),
            ("c/Cargo.toml", "[workspace]\n[package]\nname = \"c\"\n"),
            ("a/src/lib.rs", a),
            ("b/src/lib.rs", b),
            ("c/src/lib.rs", c),
        ]);
        assert_eq!(
            found(&infer(&SourceRoots::single(dir.path()), &nodes, &edges)),
            [("go", "cmd_new", SCORE_TYPED)]
        );
    }

    #[test]
    fn a_default_method_some_implementer_keeps_is_a_target() {
        let src = "\
trait Shape { fn twice(&self) {} }
struct Sq;
impl Shape for Sq { fn twice(&self) {} }
struct Ci;
impl Shape for Ci {}
fn many<T: Shape>(t: T) { t.twice() }
";
        let f = "src/lib.rs";
        let nodes = vec![
            node("shape", "Shape", NodeKind::Trait, f, (1, 1)),
            node("shape_twice", ".twice()", NodeKind::Method, f, (1, 1)),
            node("sq", "Sq", NodeKind::Struct, f, (2, 2)),
            node("sq_twice", ".twice()", NodeKind::Method, f, (3, 3)),
            node("ci", "Ci", NodeKind::Struct, f, (4, 4)),
            node("many", "many()", NodeKind::Function, f, (6, 6)),
        ];
        let edges = vec![
            edge("shape", "shape_twice", "method"),
            edge("sq", "sq_twice", "method"),
            edge("sq", "shape", "implements"),
            edge("ci", "shape", "implements"),
        ];
        let dir = repo(&[(f, src)]);
        assert_eq!(
            found(&infer(&SourceRoots::single(dir.path()), &nodes, &edges)),
            [
                ("many", "shape_twice", SCORE_BY_NAME),
                ("many", "sq_twice", SCORE_BY_NAME)
            ]
        );
    }

    #[test]
    fn a_value_from_a_function_is_typed_only_when_it_returns_the_type() {
        let src = "\
struct Client;
impl Client { fn new() -> Self { Client } fn builder() -> Builder { Builder } fn timeout(&self) {} fn go(&self) {} }
fn a() { let c = Client::new(); c.timeout(); }
fn b() { let k = Client::builder(); k.timeout(); }
";
        let f = "src/lib.rs";
        let mut nodes = vec![
            node("client", "Client", NodeKind::Struct, f, (1, 1)),
            node("new", ".new()", NodeKind::Method, f, (2, 2)),
            node("builder", ".builder()", NodeKind::Method, f, (2, 2)),
            node("timeout", ".timeout()", NodeKind::Method, f, (2, 2)),
            node("a", "a()", NodeKind::Function, f, (3, 3)),
            node("b", "b()", NodeKind::Function, f, (4, 4)),
        ];
        nodes[1].signature = Some("fn new() -> Self".into());
        nodes[2].signature = Some("fn builder() -> Builder".into());
        let edges = vec![
            edge("client", "new", "method"),
            edge("client", "builder", "method"),
            edge("client", "timeout", "method"),
        ];
        let dir = repo(&[(f, src)]);
        let got = infer(&SourceRoots::single(dir.path()), &nodes, &edges);
        let typed: Vec<_> = got
            .iter()
            .filter(|e| e.context.as_deref() == Some(CONTEXT_TYPED))
            .map(|e| (e.source.as_str(), e.target.as_str()))
            .collect();
        assert_eq!(typed, [("a", "new"), ("a", "timeout"), ("b", "builder")]);
        // `k` is a `Builder`: its `timeout` is only a guess by name.
        let guessed: Vec<_> = got
            .iter()
            .filter(|e| e.context.as_deref() == Some(CONTEXT_BY_NAME))
            .map(|e| (e.source.as_str(), e.target.as_str(), e.score.unwrap()))
            .collect();
        assert_eq!(guessed, [("b", "timeout", SCORE_BY_NAME)]);
        assert!(returns_type(
            "pub fn new(x: u8) -> Self\nwhere\n    X: Y",
            "Client"
        ));
        assert!(returns_type("fn make() -> Client<T>", "Client"));
        assert!(!returns_type("fn make() -> Result<Self, E>", "Client"));
        assert!(returns_type(
            "fn with<F>(f: F) -> Self where F: Fn() -> u8",
            "Client"
        ));
        assert!(!returns_type("fn s() -> Somewhere", "Some"));
        assert!(returns_type("fn s() -> Somewhere", "Somewhere"));
        assert!(!returns_type("fn f(g: fn() -> Client)", "Client"));
    }
}
