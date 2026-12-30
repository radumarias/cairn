//! What the agent answers, and the schemas it answers to.
//!
//! Every field of a schema is required and no other is allowed, since some
//! agents take no other kind: where a field does not apply, the answer is an
//! empty text or an empty list. Reading is more lenient: a field that is
//! missing is empty.
//!
//! An agent answers in the order of the schema, which is that of the alphabet.
//! The names are chosen so that a thing comes before what points at it: `at`
//! before the `body` that says `{1}`, `ways` before `ways_compared`.

use super::Limits;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// A place in the code, named as a trail file names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// The file.
    pub f: String,
    /// The symbol: its name, or `Owner::name`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub s: String,
    /// A piece of the one line that is meant.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub m: String,
    /// What to see there.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub n: String,
}

/// The answer to the first request: what the codebase is made of, and what the
/// chapters are to be about.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outline {
    /// One sentence that says what the codebase is.
    pub blurb: String,
    /// The boxes of the big picture.
    pub boxes: Vec<BoxText>,
    /// Its arrows.
    pub links: Vec<ArrowText>,
    /// What a part of the stack is called.
    pub noun: String,
    /// The parts of the stack.
    pub parts: Vec<PartText>,
    /// The jobs the program does.
    pub purposes: Vec<PurposeText>,
    /// The flows to tell.
    pub flows: Vec<FlowPlan>,
    /// The core ideas to teach.
    pub ideas: Vec<Subject>,
    /// A first change to make.
    pub change: Subject,
}

/// A box of the big picture. Cairn works out where in its row it stands.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct BoxText {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub row: u32,
    pub outside: bool,
    pub paths: Vec<String>,
    pub words: Vec<String>,
    pub key: Vec<Place>,
}

/// An arrow of the big picture.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct ArrowText {
    pub from: String,
    pub to: String,
    /// Why no link of the graph stands for it. Empty when one does.
    pub why: String,
}

/// A part of the stack.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct PartText {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub paths: Vec<String>,
    pub words: Vec<String>,
    pub key: Vec<Place>,
}

/// A job the program does.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct PurposeText {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub rule: String,
    pub code: Vec<Place>,
}

/// A flow that is to be told.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct FlowPlan {
    pub id: String,
    pub title: String,
    pub ask: String,
    pub key: Vec<Place>,
    /// The ids of the flows found before ([`SurveyText`]) that it stands for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<String>,
    /// Whether whoever planned the chapters did not name it: its chapter comes
    /// after theirs.
    #[serde(skip_serializing_if = "is_false")]
    pub further: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// What the agent notes about one batch of the files, before the chapters are
/// planned.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct SurveyText {
    pub modules: Vec<ModuleText>,
    pub flows: Vec<FlowPlan>,
    pub ideas: Vec<Subject>,
}

/// What a module is for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct ModuleText {
    pub path: String,
    pub title: String,
    pub summary: String,
}

/// Something to teach, and the code to teach it with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct Subject {
    pub title: String,
    pub about: String,
    pub key: Vec<Place>,
}

/// A chapter with its stops.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct Lesson {
    pub goal: String,
    pub can: Vec<String>,
    pub stops: Vec<StopText>,
    pub explain: ExplainText,
    pub sheet: SheetText,
}

/// The end of a chapter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct ExplainText {
    pub ask: String,
    pub model: String,
    pub points: Vec<String>,
}

/// A chapter on one page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct SheetText {
    pub question: String,
    pub answer: String,
    pub left_out: Vec<String>,
}

/// A stop. Which of its fields a chapter asks for is up to its schema.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct StopText {
    pub title: String,
    pub body: Vec<String>,
    pub deep: Vec<String>,
    pub comparison: String,
    /// The places the texts point at.
    pub at: Vec<Place>,
    pub boxes: Vec<String>,
    pub part: String,
    pub readers_ask: Vec<AskText>,
    pub idea: Vec<IdeaText>,
    pub trap: Vec<TrapText>,
    pub question: Vec<QuestionText>,
}

/// A question a reader may have, with its answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct AskText {
    pub question: String,
    pub answer: String,
    pub proof: Vec<Place>,
}

/// An idea of the language.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct IdeaText {
    pub language: String,
    pub title: String,
    pub text: String,
    pub at: Place,
}

/// Something that is easy to get wrong.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct TrapText {
    pub said: String,
    pub right: String,
    pub at: Place,
}

/// A question at the end of a stop, see [`Kind`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct QuestionText {
    pub answered_by: Kind,
    pub ask: String,
    pub hint: String,
    pub why: String,
    pub proof: Vec<Place>,
    /// For `choose`: the right options.
    pub right: Vec<String>,
    /// For `choose`: the wrong ones.
    pub wrong: Vec<String>,
    /// For `order`: what to put in order, in the right one.
    pub order: Vec<String>,
    /// For `line`: the code to look in.
    pub at: Place,
    /// For `line`: a piece of the right line.
    pub line: String,
    /// For `file`: the right files.
    pub files: Vec<String>,
    /// For `part`: every part that uses this one is right. Empty for every part
    /// that no other uses.
    pub using: String,
}

/// How a question is answered: as in `cairn_core::trail::QuestionKind`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Kind {
    #[default]
    Choose,
    Order,
    Line,
    File,
    Part,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Choose => "choose",
            Self::Order => "order",
            Self::Line => "line",
            Self::File => "file",
            Self::Part => "part",
        }
    }
}

/// A flow, step by step, with the lesson about it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct FlowText {
    pub goal: String,
    pub can: Vec<String>,
    pub actors: Vec<ActorText>,
    pub steps: Vec<StepText>,
    pub ways: Vec<WayText>,
    pub stretches: Vec<StretchText>,
    pub ways_compared: Vec<ComparisonText>,
    pub explain: ExplainText,
    pub sheet: SheetText,
}

/// Who takes part in a flow.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct ActorText {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
}

/// One arrow of a flow.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct StepText {
    pub id: String,
    pub from: String,
    pub to: String,
    pub returns: bool,
    pub message: String,
    pub title: String,
    pub body: Vec<String>,
    pub deep: Vec<String>,
    pub at: Place,
    pub purpose: String,
    pub question: Vec<QuestionText>,
}

/// One way a flow can go.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct WayText {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub when: Vec<String>,
    pub steps: Vec<String>,
}

/// A stretch of a flow.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct StretchText {
    pub title: String,
    pub steps: Vec<String>,
}

/// One question put to every way.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct ComparisonText {
    pub question: String,
    pub answers: Vec<String>,
}

// ---------------------------------------------------------------------------
// Schemas

/// What the stops of a chapter hold beside their text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StopShape {
    /// `boxes` or `part`, for the drawings that light something up.
    pub lights: Option<Lights>,
    /// Whether a stop has places, answers written in advance, an idea of the
    /// language and a trap.
    pub rich: bool,
    /// How its question can be answered.
    pub kinds: &'static [Kind],
}

/// What a stop lights up in the drawing of its chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lights {
    Boxes,
    Part,
}

pub(super) fn outline_schema(limits: Limits) -> Value {
    object([
        ("blurb", text()),
        (
            "boxes",
            list(
                limits.boxes,
                object([
                    ("id", text()),
                    ("title", text()),
                    ("summary", text()),
                    ("row", number()),
                    ("outside", json!({"type": "boolean"})),
                    ("paths", texts()),
                    ("words", texts()),
                    ("key", keys()),
                ]),
            ),
        ),
        (
            "links",
            list(
                limits.arrows,
                object([("from", text()), ("to", text()), ("why", text())]),
            ),
        ),
        ("noun", text()),
        (
            "parts",
            list(
                limits.parts,
                object([
                    ("id", text()),
                    ("title", text()),
                    ("summary", text()),
                    ("paths", texts()),
                    ("words", texts()),
                    ("key", keys()),
                ]),
            ),
        ),
        (
            "purposes",
            list(
                limits.purposes,
                object([
                    ("id", text()),
                    ("title", text()),
                    ("summary", text()),
                    ("rule", text()),
                    ("code", keys()),
                ]),
            ),
        ),
        (
            "flows",
            list(
                limits.flows,
                object([
                    ("id", text()),
                    ("title", text()),
                    ("ask", text()),
                    ("found", texts()),
                    ("key", keys()),
                ]),
            ),
        ),
        ("ideas", list(limits.ideas, subject())),
        ("change", subject()),
    ])
}

pub(super) fn survey_schema(modules: usize) -> Value {
    let module = object([("path", text()), ("title", text()), ("summary", text())]);
    let flow = object([("title", text()), ("ask", text()), ("key", keys())]);
    object([
        ("modules", list(modules, module)),
        ("flows", list(super::MAX_FOUND_FLOWS, flow)),
        ("ideas", list(super::MAX_FOUND_IDEAS, subject())),
    ])
}

fn subject() -> Value {
    object([("title", text()), ("about", text()), ("key", keys())])
}

pub(super) fn lesson_schema(shape: &StopShape, stops: usize) -> Value {
    let mut stop = vec![
        ("title", text()),
        ("body", texts()),
        ("deep", texts()),
        ("comparison", text()),
    ];
    match shape.lights {
        Some(Lights::Boxes) => stop.push(("boxes", texts())),
        Some(Lights::Part) => stop.push(("part", text())),
        None => {}
    }
    if shape.rich {
        stop.push(("at", list(super::MAX_PLACES, place())));
        stop.push((
            "readers_ask",
            list(
                2,
                object([
                    ("question", text()),
                    ("answer", text()),
                    ("proof", list(super::MAX_PROOF, place())),
                ]),
            ),
        ));
        stop.push((
            "idea",
            list(
                1,
                object([
                    ("language", text()),
                    ("title", text()),
                    ("text", text()),
                    ("at", place()),
                ]),
            ),
        ));
        stop.push((
            "trap",
            list(
                1,
                object([("said", text()), ("right", text()), ("at", place())]),
            ),
        ));
    }
    stop.push(("question", list(1, question(shape.kinds))));
    object([
        ("goal", text()),
        ("can", texts()),
        ("stops", list(stops, object(stop))),
        ("explain", explain()),
        ("sheet", sheet()),
    ])
}

pub(super) fn flow_schema() -> Value {
    object([
        ("goal", text()),
        ("can", texts()),
        (
            "actors",
            list(
                super::MAX_ACTORS,
                object([("id", text()), ("title", text()), ("words", texts())]),
            ),
        ),
        (
            "steps",
            list(
                super::MAX_STEPS,
                object([
                    ("id", text()),
                    ("from", text()),
                    ("to", text()),
                    ("returns", json!({"type": "boolean"})),
                    ("message", text()),
                    ("title", text()),
                    ("body", texts()),
                    ("deep", texts()),
                    ("at", place()),
                    ("purpose", text()),
                    ("question", list(1, question(super::FLOW_KINDS))),
                ]),
            ),
        ),
        (
            "ways",
            list(
                super::MAX_WAYS,
                object([
                    ("id", text()),
                    ("title", text()),
                    ("when", texts()),
                    ("steps", texts()),
                ]),
            ),
        ),
        (
            "stretches",
            list(4, object([("title", text()), ("steps", texts())])),
        ),
        (
            "ways_compared",
            list(4, object([("question", text()), ("answers", texts())])),
        ),
        ("explain", explain()),
        ("sheet", sheet()),
    ])
}

fn explain() -> Value {
    object([("ask", text()), ("model", text()), ("points", texts())])
}

fn sheet() -> Value {
    object([
        ("question", text()),
        ("answer", text()),
        ("left_out", texts()),
    ])
}

fn question(kinds: &[Kind]) -> Value {
    let names: Vec<&str> = kinds.iter().map(|k| k.name()).collect();
    let has = |k: Kind| kinds.contains(&k);
    let mut fields = vec![
        ("answered_by", json!({"type": "string", "enum": names})),
        ("ask", text()),
        ("hint", text()),
        ("why", text()),
        ("proof", list(super::MAX_PROOF, place())),
    ];
    if has(Kind::Choose) {
        fields.push(("right", texts()));
        fields.push(("wrong", texts()));
    }
    if has(Kind::Order) {
        fields.push(("order", texts()));
    }
    if has(Kind::Line) {
        fields.push(("at", key()));
        fields.push(("line", text()));
    }
    if has(Kind::File) {
        fields.push(("files", texts()));
    }
    if has(Kind::Part) {
        fields.push(("using", text()));
    }
    object(fields)
}

/// A place with all it can have.
fn place() -> Value {
    object([("f", text()), ("s", text()), ("m", text()), ("n", text())])
}

/// A file or a symbol.
fn key() -> Value {
    object([("f", text()), ("s", text())])
}

fn keys() -> Value {
    list(super::MAX_KEYS, key())
}

fn text() -> Value {
    json!({"type": "string"})
}

fn number() -> Value {
    json!({"type": "integer"})
}

fn texts() -> Value {
    json!({"type": "array", "items": {"type": "string"}})
}

fn list(max: usize, items: Value) -> Value {
    json!({"type": "array", "maxItems": max, "items": items})
}

fn object(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let properties: Map<String, Value> = fields
        .into_iter()
        .map(|(name, schema)| (name.to_owned(), schema))
        .collect();
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": properties.keys().collect::<Vec<_>>(),
        "properties": properties,
    })
}
