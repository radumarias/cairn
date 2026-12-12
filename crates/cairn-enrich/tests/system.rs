//! Enrichment of a system: each file is read from the root of its own
//! repository, and the path rules see the path inside that repository.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::{Node, NodeCategory, NodeId, NodeKind, Span};
use cairn_enrich::{SourceRoots, UnmatchedReason, calls, complexity, concepts, enrich};
use cairn_graph::load::{Graph, SystemMember, load_system_graph};
use support::node;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// The system-notes graph, with the member `core` declared as `core_name`.
/// The members' directories are `notes-core` and `notes-cli`, so neither is
/// called by its member name.
fn system_notes(core_name: &str) -> (Graph, SourceRoots, tempfile::TempDir) {
    let dir = fixtures().join("graphs/system-notes/0.9.128");
    let mut merged: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("merged-graph.json")).unwrap()).unwrap();
    for n in merged["nodes"].as_array_mut().unwrap() {
        if n["repo"] == "core" {
            n["repo"] = core_name.into();
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let merged_path = tmp.path().join("merged-graph.json");
    fs::write(&merged_path, serde_json::to_vec(&merged).unwrap()).unwrap();
    let members = [
        SystemMember {
            name: core_name.into(),
            out_dir: dir.join("core"),
        },
        SystemMember {
            name: "cli".into(),
            out_dir: dir.join("cli"),
        },
    ];
    let graph = load_system_graph(&merged_path, &members).unwrap();
    let repos = fixtures().join("repos/system-notes");
    let roots = SourceRoots::system([
        (core_name, repos.join("notes-core")),
        ("cli", repos.join("notes-cli")),
    ]);
    (graph, roots, tmp)
}

fn by_id<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
    nodes.iter().find(|n| n.id.as_str() == id).unwrap()
}

fn line_count(path: &Path) -> u32 {
    u32::try_from(fs::read_to_string(path).unwrap().lines().count()).unwrap()
}

#[test]
fn both_validate_files_match_their_own_text() {
    let (graph, roots, _tmp) = system_notes("core");
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    let report = enrich(&roots, &mut nodes);
    assert!(report.unmatched.is_empty(), "{:?}", report.unmatched);

    let repos = fixtures().join("repos/system-notes");
    for (file_id, fn_id, dir, name) in [
        (
            "core::src_validate",
            "core::src_validate_check_title",
            "notes-core",
            "check_title",
        ),
        (
            "cli::src_validate",
            "cli::src_validate_check_args",
            "notes-cli",
            "check_args",
        ),
    ] {
        let file = by_id(&nodes, file_id);
        assert_eq!(file.kind, NodeKind::File);
        let lines = line_count(&repos.join(dir).join("src/validate.rs"));
        assert_eq!(
            file.span,
            Some(Span {
                start: 1,
                end: lines
            }),
            "{file_id}"
        );
        let f = by_id(&nodes, fn_id);
        assert_eq!(f.kind, NodeKind::Function);
        assert!(
            f.signature.as_deref().unwrap().contains(name),
            "{fn_id}: {:?}",
            f.signature
        );
    }
    assert_ne!(
        by_id(&nodes, "core::src_validate").content_hash,
        by_id(&nodes, "cli::src_validate").content_hash
    );
}

#[test]
fn the_other_readers_read_each_member_from_its_own_root() {
    let (graph, roots, _tmp) = system_notes("core");
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    enrich(&roots, &mut nodes);
    // Concept tags: `?` in cli's main.rs is found under cli's root.
    let tags = concepts::tag_nodes(&roots, &nodes);
    assert!(
        tags.keys().any(|id| id.as_str().starts_with("cli::")),
        "{tags:?}"
    );
    assert!(
        tags.keys().any(|id| id.as_str().starts_with("core::")),
        "{tags:?}"
    );
    complexity::grade_nodes(&roots, &mut nodes, graph.edges());
    assert!(
        by_id(&nodes, "cli::src_validate_check_args")
            .complexity
            .is_some()
    );
    // Calls inferred from core's sources, which are read under core's root:
    // under a single root the prefixed files are not found and nothing is.
    let inferred = calls::infer(&roots, &nodes, graph.edges());
    assert_eq!(inferred.len(), 4, "{inferred:#?}");
    assert!(
        inferred
            .iter()
            .all(|e| e.file.as_deref() == Some("core/src/lib.rs"))
    );
    let single = calls::infer(
        &SourceRoots::single(fixtures().join("repos/system-notes/notes-core")),
        &nodes,
        graph.edges(),
    );
    assert!(single.is_empty(), "{single:#?}");
}

#[test]
fn a_member_called_tests_keeps_its_source_files_code() {
    let (graph, roots, _tmp) = system_notes("tests");
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    let report = enrich(&roots, &mut nodes);
    assert!(report.unmatched.is_empty(), "{:?}", report.unmatched);
    let in_tests: Vec<&Node> = nodes
        .iter()
        .filter(|n| {
            n.file
                .as_deref()
                .is_some_and(|f| f.starts_with("tests/src/"))
        })
        .collect();
    assert!(!in_tests.is_empty());
    for n in in_tests {
        assert_eq!(n.category, NodeCategory::Code, "{}", n.id);
    }
    // The file stays as the graph names it.
    assert_eq!(
        by_id(&nodes, "core::src_validate").file.as_deref(),
        Some("tests/src/validate.rs")
    );
}

/// Two members side by side: `core` and `cli`, each with a `src/lib.rs`, and
/// a secret beside them.
fn two_members() -> (tempfile::TempDir, SourceRoots) {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in [
        ("core/src/lib.rs", "pub fn core_fn() {}\n"),
        ("cli/src/main.rs", "fn main() {}\n"),
        ("secret.rs", "fn secret() {}\n"),
    ] {
        let p = dir.path().join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let roots = SourceRoots::system([
        ("core", dir.path().join("core")),
        ("cli", dir.path().join("cli")),
    ]);
    (dir, roots)
}

fn reason(report: &cairn_enrich::EnrichReport, id: &str) -> Option<UnmatchedReason> {
    report
        .unmatched
        .iter()
        .find(|u| u.id == NodeId::new(id))
        .map(|u| u.reason.clone())
}

#[test]
fn a_file_is_read_only_under_its_own_member() {
    let (dir, roots) = two_members();
    let mut nodes = vec![
        node("ok", "core_fn()", Some("core/src/lib.rs"), Some(1)),
        node("main", "main()", Some("cli/src/main.rs"), Some(1)),
        // `..` from one member into the other.
        node("dotdot", "main()", Some("core/../cli/src/main.rs"), Some(1)),
        // `..` out of the system.
        node("out", "secret()", Some("core/../secret.rs"), Some(1)),
        // The other member's file under this member's name.
        node("swap", "main()", Some("core/src/main.rs"), Some(1)),
        // A name that is not a member.
        node("stranger", "main()", Some("notes/src/main.rs"), Some(1)),
        // No member at all.
        node("bare", "secret()", Some("secret.rs"), Some(1)),
        node("abs", "secret()", Some("/secret.rs"), Some(1)),
        // A file with no member segment.
        node("nosep", "core_fn()", Some("lib.rs"), Some(1)),
    ];
    let report = enrich(&roots, &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Function);
    assert_eq!(nodes[1].kind, NodeKind::Function);
    for id in ["dotdot", "out", "stranger", "bare", "abs", "nosep"] {
        assert_eq!(
            reason(&report, id),
            Some(UnmatchedReason::OutsideRepo),
            "{id}"
        );
    }
    assert_eq!(reason(&report, "swap"), Some(UnmatchedReason::Missing));
    drop(dir);
}

#[cfg(any(unix, windows))]
#[test]
fn a_link_from_one_member_into_the_other_is_refused() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink as symlink_file;
    // Windows: creating a link needs Developer Mode or an administrator,
    // which CI runners have.
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file;

    let (dir, roots) = two_members();
    symlink_file(
        dir.path().join("cli/src/main.rs"),
        dir.path().join("core/src/linked.rs"),
    )
    .unwrap();
    let mut nodes = vec![node(
        "linked",
        "main()",
        Some("core/src/linked.rs"),
        Some(1),
    )];
    let report = enrich(&roots, &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Unknown);
    assert_eq!(
        reason(&report, "linked"),
        Some(UnmatchedReason::OutsideRepo)
    );
    // The same file read under its own member is fine.
    let mut nodes = vec![node("main", "main()", Some("cli/src/main.rs"), Some(1))];
    enrich(&roots, &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Function);
    assert!(
        concepts::tag_nodes(
            &roots,
            &[node("x", "x", Some("core/src/linked.rs"), Some(1))]
        )
        .is_empty()
    );
}

#[test]
fn a_member_name_that_is_not_one_is_never_read() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    // `..` and `Core` break `is_member_name`: neither is a member.
    let roots = SourceRoots::system([("..", dir.path()), ("Core", dir.path())]);
    let mut nodes = vec![
        node("a", "f()", Some("../src/lib.rs"), Some(1)),
        node("b", "f()", Some("Core/src/lib.rs"), Some(1)),
    ];
    let report = enrich(&roots, &mut nodes);
    assert_eq!(report.matched, 0);
    assert_eq!(reason(&report, "a"), Some(UnmatchedReason::OutsideRepo));
    assert_eq!(reason(&report, "b"), Some(UnmatchedReason::OutsideRepo));
}

/// The system-notes graph over a copy of the checkouts, with the line that
/// declares `cli`'s dependency on `notes-core` kept or removed, and with
/// Cairn's imports and package edge resolved.
fn resolved_notes(declared: bool) -> (Graph, SourceRoots, Vec<Node>, tempfile::TempDir) {
    let (_, _, tmp) = system_notes("core");
    let repos = tmp.path().join("repos");
    for member in ["notes-core", "notes-cli"] {
        let from = fixtures().join("repos/system-notes").join(member);
        for f in [
            "Cargo.toml",
            "src/lib.rs",
            "src/store.rs",
            "src/validate.rs",
            "src/main.rs",
        ] {
            if from.join(f).is_file() {
                let to = repos.join(member).join(f);
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::copy(from.join(f), to).unwrap();
            }
        }
    }
    if !declared {
        let manifest = repos.join("notes-cli/Cargo.toml");
        let text: String = fs::read_to_string(&manifest)
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with("notes-core"))
            .map(|l| format!("{l}\n"))
            .collect();
        fs::write(manifest, text).unwrap();
    }
    let members = [
        SystemMember {
            name: "core".into(),
            out_dir: fixtures().join("graphs/system-notes/0.9.128/core"),
        },
        SystemMember {
            name: "cli".into(),
            out_dir: fixtures().join("graphs/system-notes/0.9.128/cli"),
        },
    ];
    let mut graph = load_system_graph(
        &fixtures().join("graphs/system-notes/0.9.128/merged-graph.json"),
        &members,
    )
    .unwrap();
    let roots = SourceRoots::system([
        ("core", repos.join("notes-core")),
        ("cli", repos.join("notes-cli")),
    ]);
    let r = graph.resolve_crate_imports(&roots);
    assert_eq!(r.edges, 3);
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    enrich(&roots, &mut nodes);
    (graph, roots, nodes, tmp)
}

fn call<'a>(edges: &'a [cairn_core::Edge], from: &str, to: &str) -> Option<&'a cairn_core::Edge> {
    edges
        .iter()
        .find(|e| e.source.as_str() == from && e.target.as_str() == to)
}

fn crosses(e: &cairn_core::Edge) -> bool {
    e.source.as_str().split("::").next() != e.target.as_str().split("::").next()
}

#[test]
fn calls_follow_the_imports_resolved_into_core() {
    let (graph, roots, nodes, _tmp) = resolved_notes(true);
    let inferred = calls::infer(&roots, &nodes, graph.edges());
    // `run_app` in cli's main.rs: `create_note(..)` through
    // `use notes_core::create_note`, and `MemoryStore::empty()` through
    // `use notes_core::store::MemoryStore`.
    let run = "cli::src_main_run_app";
    let create = call(&inferred, run, "core::src_lib_create_note").expect("create_note");
    assert_eq!(create.score, Some(0.8));
    assert_eq!(create.context.as_deref(), Some(calls::CONTEXT_PATH));
    assert_eq!(create.line, Some(11));
    let empty = call(&inferred, run, "core::src_store_memorystore_empty").expect("empty");
    assert_eq!(empty.score, Some(0.8));
    assert_eq!(empty.context.as_deref(), Some(calls::CONTEXT_TYPED));
    assert_eq!(empty.file.as_deref(), Some("cli/src/main.rs"));
    // `store.load(..)` on what `MemoryStore::empty()` returned.
    assert_eq!(
        call(&inferred, run, "core::src_store_memorystore_load").and_then(|e| e.score),
        Some(0.8)
    );
    for e in inferred.iter().filter(|e| crosses(e)) {
        assert_eq!(e.confidence, cairn_core::Confidence::Inferred);
        assert!(calls::is_cairn_inferred(e));
        assert!(e.source.as_str().starts_with("cli::"), "{e:?}");
    }
    // core's own calls are as when it is served alone.
    assert_eq!(
        inferred
            .iter()
            .filter(|e| e.source.as_str().starts_with("core::"))
            .count(),
        4
    );
}

#[test]
fn without_the_declared_dependency_no_call_into_core_is_above_half() {
    let (graph, roots, nodes, _tmp) = resolved_notes(false);
    let inferred = calls::infer(&roots, &nodes, graph.edges());
    let across: Vec<_> = inferred.iter().filter(|e| crosses(e)).collect();
    assert!(!across.is_empty());
    for e in &across {
        assert!(e.score.is_some_and(|s| s <= 0.5), "{e:?}");
        assert!(calls::is_guess(e));
    }
    for to in [
        "core::src_lib_create_note",
        "core::src_store_memorystore_empty",
    ] {
        assert_eq!(
            call(&inferred, "cli::src_main_run_app", to).and_then(|e| e.score),
            Some(0.5),
            "{to}"
        );
    }
}

/// Members as files on disk and nodes, with a `crate_depends_on` edge from
/// `cli` to `core` when `declared`.
struct Synthetic {
    _dir: tempfile::TempDir,
    roots: SourceRoots,
    nodes: Vec<Node>,
    edges: Vec<cairn_core::Edge>,
}

fn edge(s: &str, t: &str, rel: &str, score: f64) -> cairn_core::Edge {
    cairn_core::Edge {
        source: NodeId::new(s),
        target: NodeId::new(t),
        relation: cairn_core::Relation::new(rel),
        confidence: cairn_core::Confidence::Inferred,
        score: Some(score),
        file: None,
        line: None,
        context: Some("cairn: test".into()),
    }
}

fn synthetic(members: &[&str], cli_main: &str, declared: bool) -> Synthetic {
    let dir = tempfile::tempdir().unwrap();
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    for m in members {
        let files = [
            (
                "Cargo.toml",
                "[package]\nname = \"notes-core\"\nversion = \"0.1.0\"\n".to_owned(),
            ),
            (
                "src/lib.rs",
                "pub struct Thing;\n\nimpl Thing {\n    pub fn frobnicate(&self) {}\n}\n\npub fn create_note() {}\n".to_owned(),
            ),
        ];
        for (f, text) in files {
            let p = dir.path().join(m).join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        nodes.push(node(
            &format!("{m}::pkg"),
            "notes-core",
            Some(&format!("{m}/Cargo.toml")),
            Some(1),
        ));
        nodes.push(node(
            &format!("{m}::thing"),
            "Thing",
            Some(&format!("{m}/src/lib.rs")),
            Some(1),
        ));
        nodes.push(node(
            &format!("{m}::frob"),
            ".frobnicate()",
            Some(&format!("{m}/src/lib.rs")),
            Some(4),
        ));
        nodes.push(node(
            &format!("{m}::create"),
            "create_note()",
            Some(&format!("{m}/src/lib.rs")),
            Some(7),
        ));
        edges.push(cairn_core::Edge {
            confidence: cairn_core::Confidence::Extracted,
            ..edge(&format!("{m}::thing"), &format!("{m}::frob"), "method", 1.0)
        });
    }
    let p = dir.path().join("cli/src/main.rs");
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, cli_main).unwrap();
    fs::write(
        dir.path().join("cli/Cargo.toml"),
        "[package]\nname = \"notes-cli\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    nodes.push(node(
        "cli::pkg",
        "notes-cli",
        Some("cli/Cargo.toml"),
        Some(1),
    ));
    nodes.push(node(
        "cli::main",
        "main()",
        Some("cli/src/main.rs"),
        Some(3),
    ));
    if declared {
        edges.push(edge("cli::pkg", "core::pkg", "crate_depends_on", 0.8));
    }
    let mut roots: Vec<(String, PathBuf)> = members
        .iter()
        .map(|m| ((*m).to_owned(), dir.path().join(m)))
        .collect();
    roots.push(("cli".into(), dir.path().join("cli")));
    let roots = SourceRoots::system(roots);
    enrich(&roots, &mut nodes);
    Synthetic {
        _dir: dir,
        roots,
        nodes,
        edges,
    }
}

const CALLS_CREATE: &str = "use notes_core::create_note;\n\nfn main() {\n    create_note();\n}\n";

#[test]
fn a_call_into_another_repository_rests_on_the_package_edge() {
    let s = synthetic(&["core"], CALLS_CREATE, true);
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    let e = call(&inferred, "cli::main", "core::create").expect("through the package edge");
    assert_eq!(e.score, Some(0.8));
    // A module path names the crate too.
    let s = synthetic(
        &["core"],
        "\n\nfn main() {\n    notes_core::create_note();\n}\n",
        true,
    );
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert_eq!(
        call(&inferred, "cli::main", "core::create").and_then(|e| e.score),
        Some(0.8)
    );
}

#[test]
fn a_call_to_the_files_own_function_is_not_taken_for_an_import() {
    // The `use` is in `mod tests`; `main` calls the file's own `create_note`.
    let main = "fn create_note() {}\n\nfn main() {\n    create_note();\n}\n\n#[cfg(test)]\nmod tests {\n    use notes_core::create_note;\n}\n";
    let mut s = synthetic(&["core"], main, true);
    let mut own = node(
        "cli::create",
        "create_note()",
        Some("cli/src/main.rs"),
        Some(1),
    );
    enrich(&s.roots, std::slice::from_mut(&mut own));
    s.nodes.push(own);
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert!(
        call(&inferred, "cli::main", "core::create").is_none(),
        "{inferred:#?}"
    );
}

#[test]
fn an_alias_is_not_blocked_by_a_function_of_the_original_name() {
    // `make` is core's `create_note`; the file's own `create_note` is
    // another function.
    let main = "use notes_core::create_note as make;\n\nfn main() {\n    make();\n}\n\nfn create_note() {}\n";
    let mut s = synthetic(&["core"], main, true);
    let mut own = node(
        "cli::create",
        "create_note()",
        Some("cli/src/main.rs"),
        Some(7),
    );
    enrich(&s.roots, std::slice::from_mut(&mut own));
    s.nodes.push(own);
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert_eq!(
        call(&inferred, "cli::main", "core::create").and_then(|e| e.score),
        Some(0.8),
        "{inferred:#?}"
    );
}

#[test]
fn a_plain_call_of_a_re_exported_function_follows_its_resolved_import() {
    // `core` re-exports `store::open` from its root (`pub use store::open;`),
    // so `notes_core::open` names no function of `lib.rs`; the import that
    // `resolve_crate_imports` moved to `store.rs` leads the call there.
    let main = "use notes_core::open;\n\nfn main() {\n    open();\n}\n";
    let mut s = synthetic(&["core"], main, true);
    let store = s.roots.root_of("core").unwrap().join("src/store.rs");
    fs::write(&store, "pub fn open() {}\n").unwrap();
    let mut open = node("core::open", "open()", Some("core/src/store.rs"), Some(1));
    enrich(&s.roots, std::slice::from_mut(&mut open));
    s.nodes.push(open);
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert!(
        call(&inferred, "cli::main", "core::open").is_none(),
        "no import into store.rs, no call: {inferred:#?}"
    );
    s.edges
        .push(edge("cli::main", "core::open", "imports_from", 0.8));
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert_eq!(
        call(&inferred, "cli::main", "core::open").and_then(|e| e.score),
        Some(0.8),
        "{inferred:#?}"
    );
}

#[test]
fn a_call_into_another_repository_without_evidence_is_left_out() {
    // No package edge and no import resolved into `core`.
    let s = synthetic(&["core"], CALLS_CREATE, false);
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert!(inferred.is_empty(), "{inferred:#?}");
}

#[test]
fn a_crate_name_two_other_members_have_resolves_to_neither() {
    let s = synthetic(&["core", "copy"], CALLS_CREATE, true);
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert!(inferred.is_empty(), "{inferred:#?}");
}

#[test]
fn no_method_is_matched_by_name_across_repositories() {
    // `x`'s type is unknown and `frobnicate` is only in `core`, which `cli`
    // declares a dependency on.
    let main =
        "fn make() -> u8 { 0 }\n\nfn main() {\n    let x = make();\n    x.frobnicate();\n}\n";
    let s = synthetic(&["core"], main, true);
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert!(inferred.is_empty(), "{inferred:#?}");
    // Without their `Cargo.toml` nodes neither file is in a Cargo package,
    // so only the repository tells them apart.
    let mut s = synthetic(&["core"], main, false);
    s.nodes.retain(|n| !n.id.as_str().ends_with("::pkg"));
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert!(inferred.is_empty(), "{inferred:#?}");
    // Inside one repository the same call is matched by name, as before.
    let mut s = synthetic(&["core"], main, false);
    s.nodes.retain(|n| !n.id.as_str().ends_with("::pkg"));
    for n in &mut s.nodes {
        if let Some(f) = n.file.as_mut() {
            *f = f.replacen("cli/", "core/", 1);
        }
    }
    let p = s._dir.path().join("core/src/main.rs");
    fs::copy(s._dir.path().join("cli/src/main.rs"), p).unwrap();
    let inferred = calls::infer(&s.roots, &s.nodes, &s.edges);
    assert_eq!(
        call(&inferred, "cli::main", "core::frob").and_then(|e| e.score),
        Some(0.5)
    );
}
