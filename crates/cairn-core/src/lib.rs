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
//! - [`Path`], [`Step`], [`Checkpoint`], [`Narration`] and [`Progress`];
//! - the one [`Error`] enum and [`ErrorBody`], its form on the wire.
//!
//! The response bodies of the M1 HTTP operations are in [`api`].
//!
//! Every `Option` serialises as `null` when empty, never as a missing key, and
//! no type here has a field for a credential or for the address of a service.

#![warn(missing_docs)]

pub mod api;
mod error;
mod graph;
mod hierarchy;
mod id;
mod learning;

pub use error::{
    Error, ErrorBody, ErrorCode, GRAPHIFY_INSTALL_COMMAND, GRAPHIFY_UPGRADE_COMMAND, Result,
};
pub use graph::{Confidence, Edge, Node, NodeKind, Relation, Span};
pub use hierarchy::{Area, HierarchyItem, HierarchyLevel, Link};
pub use id::{AreaId, HierarchyId, NodeId, PathId, StepId};
pub use learning::{
    Checkpoint, Citation, LOCAL_LEARNER, Narration, NarrationSlot, Path, PathKind, Progress,
    ProgressState, QuestionTemplate, Sentence, SlotKind, SourceSpan, Step,
};
