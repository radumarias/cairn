//! Runs `graphify extract` and `graphify update` as child processes.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use cairn_core::{Error, Result};

use super::proc::{RunError, run_capture};
use super::{Engine, OUT_ENV, scrubbed_command};

/// How long one graphify run may take before it is killed.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);

/// What [`ensure_graph`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphOutcome {
    /// There was no graph; `graphify extract` built one.
    Extracted,
    /// A graph already existed and was only refreshed with `graphify update`.
    Updated,
}

/// Builds a graph with `graphify extract <repo> --code-only` (plus `--cargo`
/// when the repo has a `Cargo.toml`). No LLM, no backend.
pub fn extract(engine: &Engine, repo: &Path, timeout: Duration) -> Result<()> {
    let repo = absolute(repo)?;
    let mut args: Vec<OsString> = vec!["extract".into(), repo.clone().into(), "--code-only".into()];
    if repo.join("Cargo.toml").is_file() {
        args.push("--cargo".into());
    }
    run(engine, &repo, &args, timeout)
}

/// Refreshes an existing graph incrementally with `graphify update <repo>`.
pub fn update(engine: &Engine, repo: &Path, timeout: Duration) -> Result<()> {
    let repo = absolute(repo)?;
    run(
        engine,
        &repo,
        &["update".into(), repo.clone().into()],
        timeout,
    )
}

/// Makes sure the graph (`graphify-out/graph.json`, or under `GRAPHIFY_OUT`
/// when that is set) exists. An existing graph is reused and only refreshed
/// incrementally; extraction runs only when it is missing.
pub fn ensure_graph(engine: &Engine, repo: &Path, timeout: Duration) -> Result<GraphOutcome> {
    let repo = absolute(repo)?;
    let graph = out_dir(&repo, std::env::var_os(OUT_ENV).as_deref()).join("graph.json");
    let outcome = if graph.is_file() {
        update(engine, &repo, timeout)?;
        GraphOutcome::Updated
    } else {
        extract(engine, &repo, timeout)?;
        GraphOutcome::Extracted
    };
    if !graph.is_file() {
        return Err(Error::Internal(format!(
            "graphify finished but wrote no {}",
            graph.display()
        )));
    }
    Ok(outcome)
}

/// Where graphify writes: `GRAPHIFY_OUT` (relative to the repo) or `graphify-out`.
pub(super) fn out_dir(repo: &Path, out_env: Option<&OsStr>) -> PathBuf {
    repo.join(
        out_env
            .filter(|o| !o.is_empty())
            .unwrap_or(OsStr::new("graphify-out")),
    )
}

fn absolute(repo: &Path) -> Result<PathBuf> {
    repo.canonicalize()
        .map(super::without_verbatim)
        .map_err(|e| Error::Internal(format!("cannot resolve repo {}: {e}", repo.display())))
}

fn run(engine: &Engine, repo: &Path, args: &[OsString], timeout: Duration) -> Result<()> {
    let name = args[0].to_string_lossy().into_owned();
    let mut cmd = scrubbed_command(&engine.bin);
    // Run in the repo so a relative GRAPHIFY_OUT lands where `out_dir` looks.
    cmd.args(args).current_dir(repo);
    let out = run_capture(cmd, timeout).map_err(|e| match e {
        RunError::NotFound => Error::EngineMissing,
        RunError::PermissionDenied => Error::Internal(format!(
            "permission denied running {}",
            engine.bin.display()
        )),
        RunError::TimedOut => Error::Internal(format!(
            "graphify {name} timed out after {}s",
            timeout.as_secs()
        )),
        RunError::Io(e) => Error::Internal(format!("could not run graphify {name}: {e}")),
    })?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::Internal(format!(
            "graphify {name} failed with {}: {}",
            out.status,
            if out.stderr.trim().is_empty() {
                out.stdout.trim()
            } else {
                out.stderr.trim()
            }
        )))
    }
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::super::{Version, detect_at, testutil::fake_graphify};
    use super::*;

    const WRITE_GRAPH: &str = r#"
case "$1" in
  --version) echo "graphify 0.9.128" ;;
  extract) echo "$@" > "$2/args.txt"; mkdir -p "$2/graphify-out"; echo '{}' > "$2/graphify-out/graph.json" ;;
  update) echo updated > "$2/updated.txt" ;;
esac"#;

    fn engine(dir: &Path, body: &str) -> Engine {
        detect_at(&fake_graphify(dir, body)).unwrap()
    }

    #[test]
    fn extract_when_missing_with_code_only_and_cargo() {
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("Cargo.toml"), "").unwrap();
        let e = engine(bin.path(), WRITE_GRAPH);
        assert_eq!(e.version, Version(0, 9, 128));
        let outcome = ensure_graph(&e, repo.path(), DEFAULT_TIMEOUT).unwrap();
        assert_eq!(outcome, GraphOutcome::Extracted);
        let args = std::fs::read_to_string(repo.path().join("args.txt")).unwrap();
        assert!(
            args.contains("--code-only") && args.contains("--cargo"),
            "{args}"
        );
        assert!(!args.contains("--backend"));
    }

    #[test]
    fn no_cargo_flag_without_cargo_toml() {
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let e = engine(bin.path(), WRITE_GRAPH);
        extract(&e, repo.path(), DEFAULT_TIMEOUT).unwrap();
        let args = std::fs::read_to_string(repo.path().join("args.txt")).unwrap();
        assert!(!args.contains("--cargo"), "{args}");
    }

    #[test]
    fn existing_graph_is_updated_not_re_extracted() {
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        std::fs::create_dir(repo.path().join("graphify-out")).unwrap();
        std::fs::write(repo.path().join("graphify-out/graph.json"), "{}").unwrap();
        let e = engine(bin.path(), WRITE_GRAPH);
        let outcome = ensure_graph(&e, repo.path(), DEFAULT_TIMEOUT).unwrap();
        assert_eq!(outcome, GraphOutcome::Updated);
        assert!(repo.path().join("updated.txt").is_file());
        assert!(!repo.path().join("args.txt").exists());
    }

    #[test]
    fn failure_carries_stderr() {
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let e = engine(
            bin.path(),
            r#"[ "$1" = --version ] && { echo graphify 0.9.128; exit 0; }; echo boom >&2; exit 3"#,
        );
        let err = extract(&e, repo.path(), DEFAULT_TIMEOUT).unwrap_err();
        assert!(err.to_string().contains("boom"), "{err}");
    }

    #[test]
    fn timeout_kills_the_child() {
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let e = engine(
            bin.path(),
            r#"[ "$1" = --version ] && { echo graphify 0.9.128; exit 0; }; exec sleep 30"#,
        );
        let err = update(&e, repo.path(), Duration::from_millis(200)).unwrap_err();
        assert!(err.to_string().contains("timed out"), "{err}");
    }

    #[test]
    fn child_sees_no_api_key_or_graphify_vars() {
        // The test process itself may carry such variables; the runner must not pass them on.
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let e = engine(
            bin.path(),
            r#"[ "$1" = --version ] && { echo graphify 0.9.128; exit 0; }; env > "$2/env.txt""#,
        );
        update(&e, repo.path(), DEFAULT_TIMEOUT).unwrap();
        let env = std::fs::read_to_string(repo.path().join("env.txt")).unwrap();
        assert!(!env.contains("_API_KEY"), "{env}");
        assert!(!env.contains("GRAPHIFY_"), "{env}");
    }

    #[test]
    fn timeout_kills_the_group_and_bounds_pipe_draining() {
        // A background grandchild keeps the pipes open after the script exits.
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let e = engine(
            bin.path(),
            r#"[ "$1" = --version ] && { echo graphify 0.9.128; exit 0; }; sleep 30 & echo $! > "$2/pid.txt"; exit 0"#,
        );
        let started = std::time::Instant::now();
        let err = update(&e, repo.path(), Duration::from_millis(500)).unwrap_err();
        assert!(err.to_string().contains("timed out"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let pid = std::fs::read_to_string(repo.path().join("pid.txt")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        // A killed process nobody reaped is a zombie ("Z"); that counts as dead.
        // Only Linux has /proc, so elsewhere this checks the timeout alone; on
        // Windows proc.rs's own test checks the pids.
        let alive = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .is_ok_and(|stat| !stat.rsplit(") ").next().unwrap_or("").starts_with('Z'));
        assert!(!alive, "grandchild {pid} survived");
    }

    #[test]
    fn huge_timeout_means_no_deadline() {
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let e = engine(bin.path(), WRITE_GRAPH);
        update(&e, repo.path(), Duration::MAX).unwrap();
    }

    #[test]
    fn output_dir_follows_graphify_out() {
        let repo = Path::new("/r");
        assert_eq!(out_dir(repo, None), Path::new("/r/graphify-out"));
        assert_eq!(
            out_dir(repo, Some("".as_ref())),
            Path::new("/r/graphify-out")
        );
        assert_eq!(
            out_dir(repo, Some("custom".as_ref())),
            Path::new("/r/custom")
        );
        assert_eq!(
            out_dir(repo, Some("/abs/out".as_ref())),
            Path::new("/abs/out")
        );
    }

    #[test]
    fn repo_is_passed_as_an_absolute_path() {
        let bin = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let e = engine(bin.path(), WRITE_GRAPH);
        let dotted = repo.path().join(".");
        extract(&e, &dotted, DEFAULT_TIMEOUT).unwrap();
        let args = std::fs::read_to_string(repo.path().join("args.txt")).unwrap();
        let canon = super::super::without_verbatim(repo.path().canonicalize().unwrap());
        assert!(args.contains(canon.to_str().unwrap()), "{args}");
        assert!(!args.contains("/./") && !args.contains("/. "), "{args}");
        assert!(!args.contains("\\.\\") && !args.contains("\\. "), "{args}");
    }

    #[test]
    #[ignore = "needs graphify"]
    fn real_graphify_builds_a_graph() {
        let e = super::super::detect().unwrap();
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("lib.rs"), "pub fn hello() {}\n").unwrap();
        ensure_graph(&e, repo.path(), DEFAULT_TIMEOUT).unwrap();
        assert!(repo.path().join("graphify-out/graph.json").is_file());
    }
}
