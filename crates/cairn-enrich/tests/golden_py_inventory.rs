//! Golden test: the nodes of real graphify output for `fixtures/repos/py-inventory`
//! (`fixtures/graphs/py-inventory/0.9.128/`, loaded by `cairn-graph`) in,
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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/py-inventory")
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn input() -> Vec<cairn_core::Node> {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs/py-inventory/0.9.128");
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
    let path = golden_dir().join("py-inventory.expected.json");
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
            n.kind == NodeKind::Unknown && n.file.as_deref().is_some_and(|f| f.ends_with(".py"))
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
fn files_methods_classes_tests_and_docs_are_recognised() {
    let mut nodes = input();
    enrich(&SourceRoots::single(repo()), &mut nodes);
    let find = |label: &str, file: &str| {
        nodes
            .iter()
            .find(|n| n.label == label && n.file.as_deref() == Some(file))
            .unwrap_or_else(|| panic!("no node {label} in {file}"))
    };

    // File nodes are named `models.py`, the base name of a path.
    let file = find("models.py", "inventory/models.py");
    assert_eq!(file.kind, NodeKind::File);

    let item = find("Item", "inventory/models.py");
    assert_eq!(item.kind, NodeKind::Struct);
    assert_eq!(item.signature.as_deref(), Some("@dataclass\nclass Item"));

    let stock = find("Stock", "inventory/models.py");
    assert_eq!(
        stock.doc.as_deref(),
        Some("Base class: a quantity of an item.")
    );

    // `.value()` exists in two classes; each gets its own span.
    let values: Vec<_> = nodes.iter().filter(|n| n.label == ".value()").collect();
    assert_eq!(values.len(), 2);
    for v in &values {
        assert_eq!(v.kind, NodeKind::Method);
        assert_eq!(v.signature.as_deref(), Some("def value(self) -> float"));
    }
    assert_ne!(values[0].span, values[1].span);

    let init = find(".__init__()", "inventory/warehouse.py");
    assert_eq!(init.kind, NodeKind::Method);
    assert_eq!(
        find("apply_tax()", "inventory/pricing.py")
            .signature
            .as_deref(),
        Some("def apply_tax(amount: float, rate: float = 0.2) -> float")
    );
    assert_eq!(
        find("test_apply_tax_default_rate()", "tests/test_warehouse.py").kind,
        NodeKind::Test
    );
    assert_eq!(find("main()", "inventory/cli.py").kind, NodeKind::Function);
    assert_eq!(
        find("__init__.py", "inventory/__init__.py").doc.as_deref(),
        Some("A tiny inventory package used as a fixture.")
    );
}

#[test]
fn a_file_node_labelled_with_a_partial_path_is_the_file() {
    let mut nodes = vec![
        support::node(
            "a",
            "inventory/models.py",
            Some("inventory/models.py"),
            Some(1),
        ),
        support::node("b", "models.py", Some("inventory/models.py"), Some(1)),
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
