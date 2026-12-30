use std::fs;

use cairn_core::trail::{
    Anchor, Chapter, QuestionKind, StageKind, Stop, StopQuestion, Trail, TrailAuthor,
};
use serde_json::{Value, json};

use super::*;
use crate::trail::tests::{assert_whole, one, trail_of};

/// The trail of the sample repository with one trail file.
fn trail(file: &Value) -> Trail {
    trail_with(&[("a.json", &file.to_string())])
}

fn trail_with(files: &[(&str, &str)]) -> Trail {
    let made = one("rust-notes");
    let (atlas, trail) = trail_of(&made, &TrailFiles::of(files));
    assert_whole(&atlas, &trail, "rust-notes");
    trail
}

/// A chapter `c` on `stage` with these stops.
fn chapter(stage: &str, stops: Value) -> Value {
    json!({"id": "c", "title": "One", "goal": "Know one thing.", "stage": stage, "stops": stops})
}

/// The one stop `s` of a trail, made from `keys`.
fn stop(keys: &Value) -> (Stop, Vec<String>) {
    let mut stop = json!({"id": "s", "title": "A stop"});
    let map = stop.as_object_mut().expect("an object");
    map.extend(keys.as_object().expect("an object").clone());
    let mut trail = trail(&json!({"chapters": [chapter("code", json!([stop]))]}));
    let said = said_of(&trail);
    (trail.chapters.remove(0).stops.remove(0), said)
}

/// The problems, each with its place.
fn said_of(trail: &Trail) -> Vec<String> {
    let said = trail.problems.iter();
    said.map(|p| format!("{}: {}", p.place, p.message))
        .collect()
}

fn lines(at: &Anchor) -> (u32, u32) {
    at.span.map_or((0, 0), |s| (s.start, s.end))
}

#[test]
fn a_place_is_a_file_a_symbol_or_a_line() {
    let (stop, said) = stop(&json!({
        "body": ["{1} {2} {3} {4} {5}"],
        "parts": [
            {"f": "src/store.rs", "n": "the file"},
            {"f": "src/store.rs", "s": "Store"},
            {"f": "src/store.rs", "s": "MemoryStore::load"},
            {"f": "src/store.rs", "m": "self.next_id += 1;"},
            {"f": "src/store.rs", "s": "MemoryStore::load", "m": "NotesError"},
        ],
    }));
    let places: Vec<_> = stop.parts.iter().map(lines).collect();
    // The last one is in the first line of the function and in its body.
    assert_eq!(places, [(0, 0), (8, 11), (38, 40), (28, 28)]);
    assert_eq!(said, ["s: 2 lines of `src/store.rs` hold `NotesError`"]);
    assert_eq!(stop.body, ["{1} {2} {3} {4}"]);
    assert_eq!(stop.parts[0].note.as_deref(), Some("the file"));
    assert!(stop.parts[1].node.is_some() && stop.parts[3].node.is_none());
    assert_eq!(
        stop.code, stop.parts,
        "what is there to read, when nothing else is said"
    );
}

#[test]
fn a_place_that_is_gone_or_unclear_is_dropped_and_told() {
    let (stop, said) = stop(&json!({
        "body": ["`a` {1}, `b` {2}, `c` {3} and `d` {4}."],
        "deep": ["More on {5} and {4}, not on {9}."],
        "parts": [
            {"f": "src/gone.rs"},
            {"f": "src/store.rs", "s": "Gone"},
            {"f": "src/model.rs", "s": "Note"},
            {"f": "src/store.rs", "s": "MemoryStore::save", "m": "no such text"},
            {"f": "src/store.rs", "s": "Store"},
        ],
        "code": [],
    }));
    assert_eq!(stop.body, ["`a`, `b`, `c` {1} and `d`."]);
    assert_eq!(stop.deep, ["More on {2} and, not on."]);
    assert_eq!((stop.parts.len(), stop.code.len()), (2, 0));
    assert_eq!(
        said,
        [
            "s: there is no file `src/gone.rs` on the map",
            "s: `src/store.rs` has no symbol `Gone`",
            "s: no line of `src/store.rs` holds `no such text`",
            "s: `{9}` is in the text, and there is no place 9",
        ]
    );
}

#[test]
fn a_name_that_two_symbols_share_needs_its_owner() {
    let places = json!({"parts": [
        {"f": "src/store.rs", "s": "save"},
        {"f": "src/store.rs", "s": "Store::save"},
        {"f": "src/store.rs", "s": "MemoryStore"},
    ]});
    let (stop, said) = stop(&places);
    // `MemoryStore` is the struct and not its two blocks of methods.
    let places: Vec<_> = stop.parts.iter().map(lines).collect();
    assert!(places.contains(&(14, 17)), "{places:?} {said:?}");
    assert_eq!(said.len(), 3 - places.len(), "{said:?}");
}

/// The question of a stop on `stage`, and what was said about it.
fn question(stage: &str, question: Value) -> (Option<StopQuestion>, Vec<String>) {
    let parts = json!([
        {"id": "store", "title": "Store", "paths": ["src/store.rs"]},
        {"id": "service", "title": "Service", "paths": ["src/service.rs"]},
        {"id": "router", "title": "Router", "paths": ["src/router.rs", "src/handler.rs"]},
    ]);
    let mut q = json!({"text": "Which?", "why": "Because."});
    let map = q.as_object_mut().expect("an object");
    map.extend(question.as_object().expect("an object").clone());
    let stops = json!([{"id": "s", "title": "A stop", "question": q}]);
    let mut trail = trail(&json!({
        "stack": {"noun": "part", "parts": parts},
        "chapters": [chapter(stage, stops)],
    }));
    let said = said_of(&trail);
    (trail.chapters.remove(0).stops.remove(0).question, said)
}

#[test]
fn a_question_for_a_line_looks_at_the_comment_too() {
    let (q, said) = question(
        "code",
        json!({"kind": "line", "at": {"f": "src/store.rs", "s": "Store"}, "line": "fn load", "before": 2}),
    );
    let q = q.expect("a question");
    assert_eq!(lines(q.at.as_ref().expect("code")), (5, 11), "{said:?}");
    assert_eq!(q.lines, [10]);
    assert_eq!(lines(&q.proof[0]), (10, 10));
    assert_eq!(q.proof[0].note.as_deref(), Some("this line"));
}

#[test]
fn a_question_whose_answer_is_gone_is_not_asked() {
    let store = json!({"f": "src/store.rs", "s": "Store"});
    let gone = json!([{"f": "src/store.rs", "s": "Gone"}]);
    let cases = [
        (
            json!({"kind": "line", "at": store, "line": "fn gone"}),
            "no line of",
        ),
        (
            json!({"kind": "line", "at": store, "line": "fn "}),
            "2 lines of",
        ),
        (json!({"kind": "line", "line": "fn load"}), "needs `at`"),
        (
            json!({"kind": "file", "files": ["src/store.rs", "src/gone.rs"]}),
            "no file",
        ),
        (json!({"kind": "file"}), "no right file"),
        (
            json!({"kind": "choose", "options": ["a", "b"], "answers": [0], "proof": gone}),
            "no symbol",
        ),
        (
            json!({"kind": "choose", "options": ["a", "b"], "answers": [2]}),
            "positions",
        ),
        (
            json!({"kind": "choose", "options": ["a", "b"], "answers": [1, 0, 1]}),
            "positions",
        ),
        (
            json!({"kind": "choose", "options": ["a", "b"]}),
            "positions",
        ),
        (
            json!({"kind": "order", "options": ["a"]}),
            "nothing to put in order",
        ),
        (
            json!({"kind": "order", "options": ["a", "b", "a"]}),
            "are the same",
        ),
        (
            json!({"kind": "choose", "options": ["a", "b", "a"], "answers": [0]}),
            "are the same",
        ),
        (json!({"kind": "part", "parts": ["gone"]}), "no part `gone`"),
        (
            json!({"kind": "part", "parts": ["store"]}),
            "only be clicked",
        ),
    ];
    for (asked, reason) in cases {
        let (q, said) = question("code", asked.clone());
        assert_eq!(q, None, "{asked}");
        assert!(said.len() == 1 && said[0].contains(reason), "{said:?}");
    }
}

#[test]
fn the_parts_of_a_stack_answer_from_the_code() {
    let ask = |q: Value| {
        let (q, said) = question("stack", q);
        assert!(said.is_empty(), "{said:?}");
        q.expect("a question").parts
    };
    assert_eq!(
        ask(json!({"kind": "part", "using": "store"})),
        ["service", "router"]
    );
    assert_eq!(ask(json!({"kind": "part", "unused": true})), ["router"]);
    assert_eq!(ask(json!({"kind": "part", "parts": ["store"]})), ["store"]);
    let (q, said) = question("stack", json!({"kind": "part", "using": "router"}));
    assert_eq!((q, said), (None, vec!["s: no part is right".to_owned()]));
}

/// The router calls the handlers and the service the store, so the two halves use
/// each other. The first has more links, and the drawing has no arrow back.
#[test]
fn a_part_that_uses_another_a_little_is_no_wrong_answer() {
    let ask = |q: Value| {
        let mut q = q;
        q["kind"] = json!("part");
        q["text"] = json!("Which?");
        q["why"] = json!("Because.");
        let trail = trail(&json!({
            "stack": {"noun": "part", "parts": [
                {"id": "ends", "title": "Ends", "paths": ["src/store.rs", "src/router.rs"]},
                {"id": "middle", "title": "Middle", "paths": ["src/service.rs", "src/handler.rs"]},
                {"id": "start", "title": "Start", "paths": ["src/main.rs", "src/app.rs"]},
            ]},
            "chapters": [chapter("stack", json!([{"id": "s", "title": "A stop", "question": q}]))],
        }));
        let stack = trail.stack.as_ref().expect("a stack");
        let uses: Vec<_> = stack.uses.iter().map(|u| (&*u.from, &*u.to)).collect();
        assert_eq!(
            uses,
            [("ends", "middle"), ("start", "ends"), ("start", "middle")]
        );
        assert_eq!(said_of(&trail), [""; 0]);
        let stop = &trail.chapters[0].stops[0];
        stop.question.clone().expect("a question").parts
    };
    assert_eq!(ask(json!({"using": "ends"})), ["middle", "start"]);
    assert_eq!(ask(json!({"using": "middle"})), ["ends", "start"]);
    assert_eq!(ask(json!({"unused": true})), ["start"]);
}

#[test]
fn a_stack_has_only_so_many_parts() {
    let part = |n| json!({"id": format!("p{n}"), "title": "A part", "paths": ["src/store.rs"]});
    let parts: Vec<Value> = (0..MAX_STACK_PARTS + 2).map(part).collect();
    let trail = trail(&json!({
        "stack": {"noun": "part", "parts": parts},
        "chapters": [chapter("stack", json!([{"id": "s", "title": "A stop"}]))],
    }));
    let said = said_of(&trail);
    assert_eq!(
        said,
        ["stack: a stack has at most 64 parts, so the last 2 are left out"]
    );
    assert_eq!(trail.stack.expect("a stack").parts.len(), MAX_STACK_PARTS);
}

fn a_flow() -> Value {
    json!({
        "id": "f", "title": "Run it", "ask": "What happens when it runs?",
        "actors": [{"id": "main", "title": "main"}, {"id": "app", "title": "app", "words": ["app"]}],
        "steps": [
            {"id": "a", "from": "main", "to": "app", "message": "a request", "title": "Main asks",
             "body": ["`main` builds a request {1}. Then it waits."], "deep": ["It is one line {1}."],
             "at": {"f": "src/main.rs", "m": "Request::build", "n": "built here"}, "purpose": "p"},
            {"id": "b", "from": "app", "to": "main", "returns": true, "message": "an answer",
             "title": "App answers", "body": ["Here {1}."], "at": {"f": "src/app.rs", "s": "gone"}},
            {"id": "c", "from": "app", "to": "nobody", "message": "x", "title": "x", "body": [],
             "at": {"f": "src/app.rs"}},
        ],
        "ways": [
            {"id": "all", "title": "All of it", "steps": ["a", "b"]},
            {"id": "none", "title": "Nothing", "steps": ["c"]},
            {"id": "half", "title": "Half", "when": ["`x` is set"], "steps": ["a", "c", "z"]},
        ],
        "phases": [{"title": "Begin", "steps": ["a"]}, {"title": "End", "steps": ["c"]}],
        "comparisons": [
            {"question": "Does it end?", "answers": ["yes", "no", "half"]},
            {"question": "Is it fast?", "answers": ["yes"]},
        ],
    })
}

#[test]
fn a_stop_takes_from_its_step_what_it_does_not_say() {
    let stops = json!([
        {"id": "s-1", "step": "a"},
        {"id": "s-2", "step": "b", "title": "My words", "short": "Short.", "body": ["Mine."]},
        {"id": "s-3", "step": "c", "title": "Its step is gone"},
        {"id": "s-4", "title": "It has none"},
    ]);
    let mut c = chapter("flow", stops);
    c["flow"] = json!("f");
    let purpose = json!({"id": "p", "title": "P", "summary": "", "rule": "", "code": []});
    let trail = trail(&json!({"flows": [a_flow()], "purposes": [purpose], "chapters": [c]}));

    let flow = &trail.flows[0];
    assert_eq!(flow.author, TrailAuthor::Written);
    let steps: Vec<_> = flow.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(steps, ["a", "b"], "a step needs both its ends");
    assert_eq!(flow.steps[0].purpose.as_deref(), Some("p"));
    assert_eq!(
        (flow.steps[1].at.is_none(), flow.steps[1].body[0].as_str()),
        (true, "Here.")
    );
    let ways: Vec<_> = flow
        .ways
        .iter()
        .map(|w| (w.id.as_str(), w.steps.len()))
        .collect();
    assert_eq!(ways, [("all", 2), ("half", 1)]);
    assert_eq!(flow.phases.len(), 1);
    assert_eq!(flow.comparisons.len(), 1);
    assert_eq!(flow.comparisons[0].answers, ["yes", "half"]);

    let stops = &trail.chapters[0].stops;
    assert_eq!(stops.len(), 2);
    assert_eq!(stops[0].title, "Main asks");
    assert_eq!(stops[0].short, "`main` builds a request.");
    assert_eq!(stops[0].body, flow.steps[0].body);
    assert_eq!(stops[0].parts[0].note.as_deref(), Some("a request"));
    assert_eq!(stops[0].code[0].note.as_deref(), Some("built here"));
    assert_eq!(
        (stops[1].title.as_str(), stops[1].body[0].as_str()),
        ("My words", "Mine.")
    );
    assert_eq!(stops[1].step.as_deref(), Some("b"));
    assert_eq!(
        said_of(&trail),
        [
            "f/b: `src/app.rs` has no symbol `gone`",
            "f/c: there is no actor `nobody`",
            "f/half: there is no step `z`",
            "f: \"Is it fast?\" has not one answer for each way",
            "s-4: on this stage a stop needs a `step`",
        ]
    );
}

/// `{1}` in the text of a step is where the step happens. A stop with places of
/// its own must not have it point at the first of those.
#[test]
fn a_number_in_the_text_of_a_step_points_at_no_other_place() {
    let store = json!({"f": "src/store.rs", "s": "Store"});
    let here = json!({"f": "src/main.rs", "m": "Request::build"});
    let stops = json!([
        {"id": "s-1", "step": "a", "parts": [store]},
        {"id": "s-2", "step": "a", "parts": [here, store], "deep": ["And {2}."]},
    ]);
    let mut c = chapter("flow", stops);
    c["flow"] = json!("f");
    let trail = trail(&json!({"flows": [a_flow()], "chapters": [c]}));
    let [first, second] = trail.chapters[0].stops.as_slice() else {
        panic!("two stops");
    };
    assert_eq!(first.body, ["`main` builds a request. Then it waits."]);
    assert_eq!(first.deep, ["It is one line."]);
    assert_eq!(second.body, ["`main` builds a request {1}. Then it waits."]);
    assert_eq!(second.deep, ["And {2}."]);
    let said = said_of(&trail);
    assert!(said.iter().all(|s| !s.starts_with("s-")), "{said:?}");
}

#[test]
fn a_drawing_brings_its_places_along() {
    let (stop, said) = stop(&json!({"drawing": {"kind": "chain", "data": {
        "rows": [{"title": "A row", "steps": [
            {"f": "src/store.rs", "s": "Store", "n": "x"}, {"f": "src/store.rs", "s": "Gone"},
        ]}],
        "f": 3, "note": {"f": "text", "other": 1},
    }}}));
    let data = stop.drawing.expect("a drawing").data;
    let at: Anchor = serde_json::from_value(data["rows"][0]["steps"][0].clone()).expect("a place");
    assert_eq!((lines(&at), at.node.is_some()), ((8, 11), true));
    assert_eq!(data["rows"][0]["steps"][1], Value::Null);
    assert_eq!(
        (&data["f"], &data["note"]["f"]),
        (&json!(3), &json!("text"))
    );
    assert_eq!(said, ["s: `src/store.rs` has no symbol `Gone`"]);
}

#[test]
fn what_rests_on_a_lost_place_goes_and_the_rest_stays() {
    let gone = json!({"f": "src/store.rs", "s": "Gone"});
    let here = json!({"f": "src/store.rs", "s": "Store"});
    let (stop, said) = stop(&json!({
        "asks": [
            {"question": "Why?", "answer": "So.", "proof": [here, gone]},
            {"question": "How?", "answer": "Thus.", "proof": [here]},
        ],
        "trap": {"said": "It is a struct.", "right": "It is a trait.", "at": gone},
        "idea": {"language": "Rust", "title": "Trait", "text": "A promise.", "at": gone},
        "reach_of": here,
    }));
    assert_eq!(stop.asks.len(), 1);
    assert_eq!((stop.trap, stop.idea.expect("kept").at), (None, None));
    assert!(stop.reach_of.is_some());
    assert_eq!(said.len(), 3, "{said:?}");
}

#[test]
fn an_id_is_new_and_not_one_of_the_graph() {
    let stop = |id: &str| json!({"id": id, "title": "x"});
    let stops = json!([stop("a"), stop("a"), stop("g-core"), stop("a/b"), stop("")]);
    let trail = trail(&json!({
        "chapters": [chapter("own", stops), chapter("own", json!([stop("z")]))],
        "routes": [
            {"id": "r", "title": "R", "summary": "", "stops": ["a", "nowhere", "g-core", "a"]},
            {"id": "e", "title": "E", "summary": "", "stops": ["nowhere"]},
            {"id": "w", "title": "W", "summary": ""},
        ],
        "starters": [
            {"question": "a?", "shows": "", "stop": "a", "glyph": "seq"},
            {"question": "b?", "shows": "", "stop": "nowhere", "glyph": "seq"},
        ],
    }));
    assert_eq!(trail.chapters[0].stops.len(), 1);
    assert_eq!(trail.chapters.iter().filter(|c| !c.aside).count(), 1);
    let routes: Vec<_> = trail
        .routes
        .iter()
        .map(|r| (r.id.as_str(), &r.stops))
        .collect();
    assert_eq!(routes, [("r", &Some(vec!["a".to_owned()])), ("w", &None)]);
    assert_eq!(trail.starters.len(), 1);
    let said = said_of(&trail);
    assert_eq!(said.len(), 4 + 1 + 5 + 1, "{said:#?}");
    assert!(said.contains(&"r: the route has the stop `a` twice".to_owned()));
}

#[test]
fn a_stage_without_its_drawing_shows_the_code() {
    let stops = json!([{"id": "s", "title": "x", "boxes": ["one"], "part": "store"}]);
    let trail = trail(&json!({"chapters": [chapter("picture", stops)]}));
    assert_eq!(trail.chapters[0].stage, StageKind::Code);
    assert!(trail.chapters[0].stops[0].boxes.is_empty());
    assert_eq!(
        said_of(&trail),
        ["c: the stage needs a picture, so it shows the code"]
    );
}

#[test]
fn a_picture_keeps_what_fits() {
    let a_box = |id: &str, column: f64, width: f64, path: &str| json!({"id": id, "row": 0, "column": column, "width": width, "title": id, "paths": [path]});
    let trail = trail(&json!({
        "picture": {
            "boxes": [a_box("a", 0.0, 3.0, "src/"), a_box("b", 3.0, 3.0, "gone/"), a_box("c", 4.0, 3.0, "")],
            "arrows": [{"from": "a", "to": "b"}, {"from": "a", "to": "c"}, {"from": "d", "to": "a"}],
            "unseen": [{"from": "a", "to": "b", "why": "a process"}],
        },
        "chapters": [chapter("picture", json!([{"id": "s", "title": "x", "boxes": ["b", "c", "*", "q"]}]))],
    }));
    let picture = trail.picture.as_ref().expect("a picture");
    assert_eq!(
        (
            picture.boxes.len(),
            picture.arrows.len(),
            picture.unseen.len()
        ),
        (2, 1, 1)
    );
    assert_eq!(trail.chapters[0].stops[0].boxes, ["b", "*"]);
    assert_eq!(
        said_of(&trail),
        [
            "picture/b: no file on the map begins with `gone/`",
            "picture/c: the box does not fit into 6 columns",
            "picture: there is no box `d`",
            "s: there is no box `q`",
        ]
    );
}

#[test]
fn files_are_put_together_by_name_and_the_first_word_counts() {
    let first = r#"{"blurb": "One.", "chapters": [{"id": "b", "title": "B", "goal": "", "stage": "own",
        "stops": [{"id": "b-1", "title": "x"}]}]}"#;
    let second = r#"{"blurb": "Two.", "chapters": [{"id": "a", "title": "A", "goal": "", "stage": "own",
        "stops": [{"id": "a-1", "title": "x"}]}]}"#;
    let trail = trail_with(&[
        ("1.json", first),
        ("2.json", second),
        ("3.json", "{\"blurb\": 1,\n}"),
        ("4.json", r#"{"chapter": []}"#),
    ]);
    assert_eq!(
        (trail.author, trail.blurb.as_str()),
        (TrailAuthor::Written, "One.")
    );
    let ids: Vec<_> = trail
        .chapters
        .iter()
        .map(|c| (c.id.as_str(), c.author, c.aside))
        .collect();
    assert_eq!(ids[0], ("b", TrailAuthor::Written, false));
    assert_eq!(ids[1], ("a", TrailAuthor::Written, false));
    assert_eq!(ids[2], ("g-request", TrailAuthor::Graph, true));
    assert_eq!(
        trail.starters[0].stop, "g-request-main",
        "the graph fills in"
    );
    let files: Vec<_> = trail.problems.iter().map(|p| p.file.as_str()).collect();
    assert_eq!(files, ["3.json", "4.json", "2.json"]);
    assert!(trail.problems[0].message.contains("line 1"));
    assert!(
        trail.problems[1]
            .message
            .contains("unknown field `chapter`")
    );
}

#[test]
fn files_without_a_chapter_leave_the_graphs_trail_as_it_is() {
    let trail = trail(&json!({"blurb": "Mine.", "layers": [
        {"id": "all", "title": "All", "row": 4_294_967_295_u32, "paths": ["src/", "gone/"]},
        {"id": "all", "title": "Again", "row": 0, "paths": [""]},
        {"id": "rest", "title": "Rest", "row": 0, "paths": ["tests/"]},
    ]}));
    assert_eq!(trail.author, TrailAuthor::Graph);
    assert_eq!(trail.blurb, "Mine.");
    assert!(trail.chapters.iter().all(|c| !c.aside));
    assert_eq!(said_of(&trail).len(), 3, "{:?}", trail.problems);
}

#[test]
fn beside_a_stack_without_a_chapter_none_is_about_the_areas() {
    let part =
        |id: &str, path: &str| json!({"id": id, "title": id, "summary": "", "paths": [path]});
    let parts = [part("mine", "src/"), part("more", "tests/")];
    let own = trail(&json!({"stack": {"noun": "crate", "parts": parts}}));
    let graph = trail(&json!({}));
    let stack = own.stack.expect("a stack");
    assert_eq!(stack.parts[0].id, "mine");
    assert_eq!(stack.noun, "part", "neither has a manifest of its own");
    assert_eq!(graph.chapters[0].stage, StageKind::Stack);
    let ids = |of: &[Chapter]| of.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&own.chapters), ids(&graph.chapters[1..]));
    assert!(own.chapters.iter().all(|c| !c.aside));
}

#[test]
fn a_long_list_of_problems_is_cut() {
    let places: Vec<Value> = (0..MAX_PROBLEMS + 5)
        .map(|n| json!({"f": format!("{n}")}))
        .collect();
    let (_, said) = stop(&json!({"parts": places}));
    assert_eq!(said.len(), MAX_PROBLEMS + 1);
    assert_eq!(said[MAX_PROBLEMS], ": 5 more problems are not listed");
}

/// The example has every key and every kind of question.
#[test]
fn the_example_holds_together() {
    let text = include_str!("../../../../../fixtures/trails/rust-notes.json");
    let trail = trail_with(&[("rust-notes.json", text)]);
    assert_eq!(said_of(&trail), [""; 0]);
    let written = trail.chapters.iter().filter(|c| !c.aside);
    let stops: Vec<&Stop> = written.flat_map(|c| &c.stops).collect();
    let kinds: Vec<QuestionKind> = stops
        .iter()
        .filter_map(|s| s.question.as_ref())
        .map(|q| q.kind)
        .collect();
    use QuestionKind::{Choose, File, Line, Order, Part};
    assert_eq!(kinds, [Order, File, Choose, Line, Part]);
    let stack = trail.stack.expect("a stack");
    let uses: Vec<_> = stack.uses.iter().map(|u| (&*u.from, &*u.to)).collect();
    assert_eq!(
        uses,
        [("edge", "service"), ("edge", "store"), ("service", "store")]
    );
    assert_eq!((trail.routes.len(), trail.starters.len()), (2, 2));
}

// ---- the folder

fn repo_with(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a directory");
    fs::create_dir_all(dir.path().join(TRAIL_DIR)).expect("made");
    for (name, bytes) in files {
        fs::write(dir.path().join(TRAIL_DIR).join(name), bytes).expect("written");
    }
    dir
}

fn problems(root: &Path) -> Vec<(String, String)> {
    let files = read(root).parse();
    files
        .problems
        .into_iter()
        .map(|p| (p.file, p.message))
        .collect()
}

#[test]
fn a_repository_without_trail_files_has_none() {
    let dir = tempfile::tempdir().expect("a directory");
    let files = read(dir.path()).parse();
    assert_eq!((files.telling().count(), files.problems.len()), (0, 0));
}

#[test]
fn the_fingerprint_follows_the_files() {
    let dir = repo_with(&[("a.json", b"{}"), ("notes.txt", b"")]);
    let print = || read(dir.path()).fingerprint();
    let first = print();
    assert_eq!(first, print());
    fs::write(dir.path().join(TRAIL_DIR).join("notes.txt"), "x").expect("written");
    assert_eq!(first, print(), "not a trail file");
    fs::write(dir.path().join(TRAIL_DIR).join("a.json"), "{ }").expect("written");
    let second = print();
    assert_ne!(first, second);
    fs::write(dir.path().join(TRAIL_DIR).join("b.json"), "{}").expect("written");
    assert_ne!(second, print());
}

#[test]
fn a_file_or_a_folder_that_is_too_large_is_not_read() {
    let large = vec![b' '; usize::try_from(MAX_TRAIL_BYTES).expect("fits") + 1];
    let dir = repo_with(&[("a.json", &large), ("b.JSON", b"{}")]);
    assert_eq!(
        problems(dir.path()),
        [(
            "a.json".to_owned(),
            "this file is larger than 16 MiB".to_owned()
        )]
    );

    let names: Vec<String> = (0..=MAX_TRAIL_FILES)
        .map(|n| format!("{n:03}.json"))
        .collect();
    let files: Vec<(&str, &[u8])> = names
        .iter()
        .map(|n| (n.as_str(), b"{}".as_slice()))
        .collect();
    let dir = repo_with(&files);
    let files = read(dir.path()).parse();
    assert_eq!(
        (files.files.len(), files.problems.len()),
        (MAX_TRAIL_FILES, 1)
    );
    assert_eq!(files.problems[0].file, TRAIL_DIR);

    for n in 0..MAX_TRAIL_ENTRIES {
        fs::write(dir.path().join(TRAIL_DIR).join(format!("{n}.txt")), "").expect("written");
    }
    let files = read(dir.path()).parse();
    assert_eq!((files.files.len(), files.problems.len()), (0, 1));
}

#[cfg(unix)]
#[test]
fn no_link_is_followed() {
    use std::os::unix::fs::symlink;
    let real = repo_with(&[("a.json", b"{}")]);
    let not_a_link = "this folder is a symbolic link, which is not followed".to_owned();

    let dir = tempfile::tempdir().expect("a directory");
    symlink(real.path().join(".cairn"), dir.path().join(".cairn")).expect("linked");
    assert_eq!(
        problems(dir.path()),
        [(".cairn".to_owned(), not_a_link.clone())]
    );

    let dir = tempfile::tempdir().expect("a directory");
    fs::create_dir(dir.path().join(".cairn")).expect("made");
    symlink(real.path().join(TRAIL_DIR), dir.path().join(TRAIL_DIR)).expect("linked");
    assert_eq!(problems(dir.path()), [(TRAIL_DIR.to_owned(), not_a_link)]);

    let dir = repo_with(&[]);
    symlink(
        real.path().join(TRAIL_DIR).join("a.json"),
        dir.path().join(TRAIL_DIR).join("a.json"),
    )
    .expect("linked");
    fs::create_dir(dir.path().join(TRAIL_DIR).join("b.json")).expect("made");
    let refused = "this is not a regular file".to_owned();
    assert_eq!(
        problems(dir.path()),
        [
            ("a.json".to_owned(), refused.clone()),
            ("b.json".to_owned(), refused)
        ]
    );
}

#[test]
fn a_file_that_is_not_saved_can_be_tried() {
    let dir = repo_with(&[("b.json", b"{}"), ("c.json", b"{}")]);
    let mut raw = read(dir.path());
    let before = raw.fingerprint();
    raw.put("a.json", r#"{"chapters": [], "blurb": "New."}"#);
    raw.put("c.json", r#"{"chapters": 1}"#);
    assert_ne!(raw.fingerprint(), before);
    let files = raw.parse();
    let names: Vec<&str> = files.files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a.json", "b.json"]);
    assert_eq!(files.problems.len(), 1, "the new text is read");
    assert_eq!(files.problems[0].file, "c.json");
}

#[test]
fn a_file_tells_a_trail_when_there_is_more_than_a_map_in_it() {
    let chapters = json!({"chapters": [chapter("code", json!([]))]}).to_string();
    let files = TrailFiles::of(&[
        ("blurb.json", r#"{"blurb": "One thing."}"#),
        ("chapters.json", &chapters),
    ]);
    assert_eq!(files.telling().collect::<Vec<_>>(), ["chapters.json"]);
}

#[test]
fn a_place_can_be_looked_up_alone() {
    let made = one("rust-notes");
    let atlas = made.atlas();
    let places = Places::new(&atlas, &made.graph, &made.roots);
    let store = "src/store.rs";
    let found = places
        .find(store, Some("MemoryStore::save"), Some("self.next_id"))
        .expect_err("two lines");
    assert_eq!(found, "2 lines of `src/store.rs` hold `self.next_id`");
    let found = places.find(store, None, Some("self.next_id += 1;"));
    assert_eq!(lines(&found.expect("there")), (28, 28));

    let save = Some("MemoryStore::save");
    let (shown, line) = places
        .find_line(store, save, "self.next_id += 1;")
        .expect("one line");
    assert_eq!((lines(&shown), line), ((26, 36), 28));
    let gone = places
        .find_line(store, save, "self.gone")
        .expect_err("gone");
    assert_eq!(gone, "no line of `src/store.rs` holds `self.gone`");
}
