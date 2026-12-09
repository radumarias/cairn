//! `gemini` adapter. Written by T30 (#30); until then a placeholder that
//! [`crate::detect_all`] reports as not implemented.

use crate::Provider;
use crate::providers::NotImplemented;

/// Provider id.
pub const ID: &str = "gemini";

/// The Gemini CLI provider.
pub fn provider() -> Box<dyn Provider> {
    Box::new(NotImplemented::new(ID, "Gemini CLI"))
}
