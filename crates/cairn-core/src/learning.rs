//! Learning paths, checkpoints, narration and progress.
//!
//! These are the models that milestones M2 and M3 build on. Their HTTP
//! operations are still marked `x-unstable` in `api/openapi.yaml`.

use serde::{Deserialize, Serialize};

use crate::graph::{Edge, Span};
use crate::id::{NodeId, PathId, StepId};

/// The learner id a single-user build writes into every [`Progress`] record.
pub const LOCAL_LEARNER: &str = "local";

/// Which generator made a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    /// A tour of the areas from the top.
    Orientation,
    /// The hubs of the graph in dependency order.
    CoreAbstractions,
    /// One call chain, from an entry point to a leaf.
    FollowRequest,
    /// The files of one area in dependency order.
    AreaDeepDive,
    /// The reading list for a planned change.
    Task,
}

/// A learning path: steps in the order they should be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Path {
    /// The path's id.
    pub id: PathId,
    /// Which generator made the path.
    pub kind: PathKind,
    /// The path's name.
    pub title: String,
    /// The steps, in reading order.
    pub steps: Vec<Step>,
}

/// One stop on a learning path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// The step's id, unique across all paths.
    pub id: StepId,
    /// A short heading for the step.
    pub title: String,
    /// The nodes the step is about, most important first.
    pub focus: Vec<NodeId>,
    /// The code to show beside the lesson. `None` for a step with no code.
    pub source: Option<SourceSpan>,
    /// The narration slot that holds this step's lesson.
    pub slot: NarrationSlot,
    /// The question that closes the step, if it has one.
    pub checkpoint: Option<Checkpoint>,
    /// An estimate of the reading time, in minutes.
    pub minutes: u32,
}

/// A range of lines in a named file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceSpan {
    /// The file, relative to the repository root.
    pub file: String,
    /// The lines.
    pub span: Span,
}

/// What a narration slot explains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    /// One graph node.
    Node,
    /// One step of a path.
    Step,
    /// One area.
    Area,
    /// The opening of a path.
    PathIntro,
}

/// A place where narration can appear, named by what it explains.
///
/// Two steps that point at the same slot share one narration.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NarrationSlot {
    /// What the slot explains.
    pub kind: SlotKind,
    /// The id of that node, step, area or path.
    pub id: String,
}

/// The question a checkpoint asks about its subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionTemplate {
    /// Which nodes call the subject?
    WhoCalls,
    /// What does the subject implement?
    Implements,
    /// Which file defines the subject?
    DefinedIn,
    /// What is affected if the subject changes?
    AffectedByChange,
}

/// A question whose answer the graph already holds, so no model is needed to
/// grade it. It is built from [`Confidence::Extracted`](crate::Confidence::Extracted)
/// edges only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    /// The question asked.
    pub template: QuestionTemplate,
    /// The node the question is about.
    pub subject: NodeId,
    /// The nodes offered as answers, right and wrong, in display order.
    pub choices: Vec<NodeId>,
    /// The set of nodes that is the one right answer.
    pub expected: Vec<NodeId>,
    /// The graph edges that justify `expected`.
    pub edges: Vec<Edge>,
}

/// An explanation written by a local agent, kept only as sentences that each
/// cite a file and line that exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narration {
    /// The sentences, in reading order. Never empty: a narration with no
    /// sentence left is discarded, not sent.
    pub sentences: Vec<Sentence>,
}

/// One sentence of narration and the code that supports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sentence {
    /// The sentence, as plain text. Never render it as HTML.
    pub text: String,
    /// Where the sentence is supported. Never empty.
    pub citations: Vec<Citation>,
}

/// A pointer from a sentence to the code that supports it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Citation {
    /// The file, relative to the repository root.
    pub file: String,
    /// The line in that file, counted from 1.
    pub line: u32,
}

/// Where a learner stands on a step. A step never opened has no record at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressState {
    /// The step was read.
    Read,
    /// The step's checkpoint was answered correctly.
    Passed,
    /// The step's checkpoint was answered wrongly.
    Failed,
    /// The code behind the step changed after it was read.
    Stale,
}

/// What one learner has done with one step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// Who the record belongs to. A single-user build writes [`LOCAL_LEARNER`].
    pub learner: String,
    /// The step.
    pub step: StepId,
    /// Where the learner stands on the step.
    pub state: ProgressState,
    /// The hash of the step's source when the learner last saw it. `None` for
    /// a step with no source.
    pub content_hash: Option<String>,
}
