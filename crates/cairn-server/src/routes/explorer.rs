//! The M1 explorer endpoints: `getRepo`, `getHierarchy`, `getNode`,
//! `getSource`, `searchNodes`, `getNeighbours`, `getTrace` and `streamEvents`.

use std::collections::HashSet;
use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::response::sse::{Event as Sse, KeepAlive, Sse as SseResponse};
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::api::{
    Direction, HierarchyView, NodeDetail, RepoSummary, SearchResults, SourceSlice, Subgraph, Trace,
};
use cairn_core::{Error, HierarchyId, NodeId, NodeKind, Relation};
use cairn_graph::query;
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;

use crate::error::{ApiError, ApiResult};
use crate::routes::atlas;
use crate::source;
use crate::state::AppState;

/// The default and the largest `limit` of a search.
const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/repo", get(get_repo))
        .route("/api/hierarchy", get(get_hierarchy))
        .route("/api/node", get(get_node))
        .route("/api/source", get(get_source))
        .route("/api/search", get(search_nodes))
        .route("/api/neighbours", get(get_neighbours))
        .route("/api/trace", get(get_trace))
        .route("/api/events", get(stream_events))
}

/// `Query` whose failure is an `invalid_request` `ErrorBody`.
pub(super) struct Q<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Q<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|q| Self(q.0))
            .map_err(|e| Error::InvalidRequest(e.body_text()).into())
    }
}

async fn get_repo(State(state): State<AppState>) -> Json<RepoSummary> {
    Json(state.snapshot().summary().clone())
}

#[derive(Deserialize)]
struct HierarchyQuery {
    id: Option<HierarchyId>,
}

async fn get_hierarchy(
    State(state): State<AppState>,
    Q(q): Q<HierarchyQuery>,
) -> ApiResult<HierarchyView> {
    let snap = state.snapshot();
    let tree = snap.hierarchy();
    let id = q.id.unwrap_or_else(|| tree.root().id.clone());
    let mut view = tree
        .view(&id, snap.graph())
        .ok_or_else(|| Error::NotFound(format!("hierarchy item {id}")))?;
    view.nodes = view.nodes.into_iter().map(|n| snap.lift(n)).collect();
    Ok(Json(view))
}

#[derive(Deserialize)]
struct IdQuery {
    id: NodeId,
}

async fn get_node(State(state): State<AppState>, Q(q): Q<IdQuery>) -> ApiResult<NodeDetail> {
    let snap = state.snapshot();
    let node = snap
        .node(&q.id)
        .cloned()
        .ok_or_else(|| Error::NotFound(format!("node {}", q.id)))?;
    let tree = snap.hierarchy();
    let ancestors = tree
        .item_of_node(&q.id)
        .map(|item| tree.ancestors(&item.id).into_iter().cloned().collect())
        .unwrap_or_default();
    Ok(Json(NodeDetail { node, ancestors }))
}

#[derive(Deserialize)]
struct SourceQuery {
    file: String,
    start: Option<u32>,
    end: Option<u32>,
}

async fn get_source(State(state): State<AppState>, Q(q): Q<SourceQuery>) -> ApiResult<SourceSlice> {
    let snap = state.snapshot();
    // File reads block; keep them off the async workers.
    let slice = tokio::task::spawn_blocking(move || {
        // A file that only the atlas lists is served like those of the graph.
        let listed = source::normalise(&q.file)
            .filter(|file| !snap.files().contains(file) && atlas::lists(&state, &snap, file))
            .map(|file| HashSet::from([file]));
        let allowed = listed.as_ref().unwrap_or_else(|| snap.files());
        source::read_slice(snap.roots(), allowed, &q.file, q.start, q.end)
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))??;
    Ok(Json(slice))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    kind: Option<NodeKind>,
    limit: Option<usize>,
}

async fn search_nodes(
    State(state): State<AppState>,
    Q(q): Q<SearchQuery>,
) -> ApiResult<SearchResults> {
    if q.q.is_empty() {
        return Err(Error::InvalidRequest("q must not be empty".into()).into());
    }
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(Error::InvalidRequest(format!("limit must be 1 to {MAX_LIMIT}")).into());
    }
    let snap = state.snapshot();
    let graph = snap.graph();
    // The graph's own nodes are not enriched, so the kind is filtered here.
    // Signatures come from enrichment, so `save note` finds `fn save(.., note: Note)`.
    let signature = |n: &cairn_core::Node| snap.node(&n.id).and_then(|e| e.signature.as_deref());
    let cap = if q.kind.is_some() {
        graph.node_count().max(1)
    } else {
        limit
    };
    let found = query::search_with(graph, &q.q, None, cap, &signature);
    let nodes = found
        .nodes
        .into_iter()
        // Filter on the enriched kind before `lift` clones the enriched node.
        .filter(|n| {
            q.kind
                .is_none_or(|k| snap.node(&n.id).map_or(n.kind, |e| e.kind) == k)
        })
        .take(limit)
        .map(|n| snap.lift(n))
        .collect();
    Ok(Json(SearchResults { nodes }))
}

#[derive(Deserialize)]
struct NeighboursQuery {
    id: NodeId,
    direction: Option<Direction>,
    relation: Option<Relation>,
}

async fn get_neighbours(
    State(state): State<AppState>,
    Q(q): Q<NeighboursQuery>,
) -> ApiResult<Subgraph> {
    let snap = state.snapshot();
    let mut sub = query::neighbours(
        snap.graph(),
        &q.id,
        q.direction.unwrap_or_default(),
        q.relation.as_ref(),
    )
    .ok_or_else(|| Error::NotFound(format!("node {}", q.id)))?;
    sub.nodes = sub.nodes.into_iter().map(|n| snap.lift(n)).collect();
    Ok(Json(sub))
}

#[derive(Deserialize)]
struct TraceQuery {
    from: NodeId,
    to: NodeId,
    directed: Option<bool>,
}

async fn get_trace(State(state): State<AppState>, Q(q): Q<TraceQuery>) -> ApiResult<Trace> {
    let snap = state.snapshot();
    let mut trace = query::trace(snap.graph(), &q.from, &q.to, q.directed.unwrap_or(true))
        .ok_or_else(|| Error::NotFound(format!("node {} or {}", q.from, q.to)))?;
    trace.nodes = trace.nodes.into_iter().map(|n| snap.lift(n)).collect();
    Ok(Json(trace))
}

async fn stream_events(
    State(state): State<AppState>,
) -> SseResponse<impl Stream<Item = Result<Sse, Infallible>>> {
    // A receiver that lags has lost events, so the stream ends and the browser's
    // EventSource reconnects; the client reloads its data on every open.
    let stream = BroadcastStream::new(state.events().subscribe())
        .take_while(|event| {
            std::future::ready(!matches!(event, Err(BroadcastStreamRecvError::Lagged(_))))
        })
        .filter_map(|event| async move {
            let event = event.ok()?;
            let data = serde_json::to_string(&event).ok()?;
            Some(Ok(Sse::default().event(event.name()).data(data)))
        });
    SseResponse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}
