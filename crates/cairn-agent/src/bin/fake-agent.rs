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
//!   or `cite` (answers a narration, Ask, domain-view or trail prompt from what
//!   it shows: see [`cite`]).
//! - `limit_after`: with `cite`, the number of calls that are answered before
//!   the usage limit is reached. The calls are counted by the lines of `record`.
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
        "cite" if limit_reached(config) => (LIMIT, 1),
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

/// Whether `limit_after` calls are on record.
fn limit_reached(config: &Value) -> bool {
    let after = config.get("limit_after").and_then(Value::as_u64);
    let record = config.get("record").and_then(Value::as_str);
    let calls = record.and_then(|path| std::fs::read_to_string(path).ok());
    let calls = calls.map_or(0, |text| text.lines().count() as u64);
    after.is_some_and(|after| calls >= after)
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
    if props.get("modules").is_some() && props.get("ideas").is_some() {
        return envelope(trail::survey(prompt));
    }
    if props.get("domains").is_some() && props.get("flows").is_some() {
        return domain_answer(prompt);
    }
    if props.get("boxes").is_some() {
        return envelope(trail::outline(prompt));
    }
    if props.get("stops").is_some() {
        return envelope(trail::lesson(
            &props["stops"]["items"]["properties"],
            prompt,
        ));
    }
    if props.get("steps").is_some() && props.get("ways").is_some() {
        return envelope(trail::flow(prompt));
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
    envelope(output)
}

/// The success envelope with `output` in it.
fn envelope(output: Value) -> String {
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
    envelope(output)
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

/// The `cite` scenario's answers to the prompts of `cairn trail write`, made
/// from their FILES, LINKS and CODE blocks. Each answer names two places that
/// are not in the code, [`GONE`](trail::GONE) and [`NEVER`](trail::NEVER). When
/// it is sent back, the first is put right and the second stays, so Cairn has to
/// leave that out.
mod trail {
    use std::collections::HashSet;

    use serde_json::{Value, json};

    /// A symbol that is no longer named once an answer was sent back.
    pub const GONE: &str = "FakeGone";
    /// A symbol that is named in every answer.
    pub const NEVER: &str = "FakeNever";

    /// The entries of a block.
    fn entries<'a>(prompt: &'a str, block: &str) -> Vec<&'a str> {
        let (begin, end) = (format!("BEGIN {block}"), format!("END {block}"));
        let lines = prompt.lines().skip_while(|l| *l != begin).skip(1);
        let lines = lines.take_while(|l| *l != end);
        lines.filter_map(|l| l.strip_prefix("- ")).collect()
    }

    /// The files of the FILES block with the first name in each.
    fn files(prompt: &str) -> Vec<(&str, &str)> {
        let named = |entry: &'_ str| -> Option<(usize, usize, usize)> {
            let file = entry.find(" | ")?;
            let names = entry.rfind(" | ")? + 3;
            let name = entry[names..].find(" (")?;
            Some((file, names, name))
        };
        let entries = entries(prompt, "FILES").into_iter();
        entries
            .filter_map(|e| {
                let (file, names, name) = named(e)?;
                Some((&e[..file], &e[names..names + name]))
            })
            .collect()
    }

    /// The file, the symbol and the lines of each CODE block about a symbol.
    fn code(prompt: &str) -> Vec<(&str, &str, Vec<&str>)> {
        let mut out = Vec::new();
        let mut lines = prompt.lines();
        while let Some(line) = lines.next() {
            let Some(title) = line.strip_prefix("BEGIN CODE ") else {
                continue;
            };
            let body: Vec<&str> = lines
                .by_ref()
                .take_while(|l| *l != "END CODE")
                .filter_map(|l| l.strip_prefix("| "))
                .collect();
            let mut title = title.split(" | ");
            if let (Some(file), Some(name)) = (title.next(), title.next())
                && !name.contains(' ')
            {
                out.push((file, name, body));
            }
        }
        out
    }

    fn sent_back(prompt: &str) -> bool {
        prompt.lines().any(|l| l == "BEGIN PROBLEMS")
    }

    fn place(file: &str, symbol: &str) -> Value {
        json!({"f": file, "s": symbol, "m": "", "n": ""})
    }

    /// The places of a stop or a box, with the one that is not there at first.
    fn with_gone(prompt: &str, file: &str, symbol: &str) -> Vec<Value> {
        let gone = (!sent_back(prompt)).then(|| place(file, GONE));
        gone.into_iter().chain([place(file, symbol)]).collect()
    }

    fn last(path: &str) -> &str {
        path.rsplit('/').next().unwrap_or(path)
    }

    /// Ids take no dot.
    fn id(path: &str) -> String {
        path.replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    }

    /// The notes about a batch of files, with one flow and one idea.
    pub fn survey(prompt: &str) -> Value {
        let modules = entries(prompt, "MODULES").into_iter();
        let modules = modules.map(|m| {
            let path = m.split(" | ").next().unwrap_or(m);
            json!({"path": path, "title": last(path.trim_end_matches('/')),
                "summary": "fake-agent: it works."})
        });
        let modules: Vec<Value> = modules.collect();
        let files = files(prompt);
        let first = files.first();
        let flows = first.map(|(file, name)| {
            let mut key = with_gone(prompt, file, name);
            key.extend(files.iter().skip(1).take(3).map(|(f, n)| place(f, n)));
            json!({"title": format!("Use {name}"), "ask": "What happens when you use it?",
                "key": key})
        });
        let ideas = first.map(|(file, name)| {
            json!({"title": name, "about": "fake-agent: what it is.", "key": [place(file, name)]})
        });
        json!({
            "modules": modules,
            "flows": flows.into_iter().collect::<Vec<_>>(),
            "ideas": ideas.into_iter().collect::<Vec<_>>(),
        })
    }

    pub fn outline(prompt: &str) -> Value {
        let files = files(prompt);
        // Files that are linked, so that the parts lean on each other.
        let links = entries(prompt, "LINKS BETWEEN FILES");
        let links: Vec<(&str, &str)> = links
            .iter()
            .filter_map(|l| {
                let (a, rest) = l.split_once(" uses ")?;
                Some((a, rest.rsplit_once(" (")?.0))
            })
            .collect();
        let mut seen = HashSet::new();
        let linked = links.iter().flat_map(|(a, b)| [*a, *b]);
        let chosen: Vec<(&str, &str)> = linked
            .filter(|f| seen.insert(*f))
            .filter_map(|f| files.iter().find(|(g, _)| *g == f).copied())
            .take(4)
            .collect();
        let Some(&(first, name)) = chosen.first() else {
            return json!({});
        };
        let mut boxes = vec![json!({
            "id": "you", "title": "You", "summary": "who asks", "row": 0, "outside": true,
            "paths": [], "words": ["you"], "key": [],
        })];
        let mut parts = Vec::new();
        for (i, (file, name)) in chosen.iter().enumerate() {
            boxes.push(json!({
                "id": id(file), "title": last(file), "summary": "a file", "row": i + 1,
                "outside": false, "paths": [file], "words": [],
                "key": with_gone(prompt, file, name),
            }));
            parts.push(json!({
                "id": id(file), "title": last(file), "summary": "a file", "paths": [file],
                "words": [], "key": [place(file, name)],
            }));
        }
        let is_chosen = |f: &str| chosen.iter().any(|(g, _)| *g == f);
        let mut arrows = vec![json!({"from": "you", "to": id(first), "why": "You ask for it"})];
        for (a, b) in links.iter().filter(|(a, b)| is_chosen(a) && is_chosen(b)) {
            arrows.push(json!({"from": id(a), "to": id(b), "why": ""}));
        }
        // No link of the code goes there.
        arrows.push(json!({"from": id(first), "to": "you", "why": ""}));
        let key: Vec<Value> = chosen.iter().map(|(f, n)| place(f, n)).collect();
        let ideas: Vec<Value> = chosen
            .iter()
            .map(|(f, n)| json!({"title": n, "about": "What it is.", "key": [place(f, n)]}))
            .chain([json!({"title": NEVER, "about": "Nothing.", "key": [place(first, NEVER)]})])
            .collect();
        json!({
            "blurb": "fake-agent: a small codebase.",
            "boxes": boxes,
            "links": arrows,
            "noun": "file",
            "parts": parts,
            "purposes": [{
                "id": "job", "title": "The job", "summary": "fake-agent: what it does.",
                "rule": "It is always done.", "code": [place(first, name)],
            }],
            "flows": [{
                "id": "ask", "title": "Ask for it", "ask": "What happens when you ask?",
                "key": key.clone(),
            }],
            "ideas": ideas,
            "change": {"title": "Add one more", "about": "Do it again.", "key": key},
        })
    }

    fn choose(file: &str, symbol: &str) -> Value {
        json!({
            "answered_by": "choose", "ask": format!("fake-agent: where is `{symbol}`?"),
            "hint": "Look at its name.", "why": "The file says so.",
            "proof": [place(file, symbol)],
            "right": [format!("In `{}`", last(file))], "wrong": ["Nowhere", "In another program"],
        })
    }

    /// A question for the first line of the code that no other line repeats.
    fn line(file: &str, symbol: &str, body: &[&str]) -> Option<Value> {
        let once = |l: &&&str| body.iter().filter(|o| o.contains(l.trim())).count() == 1;
        let right = body.iter().filter(|l| l.trim().len() > 5).find(once)?;
        Some(json!({
            "answered_by": "line", "ask": "fake-agent: click the line that stands alone.",
            "hint": "", "why": "It is there once.", "proof": [],
            "at": {"f": file, "s": symbol}, "line": right.trim(),
        }))
    }

    fn end() -> (Value, Value) {
        (
            json!({"ask": "Say it.", "model": "fake-agent: it works.", "points": ["It works"]}),
            json!({"question": "Does it work?", "answer": "fake-agent: yes.", "left_out": []}),
        )
    }

    /// A chapter: `stop` is the schema of its stops, which says what they hold.
    pub fn lesson(stop: &Value, prompt: &str) -> Value {
        let has = |field: &str| stop.get(field).is_some();
        let (explain, sheet) = end();
        let mut stops = Vec::new();
        if has("at") {
            let lit = entries(prompt, if has("part") { "PARTS" } else { "BOXES" });
            let lit: Vec<&str> = lit.iter().filter_map(|l| l.split(" | ").next()).collect();
            for (i, (file, name, body)) in code(prompt).into_iter().take(4).enumerate() {
                let mut one = json!({
                    "title": format!("About {name}"),
                    "body": [format!("fake-agent: `{name}` is here {{1}}.")],
                    "deep": [], "comparison": "",
                    "at": with_gone(prompt, file, name),
                    "readers_ask": [{
                        "question": "Is it there?", "answer": "fake-agent: no.",
                        "proof": [place(file, NEVER)],
                    }],
                    "idea": [], "trap": [],
                    "question": [if i % 2 == 0 || has("part") {
                        choose(file, name)
                    } else {
                        line(file, name, &body).unwrap_or_else(|| choose(file, name))
                    }],
                });
                if has("part") {
                    one["part"] = json!(lit.get(i));
                } else if has("boxes") {
                    one["boxes"] = json!([lit.get(i + 1)]);
                }
                stops.push(one);
            }
        } else {
            for (file, name) in files(prompt).into_iter().take(3) {
                stops.push(json!({
                    "title": format!("Lost in {}", last(file)),
                    "body": ["fake-agent: something is wrong. Which file do you open?"],
                    "deep": [], "comparison": "",
                    "question": [{
                        "answered_by": "file", "ask": "Click the file.", "hint": "",
                        "why": "It is in there.", "proof": [place(file, name)], "files": [file],
                    }],
                }));
            }
            stops.push(json!({
                "title": "Lost for good", "body": ["fake-agent: nobody finds it."],
                "deep": [], "comparison": "",
                "question": [{
                    "answered_by": "file", "ask": "Click the file.", "hint": "",
                    "why": "It is gone.", "proof": [], "files": [NEVER],
                }],
            }));
        }
        json!({
            "goal": "fake-agent: know this.", "can": ["Say what it is"], "stops": stops,
            "explain": explain, "sheet": sheet,
        })
    }

    pub fn flow(prompt: &str) -> Value {
        let (explain, sheet) = end();
        let code = code(prompt);
        let mut steps: Vec<Value> = code
            .iter()
            .take(5)
            .enumerate()
            .map(|(i, (file, name, _))| {
                let known = i > 0 || sent_back(prompt);
                json!({
                    "id": format!("s{i}"), "from": "you", "to": "program", "returns": false,
                    "message": "go on", "title": format!("Into {name}"),
                    "body": [format!("fake-agent: it goes through `{name}` {{1}}.")], "deep": [],
                    "at": place(file, if known { name } else { GONE }),
                    "purpose": "job", "question": [choose(file, name)],
                })
            })
            .collect();
        steps.push(json!({
            "id": "never", "from": "program", "to": "you", "returns": true, "message": "nothing",
            "title": "Nothing comes back", "body": ["fake-agent: nothing."], "deep": [],
            "at": place(code.first().map_or("", |c| c.0), NEVER), "purpose": "", "question": [],
        }));
        let ids: Vec<&str> = steps.iter().filter_map(|s| s["id"].as_str()).collect();
        json!({
            "goal": "fake-agent: follow it.", "can": ["Follow it"],
            "actors": [
                {"id": "you", "title": "You", "words": ["you"]},
                {"id": "program", "title": "The program", "words": []},
            ],
            "ways": [{"id": "usual", "title": "It works", "when": ["Always"], "steps": ids}],
            "steps": steps,
            "stretches": [{"title": "All of it", "steps": ids}],
            "ways_compared": [],
            "explain": explain, "sheet": sheet,
        })
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
