mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use axum::http::StatusCode;
use common::*;
use serde_json::Value;

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn ids(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn diff_marks_changed_nodes_and_their_blast_radius() {
    let f = fixture(vec![]);
    let root = &f.root;
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "base"]);
    git(root, &["checkout", "-q", "-b", "feature"]);
    // A committed change inside check_title (validate.rs, lines 6 to 15).
    let path = root.join("src/validate.rs");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("n == 0", "n < 1");
    fs::write(&path, text).unwrap();
    git(root, &["commit", "-q", "-am", "change"]);
    // An uncommitted change and an untracked file.
    let svc = root.join("src/service.rs");
    let text = fs::read_to_string(&svc).unwrap().replace(
        "self.store.save(title, body)",
        "self.store.save(title, body) /* edit */",
    );
    fs::write(&svc, text).unwrap();
    fs::write(root.join("src/new.rs"), "fn x() {}\n").unwrap();
    // A file with no text hunk (here: mode-only) still counts as changed in whole.
    Command::new("chmod")
        .arg("+x")
        .arg(root.join("src/main.rs"))
        .status()
        .unwrap();

    let (s, v) = get(&f.router, "/api/diff").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    validate("DiffOverlay", &v);
    assert_eq!(v["status"], "ready");
    let changed = ids(&v, "changed");
    assert!(
        changed.contains(&"validate_check_title".to_owned()),
        "{changed:?}"
    );
    assert!(
        changed.contains(&"file_validate.rs".to_owned()),
        "{changed:?}"
    );
    assert!(!changed.contains(&"store_save".to_owned()));
    let affected = ids(&v, "affected");
    // nearest first: the callers of the two changed functions, then the rest of the flow up to main
    assert!(
        affected[..2].contains(&"store_save".to_owned()),
        "{affected:?}"
    );
    assert_eq!(
        affected.last().unwrap(),
        "app_handle_request",
        "{affected:?}"
    );

    assert!(affected.iter().all(|a| !changed.contains(a)));
    assert!(ids(&v, "changed_items").contains(&"file:src/validate.rs".to_owned()));

    // Against HEAD only the uncommitted edit counts.
    let (s, v) = get(&f.router, "/api/diff?base=HEAD").await;
    assert_eq!(s, StatusCode::OK);
    assert!(!ids(&v, "changed").contains(&"validate_check_title".to_owned()));

    // An explicit base is a commit: the first one, so the change counts again.
    let first = String::from_utf8(
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["rev-parse", "main"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let (s, v) = get(&f.router, &format!("/api/diff?base={}", first.trim())).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["base"], first.trim());
    assert!(ids(&v, "changed").contains(&"validate_check_title".to_owned()));
    assert!(ids(&v, "changed").contains(&"main_main".to_owned()), "{v}");
    // The uncommitted edit inside a service function marks it.
    assert!(
        ids(&v, "changed").contains(&"service_create".to_owned()),
        "{v}"
    );

    for bad in ["--output=x", "no-such-ref", "-"] {
        let (s, v) = get(&f.router, &format!("/api/diff?base={bad}")).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}: {v}");
    }
}

#[tokio::test]
async fn diff_outside_git_is_git_required() {
    let f = fixture(vec![]);
    let (s, v) = get(&f.router, "/api/diff").await;
    assert_eq!(s, StatusCode::OK);
    validate("DiffOverlay", &v);
    assert_eq!(v["status"], "git_required");
    assert!(v["changed"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn diff_counts_untracked_files_and_lines_removed_at_the_end() {
    let f = fixture(vec![]);
    let root = &f.root;
    // The base has two extra lines at the end of validate.rs; store.rs is not tracked.
    let validate = root.join("src/validate.rs");
    let original = fs::read_to_string(&validate).unwrap();
    fs::write(&validate, format!("{original}// a\n// b\n")).unwrap();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "-A"]);
    git(root, &["rm", "-q", "--cached", "src/store.rs"]);
    git(root, &["commit", "-q", "-m", "base"]);
    fs::write(&validate, original).unwrap();

    let (s, v) = get(&f.router, "/api/diff").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    validate_overlay(&v);
    let changed = ids(&v, "changed");
    assert!(
        changed.contains(&"file_validate.rs".to_owned()),
        "{changed:?}"
    );
    assert!(
        !changed.contains(&"validate_check_title".to_owned()),
        "{changed:?}"
    );
    // untracked: in whole
    assert!(
        changed.contains(&"file_store.rs".to_owned()) && changed.contains(&"store_save".to_owned())
    );
}

fn validate_overlay(v: &Value) {
    validate("DiffOverlay", v);
}
