//! The atlas: a whole codebase in one answer, for the map and the lessons.
//! See `docs/design/learn.md`.

use serde::{Deserialize, Serialize};

use crate::graph::{Complexity, Confidence, NodeCategory, NodeKind, Relation, Span};
use crate::id::{AreaId, NodeId};

/// A horizontal band of the map: a part of the codebase that others stand on or
/// that stands on others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasLayer {
    /// A short name for the layer, unique in the atlas.
    pub id: String,
    /// The layer's name, for the reader.
    pub title: String,
    /// One sentence that says what is in it.
    pub summary: String,
    /// How far down the layer stands, from 0. A layer that uses another stands
    /// above it, and two layers can share a row.
    pub row: u32,
    /// The area the layer was made from. `None` when a trail file names the
    /// layers, and for the layer of files that belong to no area.
    pub area: Option<AreaId>,
}

/// Files of one layer that lie together: a box inside the layer's band.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasGroup {
    /// The position in `layers` of the layer the group belongs to.
    pub layer: u32,
    /// The group's name: what is left of its path below what the whole layer
    /// shares.
    pub title: String,
    /// What the names of its files start with. In a system that includes the
    /// repository's name. Empty for the top of a single repository.
    pub path: String,
}

/// One named thing in a file: a node of the graph with what the map and the
/// lessons show of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasSymbol {
    /// The node.
    pub id: NodeId,
    /// The bare name, without the dot or the brackets graphify's label carries.
    pub name: String,
    /// What it is. Never `file` or `external`.
    pub kind: NodeKind,
    /// The lines it covers.
    pub span: Span,
    /// How much there is to hold in mind to read it. `None` when it was not
    /// graded.
    pub complexity: Option<Complexity>,
    /// The first sentence of its doc comment. `None` when it has none.
    pub summary: Option<String>,
    /// The declaration without its body, on one line. `None` when enrichment
    /// found none.
    pub signature: Option<String>,
    /// The name of the type it belongs to, for a method or an enum variant.
    /// `None` for everything else.
    pub owner: Option<String>,
}

/// One file of the codebase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasFile {
    /// The file, named as `file` of a node names it.
    pub path: String,
    /// What the file is for.
    pub category: NodeCategory,
    /// The position in `layers` of its layer.
    pub layer: u32,
    /// The position in `groups` of its group.
    pub group: u32,
    /// How many lines it has.
    pub lines: u32,
    /// The grade of the file as a whole. `None` when it was not graded.
    pub complexity: Option<Complexity>,
    /// One sentence that says what the file is, from its opening comment.
    /// `None` when it has none.
    pub summary: Option<String>,
    /// The graph's node for the file. `None` for a file that is not in the
    /// graph, such as a Markdown page, and for one the graph has only symbols
    /// of.
    pub node: Option<NodeId>,
    /// Whether the graph names the file. `getSource` serves every file listed
    /// here.
    pub in_graph: bool,
    /// How many days before the newest commit the file last changed. In a
    /// system, the newest commit of the file's own repository. `None` when git
    /// does not know the file.
    pub changed_days: Option<u32>,
    /// The named things in it, in the order of their lines.
    pub symbols: Vec<AtlasSymbol>,
}

/// Every edge of the graph between two different things, containment left out,
/// as columns: entry `i` of each of the six lists of numbers is about link `i`.
///
/// An end is a number. From 0 up it is a symbol, counted through the symbols of
/// `files` in order; below 0 it is a whole file, `-1 - n` for file `n`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasLinks {
    /// The relations that occur, each once.
    pub relations: Vec<Relation>,
    /// The confidences that occur, each once.
    pub confidences: Vec<Confidence>,
    /// The end each link leaves.
    pub source: Vec<i32>,
    /// The end each link reaches.
    pub target: Vec<i32>,
    /// The position in `relations` of each link's relation.
    pub relation: Vec<u32>,
    /// The position in `confidences` of each link's confidence.
    pub confidence: Vec<u32>,
    /// graphify's confidence score of each link in hundredths, from 0 to 100.
    /// 100 when it gave none.
    pub score: Vec<u32>,
    /// The line in the source's file where each link appears. 0 when graphify
    /// gave none.
    pub line: Vec<u32>,
}

/// `getAtlas`: the whole codebase in one answer, small enough to send at once.
/// The map, its filters, the chain between two files, what a change reaches and
/// the surroundings of a symbol are worked out from it with no further request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Atlas {
    /// The repository's name. In a system, the system's name.
    pub name: String,
    /// The commit the files on disk are based on, as git shortens it. `None`
    /// outside a git work tree and in a system.
    pub commit: Option<String>,
    /// The layers, in display order.
    pub layers: Vec<AtlasLayer>,
    /// The groups, layer by layer.
    pub groups: Vec<AtlasGroup>,
    /// The files, sorted by path: those the graph names, and beside them the
    /// text files that git tracks and that have a category. Only regular files
    /// of the repository are listed, never a symbolic link, and none whose name
    /// says that it holds a secret. `getSource` serves these files.
    pub files: Vec<AtlasFile>,
    /// How the symbols and files use each other.
    pub links: AtlasLinks,
    /// The symbols where execution starts, as positions among the symbols of
    /// `files`.
    pub entry_points: Vec<u32>,
}

/// A place where the source uses an idea of its language that a newcomer may
/// not know, with a short explanation of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdeaMark {
    /// The line, from 1.
    pub line: u32,
    /// The idea's name, for example `The ? operator`.
    pub title: String,
    /// What it means, in a few sentences. Plain text with `code` in backticks.
    pub text: String,
}

/// `getIdeas`: the ideas of the language in one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageIdeas {
    /// The file that was asked for.
    pub file: String,
    /// The name of the file's language, for example `Rust`. `None` when Cairn
    /// does not read it.
    pub language: Option<String>,
    /// The places, in the order of their lines, at most one for a line. Empty
    /// for a language Cairn has no explanations for.
    pub marks: Vec<IdeaMark>,
}
