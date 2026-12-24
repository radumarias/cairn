//! What a trail file holds. Every text is as it was written, and no place is
//! checked yet.

use cairn_core::trail::{
    ChapterSheet, ExplainBack, FlowComparison, FlowPhase, PictureArrow, PictureZone, QuestionKind,
    StageKind, StageView, Starter, UnseenLink,
};
use serde::Deserialize;
use serde_json::Value;

/// One trail file.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct File {
    pub blurb: Option<String>,
    pub layers: Vec<Layer>,
    pub leave_out: Vec<String>,
    pub picture: Option<PictureDef>,
    pub stack: Option<StackDef>,
    pub purposes: Vec<PurposeDef>,
    pub routes: Vec<RouteDef>,
    pub starters: Vec<Starter>,
    pub flows: Vec<FlowDef>,
    pub chapters: Vec<ChapterDef>,
}

/// A place in the code, named by what is there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Place {
    /// The file.
    pub f: String,
    /// The symbol: its name, or `Owner::name`.
    #[serde(default)]
    pub s: Option<String>,
    /// A piece of the one line that is meant.
    #[serde(default)]
    pub m: Option<String>,
    /// What to see there.
    #[serde(default)]
    pub n: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layer {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    pub row: u32,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PictureDef {
    #[serde(default)]
    pub zone: Option<PictureZone>,
    pub boxes: Vec<BoxDef>,
    #[serde(default)]
    pub arrows: Vec<PictureArrow>,
    #[serde(default)]
    pub unseen: Vec<UnseenLink>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoxDef {
    pub id: String,
    pub row: u32,
    pub column: f64,
    pub width: f64,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub outside: bool,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StackDef {
    pub noun: String,
    pub parts: Vec<PartDef>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PartDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    pub paths: Vec<String>,
    #[serde(default)]
    pub words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PurposeDef {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub rule: String,
    #[serde(default)]
    pub code: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RouteDef {
    pub id: String,
    pub title: String,
    pub summary: String,
    /// The stops. Missing for the whole trail.
    #[serde(default)]
    pub stops: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FlowDef {
    pub id: String,
    pub title: String,
    pub ask: String,
    pub actors: Vec<ActorDef>,
    pub steps: Vec<StepDef>,
    pub ways: Vec<WayDef>,
    #[serde(default)]
    pub phases: Vec<FlowPhase>,
    #[serde(default)]
    pub comparisons: Vec<FlowComparison>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActorDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StepDef {
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub returns: bool,
    pub message: String,
    pub title: String,
    pub body: Vec<String>,
    #[serde(default)]
    pub deep: Vec<String>,
    pub at: Place,
    #[serde(default)]
    pub purpose: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WayDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub when: Vec<String>,
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChapterDef {
    pub id: String,
    pub title: String,
    pub goal: String,
    #[serde(default)]
    pub can: Vec<String>,
    pub stage: StageKind,
    #[serde(default)]
    pub flow: Option<String>,
    #[serde(default)]
    pub explain: Option<ExplainBack>,
    #[serde(default)]
    pub sheet: Option<ChapterSheet>,
    #[serde(default)]
    pub drawing: Option<DrawingDef>,
    pub stops: Vec<StopDef>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DrawingDef {
    pub kind: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StopDef {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub short: Option<String>,
    #[serde(default)]
    pub body: Vec<String>,
    #[serde(default)]
    pub deep: Vec<String>,
    #[serde(default)]
    pub comparison: Option<String>,
    #[serde(default)]
    pub asks: Vec<AskDef>,
    #[serde(default)]
    pub idea: Option<IdeaDef>,
    #[serde(default)]
    pub trap: Option<TrapDef>,
    #[serde(default)]
    pub boxes: Vec<String>,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub step: Option<String>,
    #[serde(default)]
    pub around: Option<Place>,
    #[serde(default)]
    pub reach_of: Option<Place>,
    #[serde(default)]
    pub view: Option<StageView>,
    #[serde(default)]
    pub parts: Vec<Place>,
    /// Missing for the same places as `parts`.
    #[serde(default)]
    pub code: Option<Vec<Place>>,
    #[serde(default)]
    pub question: Option<QuestionDef>,
    #[serde(default)]
    pub drawing: Option<DrawingDef>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AskDef {
    pub question: String,
    pub answer: String,
    #[serde(default)]
    pub proof: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IdeaDef {
    pub language: String,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub at: Option<Place>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrapDef {
    pub said: String,
    pub right: String,
    pub at: Place,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct QuestionDef {
    pub kind: QuestionKind,
    pub text: String,
    #[serde(default)]
    pub hint: Option<String>,
    pub why: String,
    #[serde(default)]
    pub proof: Vec<Place>,
    /// For `choose` and `order`.
    #[serde(default)]
    pub options: Vec<String>,
    /// For `choose`: the positions of the right options.
    #[serde(default)]
    pub answers: Vec<u32>,
    /// For `line`: the code to look in.
    #[serde(default)]
    pub at: Option<Place>,
    /// For `line`: how many lines above `at` are shown too.
    #[serde(default)]
    pub before: u32,
    /// For `line`: a piece of the right line.
    #[serde(default)]
    pub line: Option<String>,
    /// For `file`: the right files.
    #[serde(default)]
    pub files: Vec<String>,
    /// For `part`: the right parts.
    #[serde(default)]
    pub parts: Vec<String>,
    /// For `part`: every part that uses this one is right.
    #[serde(default)]
    pub using: Option<String>,
    /// For `part`: every part that no other uses is right.
    #[serde(default)]
    pub unused: bool,
}
