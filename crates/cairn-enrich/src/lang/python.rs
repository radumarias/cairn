//! Python, read with tree-sitter-python.
//!
//! Classes become [`NodeKind::Struct`], functions inside a class
//! [`NodeKind::Method`], other functions [`NodeKind::Function`], and a function
//! or method named `test`, `test_*` or `testX` [`NodeKind::Test`] when it is a
//! module-level function (the file is not known here) or a method of a test
//! class (`TestX`, `XTests`, or a subclass of a `TestCase`). A signature keeps the
//! decorators; a doc is the definition's docstring.

use cairn_core::{NodeKind, Span};
use tree_sitter::{Node as SyntaxNode, Parser};

use super::{Language, Outline, OutlineError, Symbol};

/// Python source files.
#[derive(Debug, Clone, Copy, Default)]
pub struct Python;

/// Where a definition sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Module,
    /// A class body; whether the class is named like a test class (`Test*`).
    Class(bool),
    Function,
}

impl Language for Python {
    fn name(&self) -> &'static str {
        "python"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["py", "pyi"]
    }

    fn outline(&self, source: &str) -> Result<Outline, OutlineError> {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_python::LANGUAGE.into())
            .map_err(|_| OutlineError::Parser(self.name()))?;
        let tree = parser
            .parse(source, None)
            .ok_or(OutlineError::NoTree(self.name()))?;
        let root = tree.root_node();
        let src = source.as_bytes();

        let mut symbols = Vec::new();
        // An explicit stack, so deeply nested or broken input cannot overflow
        // the call stack. Definitions inside `if`, `try` and `ERROR` nodes are
        // found because every node is descended into.
        let mut stack = vec![(root, Scope::Module)];
        while let Some((node, scope)) = stack.pop() {
            let mut cursor = node.walk();
            let children: Vec<_> = node.children(&mut cursor).collect();
            for &child in children.iter().rev() {
                let (def, outer) = match child.kind() {
                    "decorated_definition" => match child.child_by_field_name("definition") {
                        Some(def) => (def, child),
                        None => continue,
                    },
                    _ => (child, child),
                };
                let inner_scope = match def.kind() {
                    "class_definition" => Scope::Class(is_test_class(def, src)),
                    "function_definition" => Scope::Function,
                    _ => scope,
                };
                if let Some(symbol) = symbol(def, outer, scope, src) {
                    symbols.push(symbol);
                }
                // A decorated definition is visited through its definition, so
                // its decorators (which hold expressions only) are skipped.
                if outer.id() != def.id() {
                    stack.push((def, inner_scope));
                } else if child.child_count() > 0 {
                    stack.push((child, inner_scope));
                }
            }
        }
        // The module docstring is a graph node of its own, on its own line,
        // that no definition owns: a nameless module symbol takes it.
        let file_doc = docstring(root, src);
        if let Some((doc, span)) = &file_doc {
            symbols.push(Symbol {
                kind: NodeKind::Module,
                names: Vec::new(),
                head: *span,
                span: *span,
                signature: None,
                doc: Some(doc.clone()),
            });
        }
        symbols.sort_by_key(|s| (s.span.start, std::cmp::Reverse(s.span.end)));

        Ok(Outline {
            symbols,
            file_doc: file_doc.map(|d| d.0),
        })
    }
}

/// The symbol for a `class` or `def`. `outer` is the definition or the
/// `decorated_definition` around it.
fn symbol(def: SyntaxNode<'_>, outer: SyntaxNode<'_>, scope: Scope, src: &[u8]) -> Option<Symbol> {
    let is_class = match def.kind() {
        "class_definition" => true,
        "function_definition" => false,
        _ => return None,
    };
    let name = text(def.child_by_field_name("name")?, src).to_owned();
    if name.is_empty() {
        return None;
    }
    let kind = if is_class {
        NodeKind::Struct
    } else if is_test_name(&name) && matches!(scope, Scope::Module | Scope::Class(true)) {
        NodeKind::Test
    } else if matches!(scope, Scope::Class(_)) {
        NodeKind::Method
    } else {
        NodeKind::Function
    };

    let span = span_of(def);
    let name_line = line(def.child_by_field_name("name")?.start_position().row).max(span.start);
    let docstring = def
        .child_by_field_name("body")
        .and_then(|b| docstring(b, src));
    // graphify makes a node of each docstring, on the docstring's own line, and
    // it describes this definition: the head reaches down to it.
    let head = Span {
        start: line(outer.start_position().row).min(span.start),
        end: docstring
            .as_ref()
            .map_or(name_line, |d| d.1.end.max(name_line)),
    };
    Some(Symbol {
        kind,
        names: vec![name],
        head,
        span,
        signature: signature(def, outer, src),
        doc: docstring.map(|d| d.0),
    })
}

/// A class pytest or unittest collects: `TestX`, `XTest`, `XTests`, or one that
/// inherits from something named `TestCase`.
fn is_test_class(class: SyntaxNode<'_>, src: &[u8]) -> bool {
    let name = class
        .child_by_field_name("name")
        .map_or("", |n| text(n, src));
    let by_name = name.strip_prefix("Test").is_some_and(|rest| {
        rest.is_empty() || rest.starts_with(|c: char| c.is_uppercase() || c == '_')
    }) || name.ends_with("Test")
        || name.ends_with("Tests");
    by_name
        || class
            .child_by_field_name("superclasses")
            .is_some_and(|b| text(b, src).contains("TestCase"))
}

/// `test_x`, `test`, `testX`: what pytest and unittest collect.
fn is_test_name(name: &str) -> bool {
    name.strip_prefix("test").is_some_and(|rest| {
        rest.is_empty() || rest.starts_with('_') || rest.starts_with(|c: char| c.is_uppercase())
    })
}

/// The decorators and the `def` or `class` line(s) up to the colon.
fn signature(def: SyntaxNode<'_>, outer: SyntaxNode<'_>, src: &[u8]) -> Option<String> {
    let start = outer.start_byte();
    // Up to the last node before the body that is not a comment, so a comment
    // after the colon stays out.
    let end = {
        let mut cursor = def.walk();
        let body = def.child_by_field_name("body").map(|b| b.id());
        def.children(&mut cursor)
            .take_while(|c| Some(c.id()) != body)
            .filter(|c| c.kind() != "comment")
            .last()
            .map_or(def.end_byte(), |c| c.end_byte())
    };
    let raw = String::from_utf8_lossy(src.get(start..end)?);
    let raw = raw.trim_end().trim_end_matches(':').trim_end();
    if raw.is_empty() {
        return None;
    }
    let indent = outer.start_position().column;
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

/// The docstring of a module or of a definition's `block` and its lines: the
/// first statement (comments aside), when that is a plain string. The text is
/// the source's, escape sequences included.
fn docstring(container: SyntaxNode<'_>, src: &[u8]) -> Option<(String, Span)> {
    let mut cursor = container.walk();
    let first = container
        .named_children(&mut cursor)
        .find(|n| n.kind() != "comment")?;
    if first.kind() != "expression_statement" {
        return None;
    }
    let string = first.named_child(0).filter(|s| s.kind() == "string")?;
    let raw = text(string, src);
    let quote = raw.find(['"', '\''])?;
    // Byte and f-strings are not docstrings.
    if raw[..quote]
        .chars()
        .any(|c| matches!(c, 'b' | 'B' | 'f' | 'F'))
    {
        return None;
    }
    let body = &raw[quote..];
    let inner = ["\"\"\"", "'''"]
        .iter()
        .find_map(|q| body.strip_prefix(q).and_then(|b| b.strip_suffix(q)))
        .or_else(|| {
            let q = &body[..1];
            body.strip_prefix(q)?.strip_suffix(q)
        })?;
    let doc = clean_doc(inner);
    (!doc.is_empty()).then(|| (doc, span_of(first)))
}

/// A docstring as `inspect.cleandoc` shows it: the common indent of the lines
/// after the first removed, blank lines at both ends dropped.
fn clean_doc(raw: &str) -> String {
    let mut lines = raw.lines();
    let first = lines.next().unwrap_or("").trim();
    let rest: Vec<&str> = lines.collect();
    let indent = rest
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.chars().take_while(|c| c.is_whitespace()).count())
        .min()
        .unwrap_or(0);
    let mut out = vec![first];
    out.extend(rest.iter().map(|l| {
        l.char_indices()
            .nth(indent)
            .map_or("", |(i, _)| &l[i..])
            .trim_end()
    }));
    out.join("\n").trim_matches('\n').trim().to_owned()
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
        Python.outline(src).unwrap()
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
class A:
    def m(self): ...
    class Inner:
        def deep(self): ...

def free():
    def local(): ...

def test_it(): ...

class TestX:
    def test_m(self): ...

async def go(): ...

if True:
    def conditional(): ...
"#,
        );
        let kind = |n: &str| find(&o, n).kind;
        assert_eq!(kind("A"), NodeKind::Struct);
        assert_eq!(kind("m"), NodeKind::Method);
        assert_eq!(kind("Inner"), NodeKind::Struct);
        assert_eq!(kind("deep"), NodeKind::Method);
        assert_eq!(kind("free"), NodeKind::Function);
        assert_eq!(kind("local"), NodeKind::Function);
        assert_eq!(kind("test_it"), NodeKind::Test);
        assert_eq!(kind("test_m"), NodeKind::Test);
        assert_eq!(kind("go"), NodeKind::Function);
        assert_eq!(kind("conditional"), NodeKind::Function);
        assert_eq!(find(&o, "go").signature.as_deref(), Some("async def go()"));
    }

    #[test]
    fn decorators_are_in_the_signature_and_the_head() {
        let o = outline(
            "import x\n\n@dataclass\n@x.y(1)\nclass Item:\n    a: int\n\n    @property\n    def v(self) -> int:\n        return 1\n",
        );
        let item = find(&o, "Item");
        assert_eq!(
            item.signature.as_deref(),
            Some("@dataclass\n@x.y(1)\nclass Item")
        );
        assert_eq!(item.head, Span { start: 3, end: 5 });
        assert_eq!(item.span, Span { start: 5, end: 10 });
        let v = find(&o, "v");
        assert_eq!(
            v.signature.as_deref(),
            Some("@property\ndef v(self) -> int")
        );
        assert_eq!(v.head, Span { start: 8, end: 9 });
    }

    #[test]
    fn docstrings() {
        let o = outline(
            "\"\"\"Module doc.\"\"\"\n\nclass A:\n    \"\"\"First line.\n\n    More text.\n    \"\"\"\n\ndef f():\n    'single'\n\ndef g():\n    x = 1\n    \"\"\"not a docstring\"\"\"\n\ndef h():\n    b'bytes'\n",
        );
        assert_eq!(o.file_doc.as_deref(), Some("Module doc."));
        assert_eq!(
            find(&o, "A").doc.as_deref(),
            Some("First line.\n\nMore text.")
        );
        assert_eq!(find(&o, "f").doc.as_deref(), Some("single"));
        assert_eq!(find(&o, "g").doc, None);
        assert_eq!(find(&o, "h").doc, None);
    }

    #[test]
    fn multiline_signature_is_dedented() {
        let o = outline(
            "class A:\n    def m(\n        self,\n        x: int = 1,\n    ) -> None:\n        pass\n",
        );
        assert_eq!(
            find(&o, "m").signature.as_deref(),
            Some("def m(\n    self,\n    x: int = 1,\n) -> None")
        );
    }

    #[test]
    fn decorated_classes_and_methods_keep_their_scope() {
        let o = outline(
            "@dataclass\nclass Item:\n    def total(self): ...\n\n    @staticmethod\n    def f():\n        def inner(): ...\n\nclass Client:\n    def test_connection(self): ...\n",
        );
        assert_eq!(find(&o, "total").kind, NodeKind::Method);
        assert_eq!(find(&o, "f").kind, NodeKind::Method);
        assert_eq!(find(&o, "inner").kind, NodeKind::Function);
        // Not a test: a method of a class that is not a test class.
        assert_eq!(find(&o, "test_connection").kind, NodeKind::Method);
        let o = outline(
            "class FooTests:\n    def test_a(self): ...\nclass P(unittest.TestCase):\n    def test_b(self): ...\nclass Testimonial:\n    def test_c(self): ...\n",
        );
        assert_eq!(find(&o, "test_a").kind, NodeKind::Test);
        assert_eq!(find(&o, "test_b").kind, NodeKind::Test);
        assert_eq!(find(&o, "test_c").kind, NodeKind::Method);
    }

    #[test]
    fn comments_do_not_hide_docstrings_or_join_signatures() {
        let o = outline(
            "#!/usr/bin/env python\n\"\"\"Module doc.\"\"\"\n\ndef f(x):  # pragma: no cover\n    # note\n    \"\"\"Doc.\"\"\"\n    return x\n",
        );
        assert_eq!(o.file_doc.as_deref(), Some("Module doc."));
        let f = find(&o, "f");
        assert_eq!(f.doc.as_deref(), Some("Doc."));
        assert_eq!(f.signature.as_deref(), Some("def f(x)"));
        assert_eq!(f.head, Span { start: 4, end: 6 });
    }

    #[test]
    fn broken_source_does_not_panic() {
        for src in [
            "",
            "def (",
            "class",
            "@\n",
            "def f(:\n  x",
            "\"\"\"unterminated",
            "def f():\n\tif\n",
        ] {
            let _ = outline(src);
        }
        let deep = "(".repeat(5000);
        let _ = outline(&deep);
        let nested: String = (0..300)
            .map(|i| format!("{}def f{i}():\n", " ".repeat(i)))
            .collect();
        let _ = outline(&nested);
    }
}
