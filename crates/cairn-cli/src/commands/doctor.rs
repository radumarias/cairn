//! `cairn doctor`: diagnose the setup. Needs no graphify to run.

use std::path::Path;
use std::time::SystemTime;

use cairn_agent::{Detection, Status};
use cairn_graph::engine;

use super::out_dir;

/// What doctor found.
#[derive(Debug)]
pub struct Report {
    /// The text to print.
    pub text: String,
    /// False when something required is missing.
    pub ok: bool,
}

/// Diagnoses graphify and the graph of `repo`.
pub fn diagnose(repo: &Path) -> Report {
    let mut text = String::new();
    let mut ok = true;
    let mut line = |s: String| {
        text.push_str(&s);
        text.push('\n');
    };

    line("graphify".into());
    match engine::locate() {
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

    if !repo.is_dir() {
        ok = false;
        line(format!(
            "repository {}\n  [fail] not a directory",
            repo.display()
        ));
        return Report { text, ok };
    }
    if let Err(e) = crate::config::Config::load(repo) {
        ok = false;
        line(format!("config\n  [fail] {e}"));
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

    line("agents".into());
    for l in agent_lines(&detect_agents()) {
        line(l);
    }
    // No agent is not a failure: everything but the prose works without one.
    Report { text, ok }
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
            Status::Ready => format!("  [ok]   {}{version}, signed in", d.name),
            Status::NotSignedIn => format!("  [warn] {}{version} is not signed in{detail}", d.name),
            Status::NotInstalled => format!("  [info] {} not found", d.name),
            Status::NotImplemented => format!("  [info] {} is not supported yet", d.name),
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
}
