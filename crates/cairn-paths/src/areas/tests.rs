use std::collections::{BTreeSet, HashMap, HashSet};

use cairn_core::{AreaId, NodeId};
use cairn_graph::load::Graph;

use super::*;
use crate::hierarchy::testing::{GraphJson, rust_notes, synthetic_flat, synthetic_workspace};

fn workspace_packages() -> BTreeSet<String> {
    [
        "core", "http", "routing", "extract", "macros", "cli", "store", "testing",
    ]
    .iter()
    .map(|c| format!("crates/{c}"))
    .collect()
}

fn build(g: &Graph, packages: &BTreeSet<String>) -> (Hierarchy, Areas) {
    let tree = Hierarchy::build_with_packages(g, "repo", packages);
    let areas = Areas::build(g, &tree);
    (tree, areas)
}

/// The acceptance criteria that hold on any graph, plus the shape of each area.
fn assert_sound(g: &Graph, tree: &Hierarchy, areas: &Areas) {
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();
    let mut owner: HashMap<NodeId, AreaId> = HashMap::new();
    for area in &areas.areas {
        assert!(area.id.as_str().starts_with("area:"), "{}", area.id);
        assert!(seen_ids.insert(area.id.clone()), "duplicate id {}", area.id);
        assert!(
            seen_names.insert(area.name.clone()),
            "duplicate name {}",
            area.name
        );
        assert!(!area.name.contains("Community"), "{}", area.name);
        assert!(!area.name.is_empty());
        assert!(!area.members.is_empty());
        assert!((0.0..=1.0).contains(&area.cohesion), "{}", area.cohesion);
        assert!(area.hubs.len() <= HUBS_PER_AREA);
        let mut size = 0;
        for m in &area.members {
            // Topmost: the member's parent is not wholly in this area.
            if let Some(parent) = tree.parent(m) {
                let under = tree.nodes_under(&parent.id);
                assert!(
                    under
                        .iter()
                        .any(|n| areas.area_of(n).map(|a| &a.id) != Some(&area.id)),
                    "{m} is not topmost in {}",
                    area.id
                );
            }
            for n in tree.nodes_under(m) {
                let prev = owner.insert(n.clone(), area.id.clone());
                assert!(prev.is_none(), "{n} in two areas");
                assert_eq!(areas.area_of(n).unwrap().id, area.id);
                size += 1;
            }
        }
        assert_eq!(area.size, size, "{}", area.id);
        for h in &area.hubs {
            assert_eq!(owner.get(h), Some(&area.id), "hub {h} outside {}", area.id);
        }
    }
    // Every code node is in exactly one area; external names are in none.
    for node in g.nodes() {
        let in_tree = tree.item_of_node(&node.id).is_some();
        assert_eq!(owner.contains_key(&node.id), in_tree, "{}", node.id);
        assert_eq!(areas.area_of(&node.id).is_some(), in_tree, "{}", node.id);
    }
    // Area links count every edge between two areas once.
    let crossing = g
        .edges()
        .filter(
            |e| match (areas.area_of(&e.source), areas.area_of(&e.target)) {
                (Some(a), Some(b)) => a.id != b.id,
                _ => false,
            },
        )
        .count();
    assert_eq!(
        areas.links.iter().map(|l| l.count as usize).sum::<usize>(),
        crossing
    );
    let mut keys = HashSet::new();
    for l in &areas.links {
        assert_ne!(l.source, l.target);
        assert!(
            keys.insert((&l.source, &l.target, &l.relation)),
            "one row per key"
        );
        assert!(areas.get(&l.source).is_some() && areas.get(&l.target).is_some());
    }
    // Largest first.
    assert!(areas.areas.windows(2).all(|w| w[0].size >= w[1].size));
}

fn dump(areas: &Areas) -> String {
    serde_json::to_string(&(&areas.areas, &areas.links)).unwrap()
}

#[test]
fn synthetic_workspace_has_five_to_nine_named_areas() {
    for seed in [1, 2, 3, 42, 1234] {
        let json = synthetic_workspace(seed);
        let g = json.graph();
        let communities: BTreeSet<u32> = g.nodes().filter_map(|n| n.community).collect();
        assert!(
            (90..=130).contains(&communities.len()),
            "{}",
            communities.len()
        );
        let (tree, areas) = build(&g, &workspace_packages());
        assert_sound(&g, &tree, &areas);
        let n = areas.areas.len();
        assert!(
            (MIN_AREAS..=MAX_AREAS).contains(&n),
            "seed {seed}: {n} areas"
        );
    }
}

#[test]
fn synthetic_flat_crate_has_five_to_nine_named_areas() {
    for seed in [1, 2, 3, 42, 1234] {
        let g = synthetic_flat(seed).graph();
        let communities: BTreeSet<u32> = g.nodes().filter_map(|n| n.community).collect();
        assert_eq!(communities.len(), 99);
        let (tree, areas) = build(&g, &BTreeSet::new());
        assert_sound(&g, &tree, &areas);
        let n = areas.areas.len();
        assert!(
            (MIN_AREAS..=MAX_AREAS).contains(&n),
            "seed {seed}: {n} areas"
        );
    }
}

#[test]
fn byte_identical_and_independent_of_input_order() {
    let json = synthetic_workspace(9);
    let packages = workspace_packages();
    let first = dump(&build(&json.graph(), &packages).1);
    assert_eq!(first, dump(&build(&json.graph(), &packages).1));
    for seed in [5, 6, 7] {
        assert_eq!(
            first,
            dump(&build(&json.shuffled(seed), &packages).1),
            "seed {seed}"
        );
    }
    let json = synthetic_flat(9);
    let none = BTreeSet::new();
    let first = dump(&build(&json.graph(), &none).1);
    for seed in [5, 6, 7] {
        assert_eq!(
            first,
            dump(&build(&json.shuffled(seed), &none).1),
            "seed {seed}"
        );
    }
}

#[test]
fn rust_notes_areas() {
    let g = rust_notes().graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_sound(&g, &tree, &areas);
    // Nine files merge to five areas: the floor, as no remaining pair is
    // tied strongly enough to go below it.
    let names: Vec<_> = areas.areas.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        [
            // Only the repository holds them all: the largest names it.
            "app", "service", "store", "validate", "tests"
        ]
    );
    // A root manifest adds the root package, which changes no name.
    let (tree2, areas2) = build(&g, &[String::new()].into());
    assert_sound(&g, &tree2, &areas2);
    let names2: Vec<_> = areas2.areas.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, names2);
    let tests = areas.get(&AreaId::new("area:mod:tests")).unwrap();
    assert_eq!(tests.members, [HierarchyId::new("mod:tests")]);
    assert!(areas.area_of(&NodeId::new("std_string")).is_none());
}

#[test]
fn a_tiny_repo_has_one_area_per_file_at_most() {
    let mut j = GraphJson::new();
    let a = j.file("src/a.rs", Some(0));
    let b = j.file("src/b.rs", Some(0));
    let x = j.sym("x", "x()", "src/a.rs", 2, Some(0));
    j.edge(&a, &x, "contains", "EXTRACTED");
    j.edge(&x, &b, "calls", "EXTRACTED");
    let g = j.graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_sound(&g, &tree, &areas);
    assert_eq!(areas.areas.len(), 2);
    let names: Vec<_> = areas.areas.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(areas.areas[0].id.as_str(), "area:file:src/a.rs");
    assert_eq!(areas.links.len(), 1);
}

#[test]
fn an_empty_graph_has_no_area() {
    let g = GraphJson::new().graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_eq!(tree.len(), 1);
    assert!(areas.areas.is_empty());
    assert!(areas.links.is_empty());
}

#[test]
fn names_come_from_paths_never_say_community_and_stay_unique() {
    let mut j = GraphJson::new();
    for path in [
        "Community/f.rs",
        "a/util/f.rs",
        "a/g.rs",
        "b/util/f.rs",
        "b/g.rs",
        "w/mod.rs",
        "src/lib.rs",
        "big/x.rs",
        "big/y.rs",
        "big/z.rs",
        "c/part0.rs",
        "d/part0.rs",
    ] {
        j.file(path, None);
    }
    j.sym("s", "Store", "big/x.rs", 3, None);
    let g = j.graph();
    let tree = Hierarchy::build_with_packages(&g, "notes", &BTreeSet::new());
    let draft = |members: &[&str]| {
        Draft::new(
            &tree,
            members.iter().map(|m| HierarchyId::new(*m)).collect(),
        )
    };
    let drafts = [
        draft(&["mod:Community"]),
        draft(&["mod:a/util"]),
        draft(&["mod:b/util"]),
        draft(&["file:w/mod.rs", "file:src/lib.rs"]),
        draft(&[
            "file:a/g.rs",
            "file:big/x.rs",
            "file:big/y.rs",
            "file:big/z.rs",
        ]),
        draft(&["file:c/part0.rs", "file:d/part0.rs", "file:w/mod.rs"]),
        draft(&["file:big/x.rs", "file:big/y.rs"]),
    ];
    let names = name::names(&tree, &drafts);
    assert_eq!(
        names,
        [
            "community",
            // Two members called `util`: named by their whole path instead.
            "a/util",
            "b/util",
            // `mod.rs` and `lib.rs` are named with their directories, up to
            // one whose name says something.
            // Several members only the repository holds: the largest
            // names the area (#115: no generated lists).
            "w/mod.rs",
            "x",
            // Members with the same short name: the largest by its path.
            "c/part0.rs",
            // Members one directory holds: named after it.
            "big",
        ]
    );
    // Numbering never lands on a name another area already has.
    let names = ["a", "a", "a (2)", "a"].map(String::from).to_vec();
    assert_eq!(name::unique(names), ["a", "a (3)", "a (2)", "a (4)"]);

    // The largest member gives the id.
    assert_eq!(drafts[4].id.as_str(), "area:file:big/x.rs");
}

#[test]
fn a_root_package_is_left_out_of_names() {
    // A Cargo.toml at the root makes a root package labelled like the repo;
    // `src/lib.rs` is still named `src/lib.rs`, not `notes/src/lib.rs`.
    let mut j = GraphJson::new();
    for path in [
        "src/lib.rs",
        "src/validate.rs",
        "w/mod.rs",
        "a/util/f.rs",
        "b/util/f.rs",
    ] {
        j.file(path, None);
    }
    let g = j.graph();
    let packages: BTreeSet<String> = [String::new()].into();
    let tree = Hierarchy::build_with_packages(&g, "notes", &packages);
    let draft = |m: &str| Draft::new(&tree, vec![HierarchyId::new(m)]);
    let drafts = [
        draft("file:src/lib.rs"),
        draft("file:w/mod.rs"),
        // Same short name: named by the whole path, still without `notes/`.
        draft("file:a/util/f.rs"),
        draft("file:b/util/f.rs"),
    ];
    assert_eq!(
        name::names(&tree, &drafts),
        ["src/lib.rs", "w/mod.rs", "a/util/f.rs", "b/util/f.rs"]
    );
}

#[test]
fn islands_become_areas_with_cohesion_and_hubs() {
    let mut j = GraphJson::new();
    // Five islands of two files that only talk inside themselves.
    for (c, dir) in ["left", "right", "up", "down", "middle"].iter().enumerate() {
        let mut syms = Vec::new();
        for f in 0..2 {
            let path = format!("{dir}/f{f}.rs");
            let file = j.file(&path, Some(c as u32));
            for k in 0..3 {
                let s = j.sym(&format!("{dir}{f}{k}"), "s()", &path, 2 + k, Some(c as u32));
                j.edge(&file, &s, "contains", "EXTRACTED");
                syms.push(s);
            }
        }
        for s in &syms[1..] {
            j.edge(s, &syms[0], "calls", "EXTRACTED");
        }
    }
    let g = j.graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_sound(&g, &tree, &areas);
    let names: BTreeSet<_> = areas.areas.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["down", "left", "middle", "right", "up"].into());
    let left = areas.area_of(&NodeId::new("left00")).unwrap();
    assert_eq!(left.members, [HierarchyId::new("mod:left")]);
    assert_eq!(left.id.as_str(), "area:mod:left");
    assert_eq!(left.size, 8);
    assert_eq!(left.cohesion, 1.0);
    assert_eq!(left.hubs[0].as_str(), "left00", "the most called first");
    // A file node with only `contains` edges is no hub.
    assert!(left.hubs.iter().all(|h| !h.as_str().contains("_rs")));
    assert!(areas.links.is_empty());
}

#[test]
fn a_huge_directory_or_many_packages_stay_fast_and_bounded() {
    // One directory of 3000 files: the cut buckets the files, so merging works
    // on at most MAX_UNITS units.
    let mut j = GraphJson::new();
    for f in 0..3000u32 {
        let path = format!("src/f{f:04}.rs");
        let file = j.file(&path, Some(f / 40));
        if f > 0 {
            let prev = format!("src_f{:04}_rs", f - 1);
            j.edge(&file, &prev, "imports_from", "EXTRACTED");
        }
    }
    let g = j.graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_sound(&g, &tree, &areas);
    assert!((MIN_AREAS..=MAX_AREAS).contains(&areas.areas.len()));
    assert!(group::cut(&g, &tree).len() <= group::MAX_UNITS);

    // 600 packages straight under the repo.
    let mut j = GraphJson::new();
    let mut packages = BTreeSet::new();
    for p in 0..600u32 {
        j.file(&format!("packages/p{p:03}/index.ts"), Some(p / 10));
        packages.insert(format!("packages/p{p:03}"));
    }
    let g = j.graph();
    let (tree, areas) = build(&g, &packages);
    assert_sound(&g, &tree, &areas);
    assert!((MIN_AREAS..=MAX_AREAS).contains(&areas.areas.len()));
    assert!(group::cut(&g, &tree).len() <= group::MAX_UNITS);
}

#[test]
fn describe_fills_summary_and_grade() {
    use cairn_core::{Complexity, Node, SummarySource};
    let g = rust_notes().graph();
    let (_, mut areas) = build(&g, &BTreeSet::new());
    let mut nodes: HashMap<NodeId, Node> = g.nodes().map(|n| (n.id.clone(), n.clone())).collect();
    areas.describe(&nodes);
    // Nothing graded: a summary, no grade.
    for a in &areas.areas {
        let s = a.summary.as_ref().expect("summary");
        assert_eq!(s.source, SummarySource::Graph);
        assert!(
            s.text.starts_with(&a.name) && s.text.contains(" in "),
            "{}",
            s.text
        );
        assert_eq!(a.complexity, None);
    }
    for n in nodes.values_mut() {
        n.complexity = Some(Complexity::Complex);
    }
    areas.describe(&nodes);
    assert!(
        areas
            .areas
            .iter()
            .all(|a| a.complexity == Some(Complexity::Complex))
    );
    // No known nodes: nothing to say.
    areas.describe(&HashMap::new());
    assert!(
        areas
            .areas
            .iter()
            .all(|a| a.summary.is_none() && a.complexity.is_none())
    );
}

/// A package's root file is named after the package (unless another area
/// is), and several files of a
/// package after the deepest directory that holds them, past `src` (#115).
#[test]
fn packages_and_directories_name_their_areas() {
    let mut j = GraphJson::new();
    for path in [
        "crates/paths/src/lib.rs",
        "crates/paths/src/areas/mod.rs",
        "crates/paths/src/areas/name.rs",
        "crates/paths/src/order.rs",
        "crates/paths/src/entry.rs",
    ] {
        j.file(path, None);
    }
    let g = j.graph();
    let packages: BTreeSet<String> = [String::new(), "crates/paths".to_owned()].into();
    let tree = Hierarchy::build_with_packages(&g, "ws", &packages);
    let draft = |members: &[&str]| {
        Draft::new(
            &tree,
            members.iter().map(|m| HierarchyId::new(*m)).collect(),
        )
    };
    let drafts = [
        draft(&["file:crates/paths/src/lib.rs"]),
        draft(&[
            "file:crates/paths/src/areas/mod.rs",
            "file:crates/paths/src/areas/name.rs",
        ]),
        draft(&[
            "file:crates/paths/src/order.rs",
            "file:crates/paths/src/entry.rs",
        ]),
    ];
    assert_eq!(
        name::names(&tree, &drafts),
        // Two areas would be `crates/paths`: the one-file area takes its path.
        [
            "crates/paths/src/lib.rs",
            "crates/paths/src/areas",
            "crates/paths"
        ]
    );
}

/// Names never say only `src`, stop at a package whatever its last segment,
/// see past a module shown as one item, and tell apart areas named after the
/// same directory by their largest member (#115).
#[test]
fn directory_names_say_something_and_stay_apart() {
    let mut j = GraphJson::new();
    for path in [
        "ui/src/a.ts",
        "ui/src/b.ts",
        "ui/src/c.ts",
        "tools/t.rs",
        "crates/x/src/a.rs",
        "crates/x/src/b.rs",
        "crates/x/src/c.rs",
        "crates/x/src/d.rs",
        "server/src/s1.rs",
        "server/src/s2.rs",
        "server/src/s3/q.rs",
        "packages/lib/one.ts",
        "packages/lib/two.ts",
        "packages/lib/src/p.ts",
        "packages/lib/src/q.ts",
    ] {
        j.file(path, None);
    }
    j.sym("s", "S", "ui/src/a.ts", 3, None);
    let g = j.graph();
    let packages: BTreeSet<String> = ["ui", "crates/x", "packages/lib"].map(str::to_owned).into();
    let tree = Hierarchy::build_with_packages(&g, "ws", &packages);
    let draft = |members: &[&str]| {
        Draft::new(
            &tree,
            members.iter().map(|m| HierarchyId::new(*m)).collect(),
        )
    };
    let drafts = [
        draft(&["mod:ui/src", "file:tools/t.rs"]),
        draft(&["file:crates/x/src/a.rs", "file:crates/x/src/b.rs"]),
        draft(&["file:crates/x/src/c.rs", "file:crates/x/src/d.rs"]),
        draft(&["file:server/src/s1.rs", "file:server/src/s2.rs"]),
        draft(&["file:packages/lib/one.ts", "file:packages/lib/two.ts"]),
        draft(&["file:packages/lib/src/p.ts", "file:packages/lib/src/q.ts"]),
    ];
    assert_eq!(
        name::names(&tree, &drafts),
        [
            // The largest member, a `src` module, with the directory that names it.
            "ui/src",
            // Two areas of one package: each with its largest member.
            "crates/x: a",
            "crates/x: c",
            // `server` holds only `src`, shown as one item.
            "server",
            // A package is named by its path, `lib` or not.
            "packages/lib: one",
            "packages/lib: p",
        ]
    );
}

/// A graph shaped like a real multi-crate workspace (this repository, #73):
/// Rust crates that call each other everywhere and share graphify's
/// communities, one of them cut into modules for its mixed communities; a UI
/// package of many feature directories and config files that each make a
/// community of their own; and fixtures and scripts tied to nothing.
fn real_workspace() -> (GraphJson, BTreeSet<String>) {
    let mut j = GraphJson::new();
    let mut files: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |j: &mut GraphJson, path: &str, community: u32, syms: u32| {
        let file = j.file(path, Some(community));
        let mut ids = Vec::new();
        for k in 0..syms {
            let id = format!("{}_{k}", path.replace(['/', '.', '-'], "_"));
            j.sym(&id, &format!("f{k}()"), path, 2 + k, Some(community));
            j.edge(&file, &id, "contains", "EXTRACTED");
            ids.push(id);
        }
        files.push((path.to_owned(), ids));
    };
    // Crates: one community per crate, plus a shared one every crate uses.
    let crates = ["core", "graph", "store", "enrich", "server", "cli", "agent"];
    for (c, name) in crates.iter().enumerate() {
        let c = c as u32;
        add(&mut j, &format!("crates/{name}/Cargo.toml"), 90, 2);
        add(&mut j, &format!("crates/{name}/src/lib.rs"), c, 6);
        for f in 0..4 {
            add(&mut j, &format!("crates/{name}/src/m{f}.rs"), c, 8);
            add(&mut j, &format!("crates/{name}/src/s{f}.rs"), 50 + f, 4);
        }
    }
    // A crate whose modules lean on different crates, so the cut opens it.
    add(&mut j, "crates/paths/Cargo.toml", 90, 2);
    add(&mut j, "crates/paths/src/lib.rs", 91, 1);
    for (m, community) in [("areas", 0), ("entry", 4), ("order", 1), ("change", 3)] {
        for f in 0..3 {
            add(
                &mut j,
                &format!("crates/paths/src/{m}/f{f}.rs"),
                community,
                10,
            );
        }
    }
    // The UI: features, each its own community, tied through a shared lib.
    add(&mut j, "ui/package.json", 70, 40);
    add(&mut j, "ui/tsconfig.json", 71, 12);
    add(&mut j, "ui/tsconfig.node.json", 72, 10);
    add(&mut j, "ui/src/lib/store.ts", 60, 30);
    for (f, name) in [
        "canvas", "map", "tour", "trace", "search", "domain", "filters", "ask",
    ]
    .iter()
    .enumerate()
    {
        let syms = if *name == "ask" { 1 } else { 40 };
        add(
            &mut j,
            &format!("ui/src/features/{name}/Route.svelte"),
            61 + f as u32,
            syms,
        );
    }
    // Beside the program: tied to nothing.
    add(&mut j, "fixtures/repos/demo/src/main.rs", 80, 12);
    add(&mut j, "scripts/make.sh", 81, 3);
    add(&mut j, ".github/workflows/ci.yml", 82, 20);

    // Calls: each crate's files call the crates below it and the shared
    // community; the UI features call the lib.
    let sym = |files: &[(String, Vec<String>)], prefix: &str| -> Vec<String> {
        files
            .iter()
            .filter(|(p, _)| p.starts_with(prefix) && !p.ends_with(".toml"))
            .flat_map(|(_, ids)| ids.iter().cloned())
            .collect()
    };
    let mut call = |from: &str, to: &str, every: usize| {
        let (a, b) = (sym(&files, from), sym(&files, to));
        for (k, s) in a.iter().enumerate().step_by(every) {
            j.edge(s, &b[k % b.len()], "calls", "EXTRACTED");
        }
    };
    for (from, to) in [
        ("crates/graph/", "crates/core/"),
        ("crates/store/", "crates/core/"),
        ("crates/enrich/", "crates/core/"),
        ("crates/server/", "crates/graph/"),
        ("crates/server/", "crates/paths/"),
        ("crates/server/", "crates/core/"),
        ("crates/cli/", "crates/server/"),
        ("crates/agent/", "crates/core/"),
        ("crates/paths/", "crates/graph/"),
        ("crates/paths/", "crates/enrich/"),
        ("ui/src/features/", "ui/src/lib/"),
    ] {
        call(from, to, 3);
    }
    for (name, _) in crates.iter().zip(0..) {
        call(
            &format!("crates/{name}/src/m"),
            &format!("crates/{name}/src/s"),
            2,
        );
    }
    let mut packages: BTreeSet<String> = crates.iter().map(|c| format!("crates/{c}")).collect();
    packages.insert("crates/paths".to_owned());
    packages.insert("ui".to_owned());
    packages.insert(String::new());
    (j, packages)
}

/// On a workspace like the real one, no area holds more than half the nodes,
/// none is named after a config file, and the areas roll up along the crate
/// tree: no crate is split between areas (#73).
#[test]
fn a_real_workspace_rolls_up_by_crate_into_balanced_areas() {
    let (json, packages) = real_workspace();
    let g = json.graph();
    let (tree, areas) = build(&g, &packages);
    assert_sound(&g, &tree, &areas);
    let total: u32 = areas.areas.iter().map(|a| a.size).sum();
    let n = areas.areas.len();
    assert!((MIN_AREAS..=MAX_AREAS).contains(&n), "{n} areas");
    for a in &areas.areas {
        assert!(
            a.size * 2 <= total,
            "{} holds {} of {total}",
            a.name,
            a.size
        );
        for word in ["tsconfig", "package", "Cargo", "ci", "json", "toml"] {
            assert!(
                !a.name.contains(word),
                "{} is named after a config file",
                a.name
            );
        }
    }
    for p in packages.iter().filter(|p| !p.is_empty()) {
        let id = HierarchyId::new(format!("pkg:{p}"));
        let owners: BTreeSet<&str> = tree
            .nodes_under(&id)
            .into_iter()
            .filter_map(|n| areas.area_of(n))
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(owners.len(), 1, "{p} is split over {owners:?}");
    }
    // The config files and the one-symbol feature go with the code beside them.
    let ui = areas
        .area_of(&NodeId::new("ui_src_lib_store_ts_0"))
        .unwrap();
    for n in [
        "ui_tsconfig_json",
        "ui_package_json",
        "ui_src_features_ask_Route_svelte_0",
    ] {
        assert_eq!(areas.area_of(&NodeId::new(n)).unwrap().id, ui.id, "{n}");
    }
    // Byte for byte the same whatever the input order.
    let first = dump(&areas);
    for seed in [3, 4] {
        assert_eq!(first, dump(&build(&json.shuffled(seed), &packages).1));
    }
}

/// Manifests and other code-free files at the root do not count towards the
/// areas the cut aims for: a crate with many of them still has its `src/`
/// opened into five to nine areas, and none of them is an area of its own.
#[test]
fn code_free_files_do_not_stop_the_cut() {
    let mut j = GraphJson::new();
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "README.md",
        "rustfmt.toml",
        "deny.toml",
        ".github/workflows/ci.yml",
        "docs/guide.md",
    ] {
        j.file(path, Some(90));
    }
    for d in 0..6u32 {
        for f in 0..3u32 {
            // One community: nothing in `src/` is impure enough to open.
            let path = format!("src/d{d}/f{f}.rs");
            let file = j.file(&path, Some(0));
            for k in 0..4 {
                let s = j.sym(&format!("d{d}f{f}s{k}"), "s()", &path, 2 + k, Some(0));
                j.edge(&file, &s, "contains", "EXTRACTED");
            }
        }
    }
    j.file("tests/it.rs", Some(7));
    let g = j.graph();
    let (tree, areas) = build(&g, &[String::new()].into());
    assert_sound(&g, &tree, &areas);
    let n = areas.areas.len();
    assert!(
        (MIN_AREAS..=MAX_AREAS).contains(&n),
        "{n} areas: {}",
        dump(&areas)
    );
    for a in &areas.areas {
        assert!(
            a.members
                .iter()
                .any(|m| m.as_str().contains("src/") || m.as_str().contains("tests")),
            "{} holds no code",
            a.name
        );
    }
}

/// A stray never pushes the group it joins past half the nodes while another
/// group could take it.
#[test]
fn a_stray_does_not_push_an_area_past_half() {
    let mut j = GraphJson::new();
    let mut add = |path: &str, syms: u32, community: u32| {
        let file = j.file(path, Some(community));
        for k in 0..syms {
            let s = j.sym(
                &format!("{}{k}", path.replace(['/', '.'], "_")),
                "s()",
                path,
                2 + k,
                Some(community),
            );
            j.edge(&file, &s, "contains", "EXTRACTED");
        }
    };
    // `big/core.rs` holds just under half; the stray sits beside it.
    add("big/core.rs", 104, 0);
    add("big/stray.rs", 4, 9);
    for (c, dir) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        for f in 0..4 {
            add(&format!("{dir}/f{f}.rs"), 4, c as u32 + 1);
        }
    }
    let g = j.graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_sound(&g, &tree, &areas);
    let total: u32 = areas.areas.iter().map(|a| a.size).sum();
    for a in &areas.areas {
        assert!(
            a.size * 2 <= total,
            "{} holds {} of {total}",
            a.name,
            a.size
        );
    }
}

/// A large tree of docs is never opened in place of the code.
#[test]
fn a_large_docs_tree_does_not_use_up_the_cut() {
    let mut j = GraphJson::new();
    for d in 0..6u32 {
        for f in 0..20u32 {
            let path = format!("docs/s{d}/p{f}.md");
            let file = j.file(&path, Some(90));
            let s = j.sym(&format!("doc{d}_{f}"), "Section", &path, 2, Some(90));
            j.edge(&file, &s, "contains", "EXTRACTED");
        }
    }
    for d in 0..10u32 {
        for f in 0..2u32 {
            j.file(&format!("src/m{d}/f{f}.rs"), Some(0));
        }
    }
    let g = j.graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_sound(&g, &tree, &areas);
    let n = areas.areas.len();
    assert!(
        (MIN_AREAS..=MAX_AREAS).contains(&n),
        "{n} areas: {}",
        dump(&areas)
    );
    // The docs are too large to fold into the little code there is.
    let total: u32 = areas.areas.iter().map(|a| a.size).sum();
    for a in &areas.areas {
        assert!(
            a.size * 2 <= total,
            "{} holds {} of {total}",
            a.name,
            a.size
        );
    }
}

/// A repository with no code at all (docs only) is still cut into areas.
#[test]
fn a_docs_only_repository_still_has_areas() {
    let mut j = GraphJson::new();
    for d in 0..6u32 {
        for f in 0..20u32 {
            j.file(&format!("docs/s{d}/p{f}.md"), Some(90));
        }
    }
    let g = j.graph();
    let (tree, areas) = build(&g, &BTreeSet::new());
    assert_sound(&g, &tree, &areas);
    let n = areas.areas.len();
    assert!((MIN_AREAS..=MAX_AREAS).contains(&n), "{n} areas");
}

/// A crate's manifest stays with its crate even when that crate is near
/// half the nodes.
#[test]
fn a_manifest_stays_with_its_crate_near_half() {
    let mut j = GraphJson::new();
    let mut add = |path: &str, syms: u32, community: u32| {
        let file = j.file(path, Some(community));
        for k in 0..syms {
            let s = j.sym(
                &format!("{}{k}", path.replace(['/', '.'], "_")),
                "s()",
                path,
                2 + k,
                Some(community),
            );
            j.edge(&file, &s, "contains", "EXTRACTED");
        }
    };
    add("crates/big/Cargo.toml", 3, 80);
    add("crates/big/src/lib.rs", 109, 0);
    for (c, name) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        add(&format!("crates/{name}/Cargo.toml"), 1, 81);
        for f in 0..4 {
            add(&format!("crates/{name}/src/f{f}.rs"), 4, c as u32 + 1);
        }
    }
    let g = j.graph();
    let packages: BTreeSet<String> = ["big", "a", "b", "c", "d", "e"]
        .iter()
        .map(|c| format!("crates/{c}"))
        .collect();
    let (tree, areas) = build(&g, &packages);
    assert_sound(&g, &tree, &areas);
    let lib = areas
        .area_of(&NodeId::new("crates_big_src_lib_rs0"))
        .unwrap();
    let manifest = areas
        .area_of(&NodeId::new("crates_big_Cargo_toml0"))
        .unwrap();
    assert_eq!(manifest.id, lib.id);
}
