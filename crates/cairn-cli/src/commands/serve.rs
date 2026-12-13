//! `cairn serve`: prepare the graph, then serve the UI.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use cairn_graph::engine::Engine;
use cairn_graph::load::{Graph, SourceRoots};
use cairn_server::watch::WatchConfig;
use cairn_server::{AppState, ServeConfig, bind};
use cairn_store::Store;
use cairn_store::bundle::{self, BundleError, Imported, Member};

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

/// What reading one member's bundle did.
type MemberImport = (String, Result<Imported, BundleError>);

/// In a system, fills the system's cache under `home` from the bundle each
/// member committed while it was served alone (`<member>/.cairn/bundle/`):
/// a node slot is moved to the system's node of that member whose
/// `local_id` is its id, and its citations gain the member's name (see
/// `bundle::import_member`). Only those bundled lessons cross into a system;
/// progress and notes start fresh (docs/design/multi-repo.md, question 6).
/// One repository has no members and reads nothing here. A member with no
/// bundle is left out of the result. Fails only when the system's database
/// cannot be opened.
fn import_member_bundles(
    home: &Path,
    graph: &Graph,
    roots: &SourceRoots,
) -> Result<Vec<MemberImport>, BundleError> {
    let members: Vec<(&str, &Path)> = roots
        .roots()
        .into_iter()
        .filter_map(|(name, root)| Some((name?, root)))
        // The config keeps the system's directory out of every member; its
        // own bundle is not read again as a member's.
        .filter(|(_, root)| !same_dir(root, home))
        // A bundle that cannot be checked is read, so its error is a warning.
        .filter(|(_, root)| {
            !matches!(
                super::bake::bundle_dir(root)
                    .join(bundle::NARRATIONS_FILE)
                    .try_exists(),
                Ok(false)
            )
        })
        .collect();
    if members.is_empty() {
        return Ok(Vec::new());
    }
    let store = Store::open(home)?;
    let ids = local_ids(graph);
    Ok(members
        .into_iter()
        .map(|(name, root)| {
            let own = ids.get(name);
            let node = |local: &str| -> Option<String> {
                own?.get(local).copied().flatten().map(str::to_owned)
            };
            let member = Member { name, node: &node };
            let dir = super::bake::bundle_dir(root);
            (
                name.to_owned(),
                bundle::import_member(&store, &dir, &member),
            )
        })
        .collect())
}

/// Whether `a` and `b` are the same directory, links resolved.
fn same_dir(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (a.canonicalize(), b.canonicalize()),
            (Ok(x), Ok(y)) if x == y
        )
}

/// Per member, graphify's `local_id` of each of its nodes to the node's id in
/// the system. A `local_id` two nodes of one member share maps to `None`, so
/// neither gets the other's lesson.
fn local_ids(graph: &Graph) -> HashMap<&str, HashMap<&str, Option<&str>>> {
    let mut out: HashMap<&str, HashMap<&str, Option<&str>>> = HashMap::new();
    for node in graph.nodes() {
        let Some(repo) = graph.repo_of(&node.id) else {
            continue;
        };
        let Some(local) = graph
            .node_extra(&node.id)
            .and_then(|x| x.get("local_id"))
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        out.entry(repo)
            .or_default()
            .entry(local)
            .and_modify(|id| *id = None)
            .or_insert(Some(node.id.as_str()));
    }
    out
}

/// The lines `serve` prints for [`import_member_bundles`]: `Ok` for stdout,
/// `Err` for a warning on stderr. A bundle that cannot be read is a warning
/// and serve goes on.
fn member_bundle_lines(results: &[MemberImport]) -> Vec<Result<String, String>> {
    let mut lines = Vec::new();
    for (name, result) in results {
        match result {
            Ok(n) => {
                if n.added > 0 {
                    lines.push(Ok(format!(
                        "bundle of {name}: {} narrations added to the cache",
                        n.added
                    )));
                }
                // Said once, when the bundle brought something new, not on
                // every serve.
                if n.unmapped > 0 && n.added > 0 {
                    lines.push(Ok(format!(
                        "bundle of {name}: {} narrations kept to {name} alone (areas, paths and steps, or symbols not in this system)",
                        n.unmapped
                    )));
                }
                if n.invalid > 0 {
                    lines.push(Err(format!(
                        "warning: bundle of {name}: {} narrations refused as malformed or unsafe",
                        n.invalid
                    )));
                }
            }
            Err(e) => lines.push(Err(format!(
                "warning: cannot read the bundle of {name}, skipped: {e}"
            ))),
        }
    }
    lines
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
    // After the system's own bundle, so that one wins for a key both hold.
    let members =
        import_member_bundles(&prepared.repo, &prepared.graph, &prepared.roots).map_err(|e| {
            format!(
                "warning: cannot open the system's cache, so no repository's bundle is read: {e}"
            )
        });
    for line in members.map_or_else(|e| vec![Err(e)], |m| member_bundle_lines(&m)) {
        match line {
            Ok(l) => say(&l),
            Err(l) => eprintln!("{l}"),
        }
    }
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
        // Without it the app still works, only without automatic refresh. In
        // a system it watches every member and refreshes the one that changed.
        let _watch = match cairn_server::watch::spawn_with(state.clone(), engine, watch_config) {
            Ok(w) => Some(w),
            Err(e) => {
                eprintln!("warning: live refresh is off: {e}");
                None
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
    use std::path::PathBuf;
    use std::sync::Arc;

    use cairn_agent::ScriptedProvider;
    use cairn_core::NodeId;
    use cairn_graph::load::{SystemMember, load_graph, load_system_graph};
    use cairn_narrate::narration::{Context, Lookup, Narrator, ReaderLevel, RepoFiles, SlotInput};
    use cairn_server::Snapshot;
    use serde_json::json;

    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let dest = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &dest);
            } else {
                std::fs::copy(e.path(), dest).unwrap();
            }
        }
    }

    /// A copy of `system-notes`: `(core, cli, home)`, the system's own
    /// directory next to the two repositories.
    fn checkout() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        copy_dir(&fixtures().join("repos/system-notes"), dir.path());
        let home = dir.path().join("system");
        std::fs::create_dir_all(&home).unwrap();
        let (core, cli) = (dir.path().join("notes-core"), dir.path().join("notes-cli"));
        (dir, core, cli, home)
    }

    fn system_graph() -> Graph {
        let graphs = fixtures().join("graphs/system-notes/0.9.128");
        let member = |name: &str| SystemMember {
            name: name.into(),
            out_dir: graphs.join(name),
        };
        load_system_graph(
            &graphs.join("merged-graph.json"),
            &[member("core"), member("cli")],
        )
        .unwrap()
    }

    fn system_roots(core: &Path, cli: &Path) -> SourceRoots {
        SourceRoots::system([("core", core), ("cli", cli)])
    }

    /// The node slot's input, built as the server builds it.
    fn node_input(snap: &Snapshot, id: &str) -> SlotInput {
        let nodes = |id: &NodeId| snap.node(id).cloned();
        let source = RepoFiles::new(snap.roots().clone());
        let cx = Context {
            graph: snap.graph(),
            nodes: &nodes,
            areas: &snap.areas().areas,
            source: &source,
        };
        SlotInput::node(&cx, &NodeId::new(id)).unwrap()
    }

    fn bundle_file(root: &Path, text: &str) {
        let dir = super::super::bake::bundle_dir(root);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(bundle::NARRATIONS_FILE), text).unwrap();
    }

    #[tokio::test]
    async fn a_lesson_baked_in_a_member_is_shown_in_the_system_and_stale_once_changed() {
        let (_dir, core, cli, home) = checkout();
        let level = ReaderLevel::Intermediate;
        // `notes-core` served alone narrates `check_title` once and bakes.
        let alone = Snapshot::build(
            &core,
            load_graph(&fixtures().join("graphs/system-notes/0.9.128/core")).unwrap(),
        )
        .unwrap();
        let input = node_input(&alone, "src_validate_check_title");
        let answer = json!({"sentences": [{"text": "check_title trims the title first.",
            "citations": [{"file": "src/validate.rs", "line": 3}]}]});
        let store = Arc::new(Store::open(&core).unwrap());
        let narrator = Narrator::new(
            Some(Arc::new(ScriptedProvider::new([Ok(answer)]))),
            store.clone(),
        );
        let lesson = narrator.narrate(&input, level).await;
        let lesson = lesson.narration().expect("narrated").clone();
        let baked =
            bundle::export(&store, &super::super::bake::bundle_dir(&core), &[&core]).unwrap();
        assert_eq!(baked.narrations, 1);

        // The system: its cache is filled from the member's bundle; `cli` has none.
        let roots = system_roots(&core, &cli);
        let got = import_member_bundles(&home, &system_graph(), &roots).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "core");
        let imported = got[0].1.as_ref().unwrap();
        assert_eq!((imported.added, imported.unmapped), (1, 0));
        assert_eq!(
            member_bundle_lines(&got),
            [Ok(
                "bundle of core: 1 narrations added to the cache".to_owned()
            )]
        );

        // Shown, with no agent, for the same code; the citation opens in `core`.
        let idle = Arc::new(ScriptedProvider::new([]));
        let in_system = Narrator::new(Some(idle.clone()), Arc::new(Store::open(&home).unwrap()));
        let snap = Snapshot::build_system(&home, "notes", roots.clone(), system_graph()).unwrap();
        let input = node_input(&snap, "core::src_validate_check_title");
        let Lookup::Fresh(shown) = in_system.lookup(&input, level) else {
            panic!("not fresh: {:?}", in_system.lookup(&input, level));
        };
        assert_eq!(shown.sentences[0].text, lesson.sentences[0].text);
        let cited = &shown.sentences[0].citations[0];
        assert_eq!(
            (cited.file.as_str(), cited.line),
            ("core/src/validate.rs", 3)
        );
        assert!(input.sources[0].covers(cited.line) && input.sources[0].file == cited.file);

        // Changed code in `core`: the lesson is still there, marked stale.
        let file = core.join("src/validate.rs");
        let code = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, code.replace("title.trim()", "title.trim_end()")).unwrap();
        let snap = Snapshot::build_system(&home, "notes", roots, system_graph()).unwrap();
        let changed = in_system.lookup(&node_input(&snap, "core::src_validate_check_title"), level);
        assert!(changed.is_stale(), "{changed:?}");
        assert!(idle.requests().is_empty());
    }

    #[test]
    fn a_bad_member_bundle_is_a_warning_and_the_others_are_read() {
        let (_dir, core, cli, home) = checkout();
        // Newer than this build reads.
        bundle_file(&core, r#"{"format": 99, "narrations": []}"#);
        // Slots that are not nodes of `cli` are counted and left out.
        let entry = |kind: &str, id: &str| {
            json!({"slot_kind": kind, "slot_id": id, "content_hash": "h",
                "prompt_version": "p", "provider": "scripted", "model": "m",
                "level": "intermediate", "language": "en", "latest": true,
                "text": r#"{"sentences":[{"text":"x","citations":[{"file":"src/main.rs","line":1}]}]}"#})
        };
        let mut escaping = entry("node", "src_main_run_app");
        escaping["text"] = json!(
            r#"{"sentences":[{"text":"x","citations":[{"file":"../notes-core/src/lib.rs","line":1}]}]}"#
        );
        let cli_bundle = json!({"format": 1, "narrations": [
            entry("node", "src_main_main"),
            entry("node", "src_validate_check_title_from_core"),
            entry("area", "area:mod:src"),
            escaping,
        ]});
        bundle_file(&cli, &cli_bundle.to_string());
        let got =
            import_member_bundles(&home, &system_graph(), &system_roots(&core, &cli)).unwrap();
        let by_name: HashMap<_, _> = got.iter().map(|(n, r)| (n.as_str(), r)).collect();
        assert!(matches!(
            by_name["core"],
            Err(BundleError::UnsupportedFormat { found: 99, .. })
        ));
        let cli_got = by_name["cli"].as_ref().unwrap();
        assert_eq!(
            (cli_got.added, cli_got.unmapped, cli_got.invalid),
            (1, 2, 1)
        );
        let lines = member_bundle_lines(&got);
        assert!(
            lines.iter().any(|l| l
                .as_ref()
                .is_err_and(|w| w.starts_with("warning: cannot read the bundle of core"))),
            "{lines:?}"
        );
        assert!(
            lines.contains(&Err(
                "warning: bundle of cli: 1 narrations refused as malformed or unsafe".to_owned()
            )),
            "{lines:?}"
        );
        assert!(lines.contains(&Ok("bundle of cli: 2 narrations kept to cli alone (areas, paths and steps, or symbols not in this system)".to_owned())), "{lines:?}");
        // The next serve adds nothing and does not repeat what stays with cli.
        let again =
            import_member_bundles(&home, &system_graph(), &system_roots(&core, &cli)).unwrap();
        assert!(
            member_bundle_lines(&again).iter().all(|l| l.is_err()),
            "{again:?}"
        );
        // Stored under the system's id of `cli`'s node.
        let store = Store::open(&home).unwrap();
        let key = cairn_store::NarrationKey {
            slot: cairn_core::NarrationSlot {
                kind: cairn_core::SlotKind::Node,
                id: "cli::src_main_main".into(),
            },
            content_hash: "h".into(),
            prompt_version: "p".into(),
            provider: "scripted".into(),
            model: "m".into(),
            level: "intermediate".into(),
            language: "en".into(),
        };
        let text = store.get_narration(&key).unwrap().unwrap();
        assert!(text.contains(r#""file":"cli/src/main.rs""#), "{text}");
    }

    #[test]
    fn one_repository_reads_no_member_bundle() {
        let (_dir, core, _, _) = checkout();
        bundle_file(&core, r#"{"format": 1, "narrations": []}"#);
        let graph = load_graph(&fixtures().join("graphs/system-notes/0.9.128/core")).unwrap();
        let got = import_member_bundles(&core, &graph, &SourceRoots::single(&core)).unwrap();
        assert!(got.is_empty());
        assert!(local_ids(&graph).is_empty());
    }

    #[test]
    fn local_ids_map_each_member_to_its_own_nodes() {
        let graph = system_graph();
        let ids = local_ids(&graph);
        assert_eq!(
            ids["core"]["src_validate_check_title"],
            Some("core::src_validate_check_title")
        );
        // `src/validate.rs` is in both members, with distinct nodes.
        assert_eq!(ids["cli"]["src_validate"], Some("cli::src_validate"));
        assert_eq!(ids["core"]["src_validate"], Some("core::src_validate"));
        // External names belong to no member.
        assert!(
            ids.values()
                .all(|m| m.values().flatten().all(|id| id.contains("::")))
        );
    }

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
