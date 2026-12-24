use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use cairn_core::atlas::Atlas;
use cairn_core::trail::{Anchor, QuestionKind, StageKind, Stop, StopQuestion, Trail};
use cairn_core::{Confidence, NodeId, Path};

use super::*;
use crate::atlas::tests::Made;
use crate::entry::{Context, Detectors};
use crate::generators::Curriculum;
use crate::generators::system_tests::{NOTES, SystemFixture};
use crate::order::testing::{TREES, graph, repo};

/// The trail of what `made` holds, and the atlas it stands on.
pub(crate) fn trail_of(made: &Made, files: &TrailFiles) -> (Atlas, Trail) {
    let lookup = |id: &NodeId| made.nodes.get(id);
    let curriculum = Curriculum::new(&made.graph, &made.tree, &made.areas)
        .with_nodes(&lookup)
        .with_repo(&made.roots);
    let paths: Vec<Path> = curriculum.paths().into_iter().map(|g| g.path).collect();
    let entries: HashMap<NodeId, EntryKind> = Detectors::default()
        .detect(&Context::new(&made.graph).with_nodes(&lookup))
        .into_iter()
        .map(|e| (e.node, e.kind))
        .collect();
    let atlas = made.atlas_by(&files.plan());
    let trail = build(&Input {
        atlas: &atlas,
        graph: &made.graph,
        roots: &made.roots,
        areas: &made.areas,
        paths: &paths,
        entries: &entries,
        files,
    });
    (atlas, trail)
}

/// No trail files.
fn none() -> TrailFiles {
    TrailFiles::default()
}

/// A trail file with one chapter that needs nothing.
fn hello() -> TrailFiles {
    TrailFiles::of(&[(
        "hello.json",
        r#"{"chapters": [{"id": "hello", "title": "Hello", "goal": "Say hello.", "stage": "own",
            "stops": [{"id": "hello-1", "title": "Hello", "body": ["Hello."]}]}]}"#,
    )])
}

pub(crate) fn one(name: &str) -> Made {
    Made::new(graph(name), &repo(name))
}

fn systems() -> [(&'static str, Made); 2] {
    [
        ("system-notes", Made::system(SystemFixture::notes(&NOTES))),
        ("system-shapes", Made::system(SystemFixture::shapes())),
    ]
}

/// What the contract promises of every place.
fn assert_place(atlas: &Atlas, at: &Anchor, whose: &str) {
    let file = atlas.files.iter().find(|f| f.path == at.file);
    let file = file.unwrap_or_else(|| panic!("{whose}: no file {}", at.file));
    if let Some(span) = at.span {
        assert!(
            span.start >= 1 && span.start <= span.end && span.end <= file.lines,
            "{whose}: {span:?} of {} lines in {}",
            file.lines,
            at.file
        );
    }
    if let Some(node) = &at.node {
        assert!(
            file.symbols.iter().any(|s| s.id == *node),
            "{whose}: {node}"
        );
    }
}

fn assert_question(atlas: &Atlas, trail: &Trail, stage: StageKind, q: &StopQuestion, whose: &str) {
    assert!(!q.text.is_empty() && !q.why.is_empty(), "{whose}");
    for at in &q.proof {
        assert_place(atlas, at, whose);
    }
    let options: HashSet<&String> = q.options.iter().collect();
    assert_eq!(options.len(), q.options.len(), "{whose}: an option twice");
    match q.kind {
        QuestionKind::Choose => {
            assert!(!q.answers.is_empty(), "{whose}: nothing is right");
            assert!(q.answers.len() < q.options.len(), "{whose}: all are right");
            assert!(q.answers.is_sorted_by(|a, b| a < b), "{whose}");
            assert!((*q.answers.last().expect("one") as usize) < q.options.len());
            assert_eq!(
                q.text.contains("Choose all"),
                q.answers.len() > 1,
                "{whose}"
            );
        }
        QuestionKind::Order => assert!(q.options.len() > 2, "{whose}"),
        QuestionKind::Line => {
            let at = q.at.as_ref().expect("code to look in");
            assert_place(atlas, at, whose);
            let span = at.span.expect("lines to look in");
            assert!(!q.lines.is_empty(), "{whose}");
            assert!(q.lines.iter().all(|l| (span.start..=span.end).contains(l)));
        }
        QuestionKind::File => {
            assert!(!q.files.is_empty(), "{whose}");
            for file in &q.files {
                assert!(atlas.files.iter().any(|f| f.path == *file), "{whose}");
            }
        }
        QuestionKind::Part => {
            assert_eq!(stage, StageKind::Stack, "{whose}");
            let parts = &trail.stack.as_ref().expect("a stack").parts;
            assert!(
                !q.parts.is_empty() && q.parts.len() < parts.len(),
                "{whose}"
            );
            assert!(q.parts.iter().all(|id| parts.iter().any(|p| p.id == *id)));
        }
    }
}

fn texts(stop: &Stop) -> impl Iterator<Item = &String> {
    stop.body.iter().chain(&stop.deep)
}

/// What the contract promises of every trail.
pub(crate) fn assert_whole(atlas: &Atlas, trail: &Trail, name: &str) {
    let mut ids = HashSet::new();
    for chapter in &trail.chapters {
        let whose = format!("{name}, {}", chapter.id);
        assert!(ids.insert(&chapter.id), "{whose}: the id twice");
        assert!(!chapter.stops.is_empty(), "{whose}: no stops");
        let flow = chapter.flow.as_ref().map(|id| {
            let flow = trail.flows.iter().find(|f| f.id == *id);
            flow.unwrap_or_else(|| panic!("{whose}: no flow {id}"))
        });
        assert_eq!(flow.is_some(), chapter.stage == StageKind::Flow, "{whose}");
        for stop in &chapter.stops {
            let whose = format!("{name}, {}", stop.id);
            assert!(ids.insert(&stop.id), "{whose}: the id twice");
            assert!(stop.minutes >= 1.0, "{whose}");
            for at in stop.parts.iter().chain(&stop.code).chain(&stop.around) {
                assert_place(atlas, at, &whose);
            }
            for text in texts(stop) {
                for n in 1..10 {
                    let marked = text.contains(&format!("{{{n}}}"));
                    assert!(!marked || n <= stop.parts.len(), "{whose}: {{{n}}}");
                }
                assert_eq!(text.matches('`').count() % 2, 0, "{whose}: {text}");
                assert_eq!(text.matches("**").count() % 2, 0, "{whose}: {text}");
            }
            if let Some(q) = &stop.question {
                assert_question(atlas, trail, chapter.stage, q, &whose);
            }
            if let Some(at) = stop.idea.iter().find_map(|i| i.at.as_ref()) {
                assert_place(atlas, at, &whose);
            }
            assert_eq!(stop.step.is_some(), flow.is_some(), "{whose}");
            if let (Some(flow), Some(step)) = (flow, &stop.step) {
                assert!(flow.steps.iter().any(|s| s.id == *step), "{whose}");
            }
            if let Some(part) = &stop.part {
                let parts = &trail.stack.as_ref().expect("a stack").parts;
                assert!(parts.iter().any(|p| p.id == *part), "{whose}: {part}");
            }
        }
    }
    for flow in &trail.flows {
        let whose = format!("{name}, {}", flow.id);
        let actors: BTreeSet<&str> = flow.actors.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(actors.len(), flow.actors.len(), "{whose}: an actor twice");
        assert!(!flow.ways.is_empty(), "{whose}");
        for step in &flow.steps {
            assert!(
                actors.contains(step.from.as_str()),
                "{whose}: {}",
                step.from
            );
            assert!(actors.contains(step.to.as_str()), "{whose}: {}", step.to);
            if let Some(at) = &step.at {
                assert_place(atlas, at, &whose);
            }
        }
        for id in flow.ways.iter().flat_map(|w| &w.steps) {
            assert!(flow.steps.iter().any(|s| s.id == *id), "{whose}: {id}");
        }
    }
    for starter in &trail.starters {
        assert!(ids.contains(&starter.stop), "{name}: {}", starter.stop);
    }
    if let Some(stack) = &trail.stack {
        let parts: BTreeSet<&str> = stack.parts.iter().map(|p| p.id.as_str()).collect();
        assert!(
            parts.len() == stack.parts.len() && parts.len() > 1,
            "{name}"
        );
        for u in &stack.uses {
            assert!(parts.contains(u.from.as_str()) && parts.contains(u.to.as_str()));
        }
    }
}

#[test]
fn every_fixture_gives_a_whole_trail_that_does_not_change() {
    let repos = TREES.map(|name| (name, one(name)));
    for (name, made) in repos.into_iter().chain(systems()) {
        for files in [none(), hello()] {
            let aside = files.telling().next().is_some();
            let (atlas, mut trail) = trail_of(&made, &files);
            assert_whole(&atlas, &trail, name);
            assert_eq!(trail, trail_of(&made, &files).1, "{name}");
            if aside {
                assert_eq!(trail.author, TrailAuthor::Written, "{name}");
                assert_eq!(trail.chapters.remove(0).id, "hello", "{name}");
            }
            assert!(trail.chapters.iter().all(|c| c.aside == aside), "{name}");
            let kinds: BTreeSet<&str> = trail
                .chapters
                .iter()
                .map(|c| match c.stage {
                    StageKind::Stack => "areas",
                    StageKind::Flow => "request",
                    _ => "near",
                })
                .collect();
            assert_eq!(kinds.contains("areas"), !aside, "{name}");
            assert!(kinds.contains("near"), "{name}");
            // The two repositories of shapes hold types and no chain of calls.
            assert_eq!(kinds.contains("request"), name != "system-shapes", "{name}");
            let mut stops = trail.chapters.iter().flat_map(|c| &c.stops);
            assert!(stops.any(|s| s.question.is_some()), "{name}");
        }
    }
}

/// The trail as a page of text, to be read by a person.
fn page(trail: &Trail) -> String {
    let mut out = format!("{}\n", trail.blurb);
    for s in &trail.starters {
        let _ = writeln!(out, "> {} -> {}", s.question, s.stop);
    }
    for f in &trail.flows {
        let _ = writeln!(out, "\n~ {} ({})", f.ask, f.title);
        for s in &f.steps {
            let back = if s.returns { "<-" } else { "->" };
            let _ = writeln!(out, "  {} {back} {}: {}", s.from, s.to, s.message);
        }
    }
    for c in &trail.chapters {
        let _ = writeln!(out, "\n# {}\n{}\n{}", c.title, c.goal, c.can.join("; "));
        for s in &c.stops {
            let _ = writeln!(
                out,
                "\n## {} [{}] {} min\n{}",
                s.title, s.id, s.minutes, s.short
            );
            for text in &s.body {
                let _ = writeln!(out, "{text}");
            }
            for text in &s.deep {
                let _ = writeln!(out, "deep: {text}");
            }
            for (at, n) in s.parts.iter().zip(1..) {
                let _ = writeln!(out, "{{{n}}} {}", place(at));
            }
            for at in &s.code {
                let _ = writeln!(out, "read {}", place(at));
            }
            if let Some(i) = &s.idea {
                let line = i.at.as_ref().and_then(|a| a.span).map_or(0, |s| s.start);
                let _ = writeln!(out, "idea: {}, line {line}", i.title);
            }
            if let Some(q) = &s.question {
                let _ = writeln!(out, "? {}", q.text);
                for (option, n) in q.options.iter().zip(0..) {
                    let right = if q.answers.contains(&n) { "x" } else { " " };
                    let _ = writeln!(out, "  [{right}] {option}");
                }
                for line in &q.lines {
                    let _ = writeln!(out, "  line {line}");
                }
                for right in q.files.iter().chain(&q.parts) {
                    let _ = writeln!(out, "  {right}");
                }
                if let Some(hint) = &q.hint {
                    let _ = writeln!(out, "  hint: {hint}");
                }
                let _ = writeln!(out, "  = {}", q.why);
                for at in &q.proof {
                    let _ = writeln!(out, "  see {}", place(at));
                }
            }
        }
    }
    out
}

fn place(at: &Anchor) -> String {
    let mut out = at.file.clone();
    if let Some(span) = at.span {
        let _ = write!(out, ":{}-{}", span.start, span.end);
    }
    if let Some(note) = &at.note {
        let _ = write!(out, " {note}");
    }
    if let (Some(Confidence::Inferred), Some(score)) = (&at.confidence, at.score) {
        let _ = write!(out, " ({score})");
    }
    out
}

/// Every sentence and question of the sample repository, as a reader meets
/// them. After a change that is meant, write the page anew with
/// `CAIRN_UPDATE_GOLDEN=1 cargo test -p cairn-paths trail` and read the difference.
#[test]
fn the_page_of_rust_notes_reads_as_it_should() {
    let (_, trail) = trail_of(&one("rust-notes"), &none());
    let page = page(&trail);
    let kept =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/trail/golden/rust-notes.md");
    if std::env::var_os("CAIRN_UPDATE_GOLDEN").is_some() {
        std::fs::write(&kept, &page).expect("the page is written");
    }
    let kept = std::fs::read_to_string(&kept).expect("the page is there");
    for (now, before) in page.lines().zip(kept.lines()) {
        assert_eq!(now, before);
    }
    assert_eq!(page.lines().count(), kept.lines().count());
}

/// A choice that is offered as wrong is not to be found in the code either.
#[test]
fn no_wrong_choice_is_right() {
    for name in TREES {
        let made = one(name);
        let (atlas, trail) = trail_of(&made, &none());
        let index = index::Index::new(&atlas, &made.graph, &made.roots);
        let stops = trail.chapters.iter().flat_map(|c| &c.stops);
        for stop in stops {
            let Some(q) = &stop.question else { continue };
            if !q.text.starts_with("Read the code.") {
                continue;
            }
            let at = &stop.parts[0];
            let file = index.find_file(&at.file).expect("the file");
            for (option, n) in q.options.iter().zip(0..) {
                let name = option.trim_matches('`');
                let name = name.rsplit([':', '.']).next().expect("a name");
                let there = index.mentions(file, at.span, name);
                assert_eq!(there, q.answers.contains(&n), "{}: {option}", stop.id);
            }
        }
    }
}

#[test]
fn a_system_names_the_repository_of_each_chapter() {
    for (name, made) in systems() {
        let (_, trail) = trail_of(&made, &none());
        let (land, others) = trail.chapters.split_first().expect("chapters");
        assert_eq!(land.id, "g-areas", "{name}");
        assert_eq!(land.stops.len(), trail.stack.expect("a stack").parts.len());
        for chapter in others {
            assert!(chapter.title.contains(" in "), "{name}: {}", chapter.title);
        }
    }
}

#[test]
fn chapters_beside_a_written_trail_leave_out_the_areas_and_the_settings() {
    let (_, trail) = trail_of(&one("rust-notes"), &hello());
    assert_eq!(trail.chapters[1].id, "g-request");
    let files = trail.chapters[1..].iter().flat_map(|c| &c.stops);
    let files: Vec<&str> = files.map(|s| s.parts[0].file.as_str()).collect();
    assert!(!files.contains(&"Cargo.toml"));
    assert!(files.contains(&"src/router.rs"));
}

#[test]
fn a_graph_with_nothing_to_tell_gives_an_empty_trail() {
    let dir = tempfile::tempdir().expect("a directory");
    let graph = crate::hierarchy::testing::GraphJson::new().graph();
    let made = Made::new(graph, dir.path());
    let (atlas, trail) = trail_of(&made, &none());
    assert!(atlas.files.is_empty() && trail.chapters.is_empty());
    assert!(trail.flows.is_empty() && trail.starters.is_empty());
    assert_eq!((trail.stack, trail.blurb.as_str()), (None, ""));
}

/// Functions that each call the next on line 2: the path, the name and the text
/// of a file for each.
fn chain(files: &[(&str, &str, &str)]) -> (Atlas, Trail) {
    let dir = tempfile::tempdir().expect("a directory");
    let mut json = crate::hierarchy::testing::GraphJson::new();
    let mut before: Option<String> = None;
    for &(path, name, text) in files {
        let at = dir.path().join(path);
        std::fs::create_dir_all(at.parent().expect("a folder")).expect("the folder");
        std::fs::write(at, text).expect("the file");
        let id = path.replace(['/', '.', '-'], "_") + name;
        json.file(path, Some(1));
        json.sym(&id, &format!("{name}()"), path, 1, Some(1));
        if let Some(before) = before.replace(id.clone()) {
            json.edge(&before, &id, "calls", "EXTRACTED");
        }
    }
    let mut json = json.to_json();
    for link in json["links"].as_array_mut().expect("the links") {
        link["source_location"] = "L2".into();
    }
    let graph = cairn_graph::load::parse_graph(json.to_string().as_bytes()).expect("a graph");
    trail_of(&Made::new(graph, dir.path()), &none())
}

/// `src/note-store.rs` and `src/note/store.rs` give one name when what is not a
/// letter becomes `-`.
#[test]
fn two_files_with_like_names_are_two_actors() {
    let (atlas, trail) = chain(&[
        ("src/main.rs", "main", "fn main() {\n    save();\n}\n"),
        (
            "src/note-store.rs",
            "save",
            "pub fn save() {\n    write();\n}\n",
        ),
        ("src/note/store.rs", "write", "pub fn write() {}\n"),
    ]);
    assert_whole(&atlas, &trail, "like names");
    let [flow] = trail.flows.as_slice() else {
        panic!("{} flows", trail.flows.len());
    };
    let actors: Vec<&str> = flow.actors.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(
        actors,
        ["src-main-rs", "src-note-store-rs", "src-note-store-rs-2"]
    );
    let steps = flow.steps.iter().map(|s| (s.from.as_str(), s.to.as_str()));
    assert_eq!(
        steps.collect::<Vec<_>>(),
        [
            (actors[0], actors[0]),
            (actors[0], actors[1]),
            (actors[1], actors[2]),
            (actors[2], actors[0]),
        ]
    );
}

/// The graph keeps one line for a pair of functions. A second call that the
/// reader can see would be marked wrong.
#[test]
fn nobody_is_asked_for_a_call_that_stands_there_twice() {
    let first = |main: &str| {
        let (_, trail) = chain(&[
            ("src/main.rs", "main", main),
            ("src/save.rs", "save", "pub fn save() {\n    write();\n}\n"),
            ("src/write.rs", "write", "pub fn write() {}\n"),
        ]);
        let flow = trail.chapters.iter().find(|c| c.stage == StageKind::Flow);
        flow.expect("a flow").stops[0].question.clone()
    };
    let asked = first("fn main() {\n    save();\n}\n").expect("a question");
    assert_eq!((asked.kind, asked.lines), (QuestionKind::Line, vec![2]));
    let twice = first("fn main() {\n    save();\n    save();\n}\n");
    assert_ne!(twice.map(|q| q.kind), Some(QuestionKind::Line));
}
