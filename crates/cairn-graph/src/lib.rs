//! graphify detection and runner, graph.json adapter, graph queries.

pub mod engine;
pub mod git;
pub mod load;
pub mod query;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-graph");
    }
}
