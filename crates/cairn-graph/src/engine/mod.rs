//! Finds the local `graphify` CLI, checks its version and runs it (R1, R2).
//!
//! Cairn never works without graphify and never calls hosted Graphify. The
//! child process gets a scrubbed environment: only an allowlist of harmless
//! variables (and `GRAPHIFY_OUT`, the output directory) is passed, so no
//! `*_API_KEY` and no other `GRAPHIFY_*` setting reaches it.

#[cfg(windows)]
mod job;
pub mod merge;
mod proc;
mod run;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use cairn_core::{Error, Result};
use proc::RunError;

pub use merge::{
    Member, MemberGraph, MergeState, Merged, PARALLEL_RUNS, System, check_system, is_member_name,
    merge_current, merge_state, merge_system, refresh_member,
};
pub use run::{DEFAULT_TIMEOUT, GraphOutcome, ensure_graph, extract, update};

/// Environment variable that overrides where the graphify binary is.
pub const BIN_ENV: &str = "CAIRN_GRAPHIFY_BIN";

/// Oldest supported graphify version (inclusive).
pub const MIN_VERSION: Version = Version(0, 9, 128);
/// First graphify minor version Cairn has not been checked against (exclusive bound).
pub const NEXT_UNSUPPORTED_MINOR: (u64, u64) = (0, 10);
/// The supported range as text, for error messages.
pub const SUPPORTED_RANGE: &str = ">=0.9.128, <0.10";

/// A `major.minor.patch` version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Version {
    /// Parses the first `major.minor.patch` token on the first line, so
    /// `graphify 0.9.128 (Python 3.12.1)` is 0.9.128. Text after the patch
    /// digits, such as `rc1` or `-dev`, is ignored.
    pub fn parse(output: &str) -> Option<Version> {
        output
            .lines()
            .next()?
            .split_whitespace()
            .find_map(Self::parse_token)
    }

    fn parse_token(token: &str) -> Option<Version> {
        let token = token.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        let mut parts = token.strip_prefix('v').unwrap_or(token).splitn(3, '.');
        let number = |s: &str| {
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse().ok())
                .flatten()
        };
        let major = number(parts.next()?)?;
        let minor = number(parts.next()?)?;
        let patch = parts.next()?;
        let digits: String = patch.chars().take_while(char::is_ascii_digit).collect();
        Some(Version(major, minor, digits.parse().ok()?))
    }
}

/// A located graphify with an acceptable version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    /// Path to the binary.
    pub bin: PathBuf,
    /// Its version.
    pub version: Version,
    /// Set when the version is newer than Cairn was checked against. The
    /// caller should show it and rely on the `graph.json` schema check.
    pub warning: Option<String>,
}

/// Finds graphify: `CAIRN_GRAPHIFY_BIN` if set, otherwise `graphify` on `PATH`.
pub fn locate() -> Result<PathBuf> {
    locate_in(
        std::env::var_os(BIN_ENV).as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

/// [`locate`] with the two inputs passed in, so tests need not touch the process environment.
///
/// A candidate must be an executable file. A file that exists but may not be
/// executed is reported as such, not as a missing engine. The path returned is
/// absolute: graphify runs with the repository as its working directory, where
/// a relative path (`CAIRN_GRAPHIFY_BIN=bin/graphify`, `.` in `PATH`) would
/// name another file.
pub fn locate_in(bin_env: Option<&OsStr>, path_env: Option<&OsStr>) -> Result<PathBuf> {
    if let Some(bin) = bin_env.filter(|b| !b.is_empty()) {
        let bin = PathBuf::from(bin);
        return match probe(&bin) {
            Probe::Executable => Ok(absolute(bin)),
            Probe::Denied => Err(denied(&bin)),
            Probe::No => Err(Error::EngineMissing),
        };
    }
    let path = path_env.ok_or(Error::EngineMissing)?;
    let mut denied_at = None;
    for dir in std::env::split_paths(path) {
        for candidate in candidates(&dir) {
            match probe(&candidate) {
                Probe::Executable => return Ok(absolute(candidate)),
                Probe::Denied => denied_at = denied_at.or(Some(candidate)),
                Probe::No => {}
            }
        }
    }
    Err(denied_at.map_or(Error::EngineMissing, |p| denied(&p)))
}

/// `path` made absolute against the current directory; as given if that fails.
fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

fn denied(bin: &Path) -> Error {
    Error::Internal(format!(
        "permission denied running {}; it must be an executable file",
        bin.display()
    ))
}

enum Probe {
    Executable,
    Denied,
    No,
}

fn probe(path: &Path) -> Probe {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {
            #[cfg(unix)]
            if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 == 0 {
                return Probe::Denied;
            }
            Probe::Executable
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Probe::Denied,
        _ => Probe::No,
    }
}

/// File names to try for `graphify` in one directory. On Windows that means
/// each `PATHEXT` extension.
#[cfg(not(windows))]
fn candidates(dir: &Path) -> Vec<PathBuf> {
    vec![dir.join("graphify")]
}

#[cfg(windows)]
fn candidates(dir: &Path) -> Vec<PathBuf> {
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let mut found = vec![dir.join("graphify")];
    found.extend(
        exts.split(';')
            .filter(|e| !e.is_empty())
            .map(|e| dir.join(format!("graphify{}", e.to_ascii_lowercase()))),
    );
    found
}

/// `path` without the `\\?\` prefix that `canonicalize` adds on Windows,
/// when the rest is an ordinary drive path short enough to leave room for a
/// name beneath it within `MAX_PATH`, so graphify is given the path a
/// developer would type. Elsewhere `path` is returned as it is. The same
/// function is `cairn_agent::runner::without_verbatim`; it is kept in both
/// crates because neither depends on the other and the only crate they share,
/// `cairn-core`, is the contract.
pub(crate) fn without_verbatim(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let disk = matches!(
            path.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_))
        );
        if let Some(rest) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
            && disk
            && rest.encode_utf16().count() <= 200
        {
            return PathBuf::from(rest);
        }
    }
    path
}

/// Locates graphify and checks its version.
pub fn detect() -> Result<Engine> {
    detect_at(&locate()?)
}

/// How long `graphify --version` may take.
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// Runs `<bin> --version` and applies the version policy.
pub fn detect_at(bin: &Path) -> Result<Engine> {
    let mut cmd = scrubbed_command(bin);
    cmd.arg("--version");
    let output = proc::run_capture(cmd, VERSION_TIMEOUT).map_err(|e| match e {
        RunError::NotFound => Error::EngineMissing,
        RunError::PermissionDenied => denied(bin),
        RunError::TimedOut => Error::Internal(format!(
            "`{} --version` did not finish in {}s",
            bin.display(),
            VERSION_TIMEOUT.as_secs()
        )),
        RunError::Io(e) => Error::Internal(format!("could not run {}: {e}", bin.display())),
    })?;
    if !output.status.success() {
        return Err(Error::Internal(format!(
            "`{} --version` failed with {}",
            bin.display(),
            output.status
        )));
    }
    let text = output.stdout;
    let version = Version::parse(&text).ok_or_else(|| {
        Error::Internal(format!("unrecognised graphify version output: {text:?}"))
    })?;
    check_version(bin, version)
}

fn check_version(bin: &Path, version: Version) -> Result<Engine> {
    if version.0 > MIN_VERSION.0 {
        return Err(Error::Internal(format!(
            "unsupported graphify version {version}; Cairn supports {SUPPORTED_RANGE}"
        )));
    }
    if version < MIN_VERSION {
        return Err(Error::EngineTooOld {
            found: version.to_string(),
            required: SUPPORTED_RANGE.to_string(),
        });
    }
    let warning = ((version.0, version.1) >= NEXT_UNSUPPORTED_MINOR).then(|| {
        format!(
            "graphify {version} is newer than Cairn was checked against ({SUPPORTED_RANGE}); \
             the graph.json schema will be checked before use"
        )
    });
    Ok(Engine {
        bin: bin.to_path_buf(),
        version,
        warning,
    })
}

/// Names the output directory of graphify; passed through so Cairn and graphify agree on it.
pub const OUT_ENV: &str = "GRAPHIFY_OUT";

/// Variables passed through to graphify. Everything else is dropped, which
/// removes `*_API_KEY`, `GRAPHIFY_*` and proxy settings in one rule.
/// `GRAPHIFY_OUT` is the one exception, see [`OUT_ENV`].
const ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LANG",
    "TMPDIR",
    "TEMP",
    "TMP",
    "SYSTEMROOT",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
];

/// Builds a command with no shell and a scrubbed environment, in which the git
/// that graphify starts runs no program of the repository.
pub(crate) fn scrubbed_command(bin: &Path) -> Command {
    scrubbed_command_from(bin, std::env::vars_os())
}

fn scrubbed_command_from(bin: &Path, vars: impl Iterator<Item = (OsString, OsString)>) -> Command {
    let mut cmd = Command::new(bin);
    cmd.env_clear();
    for (key, value) in vars {
        let name = key.to_string_lossy();
        // Windows variable names are case-insensitive.
        #[cfg(windows)]
        let name = name.to_ascii_uppercase();
        if ENV_ALLOWLIST.contains(&name.as_ref()) || name == OUT_ENV || name.starts_with("LC_") {
            cmd.env(key, value);
        }
    }
    crate::git::guard(&mut cmd);
    cmd
}

#[cfg(all(test, any(unix, windows)))]
pub(crate) mod testutil {
    use std::path::{Path, PathBuf};

    /// Writes an executable shell script named `graphify` into `dir`: written
    /// and closed under a temporary name, made executable, then renamed.
    #[cfg(unix)]
    pub fn fake_graphify(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let tmp = dir.join(".graphify.tmp");
        std::fs::write(&tmp, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = dir.join("graphify");
        std::fs::rename(&tmp, &path).unwrap();
        path
    }

    /// Windows: the same shell script as `graphify.sh`, run by Git for
    /// Windows' `sh` from a `graphify.cmd` that `PATHEXT` lookup finds.
    /// `CAIRN_TEST_SH` names another `sh.exe`.
    #[cfg(windows)]
    pub fn fake_graphify(dir: &Path, body: &str) -> PathBuf {
        let sh = std::env::var_os("CAIRN_TEST_SH")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Git\bin\sh.exe"));
        assert!(sh.is_file(), "no sh at {}; set CAIRN_TEST_SH", sh.display());
        std::fs::write(dir.join("graphify.sh"), format!("{body}\n")).unwrap();
        let tmp = dir.join(".graphify.tmp");
        std::fs::write(
            &tmp,
            format!(
                "@\"{}\" \"%~dp0graphify.sh\" %*\r\n@exit /b %ERRORLEVEL%\r\n",
                sh.display()
            ),
        )
        .unwrap();
        let path = dir.join("graphify.cmd");
        std::fs::rename(&tmp, &path).unwrap();
        path
    }

    /// The files below `dir` in which `needle` stands, added to `hits`.
    pub fn scan(root: &Path, dir: &Path, needle: &str, hits: &mut Vec<PathBuf>) {
        const SKIP_DIRS: &[&str] = &["target", "node_modules", ".git"];
        const EXTS: &[&str] = &[
            "rs", "toml", "yaml", "yml", "ts", "svelte", "js", "json", "html",
        ];
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                let name = entry.file_name();
                let rel = path.strip_prefix(root).unwrap();
                if SKIP_DIRS.iter().any(|d| name == *d) || rel == Path::new("docs/plan") {
                    continue;
                }
                scan(root, &path, needle, hits);
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| EXTS.contains(&e))
                && std::fs::read_to_string(&path).is_ok_and(|t| t.contains(needle))
            {
                hits.push(path);
            }
        }
    }
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::testutil::{fake_graphify, scan};
    use super::*;
    use cairn_core::{GRAPHIFY_INSTALL_COMMAND, GRAPHIFY_UPGRADE_COMMAND};

    /// The `>=a.b.c, <x.y` bounds of a range or of a command's quoted spec,
    /// as numbers, with spaces ignored.
    fn bounds(spec: &str) -> (Vec<u64>, Vec<u64>) {
        let spec: String = spec.chars().filter(|c| !c.is_whitespace()).collect();
        let (lo, hi) = spec.split_once(',').expect("two bounds");
        let nums = |s: &str| s.split('.').map(|n| n.parse().expect("number")).collect();
        (
            nums(lo.strip_prefix(">=").expect(">= lower bound")),
            nums(hi.strip_prefix('<').expect("< upper bound")),
        )
    }

    #[test]
    fn install_and_upgrade_commands_carry_the_supported_range() {
        let Version(a, b, c) = MIN_VERSION;
        let want = (
            vec![a, b, c],
            vec![NEXT_UNSUPPORTED_MINOR.0, NEXT_UNSUPPORTED_MINOR.1],
        );
        assert_eq!(bounds(SUPPORTED_RANGE), want);
        for (command, prefix) in [
            (GRAPHIFY_INSTALL_COMMAND, "uv tool install "),
            (GRAPHIFY_UPGRADE_COMMAND, "uv tool install --force "),
        ] {
            let spec = command.strip_prefix(prefix).expect("command prefix");
            let spec = spec
                .strip_prefix("\"graphifyy")
                .and_then(|s| s.strip_suffix('"'))
                .expect("double-quoted graphifyy spec");
            assert_eq!(bounds(spec), want, "{command}");
        }
    }

    #[test]
    fn parses_versions() {
        assert_eq!(
            Version::parse("graphify 0.9.128\n"),
            Some(Version(0, 9, 128))
        );
        assert_eq!(Version::parse("0.10.0rc1"), Some(Version(0, 10, 0)));
        assert_eq!(
            Version::parse("graphify 0.9.128 (Python 3.12.1)"),
            Some(Version(0, 9, 128))
        );
        assert_eq!(
            Version::parse("graphify v0.9.130-dev"),
            Some(Version(0, 9, 130))
        );
        assert_eq!(Version::parse("graphify\n0.9.128"), None);
        assert_eq!(Version::parse("garbage"), None);
    }

    #[test]
    fn missing_when_not_on_path_and_message_has_install_command() {
        let empty = tempfile::tempdir().unwrap();
        let err = locate_in(None, Some(empty.path().as_os_str())).unwrap_err();
        assert_eq!(err, Error::EngineMissing);
        assert!(err.to_string().contains(GRAPHIFY_INSTALL_COMMAND));
        assert_eq!(locate_in(None, None).unwrap_err(), Error::EngineMissing);
    }

    #[test]
    fn env_override_wins_over_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 0.9.128");
        let other = tempfile::tempdir().unwrap();
        fake_graphify(other.path(), "echo graphify 0.9.200");
        let found = locate_in(Some(bin.as_os_str()), Some(other.path().as_os_str())).unwrap();
        assert_eq!(found, bin);
        let missing = dir.path().join("nope");
        assert_eq!(
            locate_in(Some(missing.as_os_str()), None).unwrap_err(),
            Error::EngineMissing
        );
    }

    // Unix only: the relative path is built by climbing to `/`.
    #[cfg(unix)]
    #[test]
    fn a_relative_path_is_made_absolute() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 0.9.128");
        // The same file named relative to the current directory.
        let cwd = std::env::current_dir().unwrap();
        let up = "../".repeat(cwd.components().count() - 1);
        let rel = PathBuf::from(up).join(bin.strip_prefix("/").unwrap());
        assert!(rel.is_relative());
        let found = locate_in(Some(rel.as_os_str()), None).unwrap();
        assert!(found.is_absolute(), "{}", found.display());
        assert_eq!(found.canonicalize().unwrap(), bin.canonicalize().unwrap());
        let rel_dir = rel.parent().unwrap();
        let found = locate_in(None, Some(rel_dir.as_os_str())).unwrap();
        assert!(found.is_absolute(), "{}", found.display());
    }

    #[test]
    fn finds_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 0.9.128");
        assert_eq!(locate_in(None, Some(dir.path().as_os_str())).unwrap(), bin);
    }

    #[test]
    fn accepts_supported_version() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 0.9.128");
        let engine = detect_at(&bin).unwrap();
        assert_eq!(engine.version, Version(0, 9, 128));
        assert!(engine.warning.is_none());
    }

    #[test]
    fn too_old_version_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 0.9.100");
        let err = detect_at(&bin).unwrap_err();
        assert!(matches!(err, Error::EngineTooOld { ref found, .. } if found == "0.9.100"));
        assert!(err.to_string().contains(GRAPHIFY_UPGRADE_COMMAND));
    }

    #[test]
    fn major_above_zero_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 1.0.0");
        let err = detect_at(&bin).unwrap_err();
        assert!(matches!(err, Error::Internal(_)));
        assert!(
            err.to_string()
                .contains("unsupported graphify version 1.0.0")
        );
    }

    // Unix only: Windows has no executable bit to take away.
    #[cfg(unix)]
    #[test]
    fn non_executable_is_skipped_or_reported() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 0.9.128");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = locate_in(None, Some(dir.path().as_os_str())).unwrap_err();
        assert!(err.to_string().contains("permission denied"), "{err}");
        let err = locate_in(Some(bin.as_os_str()), None).unwrap_err();
        assert!(err.to_string().contains("permission denied"), "{err}");
        // A later executable candidate still wins.
        let good = tempfile::tempdir().unwrap();
        let good_bin = fake_graphify(good.path(), "echo graphify 0.9.128");
        let path = std::env::join_paths([dir.path(), good.path()]).unwrap();
        assert_eq!(locate_in(None, Some(&path)).unwrap(), good_bin);
    }

    #[test]
    fn version_probe_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "exec sleep 30");
        let mut cmd = scrubbed_command(&bin);
        cmd.arg("--version");
        let started = std::time::Instant::now();
        assert!(matches!(
            proc::run_capture(cmd, Duration::from_millis(200)),
            Err(RunError::TimedOut)
        ));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn newer_minor_is_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo graphify 0.10.1");
        let engine = detect_at(&bin).unwrap();
        assert!(engine.warning.unwrap().contains("0.10.1"));
    }

    #[test]
    fn unparsable_version_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "echo hello");
        assert!(matches!(detect_at(&bin), Err(Error::Internal(_))));
    }

    #[test]
    fn scrubbed_env_drops_keys_and_graphify_vars() {
        let vars = [
            ("PATH", "/usr/bin:/bin"),
            ("ANTHROPIC_API_KEY", "secret"),
            ("OPENAI_API_KEY", "secret"),
            ("GRAPHIFY_BACKEND", "claude"),
            ("GRAPHIFY_OUT", "x"),
            ("LC_ALL", "C"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "env");
        let cmd = scrubbed_command_from(&bin, vars.into_iter());
        let env = proc::run_capture(cmd, Duration::from_secs(30))
            .ok()
            .unwrap()
            .stdout;
        assert!(!env.contains("_API_KEY"), "{env}");
        assert!(!env.contains("GRAPHIFY_BACKEND"), "{env}");
        assert!(env.contains("GRAPHIFY_OUT=x"), "{env}");
        assert!(env.contains("LC_ALL=C"));
        assert!(env.contains("PATH="));
    }

    #[test]
    fn graphify_gets_the_safe_settings_for_git() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_graphify(dir.path(), "git config --get core.fsmonitor; env");
        // The settings in the developer's own environment are not passed on.
        let vars = [
            ("PATH", std::env::var_os("PATH").unwrap()),
            ("GIT_CONFIG_COUNT", "1".into()),
            ("GIT_CONFIG_KEY_0", "core.fsmonitor".into()),
            ("GIT_CONFIG_VALUE_0", "a-program".into()),
        ]
        .map(|(k, v)| (OsString::from(k), v));
        let cmd = scrubbed_command_from(&bin, vars.into_iter());
        let out = proc::run_capture(cmd, Duration::from_secs(30))
            .ok()
            .unwrap()
            .stdout;
        // An empty value, which switches it off.
        assert!(out.starts_with('\n'), "{out}");
        assert!(!out.contains("a-program"), "{out}");
        assert!(out.contains("GIT_ALLOW_PROTOCOL=."), "{out}");
    }

    #[test]
    fn no_hosted_graphify_url_in_sources() {
        let needle = concat!("api.graphify", ".com");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut hits = Vec::new();
        scan(&root, &root, needle, &mut hits);
        assert!(hits.is_empty(), "hosted Graphify referenced in {hits:?}");
    }
}
