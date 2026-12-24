mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::*;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn post(router: &Router, path: &str, body: &Value) -> (StatusCode, Value) {
    let request = Request::post(format!("/{TOKEN}{path}"))
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn the_trail_is_made_from_the_graph_and_starts_no_agent() {
    let f = fixture(vec![]);
    let (status, trail) = get(&f.router, "/api/trail").await;
    assert_eq!(status, StatusCode::OK);
    validate("Trail", &trail);
    assert_eq!(trail["author"], "graph");
    assert_eq!(trail["problems"], json!([]));
    let request = trail["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "g-request")
        .expect("the chapter that follows a request");
    assert_eq!(request["stops"][0]["title"], "It starts in `main`");
    let (_, again) = get(&f.router, "/api/trail").await;
    assert_eq!(trail, again);
}

#[tokio::test]
async fn a_new_graph_gives_a_new_trail() {
    let f = fixture(vec![]);
    let (_, before) = get(&f.router, "/api/trail").await;
    let mut graph = graph_json(vec![]);
    for node in graph["nodes"].as_array_mut().unwrap() {
        if node["label"] == "check_title()" {
            node["label"] = json!("check_it()");
        }
    }
    let graph = cairn_graph::load::parse_graph(graph.to_string().as_bytes()).unwrap();
    f.state
        .replace_snapshot(cairn_server::Snapshot::build(&f.root, graph).unwrap());
    let (_, after) = get(&f.router, "/api/trail").await;
    assert!(before.to_string().contains("down to `check_title`"));
    assert!(after.to_string().contains("down to `check_it`"));
}

#[tokio::test]
async fn the_place_of_the_reader_is_kept_in_the_store() {
    let f = fixture(vec![]);
    let path = "/api/trail/progress";
    let (status, beginning) = get(&f.router, path).await;
    assert_eq!(status, StatusCode::OK);
    validate("TrailProgress", &beginning);
    assert_eq!(beginning["read"], json!([]));
    assert_eq!(beginning["depth"], "learn");

    let place = json!({
        "read": ["g-request-main", "gone"],
        "answers": [{"stop": "g-request-main", "right": true, "first_try": false, "tries": 2}],
        "notes": [{"chapter": "g-request", "text": "It goes down, then up.", "points": [0]}],
        "last": "g-request-main", "route": null, "depth": "deep"
    });
    let (status, kept) = post(&f.router, path, &place).await;
    assert_eq!((status, &kept), (StatusCode::OK, &place));
    validate("TrailProgress", &kept);
    assert_eq!(get(&f.router, path).await.1, place);

    let (status, error) = post(&f.router, path, &json!({"read": "everything"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    validate("ErrorBody", &error);
    assert_eq!(get(&f.router, path).await.1, place, "nothing was lost");
}

/// Cairn stores no credential, not even in a note (R3).
#[tokio::test]
async fn a_note_with_a_password_in_it_is_refused() {
    let f = fixture(vec![]);
    let note =
        json!({"chapter": "g-request", "text": "log in with password=hunter2", "points": []});
    let place = json!({
        "read": [], "answers": [], "notes": [note],
        "last": null, "route": null, "depth": "learn"
    });
    let (status, error) = post(&f.router, "/api/trail/progress", &place).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    validate("ErrorBody", &error);
    let (_, kept) = get(&f.router, "/api/trail/progress").await;
    assert_eq!(kept["notes"], json!([]));
}
