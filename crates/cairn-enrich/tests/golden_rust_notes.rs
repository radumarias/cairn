//! Golden test: graphify-style nodes for `fixtures/repos/rust-notes` in,
//! enriched nodes and the report out.
//!
//! The input nodes are written by hand from the fixture source in graphify's
//! shape (file, start line, label) until `fixtures/graphs/` holds real
//! graphify output. Set `CAIRN_UPDATE_GOLDEN=1` to rewrite the golden file.

mod support;

use std::path::{Path, PathBuf};

use cairn_core::NodeKind;
use cairn_enrich::{Enricher, enrich};
use serde_json::json;
use support::{nodes_from_json, report_json};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes")
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn input() -> Vec<cairn_core::Node> {
    let text = std::fs::read_to_string(golden_dir().join("rust-notes.input.json")).unwrap();
    nodes_from_json(&text)
}

fn render() -> String {
    let mut nodes = input();
    let report = enrich(&repo(), &mut nodes);
    let out = json!({ "report": report_json(&report), "nodes": nodes });
    serde_json::to_string_pretty(&out).unwrap() + "\n"
}

#[test]
fn matches_the_golden_file() {
    let actual = render();
    let path = golden_dir().join("rust-notes.expected.json");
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
    let report = enrich(&repo(), &mut nodes);
    assert!(
        report.coverage() >= 0.95,
        "coverage {:.3}, unmatched: {:#?}",
        report.coverage(),
        report.unmatched
    );
    let unknown = nodes
        .iter()
        .filter(|n| {
            n.kind == NodeKind::Unknown && n.file.as_deref().is_some_and(|f| f.ends_with(".rs"))
        })
        .count();
    assert_eq!(unknown, report.unmatched.len());
}

#[test]
fn ids_labels_files_and_communities_are_unchanged() {
    let before = input();
    let mut after = before.clone();
    enrich(&repo(), &mut after);
    assert_eq!(before.len(), after.len());
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(b.id, a.id);
        assert_eq!(b.label, a.label);
        assert_eq!(b.file, a.file);
        assert_eq!(b.community, a.community);
    }
}

#[test]
fn a_cached_second_run_gives_the_same_nodes_and_parses_nothing() {
    let enricher = Enricher::new();
    let mut first = input();
    let r1 = enricher.enrich(&repo(), &mut first);
    let mut second = input();
    let r2 = enricher.enrich(&repo(), &mut second);
    assert_eq!(first, second);
    assert_eq!(r2.files_parsed, 0);
    assert_eq!(r2.files_cached, r1.files_parsed);
    // Running again over enriched nodes changes nothing.
    let mut again = first.clone();
    enricher.enrich(&repo(), &mut again);
    assert_eq!(again, first);
}

#[test]
fn issue_cases_impl_trait_for_type_and_generic_labels() {
    let mut nodes = input();
    enrich(&repo(), &mut nodes);
    let by_id = |id: &str| nodes.iter().find(|n| n.id.as_str() == id).unwrap();

    let imp = by_id("store_store_for_memorystore");
    assert_eq!(imp.kind, NodeKind::Impl);
    assert_eq!(imp.signature.as_deref(), Some("impl Store for MemoryStore"));
    assert_eq!(imp.span.map(|s| (s.start, s.end)), Some((25, 41)));

    let generic = by_id("service_noteservice");
    assert_eq!(generic.kind, NodeKind::Struct);
    assert_eq!(
        generic.doc.as_deref(),
        Some("Generic over the storage backend.")
    );
    assert_eq!(
        generic.signature.as_deref(),
        Some("pub struct NoteService<S: Store>")
    );

    // The trait's `save` and the impl's `save` share a label; the line decides.
    assert_eq!(by_id("store_store_save").span.map(|s| s.end), Some(9));
    assert_eq!(
        by_id("store_memorystore_save")
            .span
            .map(|s| (s.start, s.end)),
        Some((26, 36))
    );
    assert_eq!(by_id("store_memorystore_save").kind, NodeKind::Method);
    assert_eq!(
        by_id("validate_tests_rejects_empty_title").kind,
        NodeKind::Test
    );
    assert_eq!(by_id("flow_empty_title_is_a_400").kind, NodeKind::Test);
    assert_eq!(by_id("validate_tests").kind, NodeKind::Module);
    assert_eq!(by_id("lib").kind, NodeKind::File);
    assert_eq!(by_id("btreemap").kind, NodeKind::External);
    assert_eq!(by_id("cargo_toml").kind, NodeKind::Unknown);
}
