//! Learning paths, checkpoints, narration and progress, and what the team
//! features add to them: a path that is a plan, and an exported progress file.
//!
//! These are the models that milestones M2 and M3 and the team features of M4
//! build on. Their HTTP operations are still marked `x-unstable` in
//! `api/openapi.yaml`.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::graph::{Edge, Span};
use crate::id::{NodeId, PathId, StepId};

/// The learner id a single-user build writes into every [`Progress`] record.
pub const LOCAL_LEARNER: &str = "local";

/// Where a path comes from: which generator made it, or that a person wrote
/// it as a plan.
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
    /// An onboarding plan: composed from a plan file a lead committed to the
    /// repository, not generated.
    Plan,
}

/// A learning path: steps in the order they should be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Path {
    /// The path's id.
    pub id: PathId,
    /// Where the path comes from.
    pub kind: PathKind,
    /// The path's name.
    pub title: String,
    /// The steps, in reading order. A step id appears once in them.
    pub steps: Vec<Step>,
    /// What is wrong with a plan against the code being served, in the order
    /// of the plan file. Empty for a plan with nothing wrong and for every
    /// path that is not a plan ([`PathKind::Plan`]).
    #[serde(default)]
    pub problems: Vec<PlanProblem>,
}

/// One stop on a learning path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// The step's id. It names one step; the same step can stand in a
    /// generated path and in a plan.
    pub id: StepId,
    /// A short heading for the step.
    pub title: String,
    /// The nodes the step is about, most important first.
    pub focus: Vec<NodeId>,
    /// The code to show beside the lesson. `None` for a step with no span of
    /// its own. A step has no code at all only when `source` is `None` and
    /// `focus` is empty.
    pub source: Option<SourceSpan>,
    /// The narration slot that holds this step's lesson.
    pub slot: NarrationSlot,
    /// The question that closes the step, if it has one.
    pub checkpoint: Option<Checkpoint>,
    /// An estimate of the reading time, in minutes.
    pub minutes: u32,
    /// What the lead who wrote the plan says about this step, as plain text
    /// with line breaks. Never render it as HTML or as Markdown. `None` for a
    /// generated step and for a plan step written without a note.
    #[serde(default)]
    pub note: Option<String>,
}

/// What kind of thing is wrong with a plan. It is what a client acts on; the
/// reason in detail is the problem's `message`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanProblemKind {
    /// The plan file could not be read as a plan. The path has no steps.
    Unreadable,
    /// A file, a symbol or a generated path the plan names was not found. A
    /// step it belongs to is kept, with its note and with less code or none.
    TargetMissing,
    /// The code of a step changed after the lead last confirmed the step's
    /// note against it.
    NoteOutdated,
}

/// One thing a plan names that does not hold for the code being served.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlanProblem {
    /// What kind of problem it is.
    pub kind: PlanProblemKind,
    /// The step of this path the problem is about. `None` when it is about
    /// the plan as a whole, as every [`PlanProblemKind::Unreadable`] problem
    /// is, or about an entry of the plan that gave no step. A
    /// [`PlanProblemKind::NoteOutdated`] problem always names a step.
    pub step: Option<StepId>,
    /// What is wrong, for the reader, as plain text. Never render it as HTML.
    pub message: String,
}

/// A range of lines in a named file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceSpan {
    /// The file, relative to the repository root. In a system, the
    /// repository's name, `/`, then the path in that repository.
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
    /// The file, relative to the repository root. In a system, the
    /// repository's name, `/`, then the path in that repository.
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
    /// Who the record belongs to. The store and the records of a
    /// [`ProgressExport`] hold [`LOCAL_LEARNER`]. In the report on someone
    /// else's exported file it is the name typed into that file.
    pub learner: String,
    /// The step.
    pub step: StepId,
    /// Where the learner stands on the step.
    pub state: ProgressState,
    /// The hash of the step's source when the learner last saw it. `None` for
    /// a step with no source. It must be written, as `null` when there is
    /// none: a record without it is not read as a record with no hash.
    #[serde(deserialize_with = "written")]
    pub content_hash: Option<String>,
}

/// Reads a value that can be `null` but must be written. Left to itself,
/// serde reads an `Option` that is missing as `None`, and a record cut short
/// in a file from someone else would pass for a record with no hash, which
/// never goes stale.
fn written<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// The value of [`ProgressExport::schema_version`] this build writes and
/// reads.
pub const PROGRESS_EXPORT_SCHEMA_VERSION: u32 = 1;

/// One person's progress as a file: what `exportProgress` answers, what
/// `importProgress` takes, and what the team view reads from `.cairn/team/`.
///
/// It holds step ids, states and content hashes, a name the person typed and
/// a date. It holds no source, no lesson, no note, no time of day and nothing
/// about the machine it was written on.
///
/// Reading refuses a document whose `schema_version` is not
/// [`PROGRESS_EXPORT_SCHEMA_VERSION`], and one that lacks a property, of the
/// export or of a record. It passes over a property it does not know, so a
/// field a later build adds does not lock this one out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressExport {
    /// The version of this format, [`PROGRESS_EXPORT_SCHEMA_VERSION`]. It
    /// goes up when a reader of the previous version would misread the file.
    /// Reading refuses any other version, so no reader can forget to.
    #[serde(deserialize_with = "known_version")]
    pub schema_version: u32,
    /// The name the person typed when exporting, as plain text. It can be
    /// empty. Cairn never fills it in from the machine.
    pub learner: String,
    /// The day the file was written, in UTC, as `YYYY-MM-DD`.
    pub exported_on: String,
    /// One record for each step the person has opened, sorted by step. A
    /// step whose id holds an absolute path is left out. Each record has
    /// [`LOCAL_LEARNER`] as its learner.
    pub progress: Vec<Progress>,
}

/// Reads the version of a [`ProgressExport`] and refuses one this build does
/// not know, with an error that says which it reads.
fn known_version<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let version = u32::deserialize(deserializer)?;
    if version == PROGRESS_EXPORT_SCHEMA_VERSION {
        Ok(version)
    } else {
        Err(D::Error::custom(format_args!(
            "progress export of version {version}; this build reads version \
             {PROGRESS_EXPORT_SCHEMA_VERSION}"
        )))
    }
}
