//! The default detectors.

use cairn_core::{Node, NodeCategory, NodeId, NodeKind, Relation};
use cairn_graph::load::Graph;

use super::{Context, Detector, EntryKind, EntryPoint};

/// The node's file as a path inside its repository, which is what the path
/// rules read: `src/main.rs` for `cli/src/main.rs` in a system
/// ([`Graph::file_in_repo`]), `Node.file` for one repository. A node the
/// graph does not hold keeps its own file.
pub(crate) fn repo_file<'a>(graph: &'a Graph, node: &'a Node) -> Option<&'a str> {
    if graph.node(&node.id).is_some() {
        graph.file_in_repo(&node.id).or(node.file.as_deref())
    } else {
        node.file.as_deref()
    }
}

/// [`repo_file`] of the graph's node with this id.
pub(crate) fn repo_file_of<'a>(graph: &'a Graph, id: &NodeId) -> Option<&'a str> {
    repo_file(graph, graph.node(id)?)
}

/// Whether a node is test code: a test, or in a test file. The file is
/// classified from its path inside its repository, so this holds before
/// enrichment too, and a member of a system named `tests` is not all tests.
pub(crate) fn is_test_node(graph: &Graph, node: &Node) -> bool {
    node.kind == NodeKind::Test
        || node.category == NodeCategory::Test
        || repo_file(graph, node).is_some_and(|f| cairn_enrich::classify(f) == NodeCategory::Test)
}

/// The name of a callable node: its label without a leading `.` (graphify
/// writes methods as `.name()`) and without a trailing `()`.
pub(crate) fn bare_name(node: &Node) -> &str {
    let label = node.label.strip_prefix('.').unwrap_or(&node.label);
    label.strip_suffix("()").unwrap_or(label)
}

/// Whether a node is something that runs: a function, method or test, or
/// before enrichment a label graphify writes with `()`.
pub(crate) fn is_callable(node: &Node) -> bool {
    match node.kind {
        NodeKind::Function | NodeKind::Method | NodeKind::Test => true,
        NodeKind::Unknown => node.label.ends_with("()"),
        _ => false,
    }
}

/// Whether a node is a method: enriched as one, or labelled `.name()`.
fn is_method(node: &Node) -> bool {
    node.kind == NodeKind::Method || node.label.starts_with('.')
}

/// Whether a node is in the repository: it has a file and is not an
/// external name.
fn in_repo(node: &Node) -> bool {
    node.file.is_some() && node.kind != NodeKind::External
}

/// The last segment of a `/`-separated path.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether `file` is the root of a binary target: `src/main.rs` of a Cargo
/// package, `src/bin/<name>.rs` or `src/bin/<name>/main.rs`, a Go
/// `main.go`, or a Python `__main__.py`.
fn is_binary_root(file: &str) -> bool {
    let segments: Vec<&str> = file.split('/').collect();
    match segments.as_slice() {
        [.., "src", "main.rs"] => true,
        [.., "src", "bin", name] if name.ends_with(".rs") => true,
        [.., "src", "bin", _, "main.rs"] => true,
        [.., last] => *last == "main.go" || *last == "__main__.py",
        [] => false,
    }
}

/// How surely a `main` in `file` is where the program starts, for ranking
/// several: 0 for the main binary of a package (`src/main.rs`, a Go
/// `main.go`, a Python `__main__.py`), 1 for another binary target
/// (`src/bin/<name>.rs`, `src/bin/<name>/main.rs`), 2 for any other file and
/// 3 for a file [beside the program](is_beside_the_program). Lower is surer.
pub fn main_rank(file: &str) -> u8 {
    if is_beside_the_program(file) {
        return 3;
    }
    if file.ends_with("/src/main.rs")
        || file == "src/main.rs"
        || matches!(file_name(file), "main.go" | "__main__.py")
    {
        0
    } else if is_binary_root(file) {
        1
    } else {
        2
    }
}

/// Whether `file` holds code that runs at build time or apart from the
/// program: a Cargo build script, an example or a benchmark. Its `main` is
/// not where a request starts. A build script sits beside `Cargo.toml`, so a
/// `build.rs` under `src/` (a `build` module, or a `src/bin/build.rs`
/// binary) is program code.
fn is_tooling(file: &str) -> bool {
    let segments: Vec<&str> = file.split('/').collect();
    let build_script = segments
        .split_last()
        .is_some_and(|(last, dirs)| *last == "build.rs" && !dirs.contains(&"src"));
    build_script
        || segments
            .iter()
            .any(|s| matches!(*s, "examples" | "benches" | "benchmarks"))
}

/// Whether `file` stands beside the program rather than in it: a build
/// script, an example or benchmark (see `is_tooling`), or fixtures and test
/// data (a directory named `fixtures`, `testdata`, `test-data`, `test_data`
/// or `__fixtures__`). Its `main` is another program, such as a sample
/// repository a test reads, and not where this one starts.
pub fn is_beside_the_program(file: &str) -> bool {
    is_tooling(file)
        || file.split('/').any(|s| {
            matches!(
                s,
                "fixtures" | "testdata" | "test-data" | "test_data" | "__fixtures__"
            )
        })
}

/// Whether `file` is the root of a library: `lib.rs`, a Python package's
/// `__init__.py`, or a JavaScript or TypeScript `index` file.
fn is_library_root(file: &str) -> bool {
    matches!(
        file_name(file),
        "lib.rs"
            | "__init__.py"
            | "index.ts"
            | "index.tsx"
            | "index.js"
            | "index.mjs"
            | "index.cjs"
    )
}

/// Whether a node of a library root is public. A Rust function is public
/// when its signature starts with a bare `pub` (not `pub(crate)` and the
/// like); before enrichment the signature is unknown and it is taken as
/// public. A Python name with a leading `_` is private. A JavaScript or
/// TypeScript function is public when its known signature starts with
/// `export`, or when no signature is known.
fn is_public(node: &Node) -> bool {
    let file = node.file.as_deref().unwrap_or_default();
    if file.ends_with(".rs") {
        return node.signature.as_deref().is_none_or(|s| {
            s.trim_start()
                .strip_prefix("pub")
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))
        });
    }
    if file.ends_with(".py") {
        return !bare_name(node).starts_with('_');
    }
    // JavaScript and TypeScript: exported, when the signature is known.
    node.signature
        .as_deref()
        .is_none_or(|s| s.trim_start().starts_with("export"))
}

/// A candidate entry: a callable, in-repository node that is not test code.
fn production_callable(graph: &Graph, node: &Node) -> bool {
    in_repo(node) && is_callable(node) && !is_test_node(graph, node)
}

/// The `main` of a binary target, or the function a binary root that has
/// none imports or calls (as `__main__.py` does with `from .cli import main`).
#[derive(Debug, Clone, Copy, Default)]
pub struct BinaryTargets;

impl Detector for BinaryTargets {
    fn name(&self) -> &'static str {
        "binary-targets"
    }

    fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint> {
        let graph = cx.graph();
        let nodes = cx.nodes();
        let mut out = Vec::new();
        let roots = nodes
            .iter()
            .filter(|n| repo_file(graph, n).is_some_and(is_binary_root))
            .filter(|n| !is_test_node(graph, n));
        let mut files: Vec<&str> = roots.filter_map(|n| n.file.as_deref()).collect();
        files.sort_unstable();
        files.dedup();
        for file in files {
            let mains: Vec<&Node> = nodes
                .iter()
                .copied()
                .filter(|n| n.file.as_deref() == Some(file))
                .filter(|n| {
                    production_callable(graph, n) && !is_method(n) && bare_name(n) == "main"
                })
                .collect();
            if !mains.is_empty() {
                out.extend(mains.into_iter().map(|n| EntryPoint {
                    node: n.id.clone(),
                    kind: EntryKind::Binary,
                    why: format!("`main` in {file} runs when the program starts."),
                }));
                continue;
            }
            // A root with no `main` of its own runs what it imports or
            // calls at its top level: the file node's own edges.
            let Some(file_node) = nodes
                .iter()
                .find(|n| n.file.as_deref() == Some(file) && n.kind == NodeKind::File)
                .or_else(|| {
                    nodes
                        .iter()
                        .find(|n| n.file.as_deref() == Some(file) && !is_callable(n))
                })
            else {
                continue;
            };
            // Calls before imports, `main` before other names, then id.
            let mut run: Vec<(bool, bool, &Node)> = cx
                .graph()
                .edges()
                .filter(|e| e.source == file_node.id)
                .filter(|e| e.confidence != cairn_core::Confidence::Ambiguous)
                .filter_map(|e| {
                    let calls = match e.relation.as_str() {
                        Relation::CALLS => true,
                        "imports" => false,
                        _ => return None,
                    };
                    let n = cx.node(&e.target)?;
                    (production_callable(graph, n) && !is_method(n)).then_some((
                        !calls,
                        bare_name(n) != "main",
                        n,
                    ))
                })
                .collect();
            run.sort_by(|a, b| (a.0, a.1, &a.2.id).cmp(&(b.0, b.1, &b.2.id)));
            run.dedup_by(|a, b| a.2.id == b.2.id);
            let Some(&(imported, other_name, n)) = run.first() else {
                continue;
            };
            // Of several names a root only imports, none called `main`,
            // which one runs is not known.
            if imported && other_name && run.len() > 1 {
                continue;
            }
            let how = if imported {
                "imports it to run it"
            } else {
                "calls it"
            };
            out.push(EntryPoint {
                node: n.id.clone(),
                kind: EntryKind::Binary,
                why: format!(
                    "`{}` in {} runs when the program starts: {file} {how}.",
                    bare_name(n),
                    n.file.as_deref().unwrap_or_default()
                ),
            });
        }
        out
    }
}

/// Every function called `main` that is not test code, a build script, an
/// example or a benchmark.
#[derive(Debug, Clone, Copy, Default)]
pub struct MainFunctions;

impl Detector for MainFunctions {
    fn name(&self) -> &'static str {
        "main-functions"
    }

    fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint> {
        let graph = cx.graph();
        cx.nodes()
            .into_iter()
            .filter(|n| production_callable(graph, n) && !is_method(n) && bare_name(n) == "main")
            .filter(|n| !repo_file(graph, n).is_some_and(is_tooling))
            .map(|n| EntryPoint {
                node: n.id.clone(),
                kind: EntryKind::Main,
                why: format!(
                    "`main` in {} is where a program built from it starts.",
                    n.file.as_deref().unwrap_or_default()
                ),
            })
            .collect()
    }
}

/// The public free functions defined in a library root.
#[derive(Debug, Clone, Copy, Default)]
pub struct LibraryRoots;

impl Detector for LibraryRoots {
    fn name(&self) -> &'static str {
        "library-roots"
    }

    fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint> {
        let graph = cx.graph();
        cx.nodes()
            .into_iter()
            .filter(|n| repo_file(graph, n).is_some_and(is_library_root))
            .filter(|n| production_callable(graph, n) && !is_method(n) && is_public(n))
            .map(|n| EntryPoint {
                node: n.id.clone(),
                kind: EntryKind::LibraryApi,
                why: format!(
                    "`{}` is public in {}, the library's root, so users call in here.",
                    bare_name(n),
                    n.file.as_deref().unwrap_or_default()
                ),
            })
            .collect()
    }
}

/// Whether a callable is a test: enriched as one; or, in a test file, a
/// node enrichment found to be a plain function or method named like a test
/// (`test_x`, `testX`, `TestX`); or, before enrichment, any callable in a
/// test file. Other functions in test files are helpers.
fn is_test_fn(graph: &Graph, node: &Node) -> bool {
    match node.kind {
        NodeKind::Test => true,
        NodeKind::Function | NodeKind::Method => {
            is_test_node(graph, node) && test_name(bare_name(node))
        }
        _ => is_test_node(graph, node),
    }
}

/// Whether a name reads as a test's: `test`, `test_x`, `testX` or `TestX`.
fn test_name(name: &str) -> bool {
    let rest = name
        .strip_prefix("test")
        .or_else(|| name.strip_prefix("Test"));
    rest.is_some_and(|r| r.is_empty() || r.starts_with('_') || r.starts_with(char::is_uppercase))
}

/// Every test function.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tests;

impl Detector for Tests {
    fn name(&self) -> &'static str {
        "tests"
    }

    fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint> {
        let graph = cx.graph();
        cx.nodes()
            .into_iter()
            .filter(|n| in_repo(n) && is_callable(n) && is_test_fn(graph, n))
            .map(|n| EntryPoint {
                node: n.id.clone(),
                kind: EntryKind::Test,
                why: format!(
                    "`{}` in {} is a test: it calls the code the way a user would.",
                    bare_name(n),
                    n.file.as_deref().unwrap_or_default()
                ),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_roots_are_known_by_path() {
        for f in [
            "src/main.rs",
            "crates/cli/src/main.rs",
            "src/bin/tool.rs",
            "src/bin/tool/main.rs",
            "cmd/server/main.go",
            "inventory/__main__.py",
            "src/bin/__main__.py",
            "src/bin/main.go",
        ] {
            assert!(is_binary_root(f), "{f}");
        }
        for f in [
            "main.rs",
            "src/lib.rs",
            "src/bin/README.md",
            "src/app.rs",
            "",
        ] {
            assert!(!is_binary_root(f), "{f}");
        }
    }

    fn node(label: &str, file: &str, kind: NodeKind, signature: Option<&str>) -> Node {
        Node {
            id: cairn_core::NodeId::new(label),
            label: label.into(),
            kind,
            file: Some(file.into()),
            span: None,
            signature: signature.map(Into::into),
            doc: None,
            community: None,
            content_hash: None,
            category: NodeCategory::Code,
            complexity: None,
            summary: None,
        }
    }

    #[test]
    fn only_a_bare_pub_is_public() {
        let f = |sig: Option<&str>| is_public(&node("f()", "src/lib.rs", NodeKind::Function, sig));
        assert!(f(Some("pub fn f()")));
        assert!(f(Some("pub async fn f()")));
        assert!(f(None));
        assert!(!f(Some("pub(crate) fn f()")));
        assert!(!f(Some("pub(super) fn f()")));
        assert!(!f(Some("fn f()")));
        assert!(!f(Some("pubfn()")));
        let py = |label: &str| is_public(&node(label, "pkg/__init__.py", NodeKind::Function, None));
        assert!(py("run()"));
        assert!(!py("_private()"));
        let ts =
            |sig: Option<&str>| is_public(&node("f()", "src/index.ts", NodeKind::Function, sig));
        assert!(ts(None));
        assert!(ts(Some("export function f()")));
        assert!(!ts(Some("function f()")));
    }

    #[test]
    fn helpers_in_test_files_are_not_tests() {
        let g = cairn_graph::load::parse_graph(
            br#"{"graph": {"schema_version": 1}, "nodes": [], "links": []}"#,
        )
        .unwrap();
        let t = |label: &str, kind| is_test_fn(&g, &node(label, "tests/helpers.py", kind, None));
        assert!(t("test_store()", NodeKind::Function));
        assert!(t("TestStore()", NodeKind::Method));
        assert!(t("check()", NodeKind::Test));
        assert!(!t("make_store()", NodeKind::Function));
        assert!(!t("testdata_dir()", NodeKind::Function));
        assert!(!t("tester()", NodeKind::Function));
        assert!(t("testTotal()", NodeKind::Function));
        assert!(t("test()", NodeKind::Function));
        // Before enrichment every callable in a test file counts.
        assert!(t("make_store()", NodeKind::Unknown));
    }

    #[test]
    fn build_scripts_examples_and_benches_are_not_entries() {
        for f in [
            "build.rs",
            "crates/x/build.rs",
            "examples/demo.rs",
            "benches/b.rs",
        ] {
            assert!(is_tooling(f), "{f}");
        }
        for f in [
            "src/main.rs",
            "src/builder.rs",
            "src/example.rs",
            // A `build` module and a binary named `build` are program code.
            "crates/cli/src/commands/build.rs",
            "src/bin/build.rs",
        ] {
            assert!(!is_tooling(f), "{f}");
        }
    }

    #[test]
    fn fixtures_examples_and_build_scripts_stand_beside_the_program() {
        for f in [
            "fixtures/repos/notes/src/main.rs",
            "tests/fixtures/app.py",
            "pkg/testdata/main.go",
            "test-data/x.rs",
            "test_data/x.py",
            "src/__fixtures__/a.ts",
            "crates/app/examples/demo/src/main.rs",
            "benches/b.rs",
            "crates/app/build.rs",
        ] {
            assert!(is_beside_the_program(f), "{f}");
        }
        for f in [
            "src/main.rs",
            "src/fixture.rs",
            "src/bin/build.rs",
            "crates/cli/src/commands/build.rs",
            "crates/agent/src/bin/fake-agent.rs",
        ] {
            assert!(!is_beside_the_program(f), "{f}");
        }
    }

    #[test]
    fn library_roots_are_known_by_name() {
        for f in ["src/lib.rs", "pkg/__init__.py", "src/index.ts", "index.js"] {
            assert!(is_library_root(f), "{f}");
        }
        for f in ["src/main.rs", "src/indexer.ts", "src/library.rs"] {
            assert!(!is_library_root(f), "{f}");
        }
    }
}
