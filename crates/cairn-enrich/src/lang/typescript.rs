//! TypeScript and JavaScript, read with tree-sitter-typescript.
//!
//! Classes become [`NodeKind::Struct`], interfaces [`NodeKind::Trait`], type
//! aliases [`NodeKind::Type`], enums [`NodeKind::Enum`] with their members as
//! [`NodeKind::Variant`], namespaces [`NodeKind::Module`], methods and
//! constructors [`NodeKind::Method`], functions (and variables bound to a
//! function expression) [`NodeKind::Function`], and a function named `test`,
//! `test_x` or `testX` [`NodeKind::Test`]. A signature starts at `export` or a
//! decorator and stops before the body; a doc is the JSDoc comment above.
//!
//! JavaScript is read with the same grammars: TypeScript's, or TSX's when the
//! source only parses as TSX (JSX).

use cairn_core::{NodeKind, Span};
use tree_sitter::{Node as SyntaxNode, Parser, Tree};

use super::{Language, Outline, OutlineError, Symbol};

/// TypeScript and JavaScript source files.
#[derive(Debug, Clone, Copy, Default)]
pub struct TypeScript;

impl Language for TypeScript {
    fn name(&self) -> &'static str {
        "typescript"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"]
    }

    fn outline(&self, source: &str) -> Result<Outline, OutlineError> {
        let tree = parse(source, self.name())?;
        let root = tree.root_node();
        let src = source.as_bytes();

        let mut symbols = Vec::new();
        // An explicit stack, so deeply nested or broken input cannot overflow
        // the call stack. Each node's children are listed once, and an item's
        // leading comment is read from that list.
        let mut stack = vec![root];
        let mut siblings = Vec::new();
        while let Some(parent) = stack.pop() {
            siblings.clear();
            let mut cursor = parent.walk();
            siblings.extend(parent.children(&mut cursor));
            if !matches!(parent.kind(), "export_statement" | "ambient_declaration") {
                for (j, &child) in siblings.iter().enumerate() {
                    let before = &siblings[..j];
                    // `export`, `declare` and `export declare` wrappers are
                    // read through here, which knows the comment above them.
                    let mut inner = child;
                    while let Some(next) = wrapped(inner) {
                        inner = next;
                    }
                    symbols.extend(symbols_of(inner, child, before, src));
                }
            }
            for &child in siblings.iter().rev() {
                if child.child_count() > 0 {
                    stack.push(child);
                }
            }
        }
        symbols.sort_by_key(|s| (s.span.start, std::cmp::Reverse(s.span.end)));

        Ok(Outline {
            symbols,
            file_doc: None,
        })
    }
}

/// The declaration inside an `export` or `declare` wrapper.
fn wrapped(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    match node.kind() {
        "export_statement" => node.child_by_field_name("declaration"),
        "ambient_declaration" => {
            let mut cursor = node.walk();
            node.named_children(&mut cursor).next()
        }
        _ => None,
    }
}

/// Parses with the TypeScript grammar, or the TSX one when only that reads the
/// source without errors.
fn parse(source: &str, name: &'static str) -> Result<Tree, OutlineError> {
    let mut best: Option<(usize, Tree)> = None;
    for language in [
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        tree_sitter_typescript::LANGUAGE_TSX,
    ] {
        let mut parser = Parser::new();
        parser
            .set_language(&language.into())
            .map_err(|_| OutlineError::Parser(name))?;
        let tree = parser
            .parse(source, None)
            .ok_or(OutlineError::NoTree(name))?;
        let errors = error_count(&tree);
        if best.as_ref().is_none_or(|(n, _)| errors < *n) {
            best = Some((errors, tree));
        }
        if errors == 0 {
            break;
        }
    }
    best.map(|b| b.1).ok_or(OutlineError::NoTree(name))
}

/// The number of `ERROR` and missing nodes in a tree; 0 when it is clean.
fn error_count(tree: &Tree) -> usize {
    if !tree.root_node().has_error() {
        return 0;
    }
    let mut cursor = tree.walk();
    let mut count = 0;
    loop {
        let node = cursor.node();
        if node.is_error() || node.is_missing() {
            count += 1;
        }
        if node.has_error() && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return count;
            }
        }
    }
}

/// The symbols one statement or member defines. `outer` is `inner` or the
/// `export` statement around it; `before` holds `outer`'s preceding siblings.
fn symbols_of(
    inner: SyntaxNode<'_>,
    outer: SyntaxNode<'_>,
    before: &[SyntaxNode<'_>],
    src: &[u8],
) -> Vec<Symbol> {
    let kind = match inner.kind() {
        "class_declaration" | "abstract_class_declaration" | "class" => NodeKind::Struct,
        "interface_declaration" => NodeKind::Trait,
        "type_alias_declaration" => NodeKind::Type,
        "enum_declaration" => NodeKind::Enum,
        "internal_module" | "module" => NodeKind::Module,
        "function_declaration"
        | "generator_function_declaration"
        | "function_signature"
        | "function_expression" => NodeKind::Function,
        "method_signature" if inner.parent().is_some_and(|p| p.kind() == "object_type") => {
            return Vec::new();
        }
        "method_definition" | "method_signature" | "abstract_method_signature" => NodeKind::Method,
        "public_field_definition" => {
            if is_function(inner.child_by_field_name("value")) {
                NodeKind::Method
            } else {
                return Vec::new();
            }
        }
        "enum_body" => return variants(inner, src),
        "lexical_declaration" | "variable_declaration" => {
            return declarators(inner, outer, before, src);
        }
        _ => return Vec::new(),
    };
    let Some(name) = inner
        .child_by_field_name("name")
        .and_then(|n| name_of(n, src))
    else {
        return Vec::new();
    };
    let kind = if kind == NodeKind::Function && is_test_name(&name) {
        NodeKind::Test
    } else {
        kind
    };
    vec![build(kind, name, inner, outer, outer, before, src)]
}

/// `const f = () => ..` and `const f = function () {..}` are functions;
/// other top-level `const` and `let` are constants.
fn declarators(
    decl: SyntaxNode<'_>,
    outer: SyntaxNode<'_>,
    before: &[SyntaxNode<'_>],
    src: &[u8],
) -> Vec<Symbol> {
    // Variables local to a function body are not definitions of the file.
    if decl.parent().is_some_and(|p| p.kind() == "statement_block") {
        return Vec::new();
    }
    let mut cursor = decl.walk();
    let mut out = Vec::new();
    for (i, d) in decl
        .children(&mut cursor)
        .filter(|c| c.kind() == "variable_declarator")
        .enumerate()
    {
        let Some(name) = d.child_by_field_name("name") else {
            continue;
        };
        if name.kind() != "identifier" {
            continue;
        }
        let name = text(name, src).to_owned();
        let value = d.child_by_field_name("value");
        let mut top = decl.parent();
        while top.is_some_and(|p| matches!(p.kind(), "export_statement" | "ambient_declaration")) {
            top = top.and_then(|p| p.parent());
        }
        let top_level = top.is_some_and(|p| p.kind() == "program");
        let kind = if is_function(value) {
            if is_test_name(&name) {
                NodeKind::Test
            } else {
                NodeKind::Function
            }
        } else if top_level {
            NodeKind::Const
        } else {
            continue;
        };
        // The first declarator of a statement owns the `export const` prefix.
        // Later declarators of a statement stand alone: no prefix, no comment.
        let sym = if i == 0 {
            build(kind, name, d, outer, outer, before, src)
        } else {
            build(kind, name, d, d, d, &[], src)
        };
        out.push(sym);
    }
    out
}

/// The members of an enum body.
fn variants(body: SyntaxNode<'_>, src: &[u8]) -> Vec<Symbol> {
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .filter_map(|m| {
            let name = match m.kind() {
                "property_identifier" | "string" | "computed_property_name" => m,
                "enum_assignment" => m.child_by_field_name("name")?,
                _ => return None,
            };
            let name = name_of(name, src)?;
            let span = span_of(m);
            Some(Symbol {
                kind: NodeKind::Variant,
                names: vec![name],
                head: span,
                span,
                signature: Some(text(m, src).trim().to_owned()),
                doc: None,
            })
        })
        .collect()
}

/// A [`Symbol`] for `inner`. `outer` is the `export` or declaration statement
/// whose span and leading comment count; the signature starts at `from`.
fn build(
    kind: NodeKind,
    name: String,
    inner: SyntaxNode<'_>,
    outer: SyntaxNode<'_>,
    from: SyntaxNode<'_>,
    before: &[SyntaxNode<'_>],
    src: &[u8],
) -> Symbol {
    let span = span_of(outer);
    let leading = leading_doc(outer, before, src);
    let name_line = inner
        .child_by_field_name("name")
        .map_or(span.start, |n| line(n.start_position().row))
        .max(span.start);
    let head = Span {
        start: leading.as_ref().map_or(span.start, |l| l.1).min(span.start),
        end: name_line,
    };
    Symbol {
        kind,
        names: vec![name],
        head,
        span,
        signature: signature(inner, from, src),
        doc: leading.map(|l| l.0),
    }
}

/// Whether a node is a function or arrow function expression.
fn is_function(node: Option<SyntaxNode<'_>>) -> bool {
    node.is_some_and(|n| {
        matches!(
            n.kind(),
            "arrow_function" | "function_expression" | "function" | "generator_function"
        )
    })
}

/// A member or declaration name without quotes.
fn name_of(node: SyntaxNode<'_>, src: &[u8]) -> Option<String> {
    let t = text(node, src).trim();
    let t = t.trim_matches(['"', '\'', '`']);
    (!t.is_empty()).then(|| t.to_owned())
}

/// `test`, `test_x`, `testX`.
fn is_test_name(name: &str) -> bool {
    name.strip_prefix("test").is_some_and(|rest| {
        rest.is_empty() || rest.starts_with('_') || rest.starts_with(|c: char| c.is_uppercase())
    })
}

/// The JSDoc comment (`/** .. */`) directly above `item`, cleaned, with its
/// first line. A plain comment or a blank line in between ends the search.
fn leading_doc(
    item: SyntaxNode<'_>,
    before: &[SyntaxNode<'_>],
    src: &[u8],
) -> Option<(String, u32)> {
    let c = before.last().filter(|c| c.kind() == "comment")?;
    let raw = text(*c, src);
    if !raw.starts_with("/**")
        || raw.len() < 5
        || c.end_position().row + 1 < item.start_position().row
    {
        return None;
    }
    // A comment that ends the previous statement's line is that statement's.
    let trailing = before
        .len()
        .checked_sub(2)
        .and_then(|i| before.get(i))
        .is_some_and(|p| p.end_position().row == c.start_position().row);
    if trailing {
        return None;
    }
    let doc = clean_jsdoc(raw);
    (!doc.is_empty()).then(|| (doc, line(c.start_position().row)))
}

/// A JSDoc comment without `/**`, `*/` and the leading `*` of each line.
fn clean_jsdoc(raw: &str) -> String {
    let body = raw
        .trim_start_matches("/**")
        .trim_end_matches("*/")
        .trim_end_matches('*');
    let lines: Vec<&str> = body
        .lines()
        .map(|l| {
            let l = l.trim();
            let l = if l.starts_with("**") {
                l
            } else {
                l.strip_prefix('*').unwrap_or(l)
            };
            l.strip_prefix(' ').unwrap_or(l).trim_end()
        })
        .collect();
    lines.join("\n").trim_matches('\n').trim().to_owned()
}

/// The text from `from` to the start of the body (or the whole of a
/// declaration without one), without a trailing `;`, `=>`, `=` or `{`.
fn signature(inner: SyntaxNode<'_>, from: SyntaxNode<'_>, src: &[u8]) -> Option<String> {
    let start = from.start_byte();
    let body = inner.child_by_field_name("body").filter(|b| {
        matches!(
            b.kind(),
            "statement_block" | "class_body" | "interface_body" | "enum_body" | "object_type"
        )
    });
    let end = if let Some(b) = body {
        b.start_byte()
    } else if let Some(v) = inner.child_by_field_name("value") {
        // `const f = (a) => body`: up to the arrow function's body; a constant
        // keeps a short one-line value.
        match v.kind() {
            "arrow_function" | "function_expression" | "function" => v
                .child_by_field_name("body")
                .map_or(v.end_byte(), |b| b.start_byte()),
            _ if v.start_position().row == v.end_position().row && v.byte_range().len() <= 60 => {
                v.end_byte()
            }
            _ => v.start_byte(),
        }
    } else {
        inner.end_byte()
    };
    let raw = String::from_utf8_lossy(src.get(start..end.max(start))?);
    let raw = raw.trim_end();
    let raw = raw.trim_end_matches(';').trim_end();
    let raw = raw.strip_suffix("=>").unwrap_or(raw).trim_end();
    let raw = raw.strip_suffix('=').unwrap_or(raw).trim_end();
    if raw.is_empty() {
        return None;
    }
    let indent = from.start_position().column;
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
    let end = node.end_position();
    let row = if end.column == 0 && end.row > node.start_position().row {
        end.row - 1
    } else {
        end.row
    };
    Span {
        start,
        end: line(row).max(start),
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
        TypeScript.outline(src).unwrap()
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
export interface Shape { area(): number; name: string }
export abstract class Base implements Shape {
  constructor(public name: string) {}
  abstract area(): number;
  describe(): string { return ""; }
}
type Id = string;
enum Color { Red, Green = "g" }
namespace N { export function inner() {} }
export function free(a: number): number { return a; }
function testIt() {}
const arrow = (x: number): number => x * 2;
export const LIMIT = 10;
const fn = function () {};
export default class {}
"#,
        );
        let kind = |n: &str| find(&o, n).kind;
        assert_eq!(kind("Shape"), NodeKind::Trait);
        assert_eq!(kind("Base"), NodeKind::Struct);
        assert_eq!(kind("constructor"), NodeKind::Method);
        assert_eq!(kind("area"), NodeKind::Method);
        assert_eq!(kind("describe"), NodeKind::Method);
        assert_eq!(kind("Id"), NodeKind::Type);
        assert_eq!(kind("Color"), NodeKind::Enum);
        assert_eq!(kind("Red"), NodeKind::Variant);
        assert_eq!(kind("Green"), NodeKind::Variant);
        assert_eq!(kind("N"), NodeKind::Module);
        assert_eq!(kind("inner"), NodeKind::Function);
        assert_eq!(kind("free"), NodeKind::Function);
        assert_eq!(kind("testIt"), NodeKind::Test);
        assert_eq!(kind("arrow"), NodeKind::Function);
        assert_eq!(kind("LIMIT"), NodeKind::Const);
        assert_eq!(kind("fn"), NodeKind::Function);
    }

    #[test]
    fn signatures_and_spans() {
        let o = outline(
            "export abstract class Base implements Shape {\n  m(): void {}\n}\nexport const f = async (a: number): Promise<void> => {\n  await a;\n};\nexport const K = 5;\n",
        );
        let base = find(&o, "Base");
        assert_eq!(
            base.signature.as_deref(),
            Some("export abstract class Base implements Shape")
        );
        assert_eq!(base.span, Span { start: 1, end: 3 });
        assert_eq!(
            find(&o, "f").signature.as_deref(),
            Some("export const f = async (a: number): Promise<void>")
        );
        assert_eq!(find(&o, "f").span, Span { start: 4, end: 6 });
        assert_eq!(
            find(&o, "K").signature.as_deref(),
            Some("export const K = 5")
        );
    }

    #[test]
    fn jsdoc_is_the_doc_and_part_of_the_head() {
        let o = outline(
            "/**\n * Adds.\n *\n * @param a first\n */\nexport function add(a: number) {}\n\n// plain\nfunction g() {}\n\n/** Not adjacent. */\n\nfunction h() {}\n",
        );
        let add = find(&o, "add");
        assert_eq!(add.doc.as_deref(), Some("Adds.\n\n@param a first"));
        assert_eq!(add.head, Span { start: 1, end: 6 });
        assert_eq!(find(&o, "g").doc, None);
        assert_eq!(find(&o, "h").doc, None);
    }

    #[test]
    fn decorators_and_jsx_and_javascript() {
        let o = outline(
            "@Component({})\nexport class A {\n  @Input() x = 1;\n  @HostListener('x')\n  on() {}\n}\n",
        );
        assert!(
            find(&o, "A")
                .signature
                .as_deref()
                .unwrap()
                .starts_with("@Component")
        );
        assert_eq!(find(&o, "on").kind, NodeKind::Method);
        let o = outline("export function App() {\n  return <div className=\"a\">hi</div>;\n}\n");
        assert_eq!(find(&o, "App").kind, NodeKind::Function);
        let o = outline(
            "class A {\n  #p = 1;\n  static s() {}\n  get v() { return 1; }\n}\nmodule.exports = { A };\n",
        );
        assert_eq!(find(&o, "s").kind, NodeKind::Method);
        assert_eq!(find(&o, "v").kind, NodeKind::Method);
    }

    #[test]
    fn ambient_declarations_and_local_names() {
        let o = outline(
            "/** Parses. */\nexport declare function parse(x: string): number;\nexport declare const VERSION: string;\ndeclare class K { m(): void }\n/**/\nfunction p() {}\n/** The limit. */\nexport const A = 1, B = 2;\nfunction outer(cb: { done(): void }) {\n  const local = () => 1;\n}\n",
        );
        let parse = find(&o, "parse");
        assert_eq!(parse.doc.as_deref(), Some("Parses."));
        assert_eq!(
            parse.signature.as_deref(),
            Some("export declare function parse(x: string): number")
        );
        assert_eq!(parse.head.start, 1);
        assert_eq!(find(&o, "K").signature.as_deref(), Some("declare class K"));
        assert_eq!(find(&o, "VERSION").kind, NodeKind::Const);
        assert_eq!(find(&o, "p").doc, None);
        assert_eq!(find(&o, "A").doc.as_deref(), Some("The limit."));
        assert_eq!(find(&o, "B").doc, None);
        assert_eq!(find(&o, "B").head, find(&o, "B").span);
        let names: Vec<_> = o.symbols.iter().flat_map(|s| s.names.clone()).collect();
        assert!(!names.contains(&"local".to_owned()) && !names.contains(&"done".to_owned()));
    }

    #[test]
    fn jsx_with_a_syntax_error_is_still_read_as_tsx() {
        let o = outline(
            "const x = ;\nexport function App() {\n  return <div className=\"a\">hi</div>;\n}\nexport function B() {}\n",
        );
        assert_eq!(find(&o, "App").kind, NodeKind::Function);
        assert_eq!(find(&o, "B").kind, NodeKind::Function);
    }

    #[test]
    fn broken_source_does_not_panic() {
        for src in [
            "",
            "function (",
            "class",
            "@",
            "export",
            "interface {",
            "/** unterminated",
            "const = =>",
        ] {
            let _ = outline(src);
        }
        let _ = outline(&"(".repeat(5000));
        let _ = outline(&"{".repeat(5000));
        let _ = outline(&"function f() {".repeat(300));
    }
}
