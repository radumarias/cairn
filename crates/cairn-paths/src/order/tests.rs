//! Tests of the learning order on the saved fixture graphs.

use std::collections::HashSet;

use cairn_core::{HierarchyId, HierarchyLevel, NodeId};
use cairn_graph::load::Graph;

use super::testing::{TREES, graph, repo, shuffled};
use super::*;
use crate::areas::Areas;
use crate::hierarchy::Hierarchy;

/// Every dependency between two units in different components points
/// backwards in the order, and its target's layer is lower.
fn assert_respects(g: &Graph, order: &LearningOrder) {
    let o = order.order();
    let mut checked = 0;
    for e in g.edges().filter(|e| is_dependency(e)) {
        let (Some(a), Some(b)) = (order.unit_of(&e.source), order.unit_of(&e.target)) else {
            continue;
        };
        if a == b || o.same_component(a, b) {
            continue;
        }
        assert!(
            o.position(b) < o.position(a),
            "{a} depends on {b} but is read first"
        );
        assert!(o.get(b).unwrap().layer < o.get(a).unwrap().layer);
        assert!(o.depends_on(a).contains(&b) && o.dependents(b).contains(&a));
        checked += 1;
    }
    assert!(checked > 0, "the fixture has dependencies to check");
}

#[test]
fn every_fixture_reads_dependencies_first() {
    for tree_name in TREES {
        let g = graph(tree_name);
        let tree = Hierarchy::build(&g, Some(&repo(tree_name)));
        for granularity in [Granularity::File, Granularity::Symbol] {
            let order = LearningOrder::build(&g, &tree, granularity);
            assert_respects(&g, &order);

            // Every unit once; components contiguous; ranks sum to 1.
            let level = |id: &HierarchyId| tree.get(id).unwrap().level;
            let ids: HashSet<_> = order.order().entries().iter().map(|e| &e.id).collect();
            assert_eq!(ids.len(), order.order().len());
            for id in &ids {
                let want = match granularity {
                    Granularity::File => HierarchyLevel::File,
                    Granularity::Symbol => HierarchyLevel::Symbol,
                };
                assert_eq!(level(id), want, "{tree_name}: {id}");
            }
            let comps: Vec<usize> = order
                .order()
                .entries()
                .iter()
                .map(|e| e.component)
                .collect();
            assert!(comps.windows(2).all(|w| w[0] <= w[1] && w[1] <= w[0] + 1));
            let sum: f64 = order.order().entries().iter().map(|e| e.rank).sum();
            assert!((sum - 1.0).abs() < 1e-9, "{tree_name}: ranks sum to {sum}");

            // Every code node has a unit at file level.
            if granularity == Granularity::File {
                for n in g.nodes() {
                    if tree.item_of_node(&n.id).is_some() {
                        assert!(order.unit_of(&n.id).is_some(), "{tree_name}: {}", n.id);
                    }
                }
            }
        }
    }
}

#[test]
fn every_fixture_orders_its_areas() {
    for tree_name in TREES {
        let g = graph(tree_name);
        let tree = Hierarchy::build(&g, Some(&repo(tree_name)));
        let areas = Areas::build(&g, &tree);
        let order = area_order(&g, &areas);
        assert_eq!(order.len(), areas.areas.len());
        for e in g.edges().filter(|e| is_dependency(e)) {
            let (Some(a), Some(b)) = (areas.area_of(&e.source), areas.area_of(&e.target)) else {
                continue;
            };
            if a.id != b.id && !order.same_component(&a.id, &b.id) {
                assert!(order.position(&b.id) < order.position(&a.id));
            }
        }
    }
}

#[test]
fn the_order_is_the_same_whatever_the_input_order() {
    for tree_name in TREES {
        let g = graph(tree_name);
        let tree = Hierarchy::build(&g, Some(&repo(tree_name)));
        let areas = Areas::build(&g, &tree);
        for granularity in [Granularity::File, Granularity::Symbol] {
            let want = LearningOrder::build(&g, &tree, granularity);
            assert_eq!(want, LearningOrder::build(&g, &tree, granularity));
            for seed in 1..=8 {
                let s = shuffled(tree_name, seed);
                let t = Hierarchy::build(&s, Some(&repo(tree_name)));
                assert_eq!(
                    want,
                    LearningOrder::build(&s, &t, granularity),
                    "{tree_name} seed {seed}"
                );
                let a = Areas::build(&s, &t);
                assert_eq!(area_order(&g, &areas), area_order(&s, &a));
            }
        }
    }
}

#[test]
fn rust_notes_files_read_from_the_model_up() {
    let g = graph("rust-notes");
    let tree = Hierarchy::build(&g, Some(&repo("rust-notes")));
    let order = LearningOrder::build(&g, &tree, Granularity::File);
    let pos = |f: &str| {
        order
            .position_of_node(&NodeId::new(f))
            .unwrap_or_else(|| panic!("{f} has a unit"))
    };
    // error.rs and model.rs are used by nearly everything and use nothing.
    for user in [
        "src_store",
        "src_service",
        "src_handler",
        "src_router",
        "src_app",
    ] {
        assert!(pos("src_error") < pos(user), "error.rs before {user}");
        assert!(pos("src_model") < pos(user), "model.rs before {user}");
    }
    // The request chain, bottom up.
    assert!(pos("src_store") < pos("src_service"));
    assert!(pos("src_handler") < pos("src_router"));
    assert!(pos("src_router") < pos("src_app"));
    // A method's node lifts to its type's unit at symbol level.
    let symbols = LearningOrder::build(&g, &tree, Granularity::Symbol);
    assert_eq!(
        symbols.unit_of(&NodeId::new("src_store_memorystore_save")),
        Some(&HierarchyId::new("sym:src_store_memorystore"))
    );
    assert_eq!(symbols.unit_of(&NodeId::new("src_store")), None);
    assert_eq!(symbols.unit_of(&NodeId::new("btreemap")), None);
}

#[test]
fn which_relations_are_dependencies() {
    use cairn_core::{Confidence, Edge, Relation};
    let scored = |relation: &str, confidence, score| Edge {
        source: NodeId::new("a"),
        target: NodeId::new("b"),
        relation: Relation::new(relation),
        confidence,
        score,
        file: None,
        line: None,
        context: None,
    };
    let edge = |relation: &str, confidence| scored(relation, confidence, None);
    assert!(is_dependency(&scored(
        "calls",
        Confidence::Inferred,
        Some(0.85)
    )));
    assert!(is_dependency(&scored(
        "calls",
        Confidence::Inferred,
        Some(0.8)
    )));
    assert!(!is_dependency(&scored(
        "calls",
        Confidence::Inferred,
        Some(0.5)
    )));
    assert!(is_dependency(&scored(
        "calls",
        Confidence::Extracted,
        Some(0.1)
    )));
    for r in DEPENDENCY_RELATIONS {
        assert!(is_dependency(&edge(r, Confidence::Extracted)));
        assert!(is_dependency(&edge(r, Confidence::Inferred)));
        assert!(!is_dependency(&edge(r, Confidence::Ambiguous)));
    }
    for r in [
        "contains",
        "method",
        "case_of",
        "rationale_for",
        "something_new",
        Relation::SAME_TYPE_AS,
        Relation::CRATE_DEPENDS_ON,
    ] {
        assert!(!is_dependency(&edge(r, Confidence::Extracted)), "{r}");
    }
    // No direction, so never a dependency, at any confidence.
    for c in [Confidence::Extracted, Confidence::Inferred] {
        assert!(!is_dependency(&edge(Relation::SAME_TYPE_AS, c)));
        assert!(!is_repo_dependency(&edge(Relation::SAME_TYPE_AS, c)));
    }
    // A package dependency orders repositories when it is trusted.
    let pkg = |score| {
        scored(
            Relation::CRATE_DEPENDS_ON,
            Confidence::Inferred,
            Some(score),
        )
    };
    assert!(is_repo_dependency(&pkg(0.8)));
    assert!(!is_repo_dependency(&pkg(0.5)));
    assert!(!is_repo_dependency(&edge(
        Relation::CRATE_DEPENDS_ON,
        Confidence::Ambiguous
    )));
    assert!(is_repo_dependency(&edge("calls", Confidence::Extracted)));
    assert!(!is_repo_dependency(&edge(
        "contains",
        Confidence::Extracted
    )));
}

#[test]
fn repositories_are_ordered_by_the_edges_between_them() {
    use crate::hierarchy::testing::{GraphJson, SystemJson};
    let member = || {
        let mut g = GraphJson::new();
        let f = g.file("src/lib.rs", Some(0));
        let s = g.sym("src_lib_f", "f()", "src/lib.rs", 2, Some(0));
        g.edge(&f, &s, "contains", "EXTRACTED");
        g
    };
    let order_of = |links: &[(&str, &str, &str, f64)]| {
        let mut sys = SystemJson::new(vec![("web", member()), ("api", member()), ("db", member())]);
        for &(s, t, rel, score) in links {
            sys.edge(s, t, rel, "INFERRED");
            sys.links.last_mut().unwrap()["confidence_score"] = serde_json::json!(score);
        }
        let dir = tempfile::tempdir().unwrap();
        let g = sys.graph_in(dir.path());
        let tree = Hierarchy::build_system(&g, "sys", None);
        let order = repo_order(&g, &tree);
        order
            .entries()
            .iter()
            .map(|e| tree.get(&e.id).unwrap().label.clone())
            .collect::<Vec<_>>()
    };
    // With no edge, by rank then id: the names in order.
    assert_eq!(order_of(&[]), ["api", "db", "web"]);
    // `db` <- `api` <- `web`, through a call and a package dependency.
    let chain = [
        ("web::src_lib_f", "api::src_lib_f", "calls", 0.85),
        ("api::src_lib_f", "db::src_lib_f", "crate_depends_on", 0.8),
    ];
    assert_eq!(order_of(&chain), ["db", "api", "web"]);
    // A guess below the threshold, or `same_type_as`, orders nothing.
    let weak = [
        ("web::src_lib_f", "api::src_lib_f", "calls", 0.5),
        ("api::src_lib_f", "db::src_lib_f", "same_type_as", 0.85),
    ];
    assert_eq!(order_of(&weak), ["api", "db", "web"]);
    // One repository: nothing to order.
    let g = graph("rust-notes");
    let tree = Hierarchy::build(&g, None);
    assert!(repo_order(&g, &tree).is_empty());
}

#[test]
fn an_area_can_be_ordered_alone() {
    let g = graph("rust-notes");
    let tree = Hierarchy::build(&g, Some(&repo("rust-notes")));
    let keep: HashSet<HierarchyId> = ["file:src/store.rs", "file:src/model.rs"]
        .into_iter()
        .map(HierarchyId::new)
        .collect();
    let order = LearningOrder::build_within(&g, &tree, Granularity::File, |i| keep.contains(&i.id));
    let ids: Vec<_> = order
        .order()
        .entries()
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, ["file:src/model.rs", "file:src/store.rs"]);
    assert_eq!(order.unit_of(&NodeId::new("src_router")), None);
    assert!(
        order.order().weight(
            &HierarchyId::new("file:src/store.rs"),
            &HierarchyId::new("file:src/model.rs")
        ) > 0
    );
}
