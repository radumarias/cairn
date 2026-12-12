//! The hierarchy of a system: the system root, one item per repository, and
//! the tree of each repository below it.

use std::collections::{BTreeSet, HashSet};
use std::fs;

use cairn_core::{
    Confidence, Edge, HierarchyId, HierarchyLevel, Link, NodeCategory, NodeId, Relation,
};
use cairn_graph::load::{Graph, SourceRoots};
use serde_json::json;

use super::testing::{
    GraphJson, SystemJson, fixture, load_merged, rust_notes, synthetic_system, system_notes,
};
use super::*;

fn id(s: &str) -> HierarchyId {
    HierarchyId::new(s)
}

fn nid(s: &str) -> NodeId {
    NodeId::new(s)
}

/// The fixture system's members on disk. Their directories are not named
/// after the members, so a manifest found there was looked up by root.
fn notes_roots() -> SourceRoots {
    SourceRoots::system([
        ("core", fixture("repos/system-notes/notes-core")),
        ("cli", fixture("repos/system-notes/notes-cli")),
    ])
}

/// Every code node of a repository has one item, below its repository's
/// item; every item hangs off the root by one path; parent and children
/// agree; ids are unique.
fn assert_system_well_formed(tree: &Hierarchy, graph: &Graph) {
    assert!(tree.is_system());
    assert_eq!(tree.root().id.as_str(), SYSTEM_ID);
    assert_eq!(tree.root().level, HierarchyLevel::System);
    let repos: Vec<HierarchyId> = tree.repos().iter().map(|r| r.id.clone()).collect();
    assert_eq!(
        tree.root().children,
        repos,
        "the repositories are the root's children"
    );
    let mut ids = HashSet::new();
    for item in tree.items() {
        assert!(ids.insert(item.id.clone()), "duplicate id {}", item.id);
        match &item.parent {
            None => assert_eq!(item.id, tree.root().id),
            Some(p) => {
                let parent = tree.get(p).expect("parent exists");
                assert_eq!(parent.children.iter().filter(|c| **c == item.id).count(), 1);
                assert!(
                    parent.level < item.level
                        || parent.level == item.level && item.level >= HierarchyLevel::Package
                );
            }
        }
        for c in &item.children {
            assert_eq!(tree.get(c).unwrap().parent.as_ref(), Some(&item.id));
        }
        let chain = tree.ancestors(&item.id);
        assert_eq!(chain.first().unwrap().id, tree.root().id);
        assert_eq!(chain.last().unwrap().id, item.id);
        if item.level == HierarchyLevel::System {
            assert!(tree.repo_of(&item.id).is_none());
        } else {
            let repo = tree.repo_of(&item.id).expect("below a repository");
            assert_eq!(repo.level, HierarchyLevel::Repo);
            assert_eq!(chain[1].id, repo.id);
        }
    }
    let mut code = 0;
    for node in graph.nodes() {
        let item = tree.item_of_node(&node.id);
        match graph.repo_of(&node.id) {
            Some(repo) if build::is_code(node) => {
                code += 1;
                let item = item.unwrap_or_else(|| panic!("{} has no item", node.id));
                assert_eq!(item.node.as_ref(), Some(&node.id));
                assert_eq!(
                    tree.repo_of(&item.id).unwrap().id,
                    repo_item_id(repo),
                    "{} is under its own repository",
                    node.id
                );
            }
            _ => assert!(item.is_none(), "{} has an item", node.id),
        }
    }
    let with_node = tree.items().filter(|i| i.node.is_some()).count();
    assert_eq!(with_node, code, "one item per code node");
    assert_eq!(tree.size(&tree.root().id) as usize, code);
    let in_repos: u32 = tree.repos().iter().map(|r| tree.size(&r.id)).sum();
    assert_eq!(in_repos as usize, code);
}

#[test]
fn system_notes_has_the_system_then_one_item_per_repository() {
    let g = system_notes(&["core", "cli"]);
    let roots = notes_roots();
    let tree = Hierarchy::build_system(&g, "notes", Some(&roots));
    assert_system_well_formed(&tree, &g);

    let root = tree.root();
    assert_eq!(root.label, "notes");
    assert_eq!(root.children, [id("repo:cli"), id("repo:core")]);
    for name in ["cli", "core"] {
        let repo = tree.get(&repo_item_id(name)).unwrap();
        assert_eq!(repo.level, HierarchyLevel::Repo);
        assert_eq!(repo.label, name);
        assert_eq!(repo.node, None);
        // The member's Cargo.toml is at its root: its root package.
        assert_eq!(repo.children, [id(&format!("pkg:{name}"))]);
        let pkg = tree.get(&id(&format!("pkg:{name}"))).unwrap();
        assert_eq!(pkg.level, HierarchyLevel::Package);
        assert_eq!(pkg.label, name);
    }

    // The ids of the design note's table.
    assert_eq!(
        tree.children(&id("pkg:core"))
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        ["mod:core/src", "file:core/Cargo.toml"]
    );
    assert_eq!(
        tree.children(&id("mod:core/src"))
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        [
            "file:core/src/lib.rs",
            "file:core/src/store.rs",
            "file:core/src/validate.rs"
        ]
    );
    let lib = tree.get(&id("file:core/src/lib.rs")).unwrap();
    assert_eq!(lib.label, "lib.rs");
    assert_eq!(lib.node, Some(nid("core::src_lib")));
    assert_eq!(
        tree.item_of_node(&nid("core::src_lib_create_note"))
            .unwrap()
            .id
            .as_str(),
        "sym:core::src_lib_create_note"
    );

    // Two files with the same path in two repositories are two items.
    let core = tree.get(&id("file:core/src/validate.rs")).unwrap();
    let cli = tree.get(&id("file:cli/src/validate.rs")).unwrap();
    assert_ne!(core.id, cli.id);
    assert_eq!(core.node, Some(nid("core::src_validate")));
    assert_eq!(cli.node, Some(nid("cli::src_validate")));
    assert_eq!(
        tree.parent(&id("sym:core::src_validate_check_title"))
            .unwrap()
            .id,
        core.id
    );
    assert_eq!(
        tree.parent(&id("sym:cli::src_validate_check_args"))
            .unwrap()
            .id,
        cli.id
    );
    assert_eq!(tree.repo_of(&cli.id).unwrap().id, id("repo:cli"));

    // External names have no item, and no edge to one is a link.
    for ext in ["super", "store", "create_note", "memorystore", "btreemap"] {
        assert!(tree.item_of_node(&nid(ext)).is_none(), "{ext}");
    }
    assert!(
        tree.links_at(&id(SYSTEM_ID)).is_empty(),
        "graphify links nothing in Rust"
    );
}

#[test]
fn the_roots_links_count_each_relation_between_two_repositories() {
    let mut g = system_notes(&["cli", "core"]);
    let e = |s: &str, t: &str, rel: &str, confidence| Edge {
        source: nid(s),
        target: nid(t),
        relation: Relation::new(rel),
        confidence,
        score: None,
        file: None,
        line: None,
        context: None,
    };
    let added = g.add_inferred_edges([
        e(
            "cli::src_main_main",
            "core::src_lib_create_note",
            "calls",
            Confidence::Inferred,
        ),
        e(
            "cli::src_main_run_app",
            "core::src_store_memorystore_empty",
            "calls",
            Confidence::Ambiguous,
        ),
        e(
            "cli::src_main",
            "core::src_store_store",
            "imports_from",
            Confidence::Inferred,
        ),
        e(
            "cli::src_main",
            "core::src_lib_create_note",
            "imports_from",
            Confidence::Inferred,
        ),
        e(
            "cli::pkg_notes_cli",
            "core::pkg_notes_core",
            "crate_depends_on",
            Confidence::Inferred,
        ),
        // A type shared both ways is a link each way.
        e(
            "core::src_store_store",
            "cli::src_validate_check_args",
            "same_type_as",
            Confidence::Inferred,
        ),
    ]);
    assert_eq!(added, 6);
    let tree = Hierarchy::build_system(&g, "notes", Some(&notes_roots()));
    let view = tree.view(&id(SYSTEM_ID), &g).unwrap();
    assert_eq!(view.item.id.as_str(), SYSTEM_ID);
    assert_eq!(
        view.children
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        ["repo:cli", "repo:core"]
    );
    assert!(
        view.nodes.is_empty(),
        "the system and repositories have no node"
    );
    let link = |s: &str, t: &str, rel: &str, count, confidence| Link {
        source: id(s),
        target: id(t),
        relation: Relation::new(rel),
        count,
        confidence,
    };
    assert_eq!(
        view.links,
        [
            link("repo:cli", "repo:core", "calls", 2, Confidence::Ambiguous),
            link(
                "repo:cli",
                "repo:core",
                "crate_depends_on",
                1,
                Confidence::Inferred
            ),
            link(
                "repo:cli",
                "repo:core",
                "imports_from",
                2,
                Confidence::Inferred
            ),
            link(
                "repo:core",
                "repo:cli",
                "same_type_as",
                1,
                Confidence::Inferred
            ),
        ]
    );
    // An edge between repositories is counted at the root only.
    for repo in ["repo:cli", "repo:core", "pkg:cli", "pkg:core"] {
        assert!(
            tree.links_at(&id(repo))
                .iter()
                .all(|l| l.relation.as_str() != "crate_depends_on"),
            "{repo}"
        );
    }
}

#[test]
fn package_manifests_are_looked_up_under_each_members_own_root() {
    let parent = tempfile::tempdir().unwrap();
    let touch = |p: &str| {
        let p = parent.path().join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "").unwrap();
    };
    // `a` lives in `checkout-1`, `b` in `checkout-2`: no directory is named
    // after its member. `b` has a manifest where `a` has a package, and
    // `a` has one where `b` has a plain directory.
    touch("checkout-1/crates/x/Cargo.toml");
    touch("checkout-1/lib/Cargo.toml");
    touch("checkout-2/Cargo.toml");
    touch("checkout-2/crates/x/Cargo.toml");
    touch("checkout-2/b/Cargo.toml");
    let mut a = GraphJson::new();
    a.file("crates/x/src/lib.rs", Some(0));
    a.file("src/main.rs", Some(0));
    let mut b = GraphJson::new();
    b.file("src/lib.rs", Some(0));
    b.file("web/package.json", None);
    let system = SystemJson::new(vec![("a", a), ("b", b)]);
    let dir = tempfile::tempdir().unwrap();
    let g = system.graph_in(dir.path());
    let roots = SourceRoots::system([
        ("a", parent.path().join("checkout-1")),
        ("b", parent.path().join("checkout-2")),
    ]);

    let found = detect_packages_in(&g, Some(&roots));
    let expected: BTreeSet<String> = ["a/crates/x", "b", "b/web"].map(String::from).into();
    assert_eq!(found, expected);
    // Without roots, only the manifests the graph names; a single root
    // looks nothing of a system up on disk.
    let named: BTreeSet<String> = ["b/web"].map(String::from).into();
    assert_eq!(detect_packages_in(&g, None), named);
    assert_eq!(
        detect_packages_in(
            &g,
            Some(&SourceRoots::single(parent.path().join("checkout-2")))
        ),
        named
    );

    let tree = Hierarchy::build_system(&g, "sys", Some(&roots));
    assert_system_well_formed(&tree, &g);
    let x = tree.get(&id("pkg:a/crates/x")).unwrap();
    assert_eq!(x.label, "crates/x");
    assert_eq!(x.parent, Some(id("repo:a")));
    assert_eq!(tree.parent(&id("mod:a/src")).unwrap().id.as_str(), "repo:a");
    assert_eq!(tree.get(&id("pkg:b")).unwrap().parent, Some(id("repo:b")));
    assert_eq!(tree.get(&id("pkg:b")).unwrap().label, "b");
    assert_eq!(
        tree.get(&id("pkg:b/web")).unwrap().parent,
        Some(id("pkg:b"))
    );
    assert!(tree.get(&id("pkg:a/lib")).is_none(), "no code under it");
    assert!(tree.get(&id("pkg:b/crates/x")).is_none());
}

#[test]
fn categories_come_from_the_path_inside_the_repository() {
    // Members named like a test, a docs and an infra folder.
    let mut tests = GraphJson::new();
    tests.file("src/lib.rs", Some(0));
    tests.sym("run", "run()", "src/lib.rs", 2, Some(0));
    tests.file("tests/flow.rs", Some(1));
    let mut docs = GraphJson::new();
    docs.file("src/main.rs", Some(0));
    let mut infra = GraphJson::new();
    infra.file("src/k.rs", Some(0));
    let system = SystemJson::new(vec![("tests", tests), ("docs", docs), ("k8s", infra)]);
    let dir = tempfile::tempdir().unwrap();
    let g = system.graph_in(dir.path());
    let tree = Hierarchy::build_system(&g, "sys", None);
    let count = |item: &str, c: NodeCategory| {
        tree.get(&id(item))
            .unwrap()
            .counts
            .iter()
            .find(|x| x.category == c)
            .map_or((0, 0), |x| (x.files, x.symbols))
    };
    // A file counts itself and its symbols.
    assert_eq!(count("file:tests/src/lib.rs", NodeCategory::Code), (1, 1));
    assert_eq!(count("file:tests/src/lib.rs", NodeCategory::Test), (0, 0));
    assert_eq!(count("sym:tests::run", NodeCategory::Code), (0, 1));
    assert_eq!(count("repo:tests", NodeCategory::Code), (1, 1));
    assert_eq!(count("repo:tests", NodeCategory::Test), (1, 0));
    assert_eq!(count("repo:docs", NodeCategory::Code), (1, 0));
    assert_eq!(count("repo:k8s", NodeCategory::Code), (1, 0));
    assert_eq!(count(SYSTEM_ID, NodeCategory::Code), (3, 1));
    assert_eq!(count(SYSTEM_ID, NodeCategory::Test), (1, 0));
}

#[test]
fn repositories_come_from_the_graph_and_the_roots() {
    let mut a = GraphJson::new();
    a.file("src/lib.rs", Some(0));
    let system = SystemJson::new(vec![("a", a)]);
    let dir = tempfile::tempdir().unwrap();
    // A node with a file and no repository: not something merge-graphs
    // writes, and not placed in any repository.
    let mut doc = system.to_json();
    doc["nodes"].as_array_mut().unwrap().push(json!({
        "id": "stray", "label": "stray.rs", "file_type": "code", "source_file": "a/stray.rs",
    }));
    // One that names a manifest at a member's path must not make a package.
    doc["nodes"].as_array_mut().unwrap().push(json!({
        "id": "stray_manifest", "label": "Cargo.toml", "file_type": "code",
        "source_file": "a/Cargo.toml",
    }));
    let g = load_merged(dir.path(), &doc, ["a", "empty"]);
    for roots in [
        None,
        Some(SourceRoots::single(dir.path())),
        Some(SourceRoots::system([("a", dir.path())])),
    ] {
        assert!(
            detect_packages_in(&g, roots.as_ref()).is_empty(),
            "{roots:?}"
        );
    }
    assert!(
        Hierarchy::build_system(&g, "sys", None)
            .get(&id("pkg:a"))
            .is_none()
    );
    let empty_root = tempfile::tempdir().unwrap();
    let roots = SourceRoots::system([("empty", empty_root.path()), ("a", dir.path())]);
    let tree = Hierarchy::build_system(&g, "sys", Some(&roots));
    assert_system_well_formed(&tree, &g);
    assert!(tree.item_of_node(&nid("stray")).is_none());
    // A member with no code still has its item, with nothing under it.
    assert_eq!(tree.root().children, [id("repo:a"), id("repo:empty")]);
    assert!(tree.get(&id("repo:empty")).unwrap().children.is_empty());
    assert_eq!(tree.size(&id("repo:empty")), 0);
    // Without roots only the repositories the graph names.
    let tree = Hierarchy::build_system(&g, "sys", None);
    assert_eq!(tree.root().children, [id("repo:a")]);
    // A system with no code is a root and its members.
    let mut bare = SystemJson::new(vec![]);
    bare.external("vec", "Vec");
    let dir = tempfile::tempdir().unwrap();
    let g = bare.graph_in(dir.path());
    let none = Hierarchy::build_system(&g, "sys", None);
    assert!(none.is_system());
    assert_eq!(none.len(), 1);
    assert!(none.repos().is_empty());
    let one = Hierarchy::build_system(&g, "sys", Some(&roots));
    assert_eq!(one.len(), 3);
    assert_eq!(one.size(&id(SYSTEM_ID)), 0);
}

#[test]
fn one_repository_has_no_system() {
    let g = rust_notes().graph();
    let tree = Hierarchy::build(&g, None);
    assert!(!tree.is_system());
    assert!(tree.repos().is_empty());
    assert_eq!(tree.root().id.as_str(), ROOT_ID);
    assert_eq!(
        tree.repo_of(&id("file:src/main.rs")).unwrap().id.as_str(),
        ROOT_ID
    );
    assert_eq!(tree.repo_of(&id(ROOT_ID)).unwrap().id.as_str(), ROOT_ID);
    assert!(tree.repo_of(&id("nope")).is_none());
}

fn snapshot(tree: &Hierarchy) -> String {
    let links: Vec<_> = tree
        .items()
        .map(|i| tree.links_at(&i.id).to_vec())
        .collect();
    serde_json::to_string(&(tree.items().collect::<Vec<_>>(), links)).unwrap()
}

#[test]
fn a_system_tree_does_not_depend_on_input_order() {
    for seed in [1, 2, 3] {
        let system = synthetic_system(seed);
        let dir = tempfile::tempdir().unwrap();
        let g = system.graph_in(dir.path());
        let tree = Hierarchy::build_system(&g, "sys", None);
        assert_system_well_formed(&tree, &g);
        assert_eq!(
            tree.root().children,
            [id("repo:api"), id("repo:notes"), id("repo:web")]
        );
        assert!(!tree.links_at(&id(SYSTEM_ID)).is_empty());
        let want = snapshot(&tree);
        for shuffle in 0..4u64 {
            let dir = tempfile::tempdir().unwrap();
            let other = system.shuffled(seed * 31 + shuffle).graph_in(dir.path());
            assert_eq!(
                snapshot(&Hierarchy::build_system(&other, "sys", None)),
                want
            );
            let dir = tempfile::tempdir().unwrap();
            let mixed = system.interleaved_graph_in(dir.path(), seed * 17 + shuffle);
            assert_eq!(
                snapshot(&Hierarchy::build_system(&mixed, "sys", None)),
                want
            );
        }
    }
    // Nor on the order of the members in the roots.
    let g = system_notes(&["cli", "core"]);
    let roots = notes_roots();
    let reversed = SourceRoots::system([
        ("cli", fixture("repos/system-notes/notes-cli")),
        ("core", fixture("repos/system-notes/notes-core")),
    ]);
    assert_eq!(
        snapshot(&Hierarchy::build_system(&g, "notes", Some(&roots))),
        snapshot(&Hierarchy::build_system(&g, "notes", Some(&reversed)))
    );
    assert_eq!(
        snapshot(&Hierarchy::build_system(&g, "notes", Some(&roots))),
        snapshot(&Hierarchy::build_system(
            &system_notes(&["core", "cli"]),
            "notes",
            Some(&roots)
        ))
    );
}

#[test]
fn a_repository_in_a_system_has_the_tree_it_has_alone_under_its_prefix() {
    // The same graph served alone and as the member `notes`: the same items,
    // ids prefixed, labels and links equal.
    let alone_json = rust_notes();
    let alone = alone_json.graph();
    let alone_tree = Hierarchy::build_with_packages(&alone, "notes", &BTreeSet::new());
    let system = synthetic_system(5);
    let dir = tempfile::tempdir().unwrap();
    let g = system.graph_in(dir.path());
    let tree = Hierarchy::build_system(&g, "sys", None);
    let prefixed = |i: &HierarchyId| -> HierarchyId {
        let s = i.as_str();
        if s == ROOT_ID {
            return id("repo:notes");
        }
        let (kind, rest) = s.split_once(':').unwrap();
        if kind == "sym" {
            id(&format!("sym:notes::{rest}"))
        } else {
            id(&format!("{kind}:notes/{rest}"))
        }
    };
    let under: Vec<_> = tree
        .items()
        .skip_while(|i| i.id.as_str() != "repo:notes")
        .take(alone_tree.len())
        .collect();
    assert_eq!(under.len(), alone_tree.len());
    for (a, s) in alone_tree.items().zip(under) {
        assert_eq!(prefixed(&a.id), s.id);
        assert_eq!(a.level, s.level);
        assert_eq!(a.label, s.label);
        assert_eq!(a.counts, s.counts);
        assert_eq!(
            a.children.iter().map(prefixed).collect::<Vec<_>>(),
            s.children
        );
        if a.id.as_str() != ROOT_ID {
            let links: Vec<_> = alone_tree
                .links_at(&a.id)
                .iter()
                .map(|l| {
                    (
                        prefixed(&l.source),
                        prefixed(&l.target),
                        l.relation.clone(),
                        l.count,
                    )
                })
                .collect();
            let sys: Vec<_> = tree
                .links_at(&s.id)
                .iter()
                .map(|l| {
                    (
                        l.source.clone(),
                        l.target.clone(),
                        l.relation.clone(),
                        l.count,
                    )
                })
                .collect();
            assert_eq!(links, sys, "{}", a.id);
        }
    }
}

#[test]
fn a_repository_name_that_is_not_one_plain_member_places_nothing() {
    let mut a = GraphJson::new();
    a.file("b/x.rs", Some(0));
    a.file("crates/y/Cargo.toml", None);
    let system = SystemJson::new(vec![("a", a)]);
    let mut doc = system.to_json();
    // `a/b` would give its `x.rs` the id `file:a/b/x.rs` of `a`'s file, and
    // its manifest a package in `a`; `ghost` is not a declared member.
    for (id, repo, file) in [
        ("a/b::x", "a/b", "x.rs"),
        ("a/b::m", "a/b", "crates/z/Cargo.toml"),
        ("ghost::g", "ghost", "src/g.rs"),
        ("dots::d", "..", "d.rs"),
    ] {
        doc["nodes"].as_array_mut().unwrap().push(json!({
            "id": id, "label": file, "file_type": "code", "source_file": file,
            "repo": repo, "local_id": id,
        }));
    }
    let dir = tempfile::tempdir().unwrap();
    let g = load_merged(dir.path(), &doc, ["a", "a/b", "ghost", ".."]);
    assert_eq!(g.repo_of(&nid("a/b::x")), Some("a/b"));

    let roots = SourceRoots::system([("a", dir.path()), ("a/b", dir.path())]);
    let tree = Hierarchy::build_system(&g, "sys", Some(&roots));
    assert_eq!(tree.root().children, [id("repo:a")]);
    assert_eq!(
        tree.item_of_node(&nid("a::b_x_rs")).unwrap().id.as_str(),
        "file:a/b/x.rs"
    );
    for n in ["a/b::x", "a/b::m", "ghost::g", "dots::d"] {
        assert!(tree.item_of_node(&nid(n)).is_none(), "{n}");
    }
    let found = detect_packages_in(&g, Some(&roots));
    assert_eq!(found, ["a/crates/y".to_owned()].into());

    // Without declared members any plain name is a repository.
    let tree = Hierarchy::build_system(&g, "sys", None);
    assert_eq!(tree.root().children, [id("repo:a"), id("repo:ghost")]);
    assert!(tree.item_of_node(&nid("a/b::x")).is_none());
    assert_eq!(
        tree.item_of_node(&nid("ghost::g")).unwrap().id.as_str(),
        "file:ghost/src/g.rs"
    );
}

#[test]
fn one_repository_built_from_a_merged_graph_counts_a_file_and_its_symbols_alike() {
    // `Hierarchy::build` on a system's graph reads files as they are named,
    // with the member's name: a file and its symbols agree.
    let mut tests = GraphJson::new();
    tests.file("src/lib.rs", Some(0));
    tests.sym("run", "run()", "src/lib.rs", 2, Some(0));
    let dir = tempfile::tempdir().unwrap();
    let g = SystemJson::new(vec![("tests", tests)]).graph_in(dir.path());
    let tree = Hierarchy::build(&g, None);
    let file = tree.get(&id("file:tests/src/lib.rs")).unwrap();
    assert_eq!(file.counts.len(), 1);
    assert_eq!(file.counts[0].category, NodeCategory::Test);
    assert_eq!((file.counts[0].files, file.counts[0].symbols), (1, 1));
}
