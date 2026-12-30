//! Shared types and errors; the contract every crate compiles against.
//!
//! The types here serialise to exactly the JSON shapes in `api/openapi.yaml`;
//! `tests/contract/` holds the two together. Change either only in a pull
//! request labelled `contract` (see `docs/plan/ARCHITECTURE.md`).
//!
//! Each type has one path. The model is at the crate root:
//!
//! - the opaque ids, such as [`NodeId`]; node ids are graphify's, verbatim;
//! - [`Node`] and [`Edge`], as graphify extracts and Cairn enriches them;
//! - [`HierarchyItem`], [`Area`] and [`Link`], the readable tree and the map;
//!   the tree's root is a repository, or a system of several
//!   ([`HierarchyLevel::System`]);
//! - [`Path`], [`Step`], [`Checkpoint`], [`Narration`] and [`Progress`];
//! - [`PlanProblem`], what a path that is a plan could not resolve, and
//!   [`ProgressExport`], one person's progress as a file;
//! - [`Domain`], [`DomainFlow`] and [`FlowStep`], the domain view;
//! - the one [`Error`] enum and [`ErrorBody`], its form on the wire.
//!
//! The bodies of the M1 and the workspace HTTP operations are in [`api`], those
//! of the Learn view in [`atlas`] and [`trail`]. Beside the types, [`trail`] has
//! the rules for what a trail file means, such as [`trail::longest_match`].
//!
//! Every `Option` serialises as `null` when empty, never as a missing key, and
//! no type here has a field for a credential, for the address of a service or
//! for a directory on the machine.
//!
//! A file is named by one string wherever it is named: its path relative to
//! the repository root, with `/` between segments. In a system it is the
//! repository's name in the system, `/`, then the path in that repository,
//! so no type has a field for the repository. Which repositories a system
//! has is said once, by [`api::RepoSummary::repos`].
//!
//! A field added after M1 reads as its empty value when a document leaves it
//! out, so JSON written by an earlier build still loads. Writing always
//! includes it.

#![warn(missing_docs)]

pub mod api;
pub mod atlas;
mod domain;
mod error;
mod graph;
mod hierarchy;
mod id;
mod learning;
pub mod trail;

pub use domain::{Domain, DomainFlow, FlowStep};
pub use error::{
    Error, ErrorBody, ErrorCode, GRAPHIFY_INSTALL_COMMAND, GRAPHIFY_UPGRADE_COMMAND, Result,
};
pub use graph::{
    Complexity, Confidence, Edge, Node, NodeCategory, NodeKind, Relation, Span, Summary,
    SummarySource, labels_file,
};
pub use hierarchy::{Area, CategoryCount, HierarchyItem, HierarchyLevel, Link};
pub use id::{AreaId, DomainId, FlowId, HierarchyId, NodeId, PathId, StepId};
pub use learning::{
    Checkpoint, Citation, LOCAL_LEARNER, Narration, NarrationSlot, PROGRESS_EXPORT_SCHEMA_VERSION,
    Path, PathKind, PlanProblem, PlanProblemKind, Progress, ProgressExport, ProgressState,
    QuestionTemplate, Sentence, SlotKind, SourceSpan, Step,
};
