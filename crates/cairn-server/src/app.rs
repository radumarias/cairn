//! The front door: host and token checks, then the inner router.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use cairn_core::Error;
use tower::ServiceExt;

use crate::assets;
use crate::error::ApiError;
use crate::routes;
use crate::state::AppState;

#[derive(Clone)]
struct Front {
    token: Arc<str>,
    port: u16,
    inner: Router,
}

/// The whole application for one run: every request must carry `token` as its
/// first path segment and a `Host` that is this server's own.
pub fn app(state: AppState, token: &str, port: u16, dev_proxy: Option<String>) -> Router {
    let inner = routes::api()
        .fallback(move |req: Request| assets::fallback(dev_proxy.clone(), req))
        .with_state(state);
    let front = Front {
        token: token.into(),
        port,
        inner,
    };
    Router::new().fallback(handle).with_state(front)
}

async fn handle(State(front): State<Front>, req: Request) -> Response {
    let mut res = route(&front, req).await;
    res.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    res
}

async fn route(front: &Front, mut req: Request) -> Response {
    if !host_ok(&req, front.port) {
        return ApiError(Error::Unauthorized).into_response();
    }
    let path = req.uri().path().to_owned();
    let Some(rest) = path.strip_prefix('/') else {
        return ApiError(Error::Unauthorized).into_response();
    };
    let (segment, tail) = match rest.split_once('/') {
        Some((s, t)) => (s, Some(t)),
        None => (rest, None),
    };
    if !same(segment.as_bytes(), front.token.as_bytes()) {
        return ApiError(Error::Unauthorized).into_response();
    }
    let Some(tail) = tail else {
        let to = format!("/{}/", front.token);
        return (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, to)]).into_response();
    };
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let Ok(uri) = format!("/{tail}{query}").parse::<Uri>() else {
        return ApiError(Error::InvalidRequest("bad path".into())).into_response();
    };
    *req.uri_mut() = uri;
    match front.inner.clone().oneshot(req).await {
        Ok(res) => res.map(Body::new),
        Err(never) => match never {},
    }
}

/// `Host` must be `127.0.0.1` or `localhost` with this server's port.
fn host_ok(req: &Request, port: u16) -> bool {
    let Some(host) = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
    else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

/// Constant-time comparison of equal-length byte strings.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
