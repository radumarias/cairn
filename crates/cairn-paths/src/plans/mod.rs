//! Onboarding plans: `.cairn/plans/<name>.toml`, read, resolved against the
//! graph and composed into a [`Path`](cairn_core::Path) of kind
//! [`plan`](cairn_core::PathKind::Plan). The design is in
//! `docs/design/teams.md`, section 1.
//!
//! ```no_run
//! # use cairn_paths::{areas::Areas, generators::Curriculum, hierarchy::Hierarchy, plans};
//! # let repo = std::path::Path::new("repo");
//! let graph = cairn_graph::load::load_graph(&repo.join("graphify-out"))?;
//! let tree = Hierarchy::build(&graph, Some(repo));
//! let areas = Areas::build(&graph, &tree);
//! let roots = cairn_graph::load::SourceRoots::single(repo);
//! let curriculum = Curriculum::new(&graph, &tree, &areas).with_repo(&roots);
//! let generated: Vec<_> = curriculum.paths().into_iter().map(|g| g.path).collect();
//! let composer = plans::Composer::new(&curriculum, &generated);
//! for plan in composer.compose_all(&plans::read_plans(repo)) {
//!     for (problem, at) in plan.path.problems.iter().zip(&plan.diagnostics) {
//!         // The message of an unreadable plan starts with its line already.
//!         let text = at.reason.map_or_else(|| problem.message.clone(), |r| r.to_string());
//!         // Escape both before printing them: they come from the repository.
//!         println!("{}:{}: {text}", plan.file, at.line.unwrap_or(1));
//!     }
//! }
//! # Ok::<(), cairn_core::Error>(())
//! ```
//!
//! [`read_plans`] is the one function here that touches the file system: it
//! lists `.cairn/plans`, follows no symbolic link, and reads only regular
//! files within the limits below. [`parse`] reads one file's text strictly: an
//! unknown key is an error, and every error is a line and a [`Reason`] from a
//! fixed list, never text from the file. [`Composer`] resolves the plan's
//! names against the graph and builds the path:
//!
//! - An `include` entry gives the steps of that generated path, unchanged.
//!   An Area deep dive is named by a file inside the area.
//! - An own step with `file` and `symbol` has the resolved nodes as focus and
//!   shows them with everything nested in them in the same file.
//! - An own step with `file` alone shows the whole file and has the file node
//!   alone as focus; where the file has no node of its own (a manifest), the
//!   nodes of the file that no other node of it holds.
//! - An own step with no `file` is a note: no focus and no source.
//!
//! A `file` must be a file a node of the graph names; this module opens no
//! file a plan names. A `symbol` is split at `.` (`::` is read as `.`) and its
//! parts are compared, exactly and with case, with the keys
//! [`cairn_enrich::match_keys`] gives for the labels of the file's symbols and
//! of the symbols that hold them. A node whose whole chain of names, from the
//! file down, is the symbol wins over nodes that only end in it; nodes that
//! carry the same chain are one symbol (a Rust type and its generic `impl`);
//! several symbols are an ambiguity.
//!
//! What cannot be resolved is a [`PlanProblem`](cairn_core::PlanProblem) on
//! the path, and the lead's note is always kept. Limits: [`MAX_PLAN_FILES`]
//! files, [`MAX_PLAN_BYTES`] a file, [`MAX_ENTRIES`] entries, [`MAX_TITLE_CHARS`]
//! a title, [`MAX_NOTE_CHARS`] a note, and [`MAX_TARGET_CHARS`] a `file` or a
//! `symbol`.

mod compose;
mod parse;
mod read;
mod resolve;

#[cfg(test)]
pub(super) mod tests;

pub use compose::{ComposedPlan, Composer, Diagnostic, Elsewhere, Pin, Remark, Unpinnable};
pub use parse::{Entry, Include, IncludeEntry, OwnStep, PlanError, PlanFile, Reason, Text, parse};
pub use read::{PLANS_DIR, PlanInput, read_plans};

use cairn_core::{PathId, StepId};

/// The version of the plan format this build reads.
pub const FORMAT: i64 = 1;

/// The most plan files read, the first by name.
pub const MAX_PLAN_FILES: usize = 64;

/// The largest plan file read, in bytes.
pub const MAX_PLAN_BYTES: u64 = 256 * 1024;

/// The most entries a plan has.
pub const MAX_ENTRIES: usize = 200;

/// The longest title, in characters.
pub const MAX_TITLE_CHARS: usize = 120;

/// The longest note, in characters.
pub const MAX_NOTE_CHARS: usize = 4_000;

/// The longest `file` or `symbol`, in characters.
pub const MAX_TARGET_CHARS: usize = 512;

/// The longest `content_hash`, in characters.
pub const MAX_HASH_CHARS: usize = 64;

/// The most entries `.cairn/plans` may hold for any plan in it to be read.
pub const MAX_DIR_ENTRIES: usize = 1_000;

/// The longest plan name or step `id`, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// Whether `name` follows the rule for a plan's name and a step's `id`:
/// lower-case letters, digits and `-`, starting with a letter or a digit, at
/// most [`MAX_NAME_CHARS`] characters.
pub fn is_valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= MAX_NAME_CHARS
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// The id of the plan named `name`: `plan:<name>`.
pub fn plan_id(name: &str) -> PathId {
    PathId::new(format!("plan:{name}"))
}

/// The id of the own step `id` of the plan named `name`: `plan:<name>/<id>`.
pub fn plan_step_id(name: &str, id: &str) -> StepId {
    StepId::new(format!("plan:{name}/{id}"))
}

/// The id of the `n`th plan, from 1, that has no name to go by: `plan:_<n>`.
/// `_` is never in a plan's name, so it never collides with a plan.
pub fn placeholder_id(n: usize) -> PathId {
    PathId::new(format!("plan:_{n}"))
}
#[cfg(test)]
mod system_tests;
