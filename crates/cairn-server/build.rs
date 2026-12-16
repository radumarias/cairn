//! Makes cargo rebuild the server when `ui/dist` changes.
//!
//! `cargo build` never runs npm. If `ui/dist` is missing, the server embeds
//! nothing and serves a placeholder page that says to run `npm run build`.
//!
//! Release builds set `CAIRN_REQUIRE_UI`; then a missing `ui/dist/index.html`
//! is a build error, so a release can never ship the placeholder. `0`, `false`
//! and the empty string count as unset.

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

fn main() {
    // Without this line cargo would reuse a cached run that passed with the
    // variable unset.
    println!("cargo:rerun-if-env-changed=CAIRN_REQUIRE_UI");
    require_ui(
        std::env::var("CAIRN_REQUIRE_UI").is_ok_and(|v| !matches!(v.as_str(), "" | "0" | "false")),
        Path::new("../../ui/dist/index.html"),
    );
    let dist = Path::new("../../ui/dist");
    if !dist.join("index.html").is_file() {
        println!(
            "cargo:warning=ui/dist is missing, so this cairn serves a page that says the UI is not built. Run `npm --prefix ui ci` and `npm --prefix ui run build`, then build again."
        );
        // Cargo reruns a script on every build while a path it watches is
        // missing, and watching all of `ui/` would rebuild this crate after
        // anything writes there (Vitest writes into `node_modules` on every
        // run). An empty `ui/dist` gives cargo a path to watch: the files
        // `npm run build` writes into it are newer than this build, so the
        // next build embeds them with no extra step. `ui/dist` is ignored by
        // git, and an empty one embeds nothing, as a missing one does.
        let _ = fs::create_dir_all(dist);
    }
    if dist.exists() {
        println!("cargo:rerun-if-changed=../../ui/dist");
    } else {
        // A read-only checkout: watch the UI sources instead. If `dist`
        // appears with no source change, `touch crates/cairn-server/build.rs`.
        println!("cargo:rerun-if-changed=../../ui/src");
        println!("cargo:rerun-if-changed=../../ui/index.html");
    }
    println!("cargo:rerun-if-changed=build.rs");
    let mut stamp = 0u128;
    walk(dist, &mut stamp);
    // An env var that changes forces the crate holding the embed to recompile.
    println!("cargo:rustc-env=CAIRN_UI_DIST_STAMP={stamp}");
}

fn require_ui(required: bool, index: &Path) {
    if required && !index.is_file() {
        eprintln!(
            "error: CAIRN_REQUIRE_UI is set but ui/dist/index.html is missing; run `npm ci && npm run build` in ui/ before building cairn-server"
        );
        std::process::exit(1);
    }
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
