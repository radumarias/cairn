//! `cairn serve`: prepare the graph, then serve the UI.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use cairn_graph::engine::Engine;
use cairn_server::watch::WatchConfig;
use cairn_server::{AppState, ServeConfig, bind};

use super::build::{Prepared, Served, load};

/// The options of `cairn serve`.
#[derive(Debug, Clone, Default)]
pub struct ServeOptions {
    /// Port from `--port`; falls back to the config, then a free port.
    pub port: Option<u16>,
    /// `--no-open`.
    pub no_open: bool,
    /// `--dev <vite-url>`.
    pub dev: Option<String>,
}

/// How long the runtime may take to wind down after Ctrl-C. A live refresh
/// runs graphify on a blocking thread that cannot be cancelled; without this
/// bound it would hold the exit until graphify finishes.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// Writes a status line to stdout, ignoring a closed pipe (EPIPE) so that
/// `cairn serve | head` does not panic.
fn say(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// The hosts `--dev` may name. Cairn sends nothing to another machine, so the
/// Vite server it proxies to must be on this one.
const DEV_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// Accepts `http://host:port` (an optional trailing `/`) where the host is
/// this machine (`localhost`, `127.0.0.1` or `[::1]`), and nothing else;
/// returns it without the trailing `/`.
fn validate_dev(url: &str) -> Result<String> {
    let bad = || {
        anyhow::anyhow!(
            "--dev must be a Vite server on this machine, like http://localhost:5173, got `{url}`"
        )
    };
    let rest = url.strip_prefix("http://").ok_or_else(bad)?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = rest.rsplit_once(':').ok_or_else(bad)?;
    let host_ok = DEV_HOSTS.iter().any(|h| host.eq_ignore_ascii_case(h));
    if host_ok && port.parse::<u16>().is_ok_and(|p| p > 0) {
        Ok(format!("http://{rest}"))
    } else {
        Err(bad())
    }
}

/// Escapes text for an HTML attribute value.
fn html_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Writes a 0600 HTML file that redirects to `url`, in a private (0700)
/// temporary directory, so the access token never appears in the browser's
/// command line (visible to other local users in `ps`). The directory is
/// deleted when the returned handle drops.
fn redirect_file(url: &str) -> Result<(tempfile::TempDir, std::path::PathBuf)> {
    let dir = tempfile::Builder::new()
        .prefix("cairn-open-")
        .tempdir()
        .context("cannot create a temporary directory")?;
    #[cfg(unix)]
    std::fs::set_permissions(
        dir.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .context("cannot restrict the temporary directory")?;
    let path = dir.path().join("open.html");
    let u = html_attr(url);
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0; url={u}\"><title>Cairn</title><a href=\"{u}\">Open Cairn</a>\n"
    );
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&path)
        .and_then(|mut f| f.write_all(html.as_bytes()))
        .context("cannot write the redirect file")?;
    Ok((dir, path))
}

/// Runs `serve`.
pub fn run(engine: &Engine, path: &Path, options: &ServeOptions) -> Result<()> {
    let mut options = options.clone();
    options.dev = options.dev.as_deref().map(validate_dev).transpose()?;
    let options = &options;
    // `Snapshot::build` enriches, so serve skips the enrichment `build` does.
    let prepared = load(engine, path)?;
    run_serve(engine.clone(), prepared, options)
}

/// Builds the snapshot, binds, starts live refresh, prints the URL, opens the
/// browser and serves until Ctrl-C.
///
/// On exit a running graphify refresh is not waited for: graphify runs in its
/// own process group (so Ctrl-C in the terminal does not reach it) and may
/// finish on its own, bounded by the configured timeout; it only rewrites
/// `graphify-out`, which the next run replaces anyway.
fn run_serve(engine: Engine, prepared: Prepared, options: &ServeOptions) -> Result<()> {
    super::bake::import_bundle(&prepared.repo);
    let Served {
        repo,
        config,
        snapshot,
    } = prepared
        .into_served()
        .context("cannot build the server snapshot")?;
    let (_, plans) = super::plan::compose(&repo, &snapshot);
    for line in super::plan::serve_lines(&plans) {
        eprintln!("{line}");
    }
    let system = snapshot.roots().is_system();
    let state = AppState::new(repo, snapshot);
    state.set_ollama_model(config.agent.ollama_model.clone());
    let serve_config = ServeConfig {
        port: options.port.or(config.serve.port),
        token: None,
        dev_proxy: options.dev.clone(),
    };
    let open_browser = config.serve.open && !options.no_open;
    let watch_config = WatchConfig {
        timeout: config.graph_timeout(),
        ..Default::default()
    };

    let runtime = tokio::runtime::Runtime::new().context("cannot start the async runtime")?;
    let result: Result<()> = runtime.block_on(async move {
        let running = bind(serve_config, state.clone()).await?;
        // Live refresh: keep the handle alive for as long as the server runs.
        // Without it the app still works, only without automatic refresh.
        // The watcher follows one repository; a system is served without it
        // until it can refresh one member at a time.
        let _watch = if system {
            eprintln!(
                "warning: live refresh is off for a system of repositories; \
                 restart `cairn serve` to see changes"
            );
            None
        } else {
            match cairn_server::watch::spawn_with(state.clone(), engine, watch_config) {
                Ok(w) => Some(w),
                Err(e) => {
                    eprintln!("warning: live refresh is off: {e}");
                    None
                }
            }
        };
        say("Cairn is running. Open this address (it contains your access token):");
        say(&running.url);
        say("Press Ctrl-C to stop.");
        // Kept alive until exit so the redirect file outlives the browser's read.
        let mut _redirect = None;
        if open_browser {
            match redirect_file(&running.url) {
                Ok((dir, file)) => {
                    if let Err(e) = open::that_detached(&file) {
                        eprintln!("warning: could not open the browser: {e}");
                    }
                    _redirect = Some(dir);
                }
                Err(e) => eprintln!("warning: could not open the browser: {e:#}"),
            }
        }
        let ctrl_c = async {
            match tokio::signal::ctrl_c().await {
                Ok(()) => {}
                Err(e) => {
                    eprintln!("warning: cannot listen for Ctrl-C ({e}); stop with SIGTERM");
                    std::future::pending::<()>().await;
                }
            }
        };
        // SIGTERM ends the server the same way, so no agent call is left behind.
        #[cfg(unix)]
        let sigterm = async {
            use tokio::signal::unix::{SignalKind, signal};
            match signal(SignalKind::terminate()) {
                Ok(mut s) => {
                    s.recv().await;
                }
                Err(_) => std::future::pending::<()>().await,
            }
        };
        // Windows: Ctrl-Break, a closed console and a system shutdown do the
        // same, as far as Windows leaves time for it. Whatever is cut short,
        // the job object each agent call runs in dies with Cairn.
        #[cfg(windows)]
        let sigterm = async {
            use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_shutdown};
            let (Ok(mut brk), Ok(mut close), Ok(mut down)) =
                (ctrl_break(), ctrl_close(), ctrl_shutdown())
            else {
                return std::future::pending::<()>().await;
            };
            tokio::select! {
                _ = brk.recv() => {}
                _ = close.recv() => {}
                _ = down.recv() => {}
            }
        };
        #[cfg(not(any(unix, windows)))]
        let sigterm = std::future::pending::<()>();
        let shutdown = async {
            tokio::select! {
                () = ctrl_c => {}
                () = sigterm => {}
            }
        };
        let result = tokio::select! {
            r = running.serve() => r.context("the server stopped"),
            () = shutdown => {
                say("Shutting down.");
                Ok(())
            }
        };
        // An agent runs in its own process group, so Ctrl-C in the terminal
        // does not reach it: end the calls still running.
        cairn_agent::runner::kill_running();
        result
    });
    runtime.shutdown_timeout(SHUTDOWN_GRACE);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_url_validation() {
        for ok in [
            "http://localhost:5173",
            "http://127.0.0.1:5173/",
            "http://[::1]:80",
            "http://LOCALHOST:5173",
        ] {
            assert!(validate_dev(ok).is_ok(), "{ok}");
        }
        for bad in [
            "localhost:5173",
            "https://localhost:1",
            "http://localhost",
            "http://:1",
            "http://localhost:99999",
            "http://localhost:1/a",
            "http://a b:1",
            // Another machine: Cairn proxies to this one only.
            "http://example.com:5173",
            "http://192.168.1.10:5173",
            "http://0.0.0.0:5173",
            "http://127.0.0.1.example.com:5173",
            "http://localhost.example.com:5173",
            "http://user@localhost:5173",
            "http://[::2]:5173",
        ] {
            assert!(validate_dev(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn redirect_file_is_private_and_points_at_the_url() {
        let (dir, file) = redirect_file("http://127.0.0.1:1/tok/?a=1&b=2").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("url=http://127.0.0.1:1/tok/?a=1&amp;b=2"));
        // Unix modes only: on Windows the temporary directory is already
        // private to the user.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        let p = dir.path().to_path_buf();
        drop(dir);
        assert!(!p.exists());
    }
}
