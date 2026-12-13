//! Python and TypeScript imports between the repositories of a system, which
//! graphify leaves on a stub (`inventory_stock`) or a reference node
//! (`ref_shapes_lib`), resolved by `Graph::resolve_crate_imports`:
//! `fixtures/graphs/system-inventory` (`app` imports `core`) and
//! `fixtures/graphs/system-shapes` (`app` imports `lib`).

use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::{Confidence, Edge, NodeId, Relation};
use cairn_graph::load::{
    Graph, ImportResolution, RESOLVED_FROM, SourceRoots, SystemMember, load_graph,
    load_system_graph,
};
use petgraph::visit::EdgeRef;
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn id(s: &str) -> NodeId {
    NodeId::new(s)
}

struct System {
    graph: Graph,
    roots: SourceRoots,
    _tmp: tempfile::TempDir,
}

/// The system `name` with `edit` applied to its merged document and a copy of
/// each member's checkout (`(short name, directory, graph output)`), after
/// `files` are written over the copies (`(path under the copy root, text)`).
fn load(
    name: &str,
    members: &[(&str, &str, &str)],
    files: &[(&str, &str)],
    edit: impl FnOnce(&mut Value),
) -> System {
    let graphs = fixtures().join("graphs").join(name).join("0.9.128");
    let tmp = tempfile::tempdir().unwrap();
    for (_, dir, _) in members {
        let from = fixtures().join("repos").join(name).join(dir);
        if from.is_dir() {
            copy_tree(&from, &tmp.path().join(dir));
        }
    }
    for (path, text) in files {
        let p = tmp.path().join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let mut doc: Value =
        serde_json::from_slice(&fs::read(graphs.join("merged-graph.json")).unwrap()).unwrap();
    edit(&mut doc);
    let merged = tmp.path().join("merged-graph.json");
    fs::write(&merged, serde_json::to_vec(&doc).unwrap()).unwrap();
    let list: Vec<SystemMember> = members
        .iter()
        .map(|(short, _, out)| SystemMember {
            name: (*short).into(),
            out_dir: graphs.join(out),
        })
        .collect();
    let graph = load_system_graph(&merged, &list).unwrap();
    let roots = SourceRoots::system(members.iter().map(|(s, d, _)| (*s, tmp.path().join(d))));
    System {
        graph,
        roots,
        _tmp: tmp,
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dst = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &dst);
        } else {
            fs::copy(e.path(), dst).unwrap();
        }
    }
}

fn inventory(files: &[(&str, &str)], edit: impl FnOnce(&mut Value)) -> System {
    load(
        "system-inventory",
        &[
            ("core", "inventory-core", "core"),
            ("app", "inventory-app", "app"),
        ],
        files,
        edit,
    )
}

fn shapes(files: &[(&str, &str)], edit: impl FnOnce(&mut Value)) -> System {
    load(
        "system-shapes",
        &[("lib", "shapes-lib", "lib"), ("app", "shapes-app", "app")],
        files,
        edit,
    )
}

fn imports<'g>(g: &'g Graph, from: &str) -> Vec<(&'g Edge, Value)> {
    let s = g.index_of(&id(from)).unwrap();
    g.graph()
        .edges(s)
        .filter(|e| e.weight().relation.as_str() == Relation::IMPORTS_FROM)
        .map(|e| {
            let extra = g
                .edge_extra(e.id())
                .map_or(Value::Null, |x| Value::Object(x.clone()));
            (e.weight(), extra)
        })
        .collect()
}

fn import_to<'g>(g: &'g Graph, from: &str, to: &str) -> Option<(&'g Edge, Value)> {
    imports(g, from)
        .into_iter()
        .find(|(e, _)| e.target.as_str() == to)
}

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

const APP: &str = "app::warehouse_app_report";
const STOCK: &str = "core::inventory_stock";

#[test]
fn a_python_import_moves_to_the_module_through_a_declared_dependency() {
    let mut s = inventory(&[], |_| {});
    assert!(s.graph.node(&id("inventory_stock")).is_some());
    let r = s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(
        r,
        ImportResolution {
            edges: 1,
            stubs_removed: 1
        }
    );
    assert!(s.graph.node(&id("inventory_stock")).is_none());
    let (e, extra) = import_to(&s.graph, APP, STOCK).expect("moved");
    assert_eq!(e.confidence, Confidence::Inferred);
    assert_eq!(e.score, Some(0.8));
    let context = e.context.as_deref().unwrap();
    assert!(
        context.starts_with("cairn: import resolved in core"),
        "{context}"
    );
    assert_eq!(extra[RESOLVED_FROM], "inventory_stock");
    assert_eq!(extra["_origin"], "cairn");
    // The import of the standard library keeps its stub and its confidence.
    let (d, _) = import_to(&s.graph, STOCK, "dataclasses").unwrap();
    assert_eq!(d.confidence, Confidence::Extracted);
    // Nothing between repositories is stated as extracted, and a second run
    // changes nothing.
    assert_eq!(between_repositories(&s.graph).len(), 1);
    assert!(
        between_repositories(&s.graph)
            .iter()
            .all(|e| e.confidence != Confidence::Extracted)
    );
    let edges = s.graph.edge_count();
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
    assert_eq!(s.graph.edge_count(), edges);
}

#[test]
fn without_the_declaration_a_python_import_resolves_at_half() {
    let none = "[project]\nname = \"inventory-app\"\nversion = \"0.1.0\"\n";
    let mut s = inventory(&[("inventory-app/pyproject.toml", none)], |_| {});
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
    let (e, extra) = import_to(&s.graph, APP, STOCK).unwrap();
    assert_eq!(e.confidence, Confidence::Inferred);
    assert_eq!(e.score, Some(0.5));
    assert!(
        e.context
            .as_deref()
            .unwrap()
            .contains("no declared dependency")
    );
    assert_eq!(extra["_origin"], "cairn");
}

#[test]
fn a_python_dependency_written_another_way_still_counts() {
    // PEP 503 names compare alike, and extras and markers are ignored.
    let text = "[project]\nname = \"inventory-app\"\n\
        [project.optional-dependencies]\nx = [\"Inventory_Core[fast]>=0.1; python_version > '3.9'\"]\n";
    let mut s = inventory(&[("inventory-app/pyproject.toml", text)], |_| {});
    s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(import_to(&s.graph, APP, STOCK).unwrap().0.score, Some(0.8));
    let poetry = "[tool.poetry]\nname = \"inventory-app\"\n\
        [tool.poetry.dependencies]\npython = \"^3.10\"\ninventory-core = { path = \"../inventory-core\" }\n";
    let mut s = inventory(&[("inventory-app/pyproject.toml", poetry)], |_| {});
    s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(import_to(&s.graph, APP, STOCK).unwrap().0.score, Some(0.8));
}

/// A third member, `copy`, with a module of the same `local_id` as `core`'s.
fn with_a_second_stock(doc: &mut Value) {
    doc["nodes"].as_array_mut().unwrap().push(json!({
        "file_type": "code", "id": "copy::inventory_stock", "label": "stock.py",
        "local_id": "inventory_stock", "norm_label": "stock.py", "repo": "copy",
        "source_file": "inventory/stock.py", "source_location": "L1"
    }));
}

#[test]
fn two_python_members_that_could_answer_leave_the_import_alone() {
    let mut s = inventory(&[], with_a_second_stock);
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
    assert!(import_to(&s.graph, APP, "inventory_stock").is_some());
    assert!(between_repositories(&s.graph).is_empty());
}

#[test]
fn a_python_module_of_the_importers_own_repository_is_not_moved_to_another() {
    // `app` has a module of that id too: graphify would have linked it.
    let mut s = inventory(&[], |doc| {
        doc["nodes"].as_array_mut().unwrap().push(json!({
            "file_type": "code", "id": "app::inventory_stock", "label": "stock.py",
            "local_id": "inventory_stock", "norm_label": "stock.py", "repo": "app",
            "source_file": "inventory/stock.py", "source_location": "L1"
        }));
    });
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
}

#[test]
fn a_python_stub_that_names_no_module_stays() {
    let mut s = inventory(&[], |doc| {
        for n in doc["nodes"].as_array_mut().unwrap() {
            if n["id"] == "core::inventory_stock" {
                n["local_id"] = "inventory_other".into();
            }
        }
    });
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
}

/// Points `app`'s import at the stub `to`, with `relation`, after adding the
/// stub.
fn import_of(to: &'static str, relation: &'static str) -> impl FnOnce(&mut Value) {
    move |doc| {
        doc["nodes"].as_array_mut().unwrap().push(json!({
            "external": true, "file_type": "concept", "id": to, "label": to,
            "norm_label": to, "source_file": "", "type": "external"
        }));
        for e in doc["links"].as_array_mut().unwrap() {
            if e["target"] == "inventory_stock" {
                e["target"] = to.into();
                e["relation"] = relation.into();
            }
        }
    }
}

#[test]
fn a_plain_python_import_moves_too() {
    // `import inventory.stock` is graphify's `imports`, to the same stub.
    let mut s = inventory(&[], |doc| {
        for e in doc["links"].as_array_mut().unwrap() {
            if e["target"] == "inventory_stock" {
                e["relation"] = "imports".into();
            }
        }
    });
    let r = s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(r.edges, 1);
    assert_eq!(r.stubs_removed, 1);
    let to: Vec<_> = s
        .graph
        .edges()
        .filter(|e| e.source.as_str() == APP && e.relation.as_str() == "imports")
        .collect();
    assert_eq!(to.len(), 1);
    assert_eq!(to[0].target.as_str(), STOCK);
    assert_eq!(to[0].score, Some(0.8));
}

#[test]
fn an_import_of_a_package_moves_to_its_init_file() {
    // `from inventory import Stock` points at the stub `inventory`.
    let mut s = inventory(&[], import_of("inventory", "imports_from"));
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution {
            edges: 1,
            stubs_removed: 1
        }
    );
    let (e, extra) = import_to(&s.graph, APP, "core::inventory_init").expect("moved");
    assert_eq!(e.score, Some(0.8));
    assert_eq!(extra[RESOLVED_FROM], "inventory");
}

#[test]
fn a_module_under_src_is_found_by_its_import_name() {
    let mut s = inventory(&[], |doc| {
        for n in doc["nodes"].as_array_mut().unwrap() {
            if n["source_file"] == "inventory/stock.py" && n["repo"] == "core" {
                n["source_file"] = "src/inventory/stock.py".into();
            }
            if n["id"] == "core::inventory_stock" {
                n["local_id"] = "src_inventory_stock".into();
            }
        }
    });
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
    assert_eq!(import_to(&s.graph, APP, STOCK).unwrap().0.score, Some(0.8));
}

#[test]
fn a_distribution_the_importer_declares_under_the_import_name_keeps_the_import() {
    // `inventory` from PyPI could be what `inventory.stock` names.
    let text = "[project]\nname = \"inventory-app\"\n\
        dependencies = [\"inventory-core\", \"Inventory>=2\"]\n";
    let mut s = inventory(&[("inventory-app/pyproject.toml", text)], |_| {});
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
    assert!(import_to(&s.graph, APP, "inventory_stock").is_some());
}

#[test]
fn a_pyproject_of_tool_settings_only_does_not_hide_the_project() {
    let ruff = "[tool.ruff]\nline-length = 100\n";
    let mut s = inventory(
        &[("inventory-app/warehouse_app/pyproject.toml", ruff)],
        |_| {},
    );
    s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(import_to(&s.graph, APP, STOCK).unwrap().0.score, Some(0.8));
}

/// A file node of `core` at `file` with `local_id`.
fn core_file(doc: &mut Value, local: &str, file: &str) {
    let label = file.rsplit('/').next().unwrap();
    doc["nodes"].as_array_mut().unwrap().push(json!({
        "file_type": "code", "id": format!("core::{local}"), "label": label,
        "local_id": local, "norm_label": label, "repo": "core",
        "source_file": file, "source_location": "L1"
    }));
}

#[test]
fn an_import_of_the_standard_library_stays_on_its_stub() {
    // `core` has a package `email`; `from email import x` is the standard
    // library's, declared dependency or not.
    let mut s = inventory(&[], |doc| {
        core_file(doc, "email_init", "email/__init__.py");
        import_of("email", "imports_from")(doc);
    });
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
    // A name under a standard module (`os_tools`, which may be `os.tools`)
    // moves through the declared dependency only.
    let mut s = inventory(&[], |doc| {
        core_file(doc, "os_tools", "os_tools.py");
        import_of("os_tools", "imports_from")(doc);
    });
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
    assert_eq!(
        import_to(&s.graph, APP, "core::os_tools").unwrap().0.score,
        Some(0.8)
    );
    let none = "[project]\nname = \"inventory-app\"\n";
    let mut s = inventory(&[("inventory-app/pyproject.toml", none)], |doc| {
        core_file(doc, "os_tools", "os_tools.py");
        import_of("os_tools", "imports_from")(doc);
    });
    assert_eq!(
        s.graph.resolve_crate_imports(&s.roots),
        ImportResolution::default()
    );
}

#[test]
fn a_member_with_no_project_name_is_not_shadowed_by_its_own_declaration() {
    // `core` has no `[project] name`; `app` declares `inventory`, which may
    // be `core`: the import moves, at 0.5 as nothing names `core`.
    let app = "[project]\nname = \"inventory-app\"\ndependencies = [\"inventory\"]\n";
    let mut s = inventory(
        &[
            ("inventory-app/pyproject.toml", app),
            ("inventory-core/pyproject.toml", "[tool.ruff]\n"),
        ],
        |_| {},
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
    assert_eq!(import_to(&s.graph, APP, STOCK).unwrap().0.score, Some(0.5));
}

#[test]
fn poetrys_python_key_is_no_distribution() {
    // `python = "^3.10"` must not shadow an import of a package `python`.
    let poetry = "[tool.poetry]\nname = \"inventory-app\"\n\
        [tool.poetry.dependencies]\npython = \"^3.10\"\ninventory-core = \"*\"\n";
    let mut s = inventory(&[("inventory-app/pyproject.toml", poetry)], |doc| {
        core_file(doc, "python_tools", "python/tools.py");
        import_of("python_tools", "imports_from")(doc);
    });
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
    assert_eq!(
        import_to(&s.graph, APP, "core::python_tools")
            .unwrap()
            .0
            .score,
        Some(0.8)
    );
}

#[test]
fn one_repository_is_untouched() {
    let dir = fixtures().join("graphs/py-inventory/0.9.128");
    let mut g = load_graph(&dir).unwrap();
    let (nodes, edges) = (g.node_count(), g.edge_count());
    let r = g.resolve_crate_imports(&SourceRoots::single(fixtures().join("repos/py-inventory")));
    assert_eq!(r, ImportResolution::default());
    assert_eq!((g.node_count(), g.edge_count()), (nodes, edges));
}

const MAIN: &str = "app::src_main";
const INDEX: &str = "lib::src_index";

#[test]
fn a_typescript_import_gains_an_edge_to_the_entry_file() {
    let mut s = shapes(&[], |_| {});
    let before = s.graph.edge_count();
    let r = s.graph.resolve_crate_imports(&s.roots);
    assert_eq!(r.edges, 1);
    assert_eq!(r.stubs_removed, 0);
    assert_eq!(s.graph.edge_count(), before + 1);
    let (e, extra) = import_to(&s.graph, MAIN, INDEX).expect("added");
    assert_eq!(e.confidence, Confidence::Inferred);
    assert_eq!(e.score, Some(0.8));
    assert!(
        e.context
            .as_deref()
            .unwrap()
            .starts_with("cairn: import resolved in lib")
    );
    assert_eq!(e.file.as_deref(), Some("app/src/main.ts"));
    assert_eq!(extra["_origin"], "cairn");
    // graphify's own edge to the reference node stays.
    let (kept, _) = import_to(&s.graph, MAIN, "app::ref_shapes_lib").unwrap();
    assert_eq!(kept.confidence, Confidence::Extracted);
    // graphify's cross_repo call is as it was.
    let call = s
        .graph
        .edges()
        .find(|e| {
            e.relation.as_str() == Relation::CALLS && e.context.as_deref() == Some("cross_repo")
        })
        .expect("graphify's call");
    assert_eq!(call.confidence, Confidence::Inferred);
    assert_eq!(call.score, Some(0.85));
    // Between repositories only Inferred edges, and a second run adds none.
    assert!(
        between_repositories(&s.graph)
            .iter()
            .all(|e| e.confidence != Confidence::Extracted)
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 0);
    assert_eq!(s.graph.edge_count(), before + 1);
}

#[test]
fn the_main_field_names_the_entry_file() {
    let lib =
        fs::read_to_string(fixtures().join("repos/system-shapes/shapes-lib/package.json")).unwrap();
    // `main` without an extension finds the one file it names.
    let mut s = shapes(
        &[(
            "shapes-lib/package.json",
            &lib.replace("src/index.ts", "./src/circle"),
        )],
        |_| {},
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
    assert!(import_to(&s.graph, MAIN, "lib::src_circle").is_some());
    // A `main` that is built output the graph does not hold (`dist/`), or
    // the package's directory, falls back to `src/index.ts`; a directory
    // names its `index` file.
    for main in [
        "dist/index.js",
        ".",
        "./",
        "src",
        "lib/../src/index.ts",
        "src/index.js",
    ] {
        let mut s = shapes(
            &[(
                "shapes-lib/package.json",
                &lib.replace("src/index.ts", main),
            )],
            |_| {},
        );
        assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1, "{main}");
        assert!(import_to(&s.graph, MAIN, INDEX).is_some(), "{main}");
    }
    // With no `main`, `src/index.ts`.
    let mut s = shapes(
        &[(
            "shapes-lib/package.json",
            &lib.replace("  \"main\": \"src/index.ts\",\n", ""),
        )],
        |_| {},
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
    assert!(import_to(&s.graph, MAIN, INDEX).is_some());
    // A `main` that climbs out of the package is refused.
    let mut s = shapes(
        &[(
            "shapes-lib/package.json",
            &lib.replace("src/index.ts", "../src/index.ts"),
        )],
        |_| {},
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 0);
}

#[test]
fn a_typescript_import_the_importer_does_not_declare_gains_nothing() {
    let app = "{ \"name\": \"shapes-app\", \"version\": \"0.1.0\" }";
    let mut s = shapes(&[("shapes-app/package.json", app)], |_| {});
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 0);
    assert!(import_to(&s.graph, MAIN, INDEX).is_none());
}

#[test]
fn a_typescript_import_of_a_subpath_only_gains_nothing() {
    // graphify points `"shapes-lib/circle"` at `ref_shapes_lib` too; the entry
    // file is not what it imports.
    let main = fs::read_to_string(fixtures().join("repos/system-shapes/shapes-app/src/main.ts"))
        .unwrap()
        .replace("\"shapes-lib\"", "'shapes-lib/circle'");
    let mut s = shapes(&[("shapes-app/src/main.ts", &main)], |_| {});
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 0);
    assert!(import_to(&s.graph, MAIN, INDEX).is_none());
    // Single quotes name the package as well as double ones.
    let main = main.replace("'shapes-lib/circle'", "'shapes-lib'");
    let mut s = shapes(&[("shapes-app/src/main.ts", &main)], |_| {});
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 1);
}

#[test]
fn two_typescript_members_that_could_answer_leave_the_import_alone() {
    let copy = "{ \"name\": \"shapes-lib\", \"main\": \"src/index.ts\" }";
    let mut s = load(
        "system-shapes",
        &[
            ("lib", "shapes-lib", "lib"),
            ("copy", "shapes-copy", "lib"),
            ("app", "shapes-app", "app"),
        ],
        &[("shapes-copy/package.json", copy)],
        |doc| {
            doc["nodes"].as_array_mut().unwrap().extend([
                json!({"file_type": "code", "id": "copy::package", "label": "package.json",
                    "local_id": "package", "repo": "copy", "source_file": "package.json"}),
                json!({"file_type": "code", "id": "copy::src_index", "label": "index.ts",
                    "local_id": "src_index", "repo": "copy", "source_file": "src/index.ts"}),
            ]);
        },
    );
    assert_eq!(s.graph.resolve_crate_imports(&s.roots).edges, 0);
    assert!(import_to(&s.graph, MAIN, INDEX).is_none());
    assert!(import_to(&s.graph, MAIN, "copy::src_index").is_none());
}
