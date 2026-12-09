//! `exportGraph`: the graph, or the part of it a filter keeps.

use std::collections::HashSet;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, Request, State};
use axum::routing::post;
use axum::{Json, Router};
use cairn_core::Error;
use cairn_core::api::{EXPORT_SCHEMA_VERSION, GraphExport, GraphFilter};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/export", post(export_graph))
}

/// `Json` whose failure is an `invalid_request` `ErrorBody`.
struct Body(GraphFilter);

impl<S: Send + Sync> FromRequest<S> for Body {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        Json::<GraphFilter>::from_request(req, state)
            .await
            .map(|j| Self(j.0))
            .map_err(|e: JsonRejection| Error::InvalidRequest(e.body_text()).into())
    }
}

async fn export_graph(State(state): State<AppState>, Body(filter): Body) -> ApiResult<GraphExport> {
    let snap = state.snapshot();
    let graph = snap.graph();
    let nodes: Vec<_> = graph
        .nodes()
        .map(|n| snap.node(&n.id).unwrap_or(n))
        .filter(|n| {
            (filter.kinds.is_empty() || filter.kinds.contains(&n.kind))
                && (filter.categories.is_empty() || filter.categories.contains(&n.category))
                && (filter.complexities.is_empty()
                    || n.complexity
                        .is_some_and(|c| filter.complexities.contains(&c)))
                && (filter.areas.is_empty()
                    || snap
                        .areas()
                        .area_of(&n.id)
                        .is_some_and(|a| filter.areas.contains(&a.id)))
        })
        .collect();
    let kept: HashSet<_> = nodes.iter().map(|n| &n.id).collect();
    let edges = graph
        .edges()
        .filter(|e| {
            kept.contains(&e.source)
                && kept.contains(&e.target)
                && (filter.confidences.is_empty() || filter.confidences.contains(&e.confidence))
        })
        .cloned()
        .collect();
    let summary = snap.summary();
    Ok(Json(GraphExport {
        schema_version: EXPORT_SCHEMA_VERSION,
        name: summary.name.clone(),
        graphify_version: summary.graphify_version.clone(),
        filter,
        nodes: nodes.into_iter().cloned().collect(),
        edges,
    }))
}
