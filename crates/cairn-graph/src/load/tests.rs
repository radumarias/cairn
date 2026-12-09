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
    assert_eq!(g.graph.neighbors(i).count(), 2);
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
    let a =
        parse_manifest(br#"{"files": {"src/a.rs": "h1", "src/b.rs": {"hash": "h2"}}}"#).unwrap();
    assert_eq!(a.hash("src/a.rs"), Some("h1"));
    assert_eq!(a.hash("src/b.rs"), Some("h2"));
    let b = parse_manifest(br#"{"src/a.rs": {"sha256": "h3", "mtime": 1}, "x": 5}"#).unwrap();
    assert_eq!(b.hash("src/a.rs"), Some("h3"));
    assert_eq!(b.hash("x"), None);
    assert!(parse_manifest(b"[]").is_err());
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
    )
    .unwrap();
    assert_eq!(m.hash("src/a.rs"), Some("h1"));
    assert_eq!(m.hash("src/b.rs"), None); // blanked hashes are no hash
    assert_eq!(m.hash("src/c.rs"), Some("h3"));
    assert_eq!(m.hash("files"), Some("h4")); // a file named `files`, not a wrapper
    assert_eq!(m.hash("src/d.rs"), None);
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
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs");
    let mut files = Vec::new();
    find_graphs(&root, &mut files);
    if !root.exists() {
        // fixtures/README.md: the graphs land in a follow-up generated by graphify.
        eprintln!("note: no fixtures/graphs/ yet; nothing to check");
    }
    assert!(
        !root.exists() || !files.is_empty(),
        "{} exists but holds no graph.json",
        root.display()
    );
    for f in files {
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
