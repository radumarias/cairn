//! The refresh of a system after a change in some of its members.
//!
//! Each changed member's graph is brought up to date once, and the graphs are
//! merged once: every changed member but the last goes through
//! `engine::ensure_graph`, the last through `engine::refresh_member`, which
//! runs graphify for it, restages each graph whose bytes differ from its
//! staged copy (the ones just updated among them) and merges. The members
//! that did not change are never run.

use std::path::{Path, PathBuf};
use std::time::Duration;

use cairn_core::NodeId;
use cairn_graph::engine::{self, Engine, Member, System};
use cairn_graph::load::{SourceRoots, SystemMember, load_system_graph};

use crate::state::{AppState, Snapshot};

/// Brings the members named in `changed` (sorted, at least one) up to date,
/// merges, loads, swaps the snapshot and returns the merged ids of the nodes
/// that were added, changed or removed.
///
/// An error names the repository and carries no directory path: every
/// member's directory reads as its name, the system's as `<system>`.
pub(super) fn refresh(
    state: &AppState,
    engine: &Engine,
    changed: &[&str],
    timeout: Duration,
) -> Result<Vec<NodeId>, String> {
    let old = state.snapshot();
    let home = state.repo_root().to_path_buf();
    let hide = Hide::new(&old, &home, engine);
    let fail = |names: &[&str], e: &dyn std::fmt::Display| hide.message(names, &e.to_string());
    let Some((last, first)) = changed.split_last() else {
        return Ok(Vec::new());
    };

    for &name in first {
        let root = old
            .roots()
            .root_of(name)
            .ok_or_else(|| fail(&[name], &"it is not a repository of this system"))?;
        engine::ensure_graph(engine, root, timeout).map_err(|e| fail(&[name], &e))?;
    }
    let system = System {
        home: home.clone(),
        members: old
            .roots()
            .roots()
            .into_iter()
            .filter_map(|(name, root)| {
                Some(Member {
                    name: name?.to_owned(),
                    root: root.to_path_buf(),
                })
            })
            .collect(),
    };
    let merged =
        engine::refresh_member(engine, &system, last, timeout).map_err(|e| fail(changed, &e))?;

    let loaded: Vec<SystemMember> = merged
        .members
        .iter()
        .map(|m| SystemMember {
            name: m.name.clone(),
            out_dir: m.out_dir.clone(),
        })
        .collect();
    let graph = load_system_graph(&merged.graph, &loaded).map_err(|e| fail(changed, &e))?;
    let roots = SourceRoots::system(
        merged
            .members
            .iter()
            .map(|m| (m.name.clone(), m.root.clone())),
    );
    let label = old.hierarchy().root().label.clone();
    let new = Snapshot::build_system(&home, &label, roots, graph).map_err(|e| fail(changed, &e))?;
    let ids = super::diff(&old, &new);
    state.replace_snapshot(new);
    Ok(ids)
}

/// Turns an error into an `UpdateFailed` message: it names the repository,
/// and no directory path of the machine is left in it.
struct Hide {
    /// What to replace and with what, longest first.
    swaps: Vec<(String, String)>,
}

impl Hide {
    fn new(snap: &Snapshot, home: &Path, engine: &Engine) -> Self {
        let mut swaps: Vec<(String, String)> = Vec::new();
        let mut add = |path: &Path, with: &str| {
            for p in forms(path) {
                if !p.is_empty() && !swaps.iter().any(|(s, _)| *s == p) {
                    swaps.push((p, with.to_owned()));
                }
            }
        };
        for (name, root) in snap.roots().roots() {
            add(root, name.unwrap_or("<repository>"));
        }
        add(home, "<system>");
        add(&engine.bin, "graphify");
        // The longest first, so a member inside the system directory reads as
        // its name and not as `<system>/<dir>`.
        swaps.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        Self { swaps }
    }

    /// `repository `<name>`: <text>`, unless the text already names one.
    fn message(&self, names: &[&str], text: &str) -> String {
        let text = if text.starts_with("repository `") {
            text.to_owned()
        } else {
            let list: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
            match list.as_slice() {
                [one] => format!("repository {one}: {text}"),
                _ => format!("repositories {}: {text}", list.join(", ")),
            }
        };
        self.swaps
            .iter()
            .fold(text, |t, (from, to)| t.replace(from.as_str(), to))
    }
}

/// The ways a directory can be spelled in a message: as given, canonical, and
/// either without Windows' `\\?\` prefix or with `/` separators.
fn forms(path: &Path) -> Vec<String> {
    let mut paths: Vec<PathBuf> = vec![path.to_path_buf()];
    if let Ok(c) = path.canonicalize() {
        paths.push(c);
    }
    let mut out = Vec::new();
    for p in paths {
        let s = p.to_string_lossy().into_owned();
        let s = s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s);
        out.push(s.replace('\\', "/"));
        out.push(s);
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_names_the_repository_and_no_directory() {
        let hide = Hide {
            swaps: vec![
                ("/w/home/cli".into(), "cli".into()),
                ("/w/home".into(), "<system>".into()),
            ],
        };
        assert_eq!(
            hide.message(
                &["cli"],
                "graphify update failed: cannot read /w/home/cli/src/a.rs"
            ),
            "repository `cli`: graphify update failed: cannot read cli/src/a.rs"
        );
        assert_eq!(
            hide.message(&["cli", "core"], "merge failed in /w/home/.cairn/system"),
            "repositories `cli`, `core`: merge failed in <system>/.cairn/system"
        );
        assert_eq!(
            hide.message(&["cli", "core"], "repository `core`: it has no graph yet"),
            "repository `core`: it has no graph yet"
        );
    }
}
