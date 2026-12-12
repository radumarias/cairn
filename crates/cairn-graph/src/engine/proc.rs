//! Runs a child process with a timeout that covers the whole process group
//! and the draining of its output pipes. On Windows a job object stands in
//! for the process group (see `job.rs`).

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How a run can fail before there is an exit status to look at.
#[derive(Debug)]
pub(crate) enum RunError {
    /// The binary does not exist.
    NotFound,
    /// The binary exists but may not be executed.
    PermissionDenied,
    /// The timeout passed; the whole process group (on Windows, the job) was killed.
    TimedOut,
    /// Any other I/O failure.
    Io(std::io::Error),
}

/// What a finished child left behind.
pub(crate) struct Captured {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Spawns, retrying briefly on "text file busy", which happens when a script
/// was written moments ago while another thread forked.
pub(crate) fn spawn_retrying(cmd: &mut Command) -> std::io::Result<Child> {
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

/// Runs `cmd` with null stdin and piped output. One deadline bounds the child
/// and the draining of its pipes, so a background grandchild that keeps a pipe
/// open cannot block forever. On timeout the whole process group is killed.
/// A timeout too large to add to the clock means no deadline.
pub(crate) fn run_capture(mut cmd: Command, timeout: Duration) -> Result<Captured, RunError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, super::job::CREATE_SUSPENDED);
    let mut child = spawn_retrying(&mut cmd).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => RunError::NotFound,
        std::io::ErrorKind::PermissionDenied => RunError::PermissionDenied,
        _ => RunError::Io(e),
    })?;
    // What `kill_group` kills: the process group (its leader's pid) on Unix,
    // the job on Windows.
    #[cfg(unix)]
    let group = child.id();
    // Dropped at the end of this function, which kills anything the child
    // left running.
    #[cfg(windows)]
    let group = {
        use std::os::windows::io::AsRawHandle;
        match super::job::Job::contain(child.as_raw_handle(), child.id()) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Io(e));
            }
        }
    };
    #[cfg(not(any(unix, windows)))]
    let group = child.id();
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let deadline = Instant::now().checked_add(timeout);
    let expired = || deadline.is_some_and(|d| Instant::now() >= d);

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if expired() => {
                kill_group(&mut child, &group);
                return Err(RunError::TimedOut);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => {
                kill_group(&mut child, &group);
                return Err(RunError::Io(e));
            }
        }
    };
    let collect = |rx: &Receiver<String>| match deadline {
        None => Ok(rx.recv().unwrap_or_default()),
        Some(d) => match rx.recv_timeout(d.saturating_duration_since(Instant::now())) {
            Ok(text) => Ok(text),
            Err(RecvTimeoutError::Timeout) => Err(RunError::TimedOut),
            Err(RecvTimeoutError::Disconnected) => Ok(String::new()),
        },
    };
    let stdout = collect(&out);
    let stderr = collect(&err);
    match (stdout, stderr) {
        (Ok(stdout), Ok(stderr)) => Ok(Captured {
            status,
            stdout,
            stderr,
        }),
        _ => {
            // A leftover process still holds a pipe: kill it so the readers end.
            kill_group(&mut child, &group);
            Err(RunError::TimedOut)
        }
    }
}

#[cfg(unix)]
fn kill_group(child: &mut Child, pgid: &u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--"])
        .arg(format!("-{pgid}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(windows)]
fn kill_group(child: &mut Child, job: &super::job::Job) {
    job.terminate();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(any(unix, windows)))]
fn kill_group(child: &mut Child, _pid: &u32) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Reads a pipe to the end on its own thread so a full pipe cannot stall the child.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    rx
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    /// Whether `tasklist` lists a live process with this pid.
    fn alive(pid: &str) -> bool {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .unwrap();
        assert!(out.status.success(), "tasklist failed: {out:?}");
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }

    /// The Windows counterpart of killing the process group: a timed-out child
    /// and the grandchild it started are both gone afterwards.
    #[test]
    fn a_timed_out_child_and_its_children_are_killed() {
        let dir = tempfile::tempdir().unwrap();
        let pids = dir.path().join("pids.txt");
        let script = format!(
            "$p = Start-Process -PassThru -NoNewWindow -FilePath ping.exe -ArgumentList '-n','300','127.0.0.1'; \
             Set-Content -LiteralPath '{}' -Value \"$PID $($p.Id)\"; Start-Sleep -Seconds 300",
            pids.display()
        );
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        let started = Instant::now();
        let result = run_capture(cmd, Duration::from_secs(15));
        assert!(matches!(result, Err(RunError::TimedOut)), "not a timeout");
        assert!(started.elapsed() < Duration::from_secs(60));
        let text = std::fs::read_to_string(&pids).expect("the child wrote its pids in time");
        let ids: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(ids.len(), 2, "{text:?}");
        for _ in 0..250 {
            if !ids.iter().any(|pid| alive(pid)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("still running after the timeout: {ids:?}");
    }
}
