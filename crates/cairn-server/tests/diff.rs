mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use axum::http::StatusCode;
use common::*;
use serde_json::Value;

/// Git in the test repository only. Run from a git hook, the environment names the
/// outer repository (`GIT_DIR`, `GIT_INDEX_FILE`, ...): clear it so a commit here
/// never lands there.
fn git_cmd(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(k);
        }
    }
    cmd.arg("-C").arg(root);
    cmd
}

fn git(root: &Path, args: &[&str]) {
    let out = git_cmd(root)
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
    // Windows has no executable bit for git to see, so the mode goes in the index.
    #[cfg(windows)]
    git(root, &["update-index", "--chmod=+x", "src/main.rs"]);
    #[cfg(not(windows))]
    assert!(
        Command::new("chmod")
            .arg("+x")
            .arg(root.join("src/main.rs"))
            .status()
            .unwrap()
            .success()
    );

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
        git_cmd(root)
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
    // A query that does not parse is an ErrorBody too.
    let (s, v) = get(&f.router, "/api/diff?base=HEAD&base=main").await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(v["code"], "invalid_request", "{v}");
}

#[tokio::test]
async fn diff_marks_a_whole_file_node_and_keeps_hunks_without_context() {
    // A file in no parsed language keeps graphify's one-line span.
    let f = fixture(vec![serde_json::json!({
        "id": "file_cargo", "label": "Cargo.toml", "source_file": "Cargo.toml",
        "source_location": "L1", "community": 0
    })]);
    let root = &f.root;
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "base"]);
    // A setting that would fuse the two hunks below, and check_title between them.
    git(root, &["config", "diff.interHunkContext", "20"]);
    let validate = root.join("src/validate.rs");
    let text = fs::read_to_string(&validate)
        .unwrap()
        .replace("MAX_TITLE: usize = 40", "MAX_TITLE: usize = 41")
        .replace("#[cfg(test)]", "#[cfg(test)] // edited");
    fs::write(&validate, text).unwrap();
    let cargo = root.join("Cargo.toml");
    let text = fs::read_to_string(&cargo).unwrap();
    fs::write(&cargo, format!("{text}\n# edited\n")).unwrap();

    let (s, v) = get(&f.router, "/api/diff?base=HEAD").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let changed = ids(&v, "changed");
    assert!(changed.contains(&"file_cargo".to_owned()), "{changed:?}");
    assert!(
        changed.contains(&"file_validate.rs".to_owned()),
        "{changed:?}"
    );
    assert!(
        !changed.contains(&"validate_check_title".to_owned()),
        "{changed:?}"
    );
}

#[tokio::test]
async fn diff_runs_no_program_that_the_repository_names() {
    let f = fixture(vec![]);
    let root = &f.root;
    git(root, &["init", "-q", "-b", "main"]);
    fs::write(root.join(".gitattributes"), "*.rs filter=x\n").unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "base"]);
    let ran = root.join("ran");
    let program = format!("echo ran >> '{}'; cat", ran.display()).replace('\\', "/");
    git(root, &["config", "filter.x.clean", &program]);
    git(root, &["config", "filter.x.required", "true"]);
    let path = root.join("src/validate.rs");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("n == 0", "n < 1");
    fs::write(&path, text).unwrap();

    let (s, v) = get(&f.router, "/api/diff?base=HEAD").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(!ran.exists(), "a filter of the repository ran");
    let changed = ids(&v, "changed");
    assert!(
        changed.contains(&"validate_check_title".to_owned()),
        "{changed:?}"
    );
    assert!(!changed.contains(&"store_save".to_owned()), "{changed:?}");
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
