//! `cairn bake`: export the narrations, area names and domain view this
//! checkout holds into `.cairn/bundle/`, so a teammate with no agent reads
//! them. Commit the bundle; `cairn serve` fills the cache from it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use cairn_agent::Provider;
use cairn_graph::engine::Engine;
use cairn_narrate::domain::{self, BuildOptions, DomainError, DomainInput, Kept};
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

/// Runs `bake`: the graph is made current, then the bundle written. The local
/// agent is asked only to build a domain view that is not yet kept for this
/// graph; without one, everything else is still baked.
pub fn run(engine: &Engine, path: &Path) -> Result<()> {
    let prepared = load(engine, path)?;
    let snapshot =
        Snapshot::build(&prepared.repo, prepared.graph).context("cannot build the snapshot")?;
    let runtime = tokio::runtime::Runtime::new().context("cannot start the async runtime")?;
    let baked = runtime.block_on(async {
        let provider = cairn_agent::first_ready(cairn_agent::providers::all()).await;
        bake(&prepared.repo, &snapshot, provider.as_deref()).await
    })?;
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
    let (_, plans) = super::plan::compose(&prepared.repo, &snapshot);
    println!("{}", super::plan::bake_line(&plans));
    Ok(())
}

/// Writes the bundle of `repo` from its store, `snapshot` and the kept domain
/// view (built with `provider` when none is kept for this graph).
pub async fn bake(
    repo: &Path,
    snapshot: &Snapshot,
    provider: Option<&dyn Provider>,
) -> Result<Baked> {
    let repo = &repo.canonicalize().unwrap_or_else(|_| repo.to_owned());
    let dir = bundle_dir(repo);
    let store = Store::open(repo).context("cannot open the cache")?;
    // Merge what the bundle already holds first, so baking from a checkout with
    // a partial cache adds to the team's lessons instead of replacing them.
    // A bundle that cannot be read (a merge conflict, a newer format) is replaced.
    if let Err(e) = bundle::import(&store, &dir) {
        eprintln!("warning: the existing bundle cannot be read and is replaced: {e}");
    }
    let exported = bundle::export(&store, &dir, Some(repo)).context("cannot export narrations")?;
    let names: Vec<(String, String)> = snapshot
        .areas()
        .areas
        .iter()
        .map(|a| (a.id.to_string(), a.name.clone()))
        .collect();
    let areas = bundle::write_areas(&dir, &names).context("cannot write area names")?;

    let name = repo
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let readme = ["README.md", "README"]
        .iter()
        .find_map(|f| std::fs::read_to_string(repo.join(f)).ok());
    let input = DomainInput::build(
        snapshot.graph(),
        &|id: &cairn_core::NodeId| snapshot.node(id).cloned(),
        &name,
        readme.as_deref(),
    );
    let (domains, domain_note) =
        match domain::ensure(repo, &input, provider, &BuildOptions::default()).await {
            Ok(ensured) => {
                let kept = ensured.kept();
                let json = serde_json::to_string(kept).unwrap_or_default();
                if bundle::looks_private(&json, repo.to_str()) {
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
    // A view from an earlier bake for another graph or prompt describes code
    // that is gone: remove it. One for this graph stays, whatever went wrong.
    let old = dir.join("domains.json");
    if !domains
        && old.exists()
        && Kept::read(&old).is_none_or(|k| {
            k.graph_hash != input.graph_hash || k.prompt_version != domain::PROMPT_VERSION
        })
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

        let baked = bake(a.path(), &snap, None).await.unwrap();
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
        let baked = bake(a.path(), &snap, None).await.unwrap();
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
        bake(a.path(), &snap, None).await.unwrap();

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
        let baked = bake(b.path(), &snap_b, None).await.unwrap();
        assert_eq!(baked.narrations, 1);
        assert!(!baked.domains, "{baked:?}");
        assert!(!baked.dir.join("domains.json").exists());
    }

    #[test]
    fn import_of_a_broken_bundle_does_not_panic() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(bundle_dir(dir.path())).unwrap();
        std::fs::write(bundle_dir(dir.path()).join(bundle::NARRATIONS_FILE), "{").unwrap();
        import_bundle(dir.path());
    }
}
