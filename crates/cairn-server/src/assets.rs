//! The embedded UI, and the development proxy to Vite.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use http_body_util::BodyExt;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use rust_embed::RustEmbed;
use std::sync::Arc;

use crate::error::{ApiError, method_not_allowed};
use cairn_core::Error;

/// `ui/dist`, built by `npm run build` in `ui/`. Empty when it was not built.
#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
#[allow_missing = true]
struct Dist;

const PLACEHOLDER: &str = "<!doctype html><meta charset=utf-8><title>Cairn</title>\
<h1>The Cairn UI is not built</h1>\
<p>Run <code>npm ci</code> and then <code>npm run build</code> in <code>ui/</code>, then build cairn again.</p>";

fn file(path: &str) -> Option<Response> {
    let f = Dist::get(path)?;
    let mime = f.metadata.mimetype().to_owned();
    let mut res = Response::new(Body::from(f.data.into_owned()));
    if let Ok(v) = HeaderValue::from_str(&mime) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    Some(res)
}

/// The Vite dev server, and one HTTP client for all requests to it.
#[derive(Clone)]
pub struct Proxy {
    base: Arc<str>,
    client: Client<HttpConnector, Body>,
}

/// Paths Vite serves at the root of its own origin, which the page loads
/// from outside `/{token}/`.
pub fn is_vite_root(path: &str) -> bool {
    [
        "/@vite/",
        "/@fs/",
        "/@id/",
        "/src/",
        "/node_modules/",
        "/__vite",
    ]
    .iter()
    .any(|p| path.starts_with(p))
        || path == "/@react-refresh"
}

/// Serves any request the API router did not claim.
pub async fn fallback(proxy: Option<Proxy>, req: Request) -> Response {
    if req.uri().path().starts_with("/api/") {
        return ApiError(Error::NotFound("no such endpoint".into())).into_response();
    }
    if let Some(proxy) = &proxy {
        return proxy.forward(req).await;
    }
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return method_not_allowed().await;
    }
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if let Some(res) = file(path) {
        return res;
    }
    // Client routes live in the fragment, so only `/` is the app; a missing
    // asset is a 404.
    if path == "index.html" {
        let mut res = Response::new(Body::from(PLACEHOLDER));
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        return res;
    }
    ApiError(Error::NotFound(format!("asset {path}"))).into_response()
}

impl Proxy {
    pub fn new(base: String) -> Self {
        Self {
            base: base.trim_end_matches('/').into(),
            client: Client::builder(TokioExecutor::new()).build_http::<Body>(),
        }
    }

    /// Sends the request to Vite and returns its answer, minus any CORS header
    /// (the page is same-origin; Vite's permissive ones must not leak).
    pub async fn forward(&self, req: Request) -> Response {
        let (parts, body) = req.into_parts();
        let pq = parts.uri.path_and_query().map_or("/", |p| p.as_str());
        let Ok(uri) = format!("{}{pq}", self.base).parse::<axum::http::Uri>() else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let mut out = axum::http::Request::new(body);
        *out.method_mut() = parts.method;
        *out.uri_mut() = uri.clone();
        *out.headers_mut() = parts.headers;
        out.headers_mut().remove(header::HOST);
        if let Some(auth) = uri.authority()
            && let Ok(v) = HeaderValue::from_str(auth.as_str())
        {
            out.headers_mut().insert(header::HOST, v);
        }
        match self.client.request(out).await {
            Ok(res) => {
                let (mut p, b) = res.into_parts();
                let cors: Vec<_> = p
                    .headers
                    .keys()
                    .filter(|k| k.as_str().starts_with("access-control-"))
                    .cloned()
                    .collect();
                for k in cors {
                    p.headers.remove(k);
                }
                Response::from_parts(p, Body::new(b.map_err(axum::Error::new)))
            }
            Err(_) => (
                StatusCode::BAD_GATEWAY,
                "the Vite dev server is not reachable",
            )
                .into_response(),
        }
    }
}
