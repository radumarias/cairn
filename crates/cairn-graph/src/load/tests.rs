use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use cairn_core::{Confidence, Error, NodeId, NodeKind, Relation, Span};
use petgraph::graph::EdgeIndex;
use serde_json::{Value, json};

use super::manifest::parse_manifest;
use super::*;

fn sample(links_key: &str) -> Value {
    json!({
        "directed": true,
        "multigraph": false,
        "graph": {"schema_version": 1, "graphify_version": "0.9.128", "note": "kept"},
        "nodes": [
            {"id": "main_rs_main", "label": "main", "file_type": "code",
             "source_file": "src/main.rs", "source_location": "L12", "community": 0},
            {"id": "app_handle_request", "label": "handle_request", "file_type": "code",
             "source_file": "src/app.rs", "source_location": "L609", "community": 1,
             "future_field": {"a": 1}},
            {"id": "std_string", "label": "String", "file_type": "code",
             "source_file": "", "external": true},
            {"id": "no_loc", "label": "thing", "source_file": "src/x.rs"},
            // duplicate id: the first entry wins
            {"id": "main_rs_main", "label": "main again", "source_file": "src/other.rs"}
        ],
        links_key: [
            {"source": "main_rs_main", "target": "app_handle_request", "relation": "calls",
             "confidence": "EXTRACTED", "confidence_score": 1.0,
             "source_file": "src/main.rs", "source_location": "L15", "context": "in main",
             "also_seen": [{"confidence": "EXTRACTED", "source_file": "src/main.rs",
                            "source_location": "L18"}]},
            {"source": "app_handle_request", "target": "std_string", "relation": "references",
             "confidence": "INFERRED", "confidence_score": 0.7, "source_file": "", "weight": 2},
            {"source": "app_handle_request", "target": "no_loc", "relation": "made_up_relation",
             "confidence": "AMBIGUOUS"},
            {"source": "app_handle_request", "target": "gone", "relation": "calls",
             "confidence": "EXTRACTED"}
        ],
        "hyperedges": [{"id": "h1", "nodes": ["main_rs_main", "app_handle_request"]}],
        "unknown_top": 7
    })
}

fn load(v: &Value) -> cairn_core::Result<Graph> {
    parse_graph(v.to_string().as_bytes())
}

#[test]
fn loads_nodes_and_edges() {
    let g = load(&sample("links")).unwrap();
    assert_eq!(g.node_count(), 4);
    assert_eq!(g.edge_count(), 3);
    assert_eq!(g.duplicate_nodes, 1);
    assert_eq!(g.dangling_edges, 1);
    assert_eq!(g.graphify_version.as_deref(), Some("0.9.128"));

    let n = g.node(&NodeId::new("app_handle_request")).unwrap();
    assert_eq!(n.label, "handle_request");
    assert_eq!(n.file.as_deref(), Some("src/app.rs"));
    assert_eq!(
        n.span,
        Some(Span {
            start: 609,
            end: 609
        })
    );
    assert_eq!(n.community, Some(1));
    assert_eq!(n.kind, NodeKind::Unknown);

    // first duplicate wins
    assert_eq!(g.node(&NodeId::new("main_rs_main")).unwrap().label, "main");
    assert!(g.node(&NodeId::new("gone")).is_none());
}

#[test]
fn external_and_empty_source_file() {
    let g = load(&sample("links")).unwrap();
    let ext = g.node(&NodeId::new("std_string")).unwrap();
    assert_eq!(ext.kind, NodeKind::External);
    assert_eq!(ext.file, None);
    assert_eq!(ext.span, None);
    assert_eq!(g.node(&NodeId::new("no_loc")).unwrap().span, None);
}

#[test]
fn edge_fields() {
    let g = load(&sample("links")).unwrap();
    let e: Vec<_> = g.edges().collect();
    assert_eq!(e[0].relation.as_str(), Relation::CALLS);
    assert_eq!(e[0].confidence, Confidence::Extracted);
    assert_eq!(e[0].score, Some(1.0));
    assert_eq!(e[0].file.as_deref(), Some("src/main.rs"));
    assert_eq!(e[0].line, Some(15));
    assert_eq!(e[0].context.as_deref(), Some("in main"));
    assert_eq!(e[1].confidence, Confidence::Inferred);
    assert_eq!(e[1].file, None);
    assert_eq!(e[2].relation.as_str(), "made_up_relation");
    assert_eq!(e[2].confidence, Confidence::Ambiguous);
    assert_eq!(e[2].score, None);
}

#[test]
fn links_and_edges_spellings_agree() {
    let a = load(&sample("links")).unwrap();
    let b = load(&sample("edges")).unwrap();
    assert_eq!(a.edge_count(), b.edge_count());
    assert!(a.edges().zip(b.edges()).all(|(x, y)| x == y));
}

#[test]
fn keeps_hyperedges_and_unknown_fields() {
    let g = load(&sample("links")).unwrap();
    assert_eq!(g.hyperedges.len(), 1);
    assert_eq!(g.extra["unknown_top"], 7);
    assert_eq!(g.extra["graph"]["note"], "kept");
    let extra = g.node_extra(&NodeId::new("app_handle_request")).unwrap();
    assert_eq!(extra["future_field"]["a"], 1);
    assert_eq!(extra["file_type"], "code");

    // unknown edge fields, such as also_seen and weight, are kept too
    let e0 = g.edge_extra(EdgeIndex::new(0)).unwrap();
    assert_eq!(e0["also_seen"][0]["source_location"], "L18");
    assert_eq!(g.edge_extra(EdgeIndex::new(1)).unwrap()["weight"], 2);
    assert!(g.edge_extra(EdgeIndex::new(2)).is_none());
}

#[test]
fn loose_values_do_not_fail_the_load() {
    let v = json!({
        "graph": {"schema_version": 1},
        "nodes": [
            {"id": "a", "label": "", "source_location": 12, "external": null},
            {"id": "b", "label": "b"}
        ],
        "links": [
            {"source": "a", "target": "b", "relation": "calls", "source_location": 7,
             "confidence_score": "0.5"}
        ]
    });
    let g = load(&v).unwrap();
    let a = g.node(&NodeId::new("a")).unwrap();
    assert_eq!(a.label, "a"); // empty label falls back to the id
    assert_eq!(a.span, Some(Span { start: 12, end: 12 }));
    assert_eq!(a.kind, NodeKind::Unknown);
    let e = g.edges().next().unwrap();
    assert_eq!(e.line, Some(7));
    assert_eq!(e.score, Some(0.5));
}

#[test]
fn graph_lookup_follows_edges() {
    let g = load(&sample("links")).unwrap();
    let i = g.index_of(&NodeId::new("app_handle_request")).unwrap();
    assert_eq!(g.graph().neighbors(i).count(), 2);
}

#[test]
fn schema_version_2_is_refused() {
    let mut v = sample("links");
    v["graph"]["schema_version"] = json!(2);
    let err = load(&v).unwrap_err();
    assert!(matches!(
        &err,
        Error::GraphSchemaUnsupported { found, supported } if found == "2" && supported == "1"
    ));
    let msg = err.to_string();
    assert!(msg.contains('2') && msg.contains('1'), "{msg}");
}

/// A newer schema may change the shape of nodes and edges; it is still refused
/// as an unsupported schema, not as an invalid graph.
#[test]
fn schema_is_checked_before_nodes_and_edges() {
    let v = json!({"graph": {"schema_version": 2}, "nodes": {"a": {}}, "links": [{"from": 1}]});
    assert!(matches!(
        load(&v),
        Err(Error::GraphSchemaUnsupported { found, .. }) if found == "2"
    ));
}

#[test]
fn schema_version_as_text_is_shown_quoted() {
    let mut v = sample("links");
    v["graph"]["schema_version"] = json!("1");
    let err = load(&v).unwrap_err();
    assert!(
        matches!(&err, Error::GraphSchemaUnsupported { found, .. } if found == "\"1\""),
        "{err}"
    );
}

#[test]
fn missing_schema_version_is_refused() {
    let mut v = sample("links");
    v["graph"].as_object_mut().unwrap().remove("schema_version");
    assert!(matches!(
        load(&v),
        Err(Error::GraphSchemaUnsupported { .. })
    ));
}

#[test]
fn bad_json_is_invalid_graph() {
    assert!(matches!(parse_graph(b"{nope"), Err(Error::InvalidGraph(_))));
    let v = json!({"graph": {"schema_version": 1}, "nodes": [{"label": "no id"}]});
    assert!(matches!(load(&v), Err(Error::InvalidGraph(_))));
    let v = json!({"graph": {"schema_version": 1}, "nodes": {"a": 1}});
    assert!(matches!(load(&v), Err(Error::InvalidGraph(_))));
    assert!(parse_graph(b"[]").is_err());
}

#[test]
fn line_parsing() {
    use super::graph::parse_line;
    assert_eq!(parse_line("L609"), Some(609));
    assert_eq!(parse_line("609"), Some(609));
    assert_eq!(parse_line("L10-L20"), Some(10));
    assert_eq!(parse_line("L0"), None);
    assert_eq!(parse_line(""), None);
    assert_eq!(parse_line("abc"), None);
}

#[test]
fn manifest_shapes() {
    let a = parse_manifest(
        br#"{"files": {"src/a.rs": {"ast_hash": "h1"}, "src/b.rs": {"hash": "h2"}}}"#,
        &[],
    )
    .unwrap();
    assert_eq!(a.hash("src/a.rs"), Some("h1"));
    assert_eq!(a.hash("src/b.rs"), Some("h2"));
    let b = parse_manifest(
        br#"{"src/a.rs": {"sha256": "h3", "mtime": 1}, "x": 5}"#,
        &[],
    )
    .unwrap();
    assert_eq!(b.hash("src/a.rs"), Some("h3"));
    assert_eq!(b.hash("x"), None);
    assert!(parse_manifest(b"[]", &[]).is_err());
}

/// The shape graphify 0.9.128 writes: flat, `ast_hash` and `semantic_hash`.
#[test]
fn manifest_graphify_shape() {
    let m = parse_manifest(
        br#"{
            "src/a.rs": {"mtime": 1.5, "seen": 2.5, "ast_hash": "h1", "semantic_hash": "h1"},
            "src/b.rs": {"mtime": 1.5, "seen": 2.5, "ast_hash": "", "semantic_hash": ""},
            "src/c.rs": {"mtime": 1.5, "ast_hash": "", "semantic_hash": "h3"},
            "files": {"mtime": 1.5, "ast_hash": "h4", "semantic_hash": ""},
            "src/d.rs": ""
        }"#,
        &[],
    )
    .unwrap();
    assert_eq!(m.hash("src/a.rs"), Some("h1"));
    assert_eq!(m.hash("src/b.rs"), None); // blanked hashes are no hash
    assert_eq!(m.hash("src/c.rs"), Some("h3"));
    assert_eq!(m.hash("files"), Some("h4")); // a file named `files`, not a wrapper
    assert_eq!(m.hash("src/d.rs"), None);
}

#[test]
fn nulls_and_numbers_are_lenient() {
    let v = json!({
        "graph": {"schema_version": 1},
        "nodes": [
            {"id": 1, "label": 5, "source_file": 7, "community": "x", "source_location": true},
            {"id": 2, "community": -1},
            {"id": "c", "community": 3}
        ],
        "links": [
            {"source": 1, "target": 2, "relation": "calls", "confidence": 3,
             "context": [], "source_file": {}, "confidence_score": null},
            {"source": 2, "target": "c", "relation": null},
            {"source": 2, "target": "c", "relation": ""},
            {"source": 2, "relation": "calls"},
            "junk"
        ],
        "hyperedges": null
    });
    let g = load(&v).unwrap();
    assert_eq!(g.node_count(), 3);
    let n = g.node(&NodeId::new("1")).unwrap();
    assert_eq!(
        (n.label.as_str(), n.file.as_deref(), n.community),
        ("1", None, None)
    );
    assert_eq!(g.node(&NodeId::new("2")).unwrap().community, None);
    assert_eq!(g.node(&NodeId::new("c")).unwrap().community, Some(3));
    assert_eq!(g.edge_count(), 1);
    assert_eq!(g.invalid_edges, 4);
    let e = g.edges().next().unwrap();
    assert_eq!(
        (e.confidence, e.context.as_deref(), e.file.as_deref()),
        (Confidence::Inferred, None, None)
    );
    assert!(g.hyperedges.is_empty());

    let v = json!({"graph": {"schema_version": 1}, "nodes": null, "links": null, "edges": null});
    let g = load(&v).unwrap();
    assert_eq!((g.node_count(), g.edge_count()), (0, 0));
}

#[test]
fn links_and_edges_are_merged() {
    let v = json!({
        "graph": {"schema_version": 1},
        "nodes": [{"id": "a"}, {"id": "b"}],
        "links": [{"source": "a", "target": "b", "relation": "calls"}],
        "edges": [{"source": "b", "target": "a", "relation": "uses"}]
    });
    assert_eq!(load(&v).unwrap().edge_count(), 2);
}

#[test]
fn direction_follows_markers_then_arc_order() {
    let v = json!({
        "directed": false,
        "graph": {"schema_version": 1},
        "nodes": [{"id": "a"}, {"id": "b"}, {"id": "c"}],
        "links": [
            {"source": "a", "target": "b", "relation": "calls"},
            // legacy canonicalised file: stored order is not the true direction
            {"source": "b", "target": "c", "_src": "c", "_tgt": "b", "relation": "calls"}
        ]
    });
    let g = load(&v).unwrap();
    let e: Vec<_> = g.edges().collect();
    assert_eq!((e[0].source.as_str(), e[0].target.as_str()), ("a", "b"));
    assert_eq!((e[1].source.as_str(), e[1].target.as_str()), ("c", "b"));
    assert_eq!(g.extra["directed"], false);
    let c = g.index_of(&NodeId::new("c")).unwrap();
    assert_eq!(g.graph().neighbors(c).count(), 1);
    // markers are consumed, not left in the extras
    assert!(g.edge_extra(EdgeIndex::new(1)).is_none());
}

#[test]
fn scores_outside_unit_range_are_dropped() {
    let v = json!({
        "graph": {"schema_version": 1},
        "nodes": [{"id": "a"}, {"id": "b"}],
        "links": [
            {"source": "a", "target": "b", "relation": "calls", "confidence_score": 1.5},
            {"source": "a", "target": "b", "relation": "calls", "confidence_score": -0.1},
            {"source": "a", "target": "b", "relation": "calls", "confidence_score": 0.0}
        ]
    });
    let s: Vec<_> = load(&v).unwrap().edges().map(|e| e.score).collect();
    assert_eq!(s, [None, None, Some(0.0)]);
}

#[test]
fn source_file_paths_are_normalised() {
    use super::paths::normalize;
    let roots = vec!["/work/repo".to_owned()];
    assert_eq!(normalize("./src/a.rs", &roots), "src/a.rs");
    assert_eq!(normalize("src\\a.rs", &roots), "src/a.rs");
    assert_eq!(normalize("/work/repo/src/a.rs", &roots), "src/a.rs");
    assert_eq!(
        normalize("/work/repository/a.rs", &roots),
        "/work/repository/a.rs"
    );
    assert_eq!(normalize("/elsewhere/a.rs", &roots), "/elsewhere/a.rs");
    assert_eq!(normalize("/work/repo/a.rs", &[]), "/work/repo/a.rs");

    let m = parse_manifest(
        br#"{"./src/a.rs": {"ast_hash": "h"}, "/work/repo/b.rs": "g"}"#,
        &roots,
    )
    .unwrap();
    assert_eq!((m.hash("src/a.rs"), m.hash("b.rs")), (Some("h"), Some("g")));
}

#[test]
fn directory_load_makes_paths_repo_relative() {
    let repo = tempfile::tempdir().unwrap();
    let out = repo.path().join("graphify-out");
    fs::create_dir(&out).unwrap();
    let abs = format!("{}/src/a.rs", repo.path().display());
    let v = json!({
        "graph": {"schema_version": 1},
        "nodes": [{"id": "a", "source_file": abs}, {"id": "b", "source_file": ".\\src\\b.rs"}],
        "links": [{"source": "a", "target": "b", "relation": "calls", "source_file": abs}]
    });
    fs::write(out.join("graph.json"), v.to_string()).unwrap();
    let g = load_graph(&out).unwrap();
    assert_eq!(
        g.node(&NodeId::new("a")).unwrap().file.as_deref(),
        Some("src/a.rs")
    );
    assert_eq!(
        g.node(&NodeId::new("b")).unwrap().file.as_deref(),
        Some("src/b.rs")
    );
    assert_eq!(g.edges().next().unwrap().file.as_deref(), Some("src/a.rs"));
}

#[test]
fn broken_manifest_does_not_fail_the_graph() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("graph.json"), sample("links").to_string()).unwrap();
    fs::write(dir.path().join("manifest.json"), "{nope").unwrap();
    let g = load_graph(dir.path()).unwrap();
    assert_eq!(g.node_count(), 4);
    assert!(g.manifest.is_none());
    assert!(
        g.manifest_error
            .as_deref()
            .is_some_and(|e| e.contains("manifest.json"))
    );
    // a manifest that is a directory is not a file: no manifest, no error
    fs::remove_file(dir.path().join("manifest.json")).unwrap();
    fs::create_dir(dir.path().join("manifest.json")).unwrap();
    let g = load_graph(dir.path()).unwrap();
    assert!(g.manifest.is_none() && g.manifest_error.is_none());
}

#[test]
fn manifest_wrapper_needs_every_value_an_entry() {
    // `files` holds scalars: it is a file's entry, not a wrapper
    let m = parse_manifest(
        br#"{"files": {"ast_hash": "h", "mtime": 1}, "a": {"ast_hash": "x"}}"#,
        &[],
    )
    .unwrap();
    assert_eq!((m.hash("files"), m.hash("a")), (Some("h"), Some("x")));
    // mixed values: not a wrapper either
    let m = parse_manifest(br#"{"files": {"a": {"ast_hash": "x"}, "b": 1}}"#, &[]).unwrap();
    assert_eq!(m.hash("a"), None);
}

#[test]
fn load_graph_reads_directory() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("graph.json"), sample("links").to_string()).unwrap();
    assert!(load_graph(dir.path()).unwrap().manifest.is_none());
    fs::write(
        dir.path().join("manifest.json"),
        r#"{"src/main.rs": "abc"}"#,
    )
    .unwrap();
    let g = load_graph(dir.path()).unwrap();
    assert_eq!(g.manifest.unwrap().hash("src/main.rs"), Some("abc"));
    assert!(matches!(
        load_graph(&dir.path().join("missing")),
        Err(Error::InvalidGraph(_))
    ));
}

/// Every saved `graph.json` under `fixtures/graphs/`, sorted. Panics if there is
/// none: the recordings are committed, so their absence is a broken checkout.
pub(crate) fn fixture_graphs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs");
    let mut files = Vec::new();
    find_graphs(&root, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "{} holds no graph.json; run scripts/make-fixtures.sh",
        root.display()
    );
    files
}

fn find_graphs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        // file_type does not follow symlinks, so a link loop cannot recurse forever.
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            find_graphs(&p, out);
        } else if p.file_name().is_some_and(|n| n == "graph.json") {
            out.push(p);
        }
    }
}

/// Every saved graphify output under `fixtures/graphs/` loads, and its counts
/// match the file: one node per distinct id, one edge per entry whose two
/// endpoints are nodes. The expected counts are worked out here from the JSON,
/// not from the loader's own tallies.
#[test]
fn fixture_graphs_load_and_counts_match() {
    for f in fixture_graphs() {
        let text = fs::read_to_string(&f).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let nodes = v["nodes"].as_array().cloned().unwrap_or_default();
        let links = v
            .get("links")
            .or_else(|| v.get("edges"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ids: HashSet<&str> = nodes.iter().filter_map(|n| n["id"].as_str()).collect();
        let edges = links
            .iter()
            .filter(|e| {
                [&e["source"], &e["target"]]
                    .iter()
                    .all(|end| end.as_str().is_some_and(|id| ids.contains(id)))
            })
            .count();
        let g =
            load_graph(f.parent().unwrap()).unwrap_or_else(|err| panic!("{}: {err}", f.display()));
        assert_eq!(g.node_count(), ids.len(), "{}", f.display());
        assert_eq!(
            g.node_count() + g.duplicate_nodes,
            nodes.len(),
            "{}",
            f.display()
        );
        assert_eq!(g.edge_count(), edges, "{}", f.display());
        assert_eq!(
            g.edge_count() + g.dangling_edges,
            links.len(),
            "{}",
            f.display()
        );
        if f.with_file_name("manifest.json").is_file() {
            assert!(
                g.manifest.as_ref().is_some_and(|m| !m.files.is_empty()),
                "{}: manifest.json gave no hashes",
                f.display()
            );
        }
    }
}

/// `cargo test -p cairn-graph --release -- --ignored --nocapture bench`
#[test]
#[ignore = "benchmark; run in release"]
fn bench_load_50k_nodes() {
    let n = 50_000;
    let nodes: Vec<Value> = (0..n)
        .map(|i| {
            json!({"id": format!("mod{}_sym{i}", i / 50), "label": format!("sym{i}"),
                   "file_type": "code", "source_file": format!("src/mod{}.rs", i / 50),
                   "source_location": format!("L{}", i % 500 + 1), "community": i % 40})
        })
        .collect();
    let links: Vec<Value> = (0..n * 2)
        .map(|i| {
            json!({"source": format!("mod{}_sym{}", (i / 2) / 50, i / 2),
                   "target": format!("mod{}_sym{}", ((i * 7919) % n) / 50, (i * 7919) % n),
                   "relation": "calls", "confidence": "EXTRACTED", "confidence_score": 1.0,
                   "source_file": "src/x.rs", "source_location": "L1"})
        })
        .collect();
    let doc = json!({"graph": {"schema_version": 1, "graphify_version": "0.9.128"},
                     "nodes": nodes, "links": links});
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("graph.json");
    fs::write(&path, doc.to_string()).unwrap();
    let mb = fs::metadata(&path).unwrap().len() as f64 / 1e6;
    let t = Instant::now();
    let g = load_graph(dir.path()).unwrap();
    let ms = t.elapsed().as_millis();
    println!(
        "bench: {} nodes, {} edges, {mb:.1} MB loaded in {ms} ms",
        g.node_count(),
        g.edge_count()
    );
    assert_eq!(g.node_count(), n);
    assert_eq!(g.edge_count(), n * 2);
}

fn rust_notes() -> Graph {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs/rust-notes/0.9.128");
    load_graph(&dir).unwrap()
}

fn targets_of(g: &Graph, from: &str, relation: &str) -> Vec<String> {
    let s = g.index_of(&NodeId::new(from)).unwrap();
    let mut out: Vec<String> = g
        .graph()
        .edges(s)
        .filter(|e| e.weight().relation.as_str() == relation)
        .map(|e| e.weight().target.as_str().to_owned())
        .collect();
    out.sort();
    out
}

/// Real graphify 0.9.128 output: `use notes_fixture::app::handle_request` in
/// `main.rs` and `tests/flow.rs` points at external stubs, which resolve to the
/// crate's own symbols; `std` imports stay external.
#[test]
fn crate_name_imports_resolve_on_rust_notes() {
    use petgraph::visit::EdgeRef;
    let mut g = rust_notes();
    let before = (g.node_count(), g.edge_count());
    assert!(g.node(&NodeId::new("handle_request")).is_some());

    let r = g.resolve_crate_imports(&SourceRoots::single("."));
    assert_eq!(
        r,
        ImportResolution {
            edges: 4,
            stubs_removed: 2
        }
    );
    assert_eq!((g.node_count(), g.edge_count()), (before.0 - 2, before.1));
    assert!(g.node(&NodeId::new("handle_request")).is_none());
    assert!(g.node(&NodeId::new("request")).is_none());
    assert!(
        g.node(&NodeId::new("btreemap")).is_some(),
        "std stays external"
    );
    assert!(g.node(&NodeId::new("fmt")).is_some());
    for from in ["src_main", "tests_flow"] {
        let t = targets_of(&g, from, Relation::IMPORTS_FROM);
        assert!(
            t.contains(&"src_app_handle_request".to_owned()),
            "{from}: {t:?}"
        );
        assert!(t.contains(&"src_model_request".to_owned()), "{from}: {t:?}");
    }
    // The index, the petgraph and the extras still agree after the rebuild.
    for n in g.nodes() {
        assert_eq!(g.graph()[g.index_of(&n.id).unwrap()].id, n.id);
    }
    for e in g.graph().edge_references() {
        assert_eq!(g.graph()[e.source()].id, e.weight().source);
        assert_eq!(g.graph()[e.target()].id, e.weight().target);
    }
    let moved: Vec<_> = g
        .graph()
        .edge_references()
        .filter_map(|e| {
            let from = g.edge_extra(e.id())?.get(RESOLVED_FROM)?.as_str()?;
            Some((e.weight().source.as_str(), from, e.weight().confidence))
        })
        .collect();
    assert_eq!(moved.len(), 4);
    assert!(moved.iter().all(|m| m.2 == Confidence::Extracted));
    assert!(moved.contains(&("src_main", "handle_request", Confidence::Extracted)));
    // The graphify extras of a moved edge are kept.
    let e = g
        .graph()
        .edge_references()
        .find(|e| {
            g.edge_extra(e.id())
                .is_some_and(|x| x.contains_key(RESOLVED_FROM))
        })
        .unwrap();
    assert!(
        g.edge_extra(e.id())
            .unwrap()
            .contains_key("_rust_use_module_path")
    );

    assert_eq!(
        g.resolve_crate_imports(&SourceRoots::single(".")),
        ImportResolution::default(),
        "idempotent"
    );
}

fn use_edge(src: &str, tgt: &str, segments: &[&str]) -> Value {
    json!({"source": src, "target": tgt, "relation": "imports_from", "confidence": "EXTRACTED",
           "_rust_use_module_path": {"root": segments[0], "segments": segments}})
}

#[test]
fn crate_imports_resolve_to_mod_rs_modules_and_lib() {
    let doc = json!({"graph": {"schema_version": 1}, "nodes": [
        {"id": "pkg", "label": "my-crate", "source_file": "crates/my/Cargo.toml", "type": "package"},
        {"id": "dep", "label": "other_crate", "source_file": "crates/my/Cargo.toml"},
        {"id": "bin", "label": "main.rs", "source_file": "crates/my/src/main.rs"},
        // graphify labels a nested file with a path suffix, not its bare name.
        {"id": "net", "label": "net/mod.rs", "source_file": "crates/my/src/net/mod.rs"},
        {"id": "net_dial", "label": "dial()", "source_file": "crates/my/src/net/mod.rs"},
        {"id": "lib_run", "label": "run()", "source_file": "crates/my/src/lib.rs"},
        {"id": "dial", "label": "dial", "external": true},
        {"id": "run", "label": "run", "external": true},
        {"id": "netmod", "label": "net", "external": true},
        {"id": "other", "label": "other", "external": true}
    ], "links": [
        use_edge("bin", "dial", &["my_crate", "net", "dial"]),
        use_edge("bin", "run", &["my_crate", "run"]),
        use_edge("bin", "netmod", &["my_crate", "net"]),
        use_edge("bin", "other", &["other_crate", "net", "dial"]),
        {"source": "bin", "target": "dial", "relation": "calls"}
    ]});
    let mut g = load(&doc).unwrap();
    let r = g.resolve_crate_imports(&SourceRoots::single("."));
    // `dial` keeps a `calls` edge that is not an import, so it stays.
    assert_eq!(
        r,
        ImportResolution {
            edges: 3,
            stubs_removed: 2
        }
    );
    assert_eq!(
        targets_of(&g, "bin", Relation::IMPORTS_FROM),
        ["lib_run", "net", "net_dial", "other"]
    );
    assert_eq!(targets_of(&g, "bin", Relation::CALLS), ["dial"]);
    assert!(g.node(&NodeId::new("dial")).is_some());
    assert!(g.node(&NodeId::new("run")).is_none());
}

#[test]
fn ambiguous_or_unlisted_crate_imports_stay() {
    let doc = json!({"graph": {"schema_version": 1}, "nodes": [
        {"id": "pkg", "label": "app", "source_file": "Cargo.toml", "type": "package"},
        {"id": "toml", "label": "Cargo.toml", "source_file": "Cargo.toml"},
        {"id": "bin", "label": "main.rs", "source_file": "src/main.rs"},
        {"id": "a1", "label": "Thing", "source_file": "src/m.rs"},
        {"id": "a2", "label": "Thing", "source_file": "src/m/mod.rs"},
        {"id": "thing", "label": "Thing", "external": true},
        {"id": "gone", "label": "gone", "external": true}
    ], "links": [
        use_edge("bin", "thing", &["app", "m", "Thing"]),
        use_edge("bin", "gone", &["app", "m", "gone"]),
        {"source": "bin", "target": "gone", "relation": "imports_from",
         "_rust_use_module_path": {"root": "app", "segments": "app::m::gone"}}
    ]});
    let mut g = load(&doc).unwrap();
    assert_eq!(
        g.resolve_crate_imports(&SourceRoots::single(".")),
        ImportResolution::default()
    );
    assert_eq!(g.node_count(), 7);
}

#[test]
fn inferred_edges_are_added_once_and_marked() {
    let mut g = load(&sample("links")).unwrap();
    let loaded: Vec<EdgeIndex> = g.graph().edge_indices().collect();
    let mut e = g.edges().next().unwrap().clone();
    let duplicate = e.clone();
    e.relation = Relation::new("calls_again");
    e.confidence = Confidence::Extracted;
    let mut dangling = e.clone();
    dangling.target = NodeId::new("nowhere");
    let n = g.edge_count();
    assert_eq!(g.add_inferred_edges([duplicate, e.clone(), dangling, e]), 1);
    assert_eq!(g.edge_count(), n + 1);
    let added = g.graph().edge_indices().next_back().unwrap();
    assert_eq!(g.graph()[added].confidence, Confidence::Inferred);
    assert!(g.is_cairn_edge(added));
    assert!(loaded.iter().all(|&i| !g.is_cairn_edge(i)));
    assert_eq!(
        g.edge_extra(added).unwrap()["_origin"].as_str(),
        Some(CAIRN_ORIGIN)
    );
}

/// A generic type has a struct node and an impl-block node of one name; the
/// one labelled exactly so is the import's target.
#[test]
fn a_crate_import_of_a_generic_type_resolves_to_the_type() {
    let doc = json!({"graph": {"schema_version": 1}, "nodes": [
        {"id": "pkg", "label": "notes-fixture", "source_file": "Cargo.toml", "type": "package"},
        {"id": "flow", "label": "flow.rs", "source_file": "tests/flow.rs"},
        {"id": "svc", "label": "NoteService", "source_file": "src/service.rs"},
        {"id": "svc_impl", "label": "NoteService<S>", "source_file": "src/service.rs"},
        {"id": "noteservice", "label": "noteservice", "external": true}
    ], "links": [
        use_edge("flow", "noteservice", &["notes_fixture", "service", "NoteService"])
    ]});
    let mut g = load(&doc).unwrap();
    assert_eq!(
        g.resolve_crate_imports(&SourceRoots::single(".")),
        ImportResolution {
            edges: 1,
            stubs_removed: 1
        }
    );
    assert_eq!(targets_of(&g, "flow", Relation::IMPORTS_FROM), ["svc"]);
}
