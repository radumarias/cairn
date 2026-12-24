//! The routes. `explorer` is M1. The other modules belong to later tasks and
//! are stubs whose `router()` is empty; the task that fills one adds its
//! routes there.

use axum::Router;

use crate::state::AppState;

pub mod agents;
pub mod ask;
pub mod atlas;
pub mod change;
pub mod diff;
pub mod domains;
pub mod explorer;
pub mod export;
pub mod narration;
pub mod paths;
pub mod progress;
pub mod team;
pub mod trail;

/// Every API route, relative to the token.
pub fn api() -> Router<AppState> {
    Router::new()
        .merge(explorer::router())
        .merge(atlas::router())
        .merge(trail::router())
        .merge(paths::router())
        .merge(progress::router())
        .merge(team::router())
        .merge(narration::router())
        .merge(ask::router())
        .merge(change::router())
        .merge(diff::router())
        .merge(domains::router())
        .merge(export::router())
        .merge(agents::router())
}
