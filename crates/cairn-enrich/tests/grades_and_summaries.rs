//! Grades and summaries on the real graphify output of the fixture trees.

use std::path::{Path, PathBuf};

use cairn_core::{Complexity, Node, SummarySource};
use cairn_enrich::SourceRoots;
use cairn_enrich::{complexity::grade_nodes, enrich, summary::summarise_nodes};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(tree: &str) -> Vec<Node> {
    let graph =
        cairn_graph::load::load_graph(&root().join("fixtures/graphs").join(tree).join("0.9.128"))
            .unwrap();
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    let repo = root().join("fixtures/repos").join(tree);
    enrich(&SourceRoots::single(&repo), &mut nodes);
    grade_nodes(&SourceRoots::single(&repo), &mut nodes, graph.edges());
    summarise_nodes(&mut nodes, graph.edges());
    nodes
}

const TREES: [&str; 3] = ["rust-notes", "py-inventory", "ts-shapes"];

#[test]
fn every_node_with_a_file_is_graded_and_summarised() {
    for tree in TREES {
        let nodes = run(tree);
        let mut graded = 0;
        for n in &nodes {
            if n.file.is_some() && n.kind != cairn_core::NodeKind::External {
                assert!(n.summary.is_some(), "{tree}: {} has no summary", n.id);
                graded += usize::from(n.complexity.is_some());
            }
            if let Some(s) = &n.summary {
                assert!(
                    !s.text.is_empty() && !s.text.contains('\n'),
                    "{tree}: {}",
                    n.id
                );
            }
        }
        assert!(graded > 0, "{tree}: nothing graded");
    }
}

#[test]
fn rust_notes_summaries_and_grades() {
    let nodes = run("rust-notes");
    let create = nodes.iter().find(|n| n.label.contains("create")).unwrap();
    assert!(create.complexity.is_some());
    // A documented node takes its first sentence; the others get a graph line.
    let doc = nodes
        .iter()
        .find(|n| n.doc.is_some() && n.summary.is_some())
        .expect("a documented node");
    assert_eq!(
        doc.summary.as_ref().unwrap().source,
        SummarySource::DocComment
    );
    let graph_line = nodes
        .iter()
        .filter_map(|n| n.summary.as_ref())
        .find(|s| s.source == SummarySource::Graph && s.text.contains("used by"))
        .expect("a graph line with users");
    assert!(graph_line.text.contains(" in "), "{}", graph_line.text);
    // Small fixture: nothing is complex.
    assert!(
        nodes
            .iter()
            .all(|n| n.complexity != Some(Complexity::Complex))
    );
}

#[test]
fn the_output_does_not_depend_on_edge_order() {
    let graph =
        cairn_graph::load::load_graph(&root().join("fixtures/graphs/rust-notes/0.9.128")).unwrap();
    let repo = root().join("fixtures/repos/rust-notes");
    let mut edges: Vec<_> = graph.edges().cloned().collect();
    let mut a: Vec<Node> = graph.nodes().cloned().collect();
    enrich(&SourceRoots::single(&repo), &mut a);
    let mut b = a.clone();
    grade_nodes(&SourceRoots::single(&repo), &mut a, &edges);
    summarise_nodes(&mut a, &edges);
    edges.reverse();
    grade_nodes(&SourceRoots::single(&repo), &mut b, &edges);
    summarise_nodes(&mut b, &edges);
    assert_eq!(a, b);
}

#[test]
fn an_agent_summary_is_kept() {
    let mut nodes = run("rust-notes");
    let agent = cairn_core::Summary {
        text: "by agent".into(),
        source: SummarySource::Agent,
    };
    nodes[0].summary = Some(agent.clone());
    summarise_nodes(&mut nodes, []);
    assert_eq!(nodes[0].summary.as_ref(), Some(&agent));
}

#[test]
fn a_branchy_function_is_complex_and_a_stale_grade_is_cleared() {
    use cairn_core::{Node, NodeCategory, NodeId, NodeKind, Span};
    let dir = tempfile::tempdir().unwrap();
    let mut src = String::from("fn busy(x: i32) -> i32 {\n");
    for i in 0..12 {
        src.push_str(&format!("    if x == {i} {{ return {i}; }}\n"));
    }
    src.push_str("    for _ in 0..x { if x > 3 && x < 9 { return 0; } }\n");
    for _ in 0..50 {
        src.push_str("    let _y = x;\n");
    }
    src.push_str("    x\n}\n");
    std::fs::write(dir.path().join("a.rs"), &src).unwrap();
    let end = u32::try_from(src.lines().count()).unwrap();
    let node = |id: &str, kind, span: Option<Span>| Node {
        id: NodeId::new(id),
        label: id.into(),
        kind,
        file: Some("a.rs".into()),
        span,
        signature: None,
        doc: None,
        community: None,
        content_hash: None,
        category: NodeCategory::Code,
        complexity: Some(Complexity::Complex), // stale
        summary: None,
    };
    let mut nodes = vec![
        node("file", NodeKind::File, None),
        node("busy", NodeKind::Function, Some(Span { start: 1, end })),
        node("ext", NodeKind::External, None),
    ];
    nodes[2].file = None;
    grade_nodes(&SourceRoots::single(dir.path()), &mut nodes, []);
    assert_eq!(nodes[1].complexity, Some(Complexity::Complex));
    assert_eq!(
        nodes[0].complexity,
        Some(Complexity::Complex),
        "file rolls up"
    );
    assert_eq!(nodes[2].complexity, None, "stale grade cleared");
}
