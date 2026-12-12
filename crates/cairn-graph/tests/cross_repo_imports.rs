//! Imports between the repositories of a system that graphify leaves on
//! external stubs, resolved by `Graph::resolve_crate_imports`: one test per
//! row of "Edges between repositories" in `docs/design/multi-repo.md`, the
//! refusals included, on `fixtures/graphs/system-notes` (`cli` depends on
//! `core`).

use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::{Confidence, Edge, NodeId, NodeKind, Relation};
use cairn_graph::load::{
    Graph, ImportResolution, RESOLVED_FROM, SourceRoots, SystemMember, load_system_graph,
};
use cairn_graph::query::trace;
use petgraph::visit::EdgeRef;
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn graphs() -> PathBuf {
    fixtures().join("graphs/system-notes/0.9.128")
}

fn merged() -> Value {
    serde_json::from_slice(&fs::read(graphs().join("merged-graph.json")).unwrap()).unwrap()
}

/// A copy of the fixture's two checkouts under `tmp`, `notes-core` and
/// `notes-cli`.
fn copy_repos(tmp: &Path) {
    for member in ["notes-core", "notes-cli"] {
        let from = fixtures().join("repos/system-notes").join(member);
        for f in [
            "Cargo.toml",
            "src/lib.rs",
            "src/store.rs",
            "src/validate.rs",
            "src/main.rs",
        ] {
            let src = from.join(f);
            if src.is_file() {
                let dst = tmp.join(member).join(f);
                fs::create_dir_all(dst.parent().unwrap()).unwrap();
                fs::copy(src, dst).unwrap();
            }
        }
    }
}

/// A system loaded from `doc`, with the members `(name, checkout under tmp,
/// graphify output in the fixture)`.
struct System {
    graph: Graph,
    roots: SourceRoots,
    _tmp: tempfile::TempDir,
}

fn load(doc: &Value, tmp: tempfile::TempDir, members: &[(&str, &str, &str)]) -> System {
    let path = tmp.path().join("merged-graph.json");
    fs::write(&path, serde_json::to_vec(doc).unwrap()).unwrap();
    let list: Vec<SystemMember> = members
        .iter()
        .map(|(name, _, out)| SystemMember {
            name: (*name).into(),
            out_dir: graphs().join(out),
        })
        .collect();
    let graph = load_system_graph(&path, &list).unwrap();
    let roots = SourceRoots::system(
        members
            .iter()
            .map(|(name, dir, _)| (*name, tmp.path().join(dir))),
    );
    System {
        graph,
        roots,
        _tmp: tmp,
    }
}

/// The fixture system, with `edit` applied to `notes-cli/Cargo.toml`.
fn notes(edit: impl FnOnce(&str) -> String) -> System {
    let tmp = tempfile::tempdir().unwrap();
    copy_repos(tmp.path());
    let manifest = tmp.path().join("notes-cli/Cargo.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, edit(&text)).unwrap();
    load(
        &merged(),
        tmp,
        &[("core", "notes-core", "core"), ("cli", "notes-cli", "cli")],
    )
}

fn as_is(s: &str) -> String {
    s.to_owned()
}

fn without_dependency(s: &str) -> String {
    let out: String = s
        .lines()
        .filter(|l| !l.starts_with("notes-core"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_ne!(out, s, "the dependency line is gone");
    out
}

fn id(s: &str) -> NodeId {
    NodeId::new(s)
}

/// The edges of a relation leaving `from`, with their extras.
fn out_edges<'g>(g: &'g Graph, from: &str, relation: &str) -> Vec<(&'g Edge, Value)> {
    let s = g.index_of(&id(from)).unwrap();
    g.graph()
        .edges(s)
        .filter(|e| e.weight().relation.as_str() == relation)
        .map(|e| {
            let extra = g
                .edge_extra(e.id())
                .map_or(Value::Null, |x| Value::Object(x.clone()));
            (e.weight(), extra)
        })
        .collect()
}

fn import_to<'g>(g: &'g Graph, from: &str, to: &str) -> (&'g Edge, Value) {
    out_edges(g, from, Relation::IMPORTS_FROM)
        .into_iter()
        .find(|(e, _)| e.target.as_str() == to)
        .unwrap_or_else(|| panic!("no import {from} -> {to}"))
}

/// Every edge whose two ends are in different repositories.
fn between_repositories(g: &Graph) -> Vec<&Edge> {
    g.edges()
        .filter(|e| {
            matches!(
                (g.repo_of(&e.source), g.repo_of(&e.target)),
                (Some(a), Some(b)) if a != b
            )
        })
        .collect()
}

const IMPORTS: [(&str, &str); 3] = [
    ("store", "core::src_store_store"),
    ("memorystore", "core::src_store_memorystore"),
    ("create_note", "core::src_lib_create_note"),
];

#[test]
fn the_three_imports_of_main_point_at_core_through_the_declared_dependency() {
    let mut s = notes(as_is);
    let before = s.graph.node_count();
    let r = s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(
        r,
        ImportResolution {
            edges: 3,
            stubs_removed: 3
        }
    );
    assert_eq!(s.graph.node_count(), before - 3);
    for (stub, target) in IMPORTS {
        assert!(s.graph.node(&id(stub)).is_none(), "{stub} is gone");
        let (e, extra) = import_to(&s.graph, "cli::src_main", target);
        assert_eq!(e.confidence, Confidence::Inferred, "{target}");
        assert_eq!(e.score, Some(0.8), "{target}");
        let context = e.context.as_deref().unwrap();
        assert!(context.starts_with("cairn:"), "{context}");
        assert!(context.contains("in core"), "{context}");
        assert_eq!(extra[RESOLVED_FROM], stub);
        assert_eq!(extra["_origin"], "cairn");
        // graphify's record of the `use` path stays.
        assert!(extra["_rust_use_module_path"].is_object());
        let i = s
            .graph
            .graph()
            .edge_references()
            .find(|x| {
                x.weight().source.as_str() == "cli::src_main" && x.weight().target == e.target
            })
            .unwrap()
            .id();
        assert!(s.graph.is_cairn_edge(i));
    }
    // The stubs no import of another member names stay.
    assert!(s.graph.node(&id("super")).is_some());
    assert!(s.graph.node(&id("btreemap")).is_some());
    // The index and the petgraph still agree.
    for e in s.graph.graph().edge_references() {
        assert_eq!(s.graph.graph()[e.source()].id, e.weight().source);
        assert_eq!(s.graph.graph()[e.target()].id, e.weight().target);
    }
}

#[test]
fn the_package_of_cli_depends_on_the_package_of_core() {
    let mut s = notes(as_is);
    s.graph.resolve_crate_imports(&s.roots);
    let deps: Vec<&Edge> = s
        .graph
        .edges()
        .filter(|e| e.relation.as_str() == Relation::CRATE_DEPENDS_ON)
        .collect();
    assert_eq!(deps.len(), 1, "{deps:#?}");
    let e = deps[0];
    assert_eq!(e.source.as_str(), "cli::pkg_notes_cli");
    assert_eq!(e.target.as_str(), "core::pkg_notes_core");
    assert_eq!(e.confidence, Confidence::Inferred);
    assert_eq!(e.score, Some(0.8));
    assert!(e.context.as_deref().unwrap().starts_with("cairn:"));
    assert_eq!(e.file.as_deref(), Some("cli/Cargo.toml"));
    let i = s
        .graph
        .graph()
        .edge_references()
        .find(|x| x.weight().relation.as_str() == Relation::CRATE_DEPENDS_ON)
        .unwrap()
        .id();
    assert!(s.graph.is_cairn_edge(i));

    // A second run changes nothing.
    let edges = s.graph.edge_count();
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
    assert_eq!(s.graph.edge_count(), edges);
}

#[test]
fn without_the_declared_dependency_the_imports_resolve_at_half() {
    let mut s = notes(without_dependency);
    let r = s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(r.edges, 3);
    for (stub, target) in IMPORTS {
        let (e, extra) = import_to(&s.graph, "cli::src_main", target);
        assert_eq!(e.confidence, Confidence::Inferred);
        assert_eq!(e.score, Some(0.5), "{target}");
        assert!(e.context.as_deref().unwrap().starts_with("cairn:"));
        assert_eq!(extra[RESOLVED_FROM], stub);
    }
    assert!(
        !s.graph
            .edges()
            .any(|e| e.relation.as_str() == Relation::CRATE_DEPENDS_ON),
        "no package edge without the declaration"
    );
}

#[test]
fn a_dependency_of_the_tests_alone_links_no_package() {
    let mut s = notes(|t| t.replace("[dependencies]", "[dev-dependencies]"));
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 3);
    // The import is declared (a test may use it) ...
    for (_, target) in IMPORTS {
        assert_eq!(
            import_to(&s.graph, "cli::src_main", target).0.score,
            Some(0.8)
        );
    }
    // ... but the package does not depend on `core`.
    assert!(
        !s.graph
            .edges()
            .any(|e| e.relation.as_str() == Relation::CRATE_DEPENDS_ON)
    );
}

#[test]
fn a_renamed_dependency_resolves_through_its_package_name() {
    let tmp = tempfile::tempdir().unwrap();
    copy_repos(tmp.path());
    let manifest = tmp.path().join("notes-cli/Cargo.toml");
    let text = fs::read_to_string(&manifest)
        .unwrap()
        .replace("notes-core = {", "ncore = { package = \"notes-core\",");
    fs::write(&manifest, text).unwrap();
    let mut doc = merged();
    for l in doc["links"].as_array_mut().unwrap() {
        let path = &mut l["_rust_use_module_path"];
        if path["root"] == "notes_core" {
            path["root"] = "ncore".into();
            path["segments"][0] = "ncore".into();
        }
    }
    let mut s = load(
        &doc,
        tmp,
        &[("core", "notes-core", "core"), ("cli", "notes-cli", "cli")],
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 3);
    for (_, target) in IMPORTS {
        assert_eq!(
            import_to(&s.graph, "cli::src_main", target).0.score,
            Some(0.8)
        );
    }
    assert_eq!(
        s.graph
            .edges()
            .filter(|e| e.relation.as_str() == Relation::CRATE_DEPENDS_ON)
            .count(),
        1
    );
}

#[test]
fn a_rename_wins_over_a_package_of_the_same_name_in_the_importers_repository() {
    // `cli` has a package `utils` of its own, and its manifest names
    // `notes-core` `utils`: `use utils::create_note` means `core`.
    let tmp = tempfile::tempdir().unwrap();
    copy_repos(tmp.path());
    let manifest = tmp.path().join("notes-cli/Cargo.toml");
    let text = fs::read_to_string(&manifest)
        .unwrap()
        .replace("notes-core = {", "utils = { package = \"notes-core\",");
    fs::write(&manifest, text).unwrap();
    let mut doc = merged();
    for l in doc["links"].as_array_mut().unwrap() {
        let path = &mut l["_rust_use_module_path"];
        if path["root"] == "notes_core" {
            path["root"] = "utils".into();
            path["segments"][0] = "utils".into();
        }
    }
    doc["nodes"].as_array_mut().unwrap().push(json!({
        "_origin": "ast", "ecosystem": "cargo", "file_type": "code",
        "id": "cli::pkg_utils", "label": "utils", "local_id": "pkg_utils",
        "norm_label": "utils", "repo": "cli", "source_file": "utils/Cargo.toml",
        "source_location": "L1", "type": "package", "version": "0.1.0"
    }));
    let mut s = load(
        &doc,
        tmp,
        &[("core", "notes-core", "core"), ("cli", "notes-cli", "cli")],
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 3);
    for (stub, target) in IMPORTS {
        let (e, extra) = import_to(&s.graph, "cli::src_main", target);
        assert_eq!(e.confidence, Confidence::Inferred);
        assert_eq!(e.score, Some(0.8));
        assert_eq!(extra[RESOLVED_FROM], stub);
    }
}

#[test]
fn a_dependency_renamed_to_another_package_does_not_cross() {
    // `notes_core` in the code names a package that is not a member.
    let mut s = notes(|t| {
        t.replace(
            "notes-core = {",
            "notes_core = { package = \"elsewhere\", version = \"1\" }\nold = {",
        )
    });
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
    for (stub, _) in IMPORTS {
        assert!(s.graph.node(&id(stub)).is_some());
    }
}

/// A third member `copy`, a copy of `core` (same package name), with an
/// import of its own crate name from its `lib.rs`.
fn with_a_copy_of_core() -> System {
    let mut doc = merged();
    let mut nodes = Vec::new();
    for n in doc["nodes"].as_array().unwrap() {
        if n["repo"] == "core" {
            let mut c = n.clone();
            c["id"] = format!("copy::{}", n["local_id"].as_str().unwrap()).into();
            c["repo"] = "copy".into();
            nodes.push(c);
        }
    }
    let mut links = Vec::new();
    for l in doc["links"].as_array().unwrap() {
        let (src, tgt) = (l["source"].as_str().unwrap(), l["target"].as_str().unwrap());
        if src.starts_with("core::") && tgt.starts_with("core::") {
            let mut c = l.clone();
            c["source"] = src.replacen("core::", "copy::", 1).into();
            c["target"] = tgt.replacen("core::", "copy::", 1).into();
            links.push(c);
        }
    }
    // `use notes_core::store::MemoryStore;` inside `copy`, and the same stub
    // used by `core`.
    for from in ["copy::src_lib", "core::src_lib"] {
        links.push(json!({
            "source": from, "target": "memorystore", "relation": "imports_from",
            "confidence": "EXTRACTED", "confidence_score": 1.0, "context": "import",
            "source_file": "src/lib.rs", "source_location": "L25",
            "_rust_use_module_path": {"absolute": false, "root": "notes_core",
                "segments": ["notes_core", "store", "MemoryStore"],
                "written": "notes_core::store::MemoryStore"}
        }));
    }
    doc["nodes"].as_array_mut().unwrap().extend(nodes);
    doc["links"].as_array_mut().unwrap().extend(links);
    let tmp = tempfile::tempdir().unwrap();
    copy_repos(tmp.path());
    let copy = tmp.path().join("notes-copy");
    fs::create_dir_all(copy.join("src")).unwrap();
    for f in [
        "Cargo.toml",
        "src/lib.rs",
        "src/store.rs",
        "src/validate.rs",
    ] {
        fs::copy(tmp.path().join("notes-core").join(f), copy.join(f)).unwrap();
    }
    load(
        &doc,
        tmp,
        &[
            ("core", "notes-core", "core"),
            ("copy", "notes-copy", "core"),
            ("cli", "notes-cli", "cli"),
        ],
    )
}

#[test]
fn two_members_with_one_package_name_leave_the_third_on_its_stubs() {
    let mut s = with_a_copy_of_core();
    let r = s.graph.resolve_crate_imports(&s.roots);
    // Only the two imports inside `core` and `copy` move.
    assert_eq!(
        r,
        ImportResolution {
            edges: 2,
            stubs_removed: 0
        }
    );
    for (stub, _) in IMPORTS {
        assert!(s.graph.node(&id(stub)).is_some(), "{stub} stays");
        assert!(
            out_edges(&s.graph, "cli::src_main", Relation::IMPORTS_FROM)
                .iter()
                .any(|(e, _)| e.target.as_str() == stub),
            "cli's import of {stub} stays on the stub"
        );
    }
    // Inside each copy the import resolves there, as when it is served alone.
    for repo in ["core", "copy"] {
        let (e, extra) = import_to(
            &s.graph,
            &format!("{repo}::src_lib"),
            &format!("{repo}::src_store_memorystore"),
        );
        assert_eq!(e.confidence, Confidence::Extracted, "{repo}");
        assert_eq!(extra[RESOLVED_FROM], "memorystore");
        assert_ne!(extra["_origin"], "cairn");
    }
    assert!(
        !s.graph
            .edges()
            .any(|e| e.relation.as_str() == Relation::CRATE_DEPENDS_ON),
        "an ambiguous dependency links no package"
    );
    assert!(between_repositories(&s.graph).is_empty());
}

#[test]
fn a_stub_another_repository_uses_for_another_path_keeps_that_edge() {
    let mut doc = merged();
    // `core` imports an unrelated `Store` from a crate of its own.
    doc["links"].as_array_mut().unwrap().push(json!({
        "source": "core::src_store", "target": "store", "relation": "imports_from",
        "confidence": "EXTRACTED", "confidence_score": 1.0, "context": "import",
        "source_file": "src/store.rs", "source_location": "L2",
        "_rust_use_module_path": {"absolute": false, "root": "kv",
            "segments": ["kv", "Store"], "written": "kv::Store"}
    }));
    let tmp = tempfile::tempdir().unwrap();
    copy_repos(tmp.path());
    let mut s = load(
        &doc,
        tmp,
        &[("core", "notes-core", "core"), ("cli", "notes-cli", "cli")],
    );
    let r = s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(
        r,
        ImportResolution {
            edges: 3,
            stubs_removed: 2
        }
    );
    let kept = out_edges(&s.graph, "core::src_store", Relation::IMPORTS_FROM);
    let (e, _) = kept
        .iter()
        .find(|(e, _)| e.target.as_str() == "store")
        .expect("core's import keeps the stub");
    assert_eq!(e.confidence, Confidence::Extracted);
    assert_eq!(
        import_to(&s.graph, "cli::src_main", "core::src_store_store")
            .0
            .score,
        Some(0.8)
    );
}

#[test]
fn no_edge_between_repositories_is_extracted() {
    for mut s in [
        notes(as_is),
        notes(without_dependency),
        with_a_copy_of_core(),
    ] {
        s.graph.resolve_crate_imports(&s.roots);
        let between = between_repositories(&s.graph);
        for e in &between {
            assert_ne!(e.confidence, Confidence::Extracted, "{e:?}");
            assert!(e.context.as_deref().unwrap().starts_with("cairn:"), "{e:?}");
        }
    }
    let mut s = notes(as_is);
    s.graph.resolve_crate_imports(&s.roots);
    // Three imports and the package edge.
    assert_eq!(between_repositories(&s.graph).len(), 4);
}

#[test]
fn an_import_whose_path_does_not_resolve_in_the_other_member_stays() {
    let mut doc = merged();
    for l in doc["links"].as_array_mut().unwrap() {
        if l["target"] == "memorystore" {
            l["_rust_use_module_path"]["segments"] =
                json!(["notes_core", "nowhere", "MemoryStore"]);
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    copy_repos(tmp.path());
    let mut s = load(
        &doc,
        tmp,
        &[("core", "notes-core", "core"), ("cli", "notes-cli", "cli")],
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 2);
    assert!(s.graph.node(&id("memorystore")).is_some());
}

#[cfg(unix)]
#[test]
fn a_manifest_that_links_out_of_its_repository_is_not_read() {
    let tmp = tempfile::tempdir().unwrap();
    copy_repos(tmp.path());
    let manifest = tmp.path().join("notes-cli/Cargo.toml");
    let outside = tmp.path().join("outside.toml");
    fs::rename(&manifest, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &manifest).unwrap();
    let mut s = load(
        &merged(),
        tmp,
        &[("core", "notes-core", "core"), ("cli", "notes-cli", "cli")],
    );
    s.graph.resolve_crate_imports(&s.roots);
    // Read as no declaration: path match alone, no package edge.
    for (_, target) in IMPORTS {
        assert_eq!(
            import_to(&s.graph, "cli::src_main", target).0.score,
            Some(0.5)
        );
    }
    assert!(
        !s.graph
            .edges()
            .any(|e| e.relation.as_str() == Relation::CRATE_DEPENDS_ON)
    );
}

/// `super` is a stub both members import (`use super::*` in each test
/// module): an undirected walk must not join `cli` to `core` through it.
#[test]
fn an_undirected_trace_between_repositories_skips_external_nodes() {
    let mut s = notes(as_is);
    let (from, to) = (id("cli::src_main"), id("core::src_validate"));
    // Before any import is resolved the only way is through a stub.
    let t = trace(&s.graph, &from, &to, false).unwrap();
    assert!(t.nodes.is_empty(), "{:?}", t.nodes);

    s.graph.resolve_crate_imports(&s.roots);
    for (a, b) in [
        ("cli::src_main", "core::src_validate"),
        ("cli::src_main_main", "core::src_lib_note"),
        (
            "core::src_validate_check_title",
            "cli::src_validate_check_args",
        ),
    ] {
        let t = trace(&s.graph, &id(a), &id(b), false).unwrap();
        assert!(!t.nodes.is_empty(), "{a} -> {b}");
        assert!(
            t.nodes.iter().all(|n| n.kind != NodeKind::External),
            "{a} -> {b}: {:?}",
            t.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>()
        );
    }
    // A stub is still an end.
    let t = trace(&s.graph, &id("cli::src_main"), &id("super"), false).unwrap();
    assert_eq!(t.nodes.len(), 2);
}

/// With one repository a walk may still pass through a stub, as before.
#[test]
fn a_trace_in_one_repository_passes_through_a_stub() {
    let doc = json!({"graph": {"schema_version": 1}, "nodes": [
        {"id": "a", "label": "a.rs", "source_file": "src/a.rs"},
        {"id": "b", "label": "b.rs", "source_file": "src/b.rs"},
        {"id": "fmt", "label": "fmt", "external": true, "source_file": ""}
    ], "links": [
        {"source": "a", "target": "fmt", "relation": "imports_from", "confidence": "EXTRACTED"},
        {"source": "b", "target": "fmt", "relation": "imports_from", "confidence": "EXTRACTED"}
    ]});
    let g = cairn_graph::load::parse_graph(&serde_json::to_vec(&doc).unwrap()).unwrap();
    let t = trace(&g, &id("a"), &id("b"), false).unwrap();
    let ids: Vec<&str> = t.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["a", "fmt", "b"]);
}
