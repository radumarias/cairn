//! The paths, checkpoint and progress endpoints, checked against the spec.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use cairn_graph::load::parse_graph;
use cairn_server::Snapshot;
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

/// The first step, over all paths, that has a checkpoint.
async fn step_with_checkpoint(f: &Fixture) -> Value {
    let (_, v) = get(&f.router, "/api/paths").await;
    v["paths"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["steps"].as_array().unwrap().clone())
        .find(|s| !s["checkpoint"].is_null())
        .expect("some step has a checkpoint")
}

#[tokio::test]
async fn list_paths_matches_the_spec_and_has_checkpoints() {
    let f = fixture(vec![]);
    let (s, v) = get(&f.router, "/api/paths").await;
    assert_eq!(s, 200, "{v}");
    validate("PathList", &v);
    let paths = v["paths"].as_array().unwrap();
    assert!(!paths.is_empty());
    let ids: Vec<_> = paths.iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(ids[0], "orientation");
    step_with_checkpoint(&f).await;
}

#[tokio::test]
async fn get_path_names_its_nodes_once_and_unknown_is_not_found() {
    let f = fixture(vec![]);
    let (s, v) = get(&f.router, "/api/path?id=orientation").await;
    assert_eq!(s, 200, "{v}");
    validate("PathView", &v);
    let ids: Vec<_> = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    let mut dedup = ids.clone();
    dedup.sort_unstable();
    dedup.dedup();
    assert_eq!(ids.len(), dedup.len());

    let (s, v) = get(&f.router, "/api/path?id=nope").await;
    assert_eq!(s, 404, "{v}");
    validate("ErrorBody", &v);
    let (s, v) = get(&f.router, "/api/path").await;
    assert_eq!(s, 400, "{v}");
}

#[tokio::test]
async fn a_checkpoint_is_graded_by_the_server_and_recorded() {
    let f = fixture(vec![]);
    let step = step_with_checkpoint(&f).await;
    let id = step["id"].as_str().unwrap();
    let expected = step["checkpoint"]["expected"].clone();

    let wrong: Vec<&str> = step["checkpoint"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| !expected.as_array().unwrap().contains(c))
        .map(|c| c.as_str().unwrap())
        .collect();
    let (s, v) = post(&f, "/api/checkpoint", &json!({"step": id, "answer": wrong})).await;
    assert_eq!(s, 200, "{v}");
    validate("CheckpointResult", &v);
    assert_eq!(v["correct"], false);
    assert_eq!(v["expected"], expected);
    let (_, p) = get(&f.router, "/api/progress").await;
    assert_eq!(p["progress"][0]["state"], "failed");

    let (s, v) = post(
        &f,
        "/api/checkpoint",
        &json!({"step": id, "answer": expected}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["correct"], true);
    let (_, p) = get(&f.router, "/api/progress").await;
    assert_eq!(p["progress"][0]["state"], "passed");
}

#[tokio::test]
async fn checkpoint_errors() {
    let f = fixture(vec![]);
    let (s, v) = post(
        &f,
        "/api/checkpoint",
        &json!({"step": "nope", "answer": []}),
    )
    .await;
    assert_eq!(s, 404, "{v}");
    let (s, v) = post(&f, "/api/checkpoint", &json!({"answer": []})).await;
    assert_eq!(s, 400, "{v}");
    validate("ErrorBody", &v);
}

#[tokio::test]
async fn progress_is_empty_then_read_then_stale_after_the_code_changes() {
    let f = fixture(vec![]);
    let (s, v) = get(&f.router, "/api/progress").await;
    assert_eq!(s, 200, "{v}");
    validate("ProgressReport", &v);
    assert_eq!(v["progress"], json!([]));
    let cov = v["coverage"].as_array().unwrap();
    assert!(!cov.is_empty());
    assert!(cov.iter().all(|c| c["read"] == 0 && c["stale"] == 0));

    let (_, paths) = get(&f.router, "/api/paths").await;
    let step = paths["paths"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["steps"].as_array().unwrap())
        .find(|s| !s["source"].is_null())
        .expect("a step with source");
    let (s, v) = post(&f, "/api/progress", &json!({"step": step["id"]})).await;
    assert_eq!(s, 200, "{v}");
    validate("Progress", &v);
    assert_eq!(v["state"], "read");
    assert_eq!(v["learner"], "local");

    let (_, v) = get(&f.router, "/api/progress").await;
    validate("ProgressReport", &v);
    assert_eq!(v["progress"].as_array().unwrap().len(), 1);
    assert!(
        v["coverage"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["read"].as_u64() > Some(0))
    );

    // Change the body of every function, then swap in a fresh snapshot.
    for e in std::fs::read_dir(f.root.join("src")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, text.replace('{', "{ let _changed = 1;")).unwrap();
    }
    let graph = parse_graph(graph_json(vec![]).to_string().as_bytes()).unwrap();
    f.state
        .replace_snapshot(Snapshot::build(&f.root, graph).unwrap());
    let (_, v) = get(&f.router, "/api/progress").await;
    validate("ProgressReport", &v);
    let states: Vec<_> = v["progress"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["state"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(states, ["stale"]);
    for c in v["coverage"].as_array().unwrap() {
        assert_eq!(c["read"], 0, "{c}");
        assert!(c["stale"].as_u64().unwrap() <= c["size"].as_u64().unwrap());
    }
    assert!(
        v["coverage"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["stale"].as_u64() > Some(0))
    );
}

#[tokio::test]
async fn mark_progress_errors() {
    let f = fixture(vec![]);
    let (s, _) = post(&f, "/api/progress", &json!({"step": "nope"})).await;
    assert_eq!(s, 404);
    let (s, _) = post(&f, "/api/progress", &json!({})).await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn unknown_body_field_and_step_without_checkpoint() {
    let f = fixture(vec![]);
    let (s, _) = post(&f, "/api/progress", &json!({"step": "x", "extra": 1})).await;
    assert_eq!(s, 400);
    let (_, v) = get(&f.router, "/api/paths").await;
    let bare = v["paths"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["steps"].as_array().unwrap())
        .find(|s| s["checkpoint"].is_null());
    if let Some(step) = bare {
        let (s, v) = post(
            &f,
            "/api/checkpoint",
            &json!({"step": step["id"], "answer": []}),
        )
        .await;
        assert_eq!(s, 404, "{v}");
    }
}
