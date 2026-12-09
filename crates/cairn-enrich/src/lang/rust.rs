//! Rust, read with tree-sitter-rust.

use cairn_core::{NodeKind, Span};
use tree_sitter::{Node as SyntaxNode, Parser};

use super::{Language, Outline, OutlineError, Symbol};

/// Rust source files.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rust;

impl Language for Rust {
    fn name(&self) -> &'static str {
        "rust"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["rs"]
    }

    fn outline(&self, source: &str) -> Result<Outline, OutlineError> {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .map_err(|_| OutlineError::Parser(self.name()))?;
        let tree = parser
            .parse(source, None)
            .ok_or(OutlineError::NoTree(self.name()))?;
        let root = tree.root_node();
        let src = source.as_bytes();

        let mut symbols = Vec::new();
        // Walk with an explicit stack instead of recursion, so deeply nested
        // or broken input cannot overflow the stack. Each node's children are
        // listed once and an item's leading docs and attributes are read from
        // that list: tree-sitter's `prev_sibling` and `parent` rescan, which
        // would make large files quadratic. Items inside `ERROR` nodes are
        // visited too.
        let mut stack = vec![(root, "")];
        let mut siblings = Vec::new();
        while let Some((parent, grandparent)) = stack.pop() {
            siblings.clear();
            let mut cursor = parent.walk();
            siblings.extend(parent.children(&mut cursor));
            let place = Place {
                parent: parent.kind(),
                grandparent,
            };
            for (j, &child) in siblings.iter().enumerate() {
                if let Some(symbol) = symbol(child, &siblings[..j], place, src) {
                    symbols.push(symbol);
                }
            }
            for &child in siblings.iter().rev() {
                if child.child_count() > 0 {
                    stack.push((child, parent.kind()));
                }
            }
        }
        symbols.sort_by_key(|s| (s.span.start, std::cmp::Reverse(s.span.end)));

        Ok(Outline {
            symbols,
            file_doc: inner_doc(root, src),
        })
    }
}

/// The kinds of a node's parent and grandparent.
#[derive(Debug, Clone, Copy)]
struct Place {
    parent: &'static str,
    grandparent: &'static str,
}

/// The symbol for one syntax node, if it is a definition. `before` holds the
/// node's preceding siblings, in order.
fn symbol(
    node: SyntaxNode<'_>,
    before: &[SyntaxNode<'_>],
    place: Place,
    src: &[u8],
) -> Option<Symbol> {
    const ITEMS: &[&str] = &[
        "struct_item",
        "union_item",
        "enum_item",
        "enum_variant",
        "trait_item",
        "impl_item",
        "function_item",
        "function_signature_item",
        "const_item",
        "static_item",
        "type_item",
        "associated_type",
        "macro_definition",
        "mod_item",
    ];
    if !ITEMS.contains(&node.kind()) {
        return None;
    }
    let leading = Leading::of(node, before, src);
    let kind = match node.kind() {
        "struct_item" | "union_item" => NodeKind::Struct,
        "enum_item" => NodeKind::Enum,
        "enum_variant" => NodeKind::Variant,
        "trait_item" => NodeKind::Trait,
        "impl_item" => NodeKind::Impl,
        "function_item" | "function_signature_item" => {
            if leading.is_test {
                NodeKind::Test
            } else if place.parent == "declaration_list"
                && matches!(place.grandparent, "impl_item" | "trait_item")
            {
                NodeKind::Method
            } else {
                NodeKind::Function
            }
        }
        "const_item" | "static_item" => NodeKind::Const,
        "type_item" | "associated_type" => NodeKind::Type,
        "macro_definition" => NodeKind::Macro,
        "mod_item" => NodeKind::Module,
        _ => return None,
    };

    let names = if kind == NodeKind::Impl {
        impl_names(node, src)
    } else {
        vec![text(node.child_by_field_name("name")?, src).to_owned()]
    };
    if names.iter().all(|n| n.trim().is_empty()) {
        return None;
    }

    let span = span_of(node);
    let name_line = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("type"))
        .map_or(span.start, |n| line(n.start_position().row))
        .max(span.start);
    let head = Span {
        start: leading.first_line.unwrap_or(span.start).min(span.start),
        end: name_line,
    };

    let mut doc = leading.doc;
    let inner = node
        .child_by_field_name("body")
        .filter(|_| kind == NodeKind::Module)
        .and_then(|body| inner_doc(body, src));
    if let Some(inner) = inner {
        doc = Some(match doc {
            Some(outer) => format!("{outer}\n{inner}"),
            None => inner,
        });
    }

    Some(Symbol {
        kind,
        names,
        head,
        span,
        signature: signature(node, src),
        doc,
    })
}

/// Names for an `impl` block: `Store for MemoryStore` and `MemoryStore` for a
/// trait impl, `NoteService<S>` for an inherent one.
fn impl_names(node: SyntaxNode<'_>, src: &[u8]) -> Vec<String> {
    let Some(ty) = node.child_by_field_name("type") else {
        return Vec::new();
    };
    let ty = text(ty, src).to_owned();
    match node.child_by_field_name("trait") {
        Some(tr) => vec![format!("{} for {ty}", text(tr, src)), ty],
        None => vec![ty],
    }
}

/// The doc comments and attributes directly above an item.
#[derive(Debug, Default)]
struct Leading {
    /// The first line of the topmost doc comment or attribute.
    first_line: Option<u32>,
    /// The outer doc comment, markers stripped.
    doc: Option<String>,
    /// Whether an attribute marks the item as a test.
    is_test: bool,
}

impl Leading {
    /// Reads `before`, the item's preceding siblings, backwards. Stops at
    /// anything that is not an attribute or comment, at an inner doc, at a
    /// comment that ends the previous item's line, and at a plain comment
    /// separated from what follows it by a blank line (a licence header).
    fn of(item: SyntaxNode<'_>, before: &[SyntaxNode<'_>], src: &[u8]) -> Self {
        let mut leading = Leading::default();
        let mut docs: Vec<String> = Vec::new();
        let mut next_row = item.start_position().row;
        for (k, &p) in before.iter().enumerate().rev() {
            match p.kind() {
                "attribute_item" => {
                    if is_test_attribute(p, src) {
                        leading.is_test = true;
                    }
                    docs.extend(doc_attribute(p, src));
                }
                "line_comment" | "block_comment" => {
                    let t = text(p, src);
                    let row = p.start_position().row;
                    let trailing = k
                        .checked_sub(1)
                        .and_then(|i| before.get(i))
                        .is_some_and(|pp| {
                            !matches!(
                                pp.kind(),
                                "attribute_item" | "line_comment" | "block_comment"
                            ) && last_row(*pp) == row
                        });
                    let detached = !is_outer_doc(t) && last_row(p) + 1 < next_row;
                    if trailing || detached || is_inner_doc(t) {
                        break;
                    }
                    if is_outer_doc(t) {
                        docs.push(strip_doc(t));
                    }
                    // A plain comment between docs and the item is skipped,
                    // as rustdoc does.
                }
                _ => break,
            }
            next_row = p.start_position().row;
            leading.first_line = Some(line(next_row));
        }
        docs.reverse();
        leading.doc = join_doc(docs.into_iter());
        leading
    }
}

/// `#[test]`, `#[tokio::test]` and the like: the attribute's path ends in `test`.
fn is_test_attribute(attr_item: SyntaxNode<'_>, src: &[u8]) -> bool {
    let Some(attr) = attr_item.named_child(0) else {
        return false;
    };
    let path = attr
        .named_child(0)
        .map_or_else(|| text(attr, src), |p| text(p, src));
    path.rsplit("::").next().map(str::trim) == Some("test")
}

/// The text of `#[doc = "..."]` or `#![doc = "..."]` when the value is a
/// plain string literal. Other values, such as `include_str!(..)`, give none.
fn doc_attribute(attr_item: SyntaxNode<'_>, src: &[u8]) -> Option<String> {
    let attr = attr_item.named_child(0)?;
    if text(attr.named_child(0)?, src) != "doc" {
        return None;
    }
    let value = attr.child_by_field_name("value")?;
    if value.kind() != "string_literal" {
        return None;
    }
    let mut out = String::new();
    let mut cursor = value.walk();
    for part in value.children(&mut cursor) {
        match part.kind() {
            "string_content" => out.push_str(text(part, src)),
            "escape_sequence" => out.push_str(&unescape(text(part, src))),
            _ => {}
        }
    }
    Some(out.strip_prefix(' ').map(str::to_owned).unwrap_or(out))
}

/// One Rust string escape, such as `\n`, `\"` or `\u{e9}`, as its text. A line
/// continuation gives nothing; an escape it does not know is kept as written.
fn unescape(esc: &str) -> String {
    let simple = match esc {
        r"\n" => Some('\n'),
        r"\t" => Some('\t'),
        r"\r" => Some('\r'),
        r"\0" => Some('\0'),
        r"\\" => Some('\\'),
        r#"\""# => Some('"'),
        r"\'" => Some('\''),
        _ => None,
    };
    if let Some(c) = simple {
        return c.to_string();
    }
    if esc.starts_with("\\\n") || esc.starts_with("\\\r\n") {
        return String::new();
    }
    esc.strip_prefix(r"\u{")
        .and_then(|h| h.strip_suffix('}'))
        .and_then(|h| u32::from_str_radix(&h.replace('_', ""), 16).ok())
        .and_then(char::from_u32)
        .map_or_else(|| esc.to_owned(), String::from)
}

fn is_outer_doc(t: &str) -> bool {
    (t.starts_with("///") && !t.starts_with("////"))
        || (t.starts_with("/**") && !t.starts_with("/***") && t != "/**/")
}

fn is_inner_doc(t: &str) -> bool {
    t.starts_with("//!") || t.starts_with("/*!")
}

/// The inner doc comments (`//!`, `/*! */`) at the start of a file or a
/// module body.
fn inner_doc(container: SyntaxNode<'_>, src: &[u8]) -> Option<String> {
    let mut docs = Vec::new();
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        match child.kind() {
            "line_comment" | "block_comment" => {
                let t = text(child, src);
                if is_inner_doc(t) {
                    docs.push(strip_doc(t));
                }
            }
            "inner_attribute_item" => docs.extend(doc_attribute(child, src)),
            "{" => {}
            _ => break,
        }
    }
    join_doc(docs.into_iter())
}

/// A doc comment's text without its markers: `/// a` -> `a`, and a block
/// comment's `/**`, `*/` and leading ` * ` removed.
fn strip_doc(t: &str) -> String {
    if let Some(rest) = t.strip_prefix("///").or_else(|| t.strip_prefix("//!")) {
        let rest = rest.trim_end_matches(['\r', '\n']);
        return rest.strip_prefix(' ').unwrap_or(rest).to_owned();
    }
    let body = t
        .strip_prefix("/**")
        .or_else(|| t.strip_prefix("/*!"))
        .unwrap_or(t);
    let body = body.strip_suffix("*/").unwrap_or(body);
    let lines: Vec<&str> = body
        .lines()
        .map(|l| {
            let l = l.trim();
            let l = l.strip_prefix('*').unwrap_or(l);
            l.strip_prefix(' ').unwrap_or(l)
        })
        .collect();
    let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(0);
    let last = lines
        .iter()
        .rposition(|l| !l.is_empty())
        .map_or(0, |i| i + 1);
    lines.get(first..last).unwrap_or_default().join("\n")
}

fn join_doc(parts: impl Iterator<Item = String>) -> Option<String> {
    let doc = parts.collect::<Vec<_>>().join("\n");
    let doc = doc.trim_matches('\n');
    (!doc.trim().is_empty()).then(|| doc.to_owned())
}

/// The longest `const` or `static` value kept in a signature, in bytes.
const MAX_INLINE_VALUE: usize = 60;

/// The item's text up to its body, or the whole item without its `;` when it
/// has no body; a `const` or `static` keeps its value only when it is short.
/// Lines after the first lose the item's own indent.
fn signature(node: SyntaxNode<'_>, src: &[u8]) -> Option<String> {
    let start = node.start_byte();
    let mut end = node.end_byte();
    let body = node.child_by_field_name("body").filter(|b| {
        matches!(
            b.kind(),
            "block" | "declaration_list" | "field_declaration_list" | "enum_variant_list"
        )
    });
    let value = node
        .child_by_field_name("value")
        .filter(|_| matches!(node.kind(), "const_item" | "static_item"));
    if node.kind() == "macro_definition" {
        end = node
            .child_by_field_name("name")
            .map_or(end, |n| n.end_byte());
    } else if let Some(body) = body {
        end = body.start_byte();
    } else if let Some(value) = value {
        // Keep a short one-line value (`= 40`); drop a long or multi-line
        // one, such as a lookup table.
        let short = value.start_position().row == value.end_position().row
            && value.byte_range().len() <= MAX_INLINE_VALUE;
        if !short {
            end = value.start_byte();
        }
    }
    let raw = src.get(start..end).map(String::from_utf8_lossy)?;
    let raw = raw.trim_end().trim_end_matches(';').trim_end();
    let raw = raw.strip_suffix('=').unwrap_or(raw).trim_end();
    if raw.is_empty() {
        return None;
    }
    let indent = node.start_position().column;
    let mut out = String::with_capacity(raw.len());
    for (i, l) in raw.lines().enumerate() {
        if i > 0 {
            out.push('\n');
            let ws = l.len() - l.trim_start().len();
            out.push_str(l.get(ws.min(indent)..).unwrap_or(l));
        } else {
            out.push_str(l);
        }
    }
    Some(out)
}

fn span_of(node: SyntaxNode<'_>) -> Span {
    let start = line(node.start_position().row);
    Span {
        start,
        end: line(last_row(node)).max(start),
    }
}

/// The row of a node's last character. A node that ends at column 0 ends with
/// a newline (a `//` comment does), so its last character is on the row above.
fn last_row(node: SyntaxNode<'_>) -> usize {
    let end = node.end_position();
    if end.column == 0 && end.row > node.start_position().row {
        end.row - 1
    } else {
        end.row
    }
}

/// A tree-sitter row (from 0) as a line number (from 1).
fn line(row: usize) -> u32 {
    u32::try_from(row).unwrap_or(u32::MAX - 1).saturating_add(1)
}

fn text<'a>(node: SyntaxNode<'_>, src: &'a [u8]) -> &'a str {
    src.get(node.byte_range())
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(src: &str) -> Outline {
        Rust.outline(src).unwrap()
    }

    fn find<'a>(o: &'a Outline, name: &str) -> &'a Symbol {
        o.symbols
            .iter()
            .find(|s| s.names.iter().any(|n| n == name))
            .unwrap_or_else(|| panic!("no symbol {name} in {o:#?}"))
    }

    #[test]
    fn kinds() {
        let o = outline(
            r#"
struct S;
union U { a: u32 }
enum E { A }
trait T { fn req(&self); type Out; }
impl T for S { fn req(&self) {} type Out = (); }
fn free() {}
const C: u32 = 1;
static ST: u32 = 2;
type Alias = u32;
macro_rules! mac { () => {} }
mod m { fn inner() {} }
#[test]
fn t() {}
#[tokio::test]
async fn at() {}
#[cfg(test)]
fn not_a_test() {}
"#,
        );
        let k = |n| find(&o, n).kind;
        assert_eq!(k("S"), NodeKind::Struct);
        assert_eq!(k("U"), NodeKind::Struct);
        assert_eq!(k("E"), NodeKind::Enum);
        assert_eq!(k("A"), NodeKind::Variant);
        assert_eq!(k("T"), NodeKind::Trait);
        assert_eq!(k("T for S"), NodeKind::Impl);
        assert_eq!(k("req"), NodeKind::Method);
        assert_eq!(k("Out"), NodeKind::Type);
        assert_eq!(k("free"), NodeKind::Function);
        assert_eq!(k("C"), NodeKind::Const);
        assert_eq!(k("ST"), NodeKind::Const);
        assert_eq!(k("Alias"), NodeKind::Type);
        assert_eq!(k("mac"), NodeKind::Macro);
        assert_eq!(k("m"), NodeKind::Module);
        assert_eq!(k("inner"), NodeKind::Function);
        assert_eq!(k("t"), NodeKind::Test);
        assert_eq!(k("at"), NodeKind::Test);
        assert_eq!(k("not_a_test"), NodeKind::Function);
        let reqs = o.symbols.iter().filter(|s| s.names == ["req"]).count();
        assert_eq!(reqs, 2, "the trait's and the impl's");
    }

    #[test]
    fn head_span_signature_and_doc() {
        let src = "\
/// Makes a thing.
///
/// Twice.
#[inline]
// plain
pub fn make<T: Clone>(
    a: T,
) -> (T, T)
where
    T: Copy,
{
    (a, a)
}
";
        let o = outline(src);
        let s = find(&o, "make");
        assert_eq!(s.head, Span { start: 1, end: 6 });
        assert_eq!(s.span, Span { start: 6, end: 13 });
        assert_eq!(
            s.signature.as_deref(),
            Some("pub fn make<T: Clone>(\n    a: T,\n) -> (T, T)\nwhere\n    T: Copy,")
        );
        assert_eq!(s.doc.as_deref(), Some("Makes a thing.\n\nTwice."));
    }

    #[test]
    fn method_signature_loses_the_impl_indent() {
        let o = outline("impl X {\n    fn a(\n        &self,\n    ) {}\n}\n");
        assert_eq!(
            find(&o, "a").signature.as_deref(),
            Some("fn a(\n    &self,\n)")
        );
        assert_eq!(find(&o, "X").signature.as_deref(), Some("impl X"));
    }

    #[test]
    fn bodiless_items_keep_their_text() {
        let o = outline(
            "pub const MAX: usize = 40;\nstruct P(u32, u32);\ntrait T { fn f(&self) -> u8; }\nmacro_rules! m { () => {} }\nmod decl;\n",
        );
        assert_eq!(
            find(&o, "MAX").signature.as_deref(),
            Some("pub const MAX: usize = 40")
        );
        assert_eq!(
            find(&o, "P").signature.as_deref(),
            Some("struct P(u32, u32)")
        );
        assert_eq!(
            find(&o, "f").signature.as_deref(),
            Some("fn f(&self) -> u8")
        );
        assert_eq!(find(&o, "m").signature.as_deref(), Some("macro_rules! m"));
        assert_eq!(find(&o, "decl").signature.as_deref(), Some("mod decl"));
    }

    #[test]
    fn impl_names_cover_trait_and_generic_forms() {
        let o = outline("impl<S: Store> NoteService<S> {}\nimpl fmt::Display for NotesError {}\n");
        assert_eq!(o.symbols[0].names, ["NoteService<S>"]);
        assert_eq!(o.symbols[0].head, Span { start: 1, end: 1 });
        assert_eq!(
            o.symbols[1].names,
            ["fmt::Display for NotesError", "NotesError"]
        );
    }

    #[test]
    fn block_docs_and_inner_docs() {
        let o = outline(
            "//! The crate.\n//! Second line.\n\n/**\n * Block doc.\n */\nfn b() {}\nmod m {\n    //! Inside m.\n}\n/***/\nfn c() {}\n",
        );
        assert_eq!(o.file_doc.as_deref(), Some("The crate.\nSecond line."));
        assert_eq!(find(&o, "b").doc.as_deref(), Some("Block doc."));
        assert_eq!(find(&o, "m").doc.as_deref(), Some("Inside m."));
        assert_eq!(find(&o, "c").doc, None);
    }

    #[test]
    fn broken_and_truncated_source_does_not_panic() {
        let full = "/// Doc.\npub struct A { x: u32 }\nimpl A {\n    pub fn get(&self) -> u32 { self.x }\n}\nfn after() { let s = \"é\"; }\n";
        for cut in 0..=full.len() {
            if full.is_char_boundary(cut) {
                let _ = Rust.outline(&full[..cut]).unwrap();
            }
        }
        let o = outline("fn ok() {}\nfn broken( {\nstruct Still;\n");
        assert_eq!(find(&o, "ok").kind, NodeKind::Function);
        let _ = Rust.outline("fn x() { ((((((((((((((((((((((((((( }");
        let deep = format!("fn d() {{ {} }}", "{".repeat(50_000));
        let _ = Rust.outline(&deep).unwrap();
    }

    #[test]
    fn long_const_values_are_left_out_of_the_signature() {
        let o = outline(
            "pub(crate) static TABLE: [u8; 3] = [\n    1,\n    2,\n    3,\n];\nconst LONG: &str = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\";\n",
        );
        assert_eq!(
            find(&o, "TABLE").signature.as_deref(),
            Some("pub(crate) static TABLE: [u8; 3]")
        );
        assert_eq!(
            find(&o, "LONG").signature.as_deref(),
            Some("const LONG: &str")
        );
    }

    #[test]
    fn doc_attributes_count_as_docs() {
        let o = outline(
            "#![doc = \"Crate doc.\"]\n#![doc = include_str!(\"../README.md\")]\n#[doc = \"Hello\"]\n/// World\nfn attrdoc() {}\n",
        );
        assert_eq!(o.file_doc.as_deref(), Some("Crate doc."));
        assert_eq!(find(&o, "attrdoc").doc.as_deref(), Some("Hello\nWorld"));
    }

    #[test]
    fn comments_on_attribute_lines_and_licence_headers() {
        let o = outline(
            "// Licence header.\n\n/// Regression.\n#[test] // see #12\nfn regression() {}\n",
        );
        let s = find(&o, "regression");
        assert_eq!(s.kind, NodeKind::Test);
        assert_eq!(s.doc.as_deref(), Some("Regression."));
        assert_eq!(s.head, Span { start: 3, end: 5 });

        let o = outline("//! Crate doc.\n// note\npub mod app;\n");
        assert_eq!(find(&o, "app").head, Span { start: 2, end: 3 });
        let o = outline("//! Crate doc.\npub mod app;\n");
        assert_eq!(find(&o, "app").head, Span { start: 2, end: 2 });
    }

    #[test]
    fn doc_attribute_escapes() {
        let o = outline("#[doc = \"Returns \\\"ok\\\".\\tTab \\\\ \\u{e9}\\n2nd\"]\nfn f() {}\n");
        assert_eq!(
            find(&o, "f").doc.as_deref(),
            Some("Returns \"ok\".\tTab \\ \u{e9}\n2nd")
        );
    }

    #[test]
    fn many_items_outline_in_linear_time() {
        let mut src = String::new();
        for i in 0..20_000 {
            src.push_str(&format!("/// Doc {i}.\n#[inline]\nfn f{i}() {{}}\n"));
        }
        let start = std::time::Instant::now();
        let o = outline(&src);
        assert_eq!(o.symbols.len(), 20_000);
        assert_eq!(o.symbols[19_999].doc.as_deref(), Some("Doc 19999."));
        // Quadratic sibling scans took minutes here; linear takes well under a second.
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn spans_are_well_formed() {
        let o = outline("fn a() {}\n\nfn b() {\n}\n");
        for s in &o.symbols {
            assert!(1 <= s.span.start && s.span.start <= s.span.end);
            assert!(s.head.start <= s.head.end);
        }
        assert_eq!(find(&o, "b").span, Span { start: 3, end: 4 });
    }
}
