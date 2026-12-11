//! The subcommands.

pub mod bake;
pub mod build;
pub mod doctor;
pub mod plan;
pub mod serve;

use std::path::Path;

use cairn_core::Error;
use cairn_graph::engine::{self, Engine};

/// Exit code when the command ran and failed.
pub const EXIT_FAILURE: u8 = 1;
/// Exit code when graphify is missing or not a supported version (R1).
pub const EXIT_ENGINE: u8 = 3;

/// The graphify check failed. `main` turns this into [`EXIT_ENGINE`].
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct EngineUnavailable(pub Error);

/// Finds a compatible graphify, or fails with the install hint. Every command
/// but `doctor` calls this first.
pub fn require_engine() -> Result<Engine, EngineUnavailable> {
    engine::detect().map_err(EngineUnavailable)
}

/// Where graphify writes for `repo`: `GRAPHIFY_OUT` (relative to the repo) or `graphify-out`.
pub fn out_dir(repo: &Path) -> std::path::PathBuf {
    match std::env::var_os(engine::OUT_ENV).filter(|o| !o.is_empty()) {
        Some(o) => repo.join(o),
        None => repo.join("graphify-out"),
    }
}
