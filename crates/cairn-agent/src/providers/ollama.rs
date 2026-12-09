//! `ollama` adapter. Written by T31 (#31); until then a placeholder that
//! [`crate::detect_all`] reports as not implemented.

use crate::Provider;
use crate::providers::NotImplemented;

/// Provider id.
pub const ID: &str = "ollama";

/// The Ollama provider.
pub fn provider() -> Box<dyn Provider> {
    Box::new(NotImplemented::new(ID, "Ollama"))
}
