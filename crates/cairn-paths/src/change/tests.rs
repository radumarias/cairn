//! Tests of change prep on the saved Rust fixture graph.

use std::path::Path;
use std::process::Command;

use cairn_core::{Node, NodeId};

use super::*;
use crate::hierarchy::Hierarchy;
use crate::order::testing::{graph, repo};

fn id(s: &str) -> NodeId {
    NodeId::new(s)
}

fn setup() -> (Graph, LearningOrder, Vec<Node>) {
    let g = graph("rust-notes");
    let tree = Hierarchy::build(&g, Some(&repo("rust-notes")));
    let order = LearningOrder::build(&g, &tree, Granularity::File);
    let mut nodes: Vec<Node> = g.nodes().cloned().collect();
    cairn_enrich::enrich(
        &cairn_graph::load::SourceRoots::single(repo("rust-notes")),
        &mut nodes,
    );
    (g, order, nodes)
}

/// Git in the test repository only. A git hook that runs the tests names the
/// repository around this one in the environment, and a commit or a setting
/// from here would land there.
fn git(root: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(name);
        }
    }
    let s = cmd
        .current_dir(root)
        .args(["-c", "user.email=a@b", "-c", "user.name=t"])
        .args(args)
        .status()
        .unwrap();
    assert!(s.success(), "git {args:?}");
}

fn ids<'a>(v: impl IntoIterator<Item = &'a NodeId>) -> Vec<&'a str> {
    v.into_iter().map(NodeId::as_str).collect()
}

#[test]
fn symbol_change_lists_dependents_tests_and_reading() {
    let (g, order, nodes) = setup();
    let prep = prepare(
        &g,
        &order,
        &nodes,
        &ChangeInput::Symbol(id("src_validate_check_title")),
        &Options::default(),
    );
    assert_eq!(ids(&prep.changed), ["src_validate_check_title"]);

    // The one caller (the store's save) and the files importing the function.
    let dep = |n: &str| prep.dependents.iter().find(|d| d.node.as_str() == n);
    assert_eq!(dep("src_store_memorystore_save").unwrap().distance, 1);
    assert_eq!(dep("src_store").unwrap().distance, 1);
    assert!(
        prep.dependents
            .windows(2)
            .all(|w| w[0].distance <= w[1].distance),
        "nearest first"
    );
    assert!(
        dep("src_validate_check_title").is_none(),
        "not its own dependent"
    );

    // Tests that call it.
    let tests = ids(prep.tests.iter().map(|t| &t.test));
    assert!(tests.contains(&"tests_flow_check_title_accepts_short_titles"));
    // An in-file #[test] is a test, not a dependent.
    assert!(tests.contains(&"src_validate_rejects_empty_title"));
    assert!(dep("src_validate_rejects_empty_title").is_none());

    // Reading: the error type it uses comes before the file that holds it.
    let files: Vec<_> = prep
        .reading_list
        .iter()
        .map(|r| r.file.as_deref().unwrap())
        .collect();
    let pos = |f: &str| files.iter().position(|x| *x == f).unwrap();
    assert!(pos("src/error.rs") < pos("src/validate.rs"), "{files:?}");
    let changed = prep
        .reading_list
        .iter()
        .find(|r| r.role == Role::Changed)
        .unwrap();
    assert_eq!(changed.file.as_deref(), Some("src/validate.rs"));
    assert_eq!(ids(&changed.changed), ["src_validate_check_title"]);
}

#[test]
fn deeper_dependents_and_depth_limit() {
    let (g, order, nodes) = setup();
    let input = ChangeInput::Symbol(id("src_router_dispatch"));
    let all = prepare(&g, &order, &nodes, &input, &Options::default());
    let d = all
        .dependents
        .iter()
        .find(|d| d.node.as_str() == "src_app_handle_request")
        .unwrap();
    assert_eq!(d.distance, 1);
    let main = all
        .dependents
        .iter()
        .find(|d| d.node.as_str() == "src_main_main")
        .unwrap();
    assert_eq!(main.distance, 2);
    let one = prepare(
        &g,
        &order,
        &nodes,
        &input,
        &Options {
            max_depth: Some(1),
            ..Options::default()
        },
    );
    assert!(one.dependents.iter().all(|d| d.distance == 1));
    // Tests reach it through the affected handle_request.
    assert!(
        one.tests
            .iter()
            .any(|t| t.test.as_str() == "tests_flow_empty_title_is_a_400")
    );
}

#[test]
fn unknown_symbol_gives_an_empty_prep() {
    let (g, order, nodes) = setup();
    let prep = prepare(
        &g,
        &order,
        &nodes,
        &ChangeInput::Symbol(id("nope")),
        &Options::default(),
    );
    assert_eq!(prep, ChangePrep::default());
}

#[test]
fn diff_hunks_map_to_nodes_by_line() {
    let (g, order, nodes) = setup();
    let patch = "diff --git a/src/validate.rs b/src/validate.rs\n--- a/src/validate.rs\n+++ b/src/validate.rs\n@@ -8 +8 @@ x\n-a\n+b\n";
    let input = ChangeInput::Diff(parse_patch(patch));
    let hit = input.nodes(&nodes);
    assert!(ids(&hit).contains(&"src_validate_check_title"));
    assert!(ids(&hit).contains(&"src_validate"), "the file node");
    assert!(!ids(&hit).contains(&"src_validate_max_title"));
    let prep = prepare(&g, &order, &nodes, &input, &Options::default());
    assert!(
        prep.dependents
            .iter()
            .any(|d| d.node.as_str() == "src_store_memorystore_save")
    );
}

#[test]
fn git_diff_against_a_base() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let git = |args: &[&str]| git(root, args);
    git(&["init", "-q"]);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let src = std::fs::read_to_string(repo("rust-notes").join("src/validate.rs")).unwrap();
    std::fs::write(root.join("src/validate.rs"), &src).unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    std::fs::write(root.join("src/validate.rs"), src.replace("n == 0", "n < 1")).unwrap();

    let input = ChangeInput::from_git(root, "HEAD").unwrap();
    let (_, _, all) = setup();
    let nodes = input.nodes(&all);
    assert!(ids(&nodes).contains(&"src_validate_check_title"));
    assert!(!ids(&nodes).contains(&"src_validate_max_title"));
    // An untracked file counts whole.
    std::fs::write(root.join("src/new.rs"), "fn x() {}\n").unwrap();
    let Hunks { whole, .. } = diff::git_hunks(root, "HEAD").unwrap();
    assert!(whole.contains("src/new.rs"));
    assert!(ChangeInput::from_git(root, "no-such-rev").is_err());
}

#[test]
fn a_git_diff_runs_no_program_that_the_repository_names() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let git = |args: &[&str]| git(root, args);
    git(&["init", "-q"]);
    std::fs::write(root.join(".gitattributes"), "*.rs filter=x\n").unwrap();
    std::fs::write(root.join("a.rs"), "one\ntwo\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    let ran = root.join("ran");
    let program = format!("echo ran >> '{}'; cat", ran.display()).replace('\\', "/");
    git(&["config", "filter.x.clean", &program]);
    std::fs::write(root.join("a.rs"), "one\nthree\n").unwrap();

    let hunks = diff::git_hunks(root, "HEAD").unwrap();
    assert!(!ran.exists(), "a filter of the repository ran");
    assert_eq!(hunks.ranges["a.rs"], [(2, 1)]);
}

#[test]
fn file_symbol_expands() {
    let (g, order, nodes) = setup();
    let prep = prepare(
        &g,
        &order,
        &nodes,
        &ChangeInput::Symbol(id("src_validate")),
        &Options::default(),
    );
    assert!(prep.changed.len() > 1);
    assert!(
        prep.dependents
            .iter()
            .any(|d| d.node.as_str() == "src_store_memorystore_save")
    );
}

#[test]
fn deleted_lines_mark_both_neighbours() {
    let (_, _, nodes) = setup();
    let at = |start: u32| {
        let mut h = Hunks::default();
        h.ranges.insert("src/validate.rs".into(), vec![(start, 0)]);
        ids(&ChangeInput::Diff(h).nodes(&nodes))
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    // MAX_TITLE is line 3, check_title lines 6 to 15.
    assert!(at(5).contains(&"src_validate_check_title".to_owned()));
    assert!(!at(5).contains(&"src_validate_max_title".to_owned()));
    assert!(at(2).contains(&"src_validate_max_title".to_owned()));
    assert!(at(3).contains(&"src_validate_max_title".to_owned()));
    assert!(!at(7).contains(&"src_validate_max_title".to_owned()));
}

#[test]
fn patch_parsing_covers_several_files() {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,0 +2,3 @@\n+x\n@@ -9 +11,0 @@\n-y\ndiff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -4 +4 @@\n-a\n+b\n";
    let h = parse_patch(patch);
    assert_eq!(h.ranges["a.rs"], [(2, 3), (11, 0)]);
    assert_eq!(h.ranges["b.rs"], [(4, 1)]);
    assert!(ChangeInput::from_git(Path::new("."), "--output=x").is_err());
}

#[test]
fn symbol_order_gives_no_reading_list() {
    let g = graph("rust-notes");
    let tree = Hierarchy::build(&g, Some(&repo("rust-notes")));
    let order = LearningOrder::build(&g, &tree, Granularity::Symbol);
    let nodes: Vec<Node> = g.nodes().cloned().collect();
    let prep = prepare(
        &g,
        &order,
        &nodes,
        &ChangeInput::Symbol(id("src_validate_check_title")),
        &Options::default(),
    );
    assert!(prep.reading_list.is_empty());
    assert!(!prep.dependents.is_empty());
}
