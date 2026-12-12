//! Language concept callouts for Rust.
//!
//! A callout points at a place where the code uses a language feature a newcomer
//! may not know: a trait, a lifetime, the `?` operator and so on. Each one comes
//! from a tree-sitter query over the file's syntax tree, so a [`Tag`] exists only
//! where the syntax is, never because a name or a comment looks like it. Text in
//! comments and strings never matches. Code inside a macro call's arguments is
//! an unparsed token tree and is not looked at, so `?` inside `println!(..)`
//! gives no tag.
//!
//! The explanations are written by hand, two sentences each, in
//! `src/concepts/text/<id>.md`, and compiled in: nothing is generated at run
//! time. [`Concept::explanation`] returns one.
//!
//! ```
//! use cairn_enrich::concepts::{tag_source, Concept};
//!
//! let tags = tag_source("fn f() -> Option<u8> { let x = g()?; Some(x) }").unwrap();
//! assert_eq!(tags[0].concept, Concept::TryOperator);
//! assert!(Concept::TryOperator.explanation().contains("Result"));
//! ```
//!
//! [`tag_nodes`] groups the tags by node, for use after [`crate::enrich`] has
//! filled in the nodes' spans.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use cairn_core::{Node, NodeId, NodeKind, Span};

use crate::SourceRoots;
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

use crate::OutlineError;

#[cfg(test)]
mod tests;

/// A Rust language feature Cairn can point out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Concept {
    /// `trait Name { .. }`.
    Trait,
    /// `impl Trait for Type { .. }`.
    TraitImpl,
    /// `impl Type { .. }`.
    InherentImpl,
    /// Type parameters: `<T>`.
    Generics,
    /// A bound on a type parameter, or a `where` clause.
    TraitBounds,
    /// A lifetime parameter such as `<'a>`, or `'static`.
    Lifetimes,
    /// `impl Trait` used as a type.
    ImplTrait,
    /// `dyn Trait`.
    DynTrait,
    /// `async fn` or an `async` block.
    AsyncFn,
    /// `.await`.
    Await,
    /// `|x| ..`.
    Closure,
    /// A macro call: `name!(..)`.
    MacroUse,
    /// `macro_rules! name { .. }`.
    MacroDefinition,
    /// The `?` operator.
    TryOperator,
    /// A `match` expression.
    Match,
    /// `if let` or `while let`.
    IfLet,
}

impl Concept {
    /// Every concept, in a fixed order.
    pub const ALL: [Concept; 16] = [
        Concept::Trait,
        Concept::TraitImpl,
        Concept::InherentImpl,
        Concept::Generics,
        Concept::TraitBounds,
        Concept::Lifetimes,
        Concept::ImplTrait,
        Concept::DynTrait,
        Concept::AsyncFn,
        Concept::Await,
        Concept::Closure,
        Concept::MacroUse,
        Concept::MacroDefinition,
        Concept::TryOperator,
        Concept::Match,
        Concept::IfLet,
    ];

    /// A stable machine name, also the file name of the explanation.
    pub fn id(self) -> &'static str {
        match self {
            Concept::Trait => "trait",
            Concept::TraitImpl => "trait_impl",
            Concept::InherentImpl => "inherent_impl",
            Concept::Generics => "generics",
            Concept::TraitBounds => "trait_bounds",
            Concept::Lifetimes => "lifetimes",
            Concept::ImplTrait => "impl_trait",
            Concept::DynTrait => "dyn_trait",
            Concept::AsyncFn => "async_fn",
            Concept::Await => "await",
            Concept::Closure => "closure",
            Concept::MacroUse => "macro_use",
            Concept::MacroDefinition => "macro_definition",
            Concept::TryOperator => "try_operator",
            Concept::Match => "match",
            Concept::IfLet => "if_let",
        }
    }

    /// A short heading for a callout.
    pub fn title(self) -> &'static str {
        match self {
            Concept::Trait => "Trait",
            Concept::TraitImpl => "Trait implementation",
            Concept::InherentImpl => "Methods on a type",
            Concept::Generics => "Generics",
            Concept::TraitBounds => "Trait bounds",
            Concept::Lifetimes => "Lifetimes",
            Concept::ImplTrait => "impl Trait",
            Concept::DynTrait => "Trait object",
            Concept::AsyncFn => "Async",
            Concept::Await => "Await",
            Concept::Closure => "Closure",
            Concept::MacroUse => "Macro call",
            Concept::MacroDefinition => "Macro definition",
            Concept::TryOperator => "The ? operator",
            Concept::Match => "Pattern matching",
            Concept::IfLet => "if let",
        }
    }

    /// The hand-written explanation: two sentences.
    pub fn explanation(self) -> &'static str {
        match self {
            Concept::Trait => include_str!("text/trait.md"),
            Concept::TraitImpl => include_str!("text/trait_impl.md"),
            Concept::InherentImpl => include_str!("text/inherent_impl.md"),
            Concept::Generics => include_str!("text/generics.md"),
            Concept::TraitBounds => include_str!("text/trait_bounds.md"),
            Concept::Lifetimes => include_str!("text/lifetimes.md"),
            Concept::ImplTrait => include_str!("text/impl_trait.md"),
            Concept::DynTrait => include_str!("text/dyn_trait.md"),
            Concept::AsyncFn => include_str!("text/async_fn.md"),
            Concept::Await => include_str!("text/await.md"),
            Concept::Closure => include_str!("text/closure.md"),
            Concept::MacroUse => include_str!("text/macro_use.md"),
            Concept::MacroDefinition => include_str!("text/macro_definition.md"),
            Concept::TryOperator => include_str!("text/try_operator.md"),
            Concept::Match => include_str!("text/match.md"),
            Concept::IfLet => include_str!("text/if_let.md"),
        }
        .trim()
    }
}

/// One place where a concept is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tag {
    /// The line range of the syntax that matched. It is small, a keyword, a
    /// name, a parameter or bound list, never a whole block, but a long list
    /// can still cover several lines.
    pub span: Span,
    /// What the code uses there.
    pub concept: Concept,
}

/// Each concept with the tree-sitter query that finds it. The query captures
/// `@c`, the small piece of syntax to point at.
const QUERIES: &[(Concept, &str)] = &[
    (Concept::Trait, "(trait_item name: (type_identifier) @c)"),
    (Concept::TraitImpl, "(impl_item trait: (_) type: (_) @c)"),
    (Concept::InherentImpl, "(impl_item !trait type: (_) @c)"),
    (
        Concept::Generics,
        "(type_parameters (type_parameter)) @c (type_parameters (const_parameter)) @c",
    ),
    (
        Concept::TraitBounds,
        "(type_parameter bounds: (trait_bounds) @c) (trait_item bounds: (trait_bounds) @c) (associated_type bounds: (trait_bounds) @c) (where_clause \"where\" @c)",
    ),
    (
        Concept::Lifetimes,
        "(lifetime_parameter) @c ((lifetime) @c (#eq? @c \"'static\"))",
    ),
    (Concept::ImplTrait, "(abstract_type \"impl\" @c)"),
    (Concept::DynTrait, "(dynamic_type \"dyn\" @c)"),
    (
        Concept::AsyncFn,
        "(function_modifiers \"async\" @c) (async_block \"async\" @c) (closure_expression \"async\" @c)",
    ),
    (Concept::Await, "(await_expression \"await\" @c)"),
    (Concept::Closure, "(closure_parameters) @c"),
    (Concept::MacroUse, "(macro_invocation macro: (_) @c)"),
    (Concept::MacroDefinition, "(macro_definition name: (_) @c)"),
    (Concept::TryOperator, "(try_expression \"?\" @c)"),
    (Concept::Match, "(match_expression \"match\" @c)"),
    (Concept::IfLet, "(let_condition \"let\" @c)"),
];

/// The queries, compiled once.
static COMPILED: LazyLock<Vec<(Concept, Query)>> = LazyLock::new(|| {
    QUERIES
        .iter()
        .map(|&(concept, text)| {
            // The queries are constants; the tests compile them all.
            let query = Query::new(&tree_sitter_rust::LANGUAGE.into(), text)
                .expect("a concept query is valid for the pinned tree-sitter-rust");
            (concept, query)
        })
        .collect()
});

/// Finds every concept in Rust `source`, sorted by line then concept. A
/// concept is listed once for each line range it covers, however many times it
/// matches there.
///
/// `source` that does not parse cleanly still yields the tags in its intact
/// parts.
pub fn tag_source(source: &str) -> Result<Vec<Tag>, OutlineError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|_| OutlineError::Parser("rust"))?;
    let tree = parser
        .parse(source, None)
        .ok_or(OutlineError::NoTree("rust"))?;

    let mut seen = HashSet::new();
    let mut tags = Vec::new();
    for (concept, query) in COMPILED.iter() {
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), source.as_bytes());
        while let Some(m) = matches.next() {
            for capture in m.captures {
                let node = capture.node;
                let span = Span {
                    start: line(node.start_position().row),
                    end: line(node.end_position().row),
                };
                if seen.insert((*concept, span)) {
                    tags.push(Tag {
                        span,
                        concept: *concept,
                    });
                }
            }
        }
    }
    tags.sort_by_key(|t| (t.span.start, t.span.end, t.concept));
    Ok(tags)
}

fn line(row: usize) -> u32 {
    u32::try_from(row).unwrap_or(u32::MAX - 1) + 1
}

/// The tags for each node, read from the nodes' Rust files under `roots`.
///
/// Call it after [`crate::enrich`], which gives a node its full `span`. A tag
/// goes to the narrowest node of its file whose span holds it, so a method's
/// tags are on the method and not also on its `impl` block or the file. Nodes
/// that are external or [`NodeKind::Unknown`] (enrichment found no definition,
/// so the span is not trustworthy; tags inside such a node then go to the
/// enclosing node), have no file or span, are not in a Rust file
/// or whose file cannot be read get no entry. Where nodes share a span, a node
/// that is not a file wins.
pub fn tag_nodes(roots: &SourceRoots, nodes: &[Node]) -> BTreeMap<NodeId, Vec<Tag>> {
    let root = crate::roots::Roots::new(roots);
    let mut by_file: BTreeMap<&str, Vec<&Node>> = BTreeMap::new();
    for node in nodes {
        let Some(file) = node.file.as_deref() else {
            continue;
        };
        if !matches!(node.kind, NodeKind::External | NodeKind::Unknown)
            && node.span.is_some()
            && crate::lang::for_path(file).is_some_and(|l| l.name() == "rust")
        {
            by_file.entry(file).or_default().push(node);
        }
    }

    let mut out: BTreeMap<NodeId, Vec<Tag>> = BTreeMap::new();
    for (file, file_nodes) in by_file {
        let Ok(bytes) = crate::read_inside(&root, file) else {
            continue;
        };
        let Ok(tags) = tag_source(&String::from_utf8_lossy(&bytes)) else {
            continue;
        };
        for tag in tags {
            let narrowest = file_nodes
                .iter()
                .filter_map(|n| n.span.map(|s| (n, s)))
                .filter(|(_, s)| s.start <= tag.span.start && tag.span.end <= s.end)
                .min_by(|(a, sa), (b, sb)| {
                    let key = |n: &Node, s: &Span| (s.end - s.start, n.kind == NodeKind::File);
                    key(a, sa).cmp(&key(b, sb)).then_with(|| a.id.cmp(&b.id))
                });
            if let Some((node, _)) = narrowest {
                out.entry(node.id.clone()).or_default().push(tag);
            }
        }
    }
    out
}
