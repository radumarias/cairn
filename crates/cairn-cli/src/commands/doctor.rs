//! `cairn doctor`: diagnose the setup. Needs no graphify to run.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use cairn_agent::{Detection, Status};
use cairn_graph::engine::{self, Member, System, merge};

use super::out_dir;
use super::plan::escape;

/// What doctor found.
#[derive(Debug)]
pub struct Report {
    /// The text to print.
    pub text: String,
    /// False when something required is missing.
    pub ok: bool,
}

/// Where to get uv.
const UV_INSTALL_URL: &str = "https://docs.astral.sh/uv/";
/// How long `uv tool dir --bin` may take.
const UV_TIMEOUT: Duration = Duration::from_secs(5);

/// Diagnoses the machine (graphify, uv, agents) and then a repository.
///
/// `repo` is the explicit path, always checked. With `None`, `.` is checked
/// only when it looks like a repository Cairn has seen: it holds graphify's
/// output directory or `.cairn/`.
///
/// A directory that declares a system gets one line per member (its
/// directory, whether its graph exists and is fresh, the graphify version
/// that wrote it) and one that says whether the merged graph is current.
/// Those are warnings at worst: as for one repository, only a missing or
/// unsupported graphify, an unusable directory or a config that does not
/// load make the report fail.
pub fn diagnose(repo: Option<&Path>) -> Report {
    let mut text = String::new();
    let (mut ok, version) = machine(&mut text);
    let repo = match repo {
        Some(p) => Some(p),
        None => Some(Path::new(".")).filter(|p| looks_like_repo(p)),
    };
    if let Some(repo) = repo {
        ok &= repository(repo, version.as_deref(), &mut text);
    }
    Report { text, ok }
}

/// True when `dir` holds graphify's output directory or `.cairn/`.
fn looks_like_repo(dir: &Path) -> bool {
    // An absolute GRAPHIFY_OUT names one place for every directory; it says nothing about `dir`.
    let renamed_elsewhere =
        std::env::var_os(engine::OUT_ENV).is_some_and(|o| Path::new(&o).is_absolute());
    (!renamed_elsewhere && out_dir(dir).is_dir()) || dir.join(".cairn").is_dir()
}

/// The graphify, uv and agents sections. False when graphify is unusable;
/// the version of a usable graphify.
fn machine(text: &mut String) -> (bool, Option<String>) {
    let mut ok = true;
    let mut version = None;
    let mut line = |s: String| {
        text.push_str(&s);
        text.push('\n');
    };

    line("graphify".into());
    let uv = probe_uv();
    match engine::locate() {
        Err(cairn_core::Error::EngineMissing) => {
            ok = false;
            let pinned = std::env::var_os(engine::BIN_ENV).filter(|b| !b.is_empty());
            match installed_in_uv(&uv).filter(|_| pinned.is_none()) {
                Some((dir, exe)) => {
                    line(format!(
                        "  [fail] graphify is installed in {} but that directory is not on PATH",
                        dir.display()
                    ));
                    line("         run `uv tool update-shell` and open a new terminal, or".into());
                    let exe = exe.display().to_string();
                    let exe = if exe.contains(char::is_whitespace) {
                        format!("\"{exe}\"")
                    } else {
                        exe
                    };
                    line(format!("         set CAIRN_GRAPHIFY_BIN={exe}"));
                }
                None => {
                    line(format!("  [fail] {}", cairn_core::Error::EngineMissing));
                    if let Some(b) = &pinned {
                        line(format!(
                            "         CAIRN_GRAPHIFY_BIN={} is not an executable file; unset it or fix it",
                            b.to_string_lossy()
                        ));
                    } else if matches!(uv, Uv::Missing) {
                        line(format!("         uv is not installed: {UV_INSTALL_URL}"));
                    }
                }
            }
        }
        Err(e) => {
            ok = false;
            line(format!("  [fail] {e}"));
        }
        Ok(bin) => {
            line(format!("  [ok]   found at {}", bin.display()));
            match engine::detect_at(&bin) {
                Ok(e) => {
                    line(format!(
                        "  [ok]   version {} (supported: {})",
                        e.version,
                        engine::SUPPORTED_RANGE
                    ));
                    version = Some(e.version.to_string());
                    if let Some(w) = e.warning {
                        line(format!("  [warn] {w}"));
                    }
                }
                Err(e) => {
                    ok = false;
                    line(format!("  [fail] {e}"));
                }
            }
        }
    }

    line("uv".into());
    match &uv {
        Uv::Missing => line(format!(
            "  [info] not found; it installs graphify ({UV_INSTALL_URL})"
        )),
        Uv::Failed(why) => line(format!("  [warn] {why}")),
        Uv::BinDir(dir) => line(format!("  [ok]   tool executables go to {}", dir.display())),
    }

    line("agents".into());
    for l in agent_lines(&detect_agents()) {
        line(l);
    }
    // No agent is not a failure: everything but the prose works without one.
    (ok, version)
}

/// What `uv tool dir --bin` said.
#[derive(Debug)]
enum Uv {
    /// No `uv` could be started.
    Missing,
    /// uv ran but gave no directory.
    Failed(String),
    /// The directory uv puts tool executables in.
    BinDir(PathBuf),
}

/// Runs `uv tool dir --bin` with the user's own environment, since the answer
/// depends on `UV_TOOL_BIN_DIR`, `UV_TOOL_DIR`, `XDG_BIN_HOME` and
/// `XDG_DATA_HOME`. A read-only query; doctor never installs anything.
fn probe_uv() -> Uv {
    let spawned = Command::new("uv")
        .args(["tool", "dir", "--bin"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Uv::Missing,
        Err(e) => return Uv::Failed(format!("could not run uv: {e}")),
    };
    let deadline = Instant::now() + UV_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Uv::Failed("`uv tool dir --bin` did not answer in time".into());
            }
            Err(e) => return Uv::Failed(format!("could not run uv: {e}")),
        }
    };
    let mut out = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut out);
    }
    let dir = out.trim();
    if status.success() && !dir.is_empty() {
        Uv::BinDir(PathBuf::from(dir))
    } else {
        Uv::Failed(format!(
            "`uv tool dir --bin` failed ({status}) or printed nothing; \
             check UV_TOOL_BIN_DIR, UV_TOOL_DIR and the uv version"
        ))
    }
}

/// The uv tool directory and the graphify executable in it, when there is one.
fn installed_in_uv(uv: &Uv) -> Option<(&Path, PathBuf)> {
    let Uv::BinDir(dir) = uv else { return None };
    ["graphify", "graphify.exe"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
        .map(|exe| (dir.as_path(), exe))
}

/// The config and graph sections for `repo`. False when `repo` is not a
/// directory or its config does not load. `graphify` is the version of the
/// usable graphify, if any.
fn repository(repo: &Path, graphify: Option<&str>, text: &mut String) -> bool {
    let mut ok = true;
    let mut line = |s: String| {
        text.push_str(&s);
        text.push('\n');
    };
    if !repo.is_dir() {
        line(format!(
            "repository {}\n  [fail] not a directory",
            repo.display()
        ));
        return false;
    }
    match crate::config::Config::load(repo) {
        Err(e) => {
            ok = false;
            line(format!("config\n  [fail] {e}"));
        }
        Ok(config) => {
            // `load` has checked the members already.
            if let Ok(Some(system)) = config.system(repo) {
                system_lines(&system, graphify, text);
                return ok;
            }
        }
    }
    line(format!("graph for {}", repo.display()));
    let graph = out_dir(repo).join("graph.json");
    match std::fs::metadata(&graph).and_then(|m| m.modified()) {
        Err(_) => line(format!(
            "  [warn] no {}; `cairn build` creates it",
            graph.display()
        )),
        Ok(built) => match newest_source(repo) {
            Some(Newest::Partial) => line("  [info] too many files to check freshness".into()),
            Some(Newest::At(src)) if src > built => line(
                "  [warn] stale: source files changed after the graph; run `cairn build`".into(),
            ),
            _ => line("  [ok]   up to date".into()),
        },
    }
    ok
}

/// One line per member of `system` and one for its merged graph. Never a
/// failure: `cairn build` makes what is missing.
fn system_lines(system: &System, graphify: Option<&str>, text: &mut String) {
    let mut line = |s: String| {
        text.push_str(&s);
        text.push('\n');
    };
    let mut members: Vec<&Member> = system.members.iter().collect();
    members.sort_by(|a, b| a.name.cmp(&b.name));
    line(format!(
        "system in {} ({} repositories)",
        escape(&system.home.display().to_string()),
        members.len()
    ));
    for m in &members {
        let dir = escape(&m.root.display().to_string());
        let graph = out_dir(&m.root).join(GRAPH_FILE);
        let Ok(built) = std::fs::metadata(&graph).and_then(|meta| meta.modified()) else {
            line(format!(
                "  [warn] {}: {dir}: no graph yet; `cairn build` creates it",
                m.name
            ));
            continue;
        };
        let by = graph_version(&graph)
            .map(|v| format!(", written by graphify {v}"))
            .unwrap_or_default();
        line(match newest_source(&m.root) {
            Some(Newest::Partial) => format!(
                "  [info] {}: {dir}: graph found{by}; too many files to check freshness",
                m.name
            ),
            Some(Newest::At(src)) if src > built => format!(
                "  [warn] {}: {dir}: graph stale{by}: source files changed after it; \
                 run `cairn build`",
                m.name
            ),
            _ => format!("  [ok]   {}: {dir}: graph up to date{by}", m.name),
        });
    }
    line(match merged_state(system, &members, graphify) {
        Merged::Current => "  [ok]   merged graph is current".into(),
        Merged::Missing => "  [warn] no merged graph yet; `cairn build` merges the graphs".into(),
        Merged::Outdated => {
            "  [warn] merged graph is out of date; `cairn build` merges the graphs again".into()
        }
        Merged::Unknown => {
            "  [info] merged graph found; whether it is current depends on the graphify \
             that merges, and none is usable"
                .into()
        }
    });
}

/// graphify's output file in a member, and in its staged copy.
const GRAPH_FILE: &str = "graph.json";

/// Where the merge stands, as `engine::merge_system` would judge it.
enum Merged {
    Current,
    Missing,
    Outdated,
    /// No usable graphify to compare the record with.
    Unknown,
}

/// Current when the merged graph exists and its record (`inputs.json`) names
/// exactly the declared members, was written by this graphify, and each
/// member's graph is byte for byte the copy that was merged. Reads only.
fn merged_state(system: &System, members: &[&Member], graphify: Option<&str>) -> Merged {
    let derived = system.home.join(merge::DERIVED_DIR);
    if !derived.join(merge::MERGED_GRAPH).is_file() {
        return Merged::Missing;
    }
    let Some(inputs) = std::fs::read(derived.join(merge::INPUTS))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    else {
        return Merged::Outdated;
    };
    let names: Vec<&str> = inputs["repos"]
        .as_array()
        .map(|r| r.iter().filter_map(|e| e["name"].as_str()).collect())
        .unwrap_or_default();
    let same_names =
        names.len() == members.len() && members.iter().all(|m| names.contains(&m.name.as_str()));
    // Only the graphify that merges can say; the rest is judged without it.
    let same_graphify = graphify.map(|g| inputs["graphify_version"].as_str() == Some(g));
    // The staged copy sits under the declared name, as the merge leaves it.
    let staged = |name: &str| {
        derived
            .join("graphs")
            .join(name)
            .join("graphify-out")
            .join(GRAPH_FILE)
    };
    let same_graphs = members.iter().all(|m| {
        match (
            std::fs::read(out_dir(&m.root).join(GRAPH_FILE)),
            std::fs::read(staged(&m.name)),
        ) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    });
    match (same_names && same_graphs, same_graphify) {
        (true, Some(true)) => Merged::Current,
        (true, None) => Merged::Unknown,
        _ => Merged::Outdated,
    }
}

/// The `graph.graphify_version` of a `graph.json`, if it says.
fn graph_version(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let doc: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let v = doc.get("graph")?.get("graphify_version")?.as_str()?;
    // Shown on a terminal: printable ASCII only.
    v.chars()
        .all(|c| c.is_ascii_graphic())
        .then(|| v.to_owned())
}

/// Asks every known agent CLI where it stands. Never fails: a runtime that
/// cannot start reads as no detection.
fn detect_agents() -> Vec<Detection> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map(|rt| rt.block_on(cairn_agent::detect_all()))
        .unwrap_or_default()
}

/// One line for each agent, and one that says what the result means.
fn agent_lines(found: &[Detection]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for d in found {
        let version = d
            .version
            .as_deref()
            .map(|v| format!(" {v}"))
            .unwrap_or_default();
        let detail = d
            .detail
            .as_deref()
            .map(|t| format!(": {t}"))
            .unwrap_or_default();
        lines.push(match d.status {
            Status::Ready => match d.id {
                // Ollama has no account: Ready means the server answered and has a model.
                "ollama" => format!("  [ok]   {}{version}, running with a chat model", d.name),
                // `agy` has no sign-in check, so Ready only means it is installed.
                "gemini" => format!("  [ok]   {}{version}, found{detail}", d.name),
                _ => format!("  [ok]   {}{version}, signed in", d.name),
            },
            Status::NotSignedIn => format!("  [warn] {}{version} is not signed in{detail}", d.name),
            Status::NotInstalled => format!("  [info] {} not found", d.name),
            Status::NotImplemented => format!("  [info] {} is not supported yet", d.name),
            Status::Error if d.id == "ollama" && d.detail.is_some() => {
                format!("  [warn] {}{version}{detail}", d.name)
            }
            Status::Error => format!("  [warn] {}{version} did not answer{detail}", d.name),
        });
    }
    if !found.iter().any(|d| d.status == Status::Ready) {
        lines.push(
            "  [info] no agent is ready; the map, paths, checkpoints and progress work \
             without one, only narration, Ask and semantic search need it"
                .into(),
        );
    }
    lines
}

/// Newest modification time of a source file under `repo`, skipping hidden
/// directories, `target`, `node_modules` and graphify's output.
fn newest_source(repo: &Path) -> Option<Newest> {
    const MAX_ENTRIES: usize = 100_000;
    let out = out_dir(repo);
    let mut stack = vec![repo.to_path_buf()];
    let mut newest = None;
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return Some(Newest::Partial);
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !name.starts_with('.')
                    && name != "target"
                    && name != "node_modules"
                    && path != out
                {
                    stack.push(path);
                }
            } else if kind.is_file()
                && is_source(&path)
                && let Ok(m) = entry.metadata().and_then(|m| m.modified())
            {
                newest = newest.max(Some(m));
            }
        }
    }
    newest.map(Newest::At)
}

enum Newest {
    At(SystemTime),
    Partial,
}

/// Files graphify indexes, by extension (code and docs).
fn is_source(path: &Path) -> bool {
    const EXTS: &[&str] = &[
        "rs", "py", "ts", "tsx", "js", "jsx", "mjs", "go", "java", "kt", "c", "h", "cc", "cpp",
        "hpp", "cs", "rb", "php", "swift", "scala", "svelte", "vue", "toml",
    ];
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTS.contains(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_lines_say_what_each_agent_is_and_what_none_means() {
        let ready = Detection::new("claude-code", "Claude Code", Status::Ready);
        let missing = Detection::new("codex", "Codex CLI", Status::NotInstalled);
        let lines = agent_lines(&[ready.clone(), missing.clone()]);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].starts_with("  [ok]") && lines[0].contains("Claude Code"));
        assert!(lines[1].starts_with("  [info]") && lines[1].contains("not found"));

        let lines = agent_lines(&[missing]);
        assert!(
            lines.last().unwrap().contains("no agent is ready"),
            "{lines:?}"
        );
    }

    #[test]
    fn agent_lines_fit_providers_without_an_account() {
        let line = |d: Detection| agent_lines(&[d])[0].clone();
        let ollama = Detection::new("ollama", "Ollama", Status::Ready);
        let l = line(ollama);
        assert!(l.contains("running") && !l.contains("signed in"), "{l}");
        let none = Detection::new("ollama", "Ollama", Status::Error)
            .with_detail("Ollama has no chat model installed; run `ollama pull <model>`");
        let l = line(none);
        assert!(
            l.contains("no chat model") && !l.contains("did not answer"),
            "{l}"
        );
        let agy = Detection::new("gemini", "Antigravity CLI", Status::Ready)
            .with_detail("`agy` has no sign-in check");
        let l = line(agy);
        assert!(l.contains("found") && !l.contains("signed in"), "{l}");
        let codex = Detection::new("codex", "Codex CLI", Status::Ready);
        assert!(line(codex).contains("signed in"));
    }
}
