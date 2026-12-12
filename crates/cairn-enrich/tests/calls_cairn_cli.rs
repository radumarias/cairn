//! Calls through a module path on real graphify output for Cairn's own
//! binary crate (#113): `run` in `crates/cairn-cli/src/main.rs` calls
//! `commands::serve::run(..)` and its siblings, which graphify 0.9.128 does
//! not record.

use std::path::Path;

use cairn_enrich::SourceRoots;
use cairn_enrich::calls::{self, CONTEXT_PATH, SCORE_TYPED};
use cairn_graph::engine::{DEFAULT_TIMEOUT, detect, ensure_graph};
use cairn_graph::load::load_graph;

/// Copies `crates/cairn-cli` (its manifest and `src/`) to the same path in
/// `to`, so graphify's node ids match those of the whole repository.
fn copy_cli(to: &Path) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cairn-cli");
    let dest = to.join("crates/cairn-cli");
    let mut todo = vec![(from.join("src"), dest.join("src"))];
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::copy(from.join("Cargo.toml"), dest.join("Cargo.toml")).unwrap();
    while let Some((src, dst)) = todo.pop() {
        std::fs::create_dir_all(&dst).unwrap();
        for e in std::fs::read_dir(&src).unwrap() {
            let e = e.unwrap();
            let (s, d) = (e.path(), dst.join(e.file_name()));
            if e.file_type().unwrap().is_dir() {
                todo.push((s, d));
            } else {
                std::fs::copy(&s, &d).unwrap();
            }
        }
    }
}

#[test]
#[ignore = "needs graphify"]
fn main_run_calls_the_commands_through_their_module_path() {
    let repo = tempfile::tempdir().unwrap();
    copy_cli(repo.path());
    let engine = detect().unwrap();
    ensure_graph(&engine, repo.path(), DEFAULT_TIMEOUT).unwrap();
    let mut graph = load_graph(&repo.path().join("graphify-out")).unwrap();
    graph.resolve_crate_imports(&SourceRoots::single(repo.path()));
    let mut nodes: Vec<_> = graph.nodes().cloned().collect();
    cairn_enrich::enrich(&SourceRoots::single(repo.path()), &mut nodes);
    let inferred = calls::infer(&SourceRoots::single(repo.path()), &nodes, graph.edges());

    let run = "crates_cairn_cli_src_main_run";
    for target in [
        "crates_cairn_cli_src_commands_serve_run",
        "crates_cairn_cli_src_commands_build_run",
        "crates_cairn_cli_src_commands_doctor_diagnose",
        "crates_cairn_cli_src_commands_mod_require_engine",
    ] {
        let e = inferred
            .iter()
            .find(|e| e.source.as_str() == run && e.target.as_str() == target)
            .unwrap_or_else(|| panic!("no {run} -> {target}"));
        assert_eq!(e.score, Some(SCORE_TYPED));
        assert_eq!(e.context.as_deref(), Some(CONTEXT_PATH));
    }
}
