use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::NodeId;
use serde_json::{Value, json};

use super::{SourceRoots, SystemMember, load_system_graph};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/graphs")
        .join(name)
        .join("0.9.128")
}

fn load_fixture(name: &str, members: &[&str]) -> super::Graph {
    let dir = fixture(name);
    let members: Vec<_> = members
        .iter()
        .map(|m| SystemMember {
            name: (*m).into(),
            out_dir: dir.join(m),
        })
        .collect();
    load_system_graph(&dir.join("merged-graph.json"), &members).unwrap()
}

fn id(s: &str) -> NodeId {
    NodeId::new(s)
}

#[test]
fn system_notes_keeps_both_validate_files() {
    let g = load_fixture("system-notes", &["cli", "core"]);
    let merged: Value = serde_json::from_slice(
        &fs::read(fixture("system-notes").join("merged-graph.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(g.duplicate_nodes, 0);
    assert_eq!(g.dangling_edges, 0);
    assert_eq!(g.invalid_edges, 0);
    assert_eq!(g.node_count(), merged["nodes"].as_array().unwrap().len());
    assert_eq!(g.edge_count(), merged["links"].as_array().unwrap().len());
    let files: Vec<_> = g.nodes().filter_map(|n| n.file.as_deref()).collect();
    assert!(files.contains(&"core/src/validate.rs"));
    assert!(files.contains(&"cli/src/validate.rs"));
    assert!(
        files
            .iter()
            .all(|f| f.starts_with("core/") || f.starts_with("cli/"))
    );
}

#[test]
fn repo_of_and_file_in_repo_come_from_the_repo_extra() {
    let g = load_fixture("system-notes", &["cli", "core"]);
    let check = id("core::src_validate_check_title");
    assert_eq!(g.repo_of(&check), Some("core"));
    assert_eq!(
        g.node(&check).unwrap().file.as_deref(),
        Some("core/src/validate.rs")
    );
    assert_eq!(g.file_in_repo(&check), Some("src/validate.rs"));
    // An external node belongs to no repository and has no file.
    let ext = g.nodes().find(|n| n.id.as_str() == "btreemap").unwrap();
    assert_eq!(g.repo_of(&ext.id), None);
    assert_eq!(g.file_in_repo(&ext.id), None);
    assert_eq!(ext.community, None);
    assert_eq!(g.repo_of(&id("missing")), None);
}

#[test]
fn a_single_repository_has_no_repo_and_keeps_its_file() {
    let g = super::load_graph(&fixture("rust-notes")).unwrap();
    let n = g.nodes().find(|n| n.file.is_some()).unwrap();
    assert_eq!(g.repo_of(&n.id), None);
    assert_eq!(g.file_in_repo(&n.id), n.file.as_deref());
}

#[test]
fn cross_repository_call_edge_file_is_under_the_caller() {
    let g = load_fixture("system-shapes", &["app", "lib"]);
    let e = g
        .edges()
        .find(|e| {
            e.source.as_str() == "app::src_main_report"
                && e.relation.as_str() == "calls"
                && e.target.as_str().starts_with("lib::")
        })
        .expect("cross-repository calls edge");
    assert_eq!(e.file.as_deref(), Some("app/src/main.ts"));
    // An edge inside a repository carries that repository's name.
    for e in g.edges() {
        if let (Some(repo), Some(f)) = (g.repo_of(&e.source), e.file.as_deref()) {
            assert!(f.starts_with(&format!("{repo}/")), "{f}");
        }
    }
}

#[test]
fn manifest_keys_are_prefixed() {
    let g = load_fixture("system-notes", &["cli", "core"]);
    let m = g.manifest.as_ref().unwrap();
    assert!(g.manifest_error.is_none());
    assert!(m.hash("core/src/validate.rs").is_some());
    assert!(m.hash("cli/src/validate.rs").is_some());
    assert!(m.hash("src/validate.rs").is_none());
    assert_ne!(
        m.hash("core/src/validate.rs"),
        m.hash("cli/src/validate.rs")
    );
}

/// Nothing reads an id: a graph whose ids have no `::` still answers by `repo`,
/// and an absolute path under a member's root is made relative.
#[test]
fn repo_comes_from_the_extra_not_the_id() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("a").join("graphify-out");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("manifest.json"), "{ not json").unwrap();
    let abs = format!(
        "{}/a/src/x.rs",
        dir.path().to_string_lossy().replace('\\', "/")
    );
    let doc = json!({
        "graph": {"schema_version": 1},
        "nodes": [
            {"id": "one", "repo": "a", "local_id": "x", "source_file": abs, "community": 3},
            {"id": "two", "repo": "b", "local_id": "x", "source_file": "src/x.rs"},
            {"id": "ext", "external": true, "source_file": ""},
        ],
        "links": [
            {"source": "ext", "target": "two", "relation": "imports", "source_file": "src/y.rs"},
            {"source": "ext", "target": "ext", "relation": "imports", "source_file": "src/z.rs"},
        ],
    });
    let merged = dir.path().join("merged.json");
    fs::write(&merged, doc.to_string()).unwrap();
    let members = [
        SystemMember {
            name: "a".into(),
            out_dir: out,
        },
        SystemMember {
            name: "b".into(),
            out_dir: dir.path().join("b").join("graphify-out"),
        },
    ];
    let g = load_system_graph(&merged, &members).unwrap();
    assert_eq!(g.repo_of(&id("one")), Some("a"));
    assert_eq!(g.file_in_repo(&id("one")), Some("src/x.rs"));
    assert_eq!(g.repo_of(&id("two")), Some("b"));
    assert_eq!(
        g.node(&id("two")).unwrap().file.as_deref(),
        Some("b/src/x.rs")
    );
    assert_eq!(g.node(&id("one")).unwrap().community, Some(3));
    // The target's repository when the source is external; none when neither has one.
    let files: Vec<_> = g.edges().map(|e| e.file.clone()).collect();
    assert_eq!(files, [Some("b/src/y.rs".into()), Some("src/z.rs".into())]);
    // A broken manifest is reported and does not fail the load.
    assert!(g.manifest.is_none());
    assert!(g.manifest_error.as_deref().unwrap().starts_with("a:"));
}

#[test]
fn a_missing_merged_graph_is_an_error() {
    assert!(load_system_graph(Path::new("/nonexistent/merged.json"), &[]).is_err());
}

#[test]
fn single_root_locates_relative_paths_only() {
    let r = SourceRoots::single("/repo");
    assert_eq!(
        r.locate("src/lib.rs"),
        Some((Path::new("/repo"), "src/lib.rs"))
    );
    for bad in [
        "",
        "/etc/passwd",
        "../x",
        "a/../../x",
        "a/..",
        "C:/x",
        "a\\b",
        "..\\x",
    ] {
        assert_eq!(r.locate(bad), None, "{bad}");
    }
    assert!(!r.is_system());
    assert_eq!(r.roots(), vec![(None, Path::new("/repo"))]);
}

#[test]
fn system_roots_locate_by_member_name() {
    let r = SourceRoots::system([("core", "/w/core"), ("cli", "/w/cli")]);
    assert!(r.is_system());
    assert_eq!(
        r.locate("core/src/lib.rs"),
        Some((Path::new("/w/core"), "src/lib.rs"))
    );
    assert_eq!(
        r.locate("cli/Cargo.toml"),
        Some((Path::new("/w/cli"), "Cargo.toml"))
    );
    assert_eq!(r.root_of("cli"), Some(Path::new("/w/cli")));
    for bad in [
        "other/src/lib.rs", // not a member
        "core",             // no path
        "core/",
        "/core/src/lib.rs",
        "core/../cli/x",
        "core/src/../../x",
        "../core/x",
        "",
    ] {
        assert_eq!(r.locate(bad), None, "{bad}");
    }
    assert_eq!(r.root_of("other"), None);
}

#[test]
fn a_repeated_member_name_is_refused_and_a_missing_manifest_is_named() {
    let dir = fixture("system-notes");
    let m = |n: &str, d: &str| SystemMember {
        name: n.into(),
        out_dir: dir.join(d),
    };
    let merged = dir.join("merged-graph.json");
    assert!(load_system_graph(&merged, &[m("core", "core"), m("core", "cli")]).is_err());
    let g = load_system_graph(&merged, &[m("core", "core"), m("cli", "nowhere")]).unwrap();
    assert!(
        g.manifest
            .as_ref()
            .unwrap()
            .hash("core/src/lib.rs")
            .is_some()
    );
    assert!(g.manifest_error.as_deref().unwrap().starts_with("cli:"));
}
