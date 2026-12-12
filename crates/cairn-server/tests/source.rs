mod common;

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
// Windows: creating a link needs Developer Mode or an administrator, which
// CI runners have.
#[cfg(windows)]
use std::os::windows::fs::{symlink_dir, symlink_file};

use axum::http::StatusCode;
use common::*;
use serde_json::json;

fn node(id: &str, file: &str) -> serde_json::Value {
    json!({"id": id, "label": id, "source_file": file, "source_location": "L1"})
}

async fn status(f: &Fixture, file: &str) -> StatusCode {
    let q: String = file
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    get(&f.router, &format!("/api/source?file={q}")).await.0
}

#[tokio::test]
async fn only_files_the_graph_names_inside_the_root_are_served() {
    let f = fixture(vec![
        node("up", "../secret.txt"),
        node("abs", "/etc/passwd"),
        node("link_file", "src/link.rs"),
        node("link_dir", "linkdir/x.rs"),
        node("dots", "src/../src/app.rs"),
        node("missing", "src/missing.rs"),
        node("dir", "src"),
        node("big", "big.txt"),
    ]);
    let outside = f.dir.path().join("secret.txt");
    fs::write(&outside, "TOP SECRET\n").unwrap();
    fs::create_dir(f.dir.path().join("outdir")).unwrap();
    fs::write(f.dir.path().join("outdir/x.rs"), "SECRET\n").unwrap();
    symlink_file(&outside, f.root.join("src/link.rs")).unwrap();
    symlink_dir(f.dir.path().join("outdir"), f.root.join("linkdir")).unwrap();
    // a link that stays inside the root is fine
    symlink_file(f.root.join("src/app.rs"), f.root.join("src/inner.rs")).unwrap();

    // refused: 404, never the content
    for file in [
        "../secret.txt",
        "src/../../secret.txt",
        "/etc/passwd",
        "src/link.rs",
        "linkdir/x.rs",
        "src/../src/app.rs",
        "Cargo.toml",     // exists but the graph does not name it
        "src/missing.rs", // named, absent
        "src",            // named, a directory
        "src\\app.rs",
        "",
        ".",
        "%2e%2e/secret.txt",
        "src/app.rs\0",
    ] {
        assert_eq!(status(&f, file).await, StatusCode::NOT_FOUND, "{file:?}");
    }
    let (s, body) = get(&f.router, "/api/source?file=..%2Fsecret.txt").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(!body.to_string().contains("SECRET"));

    // a normal file, and one spelled with `./`
    let (s, v) = get(&f.router, "/api/source?file=./src//app.rs").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["file"], "src/app.rs");
    validate("SourceSlice", &v);
    // a name not in the graph stays refused even when it links inside the root
    assert_eq!(status(&f, "src/inner.rs").await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn slices_count_lines_and_are_capped() {
    let f = fixture(vec![
        node("big", "big.txt"),
        node("empty", "empty.txt"),
        node("crlf", "crlf.txt"),
    ]);
    fs::write(f.root.join("empty.txt"), "").unwrap();
    fs::write(f.root.join("crlf.txt"), "a\r\nb\r\n").unwrap();
    let line = "x".repeat(99);
    fs::write(f.root.join("big.txt"), format!("{line}\n").repeat(5000)).unwrap();

    let (_, v) = get(&f.router, "/api/source?file=empty.txt").await;
    assert_eq!(
        (v["total_lines"].clone(), v["text"].clone()),
        (json!(1), json!(""))
    );
    validate("SourceSlice", &v);
    let (_, v) = get(&f.router, "/api/source?file=crlf.txt").await;
    assert_eq!(
        (v["total_lines"].clone(), v["text"].clone()),
        (json!(2), json!("a\nb"))
    );

    let (s, v) = get(&f.router, "/api/source?file=big.txt").await;
    assert_eq!(s, StatusCode::OK);
    validate("SourceSlice", &v);
    assert_eq!(v["total_lines"], 5000);
    let end = v["span"]["end"].as_u64().unwrap();
    assert!(end < 5000 && end > 2000, "cut at {end}");
    assert!(v["text"].as_str().unwrap().len() <= 256 * 1024);

    // too large to read at all
    fs::write(f.root.join("big.txt"), vec![b'a'; 9 * 1024 * 1024]).unwrap();
    assert_eq!(status(&f, "big.txt").await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn manifest_files_are_served_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("r");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("a.txt"), "one\ntwo\n").unwrap();
    let out = dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let mut g = graph_json(vec![]);
    g["nodes"] = json!([]);
    g["links"] = json!([]);
    fs::write(out.join("graph.json"), g.to_string()).unwrap();
    fs::write(out.join("manifest.json"), r#"{"a.txt": {"ast_hash": "h"}}"#).unwrap();
    let graph = cairn_graph::load::load_graph(&out).unwrap();
    let snap = cairn_server::Snapshot::build(&root, graph).unwrap();
    let state = cairn_server::AppState::new(root.clone(), snap);
    let router = cairn_server::app(state, TOKEN, PORT, None).unwrap();
    let before = listing(dir.path());
    let (s, v) = get(&router, "/api/source?file=a.txt&start=2").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["text"], "two");
    get(&router, "/api/repo").await;
    assert_eq!(listing(dir.path()), before);
}

fn listing(p: &std::path::Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    fn walk(p: &std::path::Path, out: &mut Vec<(String, u64)>) {
        for e in fs::read_dir(p).unwrap().flatten() {
            let m = e.metadata().unwrap();
            out.push((e.path().display().to_string(), m.len()));
            if m.is_dir() {
                walk(&e.path(), out);
            }
        }
    }
    walk(p, &mut out);
    out.sort();
    out
}

#[tokio::test]
async fn a_colon_inside_a_name_is_fine_but_a_drive_letter_is_not() {
    assert_eq!(
        cairn_server::source::normalise("docs/a:b.md").as_deref(),
        Some("docs/a:b.md")
    );
    assert_eq!(
        cairn_server::source::normalise("docs/c:/x").as_deref(),
        Some("docs/c:/x")
    );
    assert_eq!(cairn_server::source::normalise("C:/x"), None);
    assert_eq!(cairn_server::source::normalise("./c:"), None);
}

#[tokio::test]
async fn one_over_long_line_is_clipped_not_refused() {
    let f = fixture(vec![node("wide", "wide.txt")]);
    fs::write(
        f.root.join("wide.txt"),
        format!("{}\nsecond\n", "é".repeat(200_000)),
    )
    .unwrap();
    let (s, v) = get(&f.router, "/api/source?file=wide.txt").await;
    assert_eq!(s, StatusCode::OK);
    validate("SourceSlice", &v);
    // The contract has no `truncated` field: the span still names line 1 and
    // the text is cut at a character boundary below the cap.
    assert_eq!(v["span"], json!({"start": 1, "end": 1}));
    assert_eq!(v["total_lines"], 2);
    let text = v["text"].as_str().unwrap();
    assert!(text.len() <= 256 * 1024 && text.chars().all(|c| c == 'é'));
}
