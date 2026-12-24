//! The trail: chapters of lessons about a codebase ([`cairn_core::trail`]).
//!
//! [`from_graph`] makes them with nothing but the graph and the text of the
//! files. They say what is where and who uses what, and give no reasons, since
//! a graph has none:
//!
//! | Chapter | Its stops are | Made from |
//! | --- | --- | --- |
//! | The lay of the land | the areas | the Orientation path |
//! | Follow a request | the calls of one chain, and the way back | the Follow a request path |
//! | Core ideas | the names most of the code uses | the Core abstractions path |
//! | Inside an area | its files | the Area deep dive paths |
//!
//! Every stop ends in a question whose answer is a link of the graph
//! (`questions`). An id is made from what a stop is about, never from its
//! place in the row, and begins with `g-`, so that it cannot meet one that a
//! trail file gives.
//!
//! In a system of repositories the first chapter goes through the areas of all
//! of them, one repository after the other, and the others are made for each
//! repository and named after it.

mod chapters;
mod index;
mod questions;
mod words;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use cairn_core::atlas::Atlas;
use cairn_core::trail::{Trail, TrailAuthor};
use cairn_core::{NodeId, Path};
use cairn_graph::load::{Graph, SourceRoots};

use crate::areas::Areas;
use crate::entry::EntryKind;

/// What [`from_graph`] reads.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// The codebase, as the map shows it.
    pub atlas: &'a Atlas,
    /// The graph the atlas is made from.
    pub graph: &'a Graph,
    /// Where the files are.
    pub roots: &'a SourceRoots,
    /// The areas of the graph.
    pub areas: &'a Areas,
    /// The learning paths of [`crate::generators::Curriculum::paths`].
    pub paths: &'a [Path],
    /// Where execution starts, and what kind of place that is.
    pub entries: &'a HashMap<NodeId, EntryKind>,
    /// Whether the chapters stand beside a written trail. They then leave out
    /// what every written trail begins with, the areas, and files that only
    /// hold settings.
    pub aside: bool,
}

/// The trail of one graph. The same input gives the same trail.
pub fn from_graph(input: &Input<'_>) -> Trail {
    let made = chapters::make(input);
    Trail {
        author: TrailAuthor::Graph,
        blurb: blurb(input.atlas),
        chapters: made.chapters,
        flows: made.flows,
        purposes: Vec::new(),
        routes: Vec::new(),
        starters: made.starters,
        picture: None,
        stack: made.stack,
        problems: Vec::new(),
    }
}

/// What the codebase says it is: the first line of its main file or its
/// README.
fn blurb(atlas: &Atlas) -> String {
    let of = |path: &str| {
        let files = &atlas.files;
        let at = files.binary_search_by(|f| f.path.as_str().cmp(path)).ok()?;
        files[at].summary.clone()
    };
    ["src/lib.rs", "src/main.rs", "README.md", "src/index.ts"]
        .into_iter()
        .find_map(of)
        .unwrap_or_default()
}
