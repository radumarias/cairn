#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use cairn_graph::load::parse_graph;
use cairn_server::{AppState, Snapshot, app};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

pub const TOKEN: &str = "test-token_0123456789";
pub const PORT: u16 = 4242;

pub struct Fixture {
    pub dir: TempDir,
    pub root: PathBuf,
    pub state: AppState,
    pub router: Router,
}

pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type().unwrap().is_dir() {
            copy_dir(&src, &dst);
        } else {
            fs::copy(&src, &dst).unwrap();
        }
    }
}

pub fn graph_json(extra_nodes: Vec<Value>) -> Value {
    let code = [
        ("main_main", "main()", "src/main.rs", 4),
        ("app_handle_request", "handle_request()", "src/app.rs", 7),
        ("router_dispatch", "dispatch()", "src/router.rs", 7),
        ("handler_create_note", "create_note()", "src/handler.rs", 6),
        ("service_create", ".create()", "src/service.rs", 15),
        ("store_save", ".save()", "src/store.rs", 26),
        (
            "validate_check_title",
            "check_title()",
            "src/validate.rs",
            6,
        ),
    ];
    let mut nodes: Vec<Value> = Vec::new();
    let mut links: Vec<Value> = Vec::new();
    for (id, label, file, line) in code {
        let stem = file.trim_start_matches("src/");
        nodes.push(
            json!({"id": format!("file_{stem}"), "label": stem, "source_file": file,
                          "source_location": "L1", "community": 0}),
        );
        nodes.push(json!({"id": id, "label": label, "source_file": file,
                          "source_location": format!("L{line}"), "community": 0}));
        links.push(
            json!({"source": format!("file_{stem}"), "target": id, "relation": "contains",
                          "confidence": "EXTRACTED", "confidence_score": 1.0}),
        );
    }
    nodes.push(json!({"id": "std_string", "label": "String", "source_file": "", "external": true}));
    nodes.extend(extra_nodes);
    for (a, b) in [
        ("main_main", "app_handle_request"),
        ("app_handle_request", "router_dispatch"),
        ("router_dispatch", "handler_create_note"),
        ("handler_create_note", "service_create"),
        ("service_create", "store_save"),
        ("store_save", "validate_check_title"),
    ] {
        links.push(json!({"source": a, "target": b, "relation": "calls", "confidence": "EXTRACTED",
                          "confidence_score": 1.0, "source_file": "src/main.rs", "source_location": "L5"}));
    }
    links.push(
        json!({"source": "app_handle_request", "target": "std_string", "relation": "references",
                      "confidence": "INFERRED", "confidence_score": 0.5}),
    );
    json!({"directed": true, "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
           "nodes": nodes, "links": links})
}

/// A copy of the rust-notes fixture in a temp dir, served with a graph over it.
pub fn fixture(extra_nodes: Vec<Value>) -> Fixture {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("rust-notes");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes"),
        &root,
    );
    let graph = parse_graph(graph_json(extra_nodes).to_string().as_bytes()).unwrap();
    let snapshot = Snapshot::build(&root, graph).unwrap();
    let state = AppState::new(root.clone(), snapshot);
    let router = app(state.clone(), TOKEN, PORT, None).unwrap();
    Fixture {
        dir,
        root,
        state,
        router,
    }
}

pub async fn send(
    router: &Router,
    uri: &str,
    host: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::get(uri);
    if let Some(h) = host {
        req = req.header(header::HOST, h);
    }
    let res = router
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes().to_vec();
    (parts.status, parts.headers, bytes)
}

/// GET with the right token and host.
pub async fn get(router: &Router, path: &str) -> (StatusCode, Value) {
    let (s, _, b) = send(
        router,
        &format!("/{TOKEN}{path}"),
        Some(&format!("127.0.0.1:{PORT}")),
    )
    .await;
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

pub fn spec() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api/openapi.yaml");
    serde_yaml_ng::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// Checks `instance` against `#/components/schemas/<name>`; panics with the violations.
pub fn validate(name: &str, instance: &Value) {
    let spec = spec();
    let root = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$ref": format!("#/components/schemas/{name}"),
        "components": {"schemas": spec["components"]["schemas"]},
    });
    let v = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .build(&root)
        .unwrap();
    let errors: Vec<String> = v
        .iter_errors(instance)
        .map(|e| format!("at `{}`: {e}", e.instance_path()))
        .collect();
    assert!(
        errors.is_empty(),
        "{name} does not match the spec: {errors:?}\n{instance}"
    );
}
