//! `cairn build`, `serve`, `doctor` and `bake` on a directory that declares a
//! system: `fixtures/repos/system-notes` with a `[system]` config written
//! here, over a fake `graphify` that logs its arguments and writes the saved
//! fixture graphs. No real graphify, no agent, no network.
//! On Windows the fake graphify runs under Git for Windows' `sh`.
#![cfg(any(unix, windows))]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;
use tempfile::TempDir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// A path as the fake's `sh` takes it.
fn sh_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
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

/// The system directory `home` holding `.cairn/config.toml`, the checkouts
/// of `core` (as `lib-dir`) and `cli` (as `app-dir`, outside `home`), and the
/// fake graphify.
struct Fx {
    _tmp: TempDir,
    home: PathBuf,
    core: PathBuf,
    cli: PathBuf,
    graphify: PathBuf,
    log: PathBuf,
    empty_path: PathBuf,
}

impl Fx {
    fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        // As Cairn shows it: canonical, without the `\\?\` Windows adds.
        let base = tmp.path().canonicalize().unwrap().display().to_string();
        let base = PathBuf::from(base.strip_prefix(r"\\?\").unwrap_or(&base));
        let home = base.join("home");
        let core = home.join("lib-dir");
        let cli = base.join("elsewhere").join("app-dir");
        copy_dir(&fixtures().join("repos/system-notes/notes-core"), &core);
        copy_dir(&fixtures().join("repos/system-notes/notes-cli"), &cli);
        std::fs::write(
            core.join("README.md"),
            "# notes-core\n\nNotes, a store and a validator.\n",
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".cairn")).unwrap();
        std::fs::write(
            home.join(".cairn/config.toml"),
            "[serve]\nopen = false\n\n[system]\nname = \"notes\"\n\n\
             [[system.repos]]\nname = \"core\"\npath = \"lib-dir\"\n\n\
             [[system.repos]]\nname = \"cli\"\npath = \"../elsewhere/app-dir\"\n",
        )
        .unwrap();

        let tools = base.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        let empty_path = tools.join("empty");
        std::fs::create_dir(&empty_path).unwrap();
        let log = tools.join("graphify.log");
        let graphs = fixtures().join("graphs/system-notes/0.9.128");
        // `extract <dir>` writes the member's saved graph, picked by what the
        // checkout holds; `update` leaves it; `merge-graphs` writes the saved
        // merged graph to `--out`.
        let script = format!(
            r#"#!/bin/sh
PATH=/usr/bin:/bin:$PATH
log='{log}'
graphs='{graphs}'
case "$1" in
  --version) echo graphify 0.9.128 ;;
  extract) echo "extract $(basename "$2")" >> "$log"
    if [ -e "$2/src/lib.rs" ]; then m=core; else m=cli; fi
    mkdir -p "$2/graphify-out"
    cp "$graphs/$m/graph.json" "$graphs/$m/manifest.json" "$2/graphify-out/" ;;
  update) echo "update $(basename "$2")" >> "$log" ;;
  merge-graphs) shift; echo "merge-graphs $*" >> "$log"
    out=""; prev=""; for a in "$@"; do [ "$prev" = --out ] && out="$a"; prev="$a"; done
    cp "$graphs/merged-graph.json" "$out" ;;
  *) echo "unexpected $*" >> "$log"; exit 9 ;;
esac
"#,
            log = sh_path(&log),
            graphs = sh_path(&graphs),
        );
        let graphify = write_script(&tools, "graphify", &script);
        Fx {
            _tmp: tmp,
            home,
            core,
            cli,
            graphify,
            log,
            empty_path,
        }
    }

    fn cairn(&self) -> Command {
        let mut cmd = Command::cargo_bin("cairn").unwrap();
        cmd.env_remove("GRAPHIFY_OUT")
            .env("CAIRN_GRAPHIFY_BIN", &self.graphify)
            .env("CAIRN_CLAUDE_BIN", self.empty_path.join("no-claude"))
            // No agent is found.
            .env("PATH", &self.empty_path);
        cmd
    }

    fn run(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let o = self.cairn().args(args).arg(&self.home).output().unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    }

    fn log(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn build_names_the_members_first_then_counts_each_repository() {
    let fx = Fx::new();
    let (code, out, err) = fx.run(&["build"]);
    assert_eq!(code, Some(0), "{out}{err}");
    let lines: Vec<&str> = out.lines().collect();
    let at = |needle: &str| {
        lines
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no `{needle}` in:\n{out}"))
    };
    assert!(out.starts_with("system notes: 2 repositories\n"), "{out}");
    // Each member's name and directory, before graphify has run.
    let core_line = at(&format!("  core: {}", fx.core.display()));
    let cli_line = at(&format!("  cli: {}", fx.cli.display()));
    let first_graph = at("graph ");
    assert!(core_line < first_graph && cli_line < first_graph, "{out}");
    assert!(out.contains("graph cli: extracted"), "{out}");
    assert!(out.contains("graph core: extracted"), "{out}");
    assert!(out.contains("merged graph: merged"), "{out}");
    // One line per repository, then the totals.
    let cli_repo = at("repository cli: ");
    let core_repo = at("repository core: ");
    let totals = at("nodes: ");
    assert!(cli_repo < totals && core_repo < totals, "{out}");
    assert!(lines[core_repo].contains("areas"), "{out}");
    assert!(out.contains("edges between repositories: "), "{out}");
    assert!(!out.contains("edges between repositories: 0\n"), "{out}");
    assert!(
        out.contains("enriched: ") && out.contains("areas: "),
        "{out}"
    );
    assert!(fx.home.join(".cairn/system/merged-graph.json").is_file());

    // Again: each graph is updated, the merged graph is current.
    let (code, out, err) = fx.run(&["build"]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("graph core: existing graph updated"), "{out}");
    assert!(out.contains("merged graph: current, reused"), "{out}");
    let log = fx.log();
    assert_eq!(
        log.iter().filter(|l| l.starts_with("merge-graphs")).count(),
        1,
        "{log:?}"
    );
    assert!(log.contains(&"update app-dir".to_owned()), "{log:?}");
}

#[test]
fn a_bad_member_path_stops_the_build_before_graphify_runs() {
    let fx = Fx::new();
    let config = fx.home.join(".cairn/config.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, text.replace("../elsewhere/app-dir", "missing")).unwrap();
    let (code, out, err) = fx.run(&["build"]);
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains("system.repos[1].path"), "{err}");
    assert!(fx.log().is_empty(), "{:?}", fx.log());
}

#[test]
fn a_member_whose_graph_has_no_nodes_stops_the_build_and_names_it() {
    let fx = Fx::new();
    // As graphify leaves it after `Rebuilt: 0 nodes`.
    let out = fx.core.join("graphify-out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(
        out.join("graph.json"),
        r#"{"directed":true,"graph":{"schema_version":1,"graphify_version":"0.9.128"},"nodes":[],"links":[]}"#,
    )
    .unwrap();
    let (code, stdout, err) = fx.run(&["build"]);
    assert_eq!(code, Some(1), "{stdout}{err}");
    assert!(
        err.contains("repository `core`: its graph has no nodes"),
        "{err}"
    );
    assert!(err.contains("graphify output directory"), "{err}");
    assert!(!stdout.contains("0 nodes, 0 files"), "{stdout}");
    assert!(
        !fx.log().iter().any(|l| l.starts_with("merge-graphs")),
        "{:?}",
        fx.log()
    );
}

#[test]
fn doctor_reports_each_member_and_the_merged_graph() {
    let fx = Fx::new();
    let (code, out, err) = fx.run(&["doctor"]);
    // Nothing built yet: warnings, not a failure.
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("(2 repositories)"), "{out}");
    assert!(
        out.contains(&format!("[warn] core: {}: no graph yet", fx.core.display())),
        "{out}"
    );
    assert!(out.contains("[warn] cli: "), "{out}");
    assert!(out.contains("no merged graph yet"), "{out}");
    assert!(!out.contains("graph for"), "{out}");
    assert!(fx.log().is_empty(), "doctor ran graphify: {:?}", fx.log());

    assert_eq!(fx.run(&["build"]).0, Some(0));
    let (code, out, _) = fx.run(&["doctor"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.contains("[ok]   core: ")
            && out.contains("graph up to date, written by graphify 0.9.128"),
        "{out}"
    );
    assert!(out.contains("[ok]   cli: "), "{out}");
    assert!(out.contains("[ok]   merged graph is current"), "{out}");

    // Exit 3 when graphify is missing.
    let without_graphify = || {
        let o = fx
            .cairn()
            .env("CAIRN_GRAPHIFY_BIN", fx.empty_path.join("graphify"))
            .arg("doctor")
            .arg(&fx.home)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(3));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let out = without_graphify();
    // The members are still listed; whether the merge is current needs graphify.
    assert!(out.contains("[ok]   core: "), "{out}");
    assert!(out.contains("[info] merged graph found"), "{out}");

    // A member's graph that changed since the merge, with or without graphify.
    let graph = fx.cli.join("graphify-out/graph.json");
    let mut json: Value = serde_json::from_slice(&std::fs::read(&graph).unwrap()).unwrap();
    json["nodes"].as_array_mut().unwrap().pop();
    std::fs::write(&graph, json.to_string()).unwrap();
    let (code, out, _) = fx.run(&["doctor"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("merged graph is out of date"), "{out}");
    assert!(without_graphify().contains("merged graph is out of date"));
}

#[test]
fn bake_writes_the_systems_bundle() {
    let fx = Fx::new();
    let (code, out, err) = fx.run(&["bake"]);
    assert_eq!(code, Some(0), "{out}{err}");
    let bundle = fx.home.join(".cairn").join("bundle");
    assert!(bundle.is_dir(), "{out}");
    assert!(
        out.contains(&format!("bundle: {}", bundle.display())),
        "{out}"
    );
    let areas = std::fs::read_to_string(bundle.join("areas.json")).unwrap();
    assert!(
        areas.contains("area:file:core/") && areas.contains("area:file:cli/"),
        "{areas}"
    );
    // Nothing is written inside a member.
    assert!(!fx.core.join(".cairn").exists());
    assert!(!fx.cli.join(".cairn").exists());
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
fn serve_answers_over_the_system() {
    use std::io::{BufRead, BufReader, Read};
    let fx = Fx::new();
    let exe = assert_cmd::cargo::cargo_bin("cairn");
    let child = std::process::Command::new(exe)
        .args(["serve", "--no-open", "--port", "0"])
        .arg(&fx.home)
        .env_remove("GRAPHIFY_OUT")
        .env("CAIRN_GRAPHIFY_BIN", &fx.graphify)
        .env("CAIRN_CLAUDE_BIN", fx.empty_path.join("no-claude"))
        .env("PATH", &fx.empty_path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut server = Server(child);
    let out = server.0.stdout.take().unwrap();
    let mut err = server.0.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let _reader = std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if line.starts_with("http://") {
                let _ = tx.send(line);
            }
        }
    });
    let (etx, erx) = std::sync::mpsc::channel();
    let _err_reader = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut text = String::new();
        while let Ok(n) = err.read(&mut buf) {
            if n == 0 {
                break;
            }
            text.push_str(&String::from_utf8_lossy(&buf[..n]));
            if text.contains("live refresh") {
                let _ = etx.send(text.clone());
            }
        }
    });
    let url = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("no URL printed");

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into();
    let get = |path: &str| -> (u16, String) {
        let mut res = agent.get(format!("{url}{path}")).call().unwrap();
        (
            res.status().as_u16(),
            res.body_mut().read_to_string().unwrap(),
        )
    };
    let (status, body) = get("api/repo");
    assert_eq!(status, 200, "{body}");
    let repo: Value = serde_json::from_str(&body).unwrap();
    let repos = repo["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 2, "{repo}");
    for r in repos {
        assert!(!r["areas"].as_array().unwrap().is_empty(), "{r}");
    }
    let cli = repos.iter().find(|r| r["name"] == "cli").unwrap();
    assert_eq!(
        cli["entry_points"],
        serde_json::json!(["cli::src_main_main"])
    );
    let core = repos.iter().find(|r| r["name"] == "core").unwrap();
    assert!(
        core["readme"]
            .as_str()
            .is_some_and(|r| r.contains("a store and a validator")),
        "{core}"
    );

    let (s1, core_src) = get("api/source?file=core/src/validate.rs");
    let (s2, cli_src) = get("api/source?file=cli/src/validate.rs");
    assert_eq!((s1, s2), (200, 200));
    assert_ne!(core_src, cli_src);
    let (s, _) = get("api/source?file=cli/src/store.rs");
    assert_eq!(s, 404);

    for body in [&body, &core_src, &cli_src] {
        for dir in [&fx.home, &fx.core, &fx.cli] {
            assert!(!body.contains(&dir.display().to_string()), "{body}");
        }
    }
    // Live refresh is on for a system: no warning that it is off comes.
    if let Ok(warning) = erx.recv_timeout(std::time::Duration::from_secs(2)) {
        panic!("live refresh did not start: {warning}");
    }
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

#[test]
#[ignore = "needs graphify"]
fn real_graphify_builds_the_fixture_system() {
    let fx = Fx::new();
    let o = Command::cargo_bin("cairn")
        .unwrap()
        .env_remove("GRAPHIFY_OUT")
        .env_remove("CAIRN_GRAPHIFY_BIN")
        .arg("build")
        .arg(&fx.home)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        o.status.success(),
        "{out}{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        out.contains("graph core: extracted") && out.contains("merged graph: merged"),
        "{out}"
    );
    assert!(!out.contains("edges between repositories: 0\n"), "{out}");
    let merged: Value = serde_json::from_slice(
        &std::fs::read(fx.home.join(".cairn/system/merged-graph.json")).unwrap(),
    )
    .unwrap();
    let ids: Vec<&str> = merged["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["id"].as_str())
        .collect();
    assert!(ids.contains(&"core::src_validate_check_title"), "{ids:?}");
    assert!(ids.contains(&"cli::src_main_main"), "{ids:?}");
}
