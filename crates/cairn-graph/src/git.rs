//! Git, run on a repository that may come from a stranger.
//!
//! The settings of a repository can name programs for git to run: a filter for
//! the content of files, a watcher, a hook. A developer opens a repository in
//! Cairn to read it, not to run it, so no such program runs here, and nothing
//! is fetched. This is the only place where Cairn starts git.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Settings that win over those of the repository.
const SETTINGS: [(&str, &str); 9] = [
    ("core.quotePath", "false"),
    // Before 2.36 git took `false` for the name of a program.
    ("core.fsmonitor", ""),
    ("core.hooksPath", "/dev/null"),
    ("diff.external", ""),
    // No number: `git fetch` reads it first and ends there. Git before 2.45 does
    // not know `GIT_NO_LAZY_FETCH` and starts one for an object that is missing,
    // from a place and by programs that the repository names.
    ("fetch.parallel", "off"),
    ("log.showSignature", "false"),
    // A folder laid out like a bare repository brings its settings along when
    // the repository around it is cloned.
    ("safe.bareRepository", "explicit"),
    // Microsoft's git has two more settings that start a program.
    ("core.virtualFilesystem", ""),
    ("core.useGvfsHelper", "false"),
];

const VARIABLES: [(&str, &str); 3] = [
    ("GIT_OPTIONAL_LOCKS", "0"),
    // Nothing is fetched for a clone that left objects out.
    ("GIT_NO_LAZY_FETCH", "1"),
    // The protocols that are allowed. None has this name.
    ("GIT_ALLOW_PROTOCOL", "."),
];

/// The subcommands that read the content of no file on the disk. For the others
/// a repository has more ways to name a program.
const PLAIN: [&str; 5] = ["log", "ls-files", "merge-base", "rev-parse", "symbolic-ref"];

/// Git in `root` with a fixed argument list and no shell. The first of `args`
/// is the subcommand: `log` for commits, not for their patches, and `ls-files`
/// for names, not for what differs.
///
/// # Panics
/// For a subcommand that can run a program of the repository all the same. Use
/// [`changes`] for a diff.
pub fn command(root: &Path, args: &[&str]) -> Command {
    assert!(PLAIN.contains(&args[0]), "git {} is not safe here", args[0]);
    let mut command = guarded(root);
    command.args(args);
    command
}

/// Git in `root` with [`SETTINGS`].
fn guarded(root: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(root);
    for (name, value) in SETTINGS {
        command.arg("-c").arg(format!("{name}={value}"));
    }
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        // `git config` would list the settings of this file only.
        "GIT_CONFIG",
        // It overrides `-U0` and would add context lines to every hunk.
        "GIT_DIFF_OPTS",
    ] {
        command.env_remove(name);
    }
    command.envs(VARIABLES).stdin(Stdio::null());
    command
}

/// Gives a program that starts git by itself the same settings. They do not
/// switch off filters: graphify asks git for the names of files and commits,
/// which no filter has a part in.
pub(crate) fn guard(program: &mut Command) {
    program.envs(VARIABLES);
    program.env("GIT_CONFIG_COUNT", SETTINGS.len().to_string());
    for (i, (name, value)) in SETTINGS.into_iter().enumerate() {
        program.env(format!("GIT_CONFIG_KEY_{i}"), name);
        program.env(format!("GIT_CONFIG_VALUE_{i}"), value);
    }
    // Git before 2.31 knows only the variable in which it keeps its `-c` options.
    let options = SETTINGS.map(|(name, value)| format!("'{name}={value}'"));
    program.env("GIT_CONFIG_PARAMETERS", options.join(" "));
    // Windows looks for `git` in the current folder first, and that is the repository.
    program.env("NoDefaultCurrentDirectoryInExePath", "1");
}

/// What git prints for `args` in `root`.
///
/// # Errors
/// When git cannot run or fails, with what it said.
///
/// # Panics
/// Like [`command`].
pub fn run(root: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    printed(command(root, args).output()?)
}

/// [`run`] as text, without the white space around it. `None` when git cannot
/// run or fails.
pub fn text(root: &Path, args: &[&str]) -> Option<String> {
    let out = run(root, args).ok()?;
    Some(String::from_utf8_lossy(&out).trim().to_owned())
}

fn printed(out: Output) -> io::Result<Vec<u8>> {
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let said = String::from_utf8_lossy(&out.stderr);
        Err(io::Error::other(said.trim().to_owned()))
    }
}

/// Edited ranges `(start, count)` of the new side by file, and the files that
/// changed as a whole. Paths are relative to the root that was asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hunks {
    /// Edited ranges by file, at least one for each.
    pub ranges: BTreeMap<String, Vec<(u32, u32)>>,
    /// Files of which everything counts as changed: those that git does not
    /// track, and those with no range (binary, empty, deleted, another mode).
    pub whole: HashSet<String>,
}

/// Compares the work tree of `root` with the commit `base`.
///
/// Files are compared as they are on the disk. Where a filter changes them on
/// their way into the repository, as Git LFS does, a file counts as changed
/// whenever git has to read it: after it was written again, and in a fresh clone
/// until git has looked at its files once (`git status`).
///
/// # Errors
/// When git cannot run, `base` is no commit, or a filter cannot be switched off.
pub fn changes(root: &Path, base: &str) -> io::Result<Hunks> {
    let mut diff = guarded(root);
    for filter in filters(root)? {
        for off in ["clean=", "smudge=", "process=", "required=false"] {
            diff.arg("-c").arg(format!("{filter}.{off}"));
        }
    }
    diff.args([
        // Unlike `git diff` it never writes the index, after which a hook would run.
        "diff-index",
        "--patch",
        "--no-ext-diff",
        "--no-textconv",
        // Git would run itself in a submodule, by the settings there.
        "--submodule=short",
        "--ignore-submodules=dirty",
        "--no-color",
        "--no-renames",
        "--relative",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "-U0",
        // `diff.interHunkContext` would fuse nearby hunks with the lines between them.
        "--inter-hunk-context=0",
        "--end-of-options",
        base,
        "--",
    ]);
    let mut out = parse_patch(&String::from_utf8_lossy(&printed(diff.output()?)?));
    let untracked = run(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    out.whole.extend(names(&untracked));
    Ok(out)
}

/// The changes in a patch with no lines of context. A deleted file is one that
/// changed as a whole.
pub fn parse_patch(patch: &str) -> Hunks {
    let mut ranges: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    let mut whole = HashSet::new();
    // The file that the lines are about. A line of its content begins with `+`,
    // `-` or a backslash and so is none of those below.
    let mut file: Option<String> = None;
    for line in patch.lines() {
        if let Some(names) = line.strip_prefix("diff --git ") {
            file = name_in(names);
            whole.extend(file.clone());
        } else if line.starts_with("deleted file mode ") {
            file = None;
        } else if let (Some(f), Some(rest)) = (&file, line.strip_prefix("@@ "))
            && let Some(plus) = rest.split(' ').find(|p| p.starts_with('+'))
        {
            let mut it = plus[1..].split(',');
            let start = it.next().and_then(|s| s.parse().ok());
            let count = it.next().map_or(Some(1), |s| s.parse().ok());
            if let (Some(start), Some(count)) = (start, count) {
                whole.remove(f);
                ranges.entry(f.clone()).or_default().push((start, count));
            }
        }
    }
    Hunks { ranges, whole }
}

/// The name in `a/name b/name`, which is there twice because no file is taken
/// for a renamed one.
fn name_in(names: &str) -> Option<String> {
    let old = names.get(..names.len() / 2)?;
    if let Some(quoted) = old.strip_prefix("\"a/") {
        return Some(unquoted(quoted.strip_suffix('"')?));
    }
    old.strip_prefix("a/").map(str::to_owned)
}

/// A name as it is, from between the quotes that git writes around an odd one.
fn unquoted(name: &str) -> String {
    let mut out = Vec::new();
    let mut rest = name.as_bytes();
    while let [byte, after @ ..] = rest {
        let (byte, length) = match (byte, after) {
            (b'\\', [a @ b'0'..=b'3', b @ b'0'..=b'7', c @ b'0'..=b'7', ..]) => {
                ((a - b'0') << 6 | (b - b'0') << 3 | (c - b'0'), 4)
            }
            (b'\\', [sign, ..]) => match sign {
                b'a' => (7, 2),
                b'b' => (8, 2),
                b't' => (b'\t', 2),
                b'n' => (b'\n', 2),
                b'v' => (11, 2),
                b'f' => (12, 2),
                b'r' => (b'\r', 2),
                other => (*other, 2),
            },
            (byte, _) => (*byte, 1),
        };
        out.push(byte);
        rest = &rest[length..];
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The names in a list that git ends with zero bytes.
pub fn names(list: &[u8]) -> Vec<String> {
    list.split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect()
}

/// The filters that git knows in `root`, each as the beginning of its settings:
/// `filter.lfs`. Those of the developer are among them, because a repository
/// can set what such a program does.
fn filters(root: &Path) -> io::Result<BTreeSet<String>> {
    let mut config = guarded(root);
    // The whole list: `--get-regexp` leaves out names that are odd to the system.
    config.args(["config", "-z", "--name-only", "--list"]);
    let mut filters = BTreeSet::new();
    for name in names(&printed(config.output()?)?) {
        let Some((filter, _)) = name.rsplit_once('.') else {
            continue;
        };
        if !filter.starts_with("filter.") {
            continue;
        }
        // `-c` ends a name at the first `=`, and one that is not UTF-8 cannot be
        // repeated: the program would stay switched on.
        if filter.contains(['=', char::REPLACEMENT_CHARACTER]) {
            return Err(io::Error::other("a filter cannot be switched off"));
        }
        filters.insert(filter.to_owned());
    }
    Ok(filters)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;
    use std::path::PathBuf;

    use crate::engine::testutil::scan;

    /// Git with any subcommand, to set a repository up.
    fn git(root: &Path, args: &[&str]) {
        let out = guarded(root)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgSign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "git {args:?}: {said}");
    }

    fn repository(root: &Path, files: &[(&str, &str)]) {
        fs::create_dir_all(root).unwrap();
        git(root, &["init", "-q", "-b", "main"]);
        for (file, text) in files {
            fs::write(root.join(file), text).unwrap();
        }
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "one"]);
    }

    /// Gives a file another date, so that git has to read it to see that it is as
    /// it was. Git may look at whole seconds only.
    fn touch(file: &Path, seconds: u64) {
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(seconds);
        let file = fs::File::options().write(true).open(file).unwrap();
        file.set_modified(later).unwrap();
    }

    /// Programs that each leave a file named after them when they run.
    struct Trap(PathBuf);

    impl Trap {
        fn program(&self, name: &str) -> String {
            let mark = self.0.join(name);
            format!("echo ran >> '{}'; cat", mark.display()).replace('\\', "/")
        }

        fn sprung(&self) -> Vec<String> {
            let marks = fs::read_dir(&self.0).unwrap();
            let mut names: Vec<_> = marks
                .map(|m| m.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    #[test]
    fn no_program_that_a_repository_names_runs() {
        /// Its name, the folder whose settings name it, and those settings.
        type Kind<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);
        /// Stands for the program of the trap.
        const RUN: &str = "";
        let dir = tempfile::tempdir().unwrap();
        let (root, part) = (dir.path().join("work"), dir.path().join("part"));
        let trap = Trap(dir.path().join("ran"));
        fs::create_dir_all(&trap.0).unwrap();
        repository(
            &part,
            &[(".gitattributes", "*.txt filter=in\n"), ("in.txt", "1\n")],
        );
        repository(
            &root,
            &[
                (
                    ".gitattributes",
                    "*.txt filter=x diff=x\n*.md filter=x.y diff=y\n",
                ),
                ("a.txt", "one\ntwo\n"),
                ("b.md", "one\n"),
                ("c.rs", "one\n"),
                ("same.txt", "same\n"),
            ],
        );
        let from = part.to_str().unwrap();
        git(&root, &["submodule", "add", "-q", from, "part"]);
        git(&root, &["commit", "-q", "-m", "two"]);
        git(&root, &["config", "diff.submodule", "diff"]);
        let hook = root.join(".git/hooks/post-index-change");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, format!("#!/bin/sh\n{}\n", trap.program("hook"))).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        for (file, text) in [
            ("a.txt", "one\n2\n"),
            ("b.md", "1\n"),
            ("c.rs", "1\n"),
            ("new.txt", "new\n"),
            ("part/in.txt", "2\n"),
        ] {
            fs::write(root.join(file), text).unwrap();
        }

        // One after the other, because git can end at the first program that fails.
        let kinds: [Kind; 10] = [
            (
                "clean",
                ".",
                &[("filter.x.clean", RUN), ("filter.x.required", "true")],
            ),
            ("clean-with-a-dot", ".", &[("filter.x.y.clean", RUN)]),
            ("clean-in-submodule", "part", &[("filter.in.clean", RUN)]),
            // Git talks with such a filter as long as there are files.
            ("process", ".", &[("filter.x.process", RUN)]),
            ("textconv", ".", &[("diff.y.textconv", RUN)]),
            ("diff-command", ".", &[("diff.x.command", RUN)]),
            ("external", ".", &[("diff.external", RUN)]),
            ("watcher", ".", &[("core.fsmonitor", RUN)]),
            // Microsoft's git only.
            ("virtual-files", ".", &[("core.virtualFilesystem", RUN)]),
            // Since 2.54.
            (
                "hook-setting",
                ".",
                &[
                    ("hook.x.event", "post-index-change"),
                    ("hook.x.command", RUN),
                ],
            ),
        ];
        let mut seconds = 0;
        let found = kinds.map(|(name, folder, settings)| {
            let folder = root.join(folder);
            for (key, value) in settings {
                let program = trap.program(name);
                let value = if *value == RUN { &program } else { *value };
                git(&folder, &["config", key, value]);
            }
            seconds += 5;
            touch(&root.join("same.txt"), seconds);
            let found = changes(&root, "HEAD");
            for (key, _) in settings {
                git(&folder, &["config", "--unset", key]);
            }
            (name, found)
        });
        assert_eq!(trap.sprung(), [""; 0], "{found:?}");
        let one = |file: &str, line| (file.to_owned(), vec![(line, 1)]);
        let right = Hunks {
            ranges: [one("a.txt", 2), one("b.md", 1), one("c.rs", 1)].into(),
            whole: ["new.txt".to_owned()].into(),
        };
        for (name, found) in found {
            assert_eq!(found.unwrap(), right, "{name}");
        }
    }

    #[test]
    fn a_filter_that_cannot_be_switched_off_ends_the_diff() {
        for name in [&b"a=b"[..], b"\xff", b"a\xffb"] {
            let dir = tempfile::tempdir().unwrap();
            repository(dir.path(), &[("a.txt", "one\n")]);
            assert_eq!(changes(dir.path(), "HEAD").unwrap(), Hunks::default());
            let file = dir.path().join(".git/config");
            let mut config = fs::read(&file).unwrap();
            config.extend([b"[filter \"", name, b"\"]\n\tclean = cat\n"].concat());
            fs::write(&file, config).unwrap();
            assert!(changes(dir.path(), "HEAD").is_err(), "{name:?}");
        }
    }

    #[test]
    fn a_file_with_no_range_counts_as_a_whole_and_a_touched_one_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        repository(
            root,
            &[
                ("a b.txt", "one\n"),
                ("binary", "\0"),
                ("gone.txt", "one\n"),
                ("touched.txt", "one\n"),
            ],
        );
        fs::write(root.join("a b.txt"), "one\ntwo\n").unwrap();
        fs::write(root.join("binary"), "\0\0").unwrap();
        fs::remove_file(root.join("gone.txt")).unwrap();
        fs::write(root.join("new"), "").unwrap();
        touch(&root.join("touched.txt"), 5);

        let found = changes(root, "HEAD").unwrap();
        let ranges = BTreeMap::from([("a b.txt".to_owned(), vec![(2, 1)])]);
        assert_eq!(found.ranges, ranges);
        assert_eq!(
            found.whole,
            ["binary", "gone.txt", "new"].map(str::to_owned).into()
        );
    }

    #[test]
    fn a_base_is_a_commit_and_no_option() {
        let dir = tempfile::tempdir().unwrap();
        repository(dir.path(), &[("a.txt", "one\n")]);
        for base in ["--output=x", "no-such-revision"] {
            assert!(changes(dir.path(), base).is_err(), "{base}");
        }
        assert!(!dir.path().join("x").exists());
    }

    /// Git before 2.45 starts `git fetch` by itself.
    #[test]
    fn a_fetch_ends_before_it_does_anything() {
        let dir = tempfile::tempdir().unwrap();
        let (from, root) = (dir.path().join("from"), dir.path().join("work"));
        repository(&from, &[("a.txt", "one\n")]);
        repository(&root, &[("b.txt", "one\n")]);
        let fetch = |command: &mut Command| {
            let fetch = command.env("GIT_ALLOW_PROTOCOL", "file");
            let out = fetch.arg("fetch").arg(&from).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert!(
                !out.status.success() && said.contains("fetch.parallel"),
                "{said}"
            );
            assert!(!root.join(".git/FETCH_HEAD").exists());
        };
        fetch(&mut guarded(&root));
        let mut other = Command::new("git");
        guard(other.arg("-C").arg(&root));
        fetch(&mut other);
    }

    #[test]
    #[should_panic(expected = "git status is not safe here")]
    fn a_subcommand_that_reads_files_is_refused() {
        let _ = run(Path::new("."), &["status"]);
    }

    /// Whoever starts git another way has to say again what must not run.
    #[test]
    fn git_is_started_here_and_nowhere_else() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let start = concat!("Command::new(\"", "git\")");
        let mut hits = Vec::new();
        scan(&crates, &crates, start, &mut hits);
        hits.retain(|file| {
            let test = file.ends_with("tests.rs") || file.iter().any(|part| part == "tests");
            let text = fs::read_to_string(file).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            !test && !file.ends_with("cairn-graph/src/git.rs") && code.contains(start)
        });
        assert!(hits.is_empty(), "{hits:?}");
    }

    #[test]
    fn a_patch_gives_the_ranges_of_the_new_side() {
        let patch = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n\
                     @@ -3 +3 @@ fn x\n-a\n+b\n@@ -10,2 +10,0 @@\n-x\n-y\n@@ -20,0 +21,3 @@\n+1\n+2\n+3\n\
                     diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\n--- a/gone.rs\n+++ /dev/null\n\
                     @@ -1,2 +0,0 @@\n-a\n-b\n\
                     diff --git \"a/q\\\"\\t\\303\\244.rs\" \"b/q\\\"\\t\\303\\244.rs\"\n\
                     --- \"a/q\\\"\\t\\303\\244.rs\"\n+++ \"b/q\\\"\\t\\303\\244.rs\"\n@@ -1 +1 @@\n-a\n+b\n";
        let Hunks { ranges, whole } = parse_patch(patch);
        assert_eq!(ranges["src/a.rs"], [(3, 1), (10, 0), (21, 3)]);
        assert_eq!(ranges["q\"\t\u{e4}.rs"], [(1, 1)]);
        assert_eq!(ranges.len(), 2);
        assert_eq!(whole, HashSet::from(["gone.rs".to_owned()]));
    }
}
