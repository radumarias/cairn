//! Codex CLI adapter.
//!
//! Uses the developer's existing Codex login (a ChatGPT plan, or whatever they
//! set up with `codex login`); `CODEX_API_KEY` is never read or set. Checked
//! against the documentation on 2026-12-12:
//! [non-interactive mode](https://developers.openai.com/codex/noninteractive)
//! (now served from <https://learn.chatgpt.com/docs/non-interactive-mode>) and
//! the [command reference](https://learn.chatgpt.com/docs/developer-commands?surface=cli).
//!
//! - Installed: `CAIRN_CODEX_BIN`, otherwise `codex` on `PATH`.
//! - Signed in: `codex login status` "exits with 0 when logged in" (command
//!   reference). Only the exit code decides; the text is only searched for
//!   the words `chatgpt` and `api key` to say how the developer signed in, and
//!   is never stored, as it may hold a masked key.
//! - Call: `codex exec --json --ephemeral --skip-git-repo-check
//!   --sandbox=read-only --output-schema=<file> [--model=<m>]
//!   [-c model_reasoning_effort="<e>"] -`, prompt on stdin (`-` reads the
//!   whole prompt from stdin). `--json` makes stdout JSON Lines
//!   (`thread.started`, `turn.started`, `item.*`, `turn.completed`,
//!   `turn.failed`, `error`); the answer is the text of the last
//!   `agent_message` item, which `--output-schema` makes a JSON document.
//! - Codex has no system-prompt flag, so a system prompt goes before the
//!   prompt on stdin.
//! - The developer's `config.toml` is kept (no `--ignore-user-config`), so
//!   their model choice applies. The call runs in an empty scratch directory
//!   with a read-only sandbox. `CODEX_HOME` (a directory, not a secret) is
//!   passed on when set, so a developer who moved Codex's home keeps the login.
//!
//! Not confirmed by the pages above: the exit code of `codex login status`
//! when signed out (non-zero, from third-party reports), the error texts of
//! limits and sign-in failures (matched by narrow phrases), and
//! `model_reasoning_effort` values (`minimal`..`xhigh` from OpenAI's sample
//! config; `Effort::Max` is sent as `xhigh`). No `codex` binary was available,
//! so the fixtures in `fixtures/codex` are written from the documented event
//! shapes, not recorded. OpenAI's structured output wants
//! `additionalProperties: false` and every property required; a schema that
//! breaks that comes back as [`AgentError::Failed`] with the service's text.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::runner::{self, Invocation, Output, RunError, Scratch};
use crate::{
    AgentError, BoxFuture, Detection, Effort, MAX_PROMPT_BYTES, Provider, Request, Response, Status,
};

/// Provider id.
pub const ID: &str = "codex";
/// Provider name.
pub const NAME: &str = "Codex CLI";
/// Environment variable that overrides where the `codex` binary is.
pub const BIN_ENV: &str = "CAIRN_CODEX_BIN";
/// Time allowed for `codex --version` and `codex login status`.
pub const DETECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Largest JSON schema, in bytes. It is written to a file, not passed as an
/// argument, but a schema larger than this is not a sensible request.
pub const MAX_SCHEMA_BYTES: usize = 64 * 1024;
/// Longest CLI text kept in an error.
const MAX_MESSAGE_CHARS: usize = 2000;

/// The Codex CLI provider, found through `CAIRN_CODEX_BIN` or `PATH`.
pub fn provider() -> Box<dyn Provider> {
    Box::new(Codex::new())
}

/// The Codex CLI provider. Calls to one `codex` binary run one at a time
/// across the whole process ([`runner::call_lock`]).
#[derive(Debug, Default, Clone)]
pub struct Codex {
    bin: Option<PathBuf>,
    scratch_root: Option<PathBuf>,
}

impl Codex {
    /// Finds `codex` at each call, through `CAIRN_CODEX_BIN` or `PATH`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses the binary at `bin`.
    pub fn with_binary(bin: impl Into<PathBuf>) -> Self {
        Codex {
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
            Some(bin) => runner::locate("codex", Some(bin.as_os_str()), None),
            None => runner::locate(
                "codex",
                std::env::var_os(BIN_ENV).as_deref(),
                std::env::var_os("PATH").as_deref(),
            ),
        }
    }

    fn scratch(&self, repo: Option<&Path>) -> Result<Scratch, AgentError> {
        let root = self
            .scratch_root
            .clone()
            .unwrap_or_else(runner::default_scratch_root);
        Scratch::create(&root, repo).map_err(|e| AgentError::Io {
            provider: ID,
            message: e.to_string(),
        })
    }

    async fn run_quick(&self, bin: &Path, args: &[&str]) -> Result<Output, String> {
        let scratch = self.scratch(None).map_err(|e| e.to_string())?;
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
                "Install the Codex CLI and run `codex login`, or set CAIRN_CODEX_BIN to its path.",
            );
        };
        let mut found = Detection::new(ID, NAME, Status::Error);
        found.binary = Some(bin.clone());
        found.version = match self.run_quick(&bin, &["--version"]).await {
            Ok(out) if out.success() => version_of(&out.stdout),
            _ => None,
        };
        let out = match self.run_quick(&bin, &["login", "status"]).await {
            Ok(out) => out,
            Err(e) => return found.with_detail(format!("`codex login status` failed: {e}")),
        };
        match out.code {
            Some(0) => {
                found.status = Status::Ready;
                found.auth_method = auth_method(&out);
            }
            Some(_) if signed_out_text(&out) => {
                found.status = Status::NotSignedIn;
                found.detail = Some("Run `codex login`; Cairn uses that login.".into());
            }
            Some(_) => {
                // Its text may hold a masked key, so it is not repeated here.
                found.detail = Some(format!(
                    "`codex login status` exited with code {}; run it in a terminal to see why.",
                    out.code.unwrap_or_default()
                ));
            }
            None => {
                found.detail = Some("`codex login status` was ended by a signal.".into());
            }
        }
        found
    }

    async fn complete_inner(&self, req: Request) -> Result<Response, AgentError> {
        let bin = self
            .binary()
            .ok_or(AgentError::NotInstalled { provider: ID })?;
        let prompt = match &req.system {
            Some(system) => format!("{system}\n\n---\n\n{}", req.prompt),
            None => req.prompt.clone(),
        };
        if prompt.len() > MAX_PROMPT_BYTES {
            return Err(AgentError::InputTooLarge {
                provider: ID,
                bytes: prompt.len(),
                limit: MAX_PROMPT_BYTES,
            });
        }
        let schema = req.schema.to_string();
        if schema.len() > MAX_SCHEMA_BYTES {
            return Err(AgentError::InputTooLarge {
                provider: ID,
                bytes: schema.len(),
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
        let scratch = self.scratch(req.repo.as_deref())?;
        let schema_file = scratch.input().join("schema.json");
        std::fs::write(&schema_file, &schema).map_err(|e| AgentError::Io {
            provider: ID,
            message: e.to_string(),
        })?;
        let inv = Invocation {
            program: bin,
            args: call_args(&req, &schema_file),
            stdin: prompt.into_bytes(),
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

impl Provider for Codex {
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

/// The child's environment: the allowlisted variables plus `CODEX_HOME`,
/// which names where the developer keeps Codex's own state.
fn child_env() -> Vec<(OsString, OsString)> {
    let mut env = runner::scrub_env(std::env::vars_os());
    if let Some(home) = std::env::var_os("CODEX_HOME") {
        // The child runs in a scratch directory, so a relative path would
        // point somewhere else.
        let home = std::path::absolute(&home).map_or(home, PathBuf::into_os_string);
        env.push(("CODEX_HOME".into(), home));
    }
    env
}

/// The arguments of a call; the prompt comes on stdin (`-`).
pub fn call_args(req: &Request, schema_file: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "exec",
        "--json",
        "--ephemeral",
        "--skip-git-repo-check",
        "--sandbox=read-only",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let mut schema = OsString::from("--output-schema=");
    schema.push(schema_file.as_os_str());
    args.push(schema);
    if let Some(model) = &req.model {
        args.push(format!("--model={model}").into());
    }
    if let Some(effort) = req.effort {
        args.push("-c".into());
        args.push(format!("model_reasoning_effort=\"{}\"", reasoning(effort)).into());
    }
    args.push("-".into());
    args
}

/// Codex's reasoning levels stop at `xhigh`.
fn reasoning(effort: Effort) -> &'static str {
    match effort {
        Effort::Max => "xhigh",
        other => other.as_str(),
    }
}

/// A model name: letters, digits and `.-_:/@`, not starting with `-`.
fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_:/@".contains(c))
}

/// `codex-cli 0.1.2` or `0.1.2` gives `0.1.2`.
fn version_of(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_owned)
}

/// Whether `codex login status` said the developer is signed out, and did
/// not fail for another reason (an older CLI without the subcommand).
fn signed_out_text(out: &Output) -> bool {
    let text = format!("{} {}", out.stdout, out.stderr).to_ascii_lowercase();
    text.contains("not logged in") || text.contains("logged out")
}

/// How the developer signed in, from the words of `codex login status`.
fn auth_method(out: &Output) -> Option<String> {
    let text = format!("{} {}", out.stdout, out.stderr).to_ascii_lowercase();
    if text.contains("chatgpt") {
        Some("chatgpt".into())
    } else if text.contains("api key") {
        Some("api_key".into())
    } else {
        None
    }
}

/// What a JSONL event stream says.
#[derive(Debug, Default, PartialEq)]
struct Events {
    answer: Option<String>,
    /// Text of `turn.failed`: the turn did not finish.
    failure: Option<String>,
    /// Text of the last `error` event; Codex also sends non-fatal ones
    /// (reconnect notices), so on its own it does not fail a call.
    error: Option<String>,
    completed: bool,
}

fn read_events(stdout: &str) -> Events {
    let mut events = Events::default();
    for line in stdout.lines() {
        let Ok(event) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("item.completed") => {
                let item = &event["item"];
                if item.get("type").and_then(Value::as_str) == Some("agent_message")
                    && let Some(text) = item.get("text").and_then(Value::as_str)
                {
                    events.answer = Some(text.to_owned());
                }
            }
            Some("turn.completed") => events.completed = true,
            Some("turn.failed") => {
                let message = event["error"]["message"].as_str().unwrap_or("turn failed");
                events.failure = Some(message.to_owned());
            }
            Some("error") => {
                let message = event["message"].as_str().unwrap_or("error");
                events.error = Some(message.to_owned());
            }
            _ => {}
        }
    }
    events
}

/// Reads the event stream of a call into a [`Response`] or an error.
fn parse_call(out: &Output, model: Option<&str>) -> Result<Response, AgentError> {
    let events = read_events(&out.stdout);
    if let Some(message) = events.failure.as_deref() {
        return Err(failure(message));
    }
    if !out.success() {
        // No `turn.failed`: a crash or kill. Classify on the last `error`
        // event and stderr together, since either may hold the real cause.
        let text = match events.error {
            Some(error) if !out.stderr.trim().is_empty() => {
                format!("{error}\n{}", out.stderr.trim())
            }
            Some(error) => error,
            None => cli_text(out),
        };
        return Err(failure(&text));
    }
    let Some(answer) = events.answer.filter(|_| events.completed) else {
        if let Some(error) = &events.error {
            return Err(failure(error));
        }
        return Err(AgentError::BadOutput {
            provider: ID,
            message: format!("no answer in the event stream: {}", clip(out.stdout.trim())),
        });
    };
    let output =
        serde_json::from_str::<Value>(answer.trim()).map_err(|e| AgentError::BadOutput {
            provider: ID,
            message: format!("the answer is not JSON ({e}): {}", clip(answer.trim())),
        })?;
    Ok(Response {
        provider: ID,
        output,
        text: String::new(),
        model: model.map(str::to_owned),
        cost_usd: None,
    })
}

/// Maps the CLI's own text to the shared taxonomy: limits before sign-in,
/// narrow phrases only.
fn failure(message: &str) -> AgentError {
    let lower = message.to_ascii_lowercase();
    let any = |phrases: &[&str]| phrases.iter().any(|p| lower.contains(p));
    let message = clip(message.trim());
    if any(&[
        "usage limit",
        "quota exceeded",
        "exceeded your current quota",
    ]) {
        AgentError::LimitReached {
            provider: ID,
            message,
        }
    } else if any(&[
        "not logged in",
        "401 unauthorized",
        "authentication required",
        "token has expired",
        "log in again",
    ]) {
        AgentError::NotSignedIn {
            provider: ID,
            message,
        }
    } else {
        AgentError::Failed {
            provider: ID,
            message,
        }
    }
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

    const SUCCESS: &str = include_str!("../../fixtures/codex/call-success.jsonl");
    const LIMIT: &str = include_str!("../../fixtures/codex/call-limit-reached.jsonl");
    const NOT_SIGNED_IN: &str = include_str!("../../fixtures/codex/call-not-signed-in.jsonl");
    const SCHEMA_FAILURE: &str = include_str!("../../fixtures/codex/call-schema-failure.jsonl");
    const MALFORMED: &str = include_str!("../../fixtures/codex/call-malformed.txt");

    fn out(code: i32, stdout: &str, stderr: &str) -> Output {
        Output {
            code: Some(code),
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    fn req() -> Request {
        Request::new("hi", serde_json::json!({"type": "object"}))
    }

    fn strs(args: &[OsString]) -> Vec<&str> {
        args.iter().map(|a| a.to_str().unwrap()).collect()
    }

    #[test]
    fn args_are_the_documented_call() {
        let args = call_args(&req(), Path::new("/s/schema.json"));
        assert_eq!(
            strs(&args),
            [
                "exec",
                "--json",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox=read-only",
                "--output-schema=/s/schema.json",
                "-"
            ]
        );
        let full = req().model("gpt-5.5").effort(Effort::Max);
        let args = call_args(&full, Path::new("/s/schema.json"));
        let args = strs(&args);
        assert!(args.contains(&"--model=gpt-5.5"));
        assert!(
            args.windows(2)
                .any(|w| w == ["-c", "model_reasoning_effort=\"xhigh\""])
        );
        assert!(!args.iter().any(|a| a.contains("ignore-user-config")));
        assert_eq!(args.last(), Some(&"-"));
    }

    #[test]
    fn model_names_cannot_smuggle_flags() {
        assert!(valid_model("gpt-5.5"));
        assert!(!valid_model("--full-auto"));
        assert!(!valid_model("a b"));
        assert!(!valid_model(""));
    }

    #[test]
    fn success_stream() {
        let r = parse_call(&out(0, SUCCESS, ""), Some("gpt-5.5")).unwrap();
        assert_eq!(r.output, serde_json::json!({"answer": "hi"}));
        assert_eq!(r.model.as_deref(), Some("gpt-5.5"));
        assert_eq!(r.provider, ID);
    }

    #[test]
    fn limit_and_sign_in_failures_are_mapped() {
        match parse_call(&out(1, LIMIT, ""), None) {
            Err(AgentError::LimitReached { message, .. }) => {
                assert!(message.contains("Try again at 3:00 PM"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            parse_call(&out(1, NOT_SIGNED_IN, ""), None),
            Err(AgentError::NotSignedIn { .. })
        ));
    }

    #[test]
    fn other_failures_keep_the_cli_text() {
        match parse_call(&out(1, SCHEMA_FAILURE, ""), None) {
            Err(AgentError::Failed { message, .. }) => assert_eq!(message, "invalid_json_schema"),
            other => panic!("{other:?}"),
        }
        match parse_call(&out(2, "", "error: unexpected argument '--x'\n"), None) {
            Err(AgentError::Failed { message, .. }) => {
                assert_eq!(message, "error: unexpected argument '--x'");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_non_fatal_error_event_does_not_fail_a_finished_call() {
        let with_notice = format!(
            "{}\n{SUCCESS}",
            r#"{"type":"error","message":"Reconnecting... 1/5"}"#
        );
        assert!(parse_call(&out(0, &with_notice, ""), None).is_ok());
        let notice_then_limit = format!(
            "{}\n{LIMIT}",
            r#"{"type":"error","message":"Reconnecting... 1/5"}"#
        );
        assert!(matches!(
            parse_call(&out(1, &notice_then_limit, ""), None),
            Err(AgentError::LimitReached { .. })
        ));
    }

    #[test]
    fn a_crash_after_a_notice_keeps_the_stderr_cause() {
        let stream = r#"{"type":"error","message":"Reconnecting... 1/5"}"#;
        let stderr = "401 Unauthorized: not logged in";
        assert!(matches!(
            parse_call(&out(1, stream, stderr), None),
            Err(AgentError::NotSignedIn { .. })
        ));
    }

    #[test]
    fn an_error_without_an_answer_is_classified_even_on_exit_0() {
        let stream = r#"{"type":"error","message":"You've hit your usage limit."}"#;
        assert!(matches!(
            parse_call(&out(0, stream, ""), None),
            Err(AgentError::LimitReached { .. })
        ));
    }

    #[test]
    fn bad_output() {
        let no_answer = r#"{"type":"turn.started"}
{"type":"turn.completed"}"#;
        for stdout in [MALFORMED, no_answer, ""] {
            assert!(matches!(
                parse_call(&out(0, stdout, ""), None),
                Err(AgentError::BadOutput { .. })
            ));
        }
        let prose = SUCCESS.replace(r#"{\"answer\":\"hi\"}"#, "Sure, here you go");
        assert!(matches!(
            parse_call(&out(0, &prose, ""), None),
            Err(AgentError::BadOutput { .. })
        ));
    }

    #[test]
    fn login_text_never_leaks_into_the_method() {
        let masked = out(0, "", "Logged in using an API key - sk-proj-***abc12\n");
        assert_eq!(auth_method(&masked).as_deref(), Some("api_key"));
        let plan = out(0, "Logged in using ChatGPT\n", "");
        assert_eq!(auth_method(&plan).as_deref(), Some("chatgpt"));
        assert_eq!(auth_method(&out(0, "ok", "")), None);
    }

    #[test]
    fn versions() {
        assert_eq!(version_of("codex-cli 0.1.2\n").as_deref(), Some("0.1.2"));
        assert_eq!(version_of("0.9.0").as_deref(), Some("0.9.0"));
        assert_eq!(version_of("codex-cli dev"), None);
    }

    #[test]
    fn long_text_is_clipped() {
        let long = "é".repeat(MAX_MESSAGE_CHARS + 10);
        assert_eq!(clip(&long).chars().count(), MAX_MESSAGE_CHARS + 1);
    }
}

/// The adapter against a fake `codex` shell script: no agent, no account, no
/// network.
#[cfg(all(test, unix))]
mod script_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;

    const SUCCESS: &str = include_str!("../../fixtures/codex/call-success.jsonl");
    const LIMIT: &str = include_str!("../../fixtures/codex/call-limit-reached.jsonl");
    const NOT_SIGNED_IN: &str = include_str!("../../fixtures/codex/call-not-signed-in.jsonl");

    struct Fake {
        dir: TempDir,
        scratch: TempDir,
    }

    impl Fake {
        /// `login`: the body run for `codex login status`; `exec`: stdout of
        /// `codex exec` (via a heredoc). Calls are recorded in `calls.txt`.
        fn new(login: &str, exec: &str, exec_code: i32) -> Fake {
            let dir = tempfile::tempdir().unwrap();
            let script = format!(
                r#"#!/bin/sh
case "$1" in
  --version) echo "codex-cli 0.99.0" ;;
  login) {login} ;;
  exec)
    {{ echo "ARGS: $*"; echo "PWD: $(pwd)"; echo "ENV: $(env | cut -d= -f1 | sort | tr '\n' ' ')"; echo "STDIN: $(cat)"; }} >> "$(dirname "$0")/calls.txt"
    cat <<'EOF'
{exec}
EOF
    exit {exec_code} ;;
  *) echo "unexpected $*" >&2; exit 2 ;;
esac
"#
            );
            let bin = dir.path().join("codex");
            std::fs::write(&bin, script).unwrap();
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
            Fake {
                dir,
                scratch: tempfile::tempdir().unwrap(),
            }
        }

        fn provider(&self) -> Codex {
            Codex::with_binary(self.dir.path().join("codex")).scratch_root(self.scratch.path())
        }

        fn calls(&self) -> String {
            std::fs::read_to_string(self.dir.path().join("calls.txt")).unwrap_or_default()
        }
    }

    fn request() -> Request {
        Request::new("Explain main.", serde_json::json!({"type": "object"}))
            .timeout(Duration::from_secs(30))
    }

    #[tokio::test]
    async fn not_installed() {
        let p = Codex::with_binary("/nonexistent/codex");
        let d = p.detect().await;
        assert_eq!(d.status, Status::NotInstalled);
        assert!(d.detail.unwrap().contains("codex"));
        assert!(matches!(
            p.complete(request()).await,
            Err(AgentError::NotInstalled { provider: "codex" })
        ));
    }

    #[tokio::test]
    async fn signed_in_and_not_signed_in() {
        let fake = Fake::new("echo 'Logged in using ChatGPT'", "", 0);
        let d = fake.provider().detect().await;
        assert_eq!(d.status, Status::Ready);
        assert_eq!(d.version.as_deref(), Some("0.99.0"));
        assert_eq!(d.auth_method.as_deref(), Some("chatgpt"));

        let fake = Fake::new("echo 'Not logged in' >&2; exit 1", "", 0);
        let d = fake.provider().detect().await;
        assert_eq!(d.status, Status::NotSignedIn);
        assert!(d.detail.unwrap().contains("codex login"));

        let fake = Fake::new("echo 'unrecognized subcommand' >&2; exit 2", "", 0);
        let d = fake.provider().detect().await;
        assert_eq!(d.status, Status::Error);
        let detail = d.detail.unwrap();
        assert!(detail.contains("code 2") && !detail.contains("unrecognized"));
    }

    #[tokio::test]
    async fn complete_runs_the_documented_call_with_a_clean_env() {
        let fake = Fake::new("exit 0", SUCCESS, 0);
        let req = request().system("be brief").model("gpt-5.5");
        let r = fake.provider().complete(req).await.unwrap();
        assert_eq!(r.output, serde_json::json!({"answer": "hi"}));
        let calls = fake.calls();
        assert!(calls.contains("ARGS: exec --json --ephemeral --skip-git-repo-check"));
        assert!(calls.contains("--model=gpt-5.5 -"));
        assert!(calls.contains("STDIN: be brief"));
        assert!(calls.contains("Explain main."));
        let env_line = calls.lines().find(|l| l.starts_with("ENV:")).unwrap();
        assert!(
            !env_line.contains("KEY"),
            "no key-like variable: {env_line}"
        );
    }

    #[tokio::test]
    async fn complete_maps_a_failed_turn() {
        let fake = Fake::new("exit 0", LIMIT, 1);
        assert!(matches!(
            fake.provider().complete(request()).await,
            Err(AgentError::LimitReached { .. })
        ));
        let fake = Fake::new("exit 0", NOT_SIGNED_IN, 1);
        assert!(matches!(
            fake.provider().complete(request()).await,
            Err(AgentError::NotSignedIn { .. })
        ));
    }

    #[tokio::test]
    async fn a_hung_call_times_out() {
        let fake = Fake::new("exit 0", "", 0);
        let script = std::fs::read_to_string(fake.dir.path().join("codex")).unwrap();
        let script = script.replace("cat <<'EOF'", "exec sleep 30\n    cat <<'EOF'");
        std::fs::write(fake.dir.path().join("codex"), script).unwrap();
        let req = request().timeout(Duration::from_millis(500));
        assert!(matches!(
            fake.provider().complete(req).await,
            Err(AgentError::Timeout { .. })
        ));
    }
}
