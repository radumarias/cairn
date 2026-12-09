//! The default detectors.

use cairn_core::{Node, NodeCategory, NodeKind, Relation};

use super::{Context, Detector, EntryKind, EntryPoint};

/// Whether a node is test code: a test, or in a test file. The file is
/// classified from its path, so this holds before enrichment too.
pub(crate) fn is_test_node(node: &Node) -> bool {
    node.kind == NodeKind::Test
        || node.category == NodeCategory::Test
        || node
            .file
            .as_deref()
            .is_some_and(|f| cairn_enrich::classify(f) == NodeCategory::Test)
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
        [.., "src", "bin", name] => name.ends_with(".rs"),
        [.., "src", "bin", _, "main.rs"] => true,
        [.., last] => *last == "main.go" || *last == "__main__.py",
        [] => false,
    }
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
/// when its signature starts with `pub` (unknown before enrichment, so
/// taken as public); a Python name with a leading `_` is private; anything
/// else counts as public.
fn is_public(node: &Node) -> bool {
    let file = node.file.as_deref().unwrap_or_default();
    if file.ends_with(".rs") {
        return node
            .signature
            .as_deref()
            .is_none_or(|s| s.trim_start().starts_with("pub"));
    }
    if file.ends_with(".py") {
        return !bare_name(node).starts_with('_');
    }
    true
}

/// A candidate entry: a callable, in-repository node that is not test code.
fn production_callable(node: &Node) -> bool {
    in_repo(node) && is_callable(node) && !is_test_node(node)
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
        let nodes = cx.nodes();
        let mut out = Vec::new();
        let roots = nodes
            .iter()
            .filter(|n| n.file.as_deref().is_some_and(is_binary_root))
            .filter(|n| !is_test_node(n));
        let mut files: Vec<&str> = roots.filter_map(|n| n.file.as_deref()).collect();
        files.sort_unstable();
        files.dedup();
        for file in files {
            let mains: Vec<&Node> = nodes
                .iter()
                .copied()
                .filter(|n| n.file.as_deref() == Some(file))
                .filter(|n| production_callable(n) && !is_method(n) && bare_name(n) == "main")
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
            let mut run: Vec<&Node> = cx
                .graph()
                .edges()
                .filter(|e| e.source == file_node.id)
                .filter(|e| {
                    matches!(e.relation.as_str(), Relation::CALLS | "imports")
                        && e.confidence != cairn_core::Confidence::Ambiguous
                })
                .filter_map(|e| cx.node(&e.target))
                .filter(|n| production_callable(n) && !is_method(n))
                .collect();
            run.sort_by(|a, b| {
                (bare_name(a) != "main", &a.id).cmp(&(bare_name(b) != "main", &b.id))
            });
            run.dedup_by(|a, b| a.id == b.id);
            if let Some(n) = run.first() {
                let target = n.file.as_deref().unwrap_or_default();
                out.push(EntryPoint {
                    node: n.id.clone(),
                    kind: EntryKind::Binary,
                    why: format!(
                        "`{}` in {target} runs when the program starts: {file} calls it.",
                        bare_name(n)
                    ),
                });
            }
        }
        out
    }
}

/// Every function called `main` that is not test code.
#[derive(Debug, Clone, Copy, Default)]
pub struct MainFunctions;

impl Detector for MainFunctions {
    fn name(&self) -> &'static str {
        "main-functions"
    }

    fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint> {
        cx.nodes()
            .into_iter()
            .filter(|n| production_callable(n) && !is_method(n) && bare_name(n) == "main")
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
        cx.nodes()
            .into_iter()
            .filter(|n| n.file.as_deref().is_some_and(is_library_root))
            .filter(|n| production_callable(n) && !is_method(n) && is_public(n))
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

/// Every test function.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tests;

impl Detector for Tests {
    fn name(&self) -> &'static str {
        "tests"
    }

    fn detect(&self, cx: &Context<'_>) -> Vec<EntryPoint> {
        cx.nodes()
            .into_iter()
            .filter(|n| in_repo(n) && is_callable(n) && is_test_node(n))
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
