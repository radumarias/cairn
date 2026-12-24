mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};

/// Git in the test repository only, whatever repository a hook runs this in.
fn git(root: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(k);
        }
    }
    let out = cmd
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit(root: &Path, day: u64) {
    let date = format!("{} +0000", 1_700_000_000 + day * 86_400);
    git(root, &["add", "-A"]);
    let mut cmd = Command::new("git");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(k);
        }
    }
    let done = cmd
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false", "commit", "-q", "-m", "x"])
        .env("GIT_COMMITTER_DATE", &date)
        .env("GIT_AUTHOR_DATE", &date)
        .status()
        .unwrap();
    assert!(done.success());
}

fn file<'a>(atlas: &'a Value, path: &str) -> Option<&'a Value> {
    let files = atlas["files"].as_array().unwrap();
    files.iter().find(|f| f["path"] == path)
}

#[tokio::test]
async fn the_atlas_holds_the_graph_and_what_git_tracks() {
    let f = fixture(vec![]);
    let root = &f.root;
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(
        root.join("docs/why.md"),
        "# Why\n\nNotes stay short on purpose.\n",
    )
    .unwrap();
    fs::write(root.join(".env"), "PASSWORD=hunter2\n").unwrap();
    fs::write(root.join("untracked.md"), "Not tracked.\n").unwrap();
    git(root, &["init", "-q", "-b", "main"]);
    fs::write(root.join(".git/info/exclude"), "untracked.md\n").unwrap();
    commit(root, 0);
    fs::write(
        root.join("docs/why.md"),
        "# Why\n\nNotes stay short on purpose. Yes.\n",
    )
    .unwrap();
    commit(root, 9);

    let (s, atlas) = get(&f.router, "/api/atlas").await;
    assert_eq!(s, StatusCode::OK, "{atlas}");
    validate("Atlas", &atlas);
    assert_eq!(atlas["name"], "rust-notes");
    assert_eq!(atlas["commit"].as_str().map(str::len), Some(7));

    let why = file(&atlas, "docs/why.md").expect("a tracked page");
    assert_eq!(why["in_graph"], false);
    assert_eq!(why["changed_days"], 0);
    assert_eq!(why["summary"], "Notes stay short on purpose.");
    let main = file(&atlas, "src/main.rs").expect("a file of the graph");
    assert_eq!(
        (&main["in_graph"], &main["changed_days"]),
        (&json!(true), &json!(9))
    );
    assert!(file(&atlas, ".env").is_none() && file(&atlas, "untracked.md").is_none());

    // The page shows what it lists, and nothing else.
    let (s, page) = get(&f.router, "/api/source?file=docs/why.md").await;
    assert_eq!((s, &page["total_lines"]), (StatusCode::OK, &json!(3)));
    for refused in [".env", "untracked.md", ".git/config", "docs"] {
        let (s, v) = get(&f.router, &format!("/api/source?file={refused}")).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{refused}: {v}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_tracked_link_leads_nowhere() {
    use std::os::unix::fs::symlink;
    let f = fixture(vec![]);
    let root = &f.root;
    fs::write(root.join(".env"), "PASSWORD=hunter2\n").unwrap();
    fs::write(root.join("page.md"), "A page that is a file at first.\n").unwrap();
    symlink(root.join(".env"), root.join("notes.md")).unwrap();
    git(root, &["init", "-q"]);
    commit(root, 0);
    let (_, atlas) = get(&f.router, "/api/atlas").await;
    assert!(file(&atlas, "notes.md").is_none(), "a link is not listed");
    let (s, _) = get(&f.router, "/api/source?file=notes.md").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Listed as a file, and a link by the time it is read.
    assert!(file(&atlas, "page.md").is_some());
    fs::remove_file(root.join("page.md")).unwrap();
    symlink(root.join(".env"), root.join("page.md")).unwrap();
    for route in ["source", "ideas"] {
        let (s, v) = get(&f.router, &format!("/api/{route}?file=page.md")).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{route}: {v}");
    }
}

#[tokio::test]
async fn without_git_the_atlas_is_the_graph() {
    let f = fixture(vec![]);
    let (s, atlas) = get(&f.router, "/api/atlas").await;
    assert_eq!(s, StatusCode::OK);
    validate("Atlas", &atlas);
    assert_eq!(atlas["commit"], Value::Null);
    let files = atlas["files"].as_array().unwrap();
    assert!(
        files
            .iter()
            .all(|f| f["in_graph"] == true && f["changed_days"].is_null())
    );
    assert_eq!(atlas["entry_points"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn ideas_are_marked_once_a_line_and_only_where_they_are_explained() {
    let f = fixture(vec![]);
    let (s, ideas) = get(&f.router, "/api/ideas?file=src/store.rs").await;
    assert_eq!(s, StatusCode::OK, "{ideas}");
    validate("LanguageIdeas", &ideas);
    assert_eq!(ideas["language"], "Rust");
    let lines: Vec<u64> = ideas["marks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["line"].as_u64().unwrap())
        .collect();
    assert!(!lines.is_empty());
    assert!(lines.is_sorted_by(|a, b| a < b), "{lines:?}");

    for (query, status) in [
        ("?file=src/none.rs", StatusCode::NOT_FOUND),
        ("?file=../x", StatusCode::NOT_FOUND),
        ("", StatusCode::BAD_REQUEST),
    ] {
        let (s, v) = get(&f.router, &format!("/api/ideas{query}")).await;
        assert_eq!(s, status, "{query}: {v}");
        validate("ErrorBody", &v);
    }
}
