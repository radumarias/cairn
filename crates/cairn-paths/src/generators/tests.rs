//! Tests of the generators on the saved fixture graphs: the properties that
//! must hold on every fixture, plain and enriched, and the Rust fixture's
//! paths in full.

use std::collections::{HashMap, HashSet};

use cairn_core::{HierarchyId, Node, NodeId, PathKind, SlotKind};
use cairn_graph::load::Graph;

use super::*;
use crate::areas::Areas;
use crate::hierarchy::Hierarchy;
use crate::order::is_dependency_in;
use crate::order::testing::{TREES, graph, repo, shuffled};

/// The graph, hierarchy and areas of one fixture, and its enriched nodes.
struct Fixture {
    name: &'static str,
    graph: Graph,
    tree: Hierarchy,
    areas: Areas,
    enriched: HashMap<NodeId, Node>,
    roots: cairn_graph::load::SourceRoots,
}

impl Fixture {
    fn load(name: &'static str, graph: Graph) -> Self {
        let tree = Hierarchy::build(&graph, Some(&repo(name)));
        let areas = Areas::build(&graph, &tree);
        let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
        cairn_enrich::enrich(
            &cairn_graph::load::SourceRoots::single(repo(name)),
            &mut nodes,
        );
        let enriched = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
        Self {
            name,
            graph,
            tree,
            areas,
            enriched,
            roots: cairn_graph::load::SourceRoots::single(repo(name)),
        }
    }

    /// A fixture system, loaded as the server loads one.
    fn system(name: &'static str, s: super::system_tests::SystemFixture) -> Self {
        Self {
            name,
            graph: s.graph,
            tree: s.tree,
            areas: s.areas,
            enriched: s.enriched,
            roots: s.roots,
        }
    }

    fn plain(&self) -> Vec<GeneratedPath> {
        Curriculum::new(&self.graph, &self.tree, &self.areas).paths()
    }

    fn enriched(&self) -> Vec<GeneratedPath> {
        let lookup = |id: &NodeId| self.enriched.get(id);
        Curriculum::new(&self.graph, &self.tree, &self.areas)
            .with_nodes(&lookup)
            .with_repo(&self.roots)
            .paths()
    }
}

fn fixtures() -> Vec<Fixture> {
    TREES.iter().map(|t| Fixture::load(t, graph(t))).collect()
}

/// Every step cites nodes that exist, code that exists, and a slot; ids are
/// unique across all paths; every step has its line of justification.
fn assert_cites(f: &Fixture, paths: &[GeneratedPath]) {
    let files: HashSet<&str> = f.graph.nodes().filter_map(|n| n.file.as_deref()).collect();
    let mut step_ids = HashSet::new();
    let mut path_ids = HashSet::new();
    for g in paths {
        let p = &g.path;
        assert!(path_ids.insert(p.id.clone()), "{}: path {}", f.name, p.id);
        assert!(!p.steps.is_empty(), "{}: {} is empty", f.name, p.id);
        assert_eq!(g.why.len(), p.steps.len());
        for (s, why) in p.steps.iter().zip(&g.why) {
            assert!(step_ids.insert(s.id.clone()), "{}: step {}", f.name, s.id);
            if p.kind == PathKind::AreaDeepDive {
                let file = s.source.as_ref().expect("a deep dive step shows its file");
                let item = HierarchyId::new(format!("file:{}", file.file));
                let want = deep_dive_step_id(&item);
                // In a system, named after the file's repository.
                let want = match f.graph.repo_of(&s.focus[0]) {
                    Some(r) => in_repo_id(r, &want),
                    None => want,
                };
                assert_eq!(s.id.as_str(), want);
            } else {
                assert!(s.id.as_str().starts_with(&format!("{}/", p.id)));
            }
            assert!(!s.title.is_empty() && !why.is_empty() && !why.contains('\n'));
            if f.tree.is_system() && p.id.as_str() == ORIENTATION_ID {
                assert!(
                    s.title.starts_with("The ") && s.title.ends_with(" repository"),
                    "{}: system orientation step title {:?}",
                    f.name,
                    s.title
                );
            } else if p.kind == PathKind::Orientation {
                assert!(
                    s.title.starts_with("The ") && s.title.ends_with(" area"),
                    "{}: orientation step title {:?}",
                    f.name,
                    s.title
                );
            }
            assert!(!s.focus.is_empty(), "{}: {} cites nothing", f.name, s.id);
            for n in &s.focus {
                let node = f.graph.node(n).unwrap_or_else(|| panic!("{}: {n}", f.name));
                assert!(node.file.is_some(), "{}: {n} is external", f.name);
            }
            if let Some(src) = &s.source {
                assert!(
                    files.contains(src.file.as_str()),
                    "{}: {}",
                    f.name,
                    src.file
                );
                assert!(1 <= src.span.start && src.span.start <= src.span.end);
            }
            assert!((1..=MAX_STEP_MINUTES).contains(&s.minutes));
            assert!(s.checkpoint.is_none());
            match s.slot.kind {
                SlotKind::Area => assert!(f.areas.get(&s.slot.id.as_str().into()).is_some()),
                SlotKind::Node => assert!(f.graph.node(&s.slot.id.as_str().into()).is_some()),
                SlotKind::Step => assert_eq!(s.slot.id, s.id.as_str()),
                SlotKind::PathIntro => panic!("a step never has an intro slot"),
            }
        }
    }
}

/// The unit a node falls in, as text.
type UnitOf<'a> = Box<dyn Fn(&NodeId) -> Option<String> + 'a>;

/// Whether two units share a cycle.
type SameCycle<'a> = Box<dyn Fn(&str, &str) -> bool + 'a>;

/// Nothing precedes a dependency outside its component: for each dependency
/// edge whose ends fall in two steps of a path, the target's step comes
/// first unless the generator's order puts the two in one cycle.
fn assert_ordered(f: &Fixture, c: &Curriculum<'_>, paths: &[GeneratedPath]) {
    let symbols = c.symbol_order();
    for g in paths {
        let p = &g.path;
        // Which unit each step is about, the unit of each node, and whether
        // two units share a component, per kind of path.
        let (step_unit, unit_of, cycle): (Vec<String>, UnitOf<'_>, SameCycle<'_>) = match p.kind {
            // The system's Orientation reads repositories, each after the
            // repositories it depends on.
            PathKind::Orientation if f.tree.is_system() && p.id.as_str() == ORIENTATION_ID => {
                let order = c.repo_order();
                let repo_of = |n: &NodeId| {
                    let item = f.tree.item_of_node(n)?;
                    f.tree.repo_of(&item.id).map(|r| r.id.clone())
                };
                let at: Vec<HierarchyId> = p
                    .steps
                    .iter()
                    .map(|s| repo_of(&s.focus[0]).unwrap())
                    .collect();
                let mut checked = 0;
                for e in f
                    .graph
                    .edges()
                    .filter(|e| crate::order::is_repo_dependency_in(&f.graph, e))
                {
                    let (Some(a), Some(b)) = (repo_of(&e.source), repo_of(&e.target)) else {
                        continue;
                    };
                    if a == b || order.same_component(&a, &b) {
                        continue;
                    }
                    let pa = at.iter().position(|x| *x == a).unwrap();
                    let pb = at.iter().position(|x| *x == b).unwrap();
                    assert!(pb < pa, "{}: {a} uses {b} but comes first", f.name);
                    checked += 1;
                }
                assert!(checked > 0, "{}: no edge between repositories", f.name);
                continue;
            }
            PathKind::Orientation => {
                let order = c.area_order().clone();
                (
                    p.steps.iter().map(|s| s.slot.id.clone()).collect(),
                    Box::new(|n| f.areas.area_of(n).map(|a| a.id.to_string())),
                    Box::new(move |a, b| order.same_component(&a.into(), &b.into())),
                )
            }
            PathKind::CoreAbstractions => (
                p.steps
                    .iter()
                    .map(|s| symbols.unit_of(&s.focus[0]).unwrap().to_string())
                    .collect(),
                Box::new(|n| symbols.unit_of(n).map(|u| u.to_string())),
                Box::new(|a, b| symbols.order().same_component(&a.into(), &b.into())),
            ),
            PathKind::AreaDeepDive => {
                let files = c.file_order();
                let ids: Vec<String> = p
                    .steps
                    .iter()
                    .map(|s| files.unit_of(&s.focus[0]).unwrap().to_string())
                    .collect();
                // The generator's own order of the area.
                // In a system the path id starts with the repository's name.
                let area_id = p.id.as_str().split_once("area-deep-dive/").unwrap().1;
                let area = f.areas.get(&area_id.into()).unwrap();
                let o = deep_dive::area_files_order(c, area);
                // Each step comes after the files it reaches through other
                // areas too.
                for (k, s) in ids.iter().enumerate() {
                    for d in o.depends_on(&s.as_str().into()) {
                        // Only a capped tour leaves a file out, and that
                        // file has no place.
                        let Some(at) = ids.iter().position(|x| x == d.as_str()) else {
                            assert!(o.len() > MAX_DEEP_DIVE_STEPS, "{}: {s} without {d}", p.id);
                            continue;
                        };
                        assert!(
                            at < k || o.same_component(&s.as_str().into(), d),
                            "{}: {s} before {d}",
                            p.id
                        );
                    }
                }
                (
                    ids,
                    Box::new(move |n| files.unit_of(n).map(|u| u.to_string())),
                    Box::new(move |a, b| o.same_component(&a.into(), &b.into())),
                )
            }
            // A request is read in call order, caller first: the opposite
            // of the learning order, so it is checked in its own tests.
            PathKind::FollowRequest => continue,
            other => panic!("not generated here: {other:?}"),
        };
        let pos: HashMap<&str, usize> = step_unit
            .iter()
            .enumerate()
            .map(|(i, u)| (u.as_str(), i))
            .collect();
        assert_eq!(pos.len(), step_unit.len(), "{}: one step per unit", p.id);
        for e in f.graph.edges().filter(|e| is_dependency_in(&f.graph, e)) {
            let (Some(a), Some(b)) = (unit_of(&e.source), unit_of(&e.target)) else {
                continue;
            };
            let (Some(&pa), Some(&pb)) = (pos.get(a.as_str()), pos.get(b.as_str())) else {
                continue;
            };
            if a != b && !cycle(&a, &b) {
                assert!(
                    pb < pa,
                    "{}: {} uses {b} ({}) but comes first",
                    f.name,
                    p.id,
                    e.relation
                );
            }
        }
    }
}

#[test]
fn every_fixture_has_sound_paths() {
    for f in fixtures() {
        let lookup = |id: &NodeId| f.enriched.get(id);
        let plain = Curriculum::new(&f.graph, &f.tree, &f.areas);
        let rich = Curriculum::new(&f.graph, &f.tree, &f.areas)
            .with_nodes(&lookup)
            .with_repo(&cairn_graph::load::SourceRoots::single(repo(f.name)));
        for c in [&plain, &rich] {
            let paths = c.paths();
            assert_cites(&f, &paths);
            assert_ordered(&f, c, &paths);
            let kinds: Vec<PathKind> = paths.iter().map(|g| g.path.kind).collect();
            assert_eq!(kinds[0], PathKind::Orientation, "{}", f.name);
            assert_eq!(kinds[1], PathKind::CoreAbstractions, "{}", f.name);
            assert_eq!(kinds[2], PathKind::FollowRequest, "{}", f.name);
            assert!(kinds[3..].iter().all(|k| *k == PathKind::AreaDeepDive));

            // Orientation: every area once, ten to fifteen minutes.
            let o = &paths[0].path;
            assert_eq!(o.steps.len(), f.areas.areas.len(), "{}", f.name);
            let total: u32 = o.steps.iter().map(|s| s.minutes).sum();
            assert!((10..=15).contains(&total), "{}: {total} minutes", f.name);

            // Core abstractions: three to eight, no test code.
            let core = &paths[1].path;
            assert!(
                (3..=MAX_CORE_STEPS).contains(&core.steps.len()),
                "{}",
                f.name
            );

            // Deep dives: every file of the hierarchy in at most one, and
            // in exactly one when no area is past the cap.
            let mut seen = HashSet::new();
            for g in &paths[3..] {
                assert!(g.path.steps.len() <= MAX_DEEP_DIVE_STEPS, "{}", g.path.id);
                for s in &g.path.steps {
                    let file = s.source.as_ref().map(|x| x.file.clone()).unwrap();
                    assert!(seen.insert(file.clone()), "{}: {file} twice", f.name);
                }
            }
            let all_files = f
                .tree
                .items()
                .filter(|i| i.level == cairn_core::HierarchyLevel::File)
                .count();
            let capped = f
                .areas
                .areas
                .iter()
                .any(|a| deep_dive::area_files_order(c, a).len() > MAX_DEEP_DIVE_STEPS);
            if capped {
                assert!(seen.len() < all_files, "{}", f.name);
            } else {
                assert_eq!(seen.len(), all_files, "{}", f.name);
            }
        }
        // Test code is never a core abstraction, enriched or not.
        for paths in [f.plain(), f.enriched()] {
            for s in &paths[1].path.steps {
                assert!(
                    !step::is_test(&f.graph, &f.enriched[&s.focus[0]]),
                    "{}: {}",
                    f.name,
                    s.id
                );
            }
        }
        // With the repository, a deep dive shows each file to its last line.
        for g in &f.enriched()[3..] {
            for s in &g.path.steps {
                let src = s.source.as_ref().unwrap();
                let text = std::fs::read_to_string(repo(f.name).join(&src.file)).unwrap();
                let lines = text.lines().count().max(1) as u32;
                assert_eq!(
                    src.span,
                    cairn_core::Span {
                        start: 1,
                        end: lines
                    },
                    "{}",
                    src.file
                );
            }
        }
    }
}

#[test]
fn paths_are_identical_across_runs_and_input_orders() {
    for f in fixtures() {
        let want = f.plain();
        assert_eq!(want, f.plain(), "{}", f.name);
        assert_eq!(f.enriched(), f.enriched(), "{}", f.name);
        for seed in 1..=8 {
            let other = Fixture::load(f.name, shuffled(f.name, seed));
            assert_eq!(want, other.plain(), "{} seed {seed}", f.name);
            assert_eq!(f.enriched(), other.enriched(), "{} seed {seed}", f.name);
        }
    }
}

#[test]
fn a_test_helper_is_never_a_core_abstraction() {
    use crate::hierarchy::testing::GraphJson;
    let mut j = GraphJson::new();
    let lib = j.file("src/store.py", Some(0));
    let tests = j.file("tests/test_store.py", Some(1));
    let helpers = j.file("tests/helpers.py", Some(1));
    let store = j.sym("store_store", "Store", "src/store.py", 1, Some(0));
    j.edge(&lib, &store, "contains", "EXTRACTED");
    let helper = j.sym(
        "helpers_make_store",
        "make_store()",
        "tests/helpers.py",
        1,
        Some(1),
    );
    j.edge(&helpers, &helper, "contains", "EXTRACTED");
    j.edge(&helper, &store, "calls", "EXTRACTED");
    for k in 0..6 {
        let t = j.sym(
            &format!("t{k}"),
            &format!("test_{k}()"),
            "tests/test_store.py",
            k + 1,
            Some(1),
        );
        j.edge(&tests, &t, "contains", "EXTRACTED");
        j.edge(&t, &helper, "calls", "EXTRACTED");
    }
    // Production code that uses the store, so it is a hub for real.
    let app = j.file("src/app.py", Some(0));
    let main = j.sym("app_main", "main()", "src/app.py", 1, Some(0));
    j.edge(&app, &main, "contains", "EXTRACTED");
    j.edge(&main, &store, "calls", "EXTRACTED");
    let g = j.graph();
    let tree = Hierarchy::build(&g, None);
    let areas = Areas::build(&g, &tree);
    let core = Curriculum::new(&g, &tree, &areas).core_abstractions();
    let ids: Vec<&str> = core
        .path
        .steps
        .iter()
        .map(|s| s.focus[0].as_str())
        .collect();
    assert_eq!(ids, ["store_store"]);
    assert!(
        core.why[0].starts_with("Used directly by 1 symbol,"),
        "{}",
        core.why[0]
    );
}

#[test]
fn an_unknown_area_has_no_deep_dive() {
    let f = Fixture::load("rust-notes", graph("rust-notes"));
    let c = Curriculum::new(&f.graph, &f.tree, &f.areas);
    assert!(c.area_deep_dive(&"area:nowhere".into()).is_none());
}

#[test]
fn the_registry_lists_follow_request_as_implemented() {
    let kinds: Vec<_> = GENERATORS.iter().map(|g| (g.kind, g.implemented)).collect();
    assert_eq!(
        kinds,
        [
            (PathKind::Orientation, true),
            (PathKind::CoreAbstractions, true),
            (PathKind::FollowRequest, true),
            (PathKind::AreaDeepDive, true),
            (PathKind::Task, false),
        ]
    );
}

#[test]
fn an_empty_graph_has_no_path() {
    let g = cairn_graph::load::parse_graph(
        br#"{"directed":false,"multigraph":false,"graph":{"schema_version":1},"nodes":[],"links":[]}"#,
    )
    .unwrap();
    let tree = Hierarchy::build(&g, None);
    let areas = Areas::build(&g, &tree);
    assert!(Curriculum::new(&g, &tree, &areas).paths().is_empty());
}

/// Renders paths as text: one line per step with its justification.
fn render(paths: &[GeneratedPath]) -> String {
    let mut out = String::new();
    for g in paths {
        out.push_str(&format!("# {} ({})\n", g.path.title, g.path.id));
        for (i, (s, why)) in g.path.steps.iter().zip(&g.why).enumerate() {
            let src = s
                .source
                .as_ref()
                .map(|x| format!("{}:{}-{}", x.file, x.span.start, x.span.end))
                .unwrap_or_default();
            out.push_str(&format!(
                "{}. {} [{}] {} min, {src}: {why}\n",
                i + 1,
                s.title,
                s.focus
                    .iter()
                    .map(|n| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                s.minutes,
            ));
        }
    }
    out
}

#[test]
fn rust_notes_core_abstractions() {
    let f = Fixture::load("rust-notes", graph("rust-notes"));
    let paths = f.enriched();
    let core = &paths[1].path;
    let ids: Vec<&str> = core.steps.iter().map(|s| s.focus[0].as_str()).collect();
    println!("{}", render(&paths));
    let at = |id: &str| {
        ids.iter()
            .position(|x| *x == id)
            .unwrap_or_else(|| panic!("{id} in {ids:?}"))
    };
    // The error, request and response types come before the functions that
    // use them, the service before the handler that calls it, and the call
    // chain reads from its leaf up.
    for user in [
        "src_handler_create_note",
        "src_router_dispatch",
        "src_app_handle_request",
    ] {
        assert!(at("src_error_noteserror") < at(user), "{user}");
        assert!(at("src_model_request") < at(user), "{user}");
    }
    assert!(at("src_service_noteservice") < at("src_handler_create_note"));
    assert!(at("src_handler_create_note") < at("src_router_dispatch"));
    assert!(at("src_router_dispatch") < at("src_app_handle_request"));
    assert!(ids.contains(&"src_model_note"));
    // No test code, and the error type is shown with its `impl` blocks.
    assert!(!ids.iter().any(|i| i.starts_with("tests_")));
    let error = &core.steps[at("src_error_noteserror")];
    assert_eq!(error.source.as_ref().unwrap().span.start, 4);
    assert!(error.source.as_ref().unwrap().span.end > 10);
}

/// A big area's deep dive stops at the cap, names as shown before a step
/// or read with it only files the tour shows, and its last line counts the
/// files left to the canvas so that they add up to the area (#114).
#[test]
fn a_capped_deep_dive_names_only_the_files_it_shows() {
    use crate::hierarchy::testing::{synthetic_flat, synthetic_workspace};
    let mut capped = 0;
    for g in (1..=4).flat_map(|s| [synthetic_workspace(s).graph(), synthetic_flat(s).graph()]) {
        let tree = Hierarchy::build(&g, None);
        let areas = Areas::build(&g, &tree);
        let c = Curriculum::new(&g, &tree, &areas);
        for area in &areas.areas {
            let o = deep_dive::area_files_order(&c, area);
            let Some(dive) = c.area_deep_dive(&area.id) else {
                continue;
            };
            let steps = &dive.path.steps;
            assert!(steps.len() <= MAX_DEEP_DIVE_STEPS);
            if o.len() <= MAX_DEEP_DIVE_STEPS {
                assert!(
                    dive.why.iter().all(|w| !w.contains("canvas")),
                    "{:?}",
                    dive.why
                );
                continue;
            }
            capped += 1;
            let shown: HashSet<String> = steps
                .iter()
                .map(|s| s.source.as_ref().unwrap().file.clone())
                .collect();
            let all: Vec<String> = o
                .entries()
                .iter()
                .map(|e| e.id.as_str().strip_prefix("file:").unwrap().to_owned())
                .collect();
            for why in &dive.why {
                for f in all.iter().filter(|f| !shown.contains(*f)) {
                    assert!(!why.contains(f.as_str()), "{f} is not shown: {why}");
                }
            }
            let last = dive.why.last().unwrap();
            let want = match o.len() - steps.len() {
                1 => "the other 1 file of this area is on the canvas.".to_owned(),
                n => format!("the other {n} files of this area are on the canvas."),
            };
            assert!(last.ends_with(&want), "{last}");
        }
    }
    assert!(capped > 0, "no synthetic area is past the cap");
}

#[test]
fn a_whole_file_of_a_member_is_counted_under_its_own_root() {
    use cairn_graph::load::{SourceRoots, SystemMember, load_system_graph};
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let dir = fixtures.join("graphs/system-notes/0.9.128");
    let members: Vec<SystemMember> = ["core", "cli"]
        .iter()
        .map(|m| SystemMember {
            name: (*m).into(),
            out_dir: dir.join(m),
        })
        .collect();
    let graph = load_system_graph(&dir.join("merged-graph.json"), &members).unwrap();
    let tree = Hierarchy::build(&graph, None);
    let areas = Areas::build(&graph, &tree);
    // The members' directories are `notes-core` and `notes-cli`.
    let repos = fixtures.join("repos/system-notes");
    let roots = SourceRoots::system([
        ("core", repos.join("notes-core")),
        ("cli", repos.join("notes-cli")),
    ]);
    let lines = |f: &str| {
        let text = std::fs::read_to_string(repos.join(f)).unwrap();
        u32::try_from(text.lines().count()).unwrap()
    };
    let c = Curriculum::new(&graph, &tree, &areas).with_repo(&roots);
    let lib = lines("notes-core/src/lib.rs");
    assert_eq!(c.file_lines("core/src/lib.rs"), Some(lib));
    assert_eq!(
        c.file_lines("cli/src/main.rs"),
        Some(lines("notes-cli/src/main.rs"))
    );
    assert_ne!(
        c.file_lines("core/src/validate.rs"),
        c.file_lines("cli/src/validate.rs")
    );
    // A whole-file step of `core/src/lib.rs` covers the whole file.
    let steps: Vec<_> = c
        .paths()
        .into_iter()
        .flat_map(|g| g.path.steps)
        .flat_map(|s| s.source)
        .filter(|s| s.file == "core/src/lib.rs" && s.span.start == 1)
        .collect();
    assert!(!steps.is_empty());
    assert!(steps.iter().any(|s| s.span.end == lib), "{steps:?}");
    // With one root at the system's parent directory nothing is counted.
    let wrong = Curriculum::new(&graph, &tree, &areas).with_repo(&SourceRoots::single(&repos));
    assert_eq!(wrong.file_lines("core/src/lib.rs"), None);
}

#[test]
fn every_fixture_system_has_sound_paths() {
    use super::system_tests::{NOTES, SystemFixture};
    for f in [
        Fixture::system("system-notes", SystemFixture::notes(&NOTES)),
        Fixture::system("system-shapes", SystemFixture::shapes()),
    ] {
        let lookup = |id: &NodeId| f.enriched.get(id);
        let plain = Curriculum::new(&f.graph, &f.tree, &f.areas);
        let rich = Curriculum::new(&f.graph, &f.tree, &f.areas)
            .with_nodes(&lookup)
            .with_repo(&f.roots);
        for c in [&plain, &rich] {
            let paths = c.paths();
            assert_cites(&f, &paths);
            assert_ordered(&f, c, &paths);
            // The system's Orientation first: every repository once.
            assert_eq!(paths[0].path.id.as_str(), ORIENTATION_ID);
            assert_eq!(
                paths[0].path.steps.len(),
                f.tree.repos().len(),
                "{}",
                f.name
            );
            // Each repository's Orientation tours its own areas, and every
            // area is toured once in all.
            let mut toured = HashSet::new();
            for g in paths[1..]
                .iter()
                .filter(|g| g.path.kind == PathKind::Orientation)
            {
                let total: u32 = g.path.steps.iter().map(|s| s.minutes).sum();
                assert!((10..=15).contains(&total), "{}: {total} minutes", g.path.id);
                for s in &g.path.steps {
                    assert!(toured.insert(s.slot.id.clone()), "{}", s.slot.id);
                }
            }
            assert_eq!(toured.len(), f.areas.areas.len(), "{}", f.name);
            // Every file in exactly one deep dive (the fixtures are small).
            let mut seen = HashSet::new();
            for g in paths
                .iter()
                .filter(|g| g.path.kind == PathKind::AreaDeepDive)
            {
                for s in &g.path.steps {
                    let file = s.source.as_ref().map(|x| x.file.clone()).unwrap();
                    assert!(seen.insert(file.clone()), "{}: {file} twice", f.name);
                }
            }
            let all_files = f
                .tree
                .items()
                .filter(|i| i.level == cairn_core::HierarchyLevel::File)
                .count();
            assert_eq!(seen.len(), all_files, "{}", f.name);
            // No step focuses on test code in Core abstractions.
            for g in paths
                .iter()
                .filter(|g| g.path.kind == PathKind::CoreAbstractions)
            {
                for s in &g.path.steps {
                    assert!(
                        !step::is_test(&f.graph, &f.enriched[&s.focus[0]]),
                        "{}",
                        s.id
                    );
                }
            }
        }
    }
}
