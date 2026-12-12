//! The areas of a system: each repository's own, never one across two.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use cairn_core::{AreaId, Confidence, Edge, HierarchyId, NodeId, Relation};
use cairn_graph::load::{Graph, SourceRoots};

use super::*;
use crate::hierarchy::testing::{
    GraphJson, SystemJson, fixture, rust_notes, synthetic_system, synthetic_workspace, system_notes,
};
use crate::hierarchy::{ROOT_ID, ROOT_PACKAGE_ID, SYSTEM_ID, repo_item_id};

const CRATES: [&str; 8] = [
    "core", "http", "routing", "extract", "macros", "cli", "store", "testing",
];

/// A root on disk for each member, with a `Cargo.toml` in each crate of a
/// synthetic workspace, so packages are found as they are on a real disk.
fn roots_on_disk(dir: &Path, members: &[&str]) -> SourceRoots {
    for m in members {
        for c in CRATES {
            let p = dir.join(format!("checkout-{m}/crates/{c}"));
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("Cargo.toml"), "").unwrap();
        }
    }
    SourceRoots::system(
        members
            .iter()
            .map(|m| (*m, dir.join(format!("checkout-{m}")))),
    )
}

/// The acceptance criteria on any system: every code node in exactly one
/// area, no area across two repositories, ids unique across the system,
/// names unique within a repository, areas listed by repository.
fn assert_system_sound(g: &Graph, tree: &Hierarchy, areas: &Areas) {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut owner: HashMap<&NodeId, &AreaId> = HashMap::new();
    for area in &areas.areas {
        assert!(ids.insert(&area.id), "duplicate id {}", area.id);
        let repo = areas.repo_of(&area.id).expect("an area has a repository");
        assert!(
            names.insert((repo, &area.name)),
            "{} twice in {repo}",
            area.name
        );
        assert!(!area.name.contains("Community"), "{}", area.name);
        assert!((0.0..=1.0).contains(&area.cohesion));
        let mut size = 0;
        for m in &area.members {
            assert_eq!(
                tree.repo_of(m).map(|r| &r.id),
                Some(repo),
                "{m} of {} is outside {repo}",
                area.id
            );
            for n in tree.nodes_under(m) {
                assert!(owner.insert(n, &area.id).is_none(), "{n} in two areas");
                assert_eq!(g.repo_of(n).map(repo_item_id).as_ref(), Some(repo));
                size += 1;
            }
        }
        assert_eq!(area.size, size);
        for h in &area.hubs {
            assert_eq!(owner.get(h), Some(&&area.id), "hub {h} outside {}", area.id);
        }
    }
    for node in g.nodes() {
        let in_tree = tree.item_of_node(&node.id).is_some();
        assert_eq!(owner.contains_key(&node.id), in_tree, "{}", node.id);
        assert_eq!(
            areas.area_of(&node.id).map(|a| &a.id),
            owner.get(&node.id).copied()
        );
    }
    // Listed by repository, in the order of the root's children, largest
    // first inside each; `in_repo` gives the same runs.
    let mut listed = Vec::new();
    for repo in tree.repos() {
        let run: Vec<&Area> = areas.in_repo(&repo.id).collect();
        assert!(run.windows(2).all(|w| w[0].size >= w[1].size));
        listed.extend(run.into_iter().map(|a| a.id.clone()));
    }
    assert_eq!(
        listed,
        areas.areas.iter().map(|a| a.id.clone()).collect::<Vec<_>>()
    );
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
}

#[test]
fn system_notes_has_the_areas_of_each_repository() {
    let mut g = system_notes(&["core", "cli"]);
    // An edge between the repositories, as Cairn adds after the merge.
    g.add_inferred_edges([Edge {
        source: NodeId::new("cli::src_main_main"),
        target: NodeId::new("core::src_lib_create_note"),
        relation: Relation::new("calls"),
        confidence: Confidence::Inferred,
        score: None,
        file: None,
        line: None,
        context: None,
    }]);
    let roots = SourceRoots::system([
        ("core", fixture("repos/system-notes/notes-core")),
        ("cli", fixture("repos/system-notes/notes-cli")),
    ]);
    let tree = Hierarchy::build_system(&g, "notes", Some(&roots));
    let areas = Areas::build(&g, &tree);
    assert_system_sound(&g, &tree, &areas);
    for repo in ["repo:cli", "repo:core"] {
        let n = areas.in_repo(&HierarchyId::new(repo)).count();
        assert!((1..=MAX_AREAS).contains(&n), "{repo}: {n}");
    }
    // `check_title` and `check_args` sit in two areas, one per repository.
    let core = areas
        .area_of(&NodeId::new("core::src_validate_check_title"))
        .unwrap();
    let cli = areas
        .area_of(&NodeId::new("cli::src_validate_check_args"))
        .unwrap();
    assert_ne!(core.id, cli.id);
    assert_eq!(areas.repo_of(&core.id).unwrap().as_str(), "repo:core");
    assert_eq!(areas.repo_of(&cli.id).unwrap().as_str(), "repo:cli");
    // The edge between the repositories is a link between their areas.
    let from = areas.area_of(&NodeId::new("cli::src_main_main")).unwrap();
    let to = areas
        .area_of(&NodeId::new("core::src_lib_create_note"))
        .unwrap();
    assert!(
        areas
            .links
            .iter()
            .any(|l| l.source == from.id && l.target == to.id && l.relation.as_str() == "calls")
    );
    // Ids are the system's: no id of one repository alone.
    for a in &areas.areas {
        assert!(
            a.id.as_str().contains("cli/")
                || a.id.as_str().contains("core/")
                || a.id.as_str().contains("repo:"),
            "{}",
            a.id
        );
    }
    assert!(areas.repo_of(&AreaId::new("area:nope")).is_none());
}

/// An id of a repository alone as it reads for the member `name`.
fn prefixed(name: &str, id: &str) -> String {
    if let Some(item) = id.strip_prefix("area:") {
        return format!("area:{}", prefixed(name, item));
    }
    if id == ROOT_ID {
        return format!("repo:{name}");
    }
    if id == ROOT_PACKAGE_ID {
        return format!("pkg:{name}");
    }
    let (kind, rest) = id.split_once(':').unwrap();
    if kind == "sym" {
        format!("sym:{name}::{rest}")
    } else {
        format!("{kind}:{name}/{rest}")
    }
}

#[test]
fn a_repository_has_the_areas_it_has_alone() {
    for seed in [1, 2, 42] {
        // No edge between the repositories: the areas of each, cohesion and
        // hubs included, are those it has when served alone, under its prefix.
        let mut system = synthetic_system(seed);
        system.links.clear();
        let dir = tempfile::tempdir().unwrap();
        let g = system.graph_in(dir.path());
        let roots = roots_on_disk(dir.path(), &["web", "api", "notes"]);
        let tree = Hierarchy::build_system(&g, "sys", Some(&roots));
        let areas = Areas::build(&g, &tree);
        assert_system_sound(&g, &tree, &areas);

        let packages: BTreeSet<String> = CRATES.iter().map(|c| format!("crates/{c}")).collect();
        let alone_of = |json: GraphJson, packages: &BTreeSet<String>| {
            let g = json.graph();
            let tree = Hierarchy::build_with_packages(&g, "alone", packages);
            Areas::build(&g, &tree)
        };
        for (name, alone) in [
            ("web", alone_of(synthetic_workspace(seed), &packages)),
            (
                "api",
                alone_of(synthetic_workspace(seed.wrapping_add(7)), &packages),
            ),
            ("notes", alone_of(rust_notes(), &BTreeSet::new())),
        ] {
            let inside: Vec<&Area> = areas.in_repo(&repo_item_id(name)).collect();
            if name != "notes" {
                assert!(
                    (MIN_AREAS..=MAX_AREAS).contains(&inside.len()),
                    "seed {seed} {name}: {}",
                    inside.len()
                );
            }
            assert_eq!(inside.len(), alone.areas.len(), "seed {seed} {name}");
            for (s, a) in inside.iter().zip(&alone.areas) {
                assert_eq!(s.id.as_str(), prefixed(name, a.id.as_str()));
                assert_eq!(s.name, a.name, "seed {seed} {name}");
                assert_eq!(s.size, a.size);
                assert_eq!(
                    s.members
                        .iter()
                        .map(|m| m.as_str().to_owned())
                        .collect::<Vec<_>>(),
                    a.members
                        .iter()
                        .map(|m| prefixed(name, m.as_str()))
                        .collect::<Vec<_>>()
                );
                assert_eq!(s.cohesion, a.cohesion);
                assert_eq!(
                    s.hubs
                        .iter()
                        .map(|h| h.as_str().to_owned())
                        .collect::<Vec<_>>(),
                    a.hubs
                        .iter()
                        .map(|h| format!("{name}::{h}"))
                        .collect::<Vec<_>>()
                );
            }
        }
        // Two repositories with the same code have areas of the same names:
        // names are unique within a repository only.
        let web: BTreeSet<&str> = areas
            .in_repo(&repo_item_id("web"))
            .map(|a| a.name.as_str())
            .collect();
        let again = synthetic_system(seed);
        let mut twin = SystemJson::new(vec![
            ("one", again.repos[0].1.clone()),
            ("two", again.repos[0].1.clone()),
        ]);
        twin.links.clear();
        let dir = tempfile::tempdir().unwrap();
        let tg = twin.graph_in(dir.path());
        let troots = roots_on_disk(dir.path(), &["one", "two"]);
        let ttree = Hierarchy::build_system(&tg, "twins", Some(&troots));
        let tareas = Areas::build(&tg, &ttree);
        assert_system_sound(&tg, &ttree, &tareas);
        let one: BTreeSet<&str> = tareas
            .in_repo(&repo_item_id("one"))
            .map(|a| a.name.as_str())
            .collect();
        let two: BTreeSet<&str> = tareas
            .in_repo(&repo_item_id("two"))
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(one, web);
        assert_eq!(one, two);
    }
}

#[test]
fn edges_that_leave_a_repository_leave_the_area_and_change_no_member() {
    let mut system = synthetic_system(3);
    let links = std::mem::take(&mut system.links);
    let dir = tempfile::tempdir().unwrap();
    let roots = roots_on_disk(dir.path(), &["web", "api", "notes"]);
    let without = system.graph_in(dir.path());
    let quiet_tree = Hierarchy::build_system(&without, "sys", Some(&roots));
    let quiet = Areas::build(&without, &quiet_tree);
    // Many edges out of one area of `notes`, into `web`.
    system.links = links;
    for target in [
        "web::crates_core_src_lib_rs_s0",
        "web::crates_http_src_lib_rs_s0",
    ] {
        for source in [
            "notes::store_memorystore_save",
            "notes::store_memorystore_load",
        ] {
            system.edge(source, target, "calls", "INFERRED");
        }
    }
    let with = system.graph_in(dir.path());
    let tree = Hierarchy::build_system(&with, "sys", Some(&roots));
    let busy = Areas::build(&with, &tree);
    assert_system_sound(&with, &tree, &busy);
    let members = |a: &Areas| {
        a.areas
            .iter()
            .map(|x| (x.id.clone(), x.name.clone(), x.members.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(members(&quiet), members(&busy), "the cut is per repository");
    let store = NodeId::new("notes::store_memorystore_save");
    let before = quiet.area_of(&store).unwrap();
    let after = busy.area_of(&store).unwrap();
    assert_eq!(before.id, after.id);
    assert!(
        after.cohesion < before.cohesion,
        "{} then {}",
        before.cohesion,
        after.cohesion
    );
    // And they are links between areas of two repositories.
    assert!(busy.links.iter().any(|l| l.source == after.id
        && busy.repo_of(&l.target).map(HierarchyId::as_str) == Some("repo:web")));
}

fn dump(areas: &Areas) -> String {
    let repos: Vec<_> = areas
        .areas
        .iter()
        .map(|a| areas.repo_of(&a.id).cloned())
        .collect();
    serde_json::to_string(&(&areas.areas, &areas.links, repos)).unwrap()
}

#[test]
fn system_areas_do_not_depend_on_input_or_member_order() {
    for seed in [4, 9] {
        let system = synthetic_system(seed);
        let dir = tempfile::tempdir().unwrap();
        let roots = roots_on_disk(dir.path(), &["web", "api", "notes"]);
        let g = system.graph_in(dir.path());
        let tree = Hierarchy::build_system(&g, "sys", Some(&roots));
        let want = dump(&Areas::build(&g, &tree));
        let reversed = roots_on_disk(dir.path(), &["notes", "api", "web"]);
        for shuffle in 0..3u64 {
            let other = system.shuffled(seed * 13 + shuffle).graph_in(dir.path());
            let t = Hierarchy::build_system(&other, "sys", Some(&reversed));
            assert_eq!(
                dump(&Areas::build(&other, &t)),
                want,
                "seed {seed}/{shuffle}"
            );
            let mixed = system.interleaved_graph_in(dir.path(), seed * 7 + shuffle);
            let t = Hierarchy::build_system(&mixed, "sys", Some(&roots));
            assert_eq!(
                dump(&Areas::build(&mixed, &t)),
                want,
                "seed {seed}/{shuffle}"
            );
        }
    }
}

#[test]
fn a_member_with_little_or_no_code() {
    let mut tiny = GraphJson::new();
    tiny.file("main.py", Some(0));
    let mut big = GraphJson::new();
    for f in ["a", "b", "c"] {
        big.file(&format!("src/{f}.rs"), Some(0));
    }
    let system = SystemJson::new(vec![("tiny", tiny), ("big", big)]);
    let dir = tempfile::tempdir().unwrap();
    let g = system.graph_in(dir.path());
    let empty = tempfile::tempdir().unwrap();
    let roots = SourceRoots::system([
        ("tiny", dir.path().join("t")),
        ("big", dir.path().join("b")),
        ("empty", empty.path().to_path_buf()),
    ]);
    let tree = Hierarchy::build_system(&g, "sys", Some(&roots));
    let areas = Areas::build(&g, &tree);
    assert_system_sound(&g, &tree, &areas);
    assert_eq!(areas.in_repo(&repo_item_id("tiny")).count(), 1);
    assert_eq!(areas.in_repo(&repo_item_id("big")).count(), 3);
    assert_eq!(areas.in_repo(&repo_item_id("empty")).count(), 0);
    // An empty system has no area.
    let mut bare = SystemJson::new(vec![]);
    bare.external("vec", "Vec");
    let g = bare.graph_in(dir.path());
    let tree = Hierarchy::build_system(&g, "sys", Some(&roots));
    assert!(Areas::build(&g, &tree).areas.is_empty());
    assert_eq!(tree.root().id.as_str(), SYSTEM_ID);
}
