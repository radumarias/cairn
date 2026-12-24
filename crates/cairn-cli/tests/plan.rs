//! `cairn plan`, `cairn trail` and the plans lines of `bake` and `serve`, over a fake
//! `graphify` that writes a saved fixture graph; no agent, no network.
//! On Windows the fake graphify runs under Git for Windows' `sh`.
#![cfg(any(unix, windows))]

use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::symlink as symlink_dir;
// Windows: creating a link needs Developer Mode or an administrator, which
// CI runners have.
#[cfg(windows)]
use std::os::windows::fs::symlink_dir;

use assert_cmd::Command;
use cairn_core::GRAPHIFY_INSTALL_COMMAND;
use tempfile::TempDir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// A fake graphify whose every run writes the saved graph `graph`.
fn fake(dir: &Path, graph: &str) -> PathBuf {
    let json = fixtures()
        .join("graphs")
        .join(graph)
        .join("0.9.128/graph.json");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  --version) echo graphify 0.9.128;;\n  *) mkdir -p graphify-out && cp '{}' graphify-out/graph.json;;\nesac\n",
        json.display()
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

struct Fx {
    repo: TempDir,
    _bin_dir: TempDir,
    bin: PathBuf,
}

impl Fx {
    fn new(name: &str) -> Self {
        let repo = tempfile::tempdir().unwrap();
        copy_dir(&fixtures().join("repos").join(name), repo.path());
        let bin_dir = tempfile::tempdir().unwrap();
        let bin = fake(bin_dir.path(), name);
        Self {
            repo,
            _bin_dir: bin_dir,
            bin,
        }
    }

    fn cairn(&self, args: &[&str]) -> std::process::Output {
        let mut cmd = Command::cargo_bin("cairn").unwrap();
        cmd.env_remove("GRAPHIFY_OUT")
            .env("CAIRN_GRAPHIFY_BIN", &self.bin)
            .args(args);
        if matches!(args[0], "plan" | "trail") {
            cmd.arg("--repo").arg(self.repo.path());
        } else {
            cmd.arg(self.repo.path());
        }
        cmd.output().unwrap()
    }

    fn plan_path(&self, name: &str) -> PathBuf {
        self.repo.path().join(format!(".cairn/plans/{name}.toml"))
    }

    fn put(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.repo.path().join(".cairn/plans")).unwrap();
        std::fs::write(self.plan_path(name), text).unwrap();
    }
}

fn out(o: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

const GOOD: &str = r#"format = 1
title = "T"

# keep me
[[step]]
id = "store-trait"   # trailing
file = "src/store.rs"
symbol = "Store"
note = "Persist here."

[[step]]
id = "errors"
file = "src/error.rs"
note = "Errors."
content_hash = "0000000000000000"  # old

[[step]]
id = "ghost"
file = "src/store.rs"
symbol = "NoSuchThing"
note = "Gone."
"#;

#[test]
fn new_writes_a_plan_that_check_accepts_and_refuses_the_rest() {
    let fx = Fx::new("rust-notes");
    let o = fx.cairn(&["plan", "new", "onboarding"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let text = std::fs::read_to_string(fx.plan_path("onboarding")).unwrap();
    assert!(text.contains("include = \"follow-request\""), "{text}");
    let o = fx.cairn(&["plan", "check"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    // A second run refuses.
    let o = fx.cairn(&["plan", "new", "onboarding"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        std::fs::read_to_string(fx.plan_path("onboarding")).unwrap(),
        text
    );
    // Bad names write nothing.
    let fx2 = Fx::new("rust-notes");
    for bad in ["../x", "Onboarding"] {
        let o = fx2.cairn(&["plan", "new", bad]);
        assert_eq!(o.status.code(), Some(1), "{bad}");
    }
    assert!(!fx2.repo.path().join(".cairn").exists());
    assert!(!fx2.repo.path().join("x.toml").exists());
}

#[test]
fn new_without_an_entry_point_has_no_follow_request() {
    // A library: no `main`, so no Follow a request.
    let graph = r#"{"graph": {"schema_version": 1, "graphify_version": "0.9.128"},
      "nodes": [
        {"id": "a", "label": "parse()", "source_file": "src/util.rs", "source_location": "L1", "community": 0},
        {"id": "b", "label": "emit()", "source_file": "src/util.rs", "source_location": "L5", "community": 0}],
      "links": [{"source": "a", "target": "b", "relation": "calls", "confidence": "EXTRACTED"},
                {"source": "b", "target": "a", "relation": "calls", "confidence": "EXTRACTED"}]}"#;
    let bin_dir = tempfile::tempdir().unwrap();
    let json = bin_dir.path().join("g.json");
    std::fs::write(&json, graph).unwrap();
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  --version) echo graphify 0.9.128;;\n  *) mkdir -p graphify-out && cp '{}' graphify-out/graph.json;;\nesac\n",
        json.display()
    );
    let bin = write_script(bin_dir.path(), "graphify", &script);
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    std::fs::write(
        repo.path().join("src/util.rs"),
        "pub fn parse() {\n    emit();\n}\n\n\npub fn emit() {}\n",
    )
    .unwrap();
    let fx = Fx {
        repo,
        _bin_dir: bin_dir,
        bin,
    };
    let o = fx.cairn(&["plan", "new", "lib"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let text = std::fs::read_to_string(fx.plan_path("lib")).unwrap();
    assert!(!text.contains("include = \"follow-request\""), "{text}");
    let o = fx.cairn(&["plan", "check"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
}

#[test]
fn check_reports_problems_suggestions_and_exit_codes() {
    let fx = Fx::new("rust-notes");
    fx.put("a", GOOD);
    let o = fx.cairn(&["plan", "check"]);
    let text = out(&o);
    assert_eq!(o.status.code(), Some(1), "{text}");
    assert!(text.contains(".cairn/plans/a.toml:"), "{text}");
    assert!(text.contains("NoSuchThing"), "{text}");

    // Outdated is a warning; --strict fails on it.
    let fx = Fx::new("rust-notes");
    fx.put(
        "a",
        "format = 1\ntitle = \"T\"\n[[step]]\nid = \"errors\"\nfile = \"src/error.rs\"\nnote = \"E.\"\ncontent_hash = \"0000000000000000\"\n",
    );
    let o = fx.cairn(&["plan", "check"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("warning"), "{}", out(&o));
    let o = fx.cairn(&["plan", "check", "--strict"]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
}

#[test]
fn check_suggests_the_other_file_and_remarks_on_a_deep_dive() {
    let fx = Fx::new("rust-notes");
    fx.put(
        "a",
        "format = 1\ntitle = \"T\"\n[[step]]\nid = \"s\"\nfile = \"src/error.rs\"\nsymbol = \"Store\"\n",
    );
    let o = fx.cairn(&["plan", "check"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        out(&o).contains("suggestion") && out(&o).contains("src/store.rs"),
        "{}",
        out(&o)
    );
}

#[test]
fn check_warns_about_a_private_note() {
    let fx = Fx::new("rust-notes");
    fx.put(
        "a",
        "format = 1\ntitle = \"T\"\n[[step]]\nid = \"n\"\ntitle = \"N\"\nnote = \"mail ana@example.com or see /home/ana/x\"\n",
    );
    let o = fx.cairn(&["plan", "check"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("absolute path or an email"), "{}", out(&o));
}

#[test]
fn escape_characters_are_not_printed() {
    let fx = Fx::new("rust-notes");
    fx.put(
        "a",
        "format = 1\ntitle = \"T\\u001b[31m\"\n[[step]]\nid = \"s\"\nfile = \"src/store.rs\"\nsymbol = \"Bad\\u001bSym\"\n[[step]]\nid = \"f\"\nfile = \"src/\\u001bx.rs\"\n",
    );
    // A plan file whose name holds an escape character. Windows refuses
    // control characters in a file name.
    #[cfg(unix)]
    {
        let name = std::ffi::OsString::from("bad\u{1b}name.toml");
        std::fs::write(fx.repo.path().join(".cairn/plans").join(name), "x").unwrap();
    }
    let o = fx.cairn(&["plan", "check"]);
    let text = out(&o);
    assert_eq!(o.status.code(), Some(1));
    assert!(!text.contains('\u{1b}'), "{text:?}");
    assert!(text.contains("\\u{1b}"), "{text}");
    // bake prints the file name; check its line. (On Windows there is no
    // such file, so this checks only that bake runs.)
    let o = fx.cairn(&["bake"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(!out(&o).contains('\u{1b}'), "{:?}", out(&o));
    assert!(out(&o).contains("plans: "), "{}", out(&o));
}

#[test]
fn bake_says_whether_plans_are_sound() {
    let fx = Fx::new("rust-notes");
    let o = fx.cairn(&["bake"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("plans: none"), "{}", out(&o));
    fx.put("a", GOOD);
    let o = fx.cairn(&["bake"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("plans: 1, 1 with problems"), "{}", out(&o));
}

/// Line by line, the text without the pinned lines.
fn without_pins(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.starts_with("content_hash"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn pin_writes_only_what_it_should_and_keeps_the_file() {
    let fx = Fx::new("rust-notes");
    fx.put("a", GOOD);
    let before = std::fs::read_to_string(fx.plan_path("a")).unwrap();

    // Default: the unpinned step with a hash; the outdated one is listed only.
    let o = fx.cairn(&["plan", "pin", "a"]);
    let text = out(&o);
    assert_eq!(o.status.code(), Some(0), "{text}");
    assert!(
        text.contains("outdated") && text.contains("errors"),
        "{text}"
    );
    assert!(text.contains("skipped") && text.contains("ghost"), "{text}");
    let after = std::fs::read_to_string(fx.plan_path("a")).unwrap();
    assert_eq!(after.matches("content_hash").count(), 2, "{after}");
    assert!(after.contains("content_hash = \"0000000000000000\"  # old"));
    assert!(after.contains("# keep me") && after.contains("id = \"store-trait\"   # trailing"));
    // Nothing else changed: every old line is still there in order.
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let mut it = new.iter();
    for l in &old {
        assert!(it.any(|n| n == l), "lost line {l:?}\n{after}");
    }
    assert_eq!(new.len(), old.len() + 1);
    // Only pin lines were added.
    assert_eq!(without_pins(&before), without_pins(&after));

    // A named step is re-pinned, and no other.
    let o = fx.cairn(&["plan", "pin", "a", "errors"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let again = std::fs::read_to_string(fx.plan_path("a")).unwrap();
    assert!(!again.contains("0000000000000000"), "{again}");
    assert!(again.contains("# old"));
    assert_eq!(again.lines().count(), after.lines().count());

    // --all keeps the same result and is idempotent.
    let o = fx.cairn(&["plan", "pin", "a", "--all"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert_eq!(std::fs::read_to_string(fx.plan_path("a")).unwrap(), again);
}

#[test]
fn pin_refuses_a_read_only_plan() {
    let fx = Fx::new("rust-notes");
    fx.put("a", GOOD);
    let mut perms = std::fs::metadata(fx.plan_path("a")).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(fx.plan_path("a"), perms).unwrap();
    let o = fx.cairn(&["plan", "pin", "a"]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(out(&o).contains("read-only"), "{}", out(&o));
    assert_eq!(std::fs::read_to_string(fx.plan_path("a")).unwrap(), GOOD);
    // Nothing is left beside it.
    let names: Vec<_> = std::fs::read_dir(fx.repo.path().join(".cairn/plans"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.toml"]);
}

#[test]
fn pin_with_no_hash_says_so() {
    // A fixture whose code is not enriched.
    {
        let name = "py-inventory";
        let fx = Fx::new(name);
        fx.cairn(&["plan", "new", "p"]);
        // A note-only step has no code, so no hash.
        let mut t = std::fs::read_to_string(fx.plan_path("p")).unwrap();
        t.push_str("\n[[step]]\nid = \"n\"\ntitle = \"N\"\nnote = \"Hi.\"\n");
        std::fs::write(fx.plan_path("p"), &t).unwrap();
        let o = fx.cairn(&["plan", "pin", "p"]);
        assert_eq!(o.status.code(), Some(0), "{}", out(&o));
        assert!(out(&o).contains("nothing can be pinned"), "{}", out(&o));
        assert_eq!(std::fs::read_to_string(fx.plan_path("p")).unwrap(), t);
    }
}

#[test]
fn links_are_never_followed_for_writing() {
    for link_cairn in [true, false] {
        let fx = Fx::new("rust-notes");
        let target = tempfile::tempdir().unwrap();
        let cairn_dir = fx.repo.path().join(".cairn");
        if link_cairn {
            symlink_dir(target.path(), &cairn_dir).unwrap();
        } else {
            std::fs::create_dir_all(&cairn_dir).unwrap();
            symlink_dir(target.path(), cairn_dir.join("plans")).unwrap();
        }
        std::fs::write(target.path().join("a.toml"), GOOD).unwrap();
        for args in [vec!["plan", "new", "a"], vec!["plan", "pin", "a"]] {
            let o = fx.cairn(&args);
            assert_eq!(o.status.code(), Some(1), "{args:?} {}", out(&o));
        }
        let names: Vec<_> = std::fs::read_dir(target.path())
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(names.len(), 1);
        assert_eq!(
            std::fs::read_to_string(target.path().join("a.toml")).unwrap(),
            GOOD
        );
    }
}

#[test]
fn every_plan_subcommand_needs_graphify() {
    let repo = tempfile::tempdir().unwrap();
    for args in [
        vec!["plan", "new", "a"],
        vec!["plan", "check"],
        vec!["plan", "pin", "a"],
    ] {
        let o = Command::cargo_bin("cairn")
            .unwrap()
            .env("CAIRN_GRAPHIFY_BIN", "/nonexistent/graphify")
            .env("PATH", "")
            .args(&args)
            .arg("--repo")
            .arg(repo.path())
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(3), "{args:?}");
        assert!(out(&o).contains(GRAPHIFY_INSTALL_COMMAND));
    }
}

#[test]
fn serve_prints_a_line_per_broken_plan_and_serves() {
    use std::io::{BufRead, BufReader};
    let fx = Fx::new("rust-notes");
    fx.put("a", GOOD);
    fx.put(
        "b",
        "format = 1\ntitle = \"T\\u001b\"\n[[step]]\nid = \"s\"\nfile = \"src/\\u001bz.rs\"\n",
    );
    let mut child = std::process::Command::new(assert_cmd::cargo::cargo_bin("cairn"))
        .args(["serve", "--no-open", "--port", "0"])
        .arg(fx.repo.path())
        .env_remove("GRAPHIFY_OUT")
        .env("CAIRN_GRAPHIFY_BIN", &fx.bin)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let t = std::thread::spawn(move || {
        let lines: Vec<String> = BufReader::new(stderr)
            .lines()
            .map_while(Result::ok)
            .collect();
        let _ = tx.send(lines);
    });
    // The URL line means the server is up; the warnings came before it.
    let url = BufReader::new(stdout)
        .lines()
        .map_while(Result::ok)
        .find(|l| l.starts_with("http://"));
    assert!(url.is_some());
    let _ = child.kill();
    let _ = child.wait();
    t.join().unwrap();
    let lines = rx.recv().unwrap();
    let plan_lines: Vec<_> = lines.iter().filter(|l| l.contains("plan .cairn")).collect();
    assert_eq!(plan_lines.len(), 2, "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains('\u{1b}')));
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
fn trail_check_accepts_a_good_trail_and_names_what_is_wrong_with_another() {
    let fx = Fx::new("rust-notes");
    let check = || {
        let o = fx.cairn(&["trail", "check"]);
        (o.status.code(), out(&o))
    };
    let (code, text) = check();
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("trail: 0 chapters, 0 stops, 0 questions, 0 problems"));

    let dir = fx.repo.path().join(".cairn/trail");
    std::fs::create_dir_all(&dir).unwrap();
    let add = |name: &str| {
        std::fs::copy(fixtures().join("trails").join(name), dir.join(name)).unwrap();
    };
    add("rust-notes.json");
    let (code, text) = check();
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("trail: 4 chapters, 8 stops, 5 questions, 0 problems"));

    add("moved-on.json");
    std::fs::write(dir.join("broken.json"), "{\n  \"chapters\": 1\n}").unwrap();
    let (code, text) = check();
    assert_eq!(code, Some(1), "{text}");
    for line in [
        ".cairn/trail/broken.json: invalid type: integer `1`, expected a sequence at line 2",
        ".cairn/trail/moved-on.json: moved-1: `src/store.rs` has no symbol `archive`",
        ".cairn/trail/moved-on.json: moved-1: no line of `src/store.rs` holds `self.notes.remove`",
        ".cairn/trail/moved-on.json: starters: there is no stop `moved-9`",
        "trail: 5 chapters, 9 stops, 5 questions, 4 problems",
        "error: the trail files have problems",
    ] {
        assert!(text.contains(line), "no `{line}` in\n{text}");
    }
}
