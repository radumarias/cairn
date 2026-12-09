//! The routes. `explorer` is M1. The other modules belong to later tasks and
//! are still empty stubs with no `router()`; the task that fills one adds
//! `pub fn router() -> Router<AppState>` there and one `.merge(..)` line in
//! [`api`].

use axum::Router;

use crate::state::AppState;

pub mod agents;
pub mod ask;
pub mod change;
pub mod explorer;
pub mod narration;
pub mod paths;
pub mod progress;

/// Every API route, relative to the token.
pub fn api() -> Router<AppState> {
    Router::new().merge(explorer::router())
}
