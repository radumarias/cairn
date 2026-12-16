//! Claude Code adapter.
//!
//! Uses the developer's existing Claude Code login (a Claude subscription, or
//! whatever else they set up). Checked against Claude Code 2.1.340 and its
//! documentation on 2026-12-09:
//! [headless](https://code.claude.com/docs/en/headless),
//! [CLI reference](https://code.claude.com/docs/en/cli-reference),
//! [structured outputs](https://code.claude.com/docs/en/agent-sdk/structured-outputs).
//!
//! - Installed: `CAIRN_CLAUDE_BIN`, otherwise `claude` on `PATH`.
//! - Signed in: `claude auth status` prints JSON and exits 0 when logged in,
//!   1 when not. Only `loggedIn`, `authMethod` and `apiProvider` are read.
//! - Call: `claude -p --output-format=json --json-schema=<schema> --tools=
//!   --disallowedTools=mcp__* --strict-mcp-config --disable-slash-commands
//!   --no-session-persistence --permission-mode=dontAsk --max-turns=<n>
//!   [--system-prompt-file=<file>] [--model=<m>] [--effort=<e>]`, prompt on
//!   stdin. Every valued flag uses the `--flag=value` form, so no value can be
//!   read as another flag.
//! - Never `--bare`: bare mode ignores the subscription login and the keychain
//!   and needs an API key, which would break R3.
//! - It runs in an empty scratch directory (see [`crate::runner`]): without
//!   `--bare`, `claude -p` loads hooks and MCP servers from its working
//!   directory, even an untrusted one.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::runner::{self, Invocation, Output, RunError, Scratch};
use crate::{
    AgentError, BoxFuture, Detection, MAX_PROMPT_BYTES, Provider, Request, Response, Status,
};

/// Provider id.
pub const ID: &str = "claude-code";
/// Provider name.
pub const NAME: &str = "Claude Code";
/// Environment variable that overrides where the `claude` binary is.
pub const BIN_ENV: &str = "CAIRN_CLAUDE_BIN";
/// `--max-turns` for a call. With `--tools=` the only tool left is the one
/// Claude Code adds for structured output, so one turn produces the value and
/// the others leave room for its schema-validation retries.
/// `scripts/try-claude-code.sh` reports the smallest value that works.
pub const MAX_TURNS: u32 = 3;
/// Time allowed for `claude --version` and `claude auth status`.
pub const DETECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Largest JSON schema, in bytes. It travels as a command-line argument,
/// and Linux caps one argument at 128 KiB.
pub const MAX_SCHEMA_BYTES: usize = 64 * 1024;
/// Longest CLI text kept in an error.
const MAX_MESSAGE_CHARS: usize = 2000;

/// The Claude Code provider, found through `CAIRN_CLAUDE_BIN` or `PATH`.
pub fn provider() -> Box<dyn Provider> {
    Box::new(ClaudeCode::new())
}

/// Variables Cairn sets for the child, besides the allowlisted ones it
/// passes on. Cairn's prompts carry everything the model needs, so the
/// developer's `CLAUDE.md` files and auto memory are not loaded into them.
pub const CHILD_ENV: &[(&str, &str)] = &[
    ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
];

/// The Claude Code provider. Calls to one `claude` binary run one at a time
/// across the whole process ([`runner::call_lock`]).
#[derive(Debug, Default, Clone)]
pub struct ClaudeCode {
    bin: Option<PathBuf>,
    scratch_root: Option<PathBuf>,
}

impl ClaudeCode {
    /// Finds `claude` at each call, through `CAIRN_CLAUDE_BIN` or `PATH`, so
    /// installing it later needs no restart.
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses the binary at `bin`.
    pub fn with_binary(bin: impl Into<PathBuf>) -> Self {
        ClaudeCode {
            bin: Some(bin.into()),
            ..Self::default()
        }
    }

    /// Creates scratch directories under `root` instead of
    /// [`runner::default_scratch_root`].
    pub fn scratch_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.scratch_root = Some(root.into());
        self
    }

    fn binary(&self) -> Option<PathBuf> {
        match &self.bin {
            Some(bin) => runner::locate("claude", Some(bin.as_os_str()), None),
            None => runner::locate(
                "claude",
                std::env::var_os(BIN_ENV).as_deref(),
                std::env::var_os("PATH").as_deref(),
            ),
        }
    }

    fn scratch(&self, repos: &[PathBuf]) -> Result<Scratch, AgentError> {
        let root = self
            .scratch_root
            .clone()
            .unwrap_or_else(runner::default_scratch_root);
        Scratch::create(&root, repos).map_err(|e| AgentError::Io {
            provider: ID,
            message: e.to_string(),
        })
    }

    async fn run_quick(&self, bin: &Path, args: &[&str]) -> Result<Output, String> {
        let scratch = self.scratch(&[]).map_err(|e| e.to_string())?;
        let inv = Invocation {
            program: bin.to_path_buf(),
            args: args.iter().map(OsString::from).collect(),
            stdin: Vec::new(),
            cwd: scratch.work().to_path_buf(),
            env: child_env(),
            timeout: DETECT_TIMEOUT,
        };
        runner::run(inv).await.map_err(|e| match e {
            RunError::NotFound => "the binary disappeared".to_string(),
            RunError::TimedOut => format!("no answer within {}s", DETECT_TIMEOUT.as_secs()),
            RunError::Io(e) => e.to_string(),
        })
    }

    async fn detect_inner(&self) -> Detection {
        let Some(bin) = self.binary() else {
            return Detection::new(ID, NAME, Status::NotInstalled).with_detail(
                "Install Claude Code and sign in, or set CAIRN_CLAUDE_BIN to its path.",
            );
        };
        let mut found = Detection::new(ID, NAME, Status::Error);
        found.binary = Some(bin.clone());
        found.version = match self.run_quick(&bin, &["--version"]).await {
            Ok(out) if out.success() => out.stdout.split_whitespace().next().map(str::to_owned),
            _ => None,
        };
        let out = match self.run_quick(&bin, &["auth", "status"]).await {
            Ok(out) => out,
            Err(e) => return found.with_detail(format!("`claude auth status` failed: {e}")),
        };
        match parse_auth_status(&out) {
            Some(auth) => {
                found.auth_method = auth.method;
                if auth.logged_in {
                    found.status = Status::Ready;
                } else {
                    found.status = Status::NotSignedIn;
                    found.detail =
                        Some("Run `claude` once and sign in; Cairn uses that login.".into());
                }
                found
            }
            None => found.with_detail(format!(
                "`claude auth status` gave no readable answer: {}",
                cli_text(&out)
            )),
        }
    }

    async fn complete_inner(&self, req: Request) -> Result<Response, AgentError> {
        let bin = self
            .binary()
            .ok_or(AgentError::NotInstalled { provider: ID })?;
        if req.prompt.len() > MAX_PROMPT_BYTES {
            return Err(AgentError::InputTooLarge {
                provider: ID,
                bytes: req.prompt.len(),
                limit: MAX_PROMPT_BYTES,
            });
        }
        let schema_bytes = req.schema.to_string().len();
        if schema_bytes > MAX_SCHEMA_BYTES {
            return Err(AgentError::InputTooLarge {
                provider: ID,
                bytes: schema_bytes,
                limit: MAX_SCHEMA_BYTES,
            });
        }
        if let Some(model) = &req.model
            && !valid_model(model)
        {
            return Err(AgentError::Failed {
                provider: ID,
                message: format!("{model:?} is not a model name"),
            });
        }
        let started = std::time::Instant::now();
        let timed_out = AgentError::Timeout {
            provider: ID,
            after: req.timeout,
        };
        // Waiting for an earlier call counts against this call's timeout.
        let _one_at_a_time =
            tokio::time::timeout(req.timeout, runner::call_lock(&bin).lock_owned())
                .await
                .map_err(|_| timed_out)?;
        let scratch = self.scratch(&req.repos)?;
        let system_file = match &req.system {
            Some(system) => {
                let file = scratch.input().join("system-prompt.md");
                std::fs::write(&file, system).map_err(|e| AgentError::Io {
                    provider: ID,
                    message: e.to_string(),
                })?;
                Some(file)
            }
            None => None,
        };
        let inv = Invocation {
            program: bin,
            args: call_args(&req, system_file.as_deref()),
            stdin: req.prompt.into_bytes(),
            cwd: scratch.work().to_path_buf(),
            env: child_env(),
            timeout: req.timeout.saturating_sub(started.elapsed()),
        };
        let out = runner::run(inv).await.map_err(|e| match e {
            RunError::NotFound => AgentError::NotInstalled { provider: ID },
            RunError::TimedOut => AgentError::Timeout {
                provider: ID,
                after: req.timeout,
            },
            RunError::Io(e) => AgentError::Io {
                provider: ID,
                message: e.to_string(),
            },
        })?;
        drop(scratch);
        parse_call(&out, req.model.as_deref())
    }
}

impl Provider for ClaudeCode {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        Box::pin(self.detect_inner())
    }

    fn complete(&self, req: Request) -> BoxFuture<'_, Result<Response, AgentError>> {
        Box::pin(self.complete_inner(req))
    }
}

/// The child's environment: the allowlisted variables plus [`CHILD_ENV`].
pub fn child_env() -> Vec<(OsString, OsString)> {
    let mut env = runner::scrub_env(std::env::vars_os());
    env.extend(CHILD_ENV.iter().map(|(k, v)| (k.into(), v.into())));
    env
}

/// The arguments of a call. `--bare` is never among them.
pub fn call_args(req: &Request, system_file: Option<&Path>) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-p",
        "--output-format=json",
        "--tools=",
        "--disallowedTools=mcp__*",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--permission-mode=dontAsk",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(format!("--max-turns={MAX_TURNS}").into());
    args.push(format!("--json-schema={}", req.schema).into());
    if let Some(file) = system_file {
        let mut arg = OsString::from("--system-prompt-file=");
        arg.push(file.as_os_str());
        args.push(arg);
    }
    if let Some(model) = &req.model {
        args.push(format!("--model={model}").into());
    }
    if let Some(effort) = req.effort {
        args.push(format!("--effort={}", effort.as_str()).into());
    }
    args
}

/// A model name or alias: letters, digits and `.-_:/@[]`, not starting with `-`.
pub(crate) fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_:/@[]".contains(c))
}

/// What `claude auth status` says.
#[derive(Debug, PartialEq)]
struct AuthStatus {
    logged_in: bool,
    method: Option<String>,
}

fn parse_auth_status(out: &Output) -> Option<AuthStatus> {
    let json: Value = serde_json::from_str(out.stdout.trim()).ok()?;
    let logged_in = json.get("loggedIn")?.as_bool()?;
    let method = json
        .get("authMethod")
        .and_then(Value::as_str)
        .filter(|m| *m != "none")
        .map(|m| match json.get("apiProvider").and_then(Value::as_str) {
            Some(p) if p != "firstParty" => format!("{m} ({p})"),
            _ => m.to_owned(),
        });
    Some(AuthStatus {
        // Exit code 0 means logged in; both must agree.
        logged_in: logged_in && out.success(),
        method,
    })
}

/// Reads the JSON envelope of a call into a [`Response`] or an error.
fn parse_call(out: &Output, model: Option<&str>) -> Result<Response, AgentError> {
    let envelope = match serde_json::from_str::<Value>(out.stdout.trim()) {
        Ok(v) if v.get("type").and_then(Value::as_str) == Some("result") => v,
        Ok(_) | Err(_) if !out.success() => {
            return Err(AgentError::Failed {
                provider: ID,
                message: cli_text(out),
            });
        }
        _ => {
            return Err(AgentError::BadOutput {
                provider: ID,
                message: format!("not a result envelope: {}", clip(out.stdout.trim())),
            });
        }
    };
    let text = envelope
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let subtype = envelope
        .get("subtype")
        .and_then(Value::as_str)
        .unwrap_or("");
    let is_error = envelope
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if is_error || subtype != "success" || !out.success() {
        let message = error_text(&envelope, out);
        let failure = classify(&envelope, &text);
        return Err(if failure == Failure::NotSignedIn {
            AgentError::NotSignedIn {
                provider: ID,
                message,
            }
        } else if failure == Failure::Limit {
            AgentError::LimitReached {
                provider: ID,
                message,
            }
        } else if matches!(
            subtype,
            "error_max_structured_output_retries" | "error_max_turns"
        ) {
            AgentError::BadOutput {
                provider: ID,
                message: format!("{subtype}: {message}"),
            }
        } else {
            AgentError::Failed {
                provider: ID,
                message,
            }
        });
    }
    let output = match envelope.get("structured_output") {
        Some(v) if !v.is_null() => v.clone(),
        _ => {
            return Err(AgentError::BadOutput {
                provider: ID,
                message: "the reply has no structured_output".into(),
            });
        }
    };
    // The model that answered, as the CLI reports it; the requested name
    // (often an alias) only when the envelope does not say.
    let answered = envelope
        .get("modelUsage")
        .and_then(Value::as_object)
        .filter(|usage| usage.len() == 1)
        .and_then(|usage| usage.keys().next().cloned());
    let model = answered.or_else(|| model.map(str::to_owned));
    Ok(Response {
        provider: ID,
        output,
        text,
        model,
        cost_usd: envelope.get("total_cost_usd").and_then(Value::as_f64),
    })
}

/// What kind of failure an error envelope reports. The structured fields
/// decide first; the text is read only when they say nothing, limits before
/// sign-in, and only with narrow phrases.
#[derive(Debug, PartialEq)]
enum Failure {
    NotSignedIn,
    Limit,
    Other,
}

fn classify(envelope: &Value, text: &str) -> Failure {
    let api_error = envelope.get("api_error").and_then(Value::as_str);
    match api_error {
        Some("no_credential" | "authentication_failed" | "oauth_org_not_allowed") => {
            return Failure::NotSignedIn;
        }
        Some("rate_limit" | "billing_error") => return Failure::Limit,
        _ => {}
    }
    match envelope.get("api_error_status").and_then(Value::as_u64) {
        Some(401) => return Failure::NotSignedIn,
        Some(429) => return Failure::Limit,
        _ => {}
    }
    let text = text.to_ascii_lowercase();
    if ["usage limit", "limit reached", "rate limit"]
        .iter()
        .any(|p| text.contains(p))
    {
        Failure::Limit
    } else if [
        "not logged in",
        "please run /login",
        "invalid api key",
        "oauth token has expired",
    ]
    .iter()
    .any(|p| text.contains(p))
    {
        Failure::NotSignedIn
    } else {
        Failure::Other
    }
}

/// The CLI's own explanation of a failed call.
fn error_text(envelope: &Value, out: &Output) -> String {
    if let Some(text) = envelope
        .get("result")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty())
    {
        return clip(text.trim());
    }
    let errors: Vec<&str> = envelope
        .get("errors")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if !errors.is_empty() {
        return clip(&errors.join("; "));
    }
    cli_text(out)
}

/// Stderr, else stdout, else the exit code.
fn cli_text(out: &Output) -> String {
    let text = [out.stderr.trim(), out.stdout.trim()]
        .into_iter()
        .find(|t| !t.is_empty());
    match (text, out.code) {
        (Some(t), _) => clip(t),
        (None, Some(code)) => format!("exit code {code} with no output"),
        (None, None) => "ended by a signal with no output".into(),
    }
}

fn clip(text: &str) -> String {
    match text.char_indices().nth(MAX_MESSAGE_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGNED_IN: &str = include_str!("../../fixtures/claude-code/auth-status-signed-in.json");
    const SIGNED_OUT: &str = include_str!("../../fixtures/claude-code/auth-status-signed-out.json");
    const SUCCESS: &str = include_str!("../../fixtures/claude-code/call-success.json");
    const NOT_SIGNED_IN: &str = include_str!("../../fixtures/claude-code/call-not-signed-in.json");
    const SCHEMA_FAILURE: &str =
        include_str!("../../fixtures/claude-code/call-schema-failure.json");
    const LIMIT: &str = include_str!("../../fixtures/claude-code/call-limit-reached.json");
    const MALFORMED: &str = include_str!("../../fixtures/claude-code/call-malformed.txt");

    fn out(code: i32, stdout: &str) -> Output {
        Output {
            code: Some(code),
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn req() -> Request {
        Request::new("hi", serde_json::json!({"type": "object"}))
    }

    #[test]
    fn args_are_the_documented_call_and_never_bare() {
        let args = call_args(&req(), None);
        let args: Vec<_> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "-p",
                "--output-format=json",
                "--tools=",
                "--disallowedTools=mcp__*",
                "--strict-mcp-config",
                "--disable-slash-commands",
                "--no-session-persistence",
                "--permission-mode=dontAsk",
                "--max-turns=3",
                r#"--json-schema={"type":"object"}"#,
            ]
        );
        let full = req()
            .model("opus")
            .effort(crate::Effort::High)
            .system("be brief");
        let args = call_args(&full, Some(Path::new("/s/system-prompt.md")));
        let args: Vec<_> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert!(args.contains(&"--system-prompt-file=/s/system-prompt.md"));
        assert!(args.contains(&"--model=opus"));
        assert!(args.contains(&"--effort=high"));
        assert!(!args.iter().any(|a| a.contains("bare")));
    }

    #[test]
    fn model_names_cannot_smuggle_flags() {
        assert!(valid_model("opus"));
        assert!(valid_model("claude-sonnet-5-5"));
        assert!(valid_model("sonnet[1m]"));
        assert!(!valid_model("--bare"));
        assert!(!valid_model("opus --bare"));
        assert!(!valid_model(""));
    }

    #[test]
    fn auth_status_fixtures() {
        assert_eq!(
            parse_auth_status(&out(0, SIGNED_IN)),
            Some(AuthStatus {
                logged_in: true,
                method: Some("claude.ai".into())
            })
        );
        assert_eq!(
            parse_auth_status(&out(1, SIGNED_OUT)),
            Some(AuthStatus {
                logged_in: false,
                method: None
            })
        );
        assert_eq!(parse_auth_status(&out(0, "nope")), None);
    }

    #[test]
    fn success_envelope() {
        let r = parse_call(&out(0, SUCCESS), None).unwrap();
        assert_eq!(r.output, serde_json::json!({"answer": "hi"}));
        assert_eq!(r.model.as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(r.cost_usd, Some(0.0123));
        assert_eq!(r.provider, ID);
        let r = parse_call(&out(0, SUCCESS), Some("sonnet")).unwrap();
        assert_eq!(
            r.model.as_deref(),
            Some("claude-sonnet-5-5"),
            "the CLI's name wins"
        );
        let mut v: Value = serde_json::from_str(SUCCESS).unwrap();
        v["modelUsage"] = serde_json::json!({});
        let r = parse_call(&out(0, &v.to_string()), Some("sonnet")).unwrap();
        assert_eq!(r.model.as_deref(), Some("sonnet"));
    }

    #[test]
    fn recorded_not_signed_in_envelope() {
        match parse_call(&out(1, NOT_SIGNED_IN), None) {
            Err(AgentError::NotSignedIn { message, .. }) => {
                assert_eq!(message, "Not logged in · Please run /login");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn schema_failure_is_bad_output() {
        match parse_call(&out(1, SCHEMA_FAILURE), None) {
            Err(AgentError::BadOutput { message, .. }) => {
                assert!(message.starts_with("error_max_structured_output_retries"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn limit_keeps_the_cli_text() {
        match parse_call(&out(1, LIMIT), None) {
            Err(AgentError::LimitReached { message, .. }) => {
                assert!(message.contains("usage limit reached"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn structured_fields_decide_before_text() {
        let env = |v: Value| v;
        assert_eq!(
            classify(
                &env(serde_json::json!({"api_error": "rate_limit"})),
                "run /login"
            ),
            Failure::Limit
        );
        assert_eq!(
            classify(
                &env(serde_json::json!({})),
                "Usage limit reached; or run /login to switch account"
            ),
            Failure::Limit
        );
        assert_eq!(
            classify(&env(serde_json::json!({"api_error_status": 401})), ""),
            Failure::NotSignedIn
        );
        assert_eq!(
            classify(&env(serde_json::json!({})), "see /login docs"),
            Failure::Other
        );
    }

    #[test]
    fn malformed_and_failed_output() {
        assert!(matches!(
            parse_call(&out(0, MALFORMED), None),
            Err(AgentError::BadOutput { .. })
        ));
        let bad_flag = Output {
            code: Some(1),
            stdout: String::new(),
            stderr: "error: unknown option '--x'\n".into(),
        };
        match parse_call(&bad_flag, None) {
            Err(AgentError::Failed { message, .. }) => {
                assert_eq!(message, "error: unknown option '--x'");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn success_without_structured_output_is_bad_output() {
        let mut v: Value = serde_json::from_str(SUCCESS).unwrap();
        v.as_object_mut().unwrap().remove("structured_output");
        assert!(matches!(
            parse_call(&out(0, &v.to_string()), None),
            Err(AgentError::BadOutput { .. })
        ));
    }

    #[test]
    fn long_text_is_clipped() {
        let long = "é".repeat(MAX_MESSAGE_CHARS + 10);
        assert_eq!(clip(&long).chars().count(), MAX_MESSAGE_CHARS + 1);
    }
}
