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

/// Git for the names of files and the history of a stranger's repository. Its
/// settings can name programs that these commands would run, and a folder laid
/// out like a bare repository brings its settings along when it is cloned.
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
        // Nothing is fetched for a clone that left objects out.
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "none")
        .args([
            "-c",
            "core.quotePath=false",
            "-c",
            "diff.external=",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
            "-c",
            "safe.bareRepository=explicit",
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
    // Side by side: a system can have many repositories with a long history.
    let of_each: Vec<_> = std::thread::scope(|threads| {
        let started: Vec<_> = roots
            .roots()
            .into_iter()
            .map(|(name, root)| (name, threads.spawn(|| facts_of(root))))
            .collect();
        let done = started.into_iter();
        done.map(|(name, t)| (name, t.join().ok().flatten()))
            .collect()
    });
    for (name, facts) in of_each {
        let Some(facts) = facts else { continue };
        let named = |file: &String| match name {
            Some(name) => format!("{name}/{file}"),
            None => file.clone(),
        };
        out.tracked.extend(facts.tracked.iter().map(named));
        let days = facts.changed_days.iter();
        out.changed_days
            .extend(days.map(|(file, days)| (named(file), *days)));
        if name.is_none() {
            out.commit = facts.commit;
        }
    }
    out
}

/// The same for one repository, with its files named from its root.
fn facts_of(root: &Path) -> Option<Git> {
    let listed = run(root, &["ls-files", "-z"])?;
    let tracked: Vec<String> = listed
        .split(|b| *b == 0)
        .filter(|f| !f.is_empty())
        .map(|f| String::from_utf8_lossy(f).into_owned())
        .collect();
    let mut out = Git {
        tracked,
        ..Git::default()
    };
    if let Some(head) = text(root, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        out.changed_days = history(root, &head, &out.tracked).days(&out.tracked);
        out.commit = text(root, &["rev-parse", "--short", "HEAD"]);
    }
    Some(out)
}

/// When each file last changed, as far as it was read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct History {
    /// The time of the newest commit, in seconds.
    newest: u64,
    /// The time of the last commit that changed each file.
    changed: HashMap<String, u64>,
}

impl History {
    /// How many days before the newest commit each of `files` last changed.
    fn days(&self, files: &[String]) -> HashMap<String, u32> {
        let days = |file: &String| {
            let ago = self.newest.saturating_sub(*self.changed.get(file)?) / SECONDS_A_DAY;
            Some((file.clone(), u32::try_from(ago).unwrap_or(u32::MAX)))
        };
        files.iter().filter_map(days).collect()
    }
}

/// The history as of one commit, kept because reading that of a large repository
/// takes far longer than anything else here and only a commit changes it.
struct Read {
    root: PathBuf,
    head: String,
    cut: HashSet<String>,
    history: Arc<History>,
}

static READ: Mutex<Vec<Read>> = Mutex::new(Vec::new());

/// The history of the repository at `root`, whose newest commit is `head`. After
/// a commit only what came since is read.
fn history(root: &Path, head: &str, files: &[String]) -> Arc<History> {
    let cut = cut_at(root);
    // Not held while git runs: the other repositories need it.
    let lock = || READ.lock().unwrap_or_else(PoisonError::into_inner);
    // Once more of the history is there, all of it is worth reading.
    let known = lock()
        .iter()
        .find(|r| r.root == root && r.cut == cut)
        .map(|r| (r.head.clone(), Arc::clone(&r.history)));
    let history = match known {
        Some((at, history)) if at == head => return history,
        Some((at, before)) if run(root, &["merge-base", "--is-ancestor", &at, head]).is_some() => {
            let new = format!("{at}..{head}");
            let mut history = read_history(root, &new, &cut, files, HISTORY_LIMIT);
            history.newest = history.newest.max(before.newest);
            for (file, time) in &before.changed {
                // A merge can bring commits older than what is known.
                let changed = history.changed.entry(file.clone()).or_insert(*time);
                *changed = (*changed).max(*time);
            }
            history
        }
        _ => read_history(root, head, &cut, files, HISTORY_LIMIT),
    };
    let history = Arc::new(history);
    let mut seen = lock();
    seen.retain(|r| r.root != root);
    seen.push(Read {
        root: root.to_owned(),
        head: head.to_owned(),
        cut,
        history: Arc::clone(&history),
    });
    history
}

/// The commits at which the history of a shallow clone ends. Those before them
/// were not fetched.
fn cut_at(root: &Path) -> HashSet<String> {
    text(root, &["rev-parse", "--git-path", "shallow"])
        .and_then(|path| std::fs::read_to_string(root.join(path)).ok())
        .map(|ids| ids.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// When each of `files` last changed in `commits`. Reads from the newest one
/// back and stops as soon as every file was met. A commit in `cut` has every
/// file as a new one, so a file that is first met there has no time.
fn read_history(
    root: &Path,
    commits: &str,
    cut: &HashSet<String>,
    files: &[String],
    limit: Duration,
) -> History {
    let mut out = History::default();
    let mut left: HashSet<&str> = files.iter().map(String::as_str).collect();
    // A line that starts with a tab is a commit; git writes no file name so.
    let spawned = command(
        root,
        &[
            "log",
            "--format=%x09%ct %H",
            "--name-only",
            "--no-renames",
            "--relative",
            commits,
            "--",
        ],
    )
    .stdout(Stdio::piped())
    .spawn();
    let Ok(mut child) = spawned else {
        return out;
    };
    let until = Instant::now() + limit;
    let (mut at, mut known) = (0, true);
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            if let Some((time, id)) = line.strip_prefix('\t').and_then(|l| l.split_once(' ')) {
                at = time.parse().unwrap_or(at);
                known = !cut.contains(id);
                out.newest = out.newest.max(at);
                if left.is_empty() || Instant::now() > until {
                    break;
                }
            } else if left.remove(line.as_ref()) && known {
                out.changed.insert(line.into_owned(), at);
            }
        }
    }
    // It may still be writing commits nobody needs.
    let _ = child.kill();
    let _ = child.wait();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(root: &Path, args: &[&str], day: u64) {
        let time = 1_700_000_000 + day * SECONDS_A_DAY;
        let ok = command(root, args)
            .env("GIT_AUTHOR_DATE", format!("{time} +0000"))
            .env("GIT_COMMITTER_DATE", format!("{time} +0000"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ALLOW_PROTOCOL", "file")
            .envs([
                ("GIT_AUTHOR_NAME", "a"),
                ("GIT_AUTHOR_EMAIL", "a@example.com"),
                ("GIT_COMMITTER_NAME", "a"),
                ("GIT_COMMITTER_EMAIL", "a@example.com"),
            ])
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    fn commit(root: &Path, files: &[&str], day: u64) {
        for file in files {
            std::fs::write(root.join(file), day.to_string()).unwrap();
        }
        git(root, &["add", "-A"], day);
        git(root, &["commit", "-q", "-m", "a commit"], day);
    }

    fn days_of(root: &Path) -> Vec<(String, u32)> {
        let facts = facts(&SourceRoots::single(root));
        let mut days: Vec<_> = facts.changed_days.into_iter().collect();
        days.sort();
        days
    }

    fn day(file: &str, days: u32) -> (String, u32) {
        (file.to_owned(), days)
    }

    #[test]
    fn a_folder_laid_out_like_a_repository_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let (outer, inner) = (dir.path().join("work"), dir.path().join("work/api"));
        std::fs::create_dir_all(&inner).unwrap();
        git(&inner, &["init", "-q", "--bare", "."], 0);
        assert!(inner.join("HEAD").is_file());
        assert_eq!(text(&inner, &["rev-parse", "--git-dir"]), None);

        // Its settings do not count for the repository around it either.
        git(&outer, &["init", "-q", "."], 0);
        assert!(text(&outer, &["rev-parse", "--git-dir"]).is_some());
        assert!(facts(&SourceRoots::single(&inner)).tracked.is_empty());
    }

    #[test]
    fn after_a_commit_only_what_is_new_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"], 0);
        assert_eq!(days_of(root), []);
        commit(root, &["a", "b"], 0);
        commit(root, &["b"], 3);
        assert_eq!(days_of(root), [day("a", 3), day("b", 0)]);

        // What is known of `a` is kept, and told from the new commit on.
        commit(root, &["c"], 10);
        assert_eq!(days_of(root), [day("a", 10), day("b", 7), day("c", 0)]);

        // A commit that does not follow is read from the start.
        git(root, &["checkout", "-q", "HEAD~2"], 0);
        assert_eq!(days_of(root), [day("a", 0), day("b", 0)]);
    }

    #[test]
    fn a_merge_does_not_make_a_file_older() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"], 0);
        commit(root, &["a", "b"], 0);
        git(root, &["checkout", "-q", "-b", "side"], 0);
        commit(root, &["b"], 3);
        git(root, &["checkout", "-q", "main"], 0);
        commit(root, &["b"], 5);
        assert_eq!(days_of(root), [day("a", 5), day("b", 0)]);

        // Main keeps its own `b`, so day 5 is still its last change.
        git(root, &["merge", "-q", "-s", "ours", "-m", "m", "side"], 10);
        let after = [day("a", 10), day("b", 5)];
        assert_eq!(days_of(root), after);
        READ.lock().unwrap().retain(|r| r.root != root);
        assert_eq!(days_of(root), after);
    }

    #[test]
    fn a_shallow_clone_does_not_know_what_changed_before_it() {
        let dir = tempfile::tempdir().unwrap();
        let (full, part) = (dir.path().join("full"), dir.path().join("part"));
        std::fs::create_dir(&full).unwrap();
        git(&full, &["init", "-q", "-b", "main"], 0);
        commit(&full, &["a"], 0);
        commit(&full, &["b"], 100);
        commit(&full, &["c"], 101);
        let from = format!("file://{}", full.display());
        let to = part.display().to_string();
        git(dir.path(), &["clone", "-q", "--depth", "2", &from, &to], 0);
        assert_eq!(days_of(&part), [day("c", 0)]);

        // The rest of the history can come later.
        git(&part, &["fetch", "-q", "--unshallow"], 0);
        let all = [day("a", 101), day("b", 1), day("c", 0)];
        assert_eq!(days_of(&part), all);
    }
}
