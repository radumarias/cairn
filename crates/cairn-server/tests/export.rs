mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use cairn_core::api::GraphExport;
use common::*;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn export(f: &Fixture, body: &str) -> (StatusCode, Value) {
    let req = Request::post(format!("/{TOKEN}/api/export"))
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let res = f.router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn empty() -> Value {
    json!({"kinds": [], "categories": [], "complexities": [], "areas": [], "confidences": []})
}

#[tokio::test]
async fn export_keeps_everything_and_round_trips() {
    let f = fixture(vec![]);
    let (s, v) = export(&f, &empty().to_string()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    validate("GraphExport", &v);
    let back: GraphExport = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(back.name, "rust-notes");
    assert_eq!(back.nodes.len(), f.state.snapshot().graph().node_count());
    assert_eq!(back.edges.len(), f.state.snapshot().graph().edge_count());
    assert_eq!(serde_json::to_value(&back).unwrap(), v);
}

#[tokio::test]
async fn export_filters_nodes_and_edges() {
    let f = fixture(vec![]);
    let mut filter = empty();
    filter["kinds"] = json!(["function"]);
    filter["confidences"] = json!(["EXTRACTED"]);
    let (s, v) = export(&f, &filter.to_string()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    validate("GraphExport", &v);
    let nodes = v["nodes"].as_array().unwrap();
    assert!(!nodes.is_empty());
    assert!(nodes.iter().all(|n| n["kind"] == "function"));
    let ids: Vec<&str> = nodes.iter().map(|n| n["id"].as_str().unwrap()).collect();
    let edges = v["edges"].as_array().unwrap();
    assert!(!edges.is_empty());
    for e in edges {
        assert_eq!(e["confidence"], "EXTRACTED");
        assert!(ids.contains(&e["source"].as_str().unwrap()));
        assert!(ids.contains(&e["target"].as_str().unwrap()));
    }

    // a filter that keeps nothing
    let mut none = empty();
    none["complexities"] = json!(["complex"]);
    none["areas"] = json!(["no-such-area"]);
    let (s, v) = export(&f, &none.to_string()).await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["nodes"].as_array().unwrap().is_empty());
    assert!(v["edges"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn export_refuses_a_misspelt_filter() {
    let f = fixture(vec![]);
    let (s, v) = export(&f, r#"{"kind": ["function"]}"#).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    validate("ErrorBody", &v);
    assert_eq!(v["code"], "invalid_request");
}

#[tokio::test]
async fn each_list_filters_on_its_own() {
    let f = fixture(vec![]);
    let total = f.state.snapshot().graph().node_count();

    // Every fixture node is code: all of them pass, and any other category keeps none.
    let mut code = empty();
    code["categories"] = json!(["code"]);
    let (_, v) = export(&f, &code.to_string()).await;
    assert_eq!(v["nodes"].as_array().unwrap().len(), total);
    let mut docs = empty();
    docs["categories"] = json!(["docs"]);
    let (_, v) = export(&f, &docs.to_string()).await;
    assert!(v["nodes"].as_array().unwrap().is_empty());

    // An unknown area keeps nothing, however the other lists read.
    let mut area = empty();
    area["areas"] = json!(["no-such-area"]);
    let (_, v) = export(&f, &area.to_string()).await;
    assert!(v["nodes"].as_array().unwrap().is_empty());

    // Only the ungraded nodes fail a complexity list; an empty list keeps them.
    let mut cx = empty();
    cx["complexities"] = json!(["simple", "moderate", "complex"]);
    let (_, v) = export(&f, &cx.to_string()).await;
    assert!(v["nodes"].as_array().unwrap().len() < total);
}
