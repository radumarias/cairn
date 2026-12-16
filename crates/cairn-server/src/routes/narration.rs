//! `getNarration` and `generateNarration`.
//!
//! A read never starts an agent: it looks in the cache only. With no agent the
//! cache is keyed by the providers and models that could have written into it:
//! the one chosen in settings, the ones found in the share bundle
//! (`.cairn/bundle`), and every provider Cairn knows, so a teammate with no
//! agent sees the lessons that were baked. A write asks the ready agent and
//! caches what it says; with none, or with no sentence that cites the code, the
//! answer is `narration: null` and the client shows the node's own signature
//! and doc comment (R4).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use cairn_agent::{Choice, Provider, Task, Tuning, providers};
use cairn_core::{AreaId, Error, Narration, NarrationSlot, NodeId, PathId, SlotKind, StepId};
use cairn_narrate::narration::{
    Context, DEFAULT_MODEL, Lookup, Narrator, NarratorOptions, ReaderLevel, RepoFiles, SlotInput,
};
use cairn_store::Store;
use cairn_store::bundle::{FORMAT, NARRATIONS_FILE, Narrations};
use serde::{Deserialize, Serialize};

use super::agents::{agent_ready, agent_ready_cached, chosen, provider};
use super::paths::{Body, Q, built};
use super::progress::store;
use crate::error::ApiResult;
use crate::state::AppState;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route(
        "/api/narration",
        get(get_narration).post(generate_narration),
    )
}

#[derive(Deserialize)]
struct NarrationQuery {
    kind: SlotKind,
    id: String,
    level: Option<ReaderLevel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NarrationRequest {
    kind: SlotKind,
    id: String,
    level: Option<ReaderLevel>,
}

#[derive(Serialize)]
struct NarrationView {
    slot: NarrationSlot,
    narration: Option<Narration>,
    stale: bool,
    agent_ready: bool,
}

fn internal(e: impl ToString) -> Error {
    Error::Internal(e.to_string())
}

/// What the slot is shown from, or `NotFound` for a slot that names nothing.
async fn slot_input(state: &AppState, slot: &NarrationSlot) -> Result<SlotInput, Error> {
    // Paths and steps come from the curriculum; nodes and areas need only the
    // snapshot.
    let needs_paths = matches!(slot.kind, SlotKind::Step | SlotKind::PathIntro);
    let (snap, paths) = if needs_paths {
        let (snap, b) = built(state).await?;
        (snap, Some(b))
    } else {
        (state.snapshot(), None)
    };
    let slot = slot.clone();
    tokio::task::spawn_blocking(move || {
        let nodes = |id: &NodeId| snap.node(id).cloned();
        let source = RepoFiles::new(snap.roots().clone());
        let cx = Context {
            graph: snap.graph(),
            nodes: &nodes,
            areas: &snap.areas().areas,
            source: &source,
        };
        let missing = || Error::NotFound(format!("{:?} {}", slot.kind, slot.id));
        match slot.kind {
            SlotKind::Node => SlotInput::node(&cx, &NodeId::new(&slot.id)).ok_or_else(missing),
            SlotKind::Area => {
                let id = AreaId::new(&slot.id);
                let area = snap.areas().areas.iter().find(|a| a.id == id);
                area.map(|a| SlotInput::area(&cx, a)).ok_or_else(missing)
            }
            SlotKind::Step => {
                let id = StepId::new(&slot.id);
                let step = paths.as_ref().and_then(|b| b.step(&id));
                step.map(|s| SlotInput::step(&cx, s)).ok_or_else(missing)
            }
            SlotKind::PathIntro => {
                let id = PathId::new(&slot.id);
                let path = paths
                    .as_ref()
                    .and_then(|b| b.paths.iter().find(|p| p.id == id));
                path.map(|p| SlotInput::path_intro(&cx, p))
                    .ok_or_else(missing)
            }
        }
    })
    .await
    .map_err(internal)?
}

/// Largest bundle file read, as the store's own reader allows.
const MAX_BUNDLE_BYTES: u64 = 64 * 1024 * 1024;

/// Most keys looked up for one request.
const MAX_KEYS: usize = 16;

type Key = (String, String, String);

/// `(provider, model, language)` of the narrations in the share bundle, read
/// again only when the file changes. A bundle comes with the repository, so it
/// is read with care: a regular file (not a link) of bounded size, in the
/// format this build knows, and only the first few distinct keys count.
fn bundle_keys(root: &Path) -> Vec<Key> {
    type Seen = HashMap<PathBuf, (SystemTime, Vec<Key>)>;
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let file = root.join(".cairn").join("bundle").join(NARRATIONS_FILE);
    let Ok(meta) = std::fs::symlink_metadata(&file) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > MAX_BUNDLE_BYTES {
        return Vec::new();
    }
    let Ok(modified) = meta.modified() else {
        return Vec::new();
    };
    let known = |seen: &Mutex<Option<Seen>>| {
        let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.as_ref()
            .and_then(|m| m.get(&file))
            .filter(|(at, _)| *at == modified)
            .map(|(_, keys)| keys.clone())
    };
    if let Some(keys) = known(&SEEN) {
        return keys;
    }
    // Read before the lock is taken. A file that cannot be read is no bundle;
    // `serve` already said so when it imported it.
    let mut keys: Vec<Key> = Vec::new();
    if let Ok(bytes) = std::fs::read(&file)
        && let Ok(n) = serde_json::from_slice::<Narrations>(&bytes)
        && n.format == FORMAT
    {
        for e in n.narrations {
            let key = (e.provider, e.model, e.language);
            if keys.len() < MAX_KEYS && !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(file, (modified, keys.clone()));
    keys
}

/// What the cache holds for the slot under any key an agent or a bundle could
/// have written it with. A fresh narration beats a stale one. `tuning` names
/// the model each agent writes explanations with.
fn lookup(
    root: &Path,
    chosen: Option<String>,
    tuning: &Tuning,
    input: &SlotInput,
    level: ReaderLevel,
) -> Lookup {
    let Ok(cache) = store(root).map(Arc::new) else {
        return Lookup::Missing;
    };
    let explain_model = |p: &str| tuning.choice(p, Task::Explain).model;
    let key = |p: &str, model: Option<String>| {
        let model = model.unwrap_or_else(|| DEFAULT_MODEL.to_owned());
        (p.to_owned(), model, "en".to_owned())
    };
    let ids: Vec<&str> = providers::all().iter().map(|p| p.id()).collect();
    let ollama_model = explain_model(providers::ollama::ID);
    let named_ollama = ollama_model.is_some();
    let mut keys: Vec<Key> = Vec::new();
    // The chosen agent first, under the model it writes explanations with and
    // then under its own default, as an earlier Cairn wrote them; then the
    // model the config names for Ollama. Both come before the bundle's keys.
    if let Some(p) = &chosen {
        keys.push(key(p, explain_model(p)));
        keys.push(key(p, None));
    }
    keys.extend(ollama_model.map(|m| key(providers::ollama::ID, Some(m))));
    keys.extend(bundle_keys(root));
    keys.extend(ids.iter().map(|p| key(p, explain_model(p))));
    // Narrations written before a model was named, under the agent's own
    // default, such as those of an earlier Cairn.
    keys.extend(ids.iter().map(|p| key(p, None)));
    let mut stale = None;
    let mut tried: Vec<Key> = Vec::new();
    for key in keys {
        // With a model named for Ollama, an older Ollama narration written
        // under the default model is not the one the config asks for.
        let old_ollama = key.0 == providers::ollama::ID && key.1 == DEFAULT_MODEL;
        if tried.contains(&key) || (old_ollama && named_ollama) {
            continue;
        }
        let (provider, model, language) = key.clone();
        tried.push(key);
        let narrator = Narrator::with_options(
            None,
            cache.clone(),
            NarratorOptions {
                language,
                model: Some(model),
                cache_provider: Some(provider),
                ..NarratorOptions::default()
            },
        );
        match narrator.lookup(input, level) {
            fresh @ Lookup::Fresh(_) => return fresh,
            s @ Lookup::Stale(_) => stale = stale.or(Some(s)),
            Lookup::Missing => {}
        }
    }
    stale.unwrap_or(Lookup::Missing)
}

async fn get_narration(
    State(state): State<AppState>,
    Q(q): Q<NarrationQuery>,
) -> ApiResult<NarrationView> {
    let slot = NarrationSlot {
        kind: q.kind,
        id: q.id,
    };
    let input = slot_input(&state, &slot).await?;
    let level = q.level.unwrap_or_default();
    let root = state.repo_root().to_owned();
    let chosen = chosen(&root).await;
    let tuning = state.tuning();
    let ready_root = root.clone();
    let found = tokio::task::spawn_blocking(move || lookup(&root, chosen, &tuning, &input, level))
        .await
        .map_err(internal)?;
    let stale = found.is_stale();
    // A fresh narration offers no write, so it does not wait for a detection.
    let ready = if matches!(found, Lookup::Fresh(_)) {
        agent_ready_cached(&ready_root)
    } else {
        agent_ready(&ready_root).await
    };
    Ok(Json(NarrationView {
        slot,
        narration: found.narration().cloned(),
        stale,
        agent_ready: ready,
    }))
}

/// One narrator for each repository (or system) and provider, so two
/// requests for the same slot share one agent call. `analysed` are the
/// directories the agent call stays out of ([`AppState::analysed_dirs`]).
fn narrator_for(
    root: &Path,
    analysed: Vec<PathBuf>,
    agent: Arc<dyn Provider>,
    cache: Arc<Store>,
    choice: Choice,
) -> Narrator {
    type Narrators = HashMap<(PathBuf, &'static str, Choice), Narrator>;
    static NARRATORS: Mutex<Option<Narrators>> = Mutex::new(None);
    let mut all = NARRATORS.lock().unwrap_or_else(PoisonError::into_inner);
    all.get_or_insert_with(HashMap::new)
        .entry((root.to_owned(), agent.id(), choice.clone()))
        .or_insert_with(|| {
            Narrator::with_options(
                Some(agent),
                cache,
                NarratorOptions {
                    repos: analysed,
                    model: choice.model,
                    effort: choice.effort,
                    ..NarratorOptions::default()
                },
            )
        })
        .clone()
}

async fn generate_narration(
    State(state): State<AppState>,
    Body(req): Body<NarrationRequest>,
) -> ApiResult<NarrationView> {
    let slot = NarrationSlot {
        kind: req.kind,
        id: req.id,
    };
    // A plan step that is only a note has no code to explain: no agent call.
    if slot.kind == SlotKind::Step {
        let (_, b) = built(&state).await?;
        if let Some(step) = b.step(&StepId::new(&slot.id))
            && step.source.is_none()
            && step.focus.is_empty()
        {
            return Ok(Json(NarrationView {
                slot,
                narration: None,
                stale: false,
                agent_ready: agent_ready(state.repo_root()).await,
            }));
        }
    }
    let input = Arc::new(slot_input(&state, &slot).await?);
    let level = req.level.unwrap_or_default();
    let root = state.repo_root().to_owned();
    let cached = {
        let (root, input) = (root.clone(), Arc::clone(&input));
        let chosen = chosen(&root).await;
        let tuning = state.tuning();
        tokio::task::spawn_blocking(move || lookup(&root, chosen, &tuning, &input, level))
            .await
            .map_err(internal)?
    };
    let view = |found: &Lookup, ready: bool| NarrationView {
        slot: slot.clone(),
        narration: found.narration().cloned(),
        stale: found.is_stale(),
        agent_ready: ready,
    };
    // A narration of the code as it is needs no agent, not even to find one.
    if matches!(cached, Lookup::Fresh(_)) {
        return Ok(Json(view(&cached, agent_ready_cached(&root))));
    }
    let Some(agent) = provider(&root).await else {
        return Ok(Json(view(&cached, false)));
    };
    let cache = {
        let root = root.clone();
        tokio::task::spawn_blocking(move || store(&root).map(Arc::new))
            .await
            .map_err(internal)??
    };
    let choice = state.choice(agent.id(), Task::Explain);
    let content = narrator_for(&root, state.analysed_dirs(), agent, cache, choice)
        .narrate(&input, level)
        .await;
    match content.narration() {
        Some(n) => Ok(Json(NarrationView {
            slot,
            narration: Some(n.clone()),
            stale: false,
            agent_ready: true,
        })),
        // The agent could not write a new one: an old lesson beats none.
        None => Ok(Json(view(&cached, true))),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_names_the_provider_and_model_to_look_up_under() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join(".cairn").join("bundle");
        std::fs::create_dir_all(&bundle).unwrap();
        let entry = |provider: &str, model: &str| {
            serde_json::json!({
                "slot_kind": "node", "slot_id": "a", "content_hash": "h",
                "prompt_version": "1", "provider": provider, "model": model,
                "level": "intermediate", "language": "en", "text": "{}", "latest": true,
            })
        };
        let file = serde_json::json!({
            "format": 1,
            "narrations": [entry("claude-code", "sonnet"), entry("claude-code", "sonnet"), entry("codex", "o4")],
        });
        std::fs::write(bundle.join(NARRATIONS_FILE), file.to_string()).unwrap();
        let keys = bundle_keys(dir.path());
        assert_eq!(
            keys,
            [
                ("claude-code".into(), "sonnet".into(), "en".into()),
                ("codex".into(), "o4".into(), "en".into()),
            ]
        );
        // No bundle, no keys.
        assert!(bundle_keys(&dir.path().join("elsewhere")).is_empty());
    }
}
