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
    /// A name defined outside the repository. In a system it belongs to no
    /// repository, and one node stands for the name in all of them.
    External,
    /// A node enrichment could not match. It is still shown.
    Unknown,
}

/// What the file a node lives in is for. A symbol has the category of its
/// file, so hiding a category hides whole files.
///
/// graphify does not say; enrichment works it out from the file's path and
/// extension. A node that was never classified, and an external name with no
/// file, is [`NodeCategory::Code`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum NodeCategory {
    /// Source code that ships: the program itself.
    #[default]
    Code,
    /// Settings for the build, the tools or the program, such as a manifest
    /// or a lock file.
    Config,
    /// Prose for people, such as a README.
    Docs,
    /// What builds, ships or runs the program, such as a container file or a
    /// CI workflow.
    Infra,
    /// Stored data and its shape, such as SQL or a data file.
    Data,
    /// Code that tests other code.
    Test,
}

/// How much there is to hold in mind to read a node, as a grade.
///
/// The variants are ordered from least to most, so the grade of a file or an
/// area can be taken from the grades of its members.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Complexity {
    /// Short and straight: read it in one pass.
    Simple,
    /// Some branching or some dependencies to follow.
    Moderate,
    /// Long, branching or widely connected: plan time for it.
    Complex,
}

/// Where the text of a [`Summary`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummarySource {
    /// The first sentence of the doc comment in the source.
    DocComment,
    /// Built from the graph with no model, for example `Struct in store.rs;
    /// used by 4 functions in service.rs`.
    Graph,
    /// Written by the developer's local agent.
    Agent,
}

/// One line that says what a node or an area is, and where the line came from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Summary {
    /// The line, as plain text with no line break. Never empty, and never
    /// rendered as HTML.
    pub text: String,
    /// Where the line came from, so the reader can tell the author's words
    /// from a derived line and from a model's.
    pub source: SummarySource,
}

/// One node of the graph.
///
/// The adapter fills `id`, `label`, `file`, the start of `span` and
/// `community` from `graph.json`, and sets `kind` to [`NodeKind::External`]
/// for a name graphify marks as external. Enrichment fills the rest and widens
/// `span`. Neither changes `id`.
///
/// `category`, `complexity` and `summary` came with the workspace. A node
/// written before them still reads: a missing `category` is
/// [`NodeCategory::Code`] and the other two are `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// graphify's id for the node, verbatim.
    pub id: NodeId,
    /// The name graphify shows for the node, for example `Router<S>`.
    pub label: String,
    /// What the node is. [`NodeKind::Unknown`] until enrichment has matched it.
    pub kind: NodeKind,
    /// The file that defines the node, relative to the repository root with `/`
    /// between segments. In a system, the repository's name, `/`, then the
    /// path in that repository. `None` for an external name.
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
    /// A hash of the text inside `span`, with each CRLF read as LF. Equal
    /// hashes mean unchanged text; compare for equality and nothing else.
    /// `None` until enrichment has run.
    pub content_hash: Option<String>,
    /// What the node's file is for. [`NodeCategory::Code`] until enrichment
    /// has classified the file, and for an external name.
    #[serde(default)]
    pub category: NodeCategory,
    /// How much there is to hold in mind to read the node. `None` until it is
    /// graded, and for a node with no source to grade, such as an external name.
    #[serde(default)]
    pub complexity: Option<Complexity>,
    /// One line that says what the node is. `None` until one is written, and
    /// for a node nothing can be said about.
    #[serde(default)]
    pub summary: Option<Summary>,
}

/// Whether `label` names the file at `path` as graphify labels file nodes:
/// the file name at the top of a tree (`src/app.rs` is `app.rs`), and a path
/// suffix that starts at a `/` deeper down or where names repeat
/// (`crates/cairn-graph/src/load/mod.rs` is `load/mod.rs`). Spaces around
/// the label, and a leading `./` on either side, are ignored.
pub fn labels_file(label: &str, path: &str) -> bool {
    let label = label.trim();
    let label = label.strip_prefix("./").unwrap_or(label);
    let path = path.strip_prefix("./").unwrap_or(path);
    !label.is_empty()
        && path
            .strip_suffix(label)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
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
    /// A function hands another one on, or keeps it, to be called later.
    pub const INDIRECT_CALL: &'static str = "indirect_call";
    /// A workflow or a script runs a file.
    pub const INVOKES: &'static str = "invokes";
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
    /// Two type declarations in different repositories of a system have the
    /// same namespace and name. graphify writes it when it merges graphs. It
    /// has no direction ([`Relation::is_undirected`]).
    pub const SAME_TYPE_AS: &'static str = "same_type_as";
    /// One package depends on another, as its manifest declares (the edge
    /// leaves the package that depends). graphify's word, from Cargo; it
    /// joins graphify's package nodes.
    pub const CRATE_DEPENDS_ON: &'static str = "crate_depends_on";

    /// Whether the edge places its target inside its source (`contains`,
    /// `method`, `case_of`), as opposed to linking two separate things.
    pub fn is_containment(&self) -> bool {
        matches!(self.as_str(), Self::CONTAINS | Self::METHOD | Self::CASE_OF)
    }

    /// Whether the edge says that its source runs its target (`calls`,
    /// `indirect_call`, `invokes`), which is what the Learn view calls a call.
    /// The callers and callees of `cairn-graph` and the checkpoints are
    /// stricter and follow `calls` alone.
    pub fn is_call(&self) -> bool {
        matches!(
            self.as_str(),
            Self::CALLS | Self::INDIRECT_CALL | Self::INVOKES
        )
    }

    /// Whether the relation has no direction (`same_type_as`): it says that
    /// its two ends are alike, and which of them is written as the source is
    /// an accident. Such an edge is shown and is never followed as a
    /// dependency: learning order, the blast radius and checkpoints skip it.
    ///
    /// Every other relation, one Cairn has not seen before included, leads
    /// from its source to its target.
    pub fn is_undirected(&self) -> bool {
        self.as_str() == Self::SAME_TYPE_AS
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
///
/// An edge whose relation has no direction ([`Relation::is_undirected`])
/// still has a source and a target, two different nodes; which of the two is
/// written as the source says nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    /// The node the edge leaves.
    pub source: NodeId,
    /// The node the edge reaches.
    pub target: NodeId,
    /// How the source relates to the target.
    pub relation: Relation,
    /// How graphify came by the edge. An edge between two repositories of a
    /// system is never [`Confidence::Extracted`]: the checkout beside a
    /// repository may not be the version it is built against.
    pub confidence: Confidence,
    /// graphify's confidence score, from 0 to 1. `None` when it gave none.
    pub score: Option<f64>,
    /// The file where the relation appears, named as [`Node::file`] names a
    /// file: in a system, the repository's name, `/`, then the path in that
    /// repository. `None` when graphify gave none.
    pub file: Option<String>,
    /// The line in `file` where the relation appears. `None` when graphify gave none.
    pub line: Option<u32>,
    /// graphify's note on the edge, if it wrote one.
    pub context: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_told_from_other_links() {
        let is = |name: &str| Relation::from(name).is_call();
        assert!(is("calls") && is("indirect_call") && is("invokes"));
        assert!(!is("references") && !is("imports_from") && !is("contains"));
    }

    #[test]
    fn file_labels_are_path_suffixes_at_a_slash() {
        assert!(labels_file("app.rs", "src/app.rs"));
        assert!(labels_file(
            "load/mod.rs",
            "crates/cairn-graph/src/load/mod.rs"
        ));
        assert!(labels_file(
            "rust-notes/src/app.rs",
            "fixtures/repos/rust-notes/src/app.rs"
        ));
        assert!(labels_file("src/app.rs", "./src/app.rs"));
        assert!(labels_file("app.rs", "app.rs"));
        assert!(labels_file(" load/mod.rs ", "src/load/mod.rs"));
        assert!(!labels_file("pp.rs", "src/app.rs"));
        assert!(!labels_file("", "src/app.rs"));
        assert!(!labels_file("run()", "src/app.rs"));
        assert!(!labels_file("other/app.rs", "src/app.rs"));
    }
}
