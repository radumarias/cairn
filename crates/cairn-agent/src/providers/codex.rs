//! `codex` adapter. Written by T29 (#29); until then a placeholder that
//! [`crate::detect_all`] reports as not implemented.

use crate::Provider;
use crate::providers::NotImplemented;

/// Provider id.
pub const ID: &str = "codex";

/// The Codex CLI provider.
pub fn provider() -> Box<dyn Provider> {
    Box::new(NotImplemented::new(ID, "Codex CLI"))
}
