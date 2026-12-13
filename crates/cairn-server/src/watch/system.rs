//! The refresh of a system after a change in some of its members.
//!
//! Each changed member's graph is brought up to date once, several members
//! at a time (`engine::ensure_graph`), and the graphs are merged once
//! (`engine::merge_current`, which runs no graphify and restages each graph
//! whose bytes differ from its staged copy, the ones just updated among
//! them). The members that did not change are never run. The next snapshot
//! is built from the previous one ([`Snapshot::rebuild_system`]): only the
//! source files whose bytes changed are parsed again, and the result is what
//! a full build gives.
//!
//! Before graphify runs for any member, the checks `engine::merge` makes
//! before it lets graphify write are made here too ([`preflight`]), since
//! `ensure_graph` makes none of them. When graphify fails for one member the
//! others still run, so that every changed graph is current on disk; nothing
//! is merged, the served snapshot stays, and the next refresh (of any member)
//! runs the failed ones again, then restages and merges them all.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use cairn_core::{Error, NodeId};
use cairn_graph::engine::{self, Engine, GraphOutcome, Member, System};
use cairn_graph::load::{SourceRoots, SystemMember, load_system_graph};

use crate::state::{AppState, Snapshot};

/// Why a refresh of a system failed.
#[derive(Debug)]
pub(super) struct Failure {
    /// The `UpdateFailed` message: it names the repository and carries no
    /// directory path (a member's directory reads as its name, the system's
    /// as `<system>`).
    pub(super) message: String,
    /// The members whose graph may not be current on disk: graphify failed
    /// for them, or did not run. A failed merge or load needs no member run
    /// again: the next refresh merges every graph that differs from its
    /// staged copy.
    pub(super) stale: Vec<String>,
}

/// Brings the members named in `changed` (sorted, at least one) up to date,
/// merges, loads, swaps the snapshot and returns the merged ids of the nodes
/// that were added, changed or removed.
pub(super) fn refresh(
    state: &AppState,
    engine: &Engine,
    changed: &[&str],
    timeout: Duration,
) -> Result<Vec<NodeId>, Failure> {
    let old = state.snapshot();
    let home = state.repo_root().to_path_buf();
    let hide = Hide::new(&old, &home, engine);
    let failure = |names: &[&str], text: &str, stale: &[&str]| Failure {
        message: hide.message(names, text),
        stale: stale.iter().map(|s| (*s).to_owned()).collect(),
    };
    if changed.is_empty() {
        return Ok(Vec::new());
    }

    if changed
        .iter()
        .any(|name| old.roots().root_of(name).is_none())
    {
        return Err(failure(
            changed,
            "the repository to refresh is not declared",
            changed,
        ));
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
    // Every check the engine makes before graphify writes, before it runs
    // for any member.
    preflight(old.roots(), std::env::var_os(engine::OUT_ENV).as_deref())
        .map_err(|e| failure(changed, &e, changed))?;
    engine::check_system(&system).map_err(|e| failure(changed, &said(&e), changed))?;
    let failed: Vec<(String, &str)> = update_all(old.roots(), changed, |root| {
        engine::ensure_graph(engine, root, timeout)
    })
    .into_iter()
    .map(|(name, e)| (hide.message(&[name], &said(&e)), name))
    .collect();
    if !failed.is_empty() {
        // No merge: every graph that ran is current, and the next refresh
        // runs the failed ones again.
        let message: Vec<&str> = failed.iter().map(|(m, _)| m.as_str()).collect();
        return Err(Failure {
            message: message.join("; "),
            stale: failed.iter().map(|(_, n)| (*n).to_owned()).collect(),
        });
    }
    // A failure here may be in a graph graphify just wrote (an invalid
    // `graph.json`): the changed members run again with the next change.
    let merged = engine::merge_current(engine, &system, timeout)
        .map_err(|e| failure(changed, &said(&e), changed))?;

    let loaded: Vec<SystemMember> = merged
        .members
        .iter()
        .map(|m| SystemMember {
            name: m.name.clone(),
            out_dir: m.out_dir.clone(),
        })
        .collect();
    let graph =
        load_system_graph(&merged.graph, &loaded).map_err(|e| failure(changed, &said(&e), &[]))?;
    let roots = SourceRoots::system(
        merged
            .members
            .iter()
            .map(|m| (m.name.clone(), m.root.clone())),
    );
    let label = old.hierarchy().root().label.clone();
    let new = old
        .rebuild_system(&home, &label, roots, graph)
        .map_err(|e| failure(changed, &said(&e), &[]))?;
    let ids = super::diff(&old, &new);
    state.replace_snapshot(new);
    Ok(ids)
}

/// Runs `update` for the root of each member in `names`, up to
/// [`engine::PARALLEL_RUNS`] at once (as a merge runs them), and returns the members it failed for with
/// their errors, in the order of `names`. A failure stops no other run, so
/// every graph that can be brought up to date is. A name with no root is
/// skipped.
fn update_all<'n>(
    roots: &SourceRoots,
    names: &[&'n str],
    update: impl Fn(&Path) -> Result<GraphOutcome, Error> + Sync,
) -> Vec<(&'n str, Error)> {
    let todo: Vec<(&str, &Path)> = names
        .iter()
        .filter_map(|&name| Some((name, roots.root_of(name)?)))
        .collect();
    let next = AtomicUsize::new(0);
    let failed: Mutex<Vec<(usize, Error)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..engine::PARALLEL_RUNS.min(todo.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(_, root)) = todo.get(i) else {
                        break;
                    };
                    if let Err(e) = update(root) {
                        failed
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push((i, e));
                    }
                }
            });
        }
    });
    let mut failed = failed.into_inner().unwrap_or_else(PoisonError::into_inner);
    failed.sort_by_key(|(i, _)| *i);
    failed.into_iter().map(|(i, e)| (todo[i].0, e)).collect()
}

/// What an error says, with the repository first when the engine named one:
/// `repository `core`: invalid graph: ...`, not `invalid graph: repository
/// `core`: ...`. An internal error's "internal error: " is dropped.
fn said(e: &Error) -> String {
    let text = match e {
        Error::Internal(m) => return m.clone(),
        other => other.to_string(),
    };
    if let Some((kind, rest)) = text.split_once(": ")
        && names_a_repository(rest)
        && let Some((who, what)) = rest.split_once("`: ")
    {
        return format!("{who}`: {kind}: {what}");
    }
    text
}

fn names_a_repository(text: &str) -> bool {
    text.starts_with("repository `") || text.starts_with("repositories `")
}

/// What `engine::merge` checks before graphify writes in a member: a
/// `GRAPHIFY_OUT` that is relative and has no `..`, and an output directory
/// that lies inside its member (a link must not lead it out) and is no other
/// member's. A directory not created yet is checked through its deepest
/// existing ancestor, where graphify would create it. The refresh then has
/// `engine::check_system` make these checks and the rest (names, directories
/// that nest or share) again, before graphify runs for any member.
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
        let dir = match wanted.canonicalize() {
            Ok(dir) => dir,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let base = wanted
                    .ancestors()
                    .skip(1)
                    .find_map(|a| a.canonicalize().ok());
                if !base.is_some_and(|b| b.starts_with(&root)) {
                    return Err(outside());
                }
                continue;
            }
            Err(e) => {
                return Err(format!(
                    "repository `{name}`: cannot open its graphify output directory: {e}"
                ));
            }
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
        let text = if names_a_repository(text) {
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
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let s = p.to_string_lossy().into_owned();
        // Windows' `\\?\` spelling, whole, and the path without it.
        if s.starts_with(r"\\?\") {
            out.push(s.trim_end_matches('\\').to_owned());
        }
        let s = s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s);
        // `TMPDIR` ends with a separator on macOS; the path is the same.
        let s = match s.trim_end_matches(['/', '\\']) {
            "" => s,
            trimmed => trimmed.to_owned(),
        };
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
    fn the_repository_comes_first_and_a_trailing_separator_is_no_part_of_a_path() {
        let hide = Hide { swaps: vec![] };
        let bad = Error::InvalidGraph("repository `core`: bad".into());
        assert_eq!(
            hide.message(&["cli"], &said(&bad)),
            "repository `core`: invalid graph: bad"
        );
        let shared = "repositories `a` and `b` share one directory";
        assert_eq!(hide.message(&["cli"], shared), shared);
        let dir = tempfile::tempdir().unwrap();
        let with_slash = format!("{}/", dir.path().display());
        assert!(
            forms(Path::new(&with_slash))
                .iter()
                .all(|f| !f.ends_with('/'))
        );
    }

    #[test]
    fn update_all_runs_members_at_once_and_reports_every_failure_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["a", "b", "c", "d", "e"];
        let roots = SourceRoots::system(names.map(|n| (n, dir.path().join(n))));
        let (now, most, ran) = (
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            Mutex::new(Vec::new()),
        );
        let failed = update_all(&roots, &["e", "a", "c", "nobody", "b"], |root| {
            let at = now.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(at, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(100));
            now.fetch_sub(1, Ordering::SeqCst);
            let name = root.file_name().unwrap().to_string_lossy().into_owned();
            ran.lock().unwrap().push(name.clone());
            if name == "a" || name == "e" {
                Err(Error::Internal(format!("{name} broke")))
            } else {
                Ok(GraphOutcome::Updated)
            }
        });
        let failed: Vec<(&str, String)> = failed
            .into_iter()
            .map(|(n, e)| (n, e.to_string()))
            .collect();
        assert_eq!(
            failed,
            [
                ("e", "internal error: e broke".to_owned()),
                ("a", "internal error: a broke".to_owned())
            ]
        );
        let mut ran = ran.into_inner().unwrap();
        ran.sort();
        assert_eq!(
            ran,
            ["a", "b", "c", "e"],
            "every member with a root ran once"
        );
        assert!(most.load(Ordering::SeqCst) > 1, "the runs overlapped");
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
