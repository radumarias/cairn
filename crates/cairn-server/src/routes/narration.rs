//! `narration` module. Owned by a later task; no routes yet.

use axum::Router;

use crate::state::AppState;

/// The routes of this module, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new()
}
