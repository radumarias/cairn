//! Makes cargo rebuild the server when `ui/dist` changes.
//!
//! `cargo build` never runs npm. If `ui/dist` is missing, the server embeds
//! nothing and serves a placeholder page that says to run `npm run build`.

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

fn main() {
    let dist = Path::new("../../ui/dist");
    // A missing path makes cargo rerun the script on every build, so watch
    // `ui/dist` only when it exists. Before the first `npm run build`, watch
    // the UI sources instead (not `ui/`: cargo scans a directory recursively,
    // `node_modules` included). If `dist` appears with no source change,
    // `touch crates/cairn-server/build.rs` to pick it up.
    if dist.exists() {
        println!("cargo:rerun-if-changed=../../ui/dist");
    } else {
        println!("cargo:rerun-if-changed=../../ui/src");
        println!("cargo:rerun-if-changed=../../ui/index.html");
    }
    println!("cargo:rerun-if-changed=build.rs");
    let mut stamp = 0u128;
    walk(dist, &mut stamp);
    // An env var that changes forces the crate holding the embed to recompile.
    println!("cargo:rustc-env=CAIRN_UI_DIST_STAMP={stamp}");
}

fn walk(dir: &Path, stamp: &mut u128) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        *stamp = stamp
            .wrapping_mul(31)
            .wrapping_add(ms ^ u128::from(meta.len()));
        if meta.is_dir() {
            walk(&entry.path(), stamp);
        }
    }
}
