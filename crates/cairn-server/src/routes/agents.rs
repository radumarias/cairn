//! `listAgents` and `selectAgent`, and the one place that decides which local
//! agent the prose endpoints use.
//!
//! Nothing here carries a credential: a provider is named by its id, and the
//! choice is kept in the store's settings (`agent.provider`) so it survives a
//! restart. Detection spawns the agent CLIs, so it runs only when an endpoint
//! needs an agent, never on a read of the cache.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use cairn_agent::{Detection, Provider, Status, detect_each, providers};
use cairn_core::Error;
use serde::{Deserialize, Serialize};

use super::paths::Body;
use super::progress::store;
use crate::error::ApiResult;
use crate::state::AppState;

/// The setting that holds the chosen provider id.
pub(crate) const SETTING: &str = "agent.provider";

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/agents", get(list_agents))
        .route("/api/agents/select", post(select_agent))
}

#[derive(Serialize)]
struct Agent {
    id: &'static str,
    installed: bool,
    signed_in: bool,
    version: Option<String>,
    sign_in_command: Option<&'static str>,
}

#[derive(Serialize)]
struct AgentList {
    agents: Vec<Agent>,
    selected: Option<&'static str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentChoice {
    /// Required, and `null` is a choice: a body with no `id` is a mistake.
    #[serde(deserialize_with = "present")]
    id: Option<String>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

/// The agent CLI's own command for signing in.
fn sign_in_command(id: &str) -> Option<&'static str> {
    match id {
        "claude-code" => Some("claude auth login"),
        "codex" => Some("codex login"),
        // The Antigravity CLI: signing in is running `agy` once, interactively.
        "gemini" => Some("agy"),
        // Ollama has no account.
        _ => None,
    }
}

/// What detection found, and the provider to use.
#[derive(Clone)]
pub(crate) struct Detected {
    pub detections: Vec<Detection>,
    pub provider: Option<Arc<dyn Provider>>,
}

/// The id chosen in settings, if any. A store that cannot be read is no choice.
pub(crate) async fn chosen(root: &Path) -> Option<String> {
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || {
        store(&root)
            .ok()?
            .get_setting(SETTING)
            .ok()
            .flatten()
            .filter(|s| !s.is_empty())
    })
    .await
    .ok()
    .flatten()
}

/// How long a detection is believed. Asking an agent CLI who is signed in
/// spawns it, so a burst of requests must not do that for each one.
const DETECTION_TTL: Duration = Duration::from_secs(30);

/// How long a "no agent" answer to `agent_ready` is believed.
const NO_AGENT_TTL: Duration = Duration::from_secs(10);

type Seen = HashMap<PathBuf, (Instant, Detected)>;
static DETECTED: Mutex<Option<Seen>> = Mutex::new(None);

/// One detection at a time: the requests that wait read the one that ran.
static DETECTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whether the last detection of each repository found a ready agent, and
/// when, kept whatever the outcome so that a read of it is cheap.
static LAST_READY: Mutex<Option<HashMap<PathBuf, (Instant, bool)>>> = Mutex::new(None);

fn last_ready(root: &Path) -> Option<(Instant, bool)> {
    let seen = LAST_READY.lock().unwrap_or_else(PoisonError::into_inner);
    seen.as_ref()?.get(root).copied()
}

fn record_ready(root: &Path, ready: bool) {
    LAST_READY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(root.to_owned(), (Instant::now(), ready));
}

fn recent(root: &Path) -> Option<Detected> {
    let seen = DETECTED.lock().unwrap_or_else(PoisonError::into_inner);
    let (at, d) = seen.as_ref()?.get(root)?;
    (at.elapsed() < DETECTION_TTL).then(|| d.clone())
}

fn forget(root: &Path) {
    if let Some(m) = DETECTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
    {
        m.remove(root);
    }
}

/// Detects every provider and picks the chosen one if it is ready, otherwise
/// the first that is. `fresh` asks the CLIs again instead of believing a
/// detection from the last half minute.
pub(crate) async fn detect(root: &Path, fresh: bool) -> Detected {
    let _one = DETECTING.lock().await;
    if !fresh && let Some(d) = recent(root) {
        return d;
    }
    let chosen = chosen(root).await;
    let all = providers::all();
    let detections = detect_each(&all).await;
    let ready = |i: &usize| detections[*i].status == Status::Ready;
    let pick = chosen
        .as_deref()
        .and_then(|c| (0..all.len()).find(|&i| detections[i].id == c && ready(&i)))
        .or_else(|| (0..all.len()).find(ready));
    let provider = pick.and_then(|i| all.into_iter().nth(i)).map(Arc::from);
    let found = Detected {
        detections,
        provider,
    };
    record_ready(root, found.provider.is_some());
    // Only a ready agent is remembered: a developer who signs in or installs
    // one must not wait out the TTL to be believed.
    if found.provider.is_some() {
        DETECTED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(HashMap::new)
            .insert(root.to_owned(), (Instant::now(), found.clone()));
    }
    found
}

/// Providers set by a test, by repository root.
type Overrides = HashMap<PathBuf, Option<Arc<dyn Provider>>>;
static OVERRIDES: Mutex<Option<Overrides>> = Mutex::new(None);

/// Makes the prose endpoints of the server over `root` use `provider` with no
/// detection; `None` means no agent at all. For tests, which must pass with no
/// agent installed and must never reach one that is.
#[doc(hidden)]
pub fn use_provider(root: &Path, provider: Option<Arc<dyn Provider>>) {
    let mut map = OVERRIDES.lock().unwrap_or_else(PoisonError::into_inner);
    map.get_or_insert_with(HashMap::new)
        .insert(root.to_owned(), provider);
}

/// The provider the prose endpoints ask, if one is ready.
pub(crate) async fn provider(root: &Path) -> Option<Arc<dyn Provider>> {
    let set = OVERRIDES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|m| m.get(root).cloned());
    match set {
        Some(set) => set,
        None => detect(root, false).await.provider,
    }
}

fn override_for(root: &Path) -> Option<Option<Arc<dyn Provider>>> {
    OVERRIDES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|m| m.get(root).cloned())
}

/// Whether an agent was ready at the last detection, without detecting. `false`
/// when none was made yet.
pub(crate) fn agent_ready_cached(root: &Path) -> bool {
    match override_for(root) {
        Some(set) => set.is_some(),
        None => last_ready(root).is_some_and(|(_, ready)| ready),
    }
}

/// One check at a time: a burst of reads that found no result waits here and
/// then reads the result of the check that ran, instead of detecting again.
static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn check_ready(root: &Path) -> bool {
    let _one = CHECKING.lock().await;
    match last_ready(root) {
        Some((at, ready)) if at.elapsed() < NO_AGENT_TTL => ready,
        _ => detect(root, false).await.provider.is_some(),
    }
}

/// Whether an agent is ready, for a read of the narration slot. It answers from
/// the last detection. Only when none was made yet does it wait for a detection
/// (once, as the result is kept whatever it found); when the last one is older than the
/// detection TTL it detects again in the background, so that an agent that was
/// installed or signed in to since is found by a later read without this one
/// waiting on an agent CLI. A "no agent" result is believed for a shorter time
/// ([`NO_AGENT_TTL`]) and then detected again before it is answered, as the
/// client hides its buttons on it and a developer who signs in must not wait.
pub(crate) async fn agent_ready(root: &Path) -> bool {
    if let Some(set) = override_for(root) {
        return set.is_some();
    }
    match last_ready(root) {
        None => check_ready(root).await,
        Some((at, false)) if at.elapsed() >= NO_AGENT_TTL => check_ready(root).await,
        Some((at, ready)) => {
            if at.elapsed() >= DETECTION_TTL {
                // Claim the refresh so a burst of reads starts one detection.
                record_ready(root, ready);
                let root = root.to_owned();
                tokio::spawn(async move {
                    detect(&root, false).await;
                });
            }
            ready
        }
    }
}

fn listing(d: &Detected) -> AgentList {
    let selected = d
        .provider
        .as_ref()
        .and_then(|p| d.detections.iter().find(|x| x.id == p.id()))
        .map(|x| x.id);
    let agents = d
        .detections
        .iter()
        .map(|x| {
            let installed = matches!(
                x.status,
                Status::Ready | Status::NotSignedIn | Status::Error
            );
            Agent {
                id: x.id,
                installed,
                signed_in: x.status == Status::Ready,
                version: x.version.clone(),
                sign_in_command: sign_in_command(x.id).filter(|_| installed),
            }
        })
        .collect();
    AgentList { agents, selected }
}

async fn list_agents(State(state): State<AppState>) -> ApiResult<AgentList> {
    Ok(Json(listing(&detect(state.repo_root(), true).await)))
}

async fn select_agent(
    State(state): State<AppState>,
    Body(choice): Body<AgentChoice>,
) -> ApiResult<AgentList> {
    if let Some(id) = &choice.id
        && !providers::all().iter().any(|p| p.id() == id)
    {
        return Err(Error::InvalidRequest(format!("no agent called {id}")).into());
    }
    let root = state.repo_root().to_owned();
    tokio::task::spawn_blocking(move || -> Result<(), Error> {
        let store = store(&root)?;
        // An empty value stands for "no choice": the store has no delete.
        store
            .set_setting(SETTING, choice.id.as_deref().unwrap_or(""))
            .map_err(|e| Error::Internal(e.to_string()))
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))??;
    forget(state.repo_root());
    Ok(Json(listing(&detect(state.repo_root(), true).await)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_detection_is_read_without_detecting() {
        let root = Path::new("/agent-ready-test/never-detected");
        assert!(!agent_ready_cached(root));
        record_ready(root, true);
        assert!(agent_ready_cached(root));
        record_ready(root, false);
        assert!(!agent_ready_cached(root));
        assert!(last_ready(root).is_some_and(|(at, _)| at.elapsed() < DETECTION_TTL));
    }
}

#[cfg(test)]
mod sign_in_tests {
    use super::sign_in_command;

    #[test]
    fn each_provider_names_the_command_its_cli_documents() {
        assert_eq!(sign_in_command("claude-code"), Some("claude auth login"));
        assert_eq!(sign_in_command("codex"), Some("codex login"));
        // The gemini provider is the Antigravity CLI, whose binary is `agy`.
        assert_eq!(sign_in_command("gemini"), Some("agy"));
        // Ollama has no account to sign in to.
        assert_eq!(sign_in_command("ollama"), None);
    }
}
