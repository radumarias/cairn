//! The trail: chapters of lessons about a codebase ([`cairn_core::trail`]).
//!
//! [`build`] puts two kinds of them together: the ones somebody wrote, in the
//! trail files of the repository ([`files`]), and the ones it makes with
//! nothing but the graph and the text of the files. The latter say what is where and who uses what, and give no reasons, since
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
//! (`questions`). The graph misses a link now and then, so nothing is called a
//! wrong answer, or said to be unused, that the text of the files speaks
//! against. An id is made from what a stop is about, never from its place in
//! the row, and begins with `g-`, so that it cannot meet one that a trail file
//! gives.
//!
//! In a system of repositories the first chapter goes through the areas of all
//! of them, one repository after the other, and the others are made for each
//! repository and named after it.

mod chapters;
pub mod files;
mod index;
mod questions;
mod words;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;

use cairn_core::atlas::Atlas;
use cairn_core::trail::{Chapter, Trail, TrailAuthor};
use cairn_core::{NodeId, Path};
use cairn_graph::load::{Graph, SourceRoots};

use crate::areas::Areas;
use crate::atlas::Crates;
use crate::entry::EntryKind;

use self::chapters::Land;
use self::files::TrailFiles;
use self::index::Index;

/// What [`build`] reads.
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
    /// The trail files of the repository.
    pub files: &'a TrailFiles,
}

/// The trail of one codebase. The same input gives the same trail.
///
/// Without written chapters it is what the graph gives, less the one about the
/// areas when a trail file names other parts. With them, the graph's
/// chapters stand beside the trail, and its starting questions and its first
/// sentence only fill in for missing ones.
pub fn build(input: &Input<'_>) -> Trail {
    let index = Index::new(input.atlas, input.graph, input.roots);
    let files = input.atlas.files.iter().map(|f| f.path.as_str());
    let crates = Crates::read(files, input.roots);
    let land = Land::of(&index);
    let stack = land.stack(&index);
    let mut trail = files::compose(&index, &crates, input.files, stack.clone());

    let written = !trail.chapters.is_empty();
    // A trail file can name the parts and tell no chapter yet. The one about the
    // areas would point at parts that its drawing does not have.
    let areas = (!written && trail.stack == stack).then_some(&land);
    let made = chapters::make(input, &index, written, areas);
    if !written {
        trail.author = TrailAuthor::Graph;
    }
    if trail.blurb.is_empty() {
        trail.blurb = blurb(input.atlas);
    }
    if trail.starters.is_empty() {
        trail.starters = made.starters;
    }
    trail.flows.extend(made.flows);
    trail
        .chapters
        .extend(made.chapters.into_iter().map(|c| Chapter {
            aside: written,
            ..c
        }));
    trail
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
