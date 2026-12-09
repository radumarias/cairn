//! Calls graphify misses, resolved from the Rust source.
//!
//! graphify 0.9.128 writes a `calls` edge for a plain function call but none
//! for a method called on a value (`svc.create(..)`, `self.store.save(..)`) or
//! for a function called through a type (`MemoryStore::empty()`). [`infer`]
//! reads each Rust file's [`call_sites`](crate::lang::rust::call_sites) and
//! resolves them against the graph's `method` and `implements` edges.
//!
//! Every edge it returns is a `calls` edge, [`Confidence::Inferred`], with a
//! `context` that starts with [`CONTEXT_PREFIX`], so it can be told apart from
//! graphify's own:
//!
//! | Receiver | Target | Score |
//! | --- | --- | --- |
//! | a type in the repository | that type's method of the name (or the default method of a trait it implements) | [`SCORE_TYPED`] when one method fits, [`SCORE_BY_NAME`] each when several do |
//! | a generic or `dyn` bounded by a trait | the method of each type in the repository that implements the trait, or the trait's own method when none does | [`SCORE_TYPED`] when one method fits, [`SCORE_BY_NAME`] each when several do |
//! | a type outside the repository (`String`, `Vec`) | none | |
//! | unknown | every method of that name in the caller's own Cargo package, when there are one to [`MAX_BY_NAME`] and the name is not one std types commonly have ([`STD_METHOD_NAMES`]) | [`SCORE_BY_NAME`] |
//!
//! graphify scores its own `calls` edges 0.85, so a threshold of 0.8 (the
//! checkpoint rule of #71) admits a typed Cairn call and refuses a name-only one.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use cairn_core::{Confidence, Edge, Node, NodeId, NodeKind, Relation};
use rayon::prelude::*;

use crate::lang::rust::{CallSite, Receiver, call_sites};
use crate::{match_keys, read_inside};

/// The start of the `context` of every edge [`infer`] returns.
pub const CONTEXT_PREFIX: &str = "cairn:";
/// The `context` of a call resolved through the receiver's type.
pub const CONTEXT_TYPED: &str = "cairn: call inferred from the receiver's type";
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
    "and_then",
    "as_bytes",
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
    "drain",
    "ends_with",
    "entry",
    "eq",
    "err",
    "expect",
    "extend",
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
    "is_none",
    "is_some",
    "iter",
    "iter_mut",
    "join",
    "keys",
    "last",
    "len",
    "lines",
    "lock",
    "map",
    "map_err",
    "max",
    "min",
    "new",
    "next",
    "ok",
    "ok_or",
    "or_default",
    "or_insert",
    "parent",
    "parse",
    "partial_cmp",
    "pop",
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
    "sum",
    "take",
    "to_owned",
    "to_string",
    "to_vec",
    "trim",
    "unwrap",
    "unwrap_or",
    "unwrap_or_default",
    "unwrap_or_else",
    "values",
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

/// The `calls` edges graphify left out, resolved from the Rust files under
/// `repo`.
///
/// `nodes` must be enriched (see [`crate::enrich`]): a call's caller is the
/// innermost function, method or test node whose span holds the call's line,
/// and a trait is told from a type by its kind. `edges` are the graph's edges;
/// a call graphify already records is not returned again. Files are read with
/// the same confinement to `repo` as enrichment, and a file that cannot be
/// read or parsed adds nothing. The result is sorted by file, line and target
/// and holds at most one edge per caller and target.
pub fn infer<'a>(
    repo: &Path,
    nodes: &[Node],
    edges: impl IntoIterator<Item = &'a Edge>,
) -> Vec<Edge> {
    let index = Index::build(nodes, edges);
    let root = repo.canonicalize();
    let files: BTreeSet<&str> = nodes
        .iter()
        .filter(|n| n.kind != NodeKind::External)
        .filter_map(|n| n.file.as_deref())
        .filter(|f| f.ends_with(".rs"))
        .collect();
    let mut found: Vec<Edge> = files
        .into_par_iter()
        .flat_map_iter(|file| {
            let sites = read_inside(&root, file)
                .ok()
                .and_then(|b| call_sites(&String::from_utf8_lossy(&b)).ok())
                .unwrap_or_default();
            sites
                .into_iter()
                .flat_map(|site| index.resolve(file, &site))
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
                if e.score > out[i].score {
                    out[i].score = e.score;
                    out[i].context = e.context;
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
    /// Callable nodes (functions, methods, tests) by file, for finding callers.
    callers: HashMap<&'n str, Vec<&'n Node>>,
    /// Methods by owner name, then method name.
    methods: HashMap<String, BTreeMap<String, Vec<&'n NodeId>>>,
    /// Every method by name.
    by_name: HashMap<String, Vec<&'n NodeId>>,
    /// Owner names that are traits.
    traits: HashSet<String>,
    /// Trait name to the names of the types that implement it.
    implementers: HashMap<String, BTreeSet<String>>,
    /// Type name to the names of the traits it implements.
    implemented: HashMap<String, BTreeSet<String>>,
    /// `calls` edges already in the graph.
    existing: HashSet<(NodeId, NodeId)>,
    /// Each method's file.
    file_of: HashMap<&'n NodeId, &'n str>,
    /// The directories of the Cargo packages in the graph, each `""` or
    /// ending in `/`, longest first.
    packages: Vec<String>,
}

/// The directories of the Cargo packages among `nodes` (a node whose file is a
/// `Cargo.toml` and whose label is not the file's name), longest first.
fn package_dirs(nodes: &[Node]) -> Vec<String> {
    let mut dirs: Vec<String> = nodes
        .iter()
        .filter_map(|n| {
            let file = n.file.as_deref()?;
            let (dir, base) = file.rsplit_once('/').unwrap_or(("", file));
            (base == "Cargo.toml" && n.label != base).then(|| {
                if dir.is_empty() {
                    String::new()
                } else {
                    format!("{dir}/")
                }
            })
        })
        .collect();
    dirs.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    dirs.dedup();
    dirs
}

/// The last name [`match_keys`] gives: `MemoryStore` for
/// `impl Store for MemoryStore`, `save` for `.save()`.
fn key(label: &str) -> Option<String> {
    match_keys(label).pop()
}

impl<'n> Index<'n> {
    fn build<'a>(nodes: &'n [Node], edges: impl IntoIterator<Item = &'a Edge>) -> Self {
        let by_id: HashMap<&NodeId, &Node> = nodes.iter().map(|n| (&n.id, n)).collect();
        let mut callers: HashMap<&str, Vec<&Node>> = HashMap::new();
        for n in nodes {
            if matches!(
                n.kind,
                NodeKind::Function | NodeKind::Method | NodeKind::Test
            ) && let (Some(f), Some(_)) = (n.file.as_deref(), n.span)
            {
                callers.entry(f).or_default().push(n);
            }
        }
        let mut index = Index {
            callers,
            methods: HashMap::new(),
            by_name: HashMap::new(),
            traits: HashSet::new(),
            implementers: HashMap::new(),
            implemented: HashMap::new(),
            existing: HashSet::new(),
            file_of: nodes
                .iter()
                .filter_map(|n| Some((&n.id, n.file.as_deref()?)))
                .collect(),
            packages: package_dirs(nodes),
        };
        let mut seen_methods: HashSet<&NodeId> = HashSet::new();
        for e in edges {
            match e.relation.as_str() {
                Relation::METHOD => {
                    let (Some(owner), Some(method)) = (by_id.get(&e.source), by_id.get(&e.target))
                    else {
                        continue;
                    };
                    let (Some(o), Some(m)) = (key(&owner.label), key(&method.label)) else {
                        continue;
                    };
                    if owner.kind == NodeKind::Trait {
                        index.traits.insert(o.clone());
                    }
                    let list = index
                        .methods
                        .entry(o)
                        .or_default()
                        .entry(m.clone())
                        .or_default();
                    if !list.contains(&&method.id) {
                        list.push(&method.id);
                    }
                    if seen_methods.insert(&method.id) {
                        index.by_name.entry(m).or_default().push(&method.id);
                    }
                }
                Relation::IMPLEMENTS => {
                    let (Some(ty), Some(tr)) = (by_id.get(&e.source), by_id.get(&e.target)) else {
                        continue;
                    };
                    let (Some(ty), Some(tr)) = (key(&ty.label), key(&tr.label)) else {
                        continue;
                    };
                    index.traits.insert(tr.clone());
                    index
                        .implementers
                        .entry(tr.clone())
                        .or_default()
                        .insert(ty.clone());
                    index.implemented.entry(ty).or_default().insert(tr);
                }
                Relation::CALLS => {
                    index.existing.insert((e.source.clone(), e.target.clone()));
                }
                _ => {}
            }
        }
        index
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

    /// The methods named `name` on the type or trait `owner`.
    fn methods_of(&self, owner: &str, name: &str) -> &[&'n NodeId] {
        self.methods
            .get(owner)
            .and_then(|m| m.get(name))
            .map_or(&[], Vec::as_slice)
    }

    /// The methods a call to `name` on a value bounded by `traits` can reach.
    fn through_traits(&self, traits: &[String], name: &str) -> Vec<&'n NodeId> {
        let mut out = Vec::new();
        for tr in traits {
            let mut from_impls: Vec<&NodeId> = self
                .implementers
                .get(tr)
                .into_iter()
                .flatten()
                .flat_map(|ty| self.methods_of(ty, name).iter().copied())
                .collect();
            if from_impls.is_empty() {
                from_impls = self.methods_of(tr, name).to_vec();
            }
            out.extend(from_impls);
        }
        out
    }

    /// The targets of one call and how the call was resolved.
    fn targets(&self, caller_file: &str, site: &CallSite) -> (Vec<&'n NodeId>, bool) {
        let name = site.name.as_str();
        let mut out = match &site.receiver {
            Receiver::Type(ty) if self.traits.contains(ty) => {
                (self.through_traits(std::slice::from_ref(ty), name), true)
            }
            Receiver::Type(ty) => {
                let mut found = self.methods_of(ty, name).to_vec();
                if found.is_empty() {
                    // A default method of a trait the type implements.
                    for tr in self.implemented.get(ty).into_iter().flatten() {
                        found.extend(self.methods_of(tr, name).iter().copied());
                    }
                }
                (found, true)
            }
            Receiver::Bounds(traits) => (self.through_traits(traits, name), true),
            Receiver::Unknown if STD_METHOD_NAMES.contains(&name) => (Vec::new(), false),
            Receiver::Unknown => {
                let home = self.package_of(caller_file);
                let found: Vec<&NodeId> = self
                    .by_name
                    .get(name)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|m| {
                        self.file_of
                            .get(m)
                            .is_some_and(|f| self.package_of(f) == home)
                    })
                    .collect();
                if found.len() > MAX_BY_NAME {
                    (Vec::new(), false)
                } else {
                    (found, false)
                }
            }
        };
        out.0.sort();
        out.0.dedup();
        out
    }

    fn resolve(&self, file: &str, site: &CallSite) -> Vec<Edge> {
        let Some(caller) = self.caller(file, site.line) else {
            return Vec::new();
        };
        let (targets, typed) = self.targets(file, site);
        let (score, context) = if typed && targets.len() == 1 {
            (SCORE_TYPED, CONTEXT_TYPED)
        } else if typed {
            (SCORE_BY_NAME, CONTEXT_TYPED)
        } else {
            (SCORE_BY_NAME, CONTEXT_BY_NAME)
        };
        targets
            .into_iter()
            .map(|t| Edge {
                source: caller.id.clone(),
                target: t.clone(),
                relation: Relation::new(Relation::CALLS),
                confidence: Confidence::Inferred,
                score: Some(score),
                file: Some(file.to_owned()),
                line: Some(site.line),
                context: Some(context.to_owned()),
            })
            .collect()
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
        let got = infer(dir.path(), &nodes, &edges);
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
    }

    #[test]
    fn a_call_graphify_records_is_not_added_again() {
        let dir = repo(&[("src/lib.rs", SRC)]);
        let (nodes, mut edges) = shapes();
        edges.push(edge("one", "sq_area", "calls"));
        let got = infer(dir.path(), &nodes, &edges);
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
        assert!(infer(dir.path(), &nodes, &edges).is_empty());
    }

    #[test]
    fn unreadable_files_and_outside_paths_add_nothing() {
        let dir = repo(&[]);
        let mut nodes = shapes().0;
        nodes[7].file = Some("../escape.rs".into());
        assert!(infer(dir.path(), &nodes, &shapes().1).is_empty());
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
        let dir = repo(&[("a/src/lib.rs", a), ("b/src/lib.rs", b)]);
        assert_eq!(
            found(&infer(dir.path(), &nodes, &edges)),
            [("guess", "a_area", SCORE_BY_NAME)]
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
            found(&infer(dir.path(), &nodes, &edges)),
            [("inner", "sq_area", SCORE_TYPED)]
        );
    }
}
