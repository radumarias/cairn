//! The graph: nodes and edges as graphify extracts them and Cairn enriches them.

use serde::{Deserialize, Serialize};

use crate::id::{NodeId, string_newtype};

/// A range of lines in one file. Lines start at 1 and both ends are included,
/// so a well-formed span has `1 <= start <= end`. The type does not check
/// that; whoever builds a span must keep it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    /// The first line.
    pub start: u32,
    /// The last line. Never less than `start`.
    pub end: u32,
}

/// What a node is. graphify does not say; enrichment works it out from the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// A source file.
    File,
    /// A module or namespace.
    Module,
    /// A struct or class.
    Struct,
    /// An enum.
    Enum,
    /// One variant of an enum.
    Variant,
    /// A trait or interface.
    Trait,
    /// An implementation block.
    Impl,
    /// A free function.
    Function,
    /// A function that belongs to a type.
    Method,
    /// A constant or static.
    Const,
    /// A type alias.
    Type,
    /// A macro.
    Macro,
    /// A test.
    Test,
    /// A name defined outside the repository.
    External,
    /// A node enrichment could not match. It is still shown.
    Unknown,
}

/// One node of the graph.
///
/// The adapter fills `id`, `label`, `file`, the start of `span` and
/// `community` from `graph.json`, and sets `kind` to [`NodeKind::External`]
/// for a name graphify marks as external. Enrichment fills the rest and widens
/// `span`. Neither changes `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// graphify's id for the node, verbatim.
    pub id: NodeId,
    /// The name graphify shows for the node, for example `Router<S>`.
    pub label: String,
    /// What the node is. [`NodeKind::Unknown`] until enrichment has matched it.
    pub kind: NodeKind,
    /// The file that defines the node, relative to the repository root with `/`
    /// between segments. `None` for an external name.
    pub file: Option<String>,
    /// The lines the node covers in `file`. Before enrichment only the start
    /// line is known and `end` equals `start`. `None` when graphify gave no line.
    pub span: Option<Span>,
    /// The declaration without its body. `None` until enrichment finds one.
    pub signature: Option<String>,
    /// The leading doc comment, without comment markers. `None` when there is none.
    pub doc: Option<String>,
    /// graphify's community number for the node. `None` when it gave none.
    pub community: Option<u32>,
    /// A hash of the text inside `span`. Equal hashes mean unchanged text;
    /// compare for equality and nothing else. `None` until enrichment has run.
    pub content_hash: Option<String>,
}

string_newtype! {
    /// How an edge relates its source to its target, in graphify's own word.
    ///
    /// The set is open. The constants name the relations Cairn knows today; a
    /// relation it has not seen before is kept and passed through unchanged.
    Relation
}

impl Relation {
    /// A file or type holds a symbol.
    pub const CONTAINS: &'static str = "contains";
    /// A type has a method.
    pub const METHOD: &'static str = "method";
    /// One function or method calls another.
    pub const CALLS: &'static str = "calls";
    /// A file imports a name from another.
    pub const IMPORTS_FROM: &'static str = "imports_from";
    /// A symbol mentions another without calling it.
    pub const REFERENCES: &'static str = "references";
    /// A type implements a trait or interface.
    pub const IMPLEMENTS: &'static str = "implements";
    /// A type inherits from another.
    pub const INHERITS: &'static str = "inherits";
    /// An enum has a variant (the edge leaves the enum).
    pub const CASE_OF: &'static str = "case_of";

    /// Whether the edge places its target inside its source (`contains`,
    /// `method`, `case_of`), as opposed to linking two separate things.
    pub fn is_containment(&self) -> bool {
        matches!(self.as_str(), Self::CONTAINS | Self::METHOD | Self::CASE_OF)
    }
}

/// How graphify came by an edge, in graphify's spelling.
///
/// The variants are ordered from weakest to strongest, so the smallest of a set
/// is the weakest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Confidence {
    /// The target could not be resolved to one node.
    Ambiguous,
    /// The edge was deduced, not read from the syntax.
    Inferred,
    /// The edge was read from the syntax.
    Extracted,
}

/// One directed edge of the graph, as graphify extracted it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    /// The node the edge leaves.
    pub source: NodeId,
    /// The node the edge reaches.
    pub target: NodeId,
    /// How the source relates to the target.
    pub relation: Relation,
    /// How graphify came by the edge.
    pub confidence: Confidence,
    /// graphify's confidence score, from 0 to 1. `None` when it gave none.
    pub score: Option<f64>,
    /// The file where the relation appears. `None` when graphify gave none.
    pub file: Option<String>,
    /// The line in `file` where the relation appears. `None` when graphify gave none.
    pub line: Option<u32>,
    /// graphify's note on the edge, if it wrote one.
    pub context: Option<String>,
}
