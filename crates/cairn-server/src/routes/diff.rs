//! `getDiff`: the nodes that changed since a git revision and their blast
//! radius. Git runs as a child process with a fixed argument list and no
//! shell; no agent is involved.
//!
//! In a system each member has a git history of its own: `repo` names the
//! member, git runs in its directory, and the paths git gives are read as
//! `<name>/<path>`, the way the system's graph names files. The blast radius
//! may reach into the other members.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::api::{DiffOverlay, DiffStatus};
use cairn_core::{Error, HierarchyId, Node, NodeId, NodeKind};
use cairn_graph::git::{self, Hunks};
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
        changes = in_member(changes, name);
    }
    Ok(build(snap, base, &changes))
}

/// The same changes with each path as the system names it: `<name>/<path>`.
fn in_member(hunks: Hunks, name: &str) -> Hunks {
    let lift = |p: String| format!("{name}/{p}");
    Hunks {
        ranges: hunks
            .ranges
            .into_iter()
            .map(|(p, r)| (lift(p), r))
            .collect(),
        whole: hunks.whole.into_iter().map(lift).collect(),
    }
}

fn build(snap: &Snapshot, base: String, changes: &Hunks) -> DiffOverlay {
    // Changed nodes, in the order of their files and lines.
    let mut hit: Vec<(String, u32, &Node)> = Vec::new();
    for node in snap.graph().nodes() {
        let Some(node) = snap.node(&node.id) else {
            continue;
        };
        let Some(file) = node.file.as_deref().and_then(source::normalise) else {
            continue;
        };
        let in_hunks = changes.ranges.get(&file);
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

/// The commit `rev` names, as its full hash.
fn commit_of(root: &Path, rev: &str) -> Option<String> {
    let spec = format!("{rev}^{{commit}}");
    git::text(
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
fn changes(root: &Path, base: Option<&str>) -> Result<Option<(String, Hunks)>, ApiError> {
    if git::text(root, &["rev-parse", "--is-inside-work-tree"]).as_deref() != Some("true") {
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

    let found = git::changes(root, &base).map_err(|_| Error::Internal("git diff failed".into()))?;
    Ok(Some((base, found)))
}

/// The merge base of `HEAD` and the default branch; `None` when there is no
/// default branch to compare with.
fn default_base(root: &Path) -> Option<String> {
    let from_remote = git::text(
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
            let tip = commit_of(root, &branch)?;
            git::text(root, &["merge-base", "HEAD", &tip])
        })
}
