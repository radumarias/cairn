//! Times "explain with agent" against a real, signed-in Claude Code, so the
//! cost of each part can be told apart. Run it through
//! `scripts/bench-narration.sh`; it spends about fifteen requests of the
//! developer's plan and prints nothing secret.
//!
//! For a few symbols of the repository it builds the exact narration prompt
//! `cairn serve` sends, then calls `claude` with the adapter's own arguments
//! once per model and effort, and prints for each call: wall time, the time
//! Claude Code itself reports (`duration_ms`) and the part spent waiting on
//! the API (`duration_api_ms`), turns, tokens, and how many sentences kept
//! their citations. A trivial call first shows the fixed cost of starting
//! `claude -p`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cairn_agent::providers::claude_code::{BIN_ENV, call_args, child_env};
use cairn_agent::runner::{self, Invocation, Scratch};
use cairn_agent::{Effort, Request};
use cairn_cli::commands::build::load;
use cairn_core::SlotKind;
use cairn_narrate::narration::{Context, ReaderLevel, RepoFiles, SlotInput, prompt, validate};
use serde_json::{Value, json};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            runner::kill_running();
            std::process::exit(130);
        }
    });
    let repo = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let Some(bin) = runner::locate(
        "claude",
        std::env::var_os(BIN_ENV).as_deref(),
        std::env::var_os("PATH").as_deref(),
    ) else {
        anyhow::bail!("claude not found (PATH or CAIRN_CLAUDE_BIN)");
    };

    let t = Instant::now();
    let out = std::process::Command::new(&bin).arg("--version").output()?;
    println!(
        "claude --version: {} in {} ms",
        String::from_utf8_lossy(&out.stdout).trim(),
        t.elapsed().as_millis()
    );

    let engine = cairn_graph::engine::detect()?;
    let served = load(&engine, Path::new(&repo))?.into_served()?;
    // As the adapter does, `claude` never runs inside an analysed directory.
    let analysed = served.analysed_dirs();
    let snapshot = &served.snapshot;
    let nodes = |id: &cairn_core::NodeId| snapshot.node(id).cloned();
    let source = RepoFiles::new(snapshot.roots().clone());
    let cx = Context {
        graph: snapshot.graph(),
        nodes: &nodes,
        areas: &snapshot.areas().areas,
        source: &source,
    };
    // Symbols with code to cite at the 50th, 90th and 99th percentile of
    // prompt size: a typical node, a big one and about the biggest.
    let mut inputs: Vec<SlotInput> = snapshot
        .graph()
        .nodes()
        .filter_map(|n| SlotInput::node(&cx, &n.id))
        .filter(|i| i.slot.kind == SlotKind::Node && !i.sources.is_empty())
        .collect();
    inputs.sort_by_key(|i| prompt::user_prompt(i).len());
    let n = inputs.len();
    let picked: Vec<SlotInput> = [n / 2, n * 9 / 10, n * 99 / 100]
        .into_iter()
        .filter_map(|at| inputs.get(at).cloned())
        .collect();
    anyhow::ensure!(!picked.is_empty(), "no symbol with source to narrate");

    let level = ReaderLevel::default();
    for i in &picked {
        let system = prompt::system_prompt(i.slot.kind, level, "en");
        println!(
            "symbol {}: user prompt {} bytes, system prompt {} bytes, schema {} bytes",
            i.slot.id,
            prompt::user_prompt(i).len(),
            system.len(),
            prompt::schema().to_string().len()
        );
    }

    println!("\n== fixed cost: a trivial call");
    let trivial = Request::new(
        "Reply with the word hi.",
        json!({"type":"object","properties":{"answer":{"type":"string"}},"required":["answer"]}),
    )
    .system("You answer with the requested JSON value only.")
    .repos(analysed.iter().cloned());
    for model in [None, Some("haiku")] {
        let mut req = trivial.clone();
        if let Some(m) = model {
            req = req.model(m);
        }
        report(
            &format!("trivial model={}", model.unwrap_or("default")),
            &call(&bin, &req).await,
            None,
        );
    }

    println!("\n== narrations");
    let variants: [(Option<&str>, Option<Effort>); 5] = [
        (None, None),
        (None, Some(Effort::Low)),
        (Some("sonnet"), Some(Effort::Low)),
        (Some("haiku"), None),
        (Some("haiku"), Some(Effort::Low)),
    ];
    for (model, effort) in variants {
        for input in &picked {
            let mut req = Request::new(prompt::user_prompt(input), prompt::schema())
                .system(prompt::system_prompt(input.slot.kind, level, "en"))
                .timeout(Duration::from_secs(300))
                .repos(analysed.iter().cloned());
            if let Some(m) = model {
                req = req.model(m);
            }
            if let Some(e) = effort {
                req = req.effort(e);
            }
            let label = format!(
                "model={} effort={} symbol={}",
                model.unwrap_or("default"),
                effort.map_or("default", |e| e.as_str()),
                input.slot.id
            );
            report(&label, &call(&bin, &req).await, Some(input));
        }
    }
    Ok(())
}

struct Call {
    wall: Duration,
    envelope: Value,
    stderr: String,
}

/// Runs `claude` exactly as the adapter does and times it.
async fn call(bin: &Path, req: &Request) -> Call {
    let scratch =
        Scratch::create(&runner::default_scratch_root(), &req.repos).expect("scratch dir");
    let system: Option<PathBuf> = req.system.as_ref().map(|text| {
        let f = scratch.input().join("system-prompt.md");
        std::fs::write(&f, text).expect("system prompt file");
        f
    });
    let inv = Invocation {
        program: bin.to_path_buf(),
        args: call_args(req, system.as_deref()),
        stdin: req.prompt.clone().into_bytes(),
        cwd: scratch.work().to_path_buf(),
        env: child_env(),
        timeout: req.timeout,
    };
    let t = Instant::now();
    let out = runner::run(inv).await;
    let wall = t.elapsed();
    match out {
        Ok(out) => Call {
            wall,
            envelope: serde_json::from_str(out.stdout.trim()).unwrap_or(Value::Null),
            stderr: out.stderr.chars().take(300).collect(),
        },
        Err(e) => Call {
            wall,
            envelope: Value::Null,
            stderr: e.to_string(),
        },
    }
}

fn report(label: &str, c: &Call, input: Option<&SlotInput>) {
    let e = &c.envelope;
    if e.is_null() {
        println!(
            "{label}: FAILED after {} ms: {}",
            c.wall.as_millis(),
            c.stderr
        );
        return;
    }
    let u = &e["usage"];
    let kept = input.map(|i| {
        let out = e.get("structured_output").cloned().unwrap_or(Value::Null);
        validate(&out, &i.sources)
            .narration
            .map_or(0, |n| n.sentences.len())
    });
    println!(
        "{label}: wall {} ms | claude {} ms, api {} ms | turns {} | in {} cache_read {} cache_write {} out {} | kept {} | error {}",
        c.wall.as_millis(),
        e["duration_ms"],
        e["duration_api_ms"],
        e["num_turns"],
        u["input_tokens"],
        u["cache_read_input_tokens"],
        u["cache_creation_input_tokens"],
        u["output_tokens"],
        kept.map_or("-".into(), |k| k.to_string()),
        e["is_error"],
    );
}
