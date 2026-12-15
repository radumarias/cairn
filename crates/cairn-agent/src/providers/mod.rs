//! One adapter per agent CLI.
//!
//! Each adapter file exposes `pub fn provider() -> Box<dyn Provider>`;
//! [`all`] lists them in the order Cairn prefers them. An adapter that is not
//! written yet returns a [`NotImplemented`] placeholder from its own file, so
//! the task that writes it edits only that file.

pub mod claude_code;
pub mod codex;
pub mod gemini;
mod not_implemented;
pub mod ollama;

pub use not_implemented::NotImplemented;

use crate::Provider;

/// Every provider Cairn knows, Claude Code first.
pub fn all() -> Vec<Box<dyn Provider>> {
    vec![
        claude_code::provider(),
        codex::provider(),
        gemini::provider(),
        ollama::provider(),
    ]
}

/// Whether the agent `provider` takes `model` as a model name, by the rule
/// its adapter checks before a call. Ollama takes any name without spaces
/// around it; an unknown provider takes none.
pub fn valid_model(provider: &str, model: &str) -> bool {
    match provider {
        claude_code::ID => claude_code::valid_model(model),
        codex::ID => codex::valid_model(model),
        gemini::ID => gemini::valid_model(model),
        ollama::ID => !model.trim().is_empty() && model.trim() == model,
        _ => false,
    }
}
