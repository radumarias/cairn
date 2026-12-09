//! `bake` module. Owned by a later task; a stub that reports it is not available yet.

use anyhow::{Result, bail};

/// Runs `bake`.
pub fn run() -> Result<()> {
    bail!("`cairn bake` is not available yet")
}
