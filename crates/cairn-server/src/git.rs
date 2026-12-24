//! Running git, and what it knows about the files for the atlas.
//!
//! Git runs as a child process with a fixed argument list and no shell. It
//! reads and never writes.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cairn_graph::load::SourceRoots;
use cairn_paths::atlas::Git;

/// How long the history is read for the day each file last changed. The files
/// it has not come to by then have no day.
const HISTORY_LIMIT: Duration = Duration::from_secs(10);

const SECONDS_A_DAY: u64 = 86_400;

fn command(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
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
        .stderr(Stdio::null());
    command
}

/// Runs git in `root` with a fixed argument list. `None` when git cannot run
/// or exits non-zero.
pub(crate) fn run(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = command(root, args).output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// [`run`] as text, without the white space around it.
pub(crate) fn text(root: &Path, args: &[&str]) -> Option<String> {
    let out = run(root, args)?;
    Some(String::from_utf8_lossy(&out).trim().to_owned())
}

/// What git knows about the files under `roots`, named as the graph names
/// them. A repository that is not a git work tree adds nothing.
pub(crate) fn facts(roots: &SourceRoots) -> Git {
    let mut out = Git::default();
    for (name, root) in roots.roots() {
        let named = |file: &str| match name {
            Some(name) => format!("{name}/{file}"),
            None => file.to_owned(),
        };
        let Some(listed) = run(root, &["ls-files", "-z"]) else {
            continue;
        };
        let files: Vec<String> = listed
            .split(|b| *b == 0)
            .filter(|f| !f.is_empty())
            .map(|f| String::from_utf8_lossy(f).into_owned())
            .collect();
        if let Some(head) = text(root, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
            let days = days(root, &head, &files);
            out.changed_days
                .extend(days.iter().map(|(file, days)| (named(file), *days)));
            if name.is_none() {
                out.commit = text(root, &["rev-parse", "--short", "HEAD"]);
            }
        }
        out.tracked.extend(files.iter().map(|f| named(f)));
    }
    out
}

/// The days of one commit, kept because reading the history of a repository
/// takes far longer than anything else here and only a commit changes it.
struct History {
    root: PathBuf,
    head: String,
    days: Arc<HashMap<String, u32>>,
}

static HISTORY: Mutex<Vec<History>> = Mutex::new(Vec::new());

fn days(root: &Path, head: &str, files: &[String]) -> Arc<HashMap<String, u32>> {
    let mut seen = HISTORY.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = seen.iter().find(|h| h.root == root && h.head == head) {
        return Arc::clone(&known.days);
    }
    let days = Arc::new(read_history(root, files, HISTORY_LIMIT));
    seen.retain(|h| h.root != root);
    seen.push(History {
        root: root.to_owned(),
        head: head.to_owned(),
        days: Arc::clone(&days),
    });
    days
}

/// How many days before the newest commit each of `files` last changed. Reads
/// from the newest commit back and stops as soon as every file was met.
fn read_history(root: &Path, files: &[String], limit: Duration) -> HashMap<String, u32> {
    let mut out = HashMap::new();
    let mut left: HashSet<&str> = files.iter().map(String::as_str).collect();
    // A line that starts with a tab is a commit; git writes no file name so.
    let spawned = command(
        root,
        &[
            "log",
            "--format=%x09%ct",
            "--name-only",
            "--no-renames",
            "--relative",
            "HEAD",
            "--",
        ],
    )
    .stdout(Stdio::piped())
    .spawn();
    let Ok(mut child) = spawned else {
        return out;
    };
    let until = Instant::now() + limit;
    let (mut newest, mut at) = (None, 0_u64);
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            if let Some(time) = line.strip_prefix('\t') {
                at = time.trim().parse().unwrap_or(at);
                newest = newest.max(Some(at));
                if left.is_empty() || Instant::now() > until {
                    break;
                }
            } else if left.remove(line.as_ref()) {
                let ago = newest.unwrap_or(at).saturating_sub(at) / SECONDS_A_DAY;
                out.insert(line.into_owned(), u32::try_from(ago).unwrap_or(u32::MAX));
            }
        }
    }
    // It may still be writing commits nobody needs.
    let _ = child.kill();
    let _ = child.wait();
    out
}
