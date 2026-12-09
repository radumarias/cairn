//! `getDiff`: the nodes that changed since a git revision and their blast
//! radius. Git runs as a child process with a fixed argument list and no
//! shell; no agent is involved.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::process::{Command, Stdio};

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::api::{DiffOverlay, DiffStatus};
use cairn_core::{Error, HierarchyId, Node, NodeId, Relation};
use cairn_graph::query;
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
}

async fn get_diff(
    State(state): State<AppState>,
    query: axum::extract::Query<DiffQuery>,
) -> ApiResult<DiffOverlay> {
    let base = query.0.base;
    if let Some(b) = &base
        && (b.is_empty() || b.starts_with('-') || b.contains('\0'))
    {
        return Err(Error::InvalidRequest("base is not a git revision".into()).into());
    }
    let snap = state.snapshot();
    let root = state.repo_root().to_owned();
    let overlay = tokio::task::spawn_blocking(move || overlay(&root, &snap, base.as_deref()))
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

fn overlay(root: &Path, snap: &Snapshot, base: Option<&str>) -> Result<DiffOverlay, ApiError> {
    let Some((base, changes)) = changes(root, base)? else {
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
    Ok(build(snap, base, &changes))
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
                // Without a span the node cannot be placed: any change in its file counts.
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
    // not containment, nearest first.
    let graph = snap.graph();
    let relations: Vec<Relation> = {
        let mut seen = HashSet::new();
        graph
            .edges()
            .filter(|e| !e.relation.is_containment())
            .filter(|e| seen.insert(e.relation.clone()))
            .map(|e| e.relation.clone())
            .collect()
    };
    let changed_set: HashSet<&NodeId> = changed.iter().collect();
    let mut dist: HashMap<NodeId, (u32, usize)> = HashMap::new();
    if !relations.is_empty() {
        for id in &changed {
            for a in query::affected(graph, id, None, &relations).unwrap_or_default() {
                if changed_set.contains(&a.node.id) {
                    continue;
                }
                let next = dist.len();
                let e = dist.entry(a.node.id.clone()).or_insert((a.distance, next));
                e.0 = e.0.min(a.distance);
            }
        }
    }
    let mut ranked: Vec<(&NodeId, (u32, usize))> = dist.iter().map(|(k, v)| (k, *v)).collect();
    ranked.sort_by_key(|&(_, v)| v);
    let affected: Vec<NodeId> = ranked.into_iter().map(|(k, _)| k.clone()).collect();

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
        .args(["-c", "core.quotePath=false", "-c", "diff.external="])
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
            "--no-color",
            "--no-renames",
            "--relative",
            "-U0",
            &base,
            "--",
        ],
    )
    .ok_or_else(|| Error::Internal("git diff failed".into()))?;
    let mut out = Changes {
        hunks: parse_patch(&String::from_utf8_lossy(&patch)),
        ..Changes::default()
    };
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
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            file = None;
        } else if let Some(path) = line.strip_prefix("+++ ") {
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
