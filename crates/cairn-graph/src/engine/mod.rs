//! Finds the local `graphify` CLI, checks its version and runs it (R1, R2).
//!
//! Cairn never works without graphify and never calls hosted Graphify. The
//! child process gets a scrubbed environment: only an allowlist of harmless
//! variables is passed, so no `*_API_KEY` and no `GRAPHIFY_*` setting reaches it.

mod run;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use cairn_core::{Error, Result};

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
    /// Parses `graphify 0.9.128` (or just `0.9.128`); trailing text after the
    /// patch digits, such as `rc1`, is ignored.
    pub fn parse(output: &str) -> Option<Version> {
        let token = output.split_whitespace().last()?;
        let mut parts = token.trim_start_matches('v').splitn(3, '.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch_text = parts.next()?;
        let digits: String = patch_text
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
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
pub fn locate_in(bin_env: Option<&OsStr>, path_env: Option<&OsStr>) -> Result<PathBuf> {
    if let Some(bin) = bin_env.filter(|b| !b.is_empty()) {
        let bin = PathBuf::from(bin);
        return if bin.is_file() {
            Ok(bin)
        } else {
            Err(Error::EngineMissing)
        };
    }
    let path = path_env.ok_or(Error::EngineMissing)?;
    std::env::split_paths(path)
        .map(|dir| dir.join("graphify"))
        .find(|candidate| candidate.is_file())
        .ok_or(Error::EngineMissing)
}

/// Locates graphify and checks its version.
pub fn detect() -> Result<Engine> {
    detect_at(&locate()?)
}

/// Runs `<bin> --version` and applies the version policy.
pub fn detect_at(bin: &Path) -> Result<Engine> {
    let output = scrubbed_command(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
                Error::EngineMissing
            }
            _ => Error::Internal(format!("could not run {}: {e}", bin.display())),
        })?;
    if !output.status.success() {
        return Err(Error::Internal(format!(
            "`{} --version` failed with {}",
            bin.display(),
            output.status
        )));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let version = Version::parse(&text).ok_or_else(|| {
        Error::Internal(format!("unrecognised graphify version output: {text:?}"))
    })?;
    check_version(bin, version)
}

fn check_version(bin: &Path, version: Version) -> Result<Engine> {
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

/// Variables passed through to graphify. Everything else is dropped, which
/// removes `*_API_KEY`, `GRAPHIFY_*` and proxy settings in one rule.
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

/// Builds a command with no shell and a scrubbed environment.
pub(crate) fn scrubbed_command(bin: &Path) -> Command {
    scrubbed_command_from(bin, std::env::vars_os())
}

fn scrubbed_command_from(bin: &Path, vars: impl Iterator<Item = (OsString, OsString)>) -> Command {
    let mut cmd = Command::new(bin);
    cmd.env_clear();
    for (key, value) in vars {
        let name = key.to_string_lossy();
        if ENV_ALLOWLIST.contains(&name.as_ref()) || name.starts_with("LC_") {
            cmd.env(key, value);
        }
    }
    cmd
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::{Path, PathBuf};

    /// Writes an executable shell script named `graphify` into `dir`.
    #[cfg(unix)]
    pub fn fake_graphify(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("graphify");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::testutil::fake_graphify;
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(
            Version::parse("graphify 0.9.128\n"),
            Some(Version(0, 9, 128))
        );
        assert_eq!(Version::parse("0.10.0rc1"), Some(Version(0, 10, 0)));
        assert_eq!(Version::parse("garbage"), None);
    }

    #[test]
    fn missing_when_not_on_path_and_message_has_install_command() {
        let empty = tempfile::tempdir().unwrap();
        let err = locate_in(None, Some(empty.path().as_os_str())).unwrap_err();
        assert_eq!(err, Error::EngineMissing);
        assert!(err.to_string().contains("uv tool install graphifyy"));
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
        assert!(err.to_string().contains("uv tool upgrade graphifyy"));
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
        let out = scrubbed_command_from(&bin, vars.into_iter())
            .output()
            .unwrap();
        let env = String::from_utf8_lossy(&out.stdout);
        assert!(!env.contains("_API_KEY"), "{env}");
        assert!(!env.contains("GRAPHIFY_"), "{env}");
        assert!(env.contains("LC_ALL=C"));
        assert!(env.contains("PATH="));
    }

    #[test]
    fn no_hosted_graphify_url_in_sources() {
        let needle = concat!("api.graphify", ".com");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut hits = Vec::new();
        scan(&root, needle, &mut hits);
        assert!(hits.is_empty(), "hosted Graphify referenced in {hits:?}");
    }

    fn scan(dir: &Path, needle: &str, hits: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n == "target") {
                    continue;
                }
                scan(&path, needle, hits);
            } else if path
                .extension()
                .is_some_and(|e| e == "rs" || e == "toml" || e == "yaml")
                && std::fs::read_to_string(&path).is_ok_and(|t| t.contains(needle))
            {
                hits.push(path);
            }
        }
    }
}
