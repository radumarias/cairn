//! Onboarding plans served as paths, checked against the spec. The server is
//! built over a temporary copy of the Rust fixture; no agent, no network.

mod common;

use std::fs;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use cairn_agent::{Provider, ScriptedProvider};
use cairn_graph::load::parse_graph;
use cairn_server::Snapshot;
use cairn_server::routes::agents::use_provider;
use cairn_server::routes::paths::{Reads, plan_fingerprint};
use common::*;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PLAN: &str = r#"format = 1
title = "Backend onboarding"

[[step]]
id = "welcome"
title = "Welcome"
note = "Start here."

[[step]]
include = "orientation"

[[step]]
id = "save"
title = "Where a note is saved"
file = "src/store.rs"
symbol = "save"
note = "The one write path."
"#;

fn add_plan(f: &Fixture, name: &str, text: &str) {
    let dir = f.root.join(".cairn/plans");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{name}.toml")), text).unwrap();
}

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

async fn paths(f: &Fixture) -> Vec<Value> {
    let (s, v) = get(&f.router, "/api/paths").await;
    assert_eq!(s, 200, "{v}");
    validate("PathList", &v);
    v["paths"].as_array().unwrap().clone()
}

fn step<'a>(path: &'a Value, id: &str) -> &'a Value {
    path["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no step {id} in {path}"))
}

#[tokio::test]
async fn a_plan_is_listed_first_and_played() {
    let f = fixture(vec![]);
    let before = paths(&f).await;
    add_plan(&f, "backend", PLAN);
    let list = paths(&f).await;
    assert_eq!(list[0]["id"], "plan:backend");
    assert_eq!(list[0]["kind"], "plan");
    assert_eq!(list.len(), before.len() + 1);
    assert_eq!(&list[1..], &before[..]);

    let (s, v) = get(&f.router, "/api/path?id=plan:backend").await;
    assert_eq!(s, 200, "{v}");
    validate("PathView", &v);
    let save = step(&v["path"], "plan:backend/save");
    assert_eq!(save["focus"], json!(["store_save"]));
    let ids: Vec<_> = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| &n["id"])
        .collect();
    assert!(ids.contains(&&json!("store_save")));
}

#[tokio::test]
async fn progress_on_own_and_included_steps_and_a_graded_checkpoint() {
    let f = fixture(vec![]);
    add_plan(&f, "backend", PLAN);
    let list = paths(&f).await;
    let plan = &list[0];
    let own = step(plan, "plan:backend/save");
    let (s, v) = post(&f, "/api/progress", &json!({"step": own["id"]})).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["state"], "read");

    let included = plan["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| !s["id"].as_str().unwrap().starts_with("plan:"))
        .unwrap();
    let (s, v) = post(&f, "/api/progress", &json!({"step": included["id"]})).await;
    assert_eq!(s, 200, "{v}");
    let (_, rep) = get(&f.router, "/api/progress").await;
    validate("ProgressReport", &rep);
    assert_eq!(rep["progress"].as_array().unwrap().len(), 2);
    // Read in its generated path too: the same id.
    let orientation = list.iter().find(|p| p["id"] == "orientation").unwrap();
    assert!(
        orientation["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == included["id"])
    );

    let cp = &own["checkpoint"];
    assert!(cp.is_object(), "a symbol step has a checkpoint: {own}");
    let (s, v) = post(
        &f,
        "/api/checkpoint",
        &json!({"step": own["id"], "answer": cp["expected"]}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["correct"], true);
}

#[tokio::test]
async fn a_source_change_makes_a_plan_step_stale() {
    let f = fixture(vec![]);
    add_plan(&f, "backend", PLAN);
    let own = step(&paths(&f).await[0], "plan:backend/save").clone();
    post(&f, "/api/progress", &json!({"step": own["id"]})).await;
    for e in fs::read_dir(f.root.join("src")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rs") {
            let text = fs::read_to_string(&p).unwrap();
            fs::write(&p, text.replace('{', "{ let _changed = 1;")).unwrap();
        }
    }
    let graph = parse_graph(graph_json(vec![]).to_string().as_bytes()).unwrap();
    f.state
        .replace_snapshot(Snapshot::build(&f.root, graph).unwrap());
    let (_, v) = get(&f.router, "/api/progress").await;
    let state = v["progress"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["step"] == own["id"])
        .map(|p| p["state"].clone());
    assert_eq!(state, Some(json!("stale")), "{v}");
}

#[tokio::test]
async fn an_edit_shows_on_the_next_request_even_with_the_same_size_and_mtime() {
    let f = fixture(vec![]);
    add_plan(&f, "backend", PLAN);
    assert_eq!(paths(&f).await[0]["title"], "Backend onboarding");
    let file = f.root.join(".cairn/plans/backend.toml");
    let mtime = fs::metadata(&file).unwrap().modified().unwrap();
    let edited = PLAN.replace("Backend onboarding", "Backend onboardinG");
    assert_eq!(edited.len(), PLAN.len());
    fs::write(&file, edited).unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    assert_eq!(paths(&f).await[0]["title"], "Backend onboardinG");
}

#[tokio::test]
async fn an_unreadable_plan_is_listed_with_a_problem_and_the_rest_is_served() {
    let f = fixture(vec![]);
    let before = paths(&f).await;
    add_plan(&f, "a-broken", "this is = not [toml");
    add_plan(&f, "b-fine", PLAN);
    let list = paths(&f).await;
    assert_eq!(list[0]["id"], "plan:a-broken");
    assert_eq!(list[0]["steps"], json!([]));
    assert_eq!(list[0]["problems"][0]["kind"], "unreadable");
    assert_eq!(list[1]["id"], "plan:b-fine");
    assert_eq!(&list[2..], &before[..]);
}

#[tokio::test]
async fn no_plans_directory_changes_nothing() {
    let f = fixture(vec![]);
    let list = paths(&f).await;
    assert_eq!(list[0]["id"], "orientation");
    assert!(list.iter().all(|p| p["kind"] != "plan"));
}

#[test]
fn the_fingerprint_reads_at_most_64_files_and_never_past_256_kib() {
    let dir = tempfile::tempdir().unwrap();
    let plans = dir.path().join(".cairn/plans");
    fs::create_dir_all(&plans).unwrap();
    fs::write(plans.join("big.toml"), vec![b'#'; 300 * 1024]).unwrap();
    for i in 0..900 {
        fs::write(plans.join(format!("p{i:04}.toml")), "format = 1\n").unwrap();
    }
    // 901 plan files: within the 1,000-entry limit, 64 read.
    let mut reads = Reads::default();
    plan_fingerprint(dir.path(), &mut reads);
    assert!(reads.files <= 64, "{reads:?}");
    assert!(reads.largest <= 256 * 1024, "{reads:?}");

    // 2,000 files: the directory is not listed further, nothing is read.
    for i in 900..2000 {
        fs::write(plans.join(format!("p{i:04}.toml")), "x").unwrap();
    }
    let mut reads = Reads::default();
    plan_fingerprint(dir.path(), &mut reads);
    assert_eq!(reads, Reads::default());

    // Only the big file: listed, size only.
    let dir = tempfile::tempdir().unwrap();
    let plans = dir.path().join(".cairn/plans");
    fs::create_dir_all(&plans).unwrap();
    fs::write(plans.join("big.toml"), vec![b'#'; 300 * 1024]).unwrap();
    let mut reads = Reads::default();
    plan_fingerprint(dir.path(), &mut reads);
    assert_eq!(reads, Reads::default());
}

#[tokio::test]
async fn a_note_only_step_is_narrated_with_no_agent_call() {
    let f = fixture(vec![]);
    add_plan(&f, "backend", PLAN);
    let agent = Arc::new(ScriptedProvider::new(std::iter::empty()).with_id("claude-code"));
    use_provider(&f.root, Some(agent.clone() as Arc<dyn Provider>));
    let (s, v) = post(
        &f,
        "/api/narration",
        &json!({"kind": "step", "id": "plan:backend/welcome"}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    validate("NarrationView", &v);
    assert!(v["narration"].is_null());
    assert!(agent.requests().is_empty());
}
