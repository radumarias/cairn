//! Work that asks the developer's agent and ends cleanly on Ctrl-C.

use std::future::Future;
use std::time::Duration;

use anyhow::{Context, Result};

/// How long a command, after Ctrl-C or SIGTERM, waits for its work to be
/// dropped and its runtime to wind down before it exits anyway.
const STOP_GRACE: Duration = Duration::from_secs(2);

/// Waits for Ctrl-C or, on Unix, SIGTERM, and returns the exit code that
/// reports it: 128 plus the signal's number. A signal that cannot be listened
/// for is never received. Windows needs no more: the job object each agent
/// call runs in dies with Cairn.
async fn interrupted() -> i32 {
    let ctrl_c = async {
        match tokio::signal::ctrl_c().await {
            Ok(()) => 130,
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(unix)]
    let sigterm = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
                143
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let sigterm = std::future::pending::<i32>();
    tokio::select! {
        code = ctrl_c => code,
        code = sigterm => code,
    }
}

/// Runs `work` to its end. On Ctrl-C or SIGTERM the work is dropped, `stopped`
/// is called, and Cairn exits with the code that reports the signal.
pub fn run<T>(work: impl Future<Output = T>, stopped: impl FnOnce()) -> Result<T> {
    let runtime = tokio::runtime::Runtime::new().context("cannot start the async runtime")?;
    let (stop, mut stop_asked) = tokio::sync::oneshot::channel();
    let outcome = runtime.block_on(async {
        // Each agent call runs in its own process group, out of reach of the
        // terminal's Ctrl-C: end the call in flight before exiting, or it runs
        // on (for many minutes) after Cairn is gone. SIGTERM (a cancelled CI
        // job, `timeout`, `kill`) is handled the same way. The work below is
        // then dropped, as `serve` drops its tasks, so the call's scratch
        // directory is removed too; `std::process::exit` alone runs no
        // destructor. If the work does not stop in time (it is in a step that
        // does not yield), Cairn exits anyway.
        tokio::spawn(async move {
            let code = interrupted().await;
            cairn_agent::runner::kill_running();
            if stop.send(code).is_ok() {
                tokio::time::sleep(STOP_GRACE).await;
            }
            std::process::exit(code);
        });
        let done = tokio::select! {
            biased;
            Ok(code) = &mut stop_asked => return Err(code),
            done = work => done,
        };
        // The signal may have come while `work` finished without yielding
        // again: exit as it asks. A signal after this exits at once.
        stop_asked.close();
        stop_asked.try_recv().map_or(Ok(done), Err)
    });
    outcome.or_else(|code| {
        stopped();
        // `work` was dropped above (or had just finished): a call in flight
        // killed its process group and removed its scratch directory. Drop what
        // is left.
        runtime.shutdown_timeout(STOP_GRACE);
        std::process::exit(code)
    })
}
