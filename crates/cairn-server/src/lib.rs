//! axum routes, SSE, embedded UI assets.

pub mod routes;
pub mod watch;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-server");
    }
}
