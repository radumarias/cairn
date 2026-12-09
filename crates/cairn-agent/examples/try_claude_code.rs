//! Manual check against a real, signed-in Claude Code. Run it through
//! `scripts/try-claude-code.sh`. It spends a few requests of the developer's
//! plan and prints nothing secret: detections, envelopes and a summary.

use std::ffi::OsString;
use std::time::Duration;

use cairn_agent::providers::claude_code::{BIN_ENV, CHILD_ENV, call_args};
use cairn_agent::runner::{self, Invocation, Scratch};
use cairn_agent::{ClaudeCode, Provider, Request};
use serde_json::{Value, json};

#[tokio::main]
async fn main() {
    // Agents run in their own process group, so Ctrl-C reaches only us:
    // end them before exiting.
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            runner::kill_running();
            std::process::exit(130);
        }
    });
    println!("== detect_all");
    for d in cairn_agent::detect_all().await {
        println!("{}", serde_json::to_string(&d).unwrap_or_default());
    }

    let schema = json!({
        "type": "object",
        "properties": {"answer": {"type": "string"}},
        "required": ["answer"]
    });
    let ask = || {
        Request::new("Reply with the word hi.", schema.clone())
            .system("You answer with the requested JSON value only.")
            .timeout(Duration::from_secs(180))
    };

    println!("\n== one call through the Claude Code adapter");
    match ClaudeCode::new().complete(ask()).await {
        Ok(r) => println!("ok: {}", serde_json::to_string(&r).unwrap_or_default()),
        Err(e) => println!("error: {e}"),
    }

    let Some(bin) = runner::locate(
        "claude",
        std::env::var_os(BIN_ENV).as_deref(),
        std::env::var_os("PATH").as_deref(),
    ) else {
        println!("claude not found; stopping");
        return;
    };

    println!("\n== smallest --max-turns that returns structured_output");
    let mut success = None;
    for turns in 1..=3 {
        let out = raw(&bin, &ask(), turns).await;
        let v: Value = serde_json::from_str(out.trim()).unwrap_or(Value::Null);
        let has = v.get("structured_output").is_some_and(|s| !s.is_null());
        println!(
            "--max-turns={turns}: subtype={} is_error={} num_turns={} structured_output={}",
            v["subtype"], v["is_error"], v["num_turns"], has
        );
        if has && success.is_none() {
            success = Some(out);
        }
    }

    println!("\n== success envelope (for fixtures/claude-code/call-success.json)");
    println!(
        "{}",
        success.unwrap_or_else(|| "none of the runs succeeded".into())
    );

    println!("\n== schema-failure envelope (for fixtures/claude-code/call-schema-failure.json)");
    let impossible = json!({
        "type": "object",
        "properties": {"n": {"type": "integer", "minimum": 5, "maximum": 4}},
        "required": ["n"]
    });
    let req = Request::new("Give n.", impossible).timeout(Duration::from_secs(300));
    println!("{}", raw(&bin, &req, 6).await);
}

/// Runs `claude` exactly as the adapter does, with `--max-turns` replaced,
/// and returns its stdout.
async fn raw(bin: &std::path::Path, req: &Request, turns: u32) -> String {
    let scratch = match Scratch::create(&runner::default_scratch_root(), None) {
        Ok(s) => s,
        Err(e) => return format!("scratch: {e}"),
    };
    let system = scratch.input().join("system-prompt.md");
    let system = match &req.system {
        Some(text) if std::fs::write(&system, text).is_ok() => Some(system),
        _ => None,
    };
    let args: Vec<OsString> = call_args(req, system.as_deref())
        .into_iter()
        .map(|a| {
            if a.to_string_lossy().starts_with("--max-turns=") {
                format!("--max-turns={turns}").into()
            } else {
                a
            }
        })
        .collect();
    let mut env = runner::scrub_env(std::env::vars_os());
    env.extend(CHILD_ENV.iter().map(|(k, v)| ((*k).into(), (*v).into())));
    let inv = Invocation {
        program: bin.to_path_buf(),
        args,
        stdin: req.prompt.clone().into_bytes(),
        cwd: scratch.work().to_path_buf(),
        env,
        timeout: req.timeout,
    };
    match runner::run(inv).await {
        Ok(out) if out.stdout.trim().is_empty() => format!("(no stdout) {}", out.stderr.trim()),
        Ok(out) => out.stdout,
        Err(e) => format!("error: {e}"),
    }
}
