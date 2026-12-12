//! Golden test: the nodes of real graphify output for `fixtures/repos/rust-notes`
//! (`fixtures/graphs/rust-notes/0.9.128/`, loaded by `cairn-graph`) in,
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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes")
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn input() -> Vec<cairn_core::Node> {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs/rust-notes/0.9.128");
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
            n.kind == NodeKind::Unknown && n.file.as_deref().is_some_and(|f| f.ends_with(".rs"))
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
fn a_cached_second_run_gives_the_same_nodes_and_parses_nothing() {
    let enricher = Enricher::new();
    let mut first = input();
    let r1 = enricher.enrich(&SourceRoots::single(repo()), &mut first);
    let mut second = input();
    let r2 = enricher.enrich(&SourceRoots::single(repo()), &mut second);
    assert_eq!(first, second);
    assert_eq!(r2.files_parsed, 0);
    assert_eq!(r2.files_cached, r1.files_parsed);
    // Running again over enriched nodes changes nothing.
    let mut again = first.clone();
    enricher.enrich(&SourceRoots::single(repo()), &mut again);
    assert_eq!(again, first);
}

#[test]
fn issue_cases_generic_labels_variants_and_shared_names() {
    let mut nodes = input();
    enrich(&SourceRoots::single(repo()), &mut nodes);
    let by_id = |id: &str| nodes.iter().find(|n| n.id.as_str() == id).unwrap();

    // graphify labels the generic impl `NoteService<S>`; it is the impl block.
    let imp = by_id("src_service_noteservice_s");
    assert_eq!(imp.kind, NodeKind::Impl);
    assert_eq!(
        imp.signature.as_deref(),
        Some("impl<S: Store> NoteService<S>")
    );
    assert_eq!(imp.span.map(|s| (s.start, s.end)), Some((10, 22)));

    let generic = by_id("src_service_noteservice");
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
    assert_eq!(by_id("src_store_store_save").span.map(|s| s.end), Some(9));
    assert_eq!(
        by_id("src_store_memorystore_save")
            .span
            .map(|s| (s.start, s.end)),
        Some((26, 36))
    );
    assert_eq!(by_id("src_store_memorystore_save").kind, NodeKind::Method);

    // graphify emits one node per enum variant (`case_of` edges).
    let variant = by_id("src_error_noteserror_badid");
    assert_eq!(variant.kind, NodeKind::Variant);
    assert_eq!(variant.signature.as_deref(), Some("BadId(String)"));

    assert_eq!(
        by_id("src_validate_rejects_empty_title").kind,
        NodeKind::Test
    );
    assert_eq!(
        by_id("tests_flow_empty_title_is_a_400").kind,
        NodeKind::Test
    );
    assert_eq!(by_id("src_lib").kind, NodeKind::File);
    assert_eq!(by_id("btreemap").kind, NodeKind::External);
    assert_eq!(by_id("pkg_notes_fixture").kind, NodeKind::Unknown);
}
