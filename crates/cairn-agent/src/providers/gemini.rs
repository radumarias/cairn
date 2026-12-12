//! Google's agent CLI, provider id `gemini`.
//!
//! Google replaced Gemini CLI with the Antigravity CLI (`agy`): the
//! [Gemini CLI docs](https://geminicli.com/docs/cli/headless/) say it was
//! replaced on 2026-06-18 for the unpaid tier and Google One users. So this
//! adapter targets `agy`, which is what a developer with a personal Google
//! login installs today. The old `gemini` binary is not detected. The id stays
//! `gemini` because other code lists it.
//!
//! Checked on 2026-12-12 against the Antigravity docs:
//! [CLI](https://antigravity.google/docs/cli),
//! [headless mode](https://antigravity.google/docs/cli/headless),
//! [install and sign in](https://antigravity.google/docs/install?tab=cli).
//! No `agy` binary was available, so nothing here was run against a real one.
//!
//! - Installed: `CAIRN_AGY_BIN`, otherwise `agy` on `PATH`; `agy --version`.
//! - Signed in: `agy` has no documented status command. Headless mode uses the
//!   login cached by an interactive `agy` session and, without it, fails with
//!   `authentication required`. So detection reports `Ready` for an installed
//!   `agy` (with a detail saying so) and [`AgentError::NotSignedIn`] comes from
//!   the first call.
//! - Call: `agy -p <prompt> --output-format json --json-schema <schema>
//!   [--model <m>] [--effort <e>]`. `-p` takes the prompt as its value; stdin
//!   is not documented for it, so the prompt is an argument and is capped at
//!   [`MAX_PROMPT_ARG_BYTES`]. There is no documented system-prompt flag, so a
//!   system prompt is put in front of the prompt. The reply is one JSON
//!   envelope with `status`, `response`, `error` and, with `--json-schema`,
//!   `structured_output`.
//! - Tools: headless mode has no approval prompt, and an action that needs one
//!   is soft-denied, so with no allow rules in the developer's settings the
//!   model cannot run anything; `--sandbox` adds the CLI's terminal sandbox.
//!   There is no documented way to turn tools off, so allow rules the
//!   developer set in `agy` apply to Cairn's calls too. Cairn never writes
//!   those settings.
//! - Never the API-key mode: it needs a setting plus a key in the environment,
//!   and the runner scrubs the environment, so the CLI's own login is used.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::runner::{self, Invocation, Output, RunError, Scratch};
use crate::{AgentError, BoxFuture, Detection, Provider, Request, Response, Status};

/// Provider id.
pub const ID: &str = "gemini";
/// Provider name: the product a developer installs.
pub const NAME: &str = "Antigravity CLI";
/// Environment variable that overrides where the `agy` binary is.
pub const BIN_ENV: &str = "CAIRN_AGY_BIN";
/// Time allowed for `agy --version`.
pub const DETECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Largest prompt (system prompt included), in bytes. It travels as one
/// command-line argument, and Linux caps one argument at 128 KiB.
#[cfg(not(windows))]
pub const MAX_PROMPT_ARG_BYTES: usize = 100 * 1024;
/// Largest prompt, in bytes. Windows caps a whole command line near 32 KiB.
#[cfg(windows)]
pub const MAX_PROMPT_ARG_BYTES: usize = 16 * 1024;
/// Largest JSON schema, in bytes, for the same reason.
#[cfg(not(windows))]
pub const MAX_SCHEMA_BYTES: usize = 16 * 1024;
/// Largest JSON schema, in bytes; with the prompt cap it stays under 32 KiB.
#[cfg(windows)]
pub const MAX_SCHEMA_BYTES: usize = 8 * 1024;
/// Longest CLI text kept in an error.
const MAX_MESSAGE_CHARS: usize = 2000;

/// The Antigravity CLI provider, found through `CAIRN_AGY_BIN` or `PATH`.
pub fn provider() -> Box<dyn Provider> {
    Box::new(Gemini::new())
}

/// The provider. Calls to one `agy` binary run one at a time across the
/// process ([`runner::call_lock`]).
#[derive(Debug, Default, Clone)]
pub struct Gemini {
    bin: Option<PathBuf>,
    scratch_root: Option<PathBuf>,
}

impl Gemini {
    /// Finds `agy` at each call, through `CAIRN_AGY_BIN` or `PATH`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses the binary at `bin`.
    pub fn with_binary(bin: impl Into<PathBuf>) -> Self {
        Gemini {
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
            Some(bin) => runner::locate("agy", Some(bin.as_os_str()), None),
            None => runner::locate(
                "agy",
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

    async fn detect_inner(&self) -> Detection {
        let Some(bin) = self.binary() else {
            return Detection::new(ID, NAME, Status::NotInstalled).with_detail(
                "Install the Antigravity CLI (`agy`) and sign in, or set CAIRN_AGY_BIN to its path.",
            );
        };
        let mut found = Detection::new(ID, NAME, Status::Error);
        found.binary = Some(bin.clone());
        let scratch = match self.scratch(None) {
            Ok(s) => s,
            Err(e) => return found.with_detail(e.to_string()),
        };
        let inv = Invocation {
            program: bin,
            args: vec!["--version".into()],
            stdin: Vec::new(),
            cwd: scratch.work().to_path_buf(),
            env: child_env(std::env::vars_os()),
            timeout: DETECT_TIMEOUT,
        };
        match runner::run(inv).await {
            Ok(out) if out.success() => {
                found.version = out
                    .stdout
                    .split_whitespace()
                    .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
                    .map(str::to_owned);
                found.status = Status::Ready;
                found.detail = Some(
                    "`agy` has no sign-in check; if a call says authentication is required, run `agy` once and sign in."
                        .into(),
                );
                found
            }
            Ok(out) => found.with_detail(format!("`agy --version` failed: {}", cli_text(&out))),
            Err(RunError::NotFound) => found.with_detail("the binary disappeared"),
            Err(RunError::TimedOut) => {
                found.with_detail(format!("no answer within {}s", DETECT_TIMEOUT.as_secs()))
            }
            Err(RunError::Io(e)) => found.with_detail(e.to_string()),
        }
    }

    async fn complete_inner(&self, req: Request) -> Result<Response, AgentError> {
        let bin = self
            .binary()
            .ok_or(AgentError::NotInstalled { provider: ID })?;
        let prompt = full_prompt(&req);
        if prompt.len() > MAX_PROMPT_ARG_BYTES {
            return Err(AgentError::InputTooLarge {
                provider: ID,
                bytes: prompt.len(),
                limit: MAX_PROMPT_ARG_BYTES,
            });
        }
        let schema = req.schema.to_string();
        if prompt.contains('\0') || schema.contains('\0') {
            return Err(AgentError::Failed {
                provider: ID,
                message: "the prompt contains a NUL byte, which a command line cannot carry".into(),
            });
        }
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
        let _one_at_a_time =
            tokio::time::timeout(req.timeout, runner::call_lock(&bin).lock_owned())
                .await
                .map_err(|_| timed_out)?;
        let scratch = self.scratch(req.repo.as_deref())?;
        let inv = Invocation {
            program: bin,
            args: call_args(&prompt, &schema, req.model.as_deref(), req.effort),
            stdin: Vec::new(),
            cwd: scratch.work().to_path_buf(),
            env: child_env(std::env::vars_os()),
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

impl Provider for Gemini {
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

/// The child's environment: the allowlisted variables only, so no API key.
fn child_env(vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, OsString)> {
    runner::scrub_env(vars)
}

/// `agy` has no system-prompt flag, so the system text leads the prompt.
fn full_prompt(req: &Request) -> String {
    let prompt = match &req.system {
        Some(system) => format!("{system}\n\n{}", req.prompt),
        None => req.prompt.clone(),
    };
    // The prompt is the value of `-p`; never let it read as a flag.
    if prompt.starts_with('-') {
        format!("\n{prompt}")
    } else {
        prompt
    }
}

/// The arguments of a call.
pub fn call_args(
    prompt: &str,
    schema: &str,
    model: Option<&str>,
    effort: Option<crate::Effort>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "-p".into(),
        prompt.into(),
        "--output-format".into(),
        "json".into(),
        "--json-schema".into(),
        schema.into(),
        // Documented: "run with terminal sandbox restrictions enabled".
        "--sandbox".into(),
    ];
    if let Some(model) = model {
        args.push("--model".into());
        args.push(model.into());
    }
    if let Some(effort) = effort {
        args.push("--effort".into());
        args.push(effort.as_str().into());
    }
    args
}

/// A model slug: letters, digits and `.-_:/@`, not starting with `-`.
fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_:/@".contains(c))
}

/// Reads the JSON envelope of a call into a [`Response`] or an error.
fn parse_call(out: &Output, model: Option<&str>) -> Result<Response, AgentError> {
    let envelope = match serde_json::from_str::<Value>(out.stdout.trim()) {
        Ok(v) if v.get("status").is_some() => v,
        _ if !out.success() => {
            let message = cli_text(out);
            return Err(match classify(&message) {
                Failure::NotSignedIn => AgentError::NotSignedIn {
                    provider: ID,
                    message,
                },
                Failure::Limit => AgentError::LimitReached {
                    provider: ID,
                    message,
                },
                Failure::Other => AgentError::Failed {
                    provider: ID,
                    message,
                },
            });
        }
        _ => {
            return Err(AgentError::BadOutput {
                provider: ID,
                message: format!("not a result envelope: {}", clip(out.stdout.trim())),
            });
        }
    };
    let status = envelope.get("status").and_then(Value::as_str).unwrap_or("");
    if status != "SUCCESS" || !out.success() {
        let error = envelope
            .get("error")
            .and_then(Value::as_str)
            .filter(|t| !t.trim().is_empty());
        let message = match error {
            Some(e) => clip(e.trim()),
            None => format!("status {status}: {}", cli_text(out)),
        };
        return Err(match classify(&message) {
            Failure::NotSignedIn => AgentError::NotSignedIn {
                provider: ID,
                message,
            },
            Failure::Limit => AgentError::LimitReached {
                provider: ID,
                message,
            },
            Failure::Other => AgentError::Failed {
                provider: ID,
                message,
            },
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
    Ok(Response {
        provider: ID,
        output,
        text: envelope
            .get("response")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        // The envelope does not name the model; the requested one, if any.
        model: model.map(str::to_owned),
        cost_usd: None,
    })
}

#[derive(Debug, PartialEq)]
enum Failure {
    NotSignedIn,
    Limit,
    Other,
}

/// `agy` documents no error codes, only the text `authentication required`
/// and exit code 1, so the text is read, with narrow phrases, limits first.
fn classify(text: &str) -> Failure {
    let text = text.to_ascii_lowercase();
    if ["authentication required", "not logged in"]
        .iter()
        .any(|p| text.contains(p))
    {
        Failure::NotSignedIn
    } else if [
        "quota exceeded",
        "rate limit",
        "resource exhausted",
        "usage limit",
    ]
    .iter()
    .any(|p| text.contains(p))
    {
        Failure::Limit
    } else {
        Failure::Other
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

    const SUCCESS: &str = include_str!("../../fixtures/gemini/call-success.json");
    const UNKNOWN_MODEL: &str = include_str!("../../fixtures/gemini/call-unknown-model.json");
    const NOT_SIGNED_IN: &str = include_str!("../../fixtures/gemini/call-not-signed-in.json");
    const LIMIT: &str = include_str!("../../fixtures/gemini/call-limit-reached.json");
    const NO_STRUCTURED: &str =
        include_str!("../../fixtures/gemini/call-no-structured-output.json");
    const MALFORMED: &str = include_str!("../../fixtures/gemini/call-malformed.txt");

    fn out(code: i32, stdout: &str) -> Output {
        Output {
            code: Some(code),
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    #[test]
    fn args_are_the_documented_call() {
        let args = call_args("hi", r#"{"type":"object"}"#, None, None);
        let args: Vec<_> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "-p",
                "hi",
                "--output-format",
                "json",
                "--json-schema",
                r#"{"type":"object"}"#,
                "--sandbox"
            ]
        );
        let args = call_args("hi", "{}", Some("m"), Some(crate::Effort::High));
        let args: Vec<_> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args[7..], ["--model", "m", "--effort", "high"]);
    }

    #[test]
    fn system_prompt_leads_the_prompt() {
        let req = Request::new("q", serde_json::json!({})).system("rules");
        assert_eq!(full_prompt(&req), "rules\n\nq");
    }

    #[test]
    fn the_child_environment_drops_keys() {
        let vars = [
            ("HOME", "/h"),
            ("GEMINI_API_KEY", "sentinel"),
            ("GOOGLE_API_KEY", "sentinel"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let env = child_env(vars.into_iter());
        assert_eq!(env.len(), 1);
        assert_eq!(env[0].0, "HOME");
    }

    #[test]
    fn a_prompt_never_reads_as_a_flag() {
        let req = Request::new("--help", serde_json::json!({}));
        assert_eq!(full_prompt(&req), "\n--help");
    }

    #[test]
    fn classify_checks_sign_in_first() {
        assert_eq!(
            classify("authentication required: check your quota exceeded page"),
            Failure::NotSignedIn
        );
        assert_eq!(classify("Quota exceeded"), Failure::Limit);
        assert_eq!(classify("model not found"), Failure::Other);
    }

    #[test]
    fn model_names_cannot_smuggle_flags() {
        assert!(valid_model("gemini-3-pro"));
        assert!(!valid_model("--dangerously-skip-permissions"));
        assert!(!valid_model("a b"));
        assert!(!valid_model(""));
    }

    #[test]
    fn success_envelope() {
        let r = parse_call(&out(0, SUCCESS), Some("m")).unwrap();
        assert_eq!(r.output, serde_json::json!({"answer": "hi"}));
        assert_eq!(r.text, "Done.");
        assert_eq!(r.model.as_deref(), Some("m"));
        assert_eq!(r.provider, ID);
    }

    #[test]
    fn error_envelopes_map_to_the_taxonomy() {
        assert!(matches!(
            parse_call(&out(1, NOT_SIGNED_IN), None),
            Err(AgentError::NotSignedIn { message, .. }) if message == "authentication required"
        ));
        assert!(matches!(
            parse_call(&out(1, LIMIT), None),
            Err(AgentError::LimitReached { .. })
        ));
        assert!(matches!(
            parse_call(&out(1, UNKNOWN_MODEL), None),
            Err(AgentError::Failed { .. })
        ));
        // An ERROR status is an error even when the exit code is 0.
        assert!(matches!(
            parse_call(&out(0, NOT_SIGNED_IN), None),
            Err(AgentError::NotSignedIn { .. })
        ));
    }

    #[test]
    fn bad_output() {
        assert!(matches!(
            parse_call(&out(0, MALFORMED), None),
            Err(AgentError::BadOutput { .. })
        ));
        assert!(matches!(
            parse_call(&out(0, NO_STRUCTURED), None),
            Err(AgentError::BadOutput { .. })
        ));
    }

    #[test]
    fn plain_stderr_failure_is_classified() {
        let o = Output {
            code: Some(1),
            stdout: String::new(),
            stderr: "Error: authentication required\n".into(),
        };
        assert!(matches!(
            parse_call(&o, None),
            Err(AgentError::NotSignedIn { .. })
        ));
        let o = Output {
            code: Some(1),
            stdout: String::new(),
            stderr: "unknown flag\n".into(),
        };
        assert!(matches!(
            parse_call(&o, None),
            Err(AgentError::Failed { message, .. }) if message == "unknown flag"
        ));
    }

    #[test]
    fn long_text_is_clipped() {
        let long = "é".repeat(MAX_MESSAGE_CHARS + 10);
        assert_eq!(clip(&long).chars().count(), MAX_MESSAGE_CHARS + 1);
    }

    /// A shell script named `agy` that prints a fixture, run through the real
    /// runner. `fake-agent` only replays Claude Code envelopes and is outside
    /// this task's paths, so these tests bring their own.
    #[cfg(unix)]
    mod process {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        fn fake(script: &str) -> (tempfile::TempDir, Gemini) {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("agy");
            std::fs::write(&bin, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
            let scratch = dir.path().join("scratch");
            std::fs::create_dir(&scratch).unwrap();
            let p = Gemini::with_binary(&bin).scratch_root(scratch);
            (dir, p)
        }

        fn request() -> Request {
            Request::new("Explain main.", serde_json::json!({"type": "object"}))
                .timeout(Duration::from_secs(30))
        }

        #[tokio::test]
        async fn detects_version_and_replays_fixture() {
            let (_dir, p) = fake(&format!(
                "[ \"$1\" = --version ] && {{ echo 'agy 1.2.3'; exit 0; }}\ncat <<'EOF'\n{SUCCESS}\nEOF"
            ));
            let d = p.detect().await;
            assert_eq!(d.status, Status::Ready);
            assert_eq!(d.version.as_deref(), Some("1.2.3"));
            let r = p.complete(request()).await.unwrap();
            assert_eq!(r.output, serde_json::json!({"answer": "hi"}));
        }

        #[tokio::test]
        async fn not_signed_in_and_not_installed() {
            let (_dir, p) = fake(&format!("cat <<'EOF'\n{NOT_SIGNED_IN}\nEOF\nexit 1"));
            assert!(matches!(
                p.complete(request()).await,
                Err(AgentError::NotSignedIn { .. })
            ));
            let missing = Gemini::with_binary("/nonexistent/agy");
            assert_eq!(missing.detect().await.status, Status::NotInstalled);
            assert!(matches!(
                missing.complete(request()).await,
                Err(AgentError::NotInstalled { .. })
            ));
        }

        #[tokio::test]
        async fn hang_times_out_and_oversized_prompt_is_refused() {
            let (_dir, p) = fake("exec sleep 60");
            let r = request().timeout(Duration::from_millis(300));
            assert!(matches!(
                p.complete(r).await,
                Err(AgentError::Timeout { .. })
            ));
            let nul = Request::new("a\0b", serde_json::json!({}));
            assert!(matches!(
                p.complete(nul).await,
                Err(AgentError::Failed { .. })
            ));
            let big = Request::new("x".repeat(MAX_PROMPT_ARG_BYTES + 1), serde_json::json!({}));
            assert!(matches!(
                p.complete(big).await,
                Err(AgentError::InputTooLarge { .. })
            ));
        }

        #[tokio::test]
        async fn the_child_gets_no_api_key_and_the_documented_flags() {
            let (dir, p) = fake(&format!(
                "[ \"$1\" = --version ] && {{ echo 'agy 1'; exit 0; }}\n\
                 echo \"$@\" > \"$(dirname \"$0\")/args\"\nenv > \"$(dirname \"$0\")/env\"\n\
                 cat <<'EOF'\n{SUCCESS}\nEOF"
            ));
            p.complete(request().model("m")).await.unwrap();
            let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
            assert!(args.starts_with("-p Explain main. --output-format json --json-schema"));
            assert!(args.contains("--model m"));
            let env = std::fs::read_to_string(dir.path().join("env")).unwrap();
            assert!(!env.lines().any(|l| l.contains("KEY=")));
        }
    }
}
