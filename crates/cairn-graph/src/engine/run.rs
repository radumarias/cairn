//! Runs `graphify extract` and `graphify update` as child processes.

use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use cairn_core::{Error, Result};

use super::{Engine, scrubbed_command};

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
    let mut args = vec![
        "extract".to_string(),
        repo.display().to_string(),
        "--code-only".to_string(),
    ];
    if repo.join("Cargo.toml").is_file() {
        args.push("--cargo".into());
    }
    run(engine, &args, timeout)
}

/// Refreshes an existing graph incrementally with `graphify update <repo>`.
pub fn update(engine: &Engine, repo: &Path, timeout: Duration) -> Result<()> {
    run(
        engine,
        &["update".to_string(), repo.display().to_string()],
        timeout,
    )
}

/// Makes sure `<repo>/graphify-out/graph.json` exists. An existing graph is
/// reused and only refreshed incrementally; extraction runs only when it is missing.
pub fn ensure_graph(engine: &Engine, repo: &Path, timeout: Duration) -> Result<GraphOutcome> {
    let graph = repo.join("graphify-out").join("graph.json");
    let outcome = if graph.is_file() {
        update(engine, repo, timeout)?;
        GraphOutcome::Updated
    } else {
        extract(engine, repo, timeout)?;
        GraphOutcome::Extracted
    };
    if !graph.is_file() {
        return Err(Error::Internal(
            "graphify finished but wrote no graphify-out/graph.json".into(),
        ));
    }
    Ok(outcome)
}

fn run(engine: &Engine, args: &[String], timeout: Duration) -> Result<()> {
    let mut cmd = scrubbed_command(&engine.bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_retrying(&mut cmd)?;
    let stderr = drain(child.stderr.take());
    let stdout = drain(child.stdout.take());

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Internal(format!(
                    "graphify {} timed out after {}s",
                    args[0],
                    timeout.as_secs()
                )));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(Error::Internal(format!("waiting for graphify: {e}"))),
        }
    };
    let _ = stdout.join();
    let stderr = stderr.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(Error::Internal(format!(
            "graphify {} failed with {status}: {}",
            args[0],
            stderr.trim()
        )))
    }
}

/// Spawns, retrying briefly on "text file busy", which happens when a script
/// was written moments ago while another thread forked.
fn spawn_retrying(cmd: &mut std::process::Command) -> Result<std::process::Child> {
    let mut attempts = 0;
    loop {
        match cmd.spawn() {
            Ok(child) => return Ok(child),
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::EngineMissing),
            Err(e) => return Err(Error::Internal(format!("could not start graphify: {e}"))),
        }
    }
}

/// Reads a pipe to the end on its own thread so a full pipe cannot stall the child.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = pipe {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
        text
    })
}

#[cfg(all(test, unix))]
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
    #[ignore = "needs graphify"]
    fn real_graphify_builds_a_graph() {
        let e = super::super::detect().unwrap();
        let repo = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("lib.rs"), "pub fn hello() {}\n").unwrap();
        ensure_graph(&e, repo.path(), DEFAULT_TIMEOUT).unwrap();
        assert!(repo.path().join("graphify-out/graph.json").is_file());
    }
}
