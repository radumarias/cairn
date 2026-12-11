//! An unchanged plan directory is not composed again. Alone in its binary
//! because the counter it reads is process-wide.

mod common;

use std::sync::atomic::Ordering;

use cairn_server::routes::paths::COMPOSED;
use common::*;

#[tokio::test]
async fn an_unchanged_directory_does_not_recompose() {
    let f = fixture(vec![]);
    let dir = f.root.join(".cairn/plans");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.toml"), "format = 1\ntitle = \"A\"\n").unwrap();
    get(&f.router, "/api/paths").await;
    let n = COMPOSED.load(Ordering::Relaxed);
    assert_eq!(n, 1);
    for _ in 0..3 {
        get(&f.router, "/api/paths").await;
    }
    assert_eq!(COMPOSED.load(Ordering::Relaxed), n);
    std::fs::write(dir.join("a.toml"), "format = 1\ntitle = \"B\"\n").unwrap();
    get(&f.router, "/api/paths").await;
    assert_eq!(COMPOSED.load(Ordering::Relaxed), n + 1);
}
