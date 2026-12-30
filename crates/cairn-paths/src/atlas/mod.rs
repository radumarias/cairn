//! The atlas: a whole codebase in one answer ([`cairn_core::atlas`]).
//!
//! [`build`] puts the graph's files and symbols, and the text files git tracks
//! beside them, into layers and groups, and numbers everything so that the
//! links fit into columns. The map, its filters, the chain between two files
//! and what a change reaches are worked out from the result alone.
//!
//! What git knows ([`Git`]) and how a trail file names the layers ([`Plan`])
//! come from the caller; this module runs no program.

mod crates;
mod files;
mod layers;
mod links;
mod read;
mod text;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;

use cairn_core::NodeId;
use cairn_core::atlas::{Atlas, AtlasSymbol};
use cairn_graph::load::{Graph, SourceRoots};

use crate::areas::Areas;
use crate::entry::Context;
use crate::hierarchy::Hierarchy;

pub use crates::{Crate, Crates};
pub(crate) use layers::covers;
pub use layers::{LayerPlan, Plan};
pub use read::{MAX_FILE_BYTES, holds_a_secret, is_plain_file, read_text};
pub(crate) use text::sentence_of_text;

/// What git knows about the files, named as the graph names them. Empty when
/// there is no work tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Git {
    /// The commit that is checked out, shortened. `None` in a system.
    pub commit: Option<String>,
    /// Every tracked file.
    pub tracked: Vec<String>,
    /// How many days before the newest commit of its repository each file
    /// last changed.
    pub changed_days: HashMap<String, u32>,
}

/// What [`build`] reads.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// The graph, read through its enriched nodes.
    pub nodes: Context<'a>,
    /// The tree, for the codebase's name.
    pub hierarchy: &'a Hierarchy,
    /// The areas, which are the layers when `plan` names none.
    pub areas: &'a Areas,
    /// Where the files are.
    pub roots: &'a SourceRoots,
    /// Where execution starts.
    pub entry_points: &'a [NodeId],
    /// What git knows.
    pub git: &'a Git,
    /// What the trail files say about the layers.
    pub plan: &'a Plan,
}

impl<'a> Input<'a> {
    fn graph(&self) -> &'a Graph {
        self.nodes.graph()
    }
}

/// The atlas of one graph. The same input gives the same atlas.
pub fn build(input: &Input<'_>) -> Atlas {
    let owners = links::owners(input);
    let mut files = files::list(input, &owners);
    let crates = Crates::read(files.iter().map(|f| f.path.as_str()), input.roots);
    let links = links::columns(input, &files, &crates);
    let (layers, groups) = layers::assign(input, &mut files, &links);
    let numbers: HashMap<&NodeId, u32> = files
        .iter()
        .flat_map(|f| &f.symbols)
        .map(|s: &AtlasSymbol| &s.id)
        .zip(0..)
        .collect();
    let entry_points = input
        .entry_points
        .iter()
        .filter_map(|id| numbers.get(id).copied())
        .collect();
    Atlas {
        name: input.hierarchy.root().label.clone(),
        commit: input.git.commit.clone(),
        layers,
        groups,
        files,
        links,
        entry_points,
    }
}
