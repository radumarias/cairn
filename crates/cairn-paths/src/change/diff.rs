//! Mapping a `git diff` to graph nodes by file and line.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::process::{Command, Stdio};

use cairn_core::{Node, NodeId, NodeKind};

/// New-side edited ranges `(start, count)` by repo-relative file, and files
/// changed as a whole (binary, new and untracked files).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hunks {
    /// Edited ranges by file.
    pub ranges: BTreeMap<String, Vec<(u32, u32)>>,
    /// Files in which every node counts as changed.
    pub whole: HashSet<String>,
}

/// Why a diff could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ChangeError {
    /// Git could not run in the repo, or the base is not a commit.
    #[error("git failed: {0}")]
    Git(String),
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, ChangeError> {
    let out = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| ChangeError::Git(e.to_string()))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(ChangeError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ))
    }
}

/// The hunks of the work tree against `base`, plus untracked files.
pub(super) fn git_hunks(root: &Path, base: &str) -> Result<Hunks, ChangeError> {
    if base.starts_with('-') {
        return Err(ChangeError::Git(format!("{base} is not a revision")));
    }
    // Diff against the fork point, so commits that landed on `base` since are
    // not read as reversed edits.
    let fork = git(root, &["merge-base", base, "HEAD"])
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .map(|b| b.trim().to_owned())
        .filter(|b| !b.is_empty());
    let base = fork.as_deref().unwrap_or(base);
    let patch = git(
        root,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--no-color",
            "--no-renames",
            "--relative",
            "-U0",
            "--inter-hunk-context=0",
            base,
            "--",
        ],
    )?;
    let mut out = parse_patch(&String::from_utf8_lossy(&patch));
    let names = git(
        root,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--relative",
            base,
            "--",
        ],
    )?;
    let untracked = git(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    for list in [names, untracked] {
        for name in list.split(|&b| b == 0).filter(|p| !p.is_empty()) {
            let name = String::from_utf8_lossy(name).into_owned();
            if out.ranges.get(&name).is_none_or(Vec::is_empty) {
                out.whole.insert(name);
            }
        }
    }
    Ok(out)
}

/// The new-side hunks of a zero-context patch. Deleted files have none, and
/// code that was removed cannot be mapped (the graph no longer has it); only
/// its neighbours are marked.
pub fn parse_patch(patch: &str) -> Hunks {
    let mut out = Hunks::default();
    let mut file: Option<String> = None;
    let mut after_old = false;
    for line in patch.lines() {
        let header = std::mem::take(&mut after_old);
        if line.starts_with("diff --git ") {
            file = None;
        } else if line.starts_with("--- ") && file.is_none() {
            after_old = true;
        } else if let (true, Some(path)) = (header, line.strip_prefix("+++ ")) {
            file = path
                .trim_end_matches('\t')
                .strip_prefix("b/")
                .map(str::to_owned);
            if let Some(f) = &file {
                out.ranges.entry(f.clone()).or_default();
            }
        } else if let (Some(f), Some(rest)) = (&file, line.strip_prefix("@@ "))
            && let Some(plus) = rest.split(' ').find(|p| p.starts_with('+'))
        {
            let mut it = plus[1..].split(',');
            let start = it.next().and_then(|s| s.parse().ok());
            let count = it.next().map_or(Some(1), |s| s.parse().ok());
            if let (Some(start), Some(count)) = (start, count) {
                out.ranges
                    .entry(f.clone())
                    .or_default()
                    .push((start, count));
            }
        }
    }
    out
}

/// The nodes whose file and span meet an edited range, by file and line.
pub(super) fn nodes_in(nodes: &[Node], hunks: &Hunks) -> Vec<NodeId> {
    let mut hit: Vec<(&str, u32, &NodeId)> = Vec::new();
    for node in nodes {
        let Some(file) = node.file.as_deref() else {
            continue;
        };
        let ranges = hunks.ranges.get(file);
        let touched = hunks.whole.contains(file)
            || ranges.is_some_and(|rs| match node.span {
                _ if node.kind == NodeKind::File => !rs.is_empty(),
                None => !rs.is_empty(),
                Some(s) => rs.iter().any(|&(start, count)| {
                    if count > 0 {
                        start <= s.end && start + count > s.start
                    } else {
                        // Lines removed after line `start`: both neighbours count.
                        s.start <= start + 1 && start <= s.end
                    }
                }),
            });
        if touched {
            hit.push((file, node.span.map_or(0, |s| s.start), &node.id));
        }
    }
    hit.sort();
    hit.into_iter().map(|h| h.2.clone()).collect()
}
