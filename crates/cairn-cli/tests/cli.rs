//! End-to-end tests over a fake `graphify` script; no real graphify, agent or network.
//! On Windows the script runs under Git for Windows' `sh` (see `write_script`).
#![cfg(any(unix, windows))]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use cairn_core::{GRAPHIFY_INSTALL_COMMAND, GRAPHIFY_UPGRADE_COMMAND};
use tempfile::TempDir;

const GRAPH: &str = r#"{
  "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
  "nodes": [
    {"id": "main", "label": "main()", "source_file": "src/main.rs", "source_location": "L4", "community": 0},
    {"id": "handle", "label": "handle_request()", "source_file": "src/app.rs", "source_location": "L7", "community": 0},
    {"id": "ext", "label": "String", "community": 1}
  ],
  "links": [
    {"source": "main", "target": "handle", "relation": "calls", "confidence": "EXTRACTED"}
  ]
}"#;

/// A fake graphify at `dir/graphify`; `version` is what `--version` prints.
fn fake(dir: &Path, version: &str) -> PathBuf {
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  --version) echo graphify {version};;\n  *) echo \"$1\" >> graphify-calls.log\n     mkdir -p graphify-out && cat > graphify-out/graph.json <<'EOF2'\n{GRAPH}\nEOF2\n;;\nesac\n"
    );
    write_script(dir, "graphify", &script)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

/// A temp copy of the rust-notes fixture.
fn repo() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes");
    copy_dir(&src, dir.path());
    dir
}

fn cairn(bin: Option<&Path>) -> Command {
    let mut cmd = Command::cargo_bin("cairn").unwrap();
    cmd.env_remove("GRAPHIFY_OUT");
    match bin {
        Some(b) => cmd.env("CAIRN_GRAPHIFY_BIN", b),
        None => cmd
            .env("CAIRN_GRAPHIFY_BIN", "/nonexistent/graphify")
            .env("PATH", ""),
    };
    cmd
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn help_and_version_work_without_graphify() {
    cairn(None).arg("--version").assert().success();
    let out = cairn(None).arg("--help").output().unwrap();
    assert!(out.status.success());
    let help = stdout(&out);
    for word in ["doctor", "build", "serve", "Exit codes"] {
        assert!(help.contains(word), "{help}");
    }
    cairn(None).args(["serve", "--help"]).assert().success();
}

#[test]
fn commands_fail_with_install_hint_without_graphify() {
    let repo = repo();
    for args in [vec!["build"], vec!["serve", "--no-open"]] {
        let out = cairn(None).args(&args).arg(repo.path()).output().unwrap();
        assert_eq!(out.status.code(), Some(3), "{args:?}");
        assert!(
            stderr(&out).contains(GRAPHIFY_INSTALL_COMMAND),
            "{}",
            stderr(&out)
        );
    }
    let out = cairn(None).arg("bake").output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(!repo.path().join("graphify-out").exists());
}

#[test]
fn too_old_graphify_is_refused() {
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.9.100");
    let repo = repo();
    let out = cairn(Some(&bin))
        .arg("build")
        .arg(repo.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(stderr(&out).contains(GRAPHIFY_UPGRADE_COMMAND));
}

#[test]
fn doctor_reports_missing_graphify() {
    let repo = repo();
    let out = cairn(None).arg("doctor").arg(repo.path()).output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    let text = stdout(&out);
    assert!(
        text.contains("[fail]") && text.contains(GRAPHIFY_INSTALL_COMMAND),
        "{text}"
    );
    assert!(text.contains("agents"), "{text}");
}

#[test]
fn doctor_reports_version_and_freshness() {
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.9.128");
    let repo = repo();
    let out = cairn(Some(&bin))
        .arg("doctor")
        .arg(repo.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stdout(&out));
    let text = stdout(&out);
    assert!(text.contains("version 0.9.128"), "{text}");
    assert!(
        text.contains("no ") && text.contains("graph.json"),
        "{text}"
    );

    cairn(Some(&bin))
        .arg("build")
        .arg(repo.path())
        .assert()
        .success();
    let text = stdout(
        &cairn(Some(&bin))
            .arg("doctor")
            .arg(repo.path())
            .output()
            .unwrap(),
    );
    assert!(text.contains("up to date"), "{text}");

    // A source file newer than the graph makes it stale.
    let new = repo.path().join("src/new.rs");
    std::fs::write(&new, "fn x() {}").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(&new)
        .unwrap()
        .set_modified(later)
        .unwrap();
    // A non-source file does not count.
    std::fs::write(repo.path().join("README.md"), "x").unwrap();
    let text = stdout(
        &cairn(Some(&bin))
            .arg("doctor")
            .arg(repo.path())
            .output()
            .unwrap(),
    );
    assert!(text.contains("stale"), "{text}");
}

#[test]
fn doctor_flags_bad_config_and_missing_repo() {
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.9.128");
    let repo = repo();
    std::fs::create_dir(repo.path().join(".cairn")).unwrap();
    std::fs::write(repo.path().join(".cairn/config.toml"), "bad = 1").unwrap();
    let out = cairn(Some(&bin))
        .arg("doctor")
        .arg(repo.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(stdout(&out).contains("config.toml"));
    assert!(stderr(&out).is_empty(), "{}", stderr(&out));
    let out = cairn(Some(&bin))
        .args(["doctor", "/no/such/dir"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn doctor_warns_on_newer_minor() {
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.10.1");
    let repo = repo();
    let out = cairn(Some(&bin))
        .arg("doctor")
        .arg(repo.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(stdout(&out).contains("[warn]"));
}

#[test]
fn build_extracts_then_updates_and_prints_counts() {
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.9.128");
    let repo = repo();
    let out = cairn(Some(&bin))
        .arg("build")
        .arg(repo.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("extracted"), "{text}");
    assert!(
        text.contains("nodes: 3") && text.contains("edges: 1"),
        "{text}"
    );
    assert!(text.contains("enriched: 2/2"), "{text}");
    assert!(text.contains("areas: "), "{text}");

    let out = cairn(Some(&bin))
        .arg("build")
        .arg(repo.path())
        .output()
        .unwrap();
    assert!(stdout(&out).contains("existing graph updated"));
    let calls = std::fs::read_to_string(repo.path().join("graphify-calls.log")).unwrap();
    assert_eq!(calls.lines().collect::<Vec<_>>(), ["extract", "update"]);
}

#[test]
fn bad_config_fails_the_build() {
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.9.128");
    let repo = repo();
    std::fs::create_dir(repo.path().join(".cairn")).unwrap();
    std::fs::write(repo.path().join(".cairn/config.toml"), "api_key = \"x\"").unwrap();
    let out = cairn(Some(&bin))
        .arg("build")
        .arg(repo.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("config.toml"));
}

/// Kills the child on drop so a failed assertion does not leak the server.
struct Server(std::process::Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn serve_serves_api_and_ui() {
    use std::io::{BufRead, BufReader};
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.9.128");
    let repo = repo();
    let exe = assert_cmd::cargo::cargo_bin("cairn");
    let child = std::process::Command::new(exe)
        .args(["serve", "--no-open", "--port", "0"])
        .arg(repo.path())
        .env_remove("GRAPHIFY_OUT")
        .env("CAIRN_GRAPHIFY_BIN", &bin)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut server = Server(child);
    let out = server.0.stdout.take().unwrap();
    // Keep draining stdout on a thread for the child's whole life, so it never
    // blocks on a full pipe; the URL comes back over a channel.
    let (tx, rx) = std::sync::mpsc::channel();
    let _reader = std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if line.starts_with("http://") {
                let _ = tx.send(line);
            }
        }
    });
    let url = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("no URL printed");
    assert!(url.ends_with('/'), "{url}");

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .into();
    let mut res = agent.get(format!("{url}api/repo")).call().unwrap();
    assert_eq!(res.status(), 200);
    let json: serde_json::Value = res.body_mut().read_json().unwrap();
    assert!(json.is_object(), "{json}");

    let mut res = agent.get(&url).call().unwrap();
    assert_eq!(res.status(), 200);
    let html = res.body_mut().read_to_string().unwrap();
    assert!(html.to_lowercase().contains("<!doctype html"), "{html}");
}

#[test]
fn serve_rejects_a_bad_dev_url() {
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = fake(bin_dir.path(), "0.9.128");
    let repo = repo();
    // Not a URL, and a URL on another machine: Cairn proxies to this one only.
    for dev in ["localhost:5173", "http://example.com:5173"] {
        let out = cairn(Some(&bin))
            .args(["serve", "--no-open", "--dev", dev])
            .arg(repo.path())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{dev}");
        assert!(stderr(&out).contains("--dev"), "{}", stderr(&out));
        // Refused before graphify is asked for a graph.
        assert!(!repo.path().join("graphify-calls.log").exists(), "{dev}");
    }
}

// ---- `cairn doctor` checks the machine ----

/// A fake `uv` in `dir` whose `uv tool dir --bin` prints `$UV_TOOL_BIN_DIR`, or `default`.
/// Unix only, with the tests that use it: Windows starts a bare `uv` only as
/// `uv.exe`, and the fake is a script.
#[cfg(unix)]
fn fake_uv(dir: &Path, default: &Path) {
    let script = format!(
        "#!/bin/sh\n[ \"$1 $2 $3\" = \"tool dir --bin\" ] || exit 2\necho \"${{UV_TOOL_BIN_DIR:-{}}}\"\n",
        default.display()
    );
    write_script(dir, "uv", &script);
}

/// `cairn` with no `CAIRN_GRAPHIFY_BIN` and exactly `path_dirs` on `PATH`.
fn cairn_on_path(path_dirs: &[&Path]) -> Command {
    let mut cmd = Command::cargo_bin("cairn").unwrap();
    cmd.env_remove("GRAPHIFY_OUT")
        .env_remove("CAIRN_GRAPHIFY_BIN")
        .env_remove("UV_TOOL_BIN_DIR")
        .env("PATH", std::env::join_paths(path_dirs).unwrap());
    cmd
}

#[test]
fn doctor_without_path_checks_only_the_machine_outside_a_repository() {
    let bins = tempfile::tempdir().unwrap();
    fake(bins.path(), "0.9.128");
    let empty = tempfile::tempdir().unwrap();
    let out = cairn_on_path(&[bins.path()])
        .arg("doctor")
        .current_dir(empty.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    let text = stdout(&out);
    assert!(
        text.contains("graphify") && text.contains("agents"),
        "{text}"
    );
    assert!(
        !text.contains("graph for") && !text.contains("config"),
        "{text}"
    );
}

#[test]
fn doctor_without_path_checks_a_repository_it_has_seen() {
    let bins = tempfile::tempdir().unwrap();
    fake(bins.path(), "0.9.128");
    for marker in ["graphify-out", "renamed-out", ".cairn"] {
        let repo = repo();
        let _ = std::fs::remove_dir_all(repo.path().join("graphify-out"));
        let mut cmd = cairn_on_path(&[bins.path()]);
        cmd.arg("doctor").current_dir(repo.path());
        if marker == "renamed-out" {
            cmd.env("GRAPHIFY_OUT", marker);
        }
        std::fs::create_dir(repo.path().join(marker)).unwrap();
        if marker != ".cairn" {
            std::fs::write(repo.path().join(marker).join("graph.json"), GRAPH).unwrap();
        }
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        let new = repo.path().join("src/new.rs");
        std::fs::write(&new, "fn x() {}").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&new)
            .unwrap()
            .set_modified(later)
            .unwrap();
        let out = cmd.output().unwrap();
        let text = stdout(&out);
        assert!(text.contains("graph for"), "{marker}: {text}");
        if marker == ".cairn" {
            assert!(
                text.contains("no ") && text.contains("graph.json"),
                "{text}"
            );
        } else {
            assert!(text.contains("stale"), "{marker}: {text}");
        }
    }
}

#[cfg(unix)] // uses fake_uv
#[test]
fn doctor_finds_graphify_that_uv_installed_off_path() {
    let uv_dir = tempfile::tempdir().unwrap();
    let uv_bin = tempfile::tempdir().unwrap();
    let graphify = fake(uv_bin.path(), "0.9.128");
    fake_uv(uv_dir.path(), uv_bin.path());
    let empty = tempfile::tempdir().unwrap();
    let out = cairn_on_path(&[uv_dir.path()])
        .arg("doctor")
        .current_dir(empty.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{}", stdout(&out));
    let text = stdout(&out);
    assert!(text.contains("uv tool update-shell"), "{text}");
    assert!(
        text.contains(&format!("CAIRN_GRAPHIFY_BIN={}", graphify.display())),
        "{text}"
    );
    // Only a message: a command still refuses to use that graphify.
    let repo = repo();
    let out = cairn_on_path(&[uv_dir.path()])
        .arg("build")
        .arg(repo.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(!repo.path().join("graphify-calls.log").exists());
}

#[cfg(unix)] // uses fake_uv
#[test]
fn doctor_runs_uv_with_the_users_environment() {
    let uv_dir = tempfile::tempdir().unwrap();
    let custom = tempfile::tempdir().unwrap();
    let graphify = fake(custom.path(), "0.9.128");
    fake_uv(uv_dir.path(), Path::new("/nonexistent"));
    let cwd = tempfile::tempdir().unwrap();
    let out = cairn_on_path(&[uv_dir.path()])
        .env("UV_TOOL_BIN_DIR", custom.path())
        .arg("doctor")
        .current_dir(cwd.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(
        stdout(&out).contains(&format!("CAIRN_GRAPHIFY_BIN={}", graphify.display())),
        "{}",
        stdout(&out)
    );
}

#[test]
fn doctor_without_graphify_or_uv_says_how_to_install_both() {
    let empty = tempfile::tempdir().unwrap();
    let out = cairn_on_path(&[empty.path()])
        .arg("doctor")
        .current_dir(empty.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    let text = stdout(&out);
    assert!(text.contains("https://docs.astral.sh/uv/"), "{text}");
    assert!(text.contains(GRAPHIFY_INSTALL_COMMAND), "{text}");
    assert!(!text.contains("update-shell"), "{text}");
}

#[test]
fn doctor_keeps_exit_3_for_bad_paths_and_configs() {
    let bins = tempfile::tempdir().unwrap();
    fake(bins.path(), "0.9.128");
    let file = tempfile::NamedTempFile::new().unwrap();
    let out = cairn_on_path(&[bins.path()])
        .arg("doctor")
        .arg(file.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(stdout(&out).contains("not a directory"));

    let repo = repo();
    std::fs::create_dir(repo.path().join(".cairn")).unwrap();
    std::fs::write(repo.path().join(".cairn/config.toml"), "bad = 1").unwrap();
    let out = cairn_on_path(&[bins.path()])
        .arg("doctor")
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(stdout(&out).contains("config.toml"), "{}", stdout(&out));
}

#[cfg(unix)] // uses fake_uv
#[test]
fn doctor_blames_a_stale_graphify_bin_not_the_path() {
    let uv_dir = tempfile::tempdir().unwrap();
    let uv_bin = tempfile::tempdir().unwrap();
    fake(uv_bin.path(), "0.9.128");
    fake_uv(uv_dir.path(), uv_bin.path());
    let cwd = tempfile::tempdir().unwrap();
    let out = cairn_on_path(&[uv_dir.path()])
        .env("CAIRN_GRAPHIFY_BIN", "/old/graphify")
        .arg("doctor")
        .current_dir(cwd.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    let text = stdout(&out);
    assert!(
        text.contains("/old/graphify") && !text.contains("update-shell"),
        "{text}"
    );
}

#[test]
fn doctor_ignores_an_absolute_graphify_out_for_the_implicit_directory() {
    let bins = tempfile::tempdir().unwrap();
    fake(bins.path(), "0.9.128");
    let elsewhere = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let out = cairn_on_path(&[bins.path()])
        .env("GRAPHIFY_OUT", elsewhere.path())
        .arg("doctor")
        .current_dir(cwd.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(!stdout(&out).contains("graph for"), "{}", stdout(&out));
}

/// Writes `script` as an executable named `name` in `dir` and returns its
/// path: a `/bin/sh` script, written under a temporary name, made executable,
/// then renamed.
#[cfg(unix)]
fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, script).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.join(name);
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}

/// Windows: the same script as `<name>.sh`, run by Git for Windows' `sh`
/// from a `<name>.cmd` that `PATHEXT` lookup finds. `CAIRN_TEST_SH` names
/// another `sh.exe`.
#[cfg(windows)]
fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    let sh = std::env::var_os("CAIRN_TEST_SH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Git\bin\sh.exe"));
    assert!(sh.is_file(), "no sh at {}; set CAIRN_TEST_SH", sh.display());
    std::fs::write(dir.join(format!("{name}.sh")), script).unwrap();
    let tmp = dir.join(format!("{name}.tmp"));
    let cmd = format!(
        "@\"{}\" \"%~dp0{name}.sh\" %*\r\n@exit /b %ERRORLEVEL%\r\n",
        sh.display()
    );
    std::fs::write(&tmp, cmd).unwrap();
    let bin = dir.join(format!("{name}.cmd"));
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}
