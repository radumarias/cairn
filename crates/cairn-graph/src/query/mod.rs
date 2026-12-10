//! Read-only queries over a loaded [`Graph`](crate::load::Graph).
//!
//! Every function is pure: it takes `&Graph`, returns owned values or
//! borrows from the graph, and never touches the file system. The explorer
//! queries return [`cairn_core::api`] response types so the server can pass
//! them on unchanged; an unknown node id is `None` (the server's 404).
//!
//! ```
//! # use cairn_graph::{load::parse_graph, query};
//! # use cairn_core::api::Direction;
//! # let g = parse_graph(br#"{"graph":{"schema_version":1},"nodes":[{"id":"a","label":"a"}],"links":[]}"#)?;
//! let sub = query::neighbours(&g, &"a".into(), Direction::Both, None).unwrap();
//! assert_eq!(sub.nodes.len(), 1);
//! # Ok::<(), cairn_core::Error>(())
//! ```

mod neighbours;
mod search;
mod trace;

pub use neighbours::{Affected, affected, callees, callers, neighbours, outline, tests_for};
pub use search::{search, search_with};
pub use trace::trace;

#[cfg(test)]
mod tests;
