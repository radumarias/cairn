//! Runs an agent CLI as a child process, safely (R3).
//!
//! - No shell: the binary is started directly with an argument vector.
//! - The prompt goes on stdin, never on the command line.
//! - The working directory is a fresh, empty, private directory under the
//!   system temp directory, removed after the call. Agent CLIs load hooks and
//!   MCP servers from the directory they run in, so the child never runs inside
//!   the analysed repository; a call whose scratch directory would fall inside
//!   it is refused.
//! - The environment is cleared and refilled from [`ENV_ALLOWLIST`] (plus any
//!   `LC_*` variable): enough for the CLI to find its own login and reach the
//!   network, and nothing that carries a credential. In particular no
//!   `*_API_KEY`, no `*_TOKEN` and no cloud credential variable is passed.
//! - On Unix the child leads its own process group; on timeout, or when the
//!   call is dropped, the whole group gets `SIGKILL`.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;

/// Environment variables a child may see, compared case-insensitively on
/// Windows. Any `LC_*` variable passes too.
///
/// | Variables | Why |
/// | --- | --- |
/// | `HOME`, `USER`, `LOGNAME`, `USERPROFILE`, `USERNAME`, `HOMEDRIVE`, `HOMEPATH` | The CLI finds its config and login under the home directory; the macOS keychain is per user. |
/// | `CLAUDE_CONFIG_DIR`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME`, `XDG_RUNTIME_DIR`, `APPDATA`, `LOCALAPPDATA` | Where a developer may have moved that config and login. These name directories, not secrets. |
/// | `PATH`, `PATHEXT`, `SYSTEMROOT`, `SYSTEMDRIVE`, `WINDIR`, `COMSPEC` | The CLI's own runtime (`node` for an npm install) must be found. |
/// | `TMPDIR`, `TEMP`, `TMP`, `LANG`, `TZ` | Scratch space, text encoding and time. |
/// | `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY` (either case), `NODE_EXTRA_CA_CERTS`, `SSL_CERT_FILE`, `SSL_CERT_DIR` | The CLI must reach its service through the developer's network setup. |
pub const ENV_ALLOWLIST: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "USERPROFILE",
    "USERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "CLAUDE_CONFIG_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
    "APPDATA",
    "LOCALAPPDATA",
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "TMPDIR",
    "TEMP",
    "TMP",
    "LANG",
    "TZ",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "all_proxy",
    "no_proxy",
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

/// Whether a child may see the variable `name`.
pub fn env_allowed(name: &str) -> bool {
    if name.starts_with("LC_") {
        return true;
    }
    if cfg!(windows) {
        ENV_ALLOWLIST.iter().any(|a| a.eq_ignore_ascii_case(name))
    } else {
        ENV_ALLOWLIST.contains(&name)
    }
}

/// The variables of `vars` that a child may see. Values are passed through
/// untouched and never inspected.
pub fn scrub_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    vars.into_iter()
        .filter(|(k, _)| k.to_str().is_some_and(env_allowed))
        .collect()
}

/// Finds a CLI: the path in the override variable if one is set, otherwise
/// `program` in `PATH`. Returns an absolute path to an executable file.
pub fn locate(program: &str, bin_env: Option<&OsStr>, path_env: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(bin) = bin_env.filter(|b| !b.is_empty()) {
        let bin = PathBuf::from(bin);
        return is_executable(&bin).then(|| absolute(bin));
    }
    std::env::split_paths(path_env?)
        .flat_map(|dir| candidates(&dir, program))
        .find(|c| is_executable(c))
        .map(absolute)
}

fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

fn is_executable(path: &Path) -> bool {
    match std::fs::metadata(path) {
        #[cfg(unix)]
        Ok(meta) => {
            meta.is_file()
                && std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0
        }
        #[cfg(not(unix))]
        Ok(meta) => meta.is_file(),
        Err(_) => false,
    }
}

#[cfg(not(windows))]
fn candidates(dir: &Path, program: &str) -> Vec<PathBuf> {
    vec![dir.join(program)]
}

#[cfg(windows)]
fn candidates(dir: &Path, program: &str) -> Vec<PathBuf> {
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let mut found = vec![dir.join(program)];
    found.extend(
        exts.split(';')
            .filter(|e| !e.is_empty())
            .map(|e| dir.join(format!("{program}{}", e.to_ascii_lowercase()))),
    );
    found
}

/// A private scratch directory for one call: `work/` is the child's empty
/// working directory and `input/` holds files Cairn passes by path. Both are
/// removed when this is dropped.
#[derive(Debug)]
pub struct Scratch {
    dir: tempfile::TempDir,
    work: PathBuf,
    input: PathBuf,
}

impl Scratch {
    /// Creates a scratch directory under `root`. Fails if its working
    /// directory would be inside `repo`.
    pub fn create(root: &Path, repo: Option<&Path>) -> std::io::Result<Scratch> {
        let dir = tempfile::Builder::new()
            .prefix("cairn-agent-")
            .tempdir_in(root)?;
        #[cfg(unix)]
        std::fs::set_permissions(
            dir.path(),
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )?;
        let base = dir.path().canonicalize()?;
        let work = base.join("work");
        let input = base.join("input");
        if let Some(repo) = repo {
            let repo = repo
                .canonicalize()
                .unwrap_or_else(|_| absolute(repo.into()));
            if work.starts_with(&repo) {
                return Err(std::io::Error::other(format!(
                    "the scratch directory {} is inside the analysed repository {}; \
                     set TMPDIR to a directory outside it",
                    work.display(),
                    repo.display()
                )));
            }
        }
        std::fs::create_dir(&work)?;
        std::fs::create_dir(&input)?;
        Ok(Scratch { dir, work, input })
    }

    /// The child's working directory, empty.
    pub fn work(&self) -> &Path {
        &self.work
    }

    /// Where to write files passed to the child by path.
    pub fn input(&self) -> &Path {
        &self.input
    }

    /// The scratch directory itself.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

/// One process to run.
#[derive(Debug)]
pub struct Invocation {
    /// The binary, run directly (no shell).
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<OsString>,
    /// Bytes written to its stdin, which is then closed.
    pub stdin: Vec<u8>,
    /// Its working directory.
    pub cwd: PathBuf,
    /// Its whole environment.
    pub env: Vec<(OsString, OsString)>,
    /// Time allowed, covering the process and the draining of its output.
    pub timeout: Duration,
}

/// What a finished process left behind.
#[derive(Debug, Clone)]
pub struct Output {
    /// Exit code; `None` when a signal ended it.
    pub code: Option<i32>,
    /// Standard output, lossily decoded.
    pub stdout: String,
    /// Standard error, lossily decoded.
    pub stderr: String,
}

impl Output {
    /// Whether the process exited with code 0.
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// Why a run produced no [`Output`].
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// The binary does not exist.
    #[error("not found")]
    NotFound,
    /// The timeout passed; the process tree was killed.
    #[error("timed out")]
    TimedOut,
    /// Any other I/O failure.
    #[error(transparent)]
    Io(std::io::Error),
}

/// Runs one process to completion or timeout. See the module docs.
pub async fn run(inv: Invocation) -> Result<Output, RunError> {
    let mut cmd = tokio::process::Command::new(&inv.program);
    cmd.args(&inv.args)
        .current_dir(&inv.cwd)
        .env_clear()
        .envs(inv.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = spawn_retrying(&mut cmd).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => RunError::NotFound,
        _ => RunError::Io(e),
    })?;
    let mut guard = GroupGuard(child.id());
    let stdin = child.stdin.take();
    let input = inv.stdin;
    let work = async move {
        let write = async move {
            if let Some(mut pipe) = stdin {
                // A child that exits without reading its input is not an error here.
                let _ = pipe.write_all(&input).await;
                let _ = pipe.shutdown().await;
            }
        };
        let ((), out) = tokio::join!(write, child.wait_with_output());
        out
    };
    match tokio::time::timeout(inv.timeout, work).await {
        Ok(Ok(out)) => {
            guard.0 = None;
            Ok(Output {
                code: out.status.code(),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            })
        }
        Ok(Err(e)) => Err(RunError::Io(e)),
        Err(_) => Err(RunError::TimedOut),
    }
}

/// Spawns, retrying briefly on "text file busy", which happens when a binary
/// was written moments ago while another thread forked.
fn spawn_retrying(cmd: &mut tokio::process::Command) -> std::io::Result<tokio::process::Child> {
    let mut attempts = 0;
    loop {
        match cmd.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && attempts < 40 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            other => return other,
        }
    }
}

/// Kills the child's whole process group when dropped while still armed
/// (timeout, I/O error, or the caller dropping the call). `kill_on_drop`
/// covers the child itself, and the only process on non-Unix systems.
struct GroupGuard(Option<u32>);

impl Drop for GroupGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.0 {
            // `kill` the program rather than libc, so no `unsafe` is needed.
            let _ = std::process::Command::new("kill")
                .args(["-KILL", "--"])
                .arg(format!("-{pid}"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(names: &[&str]) -> Vec<(OsString, OsString)> {
        names
            .iter()
            .map(|n| (OsString::from(n), OsString::from("v")))
            .collect()
    }

    #[test]
    fn scrub_keeps_login_and_network_variables_only() {
        let key = format!("{}_API_KEY", "ANTHROPIC");
        let token = "CLAUDE_CODE_OAUTH_TOKEN";
        let kept = scrub_env(vars(&[
            "HOME",
            "PATH",
            "CLAUDE_CONFIG_DIR",
            "LC_ALL",
            "HTTPS_PROXY",
            &key,
            token,
            "ANTHROPIC_AUTH_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "CLAUDE_CODE_USE_BEDROCK",
            "GITHUB_TOKEN",
        ]));
        let names: Vec<_> = kept.iter().map(|(k, _)| k.to_str().unwrap()).collect();
        assert_eq!(
            names,
            ["HOME", "PATH", "CLAUDE_CONFIG_DIR", "LC_ALL", "HTTPS_PROXY"]
        );
    }

    #[test]
    fn nothing_on_the_allowlist_names_a_secret() {
        for name in ENV_ALLOWLIST {
            let upper = name.to_ascii_uppercase();
            for bad in ["KEY", "TOKEN", "SECRET", "PASSWORD", "CREDENTIAL"] {
                assert!(!upper.contains(bad), "{name}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn locate_prefers_override_then_path() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("claude");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        assert_eq!(locate("claude", None, Some(dir.path().as_os_str())), None);
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            locate("claude", None, Some(dir.path().as_os_str())),
            Some(bin.clone())
        );
        assert_eq!(
            locate("claude", Some(bin.as_os_str()), Some(OsStr::new(""))),
            Some(bin.clone())
        );
        let missing = dir.path().join("nope");
        assert_eq!(
            locate(
                "claude",
                Some(missing.as_os_str()),
                Some(dir.path().as_os_str())
            ),
            None
        );
        assert_eq!(locate("claude", None, None), None);
    }

    #[test]
    fn scratch_is_empty_private_and_removed() {
        let root = tempfile::tempdir().unwrap();
        let path;
        {
            let s = Scratch::create(root.path(), None).unwrap();
            path = s.path().to_path_buf();
            assert_eq!(std::fs::read_dir(s.work()).unwrap().count(), 0);
            assert!(s.input().is_dir());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(s.path()).unwrap().permissions().mode();
                assert_eq!(mode & 0o077, 0, "scratch dir must be private");
            }
        }
        assert!(!path.exists());
    }

    #[test]
    fn scratch_inside_the_repo_is_refused() {
        let repo = tempfile::tempdir().unwrap();
        let err = Scratch::create(repo.path(), Some(repo.path())).unwrap_err();
        assert!(err.to_string().contains("inside the analysed repository"));
        let outside = tempfile::tempdir().unwrap();
        assert!(Scratch::create(outside.path(), Some(repo.path())).is_ok());
    }
}
