//! `cairn bake`: export the narrations, area names and domain view this
//! checkout holds into `.cairn/bundle/`, so a teammate with no agent reads
//! them. Commit the bundle; `cairn serve` fills the cache from it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use cairn_agent::{Choice, Provider, Task};
use cairn_graph::engine::Engine;
use cairn_narrate::domain::{
    self, BuildOptions, Built, DomainError, DomainInput, Ensured, Kept, Part, Parts,
};
use cairn_narrate::narration::{
    Content, Context as NarrateContext, FallbackReason, Lookup, Narrator, NarratorOptions,
    ReaderLevel, RepoFiles, SlotInput,
};
use cairn_server::Snapshot;
use cairn_store::{Store, bundle};

use super::build::load;

/// The bundle directory of the repository at `repo`.
pub fn bundle_dir(repo: &Path) -> PathBuf {
    repo.join(".cairn").join("bundle")
}

/// What a bake wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baked {
    /// Where the bundle is.
    pub dir: PathBuf,
    /// Narrations written.
    pub narrations: usize,
    /// Narrations left out because they held an absolute path or an email.
    pub skipped: usize,
    /// Area names written.
    pub areas: usize,
    /// Whether a domain view was written.
    pub domains: bool,
    /// Why there is no domain view, when there is none.
    pub domain_note: Option<String>,
}

/// What `--narrate-plans` did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Narrated {
    /// Lessons it meant to ask for.
    pub planned: usize,
    /// Lessons the agent wrote.
    pub written: usize,
    /// Calls that gave no lesson (a failure, or no sentence citing the code).
    pub failed: usize,
    /// Whether it stopped at a usage limit of the agent.
    pub limit: bool,
}

/// Whether the agent said it hit a usage or rate limit. `narrate` keeps only
/// the `Display` text of the provider's error, which for
/// `AgentError::LimitReached` contains this phrase (a unit test keeps the two
/// in step).
fn is_limit(message: &str) -> bool {
    message.contains("reached a usage limit")
}

/// The lessons the plans of `snapshot` lack: one input for each distinct slot
/// of a plan step that has focus nodes, in plan order, that none of
/// `narrators` finds a current narration for. A note-only step has no focus
/// and is never listed; a slot with no source to cite cannot be narrated and
/// is left out too.
fn missing_lessons(repo: &Path, snapshot: &Snapshot, narrators: &[&Narrator]) -> Vec<SlotInput> {
    let (_, plans) = super::plan::compose(repo, snapshot);
    let nodes = |id: &cairn_core::NodeId| snapshot.node(id).cloned();
    let source = RepoFiles::new(snapshot.roots().clone());
    let cx = NarrateContext {
        graph: snapshot.graph(),
        nodes: &nodes,
        areas: &snapshot.areas().areas,
        source: &source,
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for step in plans.iter().flat_map(|p| &p.path.steps) {
        if step.focus.is_empty() || !seen.insert(step.slot.clone()) {
            continue;
        }
        let input = SlotInput::step(&cx, step);
        if input.sources.is_empty()
            || narrators
                .iter()
                .any(|n| matches!(n.lookup(&input, ReaderLevel::default()), Lookup::Fresh(_)))
        {
            continue;
        }
        out.push(input);
    }
    out
}

/// Asks `provider` for each lesson the plans lack, one call at a time, with
/// the model and effort of `choice`, and stops at the first usage limit. What
/// was written is in the cache, so the bake that follows exports it.
pub async fn narrate_plans(
    repo: &Path,
    snapshot: &Snapshot,
    provider: Arc<dyn Provider>,
    choice: Choice,
) -> Result<Narrated> {
    let repo = &repo
        .canonicalize()
        .map_or_else(|_| repo.to_owned(), cairn_agent::runner::without_verbatim);
    let cache = Arc::new(Store::open(repo).context("cannot open the cache")?);
    // A lesson this agent wrote under its own model, before one was named for
    // explanations (such as one an earlier Cairn baked), is what `serve`
    // shows, so it is not asked for again. Not for Ollama: with a model named,
    // `serve` does not show its lessons under the default model.
    let earlier = (provider.id() != cairn_agent::providers::ollama::ID).then(|| {
        Narrator::with_options(
            None,
            cache.clone(),
            NarratorOptions {
                cache_provider: Some(provider.id().to_owned()),
                ..NarratorOptions::default()
            },
        )
    });
    let narrator = Narrator::with_options(
        Some(provider),
        cache,
        NarratorOptions {
            repos: super::build::analysed_dirs(repo, snapshot.roots()),
            model: choice.model,
            effort: choice.effort,
            ..NarratorOptions::default()
        },
    );
    let narrators: Vec<&Narrator> = std::iter::once(&narrator).chain(&earlier).collect();
    let todo = missing_lessons(repo, snapshot, &narrators);
    let mut done = Narrated {
        planned: todo.len(),
        ..Narrated::default()
    };
    println!(
        "narrate plans: asking the agent for {} lesson{}",
        todo.len(),
        if todo.len() == 1 { "" } else { "s" }
    );
    for input in &todo {
        match narrator.narrate(input, ReaderLevel::default()).await {
            Content::Narration { .. } => done.written += 1,
            Content::Fallback {
                reason: FallbackReason::AgentFailed { message, .. },
                ..
            } if is_limit(&message) => {
                done.limit = true;
                break;
            }
            Content::Fallback { .. } => done.failed += 1,
        }
    }
    println!(
        "narrate plans: {} written, {} without a lesson{}",
        done.written,
        done.failed,
        if done.limit {
            "; stopped at the agent's usage limit"
        } else {
            ""
        }
    );
    Ok(done)
}

/// How long `bake`, after Ctrl-C or SIGTERM, waits for its work to be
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

/// Runs `bake`: the graph is made current, then the bundle written. The local
/// agent is asked to build a domain view that is not yet kept for this graph,
/// and with `narrate` for the missing lesson of each plan step; without one,
/// everything else is still baked.
pub fn run(engine: &Engine, path: &Path, narrate: bool) -> Result<()> {
    let prepared = load(engine, path)?.into_served()?;
    let snapshot = &prepared.snapshot;
    let tuning = prepared.config.agent.tuning();
    let runtime = tokio::runtime::Runtime::new().context("cannot start the async runtime")?;
    let (stop, mut stopped) = tokio::sync::oneshot::channel();
    let outcome = runtime.block_on(async {
        // Each agent call runs in its own process group, out of reach of the
        // terminal's Ctrl-C: end the call in flight before exiting, or it runs
        // on (the domain view for many minutes) after Cairn is gone. SIGTERM
        // (a cancelled CI job, `timeout`, `kill`) is handled the same way.
        // The work below is then dropped, as `serve` drops its tasks, so the
        // call's scratch directory is removed too; `std::process::exit` alone
        // runs no destructor. If the work does not stop in time (it is in a
        // step that does not yield), Cairn exits anyway.
        tokio::spawn(async move {
            let code = interrupted().await;
            cairn_agent::runner::kill_running();
            if stop.send(code).is_ok() {
                tokio::time::sleep(STOP_GRACE).await;
            }
            std::process::exit(code);
        });
        let work = async {
            let provider: Option<Arc<dyn Provider>> =
                cairn_agent::first_ready(cairn_agent::providers::all())
                    .await
                    .map(Arc::from);
            let mut agent = provider.as_deref();
            if narrate {
                match &provider {
                    Some(p) => match narrate_plans(
                        &prepared.repo,
                        snapshot,
                        Arc::clone(p),
                        tuning.choice(p.id(), Task::Explain),
                    )
                    .await
                    {
                        // At its limit the agent is not asked for a domain view either.
                        Ok(n) if n.limit => agent = None,
                        Ok(_) => {}
                        Err(e) => {
                            eprintln!("warning: narrate plans: {e:#}; baking what the cache holds")
                        }
                    },
                    None => {
                        println!("narrate plans: no agent is ready; baking what the cache holds")
                    }
                }
            }
            let choice = agent.map(|a| tuning.choice(a.id(), Task::Other));
            bake(
                &prepared.repo,
                snapshot,
                agent,
                choice.unwrap_or_default(),
                prepared.config.domain_timeout(),
            )
            .await
        };
        let baked = tokio::select! {
            biased;
            Ok(code) = &mut stopped => return Err(code),
            baked = work => baked,
        };
        // The signal may have come while `work` finished without yielding
        // again: exit as it asks. A signal after this exits at once.
        stopped.close();
        stopped.try_recv().map_or(Ok(baked), Err)
    });
    let baked = match outcome {
        Ok(baked) => baked?,
        Err(code) => {
            // `work` was dropped above (or had just finished): a call in
            // flight killed its process group and removed its scratch
            // directory. Drop what is left.
            runtime.shutdown_timeout(STOP_GRACE);
            std::process::exit(code);
        }
    };
    println!(
        "baked {} narrations ({} left out: absolute path or email), {} areas",
        baked.narrations, baked.skipped, baked.areas
    );
    match (&baked.domain_note, baked.domains) {
        (_, true) => println!("domain view: baked"),
        (Some(n), false) => println!("domain view: not baked ({n})"),
        (None, false) => {}
    }
    println!("bundle: {}", baked.dir.display());
    let (_, plans) = super::plan::compose(&prepared.repo, snapshot);
    println!("{}", super::plan::bake_line(&plans));
    Ok(())
}

/// Writes the bundle of `repo` from its store, `snapshot` and the kept domain
/// view (built with `provider`, asked for the model and effort of `choice`,
/// when none is kept for this graph). For a system `repo` is the system's
/// directory, and the bundle is the system's.
pub async fn bake(
    repo: &Path,
    snapshot: &Snapshot,
    provider: Option<&dyn Provider>,
    choice: Choice,
    domain_timeout: Duration,
) -> Result<Baked> {
    let repo = &repo
        .canonicalize()
        .map_or_else(|_| repo.to_owned(), cairn_agent::runner::without_verbatim);
    let dir = bundle_dir(repo);
    let store = Store::open(repo).context("cannot open the cache")?;
    // Merge what the bundle already holds first, so baking from a checkout with
    // a partial cache adds to the team's lessons instead of replacing them.
    // A bundle that cannot be read (a merge conflict, a newer format) is replaced.
    if let Err(e) = bundle::import(&store, &dir) {
        eprintln!("warning: the existing bundle cannot be read and is replaced: {e}");
    }
    // `export` refuses every analysed directory (a system's members too)
    // before it keeps the newest few narrations per slot.
    let analysed = super::build::analysed_dirs(repo, snapshot.roots());
    let roots: Vec<&Path> = analysed.iter().map(PathBuf::as_path).collect();
    let exported = bundle::export(&store, &dir, &roots).context("cannot export narrations")?;
    let names: Vec<(String, String)> = snapshot
        .areas()
        .areas
        .iter()
        .map(|a| (a.id.to_string(), a.name.clone()))
        .collect();
    let areas = bundle::write_areas(&dir, &names).context("cannot write area names")?;

    // A system is named by its label; one repository by its directory.
    let name = if snapshot.roots().is_system() {
        snapshot.summary().name.clone()
    } else {
        repo.file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    };
    let readme = ["README.md", "README"]
        .iter()
        .find_map(|f| std::fs::read_to_string(repo.join(f)).ok());
    let enriched = |id: &cairn_core::NodeId| snapshot.node(id).cloned();
    let input = DomainInput::build(snapshot.graph(), &enriched, &name, readme.as_deref());
    // A repository too large for one prompt is asked about area by area.
    let parts = Parts::new(snapshot.graph(), &enriched, area_parts(snapshot));
    let options = BuildOptions {
        repos: analysed.clone(),
        model: choice.model,
        effort: choice.effort,
        timeout: domain_timeout,
    };
    // The agent may take many minutes and prints nothing meanwhile: say so,
    // when one will be asked (no view for this graph and prompt is kept).
    if let Some(p) = provider
        && Kept::load(repo, &input.graph_hash).is_none_or(|k| {
            k.graph_hash != input.graph_hash || k.prompt_version != domain::PROMPT_VERSION
        })
    {
        let calls = match parts.inputs(&input).len() {
            0 => "once".to_owned(),
            n => format!("about {n} areas one by one, then once for the flows across them"),
        };
        println!(
            "domain view: asking {} {calls}; each call can take up to {} s ([agent] domain_timeout_secs)",
            p.id(),
            domain_timeout.as_secs()
        );
    }
    let ensured = domain::ensure(repo, &input, provider, &options, Some(&parts)).await;
    let (domains, domain_note) = match ensured {
        Ok(ensured) => {
            if let Ensured::Built(b) = &ensured {
                println!("{}", built_line(b));
            }
            let kept = ensured.kept();
            let json = serde_json::to_string(kept).unwrap_or_default();
            // This directory and, in a system, every member's.
            if analysed
                .iter()
                .any(|d| bundle::looks_private(&json, d.to_str()))
            {
                (
                    false,
                    Some("it holds an absolute path or an email address".to_owned()),
                )
            } else {
                kept.export_to(&dir)?;
                (true, None)
            }
        }
        Err(DomainError::NoAgent) => (
            false,
            Some("no agent is installed and none was built before".to_owned()),
        ),
        Err(e) => (false, Some(e.to_string())),
    };
    // A view from an earlier bake for another graph describes code that is
    // gone: remove it. One for this graph stays, whatever went wrong, also one
    // an older prompt or a partial build wrote: `serve` shows it as ready.
    let old = dir.join("domains.json");
    if !domains
        && old.exists()
        && Kept::read(&old).is_none_or(|k| k.graph_hash != input.graph_hash)
        && let Err(e) = std::fs::remove_file(&old)
    {
        eprintln!("warning: cannot remove the outdated {}: {e}", old.display());
    }
    Ok(Baked {
        dir,
        narrations: exported.narrations,
        skipped: exported.skipped,
        areas,
        domains,
        domain_note,
    })
}

/// Each area of `snapshot` as a part of a domain build in parts.
fn area_parts(snapshot: &Snapshot) -> Vec<Part> {
    let areas = snapshot.areas();
    let mut by_area: std::collections::HashMap<&cairn_core::AreaId, HashSet<cairn_core::NodeId>> =
        std::collections::HashMap::new();
    for node in snapshot.graph().nodes() {
        if let Some(area) = areas.area_of(&node.id) {
            by_area.entry(&area.id).or_default().insert(node.id.clone());
        }
    }
    areas
        .areas
        .iter()
        .filter_map(|a| {
            by_area.remove(&a.id).map(|nodes| Part {
                name: a.name.clone(),
                nodes,
            })
        })
        .collect()
}

/// What a domain build kept and dropped, on one line, and the parts that
/// gave nothing on lines of their own.
fn built_line(b: &Built) -> String {
    let steps: usize = b.kept.flows.iter().map(|f| f.steps.len()).sum();
    let mut line = format!(
        "domain view: {} domains, {} flows, {} steps kept",
        b.kept.domains.len(),
        b.kept.flows.len(),
        steps
    );
    if b.parts > 0 {
        line.push_str(&format!(" from {} areas", b.parts));
    }
    if !b.dropped.is_empty() || !b.unknown.is_empty() {
        line.push_str(&format!(
            "; {} claims dropped, {} cited ids not in the graph",
            b.dropped.len(),
            b.unknown.len()
        ));
    }
    for f in &b.failed {
        line.push_str(&format!("\ndomain view: no answer for {f}"));
    }
    line
}

/// Fills the cache of `repo` from its bundle, if it has one. Called by `serve`.
/// A bundle that cannot be read is a warning, never a reason not to serve.
pub fn import_bundle(repo: &Path) {
    let dir = bundle_dir(repo);
    if !dir.join(bundle::NARRATIONS_FILE).exists() {
        return;
    }
    match Store::open(repo)
        .map_err(bundle::BundleError::from)
        .and_then(|s| bundle::import(&s, &dir))
    {
        Ok(n) if n.added > 0 => println!("bundle: {} narrations added to the cache", n.added),
        Ok(_) => {}
        Err(e) => eprintln!("warning: cannot read the bundle: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cairn_agent::ScriptedProvider;
    use cairn_core::{NarrationSlot, SlotKind};
    use cairn_graph::load::load_graph;
    use cairn_narrate::domain::{KEPT_FORMAT, Kept, PROMPT_VERSION, graph_hash};
    use cairn_narrate::narration::{
        Fallback, Lookup, Narrator, ReaderLevel, SlotInput, SourceSlice,
    };
    use serde_json::json;

    use super::*;

    const CODE: &str = "pub fn run() {\n    step();\n}";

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

    /// A checkout of the rust-notes fixture and its snapshot.
    fn checkout() -> (tempfile::TempDir, Snapshot) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let dir = tempfile::tempdir().unwrap();
        copy_dir(&root.join("repos/rust-notes"), dir.path());
        let graph = load_graph(&root.join("graphs/rust-notes/0.9.128")).unwrap();
        let snap = Snapshot::build(dir.path(), graph).unwrap();
        (dir, snap)
    }

    fn input(code: &str) -> SlotInput {
        SlotInput {
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: "src_a_run".into(),
            },
            facts: vec!["name: run()".into()],
            sources: vec![SourceSlice::new("src/a.rs", 3, code).unwrap()],
            about: vec!["run()".into()],
            fallback: Fallback {
                signature: None,
                doc: None,
            },
        }
    }

    fn provider(replies: Vec<cairn_agent::Reply>) -> Arc<ScriptedProvider> {
        Arc::new(ScriptedProvider::new(replies))
    }

    #[tokio::test]
    async fn bake_then_a_second_checkout_with_no_agent_and_no_database() {
        let (a, snap) = checkout();
        // Checkout A narrates once, through a scripted agent.
        let store = Arc::new(Store::open(a.path()).unwrap());
        let answer = json!({"sentences": [
            {"text": "run is the entry point.", "citations": [{"file": "src/a.rs", "line": 3}]}
        ]});
        let p = provider(vec![Ok(answer)]);
        let narrator = Narrator::new(Some(p.clone()), store.clone());
        let level = ReaderLevel::Intermediate;
        let first = narrator.narrate(&input(CODE), level).await;
        assert!(first.narration().is_some());
        // And keeps a domain view for this graph.
        let hash = graph_hash(snap.graph());
        Kept {
            format: KEPT_FORMAT,
            graph_hash: hash,
            prompt_version: PROMPT_VERSION.into(),
            provider: "scripted".into(),
            domains: vec![],
            flows: vec![],
        }
        .save(a.path())
        .unwrap();

        let baked = bake(
            a.path(),
            &snap,
            None,
            Choice::default(),
            crate::config::DEFAULT_DOMAIN_TIMEOUT,
        )
        .await
        .unwrap();
        assert_eq!(baked.narrations, 1);
        assert!(baked.areas > 0 && baked.domains, "{baked:?}");

        // No absolute path or account detail in any bundle file.
        let mut seen = 0;
        for f in std::fs::read_dir(&baked.dir).unwrap().flatten() {
            let text = std::fs::read_to_string(f.path()).unwrap();
            for bad in [
                a.path().to_str().unwrap(),
                "/home/",
                "/Users/",
                "/tmp/",
                "@",
            ] {
                assert!(!text.contains(bad), "{} holds {bad}", f.path().display());
            }
            seen += 1;
        }
        assert_eq!(seen, 3);

        // Checkout B: the same sources and the committed bundle, no database, no agent.
        let (b, snap_b) = checkout();
        copy_dir(&baked.dir, &bundle_dir(b.path()));
        assert!(!b.path().join(".cairn/cairn.db").exists());
        import_bundle(b.path());
        let store_b = Arc::new(Store::open(b.path()).unwrap());
        // Lookup is keyed by a provider id; it asks nothing of the provider.
        let idle = provider(vec![]);
        let narrator_b = Narrator::new(Some(idle.clone()), store_b);
        assert_eq!(
            narrator_b.lookup(&input(CODE), level),
            Lookup::Fresh(first.narration().unwrap().clone())
        );
        // Changed code: the lesson is there, marked stale.
        let changed = narrator_b.lookup(&input("pub fn run() {\n    other();\n}"), level);
        assert!(changed.is_stale());
        assert!(idle.requests().is_empty());
        // The domain view comes from the bundle, for the same graph.
        let h = graph_hash(snap_b.graph());
        assert!(Kept::load(b.path(), &h).is_some());
    }

    #[tokio::test]
    async fn bake_without_an_agent_or_a_kept_view_still_writes_the_rest() {
        let (a, snap) = checkout();
        let baked = bake(
            a.path(),
            &snap,
            None,
            Choice::default(),
            crate::config::DEFAULT_DOMAIN_TIMEOUT,
        )
        .await
        .unwrap();
        assert!(!baked.domains && baked.domain_note.is_some());
        assert!(baked.dir.join(bundle::NARRATIONS_FILE).exists());
        assert!(!baked.dir.join("domains.json").exists());
    }

    #[tokio::test]
    async fn baking_from_an_empty_cache_keeps_the_bundle_and_a_leaky_domain_view_is_left_out() {
        let (a, snap) = checkout();
        let store = Arc::new(Store::open(a.path()).unwrap());
        let answer = json!({"sentences": [
            {"text": "run is the entry point.", "citations": [{"file": "src/a.rs", "line": 3}]}
        ]});
        let p = provider(vec![Ok(answer)]);
        Narrator::new(Some(p), store)
            .narrate(&input(CODE), ReaderLevel::Intermediate)
            .await;
        bake(
            a.path(),
            &snap,
            None,
            Choice::default(),
            crate::config::DEFAULT_DOMAIN_TIMEOUT,
        )
        .await
        .unwrap();

        // Another checkout starts with the committed bundle and an empty cache.
        let (b, snap_b) = checkout();
        copy_dir(&bundle_dir(a.path()), &bundle_dir(b.path()));
        Kept {
            format: KEPT_FORMAT,
            graph_hash: graph_hash(snap_b.graph()),
            prompt_version: PROMPT_VERSION.into(),
            provider: "scripted".into(),
            domains: vec![],
            flows: vec![cairn_core::DomainFlow {
                id: "f".into(),
                name: "mail ana@example.com".into(),
                steps: vec![],
            }],
        }
        .save(b.path())
        .unwrap();
        let baked = bake(
            b.path(),
            &snap_b,
            None,
            Choice::default(),
            crate::config::DEFAULT_DOMAIN_TIMEOUT,
        )
        .await
        .unwrap();
        assert_eq!(baked.narrations, 1);
        assert!(!baked.domains, "{baked:?}");
        assert!(!baked.dir.join("domains.json").exists());
    }

    #[tokio::test]
    async fn a_view_for_this_graph_from_an_older_prompt_stays_in_the_bundle() {
        let (a, snap) = checkout();
        let old = Kept {
            format: KEPT_FORMAT,
            graph_hash: graph_hash(snap.graph()),
            prompt_version: "domains-1".into(),
            provider: "scripted".into(),
            domains: vec![],
            flows: vec![],
        };
        old.export_to(&bundle_dir(a.path())).unwrap();
        let file = bundle_dir(a.path()).join("domains.json");
        // No agent to build it again: the view `serve` shows is kept.
        let baked = bake(
            a.path(),
            &snap,
            None,
            Choice::default(),
            crate::config::DEFAULT_DOMAIN_TIMEOUT,
        )
        .await
        .unwrap();
        assert!(!baked.domains);
        assert_eq!(Kept::read(&file), Some(old.clone()));

        // One for another graph is removed.
        Kept {
            graph_hash: "other".into(),
            ..old
        }
        .export_to(&bundle_dir(a.path()))
        .unwrap();
        bake(
            a.path(),
            &snap,
            None,
            Choice::default(),
            crate::config::DEFAULT_DOMAIN_TIMEOUT,
        )
        .await
        .unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn a_limit_error_of_the_agent_is_recognised_by_its_words() {
        let e = cairn_agent::AgentError::LimitReached {
            provider: "claude-code",
            message: "resets at 5pm".into(),
        };
        assert!(is_limit(&e.to_string()));
        let e = cairn_agent::AgentError::Failed {
            provider: "claude-code",
            message: "boom".into(),
        };
        assert!(!is_limit(&e.to_string()));
    }

    #[test]
    fn import_of_a_broken_bundle_does_not_panic() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(bundle_dir(dir.path())).unwrap();
        std::fs::write(bundle_dir(dir.path()).join(bundle::NARRATIONS_FILE), "{").unwrap();
        import_bundle(dir.path());
    }
}
