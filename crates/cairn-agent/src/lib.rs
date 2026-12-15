//! Local agent providers (R3).
//!
//! Cairn sends model work to an agent CLI the developer has already installed
//! and signed in to, Claude Code first, and uses whatever account, plan or
//! model that CLI is set up with. Cairn never asks for, reads or stores an API
//! key, and never starts an agent inside the analysed repository.
//!
//! - [`Provider`]: one agent CLI. [`Provider::detect`] says whether it is
//!   installed and signed in; [`Provider::complete`] runs one [`Request`] and
//!   returns a [`Response`] whose `output` matches the request's JSON schema,
//!   or an [`AgentError`].
//! - [`detect_all`]: one [`Detection`] per known provider, for `cairn doctor`
//!   and the settings page. [`providers::all`] gives the providers themselves.
//! - [`ClaudeCode`]: the Claude Code adapter.
//! - [`runner`]: the safe process runner every CLI adapter uses.
//! - [`ScriptedProvider`]: an in-process test double for crates that use agents.
//!
//! The crate also builds the `fake-agent` binary, which stands in for
//! `claude` in tests by replaying recorded envelopes.

mod error;
#[cfg(windows)]
mod job;
mod provider;
pub mod providers;
pub mod runner;
mod scripted;
pub mod tuning;

pub use error::AgentError;
pub use provider::{
    BoxFuture, DEFAULT_TIMEOUT, Detection, Effort, MAX_PROMPT_BYTES, Provider, Request, Response,
    Status,
};
pub use providers::claude_code::ClaudeCode;
pub use scripted::{Reply, ScriptedProvider};
pub use tuning::{AgentTuning, Choice, Task, Tuning, UnknownEffort};

/// Detects every known provider, Claude Code first. A provider whose adapter
/// is not written yet reports [`Status::NotImplemented`].
pub async fn detect_all() -> Vec<Detection> {
    detect_each(&providers::all()).await
}

/// Detects each of `providers`, in order.
pub async fn detect_each(providers: &[Box<dyn Provider>]) -> Vec<Detection> {
    let mut found = Vec::with_capacity(providers.len());
    for p in providers {
        found.push(p.detect().await);
    }
    found
}

/// The first provider in `providers` whose detection is [`Status::Ready`].
pub async fn first_ready(providers: Vec<Box<dyn Provider>>) -> Option<Box<dyn Provider>> {
    for p in providers {
        if p.detect().await.status == Status::Ready {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_provider_is_listed_once_claude_code_first() {
        let ids: Vec<_> = providers::all().iter().map(|p| p.id()).collect();
        assert_eq!(ids, ["claude-code", "codex", "gemini", "ollama"]);
    }

    #[tokio::test]
    async fn placeholders_report_not_implemented() {
        // A stand-in, not a real adapter, so this test outlives the adapters.
        let p = providers::NotImplemented::new("placeholder", "Placeholder");
        assert_eq!(p.detect().await.status, Status::NotImplemented);
        let schema = serde_json::json!({"type": "object"});
        assert!(matches!(
            p.complete(Request::new("x", schema)).await,
            Err(AgentError::NotImplemented {
                provider: "placeholder"
            })
        ));
    }

    #[tokio::test]
    async fn first_ready_skips_what_is_not_ready() {
        let list: Vec<Box<dyn Provider>> = vec![
            Box::new(providers::NotImplemented::new("placeholder", "Placeholder")),
            Box::new(ScriptedProvider::new([]).with_id("x")),
        ];
        assert_eq!(first_ready(list).await.unwrap().id(), "x");
    }
}
