//! Hierarchy, areas, learning order, path generators, checkpoints.

pub mod areas;
pub mod atlas;
pub mod change;
pub mod checkpoints;
mod committed;
pub mod entry;
pub mod generators;
pub mod hierarchy;
pub mod order;
pub mod plans;
pub mod progress;
pub mod trail;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-paths");
    }
}
