//! The Claude Code adapter against `fake-agent`: no agent, no account, no
//! network.

use std::path::{Path, PathBuf};
use std::time::Duration;

use cairn_agent::providers::claude_code::CHILD_ENV;
use cairn_agent::runner::{env_allowed, without_verbatim};
use cairn_agent::{AgentError, ClaudeCode, Provider, Request, Status};
use serde_json::{Value, json};
use tempfile::TempDir;

/// A copy of `fake-agent` named `claude` in a temp dir, with its scenario.
struct Fake {
    dir: TempDir,
    scratch: TempDir,
}

impl Fake {
    fn new(config: Value) -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let mut config = config;
        config["record"] = json!(dir.path().join("calls.jsonl"));
        std::fs::write(dir.path().join("fake-agent.json"), config.to_string()).unwrap();
        // Copy under a temporary name, then rename, so no writer holds the
        // final path open when it is executed.
        let tmp = dir.path().join("claude.tmp");
        std::fs::copy(env!("CARGO_BIN_EXE_fake-agent"), &tmp).unwrap();
        std::fs::rename(&tmp, Fake::bin_in(dir.path())).unwrap();
        Fake {
            dir,
            scratch: tempfile::tempdir().unwrap(),
        }
    }

    fn bin_in(dir: &Path) -> PathBuf {
        dir.join(format!("claude{}", std::env::consts::EXE_SUFFIX))
    }

    fn provider(&self) -> ClaudeCode {
        ClaudeCode::with_binary(Fake::bin_in(self.dir.path())).scratch_root(self.scratch.path())
    }

    fn calls(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("calls.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }
}

fn request() -> Request {
    Request::new(
        "Explain main.",
        json!({"type": "object", "properties": {"answer": {"type": "string"}}, "required": ["answer"]}),
    )
    .timeout(Duration::from_secs(30))
}

#[tokio::test]
async fn success_returns_structured_output() {
    let fake = Fake::new(json!({}));
    let p = fake.provider();
    let r = p
        .complete(request().system("Answer in JSON."))
        .await
        .unwrap();
    assert_eq!(r.provider, "claude-code");
    assert_eq!(r.output, json!({"answer": "hi"}));
    assert_eq!(r.model.as_deref(), Some("claude-sonnet-5-5"));

    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call["stdin"], "Explain main.", "the prompt goes on stdin");
    assert_eq!(call["system_prompt"], "Answer in JSON.");
    let args: Vec<&str> = call["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert_eq!(args[0], "-p");
    assert!(args.contains(&"--output-format=json"));
    assert!(args.iter().any(|a| a.starts_with("--json-schema=")));
    assert!(!args.iter().any(|a| a.contains("bare")));
    assert!(
        !args.contains(&"Explain main."),
        "the prompt is not an argument"
    );
}

#[tokio::test]
async fn detects_a_signed_in_cli() {
    let fake = Fake::new(json!({"auth": "signed-in"}));
    let d = fake.provider().detect().await;
    assert_eq!(d.status, Status::Ready, "{d:?}");
    assert_eq!(d.id, "claude-code");
    assert_eq!(d.version.as_deref(), Some("2.1.340"));
    assert_eq!(d.auth_method.as_deref(), Some("claude.ai"));
    assert_eq!(d.binary, Some(Fake::bin_in(fake.dir.path())));
}

#[tokio::test]
async fn not_signed_in_is_reported_by_detect_and_by_a_call() {
    let fake = Fake::new(json!({"auth": "signed-out", "call": "not-signed-in"}));
    let p = fake.provider();
    let d = p.detect().await;
    assert_eq!(d.status, Status::NotSignedIn, "{d:?}");
    assert_eq!(d.auth_method, None);
    assert!(d.detail.is_some());
    match p.complete(request()).await {
        Err(AgentError::NotSignedIn { message, provider }) => {
            assert_eq!(provider, "claude-code");
            assert!(message.contains("Not logged in"), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn malformed_output_is_bad_output() {
    let fake = Fake::new(json!({"call": "malformed"}));
    assert!(matches!(
        fake.provider().complete(request()).await,
        Err(AgentError::BadOutput { .. })
    ));
}

#[tokio::test]
async fn schema_failure_is_bad_output_and_limit_keeps_its_text() {
    let fake = Fake::new(json!({"call": "schema-failure"}));
    assert!(matches!(
        fake.provider().complete(request()).await,
        Err(AgentError::BadOutput { .. })
    ));
    let fake = Fake::new(json!({"call": "limit"}));
    match fake.provider().complete(request()).await {
        Err(AgentError::LimitReached { message, .. }) => {
            assert!(message.contains("will reset"), "{message}")
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn timeout_kills_the_process_tree() {
    let fake = Fake::new(json!({"call": "hang"}));
    let started = std::time::Instant::now();
    let err = fake
        .provider()
        .complete(request().timeout(Duration::from_secs(2)))
        .await
        .unwrap_err();
    assert!(
        matches!(err, AgentError::Timeout { after, .. } if after == Duration::from_secs(2)),
        "{err:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_tree_dead(&fake);
}

#[tokio::test]
async fn dropping_a_call_kills_the_process_tree() {
    let fake = Fake::new(json!({"call": "hang"}));
    let p = fake.provider();
    let call = p.complete(request().timeout(Duration::from_secs(600)));
    let fut = async {
        tokio::pin!(call);
        tokio::select! {
            _ = &mut call => panic!("the hanging call finished"),
            _ = wait_for_record(&fake) => {}
        }
    };
    tokio::time::timeout(Duration::from_secs(20), fut)
        .await
        .expect("fake-agent never started");
    assert_tree_dead(&fake);
}

#[tokio::test]
async fn what_a_finished_call_leaves_behind_is_killed() {
    let fake = Fake::new(json!({"call": "leave-behind"}));
    let started = std::time::Instant::now();
    let r = fake.provider().complete(request()).await.unwrap();
    assert_eq!(r.output, json!({"answer": "hi"}));
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "a held pipe must not keep the call open until its timeout"
    );
    assert_tree_dead(&fake);
}

async fn wait_for_record(fake: &Fake) {
    while fake.calls().is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(unix)]
fn assert_tree_dead(fake: &Fake) {
    let calls = fake.calls();
    let pid = calls[0]["grandchild"].as_u64().expect("grandchild pid");
    for _ in 0..250 {
        let out = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&out.stdout);
        if stat.trim().is_empty() || stat.trim().starts_with('Z') {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("grandchild {pid} of the timed-out call is still running");
}

/// Windows: the job object took the grandchild with it. `tasklist` names a
/// live process by pid; a dead one gives no row.
#[cfg(windows)]
fn assert_tree_dead(fake: &Fake) {
    let calls = fake.calls();
    let pid = calls[0]["grandchild"].as_u64().expect("grandchild pid");
    let row = format!("\"{pid}\"");
    for _ in 0..250 {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .unwrap();
        assert!(out.status.success(), "tasklist failed: {out:?}");
        if !String::from_utf8_lossy(&out.stdout).contains(&row) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("grandchild {pid} of the timed-out call is still running");
}

#[cfg(not(any(unix, windows)))]
fn assert_tree_dead(_fake: &Fake) {}

#[tokio::test]
async fn the_child_never_runs_inside_the_analysed_repository() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir(repo.path().join(".claude")).unwrap();
    std::fs::write(repo.path().join(".mcp.json"), "{}").unwrap();
    let fake = Fake::new(json!({}));
    fake.provider()
        .complete(request().repo(repo.path()))
        .await
        .unwrap();
    let calls = fake.calls();
    let cwd = PathBuf::from(calls[0]["cwd"].as_str().unwrap());
    let repo_real = without_verbatim(repo.path().canonicalize().unwrap());
    assert!(
        !cwd.starts_with(&repo_real),
        "{cwd:?} is inside {repo_real:?}"
    );
    assert!(!cwd.starts_with(repo.path()));
    assert_eq!(calls[0]["cwd_entries"], 0, "the working directory is empty");
    assert!(
        cwd.starts_with(without_verbatim(
            fake.scratch.path().canonicalize().unwrap()
        )),
        "{cwd:?} is not Cairn's scratch directory"
    );
    assert!(
        !cwd.exists(),
        "the scratch directory is removed after the call"
    );

    // A scratch root inside the repository is refused before anything runs.
    let inside = ClaudeCode::with_binary(Fake::bin_in(fake.dir.path())).scratch_root(repo.path());
    assert!(matches!(
        inside.complete(request().repo(repo.path())).await,
        Err(AgentError::Io { .. })
    ));
    assert_eq!(fake.calls().len(), 1, "nothing ran for the refused call");
}

#[tokio::test]
async fn the_child_sees_only_allowlisted_variables() {
    let fake = Fake::new(json!({}));
    fake.provider().complete(request()).await.unwrap();
    let calls = fake.calls();
    for name in calls[0]["env"].as_array().unwrap() {
        let name = name.as_str().unwrap();
        let set_by_cairn = CHILD_ENV.iter().any(|(k, _)| *k == name);
        assert!(
            env_allowed(name) || set_by_cairn,
            "{name} reached the child"
        );
        assert!(
            !name.ends_with("_API_KEY") && !name.contains("TOKEN"),
            "{name}"
        );
    }
}

#[tokio::test]
async fn calls_run_one_at_a_time_across_provider_values() {
    let fake = Fake::new(json!({"delay_ms": 300}));
    let (p, q) = (fake.provider(), fake.provider());
    let (a, b) = tokio::join!(p.complete(request()), q.complete(request()));
    a.unwrap();
    b.unwrap();
    let mut spans: Vec<(u64, u64)> = fake
        .calls()
        .iter()
        .map(|c| {
            (
                c["start_ms"].as_u64().unwrap(),
                c["end_ms"].as_u64().unwrap(),
            )
        })
        .collect();
    spans.sort();
    assert_eq!(spans.len(), 2);
    assert!(spans[0].1 - spans[0].0 >= 300, "{spans:?}");
    assert!(spans[0].1 <= spans[1].0, "calls overlapped: {spans:?}");
}

#[tokio::test]
async fn waiting_for_another_call_counts_against_the_timeout() {
    let fake = Fake::new(json!({"call": "hang"}));
    let p = fake.provider();
    let long = p.complete(request().timeout(Duration::from_secs(4)));
    let short = async {
        wait_for_record(&fake).await;
        let started = std::time::Instant::now();
        let r = p
            .complete(request().timeout(Duration::from_millis(500)))
            .await;
        (r, started.elapsed())
    };
    let (long, (short, waited)) = tokio::join!(long, short);
    assert!(matches!(long, Err(AgentError::Timeout { .. })));
    assert!(
        matches!(short, Err(AgentError::Timeout { .. })),
        "{short:?}"
    );
    assert!(waited < Duration::from_secs(3), "waited {waited:?}");
    assert_eq!(fake.calls().len(), 1, "the queued call never started");
}

#[tokio::test]
async fn a_missing_cli_is_not_installed() {
    let dir = tempfile::tempdir().unwrap();
    let p = ClaudeCode::with_binary(dir.path().join("claude"));
    assert_eq!(p.detect().await.status, Status::NotInstalled);
    assert!(matches!(
        p.complete(request()).await,
        Err(AgentError::NotInstalled { .. })
    ));
}

#[tokio::test]
async fn an_oversized_prompt_is_refused_before_spawning() {
    let fake = Fake::new(json!({}));
    let big = "x".repeat(cairn_agent::MAX_PROMPT_BYTES + 1);
    let req = Request::new(big, json!({"type": "object"}));
    assert!(matches!(
        fake.provider().complete(req).await,
        Err(AgentError::InputTooLarge { .. })
    ));
    assert!(fake.calls().is_empty());
}

/// The schema of a narration answer, as far as `cite` reads it.
fn sentence_schema(with_verdict: bool) -> Value {
    let mut s = json!({"type": "object", "properties": {"sentences": {"type": "array"}}, "required": ["sentences"]});
    if with_verdict {
        s["properties"]["verdict"] = json!({"type": "string"});
    }
    s
}

#[tokio::test]
async fn cite_answers_from_the_source_it_was_shown() {
    let fake = Fake::new(json!({"call": "cite"}));
    let prompt = "BEGIN FACTS\n- name: a\nEND FACTS\n\nBEGIN SOURCE src/a b.rs lines 3-5\n    3 | fn a() {\n    4 | }\n    5 | \nEND SOURCE\n\nBEGIN SOURCE src/c.rs lines 10-12\n   10 | fn c() {}\nEND SOURCE\n\nBEGIN SOURCE src/a b.rs lines 1000-1010\n 1000 | fn z() {}\nEND SOURCE\n";
    let r = fake
        .provider()
        .complete(Request::new(prompt, sentence_schema(false)).timeout(Duration::from_secs(30)))
        .await
        .unwrap();
    let sentences = r.output["sentences"].as_array().unwrap();
    let cites: Vec<(&str, u64)> = sentences
        .iter()
        .map(|s| {
            let c = &s["citations"][0];
            (c["file"].as_str().unwrap(), c["line"].as_u64().unwrap())
        })
        .collect();
    // One sentence per block at its first line, then one past every block
    // of the first file, so not inside its second block (1000-1010).
    assert_eq!(
        cites,
        [
            ("src/a b.rs", 3),
            ("src/c.rs", 10),
            ("src/a b.rs", 1000),
            ("src/a b.rs", 2010)
        ]
    );
    assert!(
        sentences[3]["text"]
            .as_str()
            .unwrap()
            .contains("never shown")
    );
    assert!(r.output.get("verdict").is_none());
}

#[tokio::test]
async fn cite_answers_a_domain_prompt_from_the_nodes_it_was_shown() {
    let fake = Fake::new(json!({"call": "cite"}));
    let schema = json!({"type": "object", "properties": {"domains": {"type": "array"}, "flows": {"type": "array"}}, "required": ["domains", "flows"]});
    let prompt = "BEGIN REPOSITORY
- r
END REPOSITORY
BEGIN NODES
- a_one | function | one | src/a.rs | x
- b_two | struct | two | src/b.rs | y
END NODES
BEGIN EDGES
- a_one -> b_two | calls
END EDGES
";
    let r = fake
        .provider()
        .complete(Request::new(prompt, schema.clone()).timeout(Duration::from_secs(30)))
        .await
        .unwrap();
    let domain = &r.output["domains"][0];
    assert_eq!(domain["key"], "fake-domain");
    assert_eq!(
        domain["entities"],
        json!(["a_one", "b_two", "fake-agent-unlisted-node"])
    );
    let cites: Vec<&Value> = r.output["flows"][0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["cites"][0])
        .collect();
    // One step per listed node, then one that cites a node no block lists.
    assert_eq!(
        cites,
        [
            &json!("a_one"),
            &json!("b_two"),
            &json!("fake-agent-unlisted-node")
        ]
    );
    let none = fake
        .provider()
        .complete(
            Request::new(
                "BEGIN NODES
END NODES
",
                schema,
            )
            .timeout(Duration::from_secs(30)),
        )
        .await
        .unwrap();
    assert_eq!(none.output, json!({"domains": [], "flows": []}));
}

#[tokio::test]
async fn cite_gives_ask_a_verdict_and_other_schemas_the_plain_answer() {
    let fake = Fake::new(json!({"call": "cite"}));
    let ask =
        |prompt: &str| Request::new(prompt, sentence_schema(true)).timeout(Duration::from_secs(30));
    let p = fake.provider();
    let answered = p
        .complete(ask("BEGIN QUESTION\n> q\nEND QUESTION\n\nBEGIN SOURCE src/a.rs lines 1-2\n    1 | x\nEND SOURCE\n"))
        .await
        .unwrap();
    assert_eq!(answered.output["verdict"], "answered");
    assert_eq!(answered.output["sentences"].as_array().unwrap().len(), 2);
    let none = p
        .complete(ask("BEGIN QUESTION\n> q\nEND QUESTION\n"))
        .await
        .unwrap();
    assert_eq!(
        none.output,
        json!({"verdict": "cannot_tell", "sentences": []})
    );
    let plain = p.complete(request()).await.unwrap();
    assert_eq!(plain.output, json!({"answer": "hi"}));
}
