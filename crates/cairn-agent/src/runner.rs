//! Runs an agent CLI as a child process, safely (R3).
//!
//! - No shell: the binary is started directly with an argument vector.
//! - The prompt goes on stdin, never on the command line.
//! - The working directory is a fresh, empty, private directory under a
//!   per-user root ([`default_scratch_root`]), removed after the call. Agent CLIs load hooks and
//!   MCP servers from the directory they run in, so the child never runs inside
//!   the analysed repository; a call whose scratch directory would fall inside
//!   it is refused.
//! - The environment is cleared and refilled from [`ENV_ALLOWLIST`] (plus any
//!   `LC_*` variable): enough for the CLI to find its own login and reach the
//!   network, and nothing that carries a credential. In particular no
//!   `*_API_KEY`, no `*_TOKEN` and no cloud credential variable is passed.
//! - On Unix the child leads its own process group. When it exits, times
//!   out, or the call is dropped, the whole group gets `SIGKILL`. On Windows
//!   the child starts suspended inside its own job object, and the job is
//!   terminated at the same points (see `job.rs`).
//! - Limit, on Unix only (#261): a process the agent starts that leaves the
//!   group, with `setsid()` or `setpgid()` (Node's `spawn` with
//!   `detached: true` does this), is not killed and can outlive the call and
//!   Cairn. Nothing finds it once it has left: when the agent exits, the
//!   kernel gives it to the nearest subreaper or to `init` (Linux) or to
//!   `launchd` (macOS, which has no subreaper), not to Cairn. If it still
//!   holds the agent's output pipes, `run` stops waiting for them after
//!   `PIPE_GRACE`. Cairn runs Claude Code with no tools and no MCP servers,
//!   but the developer's own hooks (`~/.claude/settings.json`, such as a
//!   `SessionStart` hook) still run and may start one with `setsid`; so may
//!   another CLI, or a background updater. Windows has no
//!   such limit: the job object has no breakaway flag, so every process the
//!   agent starts stays in it.
//! - Calls to one binary run one at a time, or as many at once as each of them
//!   allows ([`call_slot`]), also across an update of the CLI that points a
//!   symlink at a new version.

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

/// Finds a CLI: the override variable's value if one is set, otherwise
/// `program` in `PATH`. Returns an absolute path to an executable file.
///
/// An override that is a bare name (`claude`) is looked up in `PATH`; one
/// with a directory must be an absolute path.
///
/// Relative `PATH` entries (`.`, or an empty entry from `a::b` or a trailing
/// `:`) are ignored: they would resolve against Cairn's current directory,
/// which may be the untrusted repository being analysed.
pub fn locate(program: &str, bin_env: Option<&OsStr>, path_env: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(bin) = bin_env.filter(|b| !b.is_empty()) {
        let bin = PathBuf::from(bin);
        if bin.is_absolute() {
            return is_executable(&bin).then_some(bin);
        }
        if bin.components().count() != 1 {
            return None;
        }
        return search(&bin.to_string_lossy(), path_env?);
    }
    search(program, path_env?)
}

fn search(program: &str, path_env: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path_env)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| candidates(&dir, program))
        .find(|c| is_executable(c))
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
    // Only names with an extension: npm puts an extensionless sh shim next to
    // `claude.cmd`, and Windows cannot start it.
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    exts.split(';')
        .filter(|e| !e.is_empty())
        .map(|e| dir.join(format!("{program}{}", e.to_ascii_lowercase())))
        .collect()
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
    /// directory would be inside any of `repos`: the analysed repository, or
    /// every member of a system and the system's own directory.
    pub fn create(root: &Path, repos: &[PathBuf]) -> std::io::Result<Scratch> {
        std::fs::create_dir_all(root)?;
        let dir = tempfile::Builder::new()
            .prefix("cairn-agent-")
            .tempdir_in(root)?;
        #[cfg(unix)]
        std::fs::set_permissions(
            dir.path(),
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )?;
        let base = without_verbatim(dir.path().canonicalize()?);
        let work = base.join("work");
        let input = base.join("input");
        for repo in repos {
            let repo = repo.canonicalize().or_else(|_| std::path::absolute(repo))?;
            if comparable(&work).starts_with(comparable(&repo)) {
                return Err(std::io::Error::other(format!(
                    "the scratch directory {} is inside the analysed repository {}",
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

/// `path` without the `\\?\` prefix that `canonicalize` adds on Windows,
/// when the rest is an ordinary drive path short enough to leave room for a
/// name beneath it within `MAX_PATH`. A child whose working directory keeps
/// the prefix may not cope: `cmd.exe`, which runs npm's `.cmd` shims, refuses
/// it and falls back to the Windows directory. Elsewhere `path` is returned
/// as it is.
pub fn without_verbatim(path: PathBuf) -> PathBuf {
    match drive_path(&path) {
        Some(rest) if rest.encode_utf16().count() <= SHORT_PATH => PathBuf::from(rest),
        _ => path,
    }
}

/// UTF-16 units a path may have and still take a file name beneath it
/// within `MAX_PATH` (260).
const SHORT_PATH: usize = 200;

/// `path` with any verbatim drive prefix dropped, however long: two paths in
/// this form can be compared with `starts_with`.
fn comparable(path: &Path) -> PathBuf {
    drive_path(path).map_or_else(|| path.to_path_buf(), PathBuf::from)
}

/// The drive path behind a `\\?\C:\...` path, on Windows.
#[cfg(windows)]
fn drive_path(path: &Path) -> Option<&str> {
    use std::path::{Component, Prefix};
    let disk = matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_))
    );
    disk.then(|| path.to_str()?.strip_prefix(r"\\?\"))?
}

#[cfg(not(windows))]
fn drive_path(_: &Path) -> Option<&str> {
    None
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

/// Time allowed, after the process exits, for its output pipes to close.
/// Something that escaped its process group may hold them open; what was
/// written so far is kept.
const PIPE_GRACE: Duration = Duration::from_secs(2);

/// Runs one process to completion or timeout. See the module docs.
///
/// The timeout covers the process itself. When the process exits, whatever
/// else is left in its process group is killed, and its output is collected.
pub async fn run(inv: Invocation) -> Result<Output, RunError> {
    let started = tokio::time::Instant::now();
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
    #[cfg(windows)]
    cmd.creation_flags(crate::job::CREATION_FLAGS);
    let mut child = spawn_retrying(&mut cmd).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => RunError::NotFound,
        _ => RunError::Io(e),
    })?;
    // On error the suspended child is dropped, and `kill_on_drop` ends it.
    // Windows: the guard holds the job's own id, never the pid, which is free
    // for reuse once the child has been waited for.
    #[cfg(windows)]
    let group = Some(contain(&child).map_err(RunError::Io)?);
    #[cfg(not(windows))]
    let group = child.id();
    let guard = GroupGuard::new(group);
    if let Some(mut pipe) = child.stdin.take() {
        let input = inv.stdin;
        tokio::spawn(async move {
            // A child that exits without reading its input is not an error here.
            let _ = pipe.write_all(&input).await;
            let _ = pipe.shutdown().await;
        });
    }
    let stdout = Collector::start(child.stdout.take());
    let stderr = Collector::start(child.stderr.take());
    let waited = async {
        #[cfg(unix)]
        if let Some(pid) = child.id() {
            leader_exited(pid).await.map_err(RunError::Io)?;
        }
        // Windows: the guard names the job by its own id, not the pid, so
        // waiting is safe; then end what the child left in the job.
        #[cfg(windows)]
        child.wait().await.map_err(RunError::Io)?;
        // The child has exited but is not reaped yet, so its process group id
        // cannot have been reused: end whatever it left in the group.
        drop(guard);
        child.wait().await.map_err(RunError::Io)
    };
    // On timeout, dropping `waited` kills the group and dropping `child`
    // kills the child.
    let status = tokio::time::timeout(inv.timeout, waited)
        .await
        .map_err(|_| RunError::TimedOut)??;
    let left = inv.timeout.saturating_sub(started.elapsed());
    let grace = PIPE_GRACE.min(left).max(Duration::from_millis(100));
    Ok(Output {
        code: status.code(),
        stdout: stdout.finish(grace).await,
        stderr: stderr.finish(grace).await,
    })
}

/// Waits until the process `pid` has exited, without reaping it.
#[cfg(unix)]
async fn leader_exited(pid: u32) -> std::io::Result<()> {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
    let Some(pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return Ok(());
    };
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
    loop {
        match waitid(WaitId::Pid(pid), options) {
            Ok(Some(_)) => return Ok(()),
            Ok(None) | Err(rustix::io::Errno::INTR) => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Reads a pipe to the end on its own task, keeping what arrived so far.
struct Collector {
    buf: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl Collector {
    fn start<R: tokio::io::AsyncRead + Unpin + Send + 'static>(pipe: Option<R>) -> Collector {
        let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let task = pipe.map(|mut pipe| {
            let buf = buf.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncReadExt;
                let mut chunk = [0u8; 8192];
                while let Ok(n) = pipe.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    buf.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .extend_from_slice(&chunk[..n]);
                }
            })
        });
        Collector { buf, task }
    }

    async fn finish(mut self, grace: Duration) -> String {
        if let Some(task) = self.task.take() {
            let abort = task.abort_handle();
            if tokio::time::timeout(grace, task).await.is_err() {
                abort.abort();
            }
        }
        let bytes = self.buf.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// Spawns, retrying briefly on "text file busy", which happens when a binary
/// was written moments ago while another thread forked.
async fn spawn_retrying(
    cmd: &mut tokio::process::Command,
) -> std::io::Result<tokio::process::Child> {
    let mut attempts = 0;
    loop {
        match cmd.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && attempts < 40 => {
                attempts += 1;
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            other => return other,
        }
    }
}

/// Process groups of calls still running, so a shutdown can end them.
static RUNNING: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// Kills the process group of every call still running. A binary that
/// handles Ctrl-C or SIGTERM should call this before it exits: each agent
/// runs in its own process group, so the terminal's signal does not reach it.
pub fn kill_running() {
    let groups = std::mem::take(&mut *RUNNING.lock().unwrap_or_else(|e| e.into_inner()));
    for pgid in groups {
        kill_group(pgid);
    }
}

/// Kills the child's whole process group when dropped: after the child
/// exits, on timeout, on an I/O error, or when the caller drops the call.
/// `kill_on_drop` covers the child itself, and is all there is on systems
/// other than Unix and Windows.
struct GroupGuard(Option<u32>);

impl GroupGuard {
    fn new(pid: Option<u32>) -> GroupGuard {
        if let Some(pid) = pid {
            RUNNING.lock().unwrap_or_else(|e| e.into_inner()).push(pid);
        }
        GroupGuard(pid)
    }
}

impl Drop for GroupGuard {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            RUNNING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|p| *p != pid);
            kill_group(pid);
        }
    }
}

/// Sends SIGKILL to the process group `pgid`. Never to group 0 or 1, which
/// would mean Cairn's own group or every process.
#[cfg(unix)]
fn kill_group(pgid: u32) {
    use rustix::process::{Pid, Signal, kill_process_group};
    if pgid > 1
        && let Some(pid) = i32::try_from(pgid).ok().and_then(Pid::from_raw)
    {
        // ESRCH (the group is already gone) is the common, expected case.
        let _ = kill_process_group(pid, Signal::KILL);
    }
}

/// Job objects of calls still running, by an id of their own (see
/// [`contain`]). A job is removed when it is terminated.
#[cfg(windows)]
static JOBS: std::sync::Mutex<Vec<(u32, crate::job::Job)>> = std::sync::Mutex::new(Vec::new());

/// Puts the suspended `child` in a new job object, lets it run, and returns
/// the job's id: a counter, unique while any call could still be running.
#[cfg(windows)]
fn contain(child: &tokio::process::Child) -> std::io::Result<u32> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(2);
    let (Some(pid), Some(handle)) = (child.id(), child.raw_handle()) else {
        return Err(std::io::Error::other("the agent exited before it started"));
    };
    let job = crate::job::Job::contain(handle, pid)?;
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    JOBS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((id, job));
    Ok(id)
}

/// Terminates the job with this id: the child and every process it started.
#[cfg(windows)]
fn kill_group(id: u32) {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = jobs.iter().position(|(j, _)| *j == id) {
        let (_, job) = jobs.swap_remove(i);
        drop(jobs);
        job.terminate();
    }
}

#[cfg(not(any(unix, windows)))]
fn kill_group(_pgid: u32) {}

/// Every slot of one CLI binary.
const SLOTS: u32 = 64;

/// The most calls to one binary that can run at once ([`call_slot`]).
pub const MAX_PARALLEL: u32 = 16;

/// Waits until `program` may be called, and holds its place until the slot is
/// dropped. At most `parallel` such calls run at once, so with 1, which a
/// [`Request`](crate::Request) asks for unless told otherwise, a call runs
/// alone. The slots are shared by the whole process, however many provider
/// values exist, and are given out in the order in which they were asked for.
///
/// The binary is named by [`lock_key`]: the path as located, unresolved. An
/// update that points a `claude` symlink (or a directory on `PATH`) at a new
/// version therefore leaves the key, and the slots, as they were.
pub async fn call_slot(program: &Path, parallel: u32) -> tokio::sync::OwnedSemaphorePermit {
    // A call takes a larger share of all slots the fewer may run beside it.
    let share = SLOTS / parallel.clamp(1, MAX_PARALLEL);
    let slots = call_slots(program);
    match slots.acquire_many_owned(share).await {
        Ok(slot) => slot,
        // Nobody closes them.
        Err(_) => unreachable!("the slots are never closed"),
    }
}

fn call_slots(program: &Path) -> std::sync::Arc<tokio::sync::Semaphore> {
    type Slots = std::collections::HashMap<PathBuf, std::sync::Arc<tokio::sync::Semaphore>>;
    static ALL: std::sync::OnceLock<std::sync::Mutex<Slots>> = std::sync::OnceLock::new();
    let key = lock_key(program);
    ALL.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(key)
        .or_insert_with(|| std::sync::Arc::new(tokio::sync::Semaphore::new(SLOTS as usize)))
        .clone()
}

/// The key [`call_slot`] uses for `program`: the path as the provider
/// located it, made absolute. Nothing in it is resolved.
///
/// CLIs update themselves by pointing a symlink at a new version: the file
/// (the native installer's `~/.local/bin/claude -> .../versions/<v>`, npm's
/// `bin/claude -> .../cli.js`) or a directory on `PATH` (`~/.nix-profile/bin`,
/// a `current` directory). Resolving any of them would give calls before and
/// after an update two locks. The price is that two spellings of one binary
/// (a symlink and its target, or `bin/../bin/claude`) get two locks; one
/// process locates each CLI the same way every time, so that does not happen
/// in Cairn.
fn lock_key(program: &Path) -> PathBuf {
    std::path::absolute(program).unwrap_or_else(|_| program.to_path_buf())
}

/// Where scratch directories go by default: a per-user directory, so no
/// other user can plant files (such as a `CLAUDE.md`) in a parent of the
/// child's working directory. `$XDG_RUNTIME_DIR/cairn` when set, otherwise
/// `~/.cache/cairn/agent` on Linux and other Unix systems; on macOS and
/// Windows the temp directory, which is already per user.
pub fn default_scratch_root() -> PathBuf {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    if cfg!(any(target_os = "macos", windows)) {
        return std::env::temp_dir();
    }
    if let Some(run) = var("XDG_RUNTIME_DIR") {
        return run.join("cairn");
    }
    if let Some(cache) = var("XDG_CACHE_HOME") {
        return cache.join("cairn").join("agent");
    }
    if let Some(home) = var("HOME") {
        return home.join(".cache").join("cairn").join("agent");
    }
    std::env::temp_dir()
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

    // Unix only: uses the executable bit. Windows: see below.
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
        let path = dir.path().as_os_str();
        assert_eq!(
            locate("x", Some(OsStr::new("claude")), Some(path)),
            Some(bin.clone()),
            "a bare override is looked up in PATH"
        );
        assert_eq!(locate("x", Some(OsStr::new("./claude")), Some(path)), None);
        assert_eq!(
            locate("x", Some(OsStr::new("bin/claude")), Some(path)),
            None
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

    // Unix only: uses the executable bit. Windows: see below.
    #[cfg(unix)]
    #[test]
    fn relative_path_entries_are_ignored() {
        use std::os::unix::fs::PermissionsExt;
        let cwd = std::env::current_dir().unwrap();
        let dir = tempfile::tempdir_in(&cwd).unwrap();
        let bin = dir.path().join("claude");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rel = dir.path().strip_prefix(&cwd).unwrap();
        let path = std::env::join_paths([rel, Path::new("")]).unwrap();
        assert_eq!(locate("claude", None, Some(&path)), None);
    }

    /// Windows counterpart of the two tests above: there is no executable
    /// bit, so a name counts only with a `PATHEXT` extension.
    #[cfg(windows)]
    #[test]
    fn locate_on_windows_needs_a_pathext_extension_and_an_absolute_path_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().as_os_str();
        // npm's extensionless sh shim, which Windows cannot start.
        std::fs::write(dir.path().join("claude"), "#!/bin/sh\n").unwrap();
        assert_eq!(locate("claude", None, Some(path)), None);
        let bin = dir.path().join("claude.cmd");
        std::fs::write(&bin, "@echo off\r\n").unwrap();
        assert_eq!(locate("claude", None, Some(path)), Some(bin.clone()));
        assert_eq!(
            locate("x", Some(OsStr::new("claude")), Some(path)),
            Some(bin.clone()),
            "a bare override is looked up in PATH"
        );
        assert_eq!(
            locate("claude", Some(bin.as_os_str()), Some(OsStr::new(""))),
            Some(bin.clone())
        );
        assert_eq!(locate("x", Some(OsStr::new(r".\claude")), Some(path)), None);
        assert_eq!(
            locate("x", Some(OsStr::new(r"bin\claude")), Some(path)),
            None
        );
        assert_eq!(locate("claude", None, None), None);

        // A relative PATH entry is ignored.
        let cwd = std::env::current_dir().unwrap();
        let near = tempfile::tempdir_in(&cwd).unwrap();
        std::fs::write(near.path().join("claude.cmd"), "@echo off\r\n").unwrap();
        let rel = near.path().strip_prefix(&cwd).unwrap();
        let rel_path = std::env::join_paths([rel, Path::new("")]).unwrap();
        assert_eq!(locate("claude", None, Some(&rel_path)), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_verbatim_drive_path_loses_its_prefix() {
        assert_eq!(
            without_verbatim(PathBuf::from(r"\\?\C:\Users\a\work")),
            PathBuf::from(r"C:\Users\a\work")
        );
        // A share, or a path too long for MAX_PATH, keeps it.
        let unc = PathBuf::from(r"\\?\UNC\server\share\x");
        assert_eq!(without_verbatim(unc.clone()), unc);
        let long = PathBuf::from(format!(r"\\?\C:\{}", "a".repeat(300)));
        assert_eq!(without_verbatim(long.clone()), long);
        // Compared, the two forms of one path agree whatever the length.
        let short = Path::new(r"C:\");
        assert!(!long.join("work").starts_with(short));
        assert!(comparable(&long.join("work")).starts_with(comparable(short)));
        let dir = tempfile::tempdir().unwrap();
        let canonical = without_verbatim(dir.path().canonicalize().unwrap());
        assert!(!canonical.to_string_lossy().starts_with(r"\\?\"));
        assert!(canonical.is_dir());
    }

    #[test]
    fn each_binary_has_its_own_slots() {
        let a = call_slots(Path::new("/nonexistent/a"));
        let b = call_slots(Path::new("/nonexistent/a"));
        let c = call_slots(Path::new("/nonexistent/c"));
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        assert!(!std::sync::Arc::ptr_eq(&a, &c));
    }

    #[tokio::test]
    async fn as_many_calls_run_at_once_as_each_allows() {
        let now = async |parallel: u32, program: &str| {
            let slot = call_slot(Path::new(program), parallel);
            tokio::time::timeout(Duration::from_millis(20), slot)
                .await
                .ok()
        };
        let program = "/nonexistent/slots";
        let first = now(3, program).await.unwrap();
        let second = now(3, program).await.unwrap();
        let third = now(3, program).await.unwrap();
        assert!(now(3, program).await.is_none(), "three are the most");
        assert!(now(3, "/nonexistent/other").await.is_some());
        drop(first);
        assert!(now(1, program).await.is_none(), "one alone waits for all");
        drop((second, third));
        let alone = now(1, program).await.unwrap();
        assert!(now(16, program).await.is_none(), "nothing runs beside it");
        drop(alone);
        assert!(now(0, program).await.is_some());
    }

    // Unix only: makes symlinks.
    #[cfg(unix)]
    #[test]
    fn the_lock_key_survives_an_update_of_any_symlink_in_the_path() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        for d in ["v1", "v2", "env-a/bin", "env-b/bin"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
            std::fs::write(base.join(d).join("claude"), "").unwrap();
        }
        let retarget = |link: &Path, to: &Path| {
            std::fs::remove_file(link).unwrap();
            symlink(to, link).unwrap();
        };

        // The file is a symlink to a version, and an update moves it.
        let link = base.join("v1/claude.link");
        symlink(base.join("v1/claude"), &link).unwrap();
        let key = lock_key(&link);
        assert_eq!(key, link);
        retarget(&link, &base.join("v2/claude"));
        assert_eq!(lock_key(&link), key);

        // A directory on PATH is a symlink to an environment (a Nix profile),
        // and an update moves it.
        let profile = base.join("profile");
        symlink(base.join("env-a"), &profile).unwrap();
        let bin = profile.join("bin/claude");
        let key = lock_key(&bin);
        assert_eq!(key, bin);
        retarget(&profile, &base.join("env-b"));
        assert_eq!(lock_key(&bin), key);

        // Nothing is resolved, so another spelling is another key.
        assert_ne!(lock_key(&base.join("env-b/bin/claude")), key);
    }

    #[test]
    fn the_lock_key_of_a_relative_path_is_absolute() {
        let key = lock_key(Path::new("bin/claude"));
        assert!(key.is_absolute(), "{key:?}");
        assert!(key.ends_with("bin/claude"), "{key:?}");
    }

    #[test]
    fn scratch_is_empty_private_and_removed() {
        let root = tempfile::tempdir().unwrap();
        let path;
        {
            let s = Scratch::create(root.path(), &[]).unwrap();
            path = s.path().to_path_buf();
            assert_eq!(std::fs::read_dir(s.work()).unwrap().count(), 0);
            assert!(s.input().is_dir());
            // Unix modes only: on Windows the default root, the temporary
            // directory, is already private to the user.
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
        let repos = [repo.path().to_path_buf()];
        let err = Scratch::create(repo.path(), &repos).unwrap_err();
        assert!(err.to_string().contains("inside the analysed repository"));
        let outside = tempfile::tempdir().unwrap();
        assert!(Scratch::create(outside.path(), &repos).is_ok());
    }

    #[test]
    fn scratch_inside_any_root_of_a_system_is_refused() {
        let system = tempfile::tempdir().unwrap();
        let core = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let roots = [
            core.path().to_path_buf(),
            cli.path().to_path_buf(),
            system.path().to_path_buf(),
        ];
        for inside in [core.path(), cli.path(), system.path()] {
            let err = Scratch::create(&inside.join("deep"), &roots).unwrap_err();
            assert!(
                err.to_string().contains("inside the analysed repository"),
                "{inside:?}: {err}"
            );
        }
        let outside = tempfile::tempdir().unwrap();
        assert!(Scratch::create(outside.path(), &roots).is_ok());
    }
}
