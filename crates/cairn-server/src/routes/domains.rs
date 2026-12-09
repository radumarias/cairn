//! `getDomains`: the domain view that is kept for this repository.
//!
//! It reads the view `cairn bake` keeps (`cairn_narrate::domain::Kept`) and
//! checks it against the graph being served. It never starts an agent and
//! never waits for one: with nothing kept the answer is `agent_required`,
//! which is an answer, not an error.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::Error;
use cairn_core::api::DomainView;
use cairn_narrate::domain::{self, Kept};

use crate::error::ApiResult;
use crate::state::AppState;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/domains", get(get_domains))
}

async fn get_domains(State(state): State<AppState>) -> ApiResult<DomainView> {
    let snap = state.snapshot();
    let root = state.repo_root().to_owned();
    let view = tokio::task::spawn_blocking(move || {
        let kept = Kept::load(&root);
        let hash = domain::graph_hash(snap.graph());
        domain::view(kept.as_ref(), &hash, &|id| snap.node(id).cloned())
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))?;
    Ok(Json(view))
}
