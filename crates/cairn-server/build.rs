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
        if !dist.exists() && fs::create_dir_all(dist).is_ok() {
            if owned_like_parent(dist) {
                backdate(dist);
            } else {
                // Cargo runs as another user than the checkout's (`sudo`, or
                // root in a container on a mounted checkout): an empty
                // `ui/dist` of theirs would make `npm run build` fail with
                // EACCES, so leave none.
                let _ = fs::remove_dir(dist);
            }
        }
    }
    if dist.exists() {
        println!("cargo:rerun-if-changed=../../ui/dist");
    } else {
        // A read-only checkout, or cargo running as another user: watch the
        // UI sources instead. If `dist` appears with no source change,
        // `touch crates/cairn-server/build.rs`.
        println!("cargo:rerun-if-changed=../../ui/src");
        println!("cargo:rerun-if-changed=../../ui/index.html");
    }
    println!("cargo:rerun-if-changed=build.rs");
    let mut stamp = 0u128;
    walk(dist, &mut stamp);
    // An env var that changes forces the crate holding the embed to recompile.
    println!("cargo:rustc-env=CAIRN_UI_DIST_STAMP={stamp}");
}

/// Gives a directory this run created the mtime of `build.rs`, which is older
/// than the run. Cargo takes anything newer than the run's start for a change,
/// so without this the next build would rerun the script and rebuild the crate
/// for nothing, and the release gate's check of `rerun-if-env-changed` would
/// pass even without that line. Best effort: where a directory cannot be opened
/// as a file (Windows), the next build reruns once.
fn backdate(dir: &Path) {
    let old = fs::metadata("build.rs")
        .and_then(|m| m.modified())
        .unwrap_or(UNIX_EPOCH);
    if let Ok(f) = fs::File::open(dir) {
        let _ = f.set_modified(old);
    }
}

/// Whether `dir` has the owner of its parent. A directory this run created
/// belongs to the user cargo runs as.
#[cfg(unix)]
fn owned_like_parent(dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = |p: &Path| fs::metadata(p).map(|m| m.uid()).ok();
    dir.parent()
        .is_some_and(|parent| uid(dir).is_some_and(|u| uid(parent) == Some(u)))
}

/// Windows has no owner that could lock `npm` out of the directory.
#[cfg(not(unix))]
fn owned_like_parent(_: &Path) -> bool {
    true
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
