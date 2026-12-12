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
