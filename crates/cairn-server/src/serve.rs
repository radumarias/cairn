//! Binding the listener, the token, and running the server.

use std::net::{Ipv4Addr, SocketAddr};

use axum::Router;
use tokio::net::TcpListener;

use crate::app::app;
use crate::state::AppState;

/// How to start the server.
#[derive(Debug, Clone, Default)]
pub struct ServeConfig {
    /// The port to bind. `None` picks a free one.
    pub port: Option<u16>,
    /// The access token. `None` mints a random one. Only `A-Z a-z 0-9 - _`.
    pub token: Option<String>,
    /// The Vite dev server URL; non-API requests are proxied to it.
    pub dev_proxy: Option<String>,
}

/// Why the server could not start.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// The listener could not be bound.
    #[error("cannot bind 127.0.0.1: {0}")]
    Bind(#[source] std::io::Error),
    /// The token is empty or has a character outside `A-Z a-z 0-9 - _`.
    #[error("the token must be 1 or more of A-Z a-z 0-9 - _")]
    BadToken,
    /// The operating system gave no random bytes.
    #[error("no random bytes for the token: {0}")]
    Random(String),
    /// Serving failed.
    #[error("server error: {0}")]
    Serve(#[source] std::io::Error),
}

/// A bound server that has not started serving.
#[derive(Debug)]
pub struct Running {
    /// `http://127.0.0.1:<port>/<token>/`
    pub url: String,
    /// The port.
    pub port: u16,
    /// The token.
    pub token: String,
    listener: TcpListener,
    router: Router,
}

impl Running {
    /// Serves until the process stops.
    pub async fn serve(self) -> Result<(), ServeError> {
        axum::serve(self.listener, self.router)
            .await
            .map_err(ServeError::Serve)
    }
}

/// 192 random bits, written with the URL-safe alphabet.
pub fn random_token() -> Result<String, ServeError> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| ServeError::Random(e.to_string()))?;
    Ok(bytes
        .iter()
        .map(|b| ALPHABET[(b & 63) as usize] as char)
        .collect())
}

/// Whether `token` is 1 or more of `A-Z a-z 0-9 - _`.
pub(crate) fn token_ok(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Binds `127.0.0.1` and prepares the application. Nothing is served until
/// [`Running::serve`].
pub async fn bind(config: ServeConfig, state: AppState) -> Result<Running, ServeError> {
    let token = match config.token {
        Some(t) => t,
        None => random_token()?,
    };
    if !token_ok(&token) {
        return Err(ServeError::BadToken);
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, config.port.unwrap_or(0)));
    let listener = TcpListener::bind(addr).await.map_err(ServeError::Bind)?;
    let port = listener.local_addr().map_err(ServeError::Bind)?.port();
    // Keeps other people's progress files out of git before the first one is
    // saved. Best effort: a link or a read-only checkout is reported by getTeam.
    let _ = crate::routes::team::prepare(state.repo_root());
    let router = app(state.clone(), &token, port, config.dev_proxy)?;
    // The tour's paths take seconds to build on a large graph: start now.
    crate::routes::paths::warm_in_background(&state);
    crate::routes::atlas::warm_in_background(&state);
    crate::routes::trail::warm_in_background(&state);
    Ok(Running {
        url: format!("http://127.0.0.1:{port}/{token}/"),
        port,
        router,
        token,
        listener,
    })
}
