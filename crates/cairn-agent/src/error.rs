//! Why a request to a provider failed.

use std::time::Duration;

/// Why a request to a provider failed. Every variant names the provider, and
/// where the CLI explained itself its own words are kept, so the UI can show
/// them and keep working without prose (R4).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AgentError {
    /// The CLI is not on this machine.
    #[error("{provider} is not installed")]
    NotInstalled {
        /// Provider id.
        provider: &'static str,
    },
    /// Cairn has no adapter for this provider yet.
    #[error("{provider} is not supported yet")]
    NotImplemented {
        /// Provider id.
        provider: &'static str,
    },
    /// The CLI is installed but not signed in.
    #[error("{provider} is not signed in: {message}")]
    NotSignedIn {
        /// Provider id.
        provider: &'static str,
        /// The CLI's own text.
        message: String,
    },
    /// A usage or rate limit of the developer's plan was hit.
    #[error("{provider} reached a usage limit: {message}")]
    LimitReached {
        /// Provider id.
        provider: &'static str,
        /// The CLI's own text, which usually says when the limit resets.
        message: String,
    },
    /// The call took longer than its timeout; its process tree was killed.
    #[error("{provider} did not answer within {}s", after.as_secs())]
    Timeout {
        /// Provider id.
        provider: &'static str,
        /// The timeout that passed.
        after: Duration,
    },
    /// The CLI answered, but not with a value that matches the schema, or not
    /// in a form Cairn can read.
    #[error("{provider} gave output Cairn cannot use: {message}")]
    BadOutput {
        /// Provider id.
        provider: &'static str,
        /// What was wrong.
        message: String,
    },
    /// The prompt is larger than the CLI accepts.
    #[error("the prompt for {provider} is {bytes} bytes; the limit is {limit}")]
    InputTooLarge {
        /// Provider id.
        provider: &'static str,
        /// Size of the prompt.
        bytes: usize,
        /// The limit.
        limit: usize,
    },
    /// The CLI ran and reported a failure that is none of the above.
    #[error("{provider} failed: {message}")]
    Failed {
        /// Provider id.
        provider: &'static str,
        /// The CLI's own text.
        message: String,
    },
    /// Cairn could not prepare or start the call.
    #[error("could not run {provider}: {message}")]
    Io {
        /// Provider id.
        provider: &'static str,
        /// What went wrong.
        message: String,
    },
}

impl AgentError {
    /// Id of the provider the error came from.
    pub fn provider(&self) -> &'static str {
        match self {
            AgentError::NotInstalled { provider }
            | AgentError::NotImplemented { provider }
            | AgentError::NotSignedIn { provider, .. }
            | AgentError::LimitReached { provider, .. }
            | AgentError::Timeout { provider, .. }
            | AgentError::BadOutput { provider, .. }
            | AgentError::InputTooLarge { provider, .. }
            | AgentError::Failed { provider, .. }
            | AgentError::Io { provider, .. } => provider,
        }
    }

    /// Whether the same request may be answered when it is made again at once.
    pub fn may_pass(&self) -> bool {
        matches!(
            self,
            AgentError::Failed { .. } | AgentError::Timeout { .. } | AgentError::BadOutput { .. }
        )
    }
}
