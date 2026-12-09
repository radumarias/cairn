//! `getDomains` reads the kept view and never starts an agent.

mod common;

use cairn_narrate::domain::{self, KEPT_FORMAT, Kept, PROMPT_VERSION};
use common::*;
use serde_json::{Value, json};

fn answer() -> Value {
    json!({
        "domains": [
            {"key": "requests", "name": "Requests", "summary": "Turns a line into a call.",
             "entities": ["app_handle_request", "router_dispatch", "std_string", "made_up"]},
            {"key": "notes", "name": "Notes", "summary": "Creates notes and keeps them.",
             "entities": ["service_create", "store_save"]}
        ],
        "flows": [{"name": "Create a note", "steps": [
            {"text": "The request reaches the router.", "domain": "requests", "cites": ["app_handle_request"]},
            {"text": "The service creates the note.", "domain": "notes", "cites": ["service_create", "made_up"]},
            {"text": "The store saves it.", "domain": "notes", "cites": ["store_save"]}
        ]}]
    })
}

fn kept(f: &Fixture, graph_hash: Option<&str>) -> Kept {
    let snap = f.state.snapshot();
    let citeable = |id: &cairn_core::NodeId| {
        snap.node(id)
            .is_some_and(|n| n.kind != cairn_core::NodeKind::External)
    };
    let v = domain::validate(&answer(), &citeable);
    Kept {
        format: KEPT_FORMAT,
        graph_hash: graph_hash.map_or_else(|| domain::graph_hash(snap.graph()), str::to_owned),
        prompt_version: PROMPT_VERSION.into(),
        provider: "scripted".into(),
        domains: v.domains,
        flows: v.flows,
    }
}

#[tokio::test]
async fn nothing_kept_is_agent_required_and_nothing_is_written() {
    let f = fixture(vec![]);
    let (s, v) = get(&f.router, "/api/domains").await;
    assert_eq!(s, 200, "{v}");
    validate("DomainView", &v);
    assert_eq!(
        v,
        json!({"status": "agent_required", "domains": [], "flows": [], "nodes": []})
    );
    assert!(!f.root.join(".cairn/cache").exists());
}

#[tokio::test]
async fn a_view_kept_for_this_graph_is_ready_and_names_its_nodes() {
    let f = fixture(vec![]);
    kept(&f, None).save(&f.root).unwrap();
    let (s, v) = get(&f.router, "/api/domains").await;
    assert_eq!(s, 200, "{v}");
    validate("DomainView", &v);
    assert_eq!(v["status"], "ready");
    assert_eq!(v["domains"][0]["id"], "domain:requests");
    assert_eq!(
        v["domains"][0]["entities"],
        json!(["app_handle_request", "router_dispatch"]),
        "external and unknown ids are dropped"
    );
    assert_eq!(v["domains"][0]["summary"]["source"], "agent");
    assert_eq!(
        v["flows"][0]["steps"][1]["cites"],
        json!(["service_create"])
    );
    let nodes: Vec<&str> = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        nodes,
        [
            "app_handle_request",
            "router_dispatch",
            "service_create",
            "store_save"
        ]
    );
    assert_eq!(
        v["nodes"][0]["kind"], "function",
        "nodes are the enriched ones"
    );
}

#[tokio::test]
async fn a_view_for_another_graph_is_stale_and_loses_what_is_gone() {
    let f = fixture(vec![]);
    let mut k = kept(&f, Some("an-earlier-graph"));
    k.domains[1].entities = vec!["gone_since".into()];
    k.export_to(&f.root.join(".cairn/bundle")).unwrap();
    let (s, v) = get(&f.router, "/api/domains").await;
    assert_eq!(s, 200, "{v}");
    validate("DomainView", &v);
    assert_eq!(v["status"], "stale");
    assert_eq!(v["domains"].as_array().unwrap().len(), 1);
    let steps = v["flows"][0]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1, "steps in the dropped domain go with it");
    assert_eq!(steps[0]["within"], "domain:requests");
}

#[tokio::test]
async fn a_bundle_for_this_graph_beats_a_cache_for_an_earlier_one() {
    let f = fixture(vec![]);
    kept(&f, Some("an-earlier-graph")).save(&f.root).unwrap();
    kept(&f, None)
        .export_to(&f.root.join(".cairn/bundle"))
        .unwrap();
    let (s, v) = get(&f.router, "/api/domains").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["status"], "ready");
}

#[tokio::test]
async fn a_kept_view_with_nothing_left_is_stale_and_empty() {
    let f = fixture(vec![]);
    let mut k = kept(&f, None);
    for d in &mut k.domains {
        d.entities = vec!["gone_since".into()];
    }
    k.save(&f.root).unwrap();
    let (s, v) = get(&f.router, "/api/domains").await;
    assert_eq!(s, 200, "{v}");
    validate("DomainView", &v);
    assert_eq!(
        v,
        json!({"status": "stale", "domains": [], "flows": [], "nodes": []})
    );
}
