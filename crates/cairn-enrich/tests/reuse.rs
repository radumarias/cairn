//! An `Enricher` kept between runs gives exactly what a fresh one gives, and
//! parses again only the files whose bytes changed: enrichment, inferred
//! calls and complexity grades of `fixtures/repos/rust-notes`, before and
//! after an edit.

use std::fs;
use std::path::Path;

use cairn_core::{Edge, Node, NodeId};
use cairn_enrich::{EnrichReport, Enricher, SourceRoots};
use cairn_graph::load::{Graph, load_graph};

fn fixture(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// What a snapshot takes from enrichment, in the order it takes it.
fn run(enricher: &Enricher, root: &Path, graph: &Graph) -> (Vec<Node>, Vec<Edge>, EnrichReport) {
    let roots = SourceRoots::single(root);
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    let report = enricher.enrich(&roots, &mut nodes);
    let inferred = enricher.infer_calls(&roots, &nodes, graph.edges());
    enricher.grade_nodes(&roots, &mut nodes, graph.edges().chain(&inferred));
    (nodes, inferred, report)
}

fn node<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
    nodes.iter().find(|n| n.id == NodeId::new(id)).unwrap()
}

#[test]
fn a_kept_enricher_equals_a_fresh_one_and_parses_only_what_changed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rust-notes");
    copy_dir(&fixture("fixtures/repos/rust-notes"), &root);
    let graph = load_graph(&fixture("fixtures/graphs/rust-notes/0.9.128")).unwrap();

    let kept = Enricher::new();
    let (before, inferred_before, first) = run(&kept, &root, &graph);
    assert!(first.files_parsed > 1, "{first:?}");
    assert!(!inferred_before.is_empty());

    // Unchanged: nothing is parsed, and the result is the same.
    let (again, inferred_again, report) = run(&kept, &root, &graph);
    assert_eq!(report.files_parsed, 0, "{report:?}");
    assert_eq!((&again, &inferred_again), (&before, &inferred_before));

    // `check_title` grows branches and a call, and moves down two lines.
    let path = root.join("src/validate.rs");
    let text = fs::read_to_string(&path).unwrap().replace(
        "pub const MAX_TITLE: usize = 40;\n",
        "pub const MAX_TITLE: usize = 40;\n\n// Two more lines.\n",
    );
    let text = text.replace(
        "    let n = title.trim().chars().count();\n",
        "    let n = title.trim().chars().count();\n    \
         if n == 1 || n == 2 && title.is_empty() {\n        \
         return check_title(title.trim());\n    }\n    \
         for _ in 0..n {\n        if n == 3 { break; }\n    }\n",
    );
    fs::write(&path, text).unwrap();

    let (warm_nodes, warm_inferred, warm) = run(&kept, &root, &graph);
    let (fresh_nodes, fresh_inferred, fresh) = run(&Enricher::new(), &root, &graph);
    assert_eq!(warm_nodes, fresh_nodes);
    assert_eq!(warm_inferred, fresh_inferred);
    assert_eq!(warm.unmatched, fresh.unmatched);
    assert_eq!(warm.rules, fresh.rules);
    assert_eq!(warm.files_parsed, 1, "only validate.rs: {warm:?}");

    // The edit is seen: the span moved and grew, and the grade rose.
    let id = "src_validate_check_title";
    let (old, new) = (node(&before, id), node(&warm_nodes, id));
    assert_ne!(old.span, new.span);
    assert_ne!(old.complexity, new.complexity);
}
