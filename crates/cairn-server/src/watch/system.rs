//! The refresh of a system after a change in some of its members.
//!
//! Each changed member's graph is brought up to date once, and the graphs are
//! merged once: every changed member but the last goes through
//! `engine::ensure_graph`, the last through `engine::refresh_member`, which
//! runs graphify for it, restages each graph whose bytes differ from its
//! staged copy (the ones just updated among them) and merges. The members
//! that did not change are never run.
//!
//! Before graphify runs for any member, the checks `engine::merge` makes
//! before it lets graphify write are made here too ([`preflight`]), since
//! `ensure_graph` makes none of them. When graphify fails for one member the
//! others still run, so that every changed graph is current on disk; nothing
//! is merged, the served snapshot stays, and the next refresh (of any member)
//! restages and merges them all.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use cairn_core::{Error, NodeId};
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
    let fail_with = |names: &[&str], e: &Error| hide.message(names, &said(e));
    let Some((last, first)) = changed.split_last() else {
        return Ok(Vec::new());
    };

    preflight(old.roots(), std::env::var_os(engine::OUT_ENV).as_deref())
        .map_err(|e| fail(changed, &e))?;
    let mut failed: Vec<String> = Vec::new();
    for &name in first {
        let Some(root) = old.roots().root_of(name) else {
            failed.push(fail(&[name], &"it is not a repository of this system"));
            continue;
        };
        if let Err(e) = engine::ensure_graph(engine, root, timeout) {
            failed.push(fail_with(&[name], &e));
        }
    }
    if !failed.is_empty() {
        // No merge: bring the last one's graph up to date as well, so the
        // next refresh finds every changed graph current.
        if let Some(root) = old.roots().root_of(last)
            && let Err(e) = engine::ensure_graph(engine, root, timeout)
        {
            failed.push(fail_with(&[last], &e));
        }
        return Err(failed.join("; "));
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
    let merged = engine::refresh_member(engine, &system, last, timeout)
        .map_err(|e| fail_with(changed, &e))?;

    let loaded: Vec<SystemMember> = merged
        .members
        .iter()
        .map(|m| SystemMember {
            name: m.name.clone(),
            out_dir: m.out_dir.clone(),
        })
        .collect();
    let graph = load_system_graph(&merged.graph, &loaded).map_err(|e| fail_with(changed, &e))?;
    let roots = SourceRoots::system(
        merged
            .members
            .iter()
            .map(|m| (m.name.clone(), m.root.clone())),
    );
    let label = old.hierarchy().root().label.clone();
    let new =
        Snapshot::build_system(&home, &label, roots, graph).map_err(|e| fail_with(changed, &e))?;
    let ids = super::diff(&old, &new);
    state.replace_snapshot(new);
    Ok(ids)
}

/// What an error says, without the "internal error: " its display adds, so
/// that a message the engine already began with the repository's name keeps
/// it at the front.
fn said(e: &Error) -> String {
    match e {
        Error::Internal(m) => m.clone(),
        other => other.to_string(),
    }
}

/// What `engine::merge` checks before graphify writes in a member: a
/// `GRAPHIFY_OUT` that is relative and has no `..`, and an output directory
/// that lies inside its member (a link must not lead it out) and is no other
/// member's. A directory not created yet is checked through its deepest
/// existing ancestor, where graphify would create it.
fn preflight(roots: &SourceRoots, out_env: Option<&OsStr>) -> Result<(), String> {
    let out = Path::new(
        out_env
            .filter(|o| !o.is_empty())
            .unwrap_or(OsStr::new("graphify-out")),
    );
    if out.has_root()
        || out
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(format!(
            "{} must be a relative path with no `..` when several repositories are merged",
            engine::OUT_ENV
        ));
    }
    let mut seen: Vec<(PathBuf, &str)> = Vec::new();
    for (name, root) in roots.roots() {
        let name = name.unwrap_or_default();
        let outside =
            || format!("repository `{name}`: its graphify output directory leads outside it");
        let root = root
            .canonicalize()
            .map_err(|e| format!("repository `{name}`: cannot resolve its directory: {e}"))?;
        let wanted = root.join(out);
        let Ok(dir) = wanted.canonicalize() else {
            let base = wanted
                .ancestors()
                .skip(1)
                .find_map(|a| a.canonicalize().ok());
            if !base.is_some_and(|b| b.starts_with(&root)) {
                return Err(outside());
            }
            continue;
        };
        if !dir.starts_with(&root) {
            return Err(outside());
        }
        if let Some((_, other)) = seen.iter().find(|(d, _)| *d == dir) {
            return Err(format!(
                "repositories `{other}` and `{name}` share one graphify output directory"
            ));
        }
        seen.push((dir, name));
    }
    Ok(())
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
        // Whatever else graphify may name: its own files under the user's
        // home or the temporary directory.
        add(&std::env::temp_dir(), "<tmp>");
        if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
            && Path::new(&h).has_root()
        {
            add(Path::new(&h), "~");
        }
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
            .fold(text, |t, (from, to)| replace_path(&t, from, to))
    }
}

/// Whether `c` can continue a file or directory name.
fn in_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '.')
}

/// `text` with each whole occurrence of the path `from` replaced by `to`: one
/// that neither continues a longer name nor is the tail of a longer path, so
/// `/w/app` is replaced in `/w/app/x` and `/w/app.` but not in `/w/app-old`.
fn replace_path(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (i, _) in text.match_indices(from) {
        if i < done {
            continue;
        }
        let end = i + from.len();
        let before = text[..i].chars().next_back();
        let mut after = text[end..].chars();
        let starts = !before.is_some_and(|c| in_name(c) || matches!(c, '/' | '\\'));
        let ends = match after.next() {
            None => true,
            // A full stop that ends a sentence is no part of the name.
            Some('.') => !after.next().is_some_and(in_name),
            Some(c) => !in_name(c),
        };
        if starts && ends {
            out.push_str(&text[done..i]);
            out.push_str(to);
            done = end;
        }
    }
    out.push_str(&text[done..]);
    out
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
        assert_eq!(
            hide.message(
                &["cli"],
                "no /w/home/cli. Also /w/home/cli-old and /x/w/home/cli"
            ),
            "repository `cli`: no cli. Also <system>/cli-old and /x/w/home/cli"
        );
    }

    #[test]
    fn preflight_refuses_an_output_that_leaves_its_member() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        for r in [&a, &b] {
            std::fs::create_dir_all(r.join("graphify-out")).unwrap();
        }
        let roots = SourceRoots::system([("a", a.clone()), ("b", b.clone())]);
        assert_eq!(preflight(&roots, None), Ok(()));
        assert_eq!(preflight(&roots, Some(OsStr::new("not-yet"))), Ok(()));
        for bad in ["/abs", "../shared", "x/../../y"] {
            assert!(preflight(&roots, Some(OsStr::new(bad))).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::fs::remove_dir(b.join("graphify-out")).unwrap();
            std::os::unix::fs::symlink(a.join("graphify-out"), b.join("graphify-out")).unwrap();
            let e = preflight(&roots, None).unwrap_err();
            assert!(e.contains("`b`") && e.contains("leads outside"), "{e}");
        }
    }
}
