//! Mapping a `git diff` to graph nodes by file and line.

use std::path::Path;

use cairn_core::{Node, NodeId, NodeKind};
use cairn_graph::git::{self, Hunks};

/// Why a diff could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ChangeError {
    /// Git could not run in the repo, or the base is not a commit.
    #[error("git failed: {0}")]
    Git(String),
}

/// The hunks of the work tree against `base`, plus untracked files.
pub(super) fn git_hunks(root: &Path, base: &str) -> Result<Hunks, ChangeError> {
    if base.starts_with('-') {
        return Err(ChangeError::Git(format!("{base} is not a revision")));
    }
    // Diff against the fork point, so commits that landed on `base` since are
    // not read as reversed edits.
    let fork = git::text(root, &["merge-base", base, "HEAD"]);
    let base = fork.as_deref().unwrap_or(base);
    git::changes(root, base).map_err(|e| ChangeError::Git(e.to_string()))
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
                _ if node.kind == NodeKind::File => true,
                None => true,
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
