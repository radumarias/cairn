//! Tests of plans over the saved fixture graphs and the plans under
//! `fixtures/plans/`.

use std::collections::{HashMap, HashSet};
use std::path::{Path as FsPath, PathBuf};

use cairn_core::{Node, NodeId, Path, PathKind, PlanProblemKind, SlotKind, Span, Step, StepId};
use cairn_graph::load::{Graph, parse_graph};

use super::resolve::{answers_to, label_name};
use super::*;
use crate::areas::Areas;
use crate::generators::Curriculum;
use crate::hierarchy::Hierarchy;
use crate::hierarchy::testing::{GraphJson, Rng};
use crate::order::testing::{TREES, graph, graph_json, repo};
use crate::progress::step_hash;

/// A fixture tree: its graph, hierarchy, areas and enriched nodes.
pub(super) struct Fx {
    root: PathBuf,
    graph: Graph,
    tree: Hierarchy,
    areas: Areas,
    nodes: HashMap<NodeId, Node>,
}

impl Fx {
    pub(super) fn load(name: &str) -> Self {
        Self::at(repo(name), graph(name))
    }

    fn at(root: PathBuf, graph: Graph) -> Self {
        let tree = Hierarchy::build(&graph, Some(&root));
        let areas = Areas::build(&graph, &tree);
        let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
        cairn_enrich::enrich(&cairn_graph::load::SourceRoots::single(&root), &mut nodes);
        let nodes = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
        Self {
            root,
            graph,
            tree,
            areas,
            nodes,
        }
    }

    /// Runs `f` with a composer over the enriched curriculum, and the paths
    /// it generated.
    fn with<R>(&self, f: impl FnOnce(&Composer<'_, '_>, &[Path]) -> R) -> R {
        let lookup = |id: &NodeId| self.nodes.get(id);
        let c = Curriculum::new(&self.graph, &self.tree, &self.areas)
            .with_nodes(&lookup)
            .with_repo(&cairn_graph::load::SourceRoots::single(&self.root));
        let generated: Vec<Path> = c.paths().into_iter().map(|g| g.path).collect();
        f(&Composer::new(&c, &generated), &generated)
    }

    pub(super) fn compose(&self, name: &str, text: &str) -> ComposedPlan {
        let plan = parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        self.with(|c, _| c.compose(&format!(".cairn/plans/{name}.toml"), name, &plan))
    }

    fn pin(&self, name: &str, text: &str) -> Vec<Pin> {
        let plan = parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        self.with(|c, _| c.pin(name, &plan))
    }

    fn read(&self) -> Vec<ComposedPlan> {
        self.with(|c, _| c.compose_all(&read_plans(&self.root)))
    }

    fn lines_of(&self, file: &str) -> u32 {
        let text = std::fs::read_to_string(self.root.join(file)).unwrap();
        u32::try_from(text.lines().count()).unwrap()
    }
}

/// The path of a plan under `fixtures/plans/`.
fn plan_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/plans")
        .join(name)
}

/// The text of a plan under `fixtures/plans/`.
fn plan_text(name: &str) -> String {
    let path = plan_file(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A copy of a fixture repository in a temporary directory, under `repo`.
fn copy_repo(name: &str) -> (tempfile::TempDir, PathBuf) {
    fn copy(from: &FsPath, to: &FsPath) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name();
            if name == "target" {
                continue;
            }
            let ty = entry.file_type().unwrap();
            if ty.is_dir() {
                copy(&entry.path(), &to.join(&name));
            } else if ty.is_file() {
                std::fs::copy(entry.path(), to.join(&name)).unwrap();
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    copy(&repo(name), &root);
    (dir, root)
}

/// A copy of the Rust fixture with the given plans in `.cairn/plans`, each
/// written under its own file name.
fn repo_with_plans(plans: &[(&str, &str)]) -> (tempfile::TempDir, Fx) {
    let (dir, root) = copy_repo("rust-notes");
    let plans_dir = root.join(".cairn/plans");
    std::fs::create_dir_all(&plans_dir).unwrap();
    for (file, text) in plans {
        std::fs::write(plans_dir.join(file), text).unwrap();
    }
    let fx = Fx::at(root, graph("rust-notes"));
    (dir, fx)
}

fn ids(steps: &[Step]) -> Vec<&str> {
    steps.iter().map(|s| s.id.as_str()).collect()
}

fn step<'p>(plan: &'p ComposedPlan, id: &str) -> &'p Step {
    plan.path
        .steps
        .iter()
        .find(|s| s.id.as_str() == id)
        .unwrap_or_else(|| panic!("no step {id} in {:?}", ids(&plan.path.steps)))
}

fn node_ids(ids: &[&str]) -> Vec<NodeId> {
    ids.iter().map(|i| NodeId::new(*i)).collect()
}

/// The problems of a plan as (kind, step, message).
fn problems(plan: &ComposedPlan) -> Vec<(PlanProblemKind, Option<&str>, &str)> {
    plan.path
        .problems
        .iter()
        .map(|p| {
            (
                p.kind,
                p.step.as_ref().map(StepId::as_str),
                p.message.as_str(),
            )
        })
        .collect()
}

/// The one problem of an unreadable plan.
fn unreadable(plan: &ComposedPlan) -> &str {
    assert!(plan.path.steps.is_empty(), "{}", plan.path.id);
    assert_eq!(plan.path.kind, PathKind::Plan);
    let [p] = plan.path.problems.as_slice() else {
        panic!("{}: {:?}", plan.path.id, plan.path.problems);
    };
    assert_eq!(p.kind, PlanProblemKind::Unreadable);
    assert_eq!(p.step, None);
    assert_eq!(plan.diagnostics.len(), 1);
    &p.message
}

// The design note's example.

#[test]
fn the_example_plan_composes_as_the_note_says() {
    let fx = Fx::load("rust-notes");
    let plan = fx.compose("onboarding", &plan_text("onboarding.toml"));
    assert_eq!(plan.path.id.as_str(), "plan:onboarding");
    assert_eq!(plan.path.kind, PathKind::Plan);
    assert_eq!(plan.path.title, "Backend onboarding");
    assert!(plan.path.problems.is_empty(), "{:?}", plan.path.problems);
    assert!(plan.diagnostics.is_empty() && plan.remarks.is_empty());

    // The steps, in the note's order: included steps keep their ids, and a
    // step two entries yield stands once, where it first came.
    let generated = fx.with(|_, g| g.to_vec());
    let path = |id: &str| generated.iter().find(|p| p.id.as_str() == id).unwrap();
    let mut want: Vec<Step> = Vec::new();
    let push = |s: &Step, want: &mut Vec<Step>| {
        if !want.iter().any(|w| w.id == s.id) {
            want.push(s.clone());
        }
    };
    let own = |id: &str| step(&plan, &format!("plan:onboarding/{id}")).clone();
    push(&own("welcome"), &mut want);
    path("orientation")
        .steps
        .iter()
        .for_each(|s| push(s, &mut want));
    path("follow-request")
        .steps
        .iter()
        .for_each(|s| push(s, &mut want));
    for id in ["store-trait", "save", "errors"] {
        push(&own(id), &mut want);
    }
    let area = fx
        .areas
        .area_of(&NodeId::new("src_service"))
        .expect("service.rs lies in an area");
    let deep_dive = path(&crate::generators::area_deep_dive_id(&area.id));
    deep_dive.steps.iter().for_each(|s| push(s, &mut want));
    assert_eq!(plan.path.steps, want);

    // A note alone: no focus, no source, its own slot.
    let welcome = own("welcome");
    assert_eq!(welcome.title, "Welcome");
    assert!(welcome.focus.is_empty() && welcome.source.is_none());
    assert_eq!(welcome.slot.kind, SlotKind::Step);
    assert_eq!(welcome.slot.id, "plan:onboarding/welcome");
    assert!(
        welcome
            .note
            .as_deref()
            .unwrap()
            .starts_with("This plan takes")
    );

    // A symbol: the resolved node, shown with what it holds.
    let store = own("store-trait");
    assert_eq!(store.focus, node_ids(&["src_store_store"]));
    assert_eq!(store.title, "Store");
    assert_eq!(store.slot.kind, SlotKind::Node);
    assert_eq!(store.slot.id, "src_store_store");
    let span = store.source.as_ref().unwrap();
    assert_eq!(span.file, "src/store.rs");
    let trait_span = fx.nodes[&NodeId::new("src_store_store")].span.unwrap();
    let load_span = fx.nodes[&NodeId::new("src_store_store_load")].span.unwrap();
    assert_eq!(
        span.span,
        Span {
            start: trait_span.start,
            end: load_span.end.max(trait_span.end)
        }
    );
    assert!(
        store
            .note
            .as_deref()
            .unwrap()
            .starts_with("Everything that persists")
    );

    let save = own("save");
    assert_eq!(save.focus, node_ids(&["src_store_memorystore_save"]));
    assert_eq!(save.title, "Where a note is saved");
    assert_eq!(save.note, None);

    // A file: the whole file, the file node alone.
    let errors = own("errors");
    assert_eq!(errors.focus, node_ids(&["src_error"]));
    assert_eq!(errors.title, "src/error.rs");
    let span = errors.source.as_ref().unwrap();
    assert_eq!(span.file, "src/error.rs");
    assert_eq!(
        span.span,
        Span {
            start: 1,
            end: fx.lines_of("src/error.rs")
        }
    );
}

#[test]
fn a_manifest_shows_whole_with_its_package_node() {
    let fx = Fx::load("rust-notes");
    let in_file: Vec<&str> = fx
        .graph
        .nodes()
        .filter(|n| n.file.as_deref() == Some("Cargo.toml"))
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(in_file, ["pkg_notes_fixture"]);
    let plan = fx.compose(
        "manifest",
        "format = 1\ntitle = \"M\"\n[[step]]\nid = \"cargo\"\nfile = \"Cargo.toml\"\n",
    );
    assert!(plan.path.problems.is_empty(), "{:?}", plan.path.problems);
    let s = step(&plan, "plan:manifest/cargo");
    assert_eq!(s.focus, node_ids(&["pkg_notes_fixture"]));
    let span = s.source.as_ref().unwrap();
    assert_eq!(span.file, "Cargo.toml");
    assert_eq!(
        span.span,
        Span {
            start: 1,
            end: fx.lines_of("Cargo.toml")
        }
    );
    // No node of its own, so the slot is the step's.
    assert_eq!(s.slot.kind, SlotKind::Step);
    assert_eq!(s.slot.id, "plan:manifest/cargo");
}

// Names.

fn symbol_plan(file: &str, symbol: &str) -> String {
    format!(
        "format = 1\ntitle = \"S\"\n[[step]]\nid = \"s\"\nfile = \"{file}\"\nsymbol = \"{symbol}\"\nnote = \"N\"\n"
    )
}

#[test]
fn a_name_two_symbols_end_in_is_ambiguous() {
    let fx = Fx::load("rust-notes");
    let plan = fx.compose("p", &symbol_plan("src/store.rs", "save"));
    let [(kind, Some("plan:p/s"), message)] = problems(&plan)[..] else {
        panic!("{:?}", plan.path.problems);
    };
    assert_eq!(kind, PlanProblemKind::TargetMissing);
    assert!(message.contains("Store.save (line 9)"), "{message}");
    assert!(message.contains("MemoryStore.save (line 26)"), "{message}");
    // The step is kept, with its note, and shows the whole file.
    let s = step(&plan, "plan:p/s");
    assert_eq!(s.note.as_deref(), Some("N"));
    assert_eq!(s.focus, node_ids(&["src_store"]));
    assert_eq!(s.source.as_ref().unwrap().span.start, 1);
    assert_eq!(plan.diagnostics[0].line, Some(6));

    for name in ["MemoryStore.save", "MemoryStore::save"] {
        let plan = fx.compose("p", &symbol_plan("src/store.rs", name));
        assert!(
            plan.path.problems.is_empty(),
            "{name}: {:?}",
            plan.path.problems
        );
        assert_eq!(
            step(&plan, "plan:p/s").focus,
            node_ids(&["src_store_memorystore_save"])
        );
    }
}

#[test]
fn a_whole_chain_wins_over_a_name_that_only_ends_in_it() {
    let mut g = GraphJson::new();
    let file = g.file("src/shapes.rs", Some(0));
    let circle = g.sym("src_shapes_circle", "Circle", "src/shapes.rs", 3, Some(0));
    let shape = g.sym("src_shapes_shape", "Shape", "src/shapes.rs", 8, Some(0));
    let variant = g.sym(
        "src_shapes_shape_circle",
        "Circle",
        "src/shapes.rs",
        9,
        Some(0),
    );
    g.edge(&file, &circle, "contains", "EXTRACTED");
    g.edge(&file, &shape, "contains", "EXTRACTED");
    g.edge(&shape, &variant, "case_of", "EXTRACTED");
    let dir = tempfile::tempdir().unwrap();
    let fx = Fx::at(dir.path().to_path_buf(), g.graph());
    for (name, want) in [
        ("Circle", "src_shapes_circle"),
        ("Shape.Circle", "src_shapes_shape_circle"),
        ("Shape", "src_shapes_shape"),
    ] {
        let plan = fx.compose("p", &symbol_plan("src/shapes.rs", name));
        assert!(
            plan.path.problems.is_empty(),
            "{name}: {:?}",
            plan.path.problems
        );
        assert_eq!(step(&plan, "plan:p/s").focus, node_ids(&[want]), "{name}");
    }
}

#[test]
fn two_trait_impls_of_one_type_are_two_symbols() {
    let mut g = GraphJson::new();
    let file = g.file("src/error.rs", Some(0));
    let ty = g.sym("e_err", "AppError", "src/error.rs", 2, Some(0));
    let display = g.sym(
        "e_display",
        "impl Display for AppError",
        "src/error.rs",
        6,
        Some(0),
    );
    let d_fmt = g.sym("e_display_fmt", ".fmt()", "src/error.rs", 7, Some(0));
    let debug = g.sym(
        "e_debug",
        "impl fmt::Debug for AppError",
        "src/error.rs",
        12,
        Some(0),
    );
    let g_fmt = g.sym("e_debug_fmt", ".fmt()", "src/error.rs", 13, Some(0));
    for t in [&ty, &display, &debug] {
        g.edge(&file, t, "contains", "EXTRACTED");
    }
    g.edge(&display, &d_fmt, "method", "EXTRACTED");
    g.edge(&debug, &g_fmt, "method", "EXTRACTED");
    let dir = tempfile::tempdir().unwrap();
    let fx = Fx::at(dir.path().to_path_buf(), g.graph());
    for (name, want) in [
        ("AppError", "e_err"),
        ("Display for AppError", "e_display"),
        ("Display for AppError.fmt", "e_display_fmt"),
        ("Debug for AppError::fmt", "e_debug_fmt"),
    ] {
        let plan = fx.compose("p", &symbol_plan("src/error.rs", name));
        assert!(
            plan.path.problems.is_empty(),
            "{name}: {:?}",
            plan.path.problems
        );
        assert_eq!(step(&plan, "plan:p/s").focus, node_ids(&[want]), "{name}");
    }
    for name in ["AppError.fmt", "fmt"] {
        let plan = fx.compose("p", &symbol_plan("src/error.rs", name));
        let [(PlanProblemKind::TargetMissing, _, message)] = problems(&plan)[..] else {
            panic!("{name}: {:?}", plan.path.problems);
        };
        assert!(
            message.ends_with(
                "is ambiguous: Display for AppError.fmt (line 7), Debug for AppError.fmt (line 13)"
            ),
            "{message}"
        );
    }
}

#[test]
fn labels_answer_through_match_keys() {
    assert!(answers_to("impl Display for NotesError", "NotesError"));
    assert!(answers_to(
        "impl Display for NotesError",
        "Display for NotesError"
    ));
    assert!(answers_to("Router<S>::route()", "route"));
    assert!(answers_to(".save()", "save"));
    assert!(answers_to("check_title()", "check_title"));
    assert!(answers_to("NoteService<S>", "NoteService"));
    assert!(!answers_to("NoteService<S>", "noteservice"));
    assert!(!answers_to(".save()", "save()"));
    assert_eq!(
        label_name("impl Display for NotesError"),
        "Display for NotesError"
    );
    assert_eq!(label_name("Router<S>::route()"), "route");
    assert_eq!(label_name(".save()"), "save");
}

/// Every symbol of the three fixture graphs resolves from the name a plan
/// would give it: its chain of names in its file.
#[test]
fn every_label_of_the_fixture_graphs_resolves() {
    for tree in TREES {
        let fx = Fx::load(tree);
        let lookup = |id: &NodeId| fx.nodes.get(id);
        let c = Curriculum::new(&fx.graph, &fx.tree, &fx.areas).with_nodes(&lookup);
        let mut checked = 0;
        for file in resolve::files(&c) {
            let candidates = resolve::symbols(&c, file);
            for cand in &candidates {
                let parts = resolve::parts(&cand.name()).unwrap();
                match resolve::resolve(&candidates, &parts) {
                    resolve::Resolved::Found(found) => {
                        assert!(
                            found.iter().any(|f| f.node == cand.node),
                            "{tree}: {}",
                            cand.name()
                        );
                    }
                    other => panic!("{tree}: {} gave {other:?}", cand.name()),
                }
                checked += 1;
            }
        }
        assert!(checked > 10, "{tree}: {checked}");
    }
}

#[test]
fn a_type_and_its_generic_impl_are_one_symbol() {
    let fx = Fx::load("rust-notes");
    let plan = fx.compose("p", &symbol_plan("src/service.rs", "NoteService.create"));
    assert!(plan.path.problems.is_empty(), "{:?}", plan.path.problems);
    assert_eq!(
        step(&plan, "plan:p/s").focus,
        node_ids(&["src_service_noteservice_s_create"])
    );

    let plan = fx.compose("p", &symbol_plan("src/service.rs", "NoteService"));
    assert!(plan.path.problems.is_empty(), "{:?}", plan.path.problems);
    assert_eq!(plan.path.steps.len(), 1);
    let s = step(&plan, "plan:p/s");
    assert_eq!(
        s.focus,
        node_ids(&["src_service_noteservice", "src_service_noteservice_s"])
    );
    assert_eq!(s.slot.id, "src_service_noteservice");
    let span = fx.nodes[&NodeId::new("src_service_noteservice")]
        .span
        .unwrap();
    let imp = fx.nodes[&NodeId::new("src_service_noteservice_s")]
        .span
        .unwrap();
    assert!(imp.end > imp.start, "the impl is enriched");
    let source = s.source.as_ref().unwrap();
    assert_eq!(source.file, "src/service.rs");
    assert_eq!(
        source.span,
        Span {
            start: span.start,
            end: imp.end
        }
    );
}

#[test]
fn a_file_step_watches_the_file_alone() {
    let (_dir, root) = copy_repo("rust-notes");
    let text = "format = 1\ntitle = \"E\"\n[[step]]\nid = \"errors\"\nfile = \"src/error.rs\"\nnote = \"N\"\n";
    let hash = |fx: &Fx| {
        let plan = fx.compose("e", text);
        let s = step(&plan, "plan:e/errors").clone();
        assert_eq!(s.focus, node_ids(&["src_error"]));
        let h = step_hash(&s, &fx.nodes).expect("an enriched file has a hash");
        // `pin` gives the same value.
        assert_eq!(fx.pin("e", text)[0].hash, Ok(h.clone()));
        h
    };
    let before = hash(&Fx::at(root.clone(), graph("rust-notes")));

    // A new caller of `NotesError` in another file.
    let handler = root.join("src/handler.rs");
    let mut source = std::fs::read_to_string(&handler).unwrap();
    let line = source.lines().count() + 2;
    source.push_str("\npub fn fail() -> crate::error::NotesError {\n    crate::error::NotesError::EmptyTitle\n}\n");
    std::fs::write(&handler, source).unwrap();
    let mut json = graph_json("rust-notes");
    json["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "src_handler_fail", "label": "fail()", "file_type": "code",
            "source_file": "src/handler.rs", "source_location": format!("L{line}"),
        }));
    for (s, t, r) in [
        ("src_handler", "src_handler_fail", "contains"),
        ("src_handler_fail", "src_error_noteserror", "references"),
    ] {
        json["links"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "source": s, "target": t, "relation": r,
                "confidence": "EXTRACTED", "confidence_score": 1.0, "weight": 1.0,
            }));
    }
    let changed = parse_graph(json.to_string().as_bytes()).unwrap();
    let fx = Fx::at(root.clone(), changed);
    assert!(fx.nodes.contains_key(&NodeId::new("src_handler_fail")));
    assert_eq!(
        hash(&fx),
        before,
        "a caller elsewhere leaves the file's hash"
    );

    // An edit of the file itself.
    let error = root.join("src/error.rs");
    let mut source = std::fs::read_to_string(&error).unwrap();
    source.push_str("\n// One more line.\n");
    std::fs::write(&error, source).unwrap();
    let fx = Fx::at(root, graph("rust-notes"));
    assert_ne!(hash(&fx), before, "an edit of the file changes its hash");
}

// The problem table, one row at a time.

/// A plan under `fixtures/plans/`, read through the directory of a copy of
/// the Rust fixture.
fn read_fixture(file: &str) -> ComposedPlan {
    let (_dir, fx) = repo_with_plans(&[(file, &plan_text(file))]);
    let mut plans = fx.read();
    assert_eq!(plans.len(), 1);
    plans.remove(0)
}

#[test]
fn a_file_that_is_not_a_plan_is_unreadable_with_its_line() {
    for (file, line, reason) in [
        ("not-toml.toml", 6, "not valid TOML"),
        ("unknown-key.toml", 7, "unknown key"),
        ("repeated-id.toml", 9, "`id` is used twice"),
        ("malformed-id.toml", 5, "`id` must be lower-case letters"),
        ("too-many-steps.toml", 1005, "a plan has at most 200 steps"),
        (
            "note-too-long.toml",
            8,
            "`note` is longer than 4000 characters",
        ),
        ("newer-format.toml", 2, "a newer Cairn is needed"),
    ] {
        let plan = read_fixture(file);
        let name = file.strip_suffix(".toml").unwrap();
        assert_eq!(plan.path.id.as_str(), format!("plan:{name}"));
        assert_eq!(plan.path.title, name);
        let message = unreadable(&plan);
        assert!(
            message.starts_with(&format!("line {line}: ")),
            "{file}: {message}"
        );
        assert!(message.contains(reason), "{file}: {message}");
        assert_eq!(plan.diagnostics[0].line, Some(line), "{file}");
        let reason = plan.diagnostics[0]
            .reason
            .expect("an unreadable plan has its reason");
        assert_eq!(message, format!("line {line}: {reason}"));
    }
}

#[test]
fn an_include_that_finds_nothing_is_a_problem_of_the_plan() {
    // Code with no entry point (no `main`, no library root, no test), so no
    // Follow a request.
    let mut g = GraphJson::new();
    let file = g.file("src/text.rs", Some(0));
    let f = g.sym("src_text_parse", "parse()", "src/text.rs", 3, Some(0));
    let h = g.sym("src_text_helper", "helper()", "src/text.rs", 9, Some(0));
    g.edge(&file, &f, "contains", "EXTRACTED");
    g.edge(&file, &h, "contains", "EXTRACTED");
    g.edge(&f, &h, "calls", "EXTRACTED");
    let dir = tempfile::tempdir().unwrap();
    let fx = Fx::at(dir.path().to_path_buf(), g.graph());
    assert!(fx.with(|_, g| g.iter().all(|p| p.id.as_str() != "follow-request")));
    let plan = fx.compose("inc", &plan_text("include-missing.toml"));
    assert_eq!(ids(&plan.path.steps), ["plan:inc/welcome"]);
    let got = problems(&plan);
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[0].0, PlanProblemKind::TargetMissing);
    assert_eq!(got[0].1, None);
    assert!(
        got[0].2.contains("no Follow a request path"),
        "{}",
        got[0].2
    );
    assert_eq!(got[1].0, PlanProblemKind::TargetMissing);
    assert_eq!(got[1].1, None);
    assert!(
        got[1].2.contains("`src/gone.rs` is named by no node"),
        "{}",
        got[1].2
    );
    assert_eq!(plan.diagnostics[0].line, Some(10));
    assert_eq!(plan.diagnostics[1].line, Some(16));
}

#[test]
fn a_file_the_graph_does_not_name_keeps_the_step_and_its_note() {
    let (dir, fx) = repo_with_plans(&[("files.toml", &plan_text("file-missing.toml"))]);
    // A file just outside the repository, which the plan names.
    let secret = "a line no plan may show";
    std::fs::write(dir.path().join("outside.txt"), secret).unwrap();
    let [plan] = &fx.read()[..] else { panic!() };
    let got = problems(plan);
    assert_eq!(got.len(), 4, "{got:?}");
    for (i, (id, file)) in [
        ("gone", "src/gone.rs"),
        ("outside", "../outside.txt"),
        ("absolute", "/etc/passwd"),
        ("moved", "lib/store.rs"),
    ]
    .into_iter()
    .enumerate()
    {
        let step_id = format!("plan:files/{id}");
        assert_eq!(got[i].0, PlanProblemKind::TargetMissing);
        assert_eq!(got[i].1, Some(step_id.as_str()));
        assert!(
            got[i].2.contains(&format!("`{file}` is named by no node")),
            "{}",
            got[i].2
        );
        let s = step(plan, &step_id);
        assert!(s.note.is_some(), "{id} keeps its note");
        assert!(s.focus.is_empty() && s.source.is_none(), "{id} has no code");
    }
    assert_eq!(step(plan, "plan:files/moved").title, "The store");
    assert_eq!(step(plan, "plan:files/gone").title, "src/gone.rs");
    // Where the same names are: the file under another directory, and the
    // symbol in it.
    let moved = &plan.diagnostics[3].elsewhere;
    assert!(moved.contains(&Elsewhere {
        file: "src/store.rs".into(),
        symbol: None,
        line: None
    }));
    assert!(moved.iter().any(|e| e.file == "src/store.rs"
        && e.symbol.as_deref() == Some("MemoryStore")
        && e.line == Some(14)));
    let all = format!("{:?}", plan);
    assert!(!all.contains(secret));
}

#[test]
fn a_symbol_not_in_its_file_keeps_the_step_and_shows_the_file() {
    let fx = Fx::load("rust-notes");
    let plan = fx.compose("syms", &plan_text("symbol-missing.toml"));
    let got = problems(&plan);
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(
        got[0],
        (
            PlanProblemKind::TargetMissing,
            Some("plan:syms/missing"),
            "`DiskStore` was not found in src/store.rs"
        )
    );
    assert_eq!(got[1].1, Some("plan:syms/ambiguous"));
    assert!(
        got[1]
            .2
            .contains("is ambiguous: Store.save (line 9), MemoryStore.save (line 26)")
    );
    for id in ["missing", "ambiguous"] {
        let s = step(&plan, &format!("plan:syms/{id}"));
        assert!(s.note.is_some());
        assert_eq!(s.focus, node_ids(&["src_store"]));
        assert_eq!(s.source.as_ref().unwrap().span.start, 1);
    }

    // The same name elsewhere is suggested.
    let plan = fx.compose("p", &symbol_plan("src/model.rs", "MemoryStore"));
    assert_eq!(
        plan.diagnostics[0].elsewhere,
        [Elsewhere {
            file: "src/store.rs".into(),
            symbol: Some("MemoryStore".into()),
            line: Some(14),
        }]
    );
}

// Untrusted input.

#[test]
fn a_parse_error_quotes_nothing_from_the_file() {
    const MARK: &str = "zqxmarkerzqx";
    let cases = [
        format!("format = 1\ntitle = \"T\"\n{MARK} = 1\n"),
        format!("format = 1\ntitle = \"T\"\n[[step]]\nid = \"a\"\nnote = \"n\"\n{MARK} = \"x\"\n"),
        format!("format = 1\ntitle = [\"{MARK}\"]\n"),
        format!("format = \"{MARK}\"\ntitle = \"T\"\n"),
        format!("format = 1\ntitle = \"T\"\n[[step]]\nid = \"a\"\nnote = {MARK}\n"),
        format!("format = 1\ntitle = \"{MARK}\n"),
        format!("format = 1\ntitle = \"T\"\n[[step]]\nid = \"{MARK}_\"\nnote = \"n\"\n"),
        format!("format = 1\ntitle = \"T\"\n[[step]]\ninclude = \"{MARK}\"\n"),
    ];
    for text in &cases {
        let e = parse(text).expect_err(text);
        assert!(e.line.is_some(), "{text}");
        assert!(!e.to_string().contains(MARK), "{text}: {e}");
    }
    // And through the directory, as a plan.
    let (_dir, fx) = repo_with_plans(&[("t.toml", &cases[0])]);
    let all = format!("{:?}", fx.read());
    assert!(!all.contains(MARK), "{all}");
}

#[test]
fn the_rules_of_an_entry_are_kept() {
    let base = "format = 1\ntitle = \"T\"\n";
    for (entry, reason) in [
        (
            "include = \"orientation\"\nid = \"a\"",
            Reason::IncludeAndId,
        ),
        ("title = \"x\"", Reason::NoIncludeNorId),
        ("include = \"area-deep-dive\"", Reason::DeepDiveNeedsFile),
        (
            "include = \"orientation\"\nfile = \"src/a.rs\"",
            Reason::FileOnlyForDeepDive,
        ),
        (
            "include = \"orientation\"\nnote = \"n\"",
            Reason::NotWithInclude("note"),
        ),
        (
            "id = \"a\"\nsymbol = \"S\"\nnote = \"n\"",
            Reason::SymbolWithoutFile,
        ),
        ("id = \"a\"\ntitle = \"t\"", Reason::NoFileNorNote),
        ("id = \"a\"\nnote = \"n\"", Reason::NoTitle),
        ("id = \"a\"\nfile = \"\"", Reason::Empty("file")),
        ("id = \"-a\"\nfile = \"f\"", Reason::BadId),
        ("include = \"Orientation\"", Reason::UnknownInclude),
        (
            "id = \"a\"\nfile = \"f\"\ncontent_hash = \"0123456789abcdef\"",
            Reason::HashWithoutNote,
        ),
        // The first error in the order of the file, not the unknown key first.
        (
            "id = \"a\"\ntitle = 5\nnte = \"x\"",
            Reason::WrongType {
                key: "title",
                want: "a string",
            },
        ),
    ] {
        let e = parse(&format!("{base}[[step]]\n{entry}\n")).expect_err(entry);
        assert_eq!(e.reason, reason, "{entry}");
    }
    let long = "x".repeat(MAX_TITLE_CHARS + 1);
    assert_eq!(
        parse(&format!("format = 1\ntitle = \"{long}\"\n"))
            .unwrap_err()
            .reason,
        Reason::TooLong("title")
    );
    assert_eq!(
        parse("title = \"T\"\n").unwrap_err().reason,
        Reason::Missing("format")
    );
    assert_eq!(
        parse("format = 1\n").unwrap_err().reason,
        Reason::Missing("title")
    );
    assert_eq!(
        parse("format = 0\ntitle = \"T\"\n").unwrap_err().reason,
        Reason::BadFormat
    );
    assert_eq!(
        parse("format = 99999999999999999999\n").unwrap_err().reason,
        Reason::NewerFormat
    );
    assert_eq!(
        parse("format = -99999999999999999999\n")
            .unwrap_err()
            .reason,
        Reason::BadFormat
    );
    assert_eq!(
        parse("format = 1\ntitle = \"T\"\n[step]\nid = \"a\"\n")
            .unwrap_err()
            .reason,
        Reason::WrongType {
            key: "step",
            want: "a list of tables, written `[[step]]`"
        }
    );
    // A plan with no step is a plan.
    assert_eq!(parse(base).unwrap().entries, []);
}

#[cfg(any(unix, windows))]
#[test]
fn nothing_behind_a_link_is_read() {
    #[cfg(unix)]
    use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
    // Windows: creating a link needs Developer Mode or an administrator,
    // which CI runners have.
    #[cfg(windows)]
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let elsewhere = tempfile::tempdir().unwrap();
    let real = elsewhere.path().join(".cairn/plans");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("hidden.toml"), plan_text("onboarding.toml")).unwrap();

    // `.cairn` a link.
    let (_d1, root) = copy_repo("rust-notes");
    symlink_dir(elsewhere.path().join(".cairn"), root.join(".cairn")).unwrap();
    let fx = Fx::at(root, graph("rust-notes"));
    let [plan] = &fx.read()[..] else { panic!() };
    assert_eq!(plan.path.id.as_str(), "plan:_1");
    assert!(unreadable(plan).contains("symbolic link"));

    // `.cairn/plans` a link.
    let (_d2, root) = copy_repo("rust-notes");
    std::fs::create_dir_all(root.join(".cairn")).unwrap();
    symlink_dir(&real, root.join(".cairn/plans")).unwrap();
    let fx = Fx::at(root, graph("rust-notes"));
    let [plan] = &fx.read()[..] else { panic!() };
    assert_eq!(plan.path.id.as_str(), "plan:_1");
    assert!(unreadable(plan).contains("symbolic link"));

    // A plan file a link: unreadable under its name.
    let (_d3, fx) = repo_with_plans(&[]);
    symlink_file(
        real.join("hidden.toml"),
        fx.root.join(".cairn/plans/linked.toml"),
    )
    .unwrap();
    let [plan] = &fx.read()[..] else { panic!() };
    assert_eq!(plan.path.id.as_str(), "plan:linked");
    assert_eq!(plan.path.title, "linked");
    assert!(unreadable(plan).contains("symbolic link"));
}

#[test]
fn a_bad_file_name_is_never_repeated() {
    let text = plan_text("onboarding.toml");
    let mut names = vec![
        "Onboarding.toml",
        "on boarding.toml",
        // Distinct from the others on a file system that ignores case.
        "upper.TOML",
    ];
    // Windows refuses control characters in a file name.
    if cfg!(unix) {
        names.push("on\u{1b}boarding.toml");
    }
    let files: Vec<(&str, &str)> = names.iter().map(|n| (*n, text.as_str())).collect();
    let (_dir, fx) = repo_with_plans(&files);
    let plans = fx.read();
    assert_eq!(plans.len(), names.len());
    let mut seen = HashSet::new();
    for plan in &plans {
        let message = unreadable(plan);
        assert!(message.contains("lower-case letters"), "{message}");
        for part in ["Onboarding", "on boarding", "boarding", "upper"] {
            assert!(!message.contains(part) && !plan.path.id.as_str().contains(part));
        }
        assert!(plan.path.id.as_str().starts_with("plan:_"));
        assert!(seen.insert(plan.path.id.clone()));
        assert!(plan.name.is_none());
    }
}

#[test]
fn the_limits_hold() {
    // A file over 256 KiB is not read.
    let big = format!(
        "format = 1\ntitle = \"Big\"\n#{}\n",
        "x".repeat(usize::try_from(MAX_PLAN_BYTES).unwrap())
    );
    let (_dir, fx) = repo_with_plans(&[("big.toml", &big)]);
    let [plan] = &fx.read()[..] else { panic!() };
    assert!(unreadable(plan).contains("larger than 256 KiB"));
    assert_eq!(plan.diagnostics[0].line, None);

    // 70 plan files: the first 64 by name, then one placeholder.
    let text = "format = 1\ntitle = \"P\"\n[[step]]\nid = \"a\"\ntitle = \"A\"\nnote = \"n\"\n";
    let names: Vec<String> = (0..70).map(|i| format!("p{i:02}.toml")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), text)).collect();
    let (_dir, fx) = repo_with_plans(&files);
    let plans = fx.read();
    assert_eq!(plans.len(), 65);
    for (i, plan) in plans[..64].iter().enumerate() {
        assert_eq!(plan.path.id.as_str(), format!("plan:p{i:02}"));
        assert_eq!(plan.path.steps.len(), 1);
    }
    assert_eq!(plans[64].path.id.as_str(), "plan:_1");
    assert_eq!(plans[64].path.title, "Plan files that were not read");
    assert!(unreadable(&plans[64]).starts_with("6 plan files were not read"));

    // More than 1,000 entries: nothing is read.
    let (_dir, fx) = repo_with_plans(&[("a.toml", text)]);
    for i in 0..MAX_DIR_ENTRIES {
        std::fs::write(fx.root.join(format!(".cairn/plans/n{i}.txt")), "").unwrap();
    }
    let [plan] = &fx.read()[..] else { panic!() };
    assert_eq!(plan.path.id.as_str(), "plan:_1");
    assert!(unreadable(plan).contains("more than 1000 entries"));

    // A directory named like a plan is not a plan file.
    let (_dir, fx) = repo_with_plans(&[]);
    std::fs::create_dir(fx.root.join(".cairn/plans/dir.toml")).unwrap();
    let [plan] = &fx.read()[..] else { panic!() };
    assert!(unreadable(plan).contains("not a regular file"));

    // `.cairn` a file: said, not ignored.
    let (_dir, root) = copy_repo("rust-notes");
    std::fs::write(root.join(".cairn"), "").unwrap();
    let [input] = &read_plans(&root)[..] else {
        panic!()
    };
    assert_eq!(
        input.plan,
        Err(PlanError {
            line: None,
            reason: Reason::NotADir
        })
    );

    // No `.cairn/plans`, no plans.
    let fx = Fx::load("rust-notes");
    assert!(read_plans(&fx.root).is_empty());
}

#[test]
fn a_plan_that_is_not_utf8_is_unreadable_at_its_line() {
    let (_dir, fx) = repo_with_plans(&[]);
    let mut bytes = b"format = 1\ntitle = \"T\"\n# ".to_vec();
    bytes.push(0xff);
    std::fs::write(fx.root.join(".cairn/plans/bin.toml"), bytes).unwrap();
    let [plan] = &fx.read()[..] else { panic!() };
    assert_eq!(unreadable(plan), "line 3: the plan file is not UTF-8 text");
}

// Pins.

fn pinned_plan(store: Option<&str>, missing: Option<&str>) -> String {
    let hash = |h: Option<&str>| {
        h.map(|h| format!("content_hash = \"{h}\"\n"))
            .unwrap_or_default()
    };
    format!(
        "format = 1\ntitle = \"P\"\n\
         [[step]]\nid = \"welcome\"\ntitle = \"W\"\nnote = \"Hello.\"\n\
         [[step]]\nid = \"store\"\nfile = \"src/store.rs\"\nsymbol = \"Store\"\nnote = \"N\"\n{}\
         [[step]]\nid = \"bare\"\nfile = \"src/store.rs\"\n\
         [[step]]\nid = \"missing\"\nfile = \"src/store.rs\"\nsymbol = \"save\"\nnote = \"N\"\n{}",
        hash(store),
        hash(missing),
    )
}

#[test]
fn pin_gives_the_step_hash_of_each_resolved_step_with_a_note() {
    let fx = Fx::load("rust-notes");
    let text = pinned_plan(None, None);
    let plan = fx.compose("p", &text);
    let pins = fx.pin("p", &text);
    assert_eq!(
        pins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["welcome", "store", "missing"]
    );
    let store = step(&plan, "plan:p/store");
    let want = step_hash(store, &fx.nodes).expect("Store is enriched");
    assert_eq!(pins[1].hash, Ok(want.clone()));
    assert_eq!(pins[1].step.as_str(), "plan:p/store");
    assert_eq!(pins[1].pinned, None);
    assert!(!pins[1].is_outdated());
    assert_eq!(pins[0].hash, Err(Unpinnable::NoHash));
    assert_eq!(pins[2].hash, Err(Unpinnable::TargetMissing));

    // Pinned to the hash it has: nothing to say. To another: outdated.
    let fine = fx.compose("p", &pinned_plan(Some(&want), Some("0000000000000000")));
    assert_eq!(problems(&fine).len(), 1, "only the missing target");
    assert_eq!(fine.path.problems[0].kind, PlanProblemKind::TargetMissing);
    let text = pinned_plan(Some("0000000000000000"), Some("0000000000000000"));
    let old = fx.compose("p", &text);
    let got = problems(&old);
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[0].0, PlanProblemKind::NoteOutdated);
    assert_eq!(got[0].1, Some("plan:p/store"));
    // The step whose target is missing gets no second notice.
    assert_eq!(got[1].0, PlanProblemKind::TargetMissing);
    assert_eq!(got[1].1, Some("plan:p/missing"));
    let pins = fx.pin("p", &text);
    assert!(pins[1].is_outdated());
    assert!(!pins[2].is_outdated());
}

// Properties.

/// Draws a plan over the Rust fixture: includes, own steps with files and
/// symbols that exist and some that do not, notes, pins.
fn draw_plan(rng: &mut Rng, fx: &Fx) -> String {
    let files: Vec<&str> = {
        let mut f: Vec<&str> = fx.graph.nodes().filter_map(|n| n.file.as_deref()).collect();
        f.sort_unstable();
        f.dedup();
        f.extend([
            "src/gone.rs",
            "../x.rs",
            "/abs.rs",
            "src//store.rs",
            "./src/error.rs",
        ]);
        f
    };
    let symbols: Vec<String> = {
        let mut s: Vec<String> = fx.graph.nodes().map(|n| label_name(&n.label)).collect();
        s.extend(
            [
                "MemoryStore.save",
                "Store::load",
                "NoteService.create",
                "Nope",
                "a..b",
            ]
            .map(String::from),
        );
        s.sort();
        s.dedup();
        s
    };
    let mut text = String::from("format = 1\ntitle = \"Drawn\"\n");
    for i in 0..rng.below(12) {
        text.push_str("[[step]]\n");
        match rng.below(6) {
            0 => {
                let inc = Include::ALL[rng.below(4)];
                text.push_str(&format!("include = \"{inc}\"\n"));
                if inc == Include::AreaDeepDive {
                    text.push_str(&format!("file = \"{}\"\n", files[rng.below(files.len())]));
                }
            }
            n => {
                text.push_str(&format!("id = \"s{i}\"\ntitle = \"S\"\n"));
                if n > 1 {
                    text.push_str(&format!("file = \"{}\"\n", files[rng.below(files.len())]));
                }
                if n > 2 {
                    let s = &symbols[rng.below(symbols.len())];
                    text.push_str(&format!("symbol = \"{s}\"\n"));
                }
                if n != 3 || rng.below(2) == 0 {
                    text.push_str("note = \"N\"\n");
                    if rng.below(3) == 0 {
                        text.push_str("content_hash = \"0123456789abcdef\"\n");
                    }
                }
            }
        }
    }
    text
}

#[test]
fn every_plan_over_the_fixture_has_unique_ids_real_nodes_and_is_stable() {
    let fx = Fx::load("rust-notes");
    let mut rng = Rng(0x5eed_1234_9876_0001);
    for _ in 0..300 {
        let text = draw_plan(&mut rng, &fx);
        let Ok(plan) = parse(&text) else {
            // Only a step with a symbol and no note may fail: it lacks
            // nothing. Anything else is a bug in the drawing.
            panic!("{text}");
        };
        let (a, b) = fx.with(|c, _| (c.compose("x", "x", &plan), c.compose("x", "x", &plan)));
        assert_eq!(a, b, "{text}");
        let mut seen = HashSet::new();
        for s in &a.path.steps {
            assert!(seen.insert(&s.id), "{} twice in\n{text}", s.id);
            for f in &s.focus {
                assert!(fx.graph.node(f).is_some(), "{f} in\n{text}");
            }
        }
        assert_eq!(a.path.problems.len(), a.diagnostics.len());
        // No own step is ever lost.
        let own = plan
            .entries
            .iter()
            .filter(|e| matches!(e, Entry::Own(_)))
            .count();
        let kept = a
            .path
            .steps
            .iter()
            .filter(|s| s.id.as_str().starts_with("plan:x/"))
            .count();
        assert_eq!(own, kept, "{text}");
    }
}

#[test]
fn names_follow_the_rule() {
    for ok in ["a", "onboarding", "0-start", "a-b-c", &"a".repeat(64)] {
        assert!(is_valid_name(ok), "{ok}");
    }
    for bad in [
        "",
        "-a",
        "A",
        "a_b",
        "a b",
        "a.b",
        "é",
        &"a".repeat(65),
        "a\u{1b}",
    ] {
        assert!(!is_valid_name(bad), "{bad}");
    }
    assert_eq!(plan_id("x").as_str(), "plan:x");
    assert_eq!(plan_step_id("x", "y").as_str(), "plan:x/y");
    assert_eq!(placeholder_id(2).as_str(), "plan:_2");
}

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    // As deep as a file within the size limit can nest, under a known key.
    let depth = usize::try_from(MAX_PLAN_BYTES).unwrap() / 8;
    for (open, close) in [("[", "]"), ("{a=", "}")] {
        let text = format!(
            "format = 1\ntitle = {}\"T\"{}\n",
            open.repeat(depth),
            close.repeat(depth)
        );
        assert!(text.len() as u64 <= MAX_PLAN_BYTES);
        let e = parse(&text).unwrap_err();
        assert!(
            matches!(e.reason, Reason::NotToml | Reason::WrongType { .. }),
            "{e}"
        );
    }
}

#[test]
fn a_deep_dive_that_leaves_its_file_out_is_remarked_on() {
    let fx = Fx::load("rust-notes");
    let text = plan_text("onboarding.toml");
    let plan = parse(&text).unwrap();
    let lookup = |id: &NodeId| fx.nodes.get(id);
    let c = Curriculum::new(&fx.graph, &fx.tree, &fx.areas)
        .with_nodes(&lookup)
        .with_repo(&cairn_graph::load::SourceRoots::single(&fx.root));
    let mut generated: Vec<Path> = c.paths().into_iter().map(|g| g.path).collect();
    // A deep dive walks at most twelve files; here, one that walked past
    // the file that picks it.
    let left_out = StepId::new("area-deep-dive/file:src/service.rs");
    for p in &mut generated {
        p.steps.retain(|s| s.id != left_out);
    }
    let composed = Composer::new(&c, &generated).compose("o.toml", "o", &plan);
    assert!(composed.path.problems.is_empty());
    assert_eq!(composed.remarks.len(), 1);
    assert_eq!(composed.remarks[0].line, 45);
    assert!(
        composed.remarks[0]
            .message
            .contains("`src/service.rs` leaves that file out")
    );
    // With the file in it, nothing to say.
    let all: Vec<Path> = c.paths().into_iter().map(|g| g.path).collect();
    let composed = Composer::new(&c, &all).compose("o.toml", "o", &plan);
    assert!(composed.remarks.is_empty());
}

#[test]
fn a_plan_built_by_hand_loses_no_entry_silently() {
    let fx = Fx::load("rust-notes");
    let plan = PlanFile {
        title: "Hand".into(),
        entries: vec![Entry::Include(IncludeEntry {
            line: 3,
            include: Include::AreaDeepDive,
            repo: None,
            file: None,
        })],
    };
    let composed = fx.with(|c, _| c.compose("h.toml", "h", &plan));
    assert_eq!(
        problems(&composed),
        [(
            PlanProblemKind::TargetMissing,
            None,
            Reason::DeepDiveNeedsFile.to_string().as_str()
        )]
    );
}

#[test]
fn a_repeated_id_in_a_plan_built_by_hand_keeps_the_first() {
    let fx = Fx::load("rust-notes");
    let own = |file: &str| {
        Entry::Own(OwnStep {
            line: 1,
            id: "a".into(),
            title: None,
            file: Some(Text {
                text: file.into(),
                line: 1,
            }),
            symbol: None,
            note: Some("N".into()),
            content_hash: None,
        })
    };
    let plan = PlanFile {
        title: "Hand".into(),
        entries: vec![own("src/store.rs"), own("src/error.rs")],
    };
    let (composed, pins) = fx.with(|c, _| (c.compose("h.toml", "h", &plan), c.pin("h", &plan)));
    assert_eq!(ids(&composed.path.steps), ["plan:h/a"]);
    assert_eq!(composed.path.steps[0].focus, node_ids(&["src_store"]));
    assert_eq!(pins.len(), 1);
}

#[test]
fn a_note_adds_to_the_reading_time() {
    let fx = Fx::load("rust-notes");
    let words = "word ".repeat(600);
    let text = format!(
        "format = 1\ntitle = \"T\"\n[[step]]\nid = \"a\"\nfile = \"src/store.rs\"\n\
         symbol = \"MemoryStore.save\"\n[[step]]\nid = \"b\"\nfile = \"src/store.rs\"\n\
         symbol = \"MemoryStore.save\"\nnote = \"{words}\"\n"
    );
    let plan = fx.compose("t", &text);
    let (a, b) = (step(&plan, "plan:t/a"), step(&plan, "plan:t/b"));
    assert_eq!(b.minutes, a.minutes + 3);
}
