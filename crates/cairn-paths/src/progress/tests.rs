use std::fs;
use std::path::Path as FsPath;

use cairn_core::{NarrationSlot, NodeId, PathId, PathKind, SlotKind};

use cairn_graph::load::Graph;

use super::*;
use crate::hierarchy::Hierarchy;

fn root() -> std::path::PathBuf {
    FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy_dir(from: &FsPath, to: &FsPath) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            fs::copy(e.path(), dest).unwrap();
        }
    }
}

/// The rust-notes graph, enriched against the repository at `repo`.
fn enriched(repo: &FsPath) -> (Graph, Nodes) {
    let dir = root().join("fixtures/graphs/rust-notes/0.9.128");
    let graph = cairn_graph::load::load_graph(&dir).unwrap();
    let mut nodes: Vec<_> = graph.nodes().cloned().collect();
    cairn_enrich::enrich(&cairn_graph::load::SourceRoots::single(repo), &mut nodes);
    (
        graph,
        nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
    )
}

fn step(id: &str, focus: &[&str]) -> Step {
    Step {
        id: StepId::new(id),
        title: id.to_owned(),
        focus: focus.iter().map(|f| NodeId::new(*f)).collect(),
        source: None,
        slot: NarrationSlot {
            kind: SlotKind::Step,
            id: id.to_owned(),
        },
        checkpoint: None,
        minutes: 1,
        note: None,
    }
}

fn path(steps: Vec<Step>) -> Path {
    Path {
        id: PathId::new("p"),
        kind: PathKind::Task,
        title: "p".into(),
        steps,
        problems: Vec::new(),
    }
}

const CREATE: &str = "src_service_noteservice_s_create";
const CHECK: &str = "src_validate_check_title";
const FETCH: &str = "src_service_noteservice_s_fetch";

#[test]
fn changing_a_body_marks_exactly_the_steps_that_cite_it() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    copy_dir(&root().join("fixtures/repos/rust-notes"), &repo);
    let (_, v1) = enriched(&repo);

    let steps = vec![
        step("s-check", &[CHECK]),
        step("s-create", &[CREATE]),
        step("s-both", &[CREATE, CHECK]),
        step("s-fetch", &[FETCH]),
    ];
    let paths = vec![path(steps.clone())];
    let records: Vec<_> = steps.iter().map(|s| record_read(None, s, &v1)).collect();
    assert!(records.iter().all(|r| r.content_hash.is_some()));
    assert!(mark_stale(&records, &paths, &v1).is_empty());

    // Version two: one function body changes, line counts stay the same.
    let file = repo.join("src/validate.rs");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("n > MAX_TITLE"));
    fs::write(&file, text.replace("n > MAX_TITLE", "n >= MAX_TITLE")).unwrap();
    let (_g2, v2) = enriched(&repo);

    let stale = mark_stale(&records, &paths, &v2);
    let mut ids: Vec<_> = stale.iter().map(|p| p.step.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["s-both", "s-check"]);
    assert!(stale.iter().all(|p| p.state == ProgressState::Stale));
    // The hash seen is kept.
    assert_eq!(stale[0].content_hash, records[0].content_hash);
}

#[test]
fn reading_again_after_a_change_clears_stale_and_keeps_results_while_current() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    copy_dir(&root().join("fixtures/repos/rust-notes"), &repo);
    let (_, v1) = enriched(&repo);
    let s = step("s", &[CHECK]);

    let passed = record_checkpoint(&s, true, &v1);
    assert_eq!(
        record_read(Some(&passed), &s, &v1).state,
        ProgressState::Passed
    );

    let file = repo.join("src/validate.rs");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("n > MAX_TITLE", "n >= MAX_TITLE")).unwrap();
    let (_g2, v2) = enriched(&repo);
    let again = record_read(Some(&passed), &s, &v2);
    assert_eq!(again.state, ProgressState::Read);
    assert_ne!(again.content_hash, passed.content_hash);
}

#[test]
fn leaving_the_graph_marks_stale_but_a_missing_hash_or_order_does_not() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    copy_dir(&root().join("fixtures/repos/rust-notes"), &repo);
    let (_, v1) = enriched(&repo);
    let s = step("s", &[CHECK, CREATE]);
    let paths = vec![path(vec![s.clone()])];
    let r = record_read(None, &s, &v1);

    // Reordered focus: same hash.
    let mut rev = s.clone();
    rev.focus.reverse();
    assert_eq!(step_hash(&rev, &v1), r.content_hash);

    // A node left the graph: stale.
    let mut gone = v1.clone();
    gone.remove(&NodeId::new(CREATE));
    let stale = mark_stale(std::slice::from_ref(&r), &paths, &gone);
    assert_eq!(stale.len(), 1);

    // An empty map is not a change.
    assert_eq!(step_hash(&s, &Nodes::new()), None);
    assert!(mark_stale(std::slice::from_ref(&r), &paths, &Nodes::new()).is_empty());

    // A node lost its hash (enrichment failed): unknown, not stale.
    let mut unhashed = v1.clone();
    unhashed.get_mut(&NodeId::new(CHECK)).unwrap().content_hash = None;
    assert_eq!(step_hash(&s, &unhashed), None);
    assert!(mark_stale(std::slice::from_ref(&r), &paths, &unhashed).is_empty());

    // Stale is cleared by reading again; Failed is kept while current.
    let again = record_read(Some(&stale[0]), &s, &v1);
    assert_eq!(again.state, ProgressState::Read);
    let failed = record_checkpoint(&s, false, &v1);
    assert_eq!(
        record_read(Some(&failed), &s, &v1).state,
        ProgressState::Failed
    );
    // A record of another step is never returned.
    let other = step("other", &[CHECK, CREATE]);
    assert_eq!(
        record_read(Some(&failed), &other, &v1).step.as_str(),
        "other"
    );
}

#[test]
fn coverage_sums_to_area_size() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    copy_dir(&root().join("fixtures/repos/rust-notes"), &repo);
    let (g, n) = enriched(&repo);
    let tree = Hierarchy::build(&g, Some(&repo));
    let areas = Areas::build(&g, &tree);
    assert!(!areas.areas.is_empty());

    let steps = vec![
        step("a", &[CHECK]),
        step("b", &[CREATE, FETCH]),
        step("c", &["src_store_memorystore_save"]),
    ];
    let paths = vec![path(steps.clone())];
    let mut records = vec![
        record_read(None, &steps[0], &n),
        record_checkpoint(&steps[1], false, &n),
        record_read(None, &steps[2], &n),
    ];
    records[2].state = ProgressState::Stale;

    let cov = coverage(&areas, &n, &paths, &records);
    assert_eq!(cov.len(), areas.areas.len());
    for (c, a) in cov.iter().zip(&areas.areas) {
        assert_eq!(c.area, a.id);
        assert_eq!(c.seen + c.stale + c.unseen, a.size, "{}", a.name);
    }
    assert_eq!(cov.iter().map(|c| c.seen).sum::<u32>(), 3);
    assert_eq!(cov.iter().map(|c| c.stale).sum::<u32>(), 1);

    let none = coverage(&areas, &n, &paths, &[]);
    assert!(none.iter().all(|c| c.seen == 0 && c.unseen == c.size));
}
