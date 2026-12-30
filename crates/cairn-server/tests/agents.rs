//! The M3 endpoints: agents, narration, Ask, change prep and semantic search,
//! checked against the spec. No agent is installed and nothing touches the
//! network: a `ScriptedProvider` stands in, or "no agent" is set outright.

mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use cairn_agent::{AgentTuning, Choice, Effort, Provider, ScriptedProvider, Tuning};
use cairn_server::routes::agents::use_provider;
use common::*;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn post(f: &Fixture, path: &str, body: &Value) -> (StatusCode, Value) {
    let req = Request::post(format!("/{TOKEN}{path}"))
        .header("host", format!("127.0.0.1:{PORT}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = f.router.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        parts.status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// A fixture whose prose endpoints reach `replies` as provider `claude-code`,
/// or no agent at all.
fn with_agent(replies: Option<Vec<Value>>) -> (Fixture, Option<Arc<ScriptedProvider>>) {
    let f = fixture(vec![]);
    let p = replies
        .map(|r| Arc::new(ScriptedProvider::new(r.into_iter().map(Ok)).with_id("claude-code")));
    use_provider(&f.root, p.clone().map(|p| p as Arc<dyn Provider>));
    (f, p)
}

fn cited(text: &str, file: &str, line: u32) -> Value {
    json!({"text": text, "citations": [{"file": file, "line": line}]})
}

#[tokio::test]
async fn agents_are_listed_without_a_credential() {
    let f = fixture(vec![]);
    let (s, v) = get(&f.router, "/api/agents").await;
    assert_eq!(s, 200, "{v}");
    validate("AgentList", &v);
    let ids: Vec<_> = v["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["claude-code", "codex", "gemini", "ollama"]);
    let text = v.to_string().to_lowercase();
    assert!(
        !text.contains("api_key") && !text.contains("token"),
        "{text}"
    );
}

#[tokio::test]
async fn the_chosen_agent_is_kept_in_the_settings() {
    let f = fixture(vec![]);
    let (s, v) = post(&f, "/api/agents/select", &json!({"id": "codex"})).await;
    assert_eq!(s, 200, "{v}");
    validate("AgentList", &v);
    // A new store handle, as after a restart, reads the same choice.
    let store = cairn_store::Store::open(&f.root).unwrap();
    assert_eq!(
        store.get_setting("agent.provider").unwrap().as_deref(),
        Some("codex")
    );

    let (s, v) = post(&f, "/api/agents/select", &json!({"id": null})).await;
    assert_eq!(s, 200, "{v}");
    let store = cairn_store::Store::open(&f.root).unwrap();
    assert_eq!(
        store.get_setting("agent.provider").unwrap().as_deref(),
        Some("")
    );

    for bad in [
        json!({"id": "gpt-9"}),
        json!({"id": "x", "api_key": "k"}),
        json!({}),
    ] {
        let (s, v) = post(&f, "/api/agents/select", &bad).await;
        assert_eq!(s, 400, "{bad}: {v}");
        validate("ErrorBody", &v);
    }
}

#[tokio::test]
async fn narration_with_no_agent_is_null_and_never_an_error() {
    let (f, _) = with_agent(None);
    let (s, v) = get(&f.router, "/api/narration?kind=node&id=router_dispatch").await;
    assert_eq!(s, 200, "{v}");
    validate("NarrationView", &v);
    assert!(v["narration"].is_null() && v["stale"] == false);
    assert_eq!(v["agent_ready"], false);

    let (s, v) = post(
        &f,
        "/api/narration",
        &json!({"kind": "node", "id": "router_dispatch", "level": null}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    validate("NarrationView", &v);
    assert!(v["narration"].is_null());
    assert_eq!(v["agent_ready"], false);
}

#[tokio::test]
async fn a_read_says_whether_an_agent_is_ready_without_asking_one() {
    let (f, p) = with_agent(Some(vec![]));
    let (_, v) = get(&f.router, "/api/narration?kind=node&id=router_dispatch").await;
    validate("NarrationView", &v);
    assert_eq!(v["agent_ready"], true);
    assert!(p.unwrap().requests().is_empty());
    use_provider(&f.root, None);
    let (_, v) = get(&f.router, "/api/narration?kind=node&id=router_dispatch").await;
    assert_eq!(v["agent_ready"], false);
}

#[tokio::test]
async fn narration_slots_that_name_nothing_are_not_found_or_invalid() {
    let (f, _) = with_agent(None);
    for q in [
        "kind=node&id=nope",
        "kind=step&id=nope",
        "kind=area&id=nope",
        "kind=path_intro&id=nope",
    ] {
        let (s, v) = get(&f.router, &format!("/api/narration?{q}")).await;
        assert_eq!(s, 404, "{q}: {v}");
        validate("ErrorBody", &v);
    }
    for q in [
        "kind=node",
        "kind=bogus&id=x",
        "id=x",
        "kind=node&id=router_dispatch&level=wizard",
    ] {
        let (s, v) = get(&f.router, &format!("/api/narration?{q}")).await;
        assert_eq!(s, 400, "{q}: {v}");
    }
}

#[tokio::test]
async fn a_generated_narration_is_cached_and_read_back_without_the_agent() {
    let reply = json!({"sentences": [cited("dispatch picks the handler.", "src/router.rs", 7)]});
    let (f, p) = with_agent(Some(vec![reply]));
    let slot = json!({"kind": "node", "id": "router_dispatch", "level": "beginner"});
    let (s, v) = post(&f, "/api/narration", &slot).await;
    assert_eq!(s, 200, "{v}");
    validate("NarrationView", &v);
    assert_eq!(
        v["narration"]["sentences"][0]["text"],
        "dispatch picks the handler."
    );
    assert_eq!(p.as_ref().unwrap().requests().len(), 1);
    assert_eq!(v["agent_ready"], true);

    // Now there is no agent: a read still shows it, for that level only.
    use_provider(&f.root, None);
    let (_, v) = get(
        &f.router,
        "/api/narration?kind=node&id=router_dispatch&level=beginner",
    )
    .await;
    validate("NarrationView", &v);
    assert_eq!(
        v["narration"]["sentences"][0]["text"],
        "dispatch picks the handler."
    );
    assert_eq!(v["stale"], false);
    let (_, v) = get(
        &f.router,
        "/api/narration?kind=node&id=router_dispatch&level=expert",
    )
    .await;
    assert!(v["narration"].is_null());
    // A second generate is answered from the cache: the script is spent.
    use_provider(&f.root, p.clone().map(|p| p as Arc<dyn Provider>));
    let (_, v) = post(&f, "/api/narration", &slot).await;
    assert!(v["narration"].is_object());
    assert_eq!(p.unwrap().requests().len(), 1);
}

#[tokio::test]
async fn an_uncited_narration_is_dropped() {
    let reply = json!({"sentences": [cited("Made up.", "src/router.rs", 999)]});
    let (f, _) = with_agent(Some(vec![reply]));
    let slot = json!({"kind": "node", "id": "router_dispatch", "level": null});
    let (s, v) = post(&f, "/api/narration", &slot).await;
    assert_eq!(s, 200, "{v}");
    assert!(v["narration"].is_null());
}

#[tokio::test]
async fn ask_says_why_there_is_no_answer() {
    let (f, _) = with_agent(None);
    let (s, v) = post(
        &f,
        "/api/ask",
        &json!({"question": "how does dispatch route a request?"}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    validate("Answer", &v);
    assert_eq!(v["outcome"], "no_agent");
    assert_eq!(v["reply"]["author"], "cairn");
    let said = v["reply"].to_string();
    assert!(said.contains("No local agent is ready"), "{said}");
    assert!(said.contains("`dispatch"), "{said}");
    assert!(!v["subgraph"]["nodes"].as_array().unwrap().is_empty());

    let (_, v) = post(&f, "/api/ask", &json!({"question": "zzqxj wvvk"})).await;
    validate("Answer", &v);
    assert_eq!(v["outcome"], "nothing_retrieved");

    for bad in [
        json!({"question": "  "}),
        json!({}),
        json!({"question": "x", "key": "k"}),
        json!({"question": "x", "history": [{"question": "a"}]}),
    ] {
        let (s, v) = post(&f, "/api/ask", &bad).await;
        assert_eq!(s, 400, "{bad}: {v}");
        validate("ErrorBody", &v);
    }
}

#[tokio::test]
async fn ask_answers_from_the_retrieved_code_with_citations() {
    let reply = json!({"verdict": "answered", "sentences": [
        cited("dispatch hands the request to a handler.", "src/router.rs", 7)
    ]});
    let (f, p) = with_agent(Some(vec![reply]));
    let (s, v) = post(
        &f,
        "/api/ask",
        &json!({"question": "how does dispatch route a request?"}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    validate("Answer", &v);
    assert_eq!(v["outcome"], "answered");
    let cited = v["cited"].as_array().unwrap();
    let nodes = v["subgraph"]["nodes"].as_array().unwrap();
    assert!(!cited.is_empty() && cited.iter().all(|id| nodes.iter().any(|n| n["id"] == *id)));
    assert_eq!(v["reply"]["author"], "agent");
    let paragraphs = v["reply"]["paragraphs"].as_array().unwrap();
    assert_eq!(paragraphs.len(), 1);
    assert_eq!(paragraphs[0]["sentences"].as_array().unwrap().len(), 1);
    assert_eq!(p.unwrap().requests().len(), 1);

    let (f, _) = with_agent(Some(vec![
        json!({"verdict": "cannot_tell", "sentences": [{"text": "It does not say.", "citations": []}]}),
    ]));
    let (_, v) = post(
        &f,
        "/api/ask",
        &json!({"question": "how does dispatch route a request?"}),
    )
    .await;
    validate("Answer", &v);
    assert_eq!(v["outcome"], "not_in_graph");
    assert_eq!(
        v["reply"]["paragraphs"][0]["sentences"][0]["text"],
        "It does not say."
    );
}

#[tokio::test]
async fn ask_knows_what_is_on_screen_and_what_was_said_before() {
    let reply = json!({"verdict": "answered", "sentences": [{"text": "Hello.", "citations": []}]});
    let (f, p) = with_agent(Some(vec![reply]));
    let (s, v) = post(
        &f,
        "/api/ask",
        &json!({
            "question": "What will it mean to implement this?",
            "about": ["store_save", "no_such_node"],
            "reading": "Where notes go",
            "history": [{"question": "Who are you?", "reply": "Your guide.", "about": []}]
        }),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    validate("Answer", &v);
    assert_eq!(v["outcome"], "answered");
    assert_eq!(v["subgraph"]["nodes"][0]["id"], "store_save");
    let prompt = p.unwrap().requests()[0].prompt.clone();
    assert!(prompt.contains("- title: Where notes go\n"), "{prompt}");
    assert!(prompt.contains("> developer: Who are you?\n> you: Your guide.\n"));
}

#[tokio::test]
async fn ask_reads_a_request_with_only_a_question() {
    let (f, _) = with_agent(None);
    let (s, v) = post(&f, "/api/ask", &json!({"question": "hi", "reading": null})).await;
    assert_eq!(s, 200, "{v}");
    validate("Answer", &v);
}

#[tokio::test]
async fn change_prep_lists_dependents_and_a_reading_path() {
    let f = fixture(vec![]);
    let (s, v) = get(&f.router, "/api/change?id=store_save").await;
    assert_eq!(s, 200, "{v}");
    validate("ChangePrep", &v);
    assert_eq!(v["target"], "store_save");
    let affected: Vec<_> = v["affected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert_eq!(
        affected.first(),
        Some(&"service_create"),
        "nearest first: {affected:?}"
    );
    assert_eq!(v["reading"]["kind"], "task");
    // Every node named is in `nodes`, once.
    let named: Vec<_> = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    let mut dedup = named.clone();
    dedup.sort_unstable();
    dedup.dedup();
    assert_eq!(named.len(), dedup.len());
    for id in affected.iter().chain(&["store_save"]) {
        assert!(named.contains(id), "{id} not in nodes");
    }
    for step in v["reading"]["steps"].as_array().unwrap() {
        for id in step["focus"].as_array().unwrap() {
            assert!(named.contains(&id.as_str().unwrap()));
        }
    }

    let (s, v) = get(&f.router, "/api/change?id=nope").await;
    assert_eq!(s, 404, "{v}");
    validate("ErrorBody", &v);
    let (s, _) = get(&f.router, "/api/change").await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn semantic_search_falls_back_to_cairns_order_and_filters_by_kind() {
    let (f, _) = with_agent(None);
    let (s, v) = post(
        &f,
        "/api/search/semantic",
        &json!({"q": "where is a note saved", "kind": null, "limit": null}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    validate("SemanticResults", &v);
    assert_eq!(v["ranked"], 0);
    assert!(!v["nodes"].as_array().unwrap().is_empty());

    // The UI sends no `kind` when there is none.
    let (s, v) = post(
        &f,
        "/api/search/semantic",
        &json!({"q": "save", "limit": 1}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["nodes"].as_array().unwrap().len(), 1);

    let (_, v) = post(
        &f,
        "/api/search/semantic",
        &json!({"q": "save", "kind": "trait"}),
    )
    .await;
    validate("SemanticResults", &v);
    assert!(v["nodes"].as_array().unwrap().is_empty());

    let (s, v) = post(&f, "/api/search/semantic", &json!({"q": ""})).await;
    assert_eq!(s, 400, "{v}");
}

#[tokio::test]
async fn semantic_search_puts_the_agents_choice_first_and_adds_nothing() {
    let (f, _) = with_agent(None);
    let (_, plain) = post(&f, "/api/search/semantic", &json!({"q": "save a note"})).await;
    let ids: Vec<String> = plain["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(ids.len() >= 2, "{ids:?}");
    let last = ids.last().unwrap().clone();

    assert!(plain["reply"].is_null());
    let reply = json!({"reply": "Notes are saved by the store.", "ids": [last, "invented_id"]});
    let (f, _) = with_agent(Some(vec![reply]));
    let (s, v) = post(&f, "/api/search/semantic", &json!({"q": "save a note"})).await;
    assert_eq!(s, 200, "{v}");
    validate("SemanticResults", &v);
    assert_eq!(v["ranked"], 1);
    assert_eq!(v["reply"]["author"], "agent");
    let first = &v["reply"]["paragraphs"][0]["sentences"][0];
    assert_eq!(first["text"], "Notes are saved by the store.");
    assert_eq!(v["nodes"][0]["id"], last.as_str());
    let got: Vec<&str> = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(got.len(), ids.len());
    assert!(!got.contains(&"invented_id"));
}

#[tokio::test]
async fn two_identical_generate_requests_spend_one_agent_call() {
    let reply = json!({"sentences": [cited("dispatch picks the handler.", "src/router.rs", 7)]});
    let (f, p) = with_agent(Some(vec![reply.clone(), reply]));
    let slot = json!({"kind": "node", "id": "router_dispatch", "level": null});
    let ((s1, v1), (s2, v2)) = tokio::join!(
        post(&f, "/api/narration", &slot),
        post(&f, "/api/narration", &slot)
    );
    assert_eq!((s1.as_u16(), s2.as_u16()), (200, 200));
    assert_eq!(v1["narration"], v2["narration"]);
    assert!(v1["narration"].is_object());
    assert_eq!(p.unwrap().requests().len(), 1);
}

#[tokio::test]
async fn semantic_search_rejects_a_limit_outside_the_range() {
    let (f, _) = with_agent(None);
    for limit in [0, 41, 1000] {
        let (s, v) = post(
            &f,
            "/api/search/semantic",
            &json!({"q": "save", "limit": limit}),
        )
        .await;
        assert_eq!(s, 400, "{limit}: {v}");
    }
}

/// Asks one question and one explanation through a server whose config
/// sets `tuning`, with a provider of id `id`; returns the model and effort
/// each request asked for: the question's, then the explanation's.
async fn asked(id: &'static str, tuning: Tuning) -> [(Option<String>, Option<Effort>); 2] {
    let f = fixture(vec![]);
    f.state.set_tuning(tuning);
    let answer = json!({"verdict": "answered", "sentences": [
        cited("dispatch hands the request to a handler.", "src/router.rs", 7)
    ]});
    let lesson = json!({"sentences": [cited("dispatch picks the handler.", "src/router.rs", 7)]});
    let p = Arc::new(ScriptedProvider::new([Ok(answer), Ok(lesson)]).with_id(id));
    use_provider(&f.root, Some(p.clone() as Arc<dyn Provider>));
    let q = json!({"question": "how does dispatch route a request?"});
    let (s, v) = post(&f, "/api/ask", &q).await;
    assert_eq!(s, 200, "{v}");
    let slot = json!({"kind": "node", "id": "router_dispatch", "level": null});
    let (s, v) = post(&f, "/api/narration", &slot).await;
    assert_eq!(s, 200, "{v}");
    assert!(v["narration"].is_object(), "{v}");
    // The narration written under the explain model is found again.
    let (_, v) = get(&f.router, "/api/narration?kind=node&id=router_dispatch").await;
    assert!(v["narration"].is_object(), "{v}");
    let r = p.requests();
    assert_eq!(r.len(), 2);
    [
        (r[0].model.clone(), r[0].effort),
        (r[1].model.clone(), r[1].effort),
    ]
}

fn ollama(model: &str) -> Tuning {
    Tuning::new().with(
        "ollama",
        AgentTuning {
            other: Choice {
                model: Some(model.into()),
                effort: None,
            },
            ..AgentTuning::default()
        },
    )
}

#[tokio::test]
async fn the_configured_ollama_model_reaches_only_ollama_requests() {
    let llama = (Some("llama3.2".to_owned()), None);
    assert_eq!(
        asked("ollama", ollama("llama3.2")).await,
        [llama.clone(), llama]
    );
    assert_eq!(
        asked("ollama", Tuning::new()).await,
        [(None, None), (None, None)]
    );
    assert_eq!(
        asked("claude-code", ollama("llama3.2")).await[0],
        (None, None)
    );
}

#[tokio::test]
async fn explanations_ask_claude_code_for_a_fast_model_unless_the_config_names_one() {
    // Nothing set: a question keeps the developer's model, an explanation is fast.
    assert_eq!(
        asked("claude-code", Tuning::new()).await,
        [(None, None), (Some("sonnet".into()), Some(Effort::Low))]
    );
    let set = Tuning::new().with(
        "claude-code",
        AgentTuning {
            other: Choice {
                model: Some("sonnet".into()),
                effort: Some(Effort::High),
            },
            explain: Choice {
                model: Some("opus".into()),
                effort: Some(Effort::Medium),
            },
        },
    );
    assert_eq!(
        asked("claude-code", set).await,
        [
            (Some("sonnet".into()), Some(Effort::High)),
            (Some("opus".into()), Some(Effort::Medium))
        ]
    );
}
