//! Golden test: the nodes of real graphify output for `fixtures/repos/ts-shapes`
//! (`fixtures/graphs/ts-shapes/0.9.128/`, loaded by `cairn-graph`) in,
//! enriched nodes and the report out. Set `CAIRN_UPDATE_GOLDEN=1` to rewrite
//! the golden file.

mod support;

use std::path::{Path, PathBuf};

use cairn_core::NodeKind;
use cairn_enrich::SourceRoots;
use cairn_enrich::{Enricher, enrich};
use serde_json::json;
use support::report_json;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/ts-shapes")
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn input() -> Vec<cairn_core::Node> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs/ts-shapes/0.9.128");
    let graph =
        cairn_graph::load::load_graph(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    graph.nodes().cloned().collect()
}

fn render() -> String {
    let mut nodes = input();
    let report = enrich(&SourceRoots::single(repo()), &mut nodes);
    let out = json!({ "report": report_json(&report), "nodes": nodes });
    serde_json::to_string_pretty(&out).unwrap() + "\n"
}

#[test]
fn matches_the_golden_file() {
    let actual = render();
    let path = golden_dir().join("ts-shapes.expected.json");
    if std::env::var_os("CAIRN_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .expect("golden file exists; run with CAIRN_UPDATE_GOLDEN=1 to create it");
    assert_eq!(
        actual, expected,
        "enrichment output changed; if intended, run with CAIRN_UPDATE_GOLDEN=1"
    );
}

#[test]
fn output_is_stable_across_runs() {
    let first = render();
    for _ in 0..5 {
        assert_eq!(render(), first);
    }
}

#[test]
fn at_least_95_percent_of_code_nodes_get_a_kind() {
    let mut nodes = input();
    let report = enrich(&SourceRoots::single(repo()), &mut nodes);
    assert!(
        report.coverage() >= 0.95,
        "coverage {:.3}, unmatched: {:#?}",
        report.coverage(),
        report.unmatched
    );
    let unknown = nodes
        .iter()
        .filter(|n| {
            n.kind == NodeKind::Unknown && n.file.as_deref().is_some_and(|f| f.ends_with(".ts"))
        })
        .count();
    assert_eq!(unknown, report.unmatched.len());
}

#[test]
fn ids_labels_files_and_communities_are_unchanged() {
    let before = input();
    let mut after = before.clone();
    enrich(&SourceRoots::single(repo()), &mut after);
    assert_eq!(before.len(), after.len());
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(b.id, a.id);
        assert_eq!(b.label, a.label);
        assert_eq!(b.file, a.file);
        assert_eq!(b.community, a.community);
    }
}

#[test]
fn files_classes_interfaces_methods_tests_and_signatures_are_recognised() {
    let mut nodes = input();
    enrich(&SourceRoots::single(repo()), &mut nodes);
    let find = |label: &str, file: &str| {
        nodes
            .iter()
            .find(|n| n.label == label && n.file.as_deref() == Some(file))
            .unwrap_or_else(|| panic!("no node {label} in {file}"))
    };

    assert_eq!(find("shape.ts", "src/shape.ts").kind, NodeKind::File);
    assert_eq!(find("Shape", "src/shape.ts").kind, NodeKind::Trait);
    let base = find("BaseShape", "src/shape.ts");
    assert_eq!(base.kind, NodeKind::Struct);
    assert_eq!(
        base.signature.as_deref(),
        Some("export abstract class BaseShape implements Shape")
    );
    assert_eq!(
        find("Circle", "src/circle.ts").signature.as_deref(),
        Some("export class Circle extends BaseShape")
    );

    // `.area()` is declared in the interface, the base class and two subclasses.
    let areas: Vec<_> = nodes.iter().filter(|n| n.label == ".area()").collect();
    assert_eq!(areas.len(), 4);
    assert!(areas.iter().all(|n| n.kind == NodeKind::Method));
    let spans: std::collections::HashSet<_> = areas.iter().map(|n| (&n.file, n.span)).collect();
    assert_eq!(spans.len(), 4);

    assert_eq!(find(".constructor()", "src/rect.ts").kind, NodeKind::Method);
    assert_eq!(
        find("totalArea()", "src/total.ts").signature.as_deref(),
        Some("export function totalArea(shapes: Shape[]): number")
    );
    assert_eq!(
        find("testTotalArea()", "test/total.test.ts").kind,
        NodeKind::Test
    );
    assert_eq!(find("report()", "src/index.ts").kind, NodeKind::Function);
}

#[test]
fn a_file_node_labelled_with_a_partial_path_is_the_file() {
    let mut nodes = vec![
        support::node("a", "src/shape.ts", Some("src/shape.ts"), Some(1)),
        support::node("b", "shape.ts", Some("src/shape.ts"), Some(1)),
    ];
    enrich(&SourceRoots::single(repo()), &mut nodes);
    assert!(nodes.iter().all(|n| n.kind == NodeKind::File));
}

#[test]
fn a_cached_second_run_gives_the_same_nodes_and_parses_nothing() {
    let enricher = Enricher::new();
    let mut first = input();
    let r1 = enricher.enrich(&SourceRoots::single(repo()), &mut first);
    let mut second = input();
    let r2 = enricher.enrich(&SourceRoots::single(repo()), &mut second);
    assert_eq!(first, second);
    assert_eq!(r2.files_parsed, 0);
    assert_eq!(r2.files_cached, r1.files_parsed);
}
