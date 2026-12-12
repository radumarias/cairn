//! `getDiff`: the nodes that changed since a git revision and their blast
//! radius. Git runs as a child process with a fixed argument list and no
//! shell; no agent is involved.
//!
//! In a system each member has a git history of its own: `repo` names the
//! member, git runs in its directory, and the paths git gives are read as
//! `<name>/<path>`, the way the system's graph names files. The blast radius
//! may reach into the other members.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::process::{Command, Stdio};

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::api::{DiffOverlay, DiffStatus};
use cairn_core::{Error, HierarchyId, Node, NodeId, NodeKind};
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::source;
use crate::state::{AppState, Snapshot};

/// The branches tried, in order, for the default branch when `origin/HEAD` is not set.
const DEFAULT_BRANCHES: [&str; 4] = ["origin/main", "origin/master", "main", "master"];

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/diff", get(get_diff))
}

#[derive(Deserialize)]
struct DiffQuery {
    base: Option<String>,
    repo: Option<String>,
}

async fn get_diff(
    State(state): State<AppState>,
    query: Result<Query<DiffQuery>, QueryRejection>,
) -> ApiResult<DiffOverlay> {
    // A query that does not parse is an `invalid_request` `ErrorBody`, as on every other route.
    let DiffQuery { base, repo } = query.map_err(|e| Error::InvalidRequest(e.body_text()))?.0;
    if let Some(b) = &base
        && (b.is_empty() || b.starts_with('-') || b.contains('\0'))
    {
        return Err(Error::InvalidRequest("base is not a git revision".into()).into());
    }
    let snap = state.snapshot();
    // The directory git runs in, and the member whose name prefixes its paths.
    let (root, member) = if snap.roots().is_system() {
        let name = repo.ok_or_else(|| {
            Error::InvalidRequest("repo is required: name the repository to compare".into())
        })?;
        // The value is not shown: it may be any text.
        let root = snap.roots().root_of(&name).ok_or_else(|| {
            Error::InvalidRequest("repo names no repository of this system".into())
        })?;
        (root.to_owned(), Some(name))
    } else {
        if repo.is_some() {
            return Err(Error::InvalidRequest(
                "repo is only read when a system of repositories is served".into(),
            )
            .into());
        }
        (state.repo_root().to_owned(), None)
    };
    let overlay = tokio::task::spawn_blocking(move || {
        overlay(&root, member.as_deref(), &snap, base.as_deref())
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))??;
    Ok(Json(overlay))
}

/// What git says changed: lines per file (new numbering) and files changed whole.
#[derive(Debug, Default, PartialEq, Eq)]
struct Changes {
    /// For each file, the hunks as `(start, count)` of the new side.
    hunks: BTreeMap<String, Vec<(u32, u32)>>,
    whole: HashSet<String>,
}

/// The overlay of the work tree at `root`. In a system `member` is the name
/// of the repository at `root`, and the changes are lifted to its files.
fn overlay(
    root: &Path,
    member: Option<&str>,
    snap: &Snapshot,
    base: Option<&str>,
) -> Result<DiffOverlay, ApiError> {
    let Some((base, mut changes)) = changes(root, base)? else {
        return Ok(DiffOverlay {
            status: DiffStatus::GitRequired,
            base: None,
            changed: vec![],
            affected: vec![],
            changed_items: vec![],
            affected_items: vec![],
            nodes: vec![],
        });
    };
    if let Some(name) = member {
        changes = changes.in_member(name);
    }
    Ok(build(snap, base, &changes))
}

impl Changes {
    /// The same changes with each path as the system names it: `<name>/<path>`.
    fn in_member(self, name: &str) -> Self {
        let lift = |p: String| format!("{name}/{p}");
        Self {
            hunks: self.hunks.into_iter().map(|(p, h)| (lift(p), h)).collect(),
            whole: self.whole.into_iter().map(lift).collect(),
        }
    }
}

fn build(snap: &Snapshot, base: String, changes: &Changes) -> DiffOverlay {
    // Changed nodes, in the order of their files and lines.
    let mut hit: Vec<(String, u32, &Node)> = Vec::new();
    for node in snap.graph().nodes() {
        let Some(node) = snap.node(&node.id) else {
            continue;
        };
        let Some(file) = node.file.as_deref().and_then(source::normalise) else {
            continue;
        };
        let in_hunks = changes.hunks.get(&file);
        let touched = changes.whole.contains(&file)
            || in_hunks.is_some_and(|hunks| match node.span {
                // A file node stands for the whole file, whatever its span says (a file
                // in no parsed language keeps graphify's one-line span), and a node
                // without a span cannot be placed: any change in the file counts.
                _ if node.kind == NodeKind::File => true,
                None => true,
                Some(s) => hunks.iter().any(|&(start, count)| {
                    if count > 0 {
                        start <= s.end && start + count > s.start
                    } else {
                        // Lines removed after line `start`: inside when the span holds both neighbours.
                        (start == 0 && s.start <= 1) || (s.start <= start && start < s.end)
                    }
                }),
            });
        if touched {
            hit.push((file, node.span.map_or(0, |s| s.start), node));
        }
    }
    hit.sort_by(|a, b| (&a.0, a.1, &a.2.id).cmp(&(&b.0, b.1, &b.2.id)));
    let changed: Vec<NodeId> = hit.iter().map(|h| h.2.id.clone()).collect();

    // Blast radius: everything that reaches a changed node over an edge that is
    // not containment, nearest first. One breadth-first walk from all changed
    // nodes at once. Unlike `query::affected` it skips two kinds of edge. One
    // with no direction (`same_type_as`) says two things are alike, not that
    // one depends on the other, so it is not followed either way. And in a
    // system the walk does not pass through an external node: graphify
    // shares one stub among all members, so it would join unrelated
    // repositories.
    let graph = snap.graph();
    let system = snap.roots().is_system();
    let external =
        |id: &NodeId| system && snap.node(id).is_some_and(|n| n.kind == NodeKind::External);
    let mut callers: HashMap<&NodeId, Vec<&NodeId>> = HashMap::new();
    for e in graph
        .edges()
        .filter(|e| !e.relation.is_containment() && !e.relation.is_undirected())
        .filter(|e| !external(&e.source))
    {
        callers.entry(&e.target).or_default().push(&e.source);
    }
    let mut seen: HashSet<&NodeId> = changed.iter().collect();
    let mut queue: std::collections::VecDeque<&NodeId> = changed.iter().collect();
    let mut affected: Vec<NodeId> = Vec::new();
    while let Some(id) = queue.pop_front() {
        for &caller in callers.get(id).into_iter().flatten() {
            if seen.insert(caller) {
                affected.push(caller.clone());
                queue.push_back(caller);
            }
        }
    }

    let items = |ids: &[NodeId]| -> Vec<HierarchyId> {
        let tree = snap.hierarchy();
        let mut marked: HashSet<&HierarchyId> = HashSet::new();
        for id in ids {
            if let Some(item) = tree.item_of_node(id) {
                marked.extend(tree.ancestors(&item.id).into_iter().map(|i| &i.id));
            }
        }
        // Pre-order: a parent before its children.
        tree.items()
            .filter(|i| marked.contains(&i.id))
            .map(|i| i.id.clone())
            .collect()
    };
    let changed_items = items(&changed);
    let affected_items = items(&affected);

    let mut seen = HashSet::new();
    let nodes: Vec<Node> = changed
        .iter()
        .chain(&affected)
        .filter(|id| seen.insert(*id))
        .filter_map(|id| snap.node(id).cloned())
        .collect();

    DiffOverlay {
        status: DiffStatus::Ready,
        base: Some(base),
        changed,
        affected,
        changed_items,
        affected_items,
        nodes,
    }
}

/// Runs git in `root` with a fixed argument list. `None` when git cannot run
/// or exits non-zero.
fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        // It overrides `-U0` and would add context lines to every hunk.
        .env_remove("GIT_DIFF_OPTS")
        .args([
            "-c",
            "core.quotePath=false",
            "-c",
            "diff.external=",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn git_text(root: &Path, args: &[&str]) -> Option<String> {
    let out = git(root, args)?;
    Some(String::from_utf8_lossy(&out).trim().to_owned())
}

/// The commit `rev` names, as its full hash.
fn commit_of(root: &Path, rev: &str) -> Option<String> {
    let spec = format!("{rev}^{{commit}}");
    git_text(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ],
    )
    .filter(|s| !s.is_empty())
}

/// The base commit and the changes since it; `None` when there is nothing to
/// compare with (no git, no work tree, no commit).
fn changes(root: &Path, base: Option<&str>) -> Result<Option<(String, Changes)>, ApiError> {
    if git_text(root, &["rev-parse", "--is-inside-work-tree"]).as_deref() != Some("true") {
        return Ok(None);
    }
    let Some(head) = commit_of(root, "HEAD") else {
        return Ok(None);
    };
    let base = match base {
        Some(b) => commit_of(root, b)
            .ok_or_else(|| Error::InvalidRequest(format!("{b} is not a git commit")))?,
        None => default_base(root).unwrap_or(head),
    };

    let patch = git(
        root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--no-color",
            "--no-renames",
            "--relative",
            "-U0",
            // `diff.interHunkContext` would fuse nearby hunks with the lines between them.
            "--inter-hunk-context=0",
            &base,
            "--",
        ],
    )
    .ok_or_else(|| Error::Internal("git diff failed".into()))?;
    let mut out = Changes {
        hunks: parse_patch(&String::from_utf8_lossy(&patch)),
        ..Changes::default()
    };
    // Files with no usable hunk (binary, empty, mode-only, a quoted name) count as changed in whole.
    let names = git(
        root,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--relative",
            &base,
            "--",
        ],
    )
    .ok_or_else(|| Error::Internal("git diff failed".into()))?;
    for name in names.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        if let Some(p) = source::normalise(&String::from_utf8_lossy(name))
            && out.hunks.get(&p).is_none_or(Vec::is_empty)
        {
            out.whole.insert(p);
        }
    }
    let untracked = git(root, &["ls-files", "--others", "--exclude-standard", "-z"])
        .ok_or_else(|| Error::Internal("git ls-files failed".into()))?;
    for path in untracked.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        if let Some(p) = source::normalise(&String::from_utf8_lossy(path)) {
            out.whole.insert(p);
        }
    }
    Ok(Some((base, out)))
}

/// The merge base of `HEAD` and the default branch; `None` when there is no
/// default branch to compare with.
fn default_base(root: &Path) -> Option<String> {
    let from_remote = git_text(
        root,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    )
    .filter(|s| !s.is_empty());
    from_remote
        .into_iter()
        .chain(DEFAULT_BRANCHES.iter().map(|s| (*s).to_owned()))
        .find_map(|branch| {
            commit_of(root, &branch)?;
            git_text(root, &["merge-base", "HEAD", &branch])
                .filter(|s| !s.is_empty())
                .and_then(|s| commit_of(root, &s))
        })
}

/// The new-side hunks of a zero-context patch, by file. Deleted files have none.
fn parse_patch(patch: &str) -> BTreeMap<String, Vec<(u32, u32)>> {
    let mut out: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    let mut file: Option<String> = None;
    let mut after_old = false;
    for line in patch.lines() {
        let header = std::mem::take(&mut after_old);
        if line.starts_with("diff --git ") {
            file = None;
        } else if line.starts_with("--- ") && file.is_none() {
            after_old = true;
        } else if let (true, Some(path)) = (header, line.strip_prefix("+++ ")) {
            // Git adds a tab after a path that holds a space.
            let path = path.trim_end_matches('\t');
            file = path
                .strip_prefix("b/")
                .and_then(source::normalise)
                .inspect(|f| {
                    out.entry(f.clone()).or_default();
                });
        } else if let (Some(f), Some(rest)) = (&file, line.strip_prefix("@@ "))
            && let Some(plus) = rest.split(' ').find(|p| p.starts_with('+'))
        {
            let mut it = plus[1..].split(',');
            let start = it.next().and_then(|s| s.parse().ok());
            let count = it.next().map_or(Some(1), |s| s.parse().ok());
            if let (Some(start), Some(count)) = (start, count) {
                out.entry(f.clone()).or_default().push((start, count));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_hunks() {
        let p = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n\
                 @@ -3 +3 @@ fn x\n-a\n+b\n@@ -10,2 +10,0 @@\n-x\n-y\n@@ -20,0 +21,3 @@\n+1\n+2\n+3\n\
                 diff --git a/gone.rs b/gone.rs\n--- a/gone.rs\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n";
        let h = parse_patch(p);
        assert_eq!(h["src/a.rs"], vec![(3, 1), (10, 0), (21, 3)]);
        assert!(!h.contains_key("gone.rs"));
    }
}
