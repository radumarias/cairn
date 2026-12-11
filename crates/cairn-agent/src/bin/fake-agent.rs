//! `fake-agent`: stands in for `claude` in tests, so they need no agent, no
//! account and no network.
//!
//! It replays the envelopes in `fixtures/claude-code/`. Because Cairn scrubs
//! the child's environment, the scenario is not read from a variable but from
//! `fake-agent.json` in the directory of the executable; tests copy this
//! binary into a temporary directory as `claude` and write that file beside
//! it:
//!
//! ```json
//! { "auth": "signed-in", "call": "success", "record": "/tmp/x/calls.jsonl", "delay_ms": 0 }
//! ```
//!
//! - `auth`: `signed-in` (default) or `signed-out`, for `claude auth status`.
//! - `call`: `success` (default), `not-signed-in`, `schema-failure`, `limit`,
//!   `malformed`, `hang` (starts a grandchild, then sleeps) or
//!   `leave-behind` (answers, leaving a grandchild that holds stdout open),
//!   or `cite` (answers a narration, Ask or domain-view prompt from what it shows:
//!   see [`cite`]).
//! - `record`: a file to which each `-p` call appends one JSON line with its
//!   arguments, working directory, number of entries in it, environment
//!   variable names, stdin, system prompt, start and end times, and the
//!   grandchild's pid.
//! - `delay_ms`: sleep this long during a `-p` call, between its start and
//!   end times.
//!
//! A call with `--bare` fails with exit code 2.

use std::io::{Read, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

const SIGNED_IN: &str = include_str!("../../fixtures/claude-code/auth-status-signed-in.json");
const SIGNED_OUT: &str = include_str!("../../fixtures/claude-code/auth-status-signed-out.json");
const SUCCESS: &str = include_str!("../../fixtures/claude-code/call-success.json");
const NOT_SIGNED_IN: &str = include_str!("../../fixtures/claude-code/call-not-signed-in.json");
const SCHEMA_FAILURE: &str = include_str!("../../fixtures/claude-code/call-schema-failure.json");
const LIMIT: &str = include_str!("../../fixtures/claude-code/call-limit-reached.json");
const MALFORMED: &str = include_str!("../../fixtures/claude-code/call-malformed.txt");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("__sleep") {
        std::thread::sleep(Duration::from_secs(120));
        return;
    }
    let config = config();
    let get = |key: &str, default: &str| {
        config
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or(default)
            .to_owned()
    };
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--version"] => println!("2.1.340 (Claude Code)"),
        ["auth", "status", ..] => {
            if get("auth", "signed-in") == "signed-in" {
                print!("{SIGNED_IN}");
            } else {
                print!("{SIGNED_OUT}");
                std::process::exit(1);
            }
        }
        [first, ..] if *first == "-p" || *first == "--print" => {
            call(&args, &get("call", "success"), &config)
        }
        _ => {
            eprintln!("fake-agent: unexpected arguments {args:?}");
            std::process::exit(2);
        }
    }
}

fn config() -> Value {
    std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::read_to_string(exe.with_file_name("fake-agent.json")).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

fn call(args: &[String], scenario: &str, config: &Value) {
    let record = config.get("record");
    if args
        .iter()
        .any(|a| a == "--bare" || a.starts_with("--bare="))
    {
        eprintln!("fake-agent: --bare ignores the subscription login");
        std::process::exit(2);
    }
    let start = now_ms();
    let mut stdin = String::new();
    let _ = std::io::stdin().read_to_string(&mut stdin);
    let cwd = std::env::current_dir().ok();
    let mut line = json!({
        "args": args,
        "cwd": cwd.as_ref().map(|c| c.display().to_string()),
        "cwd_entries": cwd.as_ref().and_then(|c| std::fs::read_dir(c).ok()).map(|d| d.count()),
        "env": std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "stdin": stdin,
        "start_ms": start,
        "system_prompt": args
            .iter()
            .find_map(|a| a.strip_prefix("--system-prompt-file="))
            .and_then(|f| std::fs::read_to_string(f).ok()),
    });
    let write_record = |line: &Value| {
        if let Some(path) = record.and_then(Value::as_str)
            && let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
        {
            // One write per line, so a reader never sees half a record.
            let _ = f.write_all(format!("{line}\n").as_bytes());
        }
    };
    if let Some(ms) = config.get("delay_ms").and_then(Value::as_u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    let cited;
    let (out, code) = match scenario {
        "hang" => {
            let grandchild = std::env::current_exe()
                .ok()
                .and_then(|exe| std::process::Command::new(exe).arg("__sleep").spawn().ok());
            line["grandchild"] = json!(grandchild.as_ref().map(|c| c.id()));
            write_record(&line);
            std::thread::sleep(Duration::from_secs(120));
            ("", 0)
        }
        "leave-behind" => {
            // A background process that keeps our stdout open after we exit.
            let grandchild = std::env::current_exe()
                .ok()
                .and_then(|exe| std::process::Command::new(exe).arg("__sleep").spawn().ok());
            line["grandchild"] = json!(grandchild.as_ref().map(|c| c.id()));
            (SUCCESS, 0)
        }
        "not-signed-in" => (NOT_SIGNED_IN, 1),
        "schema-failure" => (SCHEMA_FAILURE, 1),
        "limit" => (LIMIT, 1),
        "malformed" => (MALFORMED, 0),
        "cite" => {
            cited = cite(args, &stdin);
            (cited.as_str(), 0)
        }
        _ => (SUCCESS, 0),
    };
    line["end_ms"] = json!(now_ms());
    write_record(&line);
    print!("{out}");
    let _ = std::io::stdout().flush();
    std::process::exit(code);
}

/// The sentence the `cite` scenario adds with a citation outside the source it
/// was shown. Cairn's citation validator must drop it; the end-to-end gate
/// checks that it never reaches the screen.
const UNSHOWN: &str = "fake-agent: this sentence cites a line it was never shown.";

/// The `cite` scenario: an answer to a narration or Ask prompt (a schema with
/// `sentences`) made from the `BEGIN SOURCE <file> lines <a>-<b>` blocks of the
/// prompt, as a model that follows the rules would write it: one sentence for
/// each of the first three blocks, citing its first line, then [`UNSHOWN`],
/// citing a line of the first block's file past every block of that file. An Ask prompt (a schema with `verdict`)
/// with no source gets `cannot_tell`. Any other schema gets the plain success
/// envelope.
fn cite(args: &[String], prompt: &str) -> String {
    let schema: Value = args
        .iter()
        .find_map(|a| a.strip_prefix("--json-schema="))
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let props = &schema["properties"];
    if props.get("domains").is_some() && props.get("flows").is_some() {
        return domain_answer(prompt);
    }
    if props.get("sentences").is_none() {
        return SUCCESS.to_owned();
    }
    let blocks = shown(prompt);
    let mut sentences: Vec<Value> = blocks
        .iter()
        .take(3)
        .map(|(file, start, end)| {
            json!({
                "text": format!("fake-agent: lines {start} to {end} of {file} hold the code this is about."),
                "citations": [{"file": file, "line": start}],
            })
        })
        .collect();
    if let Some((file, _, _)) = blocks.first() {
        // Past every block of that file, so the line was surely not shown.
        let last = blocks
            .iter()
            .filter(|b| &b.0 == file)
            .map(|b| b.2)
            .max()
            .unwrap_or(0);
        sentences
            .push(json!({"text": UNSHOWN, "citations": [{"file": file, "line": last + 1000}]}));
    }
    let mut output = json!({ "sentences": sentences });
    if props.get("verdict").is_some() {
        output["verdict"] = json!(if blocks.is_empty() {
            "cannot_tell"
        } else {
            "answered"
        });
    }
    let mut envelope: Value = serde_json::from_str(SUCCESS).unwrap_or_else(|_| json!({}));
    envelope["structured_output"] = output;
    envelope.to_string()
}

/// The step the `cite` scenario adds with a node id the prompt's NODES block
/// does not list. Cairn's validator must drop the step; the end-to-end gate
/// checks that it never reaches the screen.
const UNLISTED_STEP: &str = "fake-agent: this step cites a node it was never shown.";
/// The node id [`UNLISTED_STEP`] cites.
const UNLISTED_NODE: &str = "fake-agent-unlisted-node";

/// The `cite` scenario's answer to a domain-view prompt (a schema with
/// `domains` and `flows`): one domain whose entities are the first three ids of
/// the NODES block (and the unlisted one, which the validator drops), and one
/// flow with a step for each of those three, citing it, then
/// [`UNLISTED_STEP`]. A prompt with no node gets no domain.
fn domain_answer(prompt: &str) -> String {
    let ids = listed_nodes(prompt);
    let first: Vec<&String> = ids.iter().take(3).collect();
    let mut output = json!({ "domains": [], "flows": [] });
    if !first.is_empty() {
        let mut entities: Vec<&str> = first.iter().map(|s| s.as_str()).collect();
        entities.push(UNLISTED_NODE);
        let mut steps: Vec<Value> = first
            .iter()
            .enumerate()
            .map(|(i, id)| {
                json!({
                    "text": format!("fake-agent: step {} of the flow happens in {id}.", i + 1),
                    "domain": "fake-domain",
                    "cites": [id],
                })
            })
            .collect();
        steps.push(
            json!({"text": UNLISTED_STEP, "domain": "fake-domain", "cites": [UNLISTED_NODE]}),
        );
        output = json!({
            "domains": [{
                "key": "fake-domain",
                "name": "Fake domain",
                "summary": "fake-agent: the code it was shown.",
                "entities": entities,
            }],
            "flows": [{"name": "Fake flow", "steps": steps}],
        });
    }
    let mut envelope: Value = serde_json::from_str(SUCCESS).unwrap_or_else(|_| json!({}));
    envelope["structured_output"] = output;
    envelope.to_string()
}

/// The node ids of the prompt's NODES block, in order: each line is
/// `- <id> | <kind> | <name> | <file> | <summary>`.
fn listed_nodes(prompt: &str) -> Vec<String> {
    prompt
        .lines()
        .skip_while(|l| *l != "BEGIN NODES")
        .skip(1)
        .take_while(|l| *l != "END NODES")
        .filter_map(|l| Some(l.strip_prefix("- ")?.split(" | ").next()?.trim().to_owned()))
        .filter(|id| !id.is_empty())
        .collect()
}

/// `(file, first line, last line)` of each source block of a prompt.
fn shown(prompt: &str) -> Vec<(String, u64, u64)> {
    prompt
        .lines()
        .filter_map(|l| {
            let (file, span) = l.strip_prefix("BEGIN SOURCE ")?.rsplit_once(" lines ")?;
            let (a, b) = span.split_once('-')?;
            Some((file.to_owned(), a.parse().ok()?, b.parse().ok()?))
        })
        .collect()
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
