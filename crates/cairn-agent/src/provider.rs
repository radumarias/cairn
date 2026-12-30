//! The [`Provider`] trait and the types every adapter shares.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

use serde::Serialize;

use crate::AgentError;

/// A boxed, sendable future. [`Provider`] returns these instead of using
/// `async fn` so that providers can be held as `Box<dyn Provider>`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// An agent CLI on the developer's machine (R3).
///
/// Whatever account, subscription, model or local model the developer set up
/// for that CLI is what gets used. A provider never reads, asks for or stores
/// a credential.
pub trait Provider: Send + Sync + std::fmt::Debug {
    /// Stable id: `"claude-code"`, `"codex"`, `"gemini"` or `"ollama"`.
    fn id(&self) -> &'static str;

    /// Name to show a person, such as `"Claude Code"`.
    fn name(&self) -> &'static str;

    /// Whether the CLI is installed, which version, and whether it is signed in.
    /// Never fails: every problem is described in the [`Detection`].
    fn detect(&self) -> BoxFuture<'_, Detection>;

    /// Runs one request. Calls to one provider run one at a time unless
    /// [`Request::parallel`] allows more.
    fn complete(&self, req: Request) -> BoxFuture<'_, Result<Response, AgentError>>;
}

/// How much effort the model should spend. Passed only when set, so by
/// default the developer's own configuration applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    /// `low`
    Low,
    /// `medium`
    Medium,
    /// `high`
    High,
    /// `xhigh`
    XHigh,
    /// `max`
    Max,
}

impl Effort {
    /// Every effort, lowest first.
    pub const ALL: [Effort; 5] = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::XHigh,
        Effort::Max,
    ];

    /// The value agent CLIs take: `low`, `medium`, `high`, `xhigh` or `max`.
    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::XHigh => "xhigh",
            Effort::Max => "max",
        }
    }
}

/// An effort name that is none of [`Effort::ALL`]'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownEffort;

impl std::fmt::Display for UnknownEffort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = Effort::ALL.iter().map(|e| e.as_str()).collect();
        write!(f, "an effort must be one of {}", names.join(", "))
    }
}

impl std::error::Error for UnknownEffort {}

impl std::str::FromStr for Effort {
    type Err = UnknownEffort;

    /// Parses an effort from its [`Effort::as_str`] name.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Effort::ALL
            .into_iter()
            .find(|e| e.as_str() == s)
            .ok_or(UnknownEffort)
    }
}

/// Default time a request may take before its process tree is killed.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(180);

/// Largest prompt a request may carry, in bytes. Claude Code caps piped stdin
/// at 10 MB.
pub const MAX_PROMPT_BYTES: usize = 10 * 1024 * 1024;

/// One request to a model.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Request {
    /// The prompt. Sent on stdin, never on the command line.
    pub prompt: String,
    /// Replaces the CLI's default system prompt when set.
    pub system: Option<String>,
    /// JSON Schema the answer must match. A reply without a matching value is
    /// [`AgentError::BadOutput`].
    pub schema: serde_json::Value,
    /// Model name or alias. `None` keeps the developer's configured model.
    pub model: Option<String>,
    /// Effort level. `None` keeps the developer's configured effort.
    pub effort: Option<Effort>,
    /// Time allowed for the whole call.
    pub timeout: Duration,
    /// The analysed repositories: one, or every member of a system and the
    /// system's own directory. The child process never runs inside any of
    /// them; code from them travels as text in the prompt.
    pub repos: Vec<PathBuf>,
    /// How many calls to the provider may run at once, this one included, at
    /// most [`MAX_PARALLEL`](crate::runner::MAX_PARALLEL). With 1 it runs alone.
    /// The time a call waits for others counts against its timeout, so whoever
    /// makes many sends no more at once than this.
    pub parallel: u32,
}

impl Request {
    /// A request with no system prompt, the developer's model and effort, and
    /// [`DEFAULT_TIMEOUT`].
    pub fn new(prompt: impl Into<String>, schema: serde_json::Value) -> Self {
        Request {
            prompt: prompt.into(),
            system: None,
            schema,
            model: None,
            effort: None,
            timeout: DEFAULT_TIMEOUT,
            repos: Vec::new(),
            parallel: 1,
        }
    }

    /// Sets how many calls may run at once.
    pub fn parallel(mut self, parallel: u32) -> Self {
        self.parallel = parallel;
        self
    }

    /// Sets the system prompt.
    pub fn system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(system.into());
        self
    }

    /// Sets the model.
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Sets the effort.
    pub fn effort(mut self, effort: Effort) -> Self {
        self.effort = Some(effort);
        self
    }

    /// Sets the timeout.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Names the analysed repository, so the call never runs inside it.
    /// Replaces any directory named before; see [`Request::repos`] for several.
    pub fn repo(mut self, repo: impl Into<PathBuf>) -> Self {
        self.repos = vec![repo.into()];
        self
    }

    /// Names every analysed directory (the members of a system and the
    /// system's own directory), so the call runs inside none of them.
    /// Replaces any directory named before.
    pub fn repos(mut self, repos: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        self.repos = repos.into_iter().map(Into::into).collect();
        self
    }
}

/// A successful reply.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Response {
    /// Id of the provider that answered.
    pub provider: &'static str,
    /// The value matching [`Request::schema`].
    pub output: serde_json::Value,
    /// Free text the CLI returned beside the value; often empty.
    pub text: String,
    /// The model that answered, when the CLI says.
    pub model: Option<String>,
    /// The CLI's own cost estimate in US dollars, when it gives one. It is an
    /// estimate, not a bill; with a subscription the call counts against plan
    /// limits instead.
    pub cost_usd: Option<f64>,
}

impl Response {
    /// A response from `provider` carrying `output`, with no text, model or
    /// cost. For adapters and for test doubles.
    pub fn new(provider: &'static str, output: serde_json::Value) -> Self {
        Response {
            provider,
            output,
            text: String::new(),
            model: None,
            cost_usd: None,
        }
    }
}

/// Where a provider stands on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Installed and signed in: requests can be sent.
    Ready,
    /// Installed but not signed in.
    NotSignedIn,
    /// Not found on this machine.
    NotInstalled,
    /// Cairn has no adapter for it yet.
    NotImplemented,
    /// Found, but asking it about itself failed; see [`Detection::detail`].
    Error,
}

/// What [`Provider::detect`] found. Holds no credential, only how the CLI
/// says it is signed in.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Detection {
    /// Provider id.
    pub id: &'static str,
    /// Provider name.
    pub name: &'static str,
    /// Where it stands.
    pub status: Status,
    /// The binary that was found.
    pub binary: Option<PathBuf>,
    /// Version the CLI reports.
    pub version: Option<String>,
    /// How the CLI says it is signed in, in its own words (for Claude Code:
    /// `claude.ai`, `oauth_token`, `api_key`, `api_key_helper`, `third_party`).
    pub auth_method: Option<String>,
    /// A sentence for a person when something is missing or wrong.
    pub detail: Option<String>,
}

impl Detection {
    /// A detection with only a status; the other fields are empty.
    pub fn new(id: &'static str, name: &'static str, status: Status) -> Self {
        Detection {
            id,
            name,
            status,
            binary: None,
            version: None,
            auth_method: None,
            detail: None,
        }
    }

    /// Sets [`Detection::detail`].
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn repo_and_repos_name_the_directories_to_stay_out_of() {
        let req = Request::new("p", serde_json::json!({}));
        assert!(req.repos.is_empty());
        let req = req.repo("/a").repo("/b");
        assert_eq!(req.repos, [Path::new("/b")]);
        let req = req.repos(["/core", "/cli", "/system"]);
        assert_eq!(
            req.repos,
            [Path::new("/core"), Path::new("/cli"), Path::new("/system")]
        );
    }
}
