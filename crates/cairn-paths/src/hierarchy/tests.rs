use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;

use cairn_core::{
    Confidence, HierarchyId, HierarchyItem, HierarchyLevel, NodeCategory, NodeId, Relation,
};
use cairn_graph::load::Graph;

use super::testing::{GraphJson, rust_notes, synthetic_flat, synthetic_workspace};
use super::*;

fn id(s: &str) -> HierarchyId {
    HierarchyId::new(s)
}

fn no_packages() -> BTreeSet<String> {
    BTreeSet::new()
}

fn tree_of(g: &Graph) -> Hierarchy {
    Hierarchy::build_with_packages(g, "rust-notes", &no_packages())
}

fn labels(items: &[&HierarchyItem]) -> Vec<String> {
    items.iter().map(|i| i.label.clone()).collect()
}

/// Every code node has one item, every item hangs off the root by one path,
/// and parent and children agree.
fn assert_well_formed(tree: &Hierarchy, graph: &Graph) {
    let mut ids = HashSet::new();
    for item in tree.items() {
        assert!(ids.insert(item.id.clone()), "duplicate id {}", item.id);
        match &item.parent {
            None => assert_eq!(item.id, tree.root().id),
            Some(p) => {
                let parent = tree.get(p).expect("parent exists");
                assert_eq!(parent.children.iter().filter(|c| **c == item.id).count(), 1);
                assert!(parent.level <= item.level, "{} under {}", item.id, p);
            }
        }
        for c in &item.children {
            assert_eq!(tree.get(c).unwrap().parent.as_ref(), Some(&item.id));
        }
        let chain = tree.ancestors(&item.id);
        assert_eq!(chain.first().unwrap().id, tree.root().id);
        assert_eq!(chain.last().unwrap().id, item.id);
    }
    let mut code = 0;
    for node in graph.nodes() {
        let item = tree.item_of_node(&node.id);
        if build::is_code(node) {
            code += 1;
            let item = item.unwrap_or_else(|| panic!("{} has no item", node.id));
            assert_eq!(item.node.as_ref(), Some(&node.id));
        } else {
            assert!(item.is_none(), "{} is not code", node.id);
        }
    }
    let with_node = tree.items().filter(|i| i.node.is_some()).count();
    assert_eq!(with_node, code, "one item per code node");
    assert_eq!(tree.size(&tree.root().id) as usize, code);
}

#[test]
fn rust_notes_tree() {
    let g = rust_notes().graph();
    let tree = tree_of(&g);
    assert_well_formed(&tree, &g);

    let root = tree.root();
    assert_eq!(root.id.as_str(), ROOT_ID);
    assert_eq!(root.level, HierarchyLevel::Repo);
    assert_eq!(root.label, "rust-notes");
    assert_eq!(labels(&tree.children(&root.id)), ["src", "tests"]);

    let src = tree.get(&id("mod:src")).unwrap();
    assert_eq!(src.level, HierarchyLevel::Module);
    assert_eq!(
        labels(&tree.children(&src.id)),
        [
            "app.rs",
            "handler.rs",
            "lib.rs",
            "main.rs",
            "router.rs",
            "service.rs",
            "store.rs",
            "validate.rs"
        ]
    );

    let store = tree.get(&id("file:src/store.rs")).unwrap();
    assert_eq!(store.level, HierarchyLevel::File);
    assert_eq!(store.node, Some(NodeId::new("src_store_rs")));
    assert_eq!(labels(&tree.children(&store.id)), ["Store", "MemoryStore"]);
    // Methods hang under their type through `method` edges.
    let mem = id("sym:store_memorystore");
    assert_eq!(labels(&tree.children(&mem)), [".save()", ".load()"]);
    let save = tree
        .item_of_node(&NodeId::new("store_memorystore_save"))
        .unwrap();
    assert_eq!(save.level, HierarchyLevel::Symbol);
    assert_eq!(
        tree.ancestors(&save.id)
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        [
            "repo",
            "mod:src",
            "file:src/store.rs",
            "sym:store_memorystore",
            "sym:store_memorystore_save"
        ]
    );
    assert_eq!(tree.parent(&save.id).unwrap().id, mem);
    assert!(tree.parent(&root.id).is_none());
    assert_eq!(tree.size(&id("file:src/store.rs")), 5);
    assert_eq!(tree.size(&id("mod:tests")), 2);

    // External names have no item.
    assert!(tree.item_of_node(&NodeId::new("std_string")).is_none());
    // Unknown ids.
    assert!(tree.get(&id("nope")).is_none());
    assert!(tree.children(&id("nope")).is_empty());
    assert!(tree.ancestors(&id("nope")).is_empty());
    assert!(tree.links_at(&id("nope")).is_empty());
    assert_eq!(tree.size(&id("nope")), 0);
}

#[test]
fn links_roll_up_at_the_lowest_common_item() {
    let g = rust_notes().graph();
    let tree = tree_of(&g);

    // tests/flow.rs -> src/app.rs is one call between the two top modules.
    let at_root = tree.links_at(&tree.root().id);
    assert_eq!(at_root.len(), 1);
    assert_eq!(at_root[0].source.as_str(), "mod:tests");
    assert_eq!(at_root[0].target.as_str(), "mod:src");
    assert_eq!(at_root[0].relation.as_str(), Relation::CALLS);
    assert_eq!(at_root[0].count, 1);

    // router.rs -> handler.rs: two calls, the weakest INFERRED.
    let in_src = tree.links_at(&id("mod:src"));
    let r2h = in_src
        .iter()
        .find(|l| {
            l.source.as_str() == "file:src/router.rs" && l.target.as_str() == "file:src/handler.rs"
        })
        .unwrap();
    assert_eq!((r2h.count, r2h.confidence), (2, Confidence::Inferred));
    // service.rs <-> store.rs both ways, one row per direction.
    let s2s: Vec<_> = in_src
        .iter()
        .filter(|l| {
            [l.source.as_str(), l.target.as_str()]
                .iter()
                .all(|e| ["file:src/service.rs", "file:src/store.rs"].contains(e))
        })
        .collect();
    assert_eq!(s2s.len(), 2);
    // No link names an item that is not a child of `src`.
    let kids: HashSet<_> = tree.get(&id("mod:src")).unwrap().children.iter().collect();
    assert!(
        in_src
            .iter()
            .all(|l| kids.contains(&l.source) && kids.contains(&l.target))
    );
    // Links come sorted by source, then target, in display order, then relation.
    let order: Vec<_> = in_src
        .iter()
        .map(|l| {
            let pos = |x: &HierarchyId| tree.index_of(x).unwrap();
            (pos(&l.source), pos(&l.target), l.relation.clone())
        })
        .collect();
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted);

    // Inside store.rs: MemoryStore implements Store.
    let in_store = tree.links_at(&id("file:src/store.rs"));
    assert_eq!(in_store.len(), 1);
    assert_eq!(in_store[0].relation.as_str(), Relation::IMPLEMENTS);
    // Inside MemoryStore: save and load do not call each other.
    assert!(tree.links_at(&id("sym:store_memorystore")).is_empty());

    // Every edge between two code nodes in different items shows up exactly
    // once, unless one item holds the other.
    let total: u32 = tree
        .items()
        .flat_map(|i| tree.links_at(&i.id))
        .map(|l| l.count)
        .sum();
    let expected = g
        .edges()
        .filter(|e| {
            let (Some(a), Some(b)) = (tree.item_of_node(&e.source), tree.item_of_node(&e.target))
            else {
                return false;
            };
            let holds =
                |x: &HierarchyId, y: &HierarchyId| tree.ancestors(y).iter().any(|i| &i.id == x);
            !holds(&a.id, &b.id) && !holds(&b.id, &a.id)
        })
        .count();
    assert_eq!(total as usize, expected);
}

#[test]
fn view_has_children_links_and_each_node_once() {
    let g = rust_notes().graph();
    let tree = tree_of(&g);
    let view = tree.view(&id("file:src/service.rs"), &g).unwrap();
    assert_eq!(view.item.id.as_str(), "file:src/service.rs");
    assert_eq!(view.children.len(), 1);
    assert_eq!(view.children[0].id.as_str(), "sym:service_noteservice");
    let ids: Vec<_> = view.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["src_service_rs", "service_noteservice"]);

    let view = tree.view(&id("repo"), &g).unwrap();
    assert!(view.nodes.is_empty(), "directories have no node");
    assert_eq!(view.links, tree.links_at(&id("repo")));
    assert!(tree.view(&id("nope"), &g).is_none());
}

#[test]
fn byte_identical_and_independent_of_input_order() {
    let json = synthetic_workspace(7);
    let dump = |g: &Graph| {
        let tree = tree_of(g);
        let items: Vec<_> = tree.items().cloned().collect();
        let links: Vec<_> = tree
            .items()
            .map(|i| tree.links_at(&i.id).to_vec())
            .collect();
        serde_json::to_string(&(items, links)).unwrap()
    };
    let first = dump(&json.graph());
    assert_eq!(first, dump(&json.graph()));
    for seed in [1, 2, 3] {
        assert_eq!(first, dump(&json.shuffled(seed)), "seed {seed}");
    }
}

#[test]
fn synthetic_graphs_are_well_formed() {
    for g in [synthetic_workspace(1).graph(), synthetic_flat(1).graph()] {
        assert_well_formed(&tree_of(&g), &g);
    }
}

#[test]
fn packages_and_collapsed_directories() {
    let mut j = GraphJson::new();
    for path in [
        "crates/a/src/lib.rs",
        "crates/a/nested/src/lib.rs",
        "crates/b/src/lib.rs",
        "crates/b/src/deep/x.rs",
        "crates/loose.rs",
        "java/src/main/java/org/x/App.java",
        "java/src/main/java/org/x/Util.java",
        "build.rs",
    ] {
        j.file(path, None);
    }
    let g = j.graph();
    let packages: BTreeSet<String> = ["", "crates/a", "crates/a/nested", "crates/b"]
        .map(String::from)
        .into();
    let tree = Hierarchy::build_with_packages(&g, "ws", &packages);
    assert_well_formed(&tree, &g);
    // A manifest at the root makes the root package, labelled like the repo.
    // Packages come first and never sit under a module; `crates` keeps its
    // own file.
    assert_eq!(tree.root().children, [id(ROOT_PACKAGE_ID)]);
    let top = tree.get(&id(ROOT_PACKAGE_ID)).unwrap();
    assert_eq!(
        (top.level, top.label.as_str()),
        (HierarchyLevel::Package, "ws")
    );
    let ids = |i: &HierarchyItem| {
        i.children
            .iter()
            .map(HierarchyId::as_str)
            .map(String::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(top),
        [
            "pkg:crates/a",
            "pkg:crates/b",
            "mod:crates",
            "mod:java/src/main/java/org/x",
            "file:build.rs"
        ]
    );
    assert_eq!(
        ids(tree.get(&id("mod:crates")).unwrap()),
        ["file:crates/loose.rs"]
    );
    let a = tree.get(&id("pkg:crates/a")).unwrap();
    assert_eq!(
        (a.level, a.label.as_str()),
        (HierarchyLevel::Package, "crates/a")
    );
    assert_eq!(a.parent, Some(id(ROOT_PACKAGE_ID)));
    assert_eq!(ids(a), ["pkg:crates/a/nested", "mod:crates/a/src"]);
    // A nested package is labelled from its package.
    assert_eq!(
        tree.get(&id("pkg:crates/a/nested")).unwrap().label,
        "nested"
    );
    // A chain of directories with no files is one item.
    let java = tree.get(&id("mod:java/src/main/java/org/x")).unwrap();
    assert_eq!(java.label, "java/src/main/java/org/x");
    assert_eq!(java.children.len(), 2);
    // Directories with files do not collapse.
    assert!(tree.get(&id("mod:crates/b/src/deep")).is_some());
}

/// graphify labels a nested file with a path suffix (`load/mod.rs`,
/// `rust-notes/src/app.rs`); that node is the file item's node, and the
/// file's functions are its children, with no wrapper level between (#112).
#[test]
fn nested_files_labelled_with_a_path_suffix() {
    let mut j = GraphJson::new();
    let cases = [
        (
            "crates/cairn-graph/src/load/mod.rs",
            "load/mod.rs",
            "load_graph()",
        ),
        (
            "crates/cairn-cli/src/main.rs",
            "cairn-cli/src/main.rs",
            "main()",
        ),
        (
            "fixtures/repos/rust-notes/src/app.rs",
            "rust-notes/src/app.rs",
            "run()",
        ),
        ("src/app.rs", "app.rs", "start()"),
    ];
    let mut files = Vec::new();
    for (path, label, func) in cases {
        let file = j.file_labelled(path, label, None);
        files.push(file.clone());
        let sym = j.sym(&format!("{file}_f"), func, path, 5, None);
        j.edge(&file, &sym, "contains", "EXTRACTED");
    }
    // A symbol whose label merely ends like the path is not the file. Its id
    // sorts before the file node's and it sits on line 1 too, so it would be
    // picked if its label were taken for the file's.
    j.sym("src_app_pp_rs", "pp.rs", "src/app.rs", 1, None);
    let g = j.graph();
    let tree = tree_of(&g);
    assert_well_formed(&tree, &g);
    for ((path, label, func), file) in cases.into_iter().zip(&files) {
        let item = tree.get(&id(&format!("file:{path}"))).unwrap();
        assert_eq!(
            item.node.as_ref().map(NodeId::as_str),
            Some(file.as_str()),
            "{label}"
        );
        let kids: Vec<_> = item.children.iter().map(|c| tree.get(c).unwrap()).collect();
        assert!(
            kids.iter()
                .any(|k| k.label == func && k.level == HierarchyLevel::Symbol),
            "{path}: {:?}",
            labels(&kids)
        );
        assert!(
            kids.iter().all(|k| k.label != label),
            "{path}: wrapper level"
        );
    }
}

#[test]
fn a_lone_package_is_a_child_of_the_repo() {
    let mut j = GraphJson::new();
    j.file("crates/only/src/lib.rs", None);
    let g = j.graph();
    let packages: BTreeSet<String> = ["crates/only".to_owned()].into();
    let tree = Hierarchy::build_with_packages(&g, "ws", &packages);
    assert_eq!(tree.root().children, [id("pkg:crates/only")]);
    assert!(tree.get(&id("mod:crates")).is_none());
}

#[test]
fn containment_cycles_are_cut() {
    let mut j = GraphJson::new();
    let f = j.file("src/a.rs", None);
    let x = j.sym("x", "X", "src/a.rs", 2, None);
    let y = j.sym("y", "Y", "src/a.rs", 5, None);
    let z = j.sym("z", "Z", "src/a.rs", 9, None);
    let other = j.sym("other", "Other", "src/b.rs", 1, None);
    j.edge(&f, &x, "contains", "EXTRACTED");
    j.edge(&x, &y, "contains", "EXTRACTED");
    j.edge(&y, &x, "contains", "EXTRACTED");
    j.edge(&z, &z, "method", "EXTRACTED");
    // A container in another file does not pull a symbol out of its file.
    j.edge(&other, &z, "contains", "EXTRACTED");
    let g = j.graph();
    let tree = tree_of(&g);
    assert_well_formed(&tree, &g);
    // x is first by id, so the cycle is cut there: x under the file, y under x.
    assert_eq!(
        tree.parent(&id("sym:x")).unwrap().id.as_str(),
        "file:src/a.rs"
    );
    assert_eq!(tree.parent(&id("sym:y")).unwrap().id.as_str(), "sym:x");
    assert_eq!(
        tree.parent(&id("sym:z")).unwrap().id.as_str(),
        "file:src/a.rs"
    );
    // b.rs has no file node: the item stands for no node.
    assert_eq!(tree.get(&id("file:src/b.rs")).unwrap().node, None);
}

#[test]
fn odd_paths_still_get_one_item() {
    let mut j = GraphJson::new();
    j.sym("a", "a", "./src//x.rs", 1, None);
    j.sym("b", "b", "src/x.rs", 2, None);
    j.sym("c", "c", "/abs/y.rs", 1, None);
    j.sym("d", "d", "../up/z.rs", 1, None);
    j.sym("e", "e", "abs/y.rs", 1, None);
    let g = j.graph();
    let tree = tree_of(&g);
    assert_well_formed(&tree, &g);
    // `./src//x.rs` and `src/x.rs` are one file.
    assert_eq!(tree.children(&id("file:src/x.rs")).len(), 2);
    // Paths outside the repository keep their form, so they never merge with
    // a repository file of the same relative text.
    assert_eq!(
        tree.parent(&id("sym:c")).unwrap().id.as_str(),
        "file:/abs/y.rs"
    );
    assert_eq!(
        tree.parent(&id("file:/abs/y.rs")).unwrap().id.as_str(),
        "mod:/abs"
    );
    assert_eq!(
        tree.parent(&id("sym:e")).unwrap().id.as_str(),
        "file:abs/y.rs"
    );
    assert_eq!(tree.parent(&id("file:../up/z.rs")).unwrap().label, "../up");
}

#[test]
fn detects_packages_from_graph_paths_and_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let touch = |p: &str| {
        let p = root.join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "").unwrap();
    };
    touch("Cargo.toml");
    touch("crates/a/Cargo.toml");
    touch("crates/a/src/lib.rs");
    touch("py/pyproject.toml");
    touch("py/pkg/x.py");
    touch("other/y.rs");
    let mut j = GraphJson::new();
    j.file("crates/a/src/lib.rs", None);
    j.file("py/pkg/x.py", None);
    j.file("other/y.rs", None);
    j.file("../outside/package.json", None);
    j.sym("w", "web", "web/package.json", 1, None);
    j.external("ext", "Ext");
    let g = j.graph();

    let found = detect_packages(&g, Some(root));
    let expected: BTreeSet<String> = ["", "crates/a", "py", "web", "../outside"]
        .map(String::from)
        .into();
    assert_eq!(found, expected);

    // Nothing above the root is looked up on disk, even when a path climbs out.
    let parent = tempfile::tempdir().unwrap();
    let repo = parent.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(parent.path().join("m")).unwrap();
    fs::write(parent.path().join("m/Cargo.toml"), "").unwrap();
    fs::write(parent.path().join("Cargo.toml"), "").unwrap();
    let mut j = GraphJson::new();
    j.file("../m/x.rs", None);
    j.file("/abs/y.rs", None);
    j.file("C:/m/x.rs", None);
    assert!(detect_packages(&j.graph(), Some(&repo)).is_empty());
    // Without a root, only manifests the graph names.
    let expected: BTreeSet<String> = ["web", "../outside"].map(String::from).into();
    assert_eq!(detect_packages(&g, None), expected);

    let tree = Hierarchy::build(&g, Some(root));
    assert!(tree.get(&id("pkg:crates/a")).is_some());
    assert!(tree.get(&id("pkg:py")).is_some());
    assert_eq!(
        tree.root().label,
        root.file_name().unwrap().to_string_lossy()
    );
}

#[test]
fn names_the_root_after_a_fixture_repo() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/ts-shapes");
    let mut j = GraphJson::new();
    j.file("src/circle.ts", Some(0));
    j.file("test/total.test.ts", Some(1));
    let g = j.graph();
    let tree = Hierarchy::build(&g, Some(&repo));
    assert_eq!(tree.root().label, "ts-shapes");
    // Its package.json is at the root: the root package, as in the contract's
    // examples (`repo` > `pkg:...` > `mod:src`).
    assert_eq!(tree.root().children, [id(ROOT_PACKAGE_ID)]);
    assert_eq!(tree.get(&id(ROOT_PACKAGE_ID)).unwrap().label, "ts-shapes");
    assert_eq!(
        tree.parent(&id("mod:src")).unwrap().id.as_str(),
        ROOT_PACKAGE_ID
    );
    assert_eq!(detect_packages(&g, Some(&repo)), [String::new()].into());

    let tree = Hierarchy::build(&g, None);
    assert_eq!(tree.root().label, DEFAULT_ROOT_LABEL);
}

/// On real graphify output, enum variants (`case_of` edges) sit under their enum.
#[test]
fn real_graph_nests_enum_variants_under_their_enum() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs/rust-notes/0.9.128");
    let g = cairn_graph::load::load_graph(&dir).unwrap();
    let tree = tree_of(&g);
    assert_well_formed(&tree, &g);
    let item = tree
        .get(&id("sym:src_error_noteserror_badid"))
        .expect("BadId item");
    assert_eq!(item.parent, Some(id("sym:src_error_noteserror")));
}

fn count(item: &HierarchyItem, category: NodeCategory) -> (u32, u32) {
    item.counts
        .iter()
        .find(|c| c.category == category)
        .map_or((0, 0), |c| (c.files, c.symbols))
}

#[test]
fn counts_files_and_symbols_per_category_up_the_tree() {
    let mut j = GraphJson::new();
    j.file("src/a.rs", Some(0));
    j.sym("a_f", "f()", "src/a.rs", 3, Some(0));
    j.sym("a_g", "g()", "src/a.rs", 6, Some(0));
    j.file("Cargo.toml", Some(1));
    j.file("docs/guide.md", Some(1));
    j.file("tests/t.rs", Some(1));
    j.sym("t_x", "x()", "tests/t.rs", 3, Some(1));
    let g = j.graph();
    let tree = tree_of(&g);

    let root = tree.root();
    assert_eq!(count(root, NodeCategory::Code), (1, 2));
    assert_eq!(count(root, NodeCategory::Config), (1, 0));
    assert_eq!(count(root, NodeCategory::Docs), (1, 0));
    assert_eq!(count(root, NodeCategory::Test), (1, 1));
    assert_eq!(count(root, NodeCategory::Infra), (0, 0));
    // One entry per category present, in the order of NodeCategory.
    let cats: Vec<_> = root.counts.iter().map(|c| c.category).collect();
    assert_eq!(
        cats,
        [
            NodeCategory::Code,
            NodeCategory::Config,
            NodeCategory::Docs,
            NodeCategory::Test
        ]
    );
    // A file counts itself; a symbol counts itself.
    let file = tree.get(&id("file:src/a.rs")).unwrap();
    assert_eq!(count(file, NodeCategory::Code), (1, 2));
    let sym = tree.get(&id("sym:a_f")).unwrap();
    assert_eq!(count(sym, NodeCategory::Code), (0, 1));
    let module = tree.get(&id("mod:src")).unwrap();
    assert_eq!(count(module, NodeCategory::Code), (1, 2));
}
