//! The trail: chapters of lessons about a codebase, the flows and drawings
//! behind them, and the reader's place in it. See `docs/design/learn.md`.
//!
//! A trail is made from the graph, from trail files, or from both. Every place
//! in the code it names is an [`Anchor`] the server has checked.

mod reading;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::graph::{Confidence, Span};
use crate::id::NodeId;

pub use self::reading::{Pins, longest_match};

/// A place in the code that a lesson rests on. The server has checked it: the
/// file is one of [`Atlas::files`](crate::atlas::Atlas::files), it has the lines, and the graph has the
/// node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// The file, one of [`Atlas::files`](crate::atlas::Atlas::files).
    pub file: String,
    /// The lines meant. `None` for the file as a whole.
    pub span: Option<Span>,
    /// The symbol meant. `None` for a file or for single lines.
    pub node: Option<NodeId>,
    /// What to see there, in a few words. `None` when the text around it says
    /// enough.
    pub note: Option<String>,
    /// For a place that stands for a link, such as a call: how graphify came by
    /// the link. `None` for any other place.
    pub confidence: Option<Confidence>,
    /// For such a place, the link's confidence score from 0 to 1. `None` when
    /// there is none.
    pub score: Option<f64>,
}

/// Who made a chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrailAuthor {
    /// Cairn, from the graph alone. It says what is where and who uses what,
    /// and gives no reasons.
    Graph,
    /// A person or the developer's own agent, in a trail file of the
    /// repository.
    Written,
}

/// What the stage of a chapter draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageKind {
    /// The big picture, [`Trail::picture`].
    Picture,
    /// The chapter's flow, one step for each stop.
    Flow,
    /// The parts and which one leans on which, [`Trail::stack`].
    Stack,
    /// The surroundings of the stop's symbol or file.
    Near,
    /// The map of all files.
    Map,
    /// The code the stop is about.
    Code,
    /// Each stop brings a drawing of its own.
    Own,
}

/// The three ways to look at a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageView {
    /// The drawing.
    Diagram,
    /// The map of all files.
    Map,
    /// The code.
    Code,
}

/// How a question is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    /// By choosing among `options`: the ones at the positions in `answers`, no
    /// more and no fewer.
    Choose,
    /// By putting `options` in order. The list holds them in the right order;
    /// the client shows them in another.
    Order,
    /// By clicking a line inside `at`: any of `lines`.
    Line,
    /// By clicking a file on the map: any of `files`.
    File,
    /// By clicking a part of the stack: any of `parts`. Only in a chapter that
    /// draws the stack, at a stop with no drawing of its own.
    Part,
}

/// A question at the end of a stop. It carries its answer, so the page can
/// grade it at once; a lesson is not an exam. A list that the kind does not use
/// is empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StopQuestion {
    /// How it is answered.
    pub kind: QuestionKind,
    /// The question.
    pub text: String,
    /// What to say after a first miss. `None` when there is no hint.
    pub hint: Option<String>,
    /// Why the answer is right.
    pub why: String,
    /// The places in the code that prove it.
    pub proof: Vec<Anchor>,
    /// The options of `choose` and `order`.
    pub options: Vec<String>,
    /// For `choose`, the positions in `options` that are right. Never all of
    /// them.
    pub answers: Vec<u32>,
    /// For `line`, the code to look in. `None` for every other kind.
    pub at: Option<Anchor>,
    /// For `line`, the lines that are right.
    pub lines: Vec<u32>,
    /// For `file`, the files that are right.
    pub files: Vec<String>,
    /// For `part`, the ids of the parts of [`Trail::stack`] that are right.
    pub parts: Vec<String>,
}

/// A question a reader may have at a stop, with its answer. It needs no agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreparedAnswer {
    /// The question.
    pub question: String,
    /// The answer.
    pub answer: String,
    /// The places in the code it rests on.
    pub proof: Vec<Anchor>,
}

/// Something about the code that is easy to get wrong.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trap {
    /// The wrong belief, in the words of someone who holds it.
    pub said: String,
    /// What is true instead.
    pub right: String,
    /// The place that shows it.
    pub at: Anchor,
}

/// A short lesson on an idea of the language that the stop's code uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LanguageNote {
    /// The language's name, for example `Rust`.
    pub language: String,
    /// The idea.
    pub title: String,
    /// What it means here.
    pub text: String,
    /// Where the code uses it. `None` when the lesson does not point at a line.
    pub at: Option<Anchor>,
    /// Who wrote it. `graph` is one of the explanations Cairn carries for every
    /// codebase.
    pub author: TrailAuthor,
}

/// A drawing that a stop brings along.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    /// What to draw. Known today: `ring`, `forms`, `fields`, `chain`, `sets`,
    /// `plug`, `play`, `life`, `guard`, `bars`, `disk` and `tables`;
    /// `docs/design/learn.md` says what is in the data of each. The set is
    /// open: a client that does not know the kind shows the code instead.
    pub kind: String,
    /// What is in it.
    pub data: Value,
}

/// One stop of a chapter: a short lesson beside a stage. In its texts, `code`
/// is in backticks, `**strong**` in double asterisks, and `{1}` to `{9}` point
/// at the entries of `parts`, counted from 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    /// The stop's id, unique in the trail. It stays the same when stops are
    /// added or moved: a trail file gives it, and a stop from the graph is
    /// named after its symbol or file. Progress and links to a stop hold on to
    /// it, so nothing else is read from it.
    pub id: String,
    /// What the stop is about.
    pub title: String,
    /// The stop in one sentence, for a reader in a hurry. Can be empty.
    pub short: String,
    /// The lesson, one text for each paragraph.
    pub body: Vec<String>,
    /// What lies beneath it, for a reader who wants more. Empty when there is
    /// nothing.
    pub deep: Vec<String>,
    /// The stop as a picture from the life of a walker, to remember it by.
    /// `None` when there is none.
    pub comparison: Option<String>,
    /// Questions with answers written in advance.
    pub asks: Vec<PreparedAnswer>,
    /// A short lesson on the language. `None` when there is none.
    pub idea: Option<LanguageNote>,
    /// What is easy to get wrong. `None` when there is nothing.
    pub trap: Option<Trap>,
    /// In a chapter that draws the big picture: the boxes to light, the stop's
    /// own box first. `*` stands for all of them.
    pub boxes: Vec<String>,
    /// In a chapter that draws the stack: the part that is selected. `None`
    /// otherwise.
    pub part: Option<String>,
    /// In a chapter that draws a flow: the step this stop tells. `None`
    /// otherwise.
    pub step: Option<String>,
    /// In a chapter that draws surroundings: the symbol or the file in the
    /// middle, when it is not the first of `parts`. `None` everywhere else.
    pub around: Option<Anchor>,
    /// A symbol whose reach the map shows in place of `parts`: what uses it, by
    /// distance. `None` for a stop that is not about reach.
    pub reach_of: Option<NodeId>,
    /// What to show first. `None` leaves it to the chapter.
    pub view: Option<StageView>,
    /// The places the lesson points at.
    pub parts: Vec<Anchor>,
    /// The places to read, the first one shown first. Can repeat `parts`.
    pub code: Vec<Anchor>,
    /// The question. `None` when the code gives none.
    pub question: Option<StopQuestion>,
    /// The stop's own drawing. `None` for the chapter's.
    pub drawing: Option<Drawing>,
    /// About how long the stop takes, in minutes.
    pub minutes: f64,
}

/// The end of a chapter: the reader says it in their own words and compares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainBack {
    /// What to explain.
    pub ask: String,
    /// One good way to say it.
    pub model: String,
    /// What a good explanation mentions, to tick off.
    pub points: Vec<String>,
}

/// A chapter on one page, to look things up later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterSheet {
    /// The question the chapter answers.
    pub question: String,
    /// The answer in a few sentences.
    pub answer: String,
    /// What the page does not tell.
    pub left_out: Vec<String>,
}

/// A row of stops on one subject.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    /// The chapter's id, unique in the trail.
    pub id: String,
    /// Its name.
    pub title: String,
    /// What it is for, in one sentence.
    pub goal: String,
    /// What the reader can do after it.
    pub can: Vec<String>,
    /// Who made it.
    pub author: TrailAuthor,
    /// Whether the chapter stands beside the trail: one made from the graph in
    /// a repository whose trail is written.
    pub aside: bool,
    /// What its stage draws.
    pub stage: StageKind,
    /// The flow it follows, for the stage `flow`. `None` otherwise.
    pub flow: Option<String>,
    /// What to explain at its end. `None` for a chapter from the graph.
    pub explain: Option<ExplainBack>,
    /// Its page. `None` for a chapter from the graph.
    pub sheet: Option<ChapterSheet>,
    /// What the drawings of its stops share. `None` when they share nothing.
    pub drawing: Option<Drawing>,
    /// The stops, in order. Never empty.
    pub stops: Vec<Stop>,
}

/// Someone or something that takes part in a flow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowActor {
    /// Its id, unique in the flow.
    pub id: String,
    /// Its name.
    pub title: String,
    /// Words in a lesson that mean it, so that a click on them lights it up.
    pub words: Vec<String>,
}

/// One arrow of a flow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrailStep {
    /// Its id, unique in the flow.
    pub id: String,
    /// The actor it leaves.
    pub from: String,
    /// The actor it reaches. The same as `from` for something an actor does by
    /// itself.
    pub to: String,
    /// Whether it brings an answer back.
    pub returns: bool,
    /// What is on the arrow.
    pub message: String,
    /// What happens, as a heading.
    pub title: String,
    /// What happens, one text for each paragraph, written as in [`Stop::body`];
    /// `{1}` points at `at`.
    pub body: Vec<String>,
    /// What lies beneath it.
    pub deep: Vec<String>,
    /// The place in the code. `None` when it was lost with a change of the
    /// code.
    pub at: Option<Anchor>,
    /// The job it is part of, one of [`Trail::purposes`]. `None` when there is
    /// none.
    pub purpose: Option<String>,
}

/// One way a flow can go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowWay {
    /// Its id, unique in the flow.
    pub id: String,
    /// Its name.
    pub title: String,
    /// When it goes this way.
    pub when: Vec<String>,
    /// The ids of its steps, in order. A step can be in several ways.
    pub steps: Vec<String>,
}

/// A stretch of a flow with a name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowPhase {
    /// Its name.
    pub title: String,
    /// The ids of the steps in it.
    pub steps: Vec<String>,
}

/// One question put to every way of a flow, to show them side by side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowComparison {
    /// The question.
    pub question: String,
    /// The answer for each way, in the order of `ways`.
    pub answers: Vec<String>,
}

/// Something the program does from start to end, told arrow by arrow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrailFlow {
    /// Its id, unique in the trail.
    pub id: String,
    /// Its name.
    pub title: String,
    /// The question it answers, beginning with `What happens when`.
    pub ask: String,
    /// Who made it.
    pub author: TrailAuthor,
    /// Who takes part, from left to right.
    pub actors: Vec<FlowActor>,
    /// Every step of every way.
    pub steps: Vec<TrailStep>,
    /// The ways it can go, the usual one first. Never empty.
    pub ways: Vec<FlowWay>,
    /// Its stretches. Empty when it has none.
    pub phases: Vec<FlowPhase>,
    /// What to compare the ways by. Empty when there is nothing.
    pub comparisons: Vec<FlowComparison>,
}

/// A job the program does, which steps of several flows can be part of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Purpose {
    /// Its id, unique in the trail.
    pub id: String,
    /// Its name.
    pub title: String,
    /// What it is for.
    pub summary: String,
    /// The rule that always holds in it.
    pub rule: String,
    /// The symbols that carry it out.
    pub code: Vec<Anchor>,
}

/// A selection of stops for a reader with a certain aim or little time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailRoute {
    /// Its id, unique in the trail.
    pub id: String,
    /// Its name.
    pub title: String,
    /// Whom it is for.
    pub summary: String,
    /// The ids of its stops, in order. `None` for the whole trail.
    pub stops: Option<Vec<String>>,
}

/// A question to start from, which leads straight to the stop that answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Starter {
    /// The question.
    pub question: String,
    /// What the reader will see there, in a few words.
    pub shows: String,
    /// The stop.
    pub stop: String,
    /// A small picture of the drawing that waits there, for example `layers` or
    /// `seq`. The set is open.
    pub glyph: String,
}

/// A box of the big picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PictureBox {
    /// Its id, unique in the picture.
    pub id: String,
    /// Its row, from 0 at the top.
    pub row: u32,
    /// Where it starts, from 0 to 6.
    pub column: f64,
    /// How wide it is, of 6.
    pub width: f64,
    /// Its name.
    pub title: String,
    /// What it does, in a few words.
    pub summary: String,
    /// Whether it is not part of the program, such as another program it calls.
    pub outside: bool,
    /// What the names of its files start with, in a system with the
    /// repository's name first. The longest match decides. Empty for something
    /// that is not in the codebase.
    pub paths: Vec<String>,
    /// Words in a lesson that mean it.
    pub words: Vec<String>,
}

/// The frame around the boxes that are the program itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PictureZone {
    /// Its first row.
    pub from_row: u32,
    /// Its last row.
    pub to_row: u32,
    /// What it says.
    pub label: String,
}

/// An arrow of the big picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PictureArrow {
    /// The box it leaves.
    pub from: String,
    /// The box it reaches.
    pub to: String,
}

/// An arrow of the big picture that the graph cannot show, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnseenLink {
    /// The box it leaves.
    pub from: String,
    /// The box it reaches.
    pub to: String,
    /// Why the graph has no link for it.
    pub why: String,
}

/// The big picture: boxes that rest on each other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    /// The frame around the program itself. `None` when there is none.
    pub zone: Option<PictureZone>,
    /// The boxes.
    pub boxes: Vec<PictureBox>,
    /// The arrows.
    pub arrows: Vec<PictureArrow>,
    /// The arrows the graph has no link for. The page that compares the picture
    /// with the graph shows them.
    pub unseen: Vec<UnseenLink>,
}

/// A part of the stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackPart {
    /// Its id, unique in the stack.
    pub id: String,
    /// Its name.
    pub title: String,
    /// What it is for.
    pub summary: String,
    /// What the names of its files start with, in a system with the
    /// repository's name first. The longest match decides.
    pub paths: Vec<String>,
    /// Words in a lesson that mean it.
    pub words: Vec<String>,
}

/// One part leans on another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackUse {
    /// The part that uses.
    pub from: String,
    /// The part that is used.
    pub to: String,
}

/// The parts of the program and which one leans on which, taken from the graph:
/// from the packages' manifests where the parts are packages, and from the
/// links between their files where they are not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stack {
    /// What a part is called, for example `crate` or `part`.
    pub noun: String,
    /// The parts.
    pub parts: Vec<StackPart>,
    /// Which one uses which. Of two parts that use each other, the one that
    /// uses more is the user.
    pub uses: Vec<StackUse>,
}

/// Something in a trail file that could not be used as it is written, most
/// often a place in the code that has moved on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailProblem {
    /// The name of the trail file.
    pub file: String,
    /// Where in it, for example the id of a stop. Empty for the file as a
    /// whole.
    pub place: String,
    /// What is wrong, for the person who can mend it.
    pub message: String,
}

/// `getTrail`: the lessons about the codebase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trail {
    /// Who made the chapters of the trail itself.
    pub author: TrailAuthor,
    /// One sentence that says what the codebase is. Can be empty.
    pub blurb: String,
    /// The chapters: first the trail's own, then those that stand beside it.
    pub chapters: Vec<Chapter>,
    /// What the program does, step by step.
    pub flows: Vec<TrailFlow>,
    /// The jobs that the steps are part of. Empty in a trail from the graph.
    pub purposes: Vec<Purpose>,
    /// Ways through the trail. Empty in a trail from the graph.
    pub routes: Vec<TrailRoute>,
    /// Questions to start from.
    pub starters: Vec<Starter>,
    /// The big picture. `None` when nobody drew one.
    pub picture: Option<Picture>,
    /// The parts and which one leans on which. `None` when there are fewer than
    /// two.
    pub stack: Option<Stack>,
    /// What the trail files say that could not be used. Empty in a trail from
    /// the graph.
    pub problems: Vec<TrailProblem>,
}

/// How much a stop tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrailDepth {
    /// One sentence.
    Overview,
    /// The lesson and its question.
    Learn,
    /// The lesson and what lies beneath it.
    Deep,
}

/// How the reader did on a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailAnswer {
    /// The stop whose question it is.
    pub stop: String,
    /// Whether the last answer was right. A question whose last answer was
    /// wrong is offered again.
    pub right: bool,
    /// Whether it was right at the first try.
    pub first_try: bool,
    /// How many times it was answered.
    pub tries: u32,
}

/// What the reader wrote at the end of a chapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailNote {
    /// The chapter.
    pub chapter: String,
    /// Their own explanation. Empty when only `points` are ticked.
    pub text: String,
    /// The positions in [`ExplainBack::points`] they ticked.
    pub points: Vec<u32>,
}

/// The reader's place in the trail. It is kept in the repository's
/// `.cairn/cairn.db` and stays on the machine. An id of a stop or a chapter
/// that no longer exists is kept, since the trail can change back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailProgress {
    /// The ids of the stops that were read.
    pub read: Vec<String>,
    /// The questions that were answered.
    pub answers: Vec<TrailAnswer>,
    /// What was written at the ends of chapters.
    pub notes: Vec<TrailNote>,
    /// The stop that was open last. `None` at the beginning.
    pub last: Option<String>,
    /// The route that was chosen. `None` for the whole trail.
    pub route: Option<String>,
    /// How much the stops tell.
    pub depth: TrailDepth,
}
