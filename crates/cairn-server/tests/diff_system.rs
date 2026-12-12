//! `getDiff` in a system: one repository compared with its own history.

mod common;
mod multi;

use std::fs;

use axum::http::StatusCode;
use common::{fixture, get, validate};
use multi::{commit_all, git};
use serde_json::{Value, json};

fn ids(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn repo_compares_that_member_with_its_own_head() {
    let s = multi::notes();
    let cli = s.root("cli").to_path_buf();
    commit_all(&cli);
    // `src/validate.rs` is in both members; only cli's changes.
    let path = cli.join("src/validate.rs");
    let text = fs::read_to_string(&path).unwrap();
    let edited = text.replacen('{', "{ // edited", 1);
    assert_ne!(text, edited);
    fs::write(&path, edited).unwrap();

    let (status, v) = get(&s.router, "/api/diff?repo=cli").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    validate("DiffOverlay", &v);
    assert_eq!(v["status"], "ready");
    assert_eq!(v["base"], git(&cli, &["rev-parse", "HEAD"]));
    let changed = ids(&v, "changed");
    assert!(
        changed.contains(&"cli::src_validate".to_owned()),
        "{changed:?}"
    );
    assert!(
        changed.iter().all(|id| id.starts_with("cli::")),
        "{changed:?}"
    );
    let items = ids(&v, "changed_items");
    let (_, repo) = get(&s.router, "/api/repo").await;
    let system_item = repo["root"].as_str().unwrap().to_owned();
    assert!(items.contains(&"repo:cli".to_owned()), "{items:?}");
    assert!(items.contains(&system_item), "{items:?}");
    assert!(!items.contains(&"repo:core".to_owned()), "{items:?}");
    // A parent before its children: the system first.
    assert_eq!(items[0], system_item);

    // An explicit base is a revision of that member.
    let (status, v) = get(&s.router, "/api/diff?repo=cli&base=HEAD").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert!(ids(&v, "changed").contains(&"cli::src_validate".to_owned()));

    // core has a history of its own, and nothing changed in it.
    commit_all(s.root("core"));
    let (status, v) = get(&s.router, "/api/diff?repo=core").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "ready");
    assert_eq!(v["base"], git(s.root("core"), &["rev-parse", "HEAD"]));
    assert!(ids(&v, "changed").is_empty(), "{v}");
}

#[tokio::test]
async fn affected_may_reach_into_another_member() {
    let s = multi::notes();
    let core = s.root("core").to_path_buf();
    commit_all(&core);
    // Every line of core's lib.rs changed.
    let path = core.join("src/lib.rs");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace('\n', " \n")).unwrap();

    let (status, v) = get(&s.router, "/api/diff?repo=core").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    validate("DiffOverlay", &v);
    let changed = ids(&v, "changed");
    assert!(
        changed.contains(&"core::src_lib_create_note".to_owned()),
        "{changed:?}"
    );
    assert!(
        changed.iter().all(|id| id.starts_with("core::")),
        "{changed:?}"
    );
    let affected = ids(&v, "affected");
    assert!(
        affected.iter().any(|id| id.starts_with("cli::")),
        "{affected:?}"
    );
    // The shared external stubs are never walked through.
    for stub in ["store", "memorystore", "create_note"] {
        assert!(!affected.contains(&stub.to_owned()), "{affected:?}");
    }
}

#[tokio::test]
async fn repo_is_required_in_a_system_and_must_name_a_member() {
    let s = multi::notes();
    commit_all(s.root("cli"));
    for bad in [
        "/api/diff",
        "/api/diff?base=HEAD",
        "/api/diff?repo=nope",
        "/api/diff?repo=",
        "/api/diff?repo=CLI",
        "/api/diff?repo=cli/..",
        "/api/diff?repo=cli&base=-x",
        "/api/diff?repo=cli&base=--output=x",
        "/api/diff?repo=cli&base=no-such-ref",
        "/api/diff?repo=cli&repo=core",
    ] {
        let (status, v) = get(&s.router, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {v}");
        assert_eq!(v["code"], "invalid_request", "{bad}: {v}");
        let message = v["message"].as_str().unwrap_or_default();
        for (_, root) in &s.members {
            assert!(
                !message.contains(&*root.to_string_lossy()),
                "{bad}: {message}"
            );
        }
    }
}

#[tokio::test]
async fn one_repository_refuses_repo_and_is_otherwise_unchanged() {
    let f = fixture(vec![]);
    commit_all(&f.root);
    for q in ["?repo=rust-notes", "?repo=x&base=HEAD", "?repo="] {
        let (status, v) = get(&f.router, &format!("/api/diff{q}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{q}: {v}");
        assert_eq!(v["code"], "invalid_request", "{q}: {v}");
    }
    let (status, v) = get(&f.router, "/api/diff").await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "ready");
}

/// A system of two repositories that share a type and nothing else: each
/// declares `Shape`, and graphify's merge joins the two with `same_type_as`.
fn shared_type() -> multi::System {
    const SHAPE: &str = "pub struct Shape {\n    pub sides: u32,\n}\n";
    let mut nodes = Vec::new();
    let mut links = Vec::new();
    for repo in ["a", "b"] {
        nodes.push(json!({
            "id": format!("{repo}::src_shape"), "label": "shape.rs", "file_type": "code",
            "source_file": "src/shape.rs", "source_location": "L1", "repo": repo,
            "local_id": "src_shape", "community": 0
        }));
        nodes.push(json!({
            "id": format!("{repo}::src_shape_shape"), "label": "Shape", "file_type": "code",
            "source_file": "src/shape.rs", "source_location": "L1", "repo": repo,
            "local_id": "src_shape_shape", "community": 0
        }));
        links.push(json!({
            "source": format!("{repo}::src_shape"), "target": format!("{repo}::src_shape_shape"),
            "relation": "contains", "confidence": "EXTRACTED", "confidence_score": 1.0,
            "source_file": "src/shape.rs", "source_location": "L1"
        }));
    }
    links.push(json!({
        "source": "a::src_shape_shape", "target": "b::src_shape_shape",
        "relation": "same_type_as", "confidence": "INFERRED", "confidence_score": 0.85,
        "context": "cross_repo"
    }));
    let merged = json!({
        "directed": false, "multigraph": false,
        "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
        "nodes": nodes, "links": links, "hyperedges": []
    });
    multi::custom(
        &[
            ("a", &[("src/shape.rs", SHAPE)]),
            ("b", &[("src/shape.rs", SHAPE)]),
        ],
        &merged,
    )
}

#[tokio::test]
async fn affected_never_follows_same_type_as_either_way() {
    let s = shared_type();
    // The edge is there, from a to b.
    let (status, near) = get(&s.router, "/api/neighbours?id=b::src_shape_shape").await;
    assert_eq!(status, StatusCode::OK, "{near}");
    assert!(near.to_string().contains("same_type_as"), "{near}");

    for (changed, other) in [("a", "b"), ("b", "a")] {
        let root = s.root(changed).to_path_buf();
        commit_all(&root);
        let path = root.join("src/shape.rs");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("u32", "u64")).unwrap();

        let (status, v) = get(&s.router, &format!("/api/diff?repo={changed}")).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        validate("DiffOverlay", &v);
        assert!(
            ids(&v, "changed").contains(&format!("{changed}::src_shape_shape")),
            "{v}"
        );
        let affected = ids(&v, "affected");
        assert!(
            !affected.contains(&format!("{other}::src_shape_shape")),
            "{changed}: {affected:?}"
        );
        assert!(affected.is_empty(), "{changed}: {affected:?}");
        assert!(
            !ids(&v, "affected_items").contains(&format!("repo:{other}")),
            "{v}"
        );
    }
}
