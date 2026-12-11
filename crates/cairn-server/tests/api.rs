mod common;

use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use axum::http::{StatusCode, header};
use cairn_core::api::Event;
use cairn_server::app;
use common::*;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

async fn ok(router: &axum::Router, path: &str, schema: &str) -> Value {
    let (s, v) = get(router, path).await;
    assert_eq!(s, StatusCode::OK, "{path}: {v}");
    validate(schema, &v);
    v
}

async fn fails(router: &axum::Router, path: &str, status: StatusCode, code: &str) {
    let (s, v) = get(router, path).await;
    assert_eq!(s, status, "{path}: {v}");
    validate("ErrorBody", &v);
    assert_eq!(v["code"], code);
}

#[tokio::test]
async fn m1_endpoints_match_the_spec() {
    let f = fixture(vec![]);
    let r = &f.router;

    let repo = ok(r, "/api/repo", "RepoSummary").await;
    assert_eq!(repo["name"], "rust-notes");
    assert_eq!(repo["stats"]["files"], 7);
    assert!(
        repo["entry_points"]
            .as_array()
            .unwrap()
            .contains(&"main_main".into())
    );
    assert!(!repo["hubs"].as_array().unwrap().is_empty());
    // enrichment ran: main is a function with a signature and a span
    let main = repo["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "main_main")
        .unwrap();
    assert_eq!(main["kind"], "function");
    assert!(main["span"]["end"].as_u64() > main["span"]["start"].as_u64());

    let root_id = repo["root"].as_str().unwrap();
    let h = ok(r, "/api/hierarchy", "HierarchyView").await;
    assert_eq!(h["item"]["id"], root_id);
    assert!(
        h["item"]["counts"].as_array().is_some_and(|c| c
            .iter()
            .any(|n| n["category"] == "code" && n["files"].as_u64() > Some(0))),
        "the root carries category counts: {h}"
    );
    let child = h["children"][0]["id"].as_str().unwrap();
    let uri = format!("/api/hierarchy?id={}", child.replace(':', "%3A"));
    ok(r, &uri, "HierarchyView").await;

    let n = ok(r, "/api/node?id=router_dispatch", "NodeDetail").await;
    assert_eq!(n["node"]["kind"], "function");
    assert_eq!(n["ancestors"][0]["id"], root_id);
    let ext = ok(r, "/api/node?id=std_string", "NodeDetail").await;
    assert_eq!(ext["ancestors"], serde_json::json!([]));

    let src = ok(
        r,
        "/api/source?file=src/validate.rs&start=1&end=3",
        "SourceSlice",
    )
    .await;
    assert_eq!(src["span"]["end"], 3);
    ok(r, "/api/source?file=src/validate.rs", "SourceSlice").await;

    let s = ok(r, "/api/search?q=dispatch", "SearchResults").await;
    assert_eq!(s["nodes"][0]["id"], "router_dispatch");
    let s = ok(r, "/api/search?q=dispatch&kind=struct", "SearchResults").await;
    assert_eq!(s["nodes"], serde_json::json!([]));
    let s = ok(
        r,
        "/api/search?q=dispatch&kind=function&limit=1",
        "SearchResults",
    )
    .await;
    assert_eq!(s["nodes"].as_array().unwrap().len(), 1);

    let nb = ok(
        r,
        "/api/neighbours?id=router_dispatch&direction=out&relation=calls",
        "Subgraph",
    )
    .await;
    assert_eq!(nb["edges"].as_array().unwrap().len(), 1);
    ok(r, "/api/neighbours?id=router_dispatch", "Subgraph").await;

    let t = ok(
        r,
        "/api/trace?from=main_main&to=validate_check_title",
        "Trace",
    )
    .await;
    assert_eq!(t["edges"].as_array().unwrap().len(), 6);
    let none = ok(
        r,
        "/api/trace?from=validate_check_title&to=main_main",
        "Trace",
    )
    .await;
    assert_eq!(none["nodes"], serde_json::json!([]));
    ok(
        r,
        "/api/trace?from=validate_check_title&to=main_main&directed=false",
        "Trace",
    )
    .await;
}

#[tokio::test]
async fn bad_requests_and_unknown_ids() {
    let f = fixture(vec![]);
    let r = &f.router;
    fails(r, "/api/node?id=nope", StatusCode::NOT_FOUND, "not_found").await;
    fails(r, "/api/node", StatusCode::BAD_REQUEST, "invalid_request").await;
    fails(
        r,
        "/api/hierarchy?id=nope",
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    fails(
        r,
        "/api/neighbours?id=nope",
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    fails(
        r,
        "/api/neighbours?id=main_main&direction=sideways",
        StatusCode::BAD_REQUEST,
        "invalid_request",
    )
    .await;
    fails(
        r,
        "/api/trace?from=main_main&to=nope",
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    fails(
        r,
        "/api/search?q=",
        StatusCode::BAD_REQUEST,
        "invalid_request",
    )
    .await;
    fails(
        r,
        "/api/search?q=a&limit=101",
        StatusCode::BAD_REQUEST,
        "invalid_request",
    )
    .await;
    fails(
        r,
        "/api/search?q=a&kind=bogus",
        StatusCode::BAD_REQUEST,
        "invalid_request",
    )
    .await;
    fails(r, "/api/nothing", StatusCode::NOT_FOUND, "not_found").await;
    fails(
        r,
        "/api/source?file=src/validate.rs&start=999",
        StatusCode::BAD_REQUEST,
        "invalid_request",
    )
    .await;
    fails(
        r,
        "/api/source?file=src/validate.rs&start=5&end=2",
        StatusCode::BAD_REQUEST,
        "invalid_request",
    )
    .await;
    fails(
        r,
        "/api/source?file=src/validate.rs&start=0",
        StatusCode::BAD_REQUEST,
        "invalid_request",
    )
    .await;
}

#[tokio::test]
async fn token_and_host_are_required() {
    let f = fixture(vec![]);
    let r = &f.router;
    let host = format!("127.0.0.1:{PORT}");
    let cases = [
        ("/api/repo".to_owned(), Some(host.clone())),
        ("/wrong/api/repo".to_owned(), Some(host.clone())),
        (format!("/{TOKEN}x/api/repo"), Some(host.clone())),
        ("/".to_owned(), Some(host.clone())),
        (
            format!("/{TOKEN}/api/repo"),
            Some("evil.example:4242".into()),
        ),
        (format!("/{TOKEN}/api/repo"), Some("127.0.0.1:1".into())),
        (format!("/{TOKEN}/api/repo"), None),
        (format!("/{TOKEN}"), Some("evil.example".into())),
    ];
    for (uri, h) in cases {
        let (s, headers, body) = send(r, &uri, h.as_deref()).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{uri} {h:?}");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        let v: Value = serde_json::from_slice(&body).unwrap();
        validate("ErrorBody", &v);
        assert_eq!(v["code"], "unauthorized");
    }
    // localhost is also the server's own name
    let (s, headers, _) = send(
        r,
        &format!("/{TOKEN}/api/repo"),
        Some(&format!("localhost:{PORT}")),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
}

#[tokio::test]
async fn token_without_slash_redirects_and_ui_is_served() {
    let f = fixture(vec![]);
    let host = format!("127.0.0.1:{PORT}");
    let (s, h, _) = send(&f.router, &format!("/{TOKEN}"), Some(&host)).await;
    assert!(s.is_redirection());
    assert_eq!(h[header::LOCATION], format!("/{TOKEN}/").as_str());
    assert_eq!(h[header::REFERRER_POLICY], "no-referrer");
    let (s, h, body) = send(&f.router, &format!("/{TOKEN}/"), Some(&host)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert!(String::from_utf8_lossy(&body).contains("<"));
    let (s, ..) = send(
        &f.router,
        &format!("/{TOKEN}/assets/missing.js"),
        Some(&host),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn events_stream_carries_the_broadcast() {
    let f = fixture(vec![]);
    let host = format!("127.0.0.1:{PORT}");
    let req = axum::http::Request::get(format!("/{TOKEN}/api/events"))
        .header(header::HOST, host)
        .body(axum::body::Body::empty())
        .unwrap();
    let res = tower::ServiceExt::oneshot(f.router.clone(), req)
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let mut body = res.into_body();
    f.state
        .events()
        .send(Event::UpdateStarted {
            files: vec!["src/router.rs".into()],
        })
        .unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(text.contains("event: update_started"), "{text}");
    let data = text.lines().find_map(|l| l.strip_prefix("data: ")).unwrap();
    validate("Event", &serde_json::from_str(data).unwrap());
}

#[tokio::test]
async fn replace_snapshot_is_served_at_once() {
    let f = fixture(vec![]);
    let graph = cairn_graph::load::parse_graph(
        graph_json(vec![serde_json::json!({"id":"extra","label":"extra","source_file":"src/app.rs","source_location":"L1"})])
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    f.state
        .replace_snapshot(cairn_server::Snapshot::build(&f.root, graph).unwrap());
    let (s, _) = get(&f.router, "/api/node?id=extra").await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn bind_serves_over_tcp_on_loopback() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let f = fixture(vec![]);
    let running = cairn_server::bind(
        cairn_server::ServeConfig {
            port: None,
            token: None,
            dev_proxy: None,
        },
        f.state.clone(),
    )
    .await
    .unwrap();
    assert!(running.token.len() >= 22);
    assert!(running.url.starts_with("http://127.0.0.1:"));
    assert!(running.url.ends_with(&format!("/{}/", running.token)));
    let (port, token) = (running.port, running.token.clone());
    tokio::spawn(running.serve());
    for (path, want) in [
        (format!("/{token}/api/repo"), "200"),
        ("/nope/api/repo".to_owned(), "401"),
    ] {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        s.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        assert!(out.starts_with(&format!("HTTP/1.1 {want}")), "{out}");
    }
}

#[tokio::test]
async fn bad_tokens_are_refused() {
    let f = fixture(vec![]);
    for t in ["", "a/b", "a b", "é"] {
        let r = cairn_server::bind(
            cairn_server::ServeConfig {
                port: None,
                token: Some(t.into()),
                dev_proxy: None,
            },
            f.state.clone(),
        )
        .await;
        assert!(r.is_err(), "{t:?}");
    }
}

#[tokio::test]
async fn wrong_methods_answer_with_an_error_body() {
    let f = fixture(vec![]);
    for uri in [format!("/{TOKEN}/api/repo"), format!("/{TOKEN}/index.html")] {
        let req = Request::post(&uri)
            .header(header::HOST, format!("127.0.0.1:{PORT}"))
            .body(Body::empty())
            .unwrap();
        let res = f.router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED, "{uri}");
        let body = http_body_util::BodyExt::collect(res.into_body())
            .await
            .unwrap()
            .to_bytes();
        validate("ErrorBody", &serde_json::from_slice(&body).unwrap());
    }
}

#[tokio::test]
async fn app_refuses_a_bad_token_and_port_80_takes_a_bare_host() {
    let f = fixture(vec![]);
    for t in ["", "a/b", "é"] {
        assert!(app(f.state.clone(), t, PORT, None).is_err(), "{t:?}");
    }
    let r = app(f.state.clone(), TOKEN, 80, None).unwrap();
    for host in ["127.0.0.1", "localhost", "localhost:80"] {
        let (s, _, _) = send(&r, &format!("/{TOKEN}/api/repo"), Some(host)).await;
        assert_eq!(s, StatusCode::OK, "{host}");
    }
    // the bare name is not the server's own on any other port
    let (s, _, _) = send(&f.router, &format!("/{TOKEN}/api/repo"), Some("localhost")).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn dev_proxy_serves_vite_root_paths_without_cors_headers() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let up = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up_port = up.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut c, _) = up.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = c.read(&mut buf).await.unwrap();
                let first = String::from_utf8_lossy(&buf[..n])
                    .lines()
                    .next()
                    .unwrap()
                    .to_owned();
                let body = first.clone();
                let _ = c
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    let f = fixture(vec![]);
    let r = app(
        f.state.clone(),
        TOKEN,
        PORT,
        Some(format!("http://127.0.0.1:{up_port}")),
    )
    .unwrap();
    let host = format!("127.0.0.1:{PORT}");
    for (uri, want) in [
        ("/@vite/client", "GET /@vite/client "),
        ("/src/main.ts?t=1", "GET /src/main.ts?t=1 "),
        ("/node_modules/.vite/deps/x.js", "GET /node_modules/"),
        (&format!("/{TOKEN}/something"), "GET /something "),
    ] {
        let (s, h, b) = send(&r, uri, Some(&host)).await;
        assert_eq!(s, StatusCode::OK, "{uri}");
        assert!(String::from_utf8(b).unwrap().starts_with(want), "{uri}");
        assert!(
            h.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none(),
            "{uri}"
        );
    }
    // the Host check comes first, and the API is still the API
    let (s, _, _) = send(&r, "/@vite/client", Some("evil.example")).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = send(&r, "/other", Some(&host)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn nodes_and_areas_carry_grades_and_summaries() {
    let f = fixture(vec![]);
    let n = ok(&f.router, "/api/node?id=router_dispatch", "NodeDetail").await;
    let node = &n["node"];
    assert!(node["complexity"].is_string(), "{node}");
    assert!(node["summary"]["text"].is_string(), "{node}");
    assert!(
        ["doc_comment", "graph"].contains(&node["summary"]["source"].as_str().unwrap()),
        "{node}"
    );
    let snap = f.state.snapshot();
    let areas = snap.areas();
    assert!(areas.areas.iter().all(|a| a.summary.is_some()));
    assert!(areas.areas.iter().any(|a| a.complexity.is_some()));
}

/// A fixture's `main` is another program, not an entry point of this one
/// (#114), so Start here does not list it beside the real `main`.
#[tokio::test]
async fn a_fixture_main_is_not_an_entry_point() {
    let f = fixture(vec![serde_json::json!({
        "id": "fixtures_demo_main", "label": "main()", "file_type": "code",
        "source_file": "fixtures/demo/src/main.rs", "source_location": "L1", "community": 0,
    })]);
    let repo = ok(&f.router, "/api/repo", "RepoSummary").await;
    let entries = repo["entry_points"].as_array().unwrap();
    assert!(entries.contains(&"main_main".into()), "{entries:?}");
    assert!(
        !entries.contains(&"fixtures_demo_main".into()),
        "{entries:?}"
    );
}

/// In a workspace of several binaries, Start here lists the package's own
/// `src/main.rs` before a `src/bin/` helper whose path sorts first, and no
/// hub is a name with no file to open (#73).
#[tokio::test]
async fn the_programs_main_comes_first_and_hubs_have_files() {
    let mut json = graph_json(vec![
        serde_json::json!({
            "id": "aaa_helper_main", "label": "main()", "file_type": "code",
            "source_file": "crates/aaa/src/bin/helper.rs", "source_location": "L1", "community": 0,
        }),
        serde_json::json!({"id": "json", "label": "Json", "file_type": "code", "community": 0}),
    ]);
    let ids: Vec<String> = json["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["source_file"].is_string())
        .map(|n| n["id"].as_str().unwrap().to_owned())
        .collect();
    let links = json["links"].as_array_mut().unwrap();
    for id in &ids {
        links.push(serde_json::json!({
            "source": id, "target": "json", "relation": "uses",
            "confidence": "EXTRACTED", "confidence_score": 1.0, "weight": 1.0,
        }));
    }
    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path().join("rust-notes");
    copy_dir(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes"),
        &root,
    );
    let graph = cairn_graph::load::parse_graph(json.to_string().as_bytes()).unwrap();
    let snapshot = cairn_server::Snapshot::build(&root, graph).unwrap();
    let repo = snapshot.summary();
    let entries: Vec<&str> = repo.entry_points.iter().map(|n| n.as_str()).collect();
    assert_eq!(entries, ["main_main", "aaa_helper_main"]);
    assert!(!repo.hubs.is_empty());
    assert!(
        repo.hubs.iter().all(|h| h.as_str() != "json"),
        "{:?}",
        repo.hubs
    );
}
