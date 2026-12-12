//! Rust, read with tree-sitter-rust.
//!
//! Besides the [`Outline`] of a file, this module lists the file's
//! [`call_sites`]: the method calls (`recv.m(..)`) and type-qualified calls
//! (`Type::f(..)`) that graphify 0.9.128 records no edge for, each with what the
//! file says about the receiver's type. [`crate::calls`] resolves them against
//! the graph.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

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

/// A call whose callee graphify 0.9.128 does not record: a method called on a
/// value (`svc.create(..)`) or a function called through a type
/// (`MemoryStore::empty()`, `Self::new()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSite {
    /// The line of the called name.
    pub line: u32,
    /// The called name: `save` for `self.store.save(..)`.
    pub name: String,
    /// What the file says about the type the name is looked up on.
    pub receiver: Receiver,
}

/// The type of a call's receiver, as far as one file tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Receiver {
    /// A named type, by the last segment of its path and without generics:
    /// `NoteService` for `&mut NoteService<S>`. It may name a trait.
    Type(String),
    /// A generic parameter, `impl Trait` or `dyn Trait`: the traits that bound
    /// it, never empty.
    Bounds(Vec<String>),
    /// What an associated function returned: `x` after `let x = T::f(..)`.
    /// It is `T` only if `T::f` returns `Self` or `T`, which the file alone
    /// may not show.
    Returned {
        /// The type the function was called through.
        ty: String,
        /// The function.
        func: String,
    },
    /// A module path to a free function, as the file names it: the segments
    /// before the function, with a first segment that a `use` of the file
    /// binds replaced by the path it binds (`[crate, commands, serve]` for
    /// `serve::run()` after `use crate::commands::serve`). It may start with
    /// `crate`, `self`, `super` or a crate's name.
    Module(Vec<String>),
    /// A plain call `f()` of a function that a `use` at the top of the file
    /// binds from a crate by its name (`use notes_core::create_note;`).
    /// The call's name is the function's own, under an `as` too. graphify
    /// links a plain call to a function of its own scan, so this only matters
    /// for a function of another repository.
    Imported {
        /// The path before the function, as the `use` writes it
        /// (`[notes_core]`).
        path: Vec<String>,
        /// The name the call writes: the `as` name, if any.
        written: String,
    },
    /// A type named through a path into `std`, `core` or `alloc`.
    External,
    /// Not worked out from the file.
    Unknown,
}

/// How deep a receiver expression such as `self.a.b.c` is followed.
const MAX_RECEIVER_DEPTH: usize = 8;

/// How deep macro calls inside macro calls are read.
const MAX_MACRO_DEPTH: usize = 4;

/// Smart pointers a method call sees through.
const POINTERS: &[&str] = &["Box", "Rc", "Arc"];

/// Crates whose types are never in the repository.
const EXTERNAL_ROOTS: &[&str] = &["std", "core", "alloc"];

/// Every method call and type-qualified call in `source`, in line order.
///
/// The receiver's type is read from the file alone: `self` is the type of the
/// enclosing `impl` (the trait, inside a trait); a parameter or `let x: T` has
/// its declared type; `let x = T { .. }` gives `T` and `let x = T::f(..)` gives
/// [`Receiver::Returned`]; `self.field` and `x.field` take the field's declared
/// type from a struct in the same file; and a generic parameter becomes the
/// traits that bound it. A name bound twice with different types, or bound by
/// a closure parameter, a `match` arm, a `for`, an `if let` or a destructuring
/// `let`, is [`Receiver::Unknown`] in the whole function. A call through a
/// lowercase path (`commands::serve::run()`) is a [`Receiver::Module`], unless
/// the path leads into `std`, `core` or `alloc`; graphify records a plain
/// `f()` but not a call through a module path. Calls inside the arguments of a macro call
/// (`assert_eq!(x.f(), 1)`) are read by parsing the arguments as an expression.
///
/// Like [`Language::outline`], it never panics on broken input.
pub fn call_sites(source: &str) -> Result<Vec<CallSite>, OutlineError> {
    file_calls(source).map(|f| f.sites)
}

/// A Rust file's [`call_sites`] and the lines no module path reaches into.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileCalls {
    /// The file's [`call_sites`].
    pub sites: Vec<CallSite>,
    /// The bodies of the file's functions and inline modules (`mod x { .. }`),
    /// as first and last line. A function that starts strictly between them
    /// is not a free function of the file's module, so a module path such as
    /// `m::f()` never names it.
    pub nested: Vec<(u32, u32)>,
}

/// The [`call_sites`] of `source` and its [`FileCalls::nested`] lines, from
/// one parse. Like [`Language::outline`], it never panics on broken input.
pub fn file_calls(source: &str) -> Result<FileCalls, OutlineError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|_| OutlineError::Parser("rust"))?;
    let tree = parser
        .parse(source, None)
        .ok_or(OutlineError::NoTree("rust"))?;
    let root = tree.root_node();
    let src = source.as_bytes();
    let mut walker = Walker {
        structs: struct_fields(root, src),
        uses: module_uses(root, src),
        top_uses: top_level_uses(root, src),
        file_src: src,
        scopes: vec![Scope {
            externals: Rc::new(std_imports(root, src)),
            ..Scope::default()
        }],
        out: Vec::new(),
        nested: Vec::new(),
        parser,
    };
    walker.walk(root, src, 0, 0, 0);
    let mut sites = walker.out;
    sites.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));
    let mut nested = walker.nested;
    nested.sort_unstable();
    Ok(FileCalls { sites, nested })
}

/// The modules a file declares at its top level with `mod x;`, which live in
/// files of their own. Inline modules (`mod x { .. }`) are left out. Like
/// [`Language::outline`], it never panics on broken input.
pub fn declared_modules(source: &str) -> Result<HashSet<String>, OutlineError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|_| OutlineError::Parser("rust"))?;
    let tree = parser
        .parse(source, None)
        .ok_or(OutlineError::NoTree("rust"))?;
    let root = tree.root_node();
    let src = source.as_bytes();
    let mut cursor = root.walk();
    Ok(root
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "mod_item" && n.child_by_field_name("body").is_none())
        .filter_map(|n| n.child_by_field_name("name"))
        .map(|n| text(n, src).to_owned())
        .collect())
}

/// The state of one [`call_sites`] run.
struct Walker<'t> {
    structs: HashMap<String, StructInfo<'t>>,
    /// What the file's `use` items bind, from [`module_uses`].
    uses: HashMap<String, Vec<String>>,
    /// What the `use` items at the top of the file bind, from
    /// [`top_level_uses`].
    top_uses: HashMap<String, Vec<String>>,
    /// The file's text, which the struct field types point into.
    file_src: &'t [u8],
    scopes: Vec<Scope>,
    out: Vec<CallSite>,
    /// The function and inline module bodies seen, for [`FileCalls::nested`].
    nested: Vec<(u32, u32)>,
    /// Reused for macro arguments.
    parser: Parser,
}

impl Walker<'_> {
    /// Walks `root`, whose text is `src` and whose first row is `row_offset`
    /// in the file, in scope `scope`.
    fn walk(
        &mut self,
        root: SyntaxNode<'_>,
        src: &[u8],
        row_offset: usize,
        scope: usize,
        depth: usize,
    ) {
        let mut stack = vec![(root, scope)];
        while let Some((node, mut s)) = stack.pop() {
            match node.kind() {
                "mod_item" => {
                    if let Some(body) = node.child_by_field_name("body") {
                        self.nested.push(rows(body, row_offset));
                        // An inline module sees none of the code around it
                        // but the file's imports.
                        self.scopes.push(Scope {
                            externals: Rc::clone(&self.scopes[s].externals),
                            mod_depth: self.scopes[s].mod_depth + 1,
                            ..Scope::default()
                        });
                        s = self.scopes.len() - 1;
                    }
                }
                "impl_item" | "trait_item" => {
                    let mut scope = Scope {
                        externals: Rc::clone(&self.scopes[s].externals),
                        items: Rc::clone(&self.scopes[s].items),
                        mod_depth: self.scopes[s].mod_depth,
                        ..Scope::default()
                    };
                    add_bounds(node, src, &mut scope.bounds);
                    scope.self_ty = if node.kind() == "trait_item" {
                        node.child_by_field_name("name")
                            .map(|n| Receiver::Bounds(vec![text(n, src).to_owned()]))
                    } else {
                        node.child_by_field_name("type")
                            .map(|t| type_receiver(t, &scope, src))
                    };
                    self.scopes.push(scope);
                    s = self.scopes.len() - 1;
                }
                "function_item" => {
                    let mut scope = Scope {
                        self_ty: self.scopes[s].self_ty.clone(),
                        bounds: self.scopes[s].bounds.clone(),
                        vars: HashMap::new(),
                        externals: Rc::clone(&self.scopes[s].externals),
                        items: Rc::clone(&self.scopes[s].items),
                        mod_depth: self.scopes[s].mod_depth,
                    };
                    add_bounds(node, src, &mut scope.bounds);
                    bind_parameters(node, &mut scope, src);
                    if let Some(body) = node.child_by_field_name("body") {
                        self.nested.push(rows(body, row_offset));
                        bind_lets(body, &mut scope, src);
                        let own = block_items(body, src);
                        if !own.is_empty() {
                            let mut all = (*scope.items).clone();
                            all.extend(own);
                            scope.items = Rc::new(all);
                        }
                    }
                    self.scopes.push(scope);
                    s = self.scopes.len() - 1;
                }
                "call_expression" => {
                    let cx = Cx {
                        scope: &self.scopes[s],
                        structs: &self.structs,
                        uses: &self.uses,
                        top_uses: &self.top_uses,
                        src,
                        file_src: self.file_src,
                        row_offset,
                    };
                    let site = cx.call_site(node);
                    self.out.extend(site);
                }
                "macro_invocation" => {
                    if depth < MAX_MACRO_DEPTH {
                        self.walk_macro(node, src, row_offset, s, depth);
                    }
                    continue;
                }
                "macro_definition" => continue,
                _ => {}
            }
            let mut cursor = node.walk();
            let children: Vec<_> = node.children(&mut cursor).collect();
            stack.extend(children.into_iter().rev().map(|c| (c, s)));
        }
    }

    /// Reads the calls in a macro call's arguments: tree-sitter keeps them as
    /// tokens, so they are parsed again as the value of a `let`, on the rows
    /// they hold in the file.
    fn walk_macro(
        &mut self,
        mac: SyntaxNode<'_>,
        src: &[u8],
        row_offset: usize,
        scope: usize,
        depth: usize,
    ) {
        let mut cursor = mac.walk();
        let Some(args) = mac
            .children(&mut cursor)
            .filter(|c| c.kind() == "token_tree")
            .last()
        else {
            return;
        };
        let Some(body) = src
            .get(args.byte_range())
            .and_then(|b| std::str::from_utf8(b).ok())
        else {
            return;
        };
        let wrapped = format!("fn __cairn_macro() {{ let _ = {body}; }}");
        let Some(tree) = self.parser.parse(&wrapped, None) else {
            return;
        };
        // The function's block, not the function: a function would open a
        // new scope without the caller's variables.
        let block = tree
            .root_node()
            .named_child(0)
            .and_then(|f| f.child_by_field_name("body"));
        if let Some(block) = block {
            let offset = row_offset + args.start_position().row;
            self.walk(block, wrapped.as_bytes(), offset, scope, depth + 1);
        }
    }
}

/// What is known inside one `impl`, trait or function.
#[derive(Debug, Clone, Default)]
struct Scope {
    /// The type `self` and `Self` stand for.
    self_ty: Option<Receiver>,
    /// Generic parameters in scope and the traits that bound each.
    bounds: HashMap<String, Vec<String>>,
    /// Parameters and `let` bindings of the function.
    vars: HashMap<String, Receiver>,
    /// Names the file imports from `std`, `core` or `alloc` (`Command` after
    /// `use std::process::Command`, `io` after `use std::io`).
    externals: Rc<HashSet<String>>,
    /// Names a `fn` item or a `use` inside the function's body (or an
    /// enclosing function's) may bind, which hide a `use` at the top of the
    /// file. Every identifier of such a `use` is taken, which can only hide
    /// too much.
    items: Rc<HashSet<String>>,
    /// How many inline modules (`mod tests { .. }`) hold the code.
    mod_depth: usize,
}

/// The names `fn` items and `use` declarations anywhere under a function's
/// `body` may bind (every identifier of a `use`, path segments too).
fn block_items(body: SyntaxNode<'_>, src: &[u8]) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_item" => {
                if let Some(name) = node.child_by_field_name("name") {
                    out.insert(text(name, src).to_owned());
                }
            }
            "use_declaration" => {
                let mut inner = vec![node];
                while let Some(n) = inner.pop() {
                    if n.kind() == "identifier" {
                        out.insert(text(n, src).to_owned());
                    }
                    let mut cursor = n.walk();
                    inner.extend(n.named_children(&mut cursor));
                }
                continue;
            }
            _ => {}
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

/// A struct's generic bounds and its named fields' type nodes.
#[derive(Debug, Default)]
struct StructInfo<'t> {
    bounds: HashMap<String, Vec<String>>,
    fields: HashMap<String, SyntaxNode<'t>>,
}

/// Everything a call site is resolved with.
struct Cx<'a, 't> {
    scope: &'a Scope,
    structs: &'a HashMap<String, StructInfo<'t>>,
    uses: &'a HashMap<String, Vec<String>>,
    top_uses: &'a HashMap<String, Vec<String>>,
    /// The text of the tree being walked (a macro's arguments, or the file).
    src: &'a [u8],
    /// The file's text, for struct field types.
    file_src: &'a [u8],
    /// The row in the file of the walked tree's first row.
    row_offset: usize,
}

impl Cx<'_, '_> {
    fn call_site(&self, call: SyntaxNode<'_>) -> Option<CallSite> {
        let mut f = call.child_by_field_name("function")?;
        if f.kind() == "generic_function" {
            f = f.child_by_field_name("function")?;
        }
        let (name, receiver) = match f.kind() {
            "field_expression" => {
                let name = f.child_by_field_name("field")?;
                if name.kind() != "field_identifier" {
                    return None;
                }
                (name, self.expr_receiver(f.child_by_field_name("value")?, 0))
            }
            "scoped_identifier" => {
                let name = f.child_by_field_name("name")?;
                let path = f.child_by_field_name("path")?;
                let receiver = path_receiver(path, self.scope, self.src)
                    .or_else(|| module_receiver(path, self.scope, self.uses, self.src))?;
                (name, receiver)
            }
            "identifier" => return self.imported_call(f),
            _ => return None,
        };
        Some(CallSite {
            line: line(name.start_position().row + self.row_offset),
            name: text(name, self.src).to_owned(),
            receiver,
        })
    }

    /// A plain call `f()` whose `f` a `use` at the top of the file binds
    /// from a crate by its name, and no parameter or `let` of the function
    /// shadows. A `use` inside a function or an inline module is not read: it
    /// may not be in scope at the call. Nor is a call inside an inline module
    /// (the name may be the module's own), or one whose name a `fn` item or a
    /// `use` in the function's body may bind.
    fn imported_call(&self, f: SyntaxNode<'_>) -> Option<CallSite> {
        let written = text(f, self.src);
        if self.scope.mod_depth > 0
            || self.scope.vars.contains_key(written)
            || self.scope.items.contains(written)
        {
            return None;
        }
        let path = self.top_uses.get(written)?;
        let (name, module) = path.split_last()?;
        let root = module.first()?;
        if matches!(root.as_str(), "crate" | "self" | "super") {
            return None;
        }
        Some(CallSite {
            line: line(f.start_position().row + self.row_offset),
            name: name.clone(),
            receiver: Receiver::Imported {
                path: module.to_vec(),
                written: written.to_owned(),
            },
        })
    }

    /// The type of a receiver expression.
    fn expr_receiver(&self, e: SyntaxNode<'_>, depth: usize) -> Receiver {
        if depth > MAX_RECEIVER_DEPTH {
            return Receiver::Unknown;
        }
        match e.kind() {
            "self" => self.scope.self_ty.clone().unwrap_or(Receiver::Unknown),
            "identifier" => self
                .scope
                .vars
                .get(text(e, self.src))
                .cloned()
                .unwrap_or(Receiver::Unknown),
            "field_expression" => {
                let (Some(value), Some(field)) = (
                    e.child_by_field_name("value"),
                    e.child_by_field_name("field"),
                ) else {
                    return Receiver::Unknown;
                };
                let Receiver::Type(owner) = self.expr_receiver(value, depth + 1) else {
                    return Receiver::Unknown;
                };
                let Some(info) = self.structs.get(&owner) else {
                    return Receiver::Unknown;
                };
                let Some(&ty) = info.fields.get(text(field, self.src)) else {
                    return Receiver::Unknown;
                };
                // The struct's own generics, unless the enclosing scope
                // bounds a parameter of the same name.
                let mut bounds = self.scope.bounds.clone();
                for (k, v) in &info.bounds {
                    bounds.entry(k.clone()).or_insert_with(|| v.clone());
                }
                let scope = Scope {
                    self_ty: self.scope.self_ty.clone(),
                    bounds,
                    vars: HashMap::new(),
                    externals: Rc::clone(&self.scope.externals),
                    items: Rc::clone(&self.scope.items),
                    mod_depth: self.scope.mod_depth,
                };
                type_receiver(ty, &scope, self.file_src)
            }
            "parenthesized_expression" | "unary_expression" => e
                .named_child(0)
                .map_or(Receiver::Unknown, |c| self.expr_receiver(c, depth + 1)),
            "reference_expression" => e
                .child_by_field_name("value")
                .map_or(Receiver::Unknown, |c| self.expr_receiver(c, depth + 1)),
            _ => Receiver::Unknown,
        }
    }
}

/// The first segment of a path: `std` for `::std::io::Error`.
fn first_segment(path: &str) -> &str {
    path.trim_start_matches("::")
        .split("::")
        .next()
        .unwrap_or("")
        .trim()
}

/// Whether a path leads out of the repository: its first segment is `std`,
/// `core` or `alloc`, or a name the file imports from them (`io::Error`).
fn is_external_path(path: &str, scope: &Scope) -> bool {
    let root = first_segment(path);
    EXTERNAL_ROOTS.contains(&root) || scope.externals.contains(root)
}

/// Whether a path goes through a generic parameter or `Self`, as an
/// associated type does (`I::Item`, `Self::Err`): any type at all.
fn is_associated_path(path: &str, scope: &Scope) -> bool {
    let root = first_segment(path);
    root == "Self" || scope.bounds.contains_key(root)
}

/// The names `use` declarations bring in from `std`, `core` or `alloc`.
fn std_imports(root: SyntaxNode<'_>, src: &[u8]) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "use_declaration" {
            if let Some(arg) = node.child_by_field_name("argument") {
                use_names(arg, None, src, &mut out);
            }
            continue;
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

/// Adds to `out` the names one `use` tree binds when its path starts in
/// `std`, `core` or `alloc`. `root` is the first segment of an enclosing
/// `a::{..}` list. Lists are walked with a stack, so nesting cannot overflow.
fn use_names(tree: SyntaxNode<'_>, root: Option<&str>, src: &[u8], out: &mut HashSet<String>) {
    let mut stack: Vec<(SyntaxNode<'_>, Option<String>)> = vec![(tree, root.map(str::to_owned))];
    while let Some((node, root)) = stack.pop() {
        let external = |path: &str| {
            let r = root.as_deref().unwrap_or_else(|| first_segment(path));
            EXTERNAL_ROOTS.contains(&r)
        };
        match node.kind() {
            "scoped_identifier" => {
                if external(text(node, src))
                    && let Some(name) = node.child_by_field_name("name")
                {
                    out.insert(text(name, src).to_owned());
                }
            }
            "identifier" => {
                if root.is_some() && external("") {
                    out.insert(text(node, src).to_owned());
                }
            }
            "use_as_clause" => {
                let (Some(path), Some(alias)) = (
                    node.child_by_field_name("path"),
                    node.child_by_field_name("alias"),
                ) else {
                    continue;
                };
                if external(text(path, src)) {
                    out.insert(text(alias, src).to_owned());
                }
            }
            "scoped_use_list" => {
                let path = node.child_by_field_name("path").map(|p| text(p, src));
                let list_root = root
                    .clone()
                    .or_else(|| path.map(|p| first_segment(p).to_owned()));
                let Some(list) = node.child_by_field_name("list") else {
                    continue;
                };
                let mut cursor = list.walk();
                for item in list.named_children(&mut cursor) {
                    if item.kind() == "self" {
                        // `use std::io::{self, Write}` binds `io`.
                        let last = path.and_then(|p| p.rsplit("::").next());
                        if let (Some(last), Some(r)) = (last, list_root.as_deref())
                            && EXTERNAL_ROOTS.contains(&r)
                        {
                            out.insert(last.trim().to_owned());
                        }
                    } else {
                        stack.push((item, list_root.clone()));
                    }
                }
            }
            "use_list" => {
                let mut cursor = node.walk();
                for item in node.named_children(&mut cursor) {
                    stack.push((item, root.clone()));
                }
            }
            _ => {}
        }
    }
}

/// The module a lowercase path before `::` names, for a call such as
/// `commands::serve::run()`: its segments, the first one expanded through the
/// file's `use` items. `None` for a path into `std`, `core` or `alloc`, a path
/// through a generic parameter, or one with a segment that is not a plain
/// lowercase name (or `crate`, `self`, `super`).
fn module_receiver(
    path: SyntaxNode<'_>,
    scope: &Scope,
    uses: &HashMap<String, Vec<String>>,
    src: &[u8],
) -> Option<Receiver> {
    let text = text(path, src);
    if is_external_path(text, scope) {
        return None;
    }
    // All lowercase, so no generic parameter or `Self` either.
    let segs = path_segments(text)?;
    if !segs.iter().all(|s| is_module_name(s)) {
        return None;
    }
    let segs = out_of_inline(segs, scope.mod_depth)?;
    // `module_uses` binds no keyword and nothing from std.
    let mut out = uses
        .get(&segs[0])
        .cloned()
        .unwrap_or_else(|| vec![segs[0].clone()]);
    out.extend(segs.into_iter().skip(1));
    Some(Receiver::Module(out))
}

/// A module path written inside `depth` inline modules (`mod tests { .. }`),
/// as seen from the file's own module: the `super`s that leave the inline
/// modules become one `self`, so `super::f()` in `mod tests` names the file's
/// `f`. `None` for a path that stays in an inline module (`self::f()`, or too
/// few `super`s), as those are not followed. A path that starts with a name
/// is kept: `use super::*` in a test module brings the file's child modules.
fn out_of_inline(mut segs: Vec<String>, depth: usize) -> Option<Vec<String>> {
    if depth == 0 {
        return Some(segs);
    }
    let supers = segs.iter().take_while(|s| s.as_str() == "super").count();
    if segs.first().is_some_and(|s| s == "self") || (supers > 0 && supers < depth) {
        return None;
    }
    if supers == depth {
        segs.splice(..supers, ["self".to_owned()]);
    } else if supers > depth {
        segs.drain(..depth);
    }
    Some(segs)
}

/// The segments of a path such as `crate::a::b`, trimmed. `None` when it is
/// empty, has an empty segment or holds generics.
fn path_segments(path: &str) -> Option<Vec<String>> {
    let path = path.trim().trim_start_matches("::");
    let segs: Vec<String> = path.split("::").map(|s| s.trim().to_owned()).collect();
    (!segs.iter().any(String::is_empty)).then_some(segs)
}

/// Whether a path segment can name a module: `crate`, `self`, `super`, or a
/// lowercase identifier.
fn is_module_name(seg: &str) -> bool {
    let mut chars = seg.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// What the file's `use` items bind that is not from `std`, `core` or
/// `alloc`: each bound lowercase name and the full path it stands for
/// (`serve` to `[crate, commands, serve]` for `use crate::commands::serve`,
/// `cmd` for `use crate::commands as cmd`). Glob imports bind nothing here.
/// A `use` inside an inline module has its path seen from the file's module
/// (see [`out_of_inline`]). Lists are walked with a stack, so nesting cannot
/// overflow.
fn module_uses(root: SyntaxNode<'_>, src: &[u8]) -> HashMap<String, Vec<String>> {
    uses_under(root, src, false)
}

/// What the `use` items at the top level of the file bind, as
/// [`module_uses`] reads them; none inside a function or an inline module.
fn top_level_uses(root: SyntaxNode<'_>, src: &[u8]) -> HashMap<String, Vec<String>> {
    uses_under(root, src, true)
}

fn uses_under(root: SyntaxNode<'_>, src: &[u8], top_only: bool) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    let mut bind = |segs: Vec<String>, name: Option<String>, depth: usize| {
        let Some(name) = name.or_else(|| segs.last().cloned()) else {
            return;
        };
        let Some(segs) = out_of_inline(segs, depth) else {
            return;
        };
        if is_module_name(&name)
            && !matches!(name.as_str(), "crate" | "self" | "super")
            && !segs
                .first()
                .is_some_and(|r| EXTERNAL_ROOTS.contains(&r.as_str()))
        {
            out.insert(name, segs);
        }
    };
    let mut stack = vec![(root, 0)];
    while let Some((node, depth)) = stack.pop() {
        if node.kind() != "use_declaration" {
            if top_only && node != root {
                continue;
            }
            let inner = depth
                + usize::from(
                    node.kind() == "mod_item" && node.child_by_field_name("body").is_some(),
                );
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor).map(|c| (c, inner)));
            continue;
        }
        let Some(arg) = node.child_by_field_name("argument") else {
            continue;
        };
        let mut trees: Vec<(SyntaxNode<'_>, Vec<String>)> = vec![(arg, Vec::new())];
        while let Some((tree, prefix)) = trees.pop() {
            let join = |p: SyntaxNode<'_>| {
                path_segments(text(p, src)).map(|tail| {
                    let mut segs = prefix.clone();
                    segs.extend(tail);
                    segs
                })
            };
            match tree.kind() {
                "scoped_identifier" | "identifier" => {
                    if let Some(segs) = join(tree)
                        && segs.len() > 1
                    {
                        bind(segs, None, depth);
                    }
                }
                "use_as_clause" => {
                    let (Some(path), Some(alias)) = (
                        tree.child_by_field_name("path"),
                        tree.child_by_field_name("alias"),
                    ) else {
                        continue;
                    };
                    if let Some(segs) = join(path) {
                        bind(segs, Some(text(alias, src).to_owned()), depth);
                    }
                }
                "scoped_use_list" => {
                    let segs = match tree.child_by_field_name("path") {
                        Some(p) => join(p),
                        None => Some(prefix.clone()),
                    };
                    let (Some(segs), Some(list)) = (segs, tree.child_by_field_name("list")) else {
                        continue;
                    };
                    let mut cursor = list.walk();
                    for item in list.named_children(&mut cursor) {
                        if item.kind() == "self" {
                            bind(segs.clone(), None, depth);
                        } else {
                            trees.push((item, segs.clone()));
                        }
                    }
                }
                "use_list" => {
                    let mut cursor = tree.walk();
                    for item in tree.named_children(&mut cursor) {
                        trees.push((item, prefix.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The type a path before `::` names, for a call such as `Bar::new()`.
/// `None` for a lowercase path (a module), which leads to a plain function,
/// and for a path through a generic parameter (`T::Item::new()`).
fn path_receiver(path: SyntaxNode<'_>, scope: &Scope, src: &[u8]) -> Option<Receiver> {
    let last = match path.kind() {
        "identifier" | "type_identifier" | "self" => path,
        "scoped_identifier" | "scoped_type_identifier" => {
            if is_external_path(text(path, src), scope) {
                return Some(Receiver::External);
            }
            if is_associated_path(text(path, src), scope) {
                return None;
            }
            path.child_by_field_name("name")?
        }
        "generic_type" => path.child_by_field_name("type")?,
        _ => return None,
    };
    let name = text(last, src);
    if name == "Self" {
        return scope.self_ty.clone();
    }
    if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    Some(named(name, scope))
}

/// A type name seen in `scope`: a generic parameter becomes its bounds.
fn named(name: &str, scope: &Scope) -> Receiver {
    if name == "Self" {
        return scope.self_ty.clone().unwrap_or(Receiver::Unknown);
    }
    match scope.bounds.get(name) {
        Some(b) if b.is_empty() => Receiver::Unknown,
        Some(b) => Receiver::Bounds(b.clone()),
        None if scope.externals.contains(name) => Receiver::External,
        None => Receiver::Type(name.to_owned()),
    }
}

/// The receiver a type node stands for.
fn type_receiver(ty: SyntaxNode<'_>, scope: &Scope, src: &[u8]) -> Receiver {
    // Reference and pointer layers are peeled in a loop; nothing recurses.
    let mut ty = ty;
    for _ in 0..MAX_RECEIVER_DEPTH {
        match ty.kind() {
            "reference_type" => match ty.child_by_field_name("type") {
                Some(t) => ty = t,
                None => break,
            },
            // `(impl A + B)` parses as a tuple of one type.
            "tuple_type" if ty.named_child_count() == 1 => match ty.named_child(0) {
                Some(t) => ty = t,
                None => break,
            },
            "generic_type" => {
                let Some(base) = ty.child_by_field_name("type") else {
                    break;
                };
                let inner = ty
                    .child_by_field_name("type_arguments")
                    .and_then(|a| a.named_child(0));
                let pointer = type_name(base, src).is_some_and(|n| POINTERS.contains(&n.as_str()));
                match inner {
                    Some(inner) if pointer => ty = inner,
                    _ => ty = base,
                }
            }
            "type_identifier" => return named(text(ty, src), scope),
            "scoped_type_identifier" => {
                if is_external_path(text(ty, src), scope) {
                    return Receiver::External;
                }
                if is_associated_path(text(ty, src), scope) {
                    return Receiver::Unknown;
                }
                return ty
                    .child_by_field_name("name")
                    .map_or(Receiver::Unknown, |n| {
                        Receiver::Type(text(n, src).to_owned())
                    });
            }
            "primitive_type" => return Receiver::External,
            "dynamic_type" | "abstract_type" | "bounded_type" => {
                let traits = dyn_traits(ty, src);
                return if traits.is_empty() {
                    Receiver::Unknown
                } else {
                    Receiver::Bounds(traits)
                };
            }
            _ => break,
        }
    }
    Receiver::Unknown
}

/// The traits of `dyn A + B`, `impl A + B` or `A + B`, lifetimes left out.
fn dyn_traits(ty: SyntaxNode<'_>, src: &[u8]) -> Vec<String> {
    match ty.kind() {
        "dynamic_type" | "abstract_type" => ty
            .child_by_field_name("trait")
            .map(|t| dyn_traits(t, src))
            .unwrap_or_default(),
        "bounded_type" | "trait_bounds" => {
            let mut cursor = ty.walk();
            let parts: Vec<_> = ty.named_children(&mut cursor).collect();
            parts
                .into_iter()
                .flat_map(|p| match p.kind() {
                    // One level: `dyn A + B` nests no deeper.
                    "dynamic_type" | "abstract_type" => p
                        .child_by_field_name("trait")
                        .and_then(|t| type_name(t, src))
                        .into_iter()
                        .collect::<Vec<_>>(),
                    _ => type_name(p, src).into_iter().collect(),
                })
                .collect()
        }
        _ => type_name(ty, src).into_iter().collect(),
    }
}

/// The name of a type node without its path and generics: `Store` for
/// `crate::store::Store<T>`.
fn type_name(ty: SyntaxNode<'_>, src: &[u8]) -> Option<String> {
    match ty.kind() {
        "type_identifier" => Some(text(ty, src).to_owned()),
        "scoped_type_identifier" => Some(text(ty.child_by_field_name("name")?, src).to_owned()),
        "generic_type" => type_name(ty.child_by_field_name("type")?, src),
        "higher_ranked_trait_bound" => type_name(ty.child_by_field_name("type")?, src),
        _ => None,
    }
}

/// The traits in a bound: `Store + Clone + 'a` gives `Store` and `Clone`.
fn trait_names(bounds: SyntaxNode<'_>, src: &[u8]) -> Vec<String> {
    if let Some(one) = type_name(bounds, src) {
        return vec![one];
    }
    let mut cursor = bounds.walk();
    bounds
        .named_children(&mut cursor)
        .filter_map(|b| type_name(b, src))
        .collect()
}

/// Adds the generic parameters of an item (`<S: Store>` and `where S: Store`)
/// to `bounds`. A parameter with no bound is added with none.
fn add_bounds(item: SyntaxNode<'_>, src: &[u8], bounds: &mut HashMap<String, Vec<String>>) {
    if let Some(params) = item.child_by_field_name("type_parameters") {
        let mut cursor = params.walk();
        for p in params.named_children(&mut cursor) {
            let (name, b) = match p.kind() {
                "type_parameter" => (
                    p.child_by_field_name("name"),
                    p.child_by_field_name("bounds"),
                ),
                "constrained_type_parameter" => (
                    p.child_by_field_name("left"),
                    p.child_by_field_name("bounds"),
                ),
                _ => continue,
            };
            let Some(name) = name else { continue };
            let entry = bounds.entry(text(name, src).to_owned()).or_default();
            entry.extend(b.map(|b| trait_names(b, src)).unwrap_or_default());
        }
    }
    let mut cursor = item.walk();
    for clause in item.children(&mut cursor) {
        if clause.kind() != "where_clause" {
            continue;
        }
        let mut c2 = clause.walk();
        for pred in clause.named_children(&mut c2) {
            let (Some(left), Some(b)) = (
                pred.child_by_field_name("left"),
                pred.child_by_field_name("bounds"),
            ) else {
                continue;
            };
            if left.kind() == "type_identifier" {
                bounds
                    .entry(text(left, src).to_owned())
                    .or_default()
                    .extend(trait_names(b, src));
            }
        }
    }
}

/// The identifier a pattern binds: `x`, `mut x`, `ref x`.
fn pattern_name<'s>(p: SyntaxNode<'_>, src: &'s [u8]) -> Option<&'s str> {
    match p.kind() {
        "identifier" => Some(text(p, src)),
        "mut_pattern" | "ref_pattern" => {
            let mut cursor = p.walk();
            let found = p
                .named_children(&mut cursor)
                .find(|c| c.kind() == "identifier");
            found.map(|c| text(c, src))
        }
        _ => None,
    }
}

/// Binds `name` in `scope`; a name bound twice with different types is unknown.
fn bind(scope: &mut Scope, name: &str, r: Receiver) {
    scope
        .vars
        .entry(name.to_owned())
        .and_modify(|old| {
            if *old != r {
                *old = Receiver::Unknown;
            }
        })
        .or_insert(r);
}

/// Makes every name a pattern binds unknown in `scope`.
fn unbind_pattern(pattern: SyntaxNode<'_>, scope: &mut Scope, src: &[u8]) {
    let mut stack = vec![pattern];
    while let Some(p) = stack.pop() {
        match p.kind() {
            "identifier" => {
                scope
                    .vars
                    .insert(text(p, src).to_owned(), Receiver::Unknown);
            }
            // `E::V` or `a::B` in a pattern names a variant, not a binding.
            "scoped_identifier" => continue,
            _ => {}
        }
        let mut cursor = p.walk();
        stack.extend(p.named_children(&mut cursor));
    }
}

fn bind_parameters(func: SyntaxNode<'_>, scope: &mut Scope, src: &[u8]) {
    let Some(params) = func.child_by_field_name("parameters") else {
        return;
    };
    let mut cursor = params.walk();
    for p in params.named_children(&mut cursor) {
        if p.kind() != "parameter" {
            continue;
        }
        let (Some(pat), Some(ty)) = (
            p.child_by_field_name("pattern"),
            p.child_by_field_name("type"),
        ) else {
            continue;
        };
        match pattern_name(pat, src) {
            Some(name) => {
                let r = type_receiver(ty, scope, src);
                bind(scope, name, r);
            }
            None => unbind_pattern(pat, scope, src),
        }
    }
}

/// Binds the `let`s of a function body, without entering nested items, and
/// makes unknown every name some other pattern in it binds.
fn bind_lets(body: SyntaxNode<'_>, scope: &mut Scope, src: &[u8]) {
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "let_declaration" => {
                let pattern = node.child_by_field_name("pattern");
                match pattern.and_then(|p| pattern_name(p, src)) {
                    Some(name) => {
                        let r = if let Some(ty) = node.child_by_field_name("type") {
                            type_receiver(ty, scope, src)
                        } else {
                            node.child_by_field_name("value")
                                .and_then(|v| value_receiver(v, scope, src))
                                .unwrap_or(Receiver::Unknown)
                        };
                        bind(scope, name, r);
                    }
                    None => {
                        if let Some(p) = pattern {
                            unbind_pattern(p, scope, src);
                        }
                    }
                }
            }
            "closure_parameters" => unbind_pattern(node, scope, src),
            "match_arm" | "for_expression" | "let_condition" => {
                if let Some(p) = node.child_by_field_name("pattern") {
                    // A match arm's pattern node holds its guard too; the
                    // guard binds nothing.
                    let guard = p.child_by_field_name("condition").map(|c| c.id());
                    let mut cursor = p.walk();
                    let parts: Vec<_> = p.named_children(&mut cursor).collect();
                    if p.kind() == "match_pattern" {
                        for part in parts.into_iter().filter(|c| Some(c.id()) != guard) {
                            unbind_pattern(part, scope, src);
                        }
                    } else {
                        unbind_pattern(p, scope, src);
                    }
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for c in node.children(&mut cursor) {
            if !matches!(
                c.kind(),
                "function_item" | "impl_item" | "trait_item" | "mod_item"
            ) {
                stack.push(c);
            }
        }
    }
}

/// The type of a `let` value that names it: `T { .. }` (an enum's struct
/// variant `E::V { .. }` gives `E`) or `T::f(..)`.
fn value_receiver(v: SyntaxNode<'_>, scope: &Scope, src: &[u8]) -> Option<Receiver> {
    match v.kind() {
        "struct_expression" => {
            let name = v.child_by_field_name("name")?;
            if name.kind() == "scoped_type_identifier" {
                if is_external_path(text(name, src), scope) {
                    return Some(Receiver::External);
                }
                let enum_ty = name
                    .child_by_field_name("path")
                    .map(|p| {
                        text(p, src)
                            .rsplit("::")
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_owned()
                    })
                    .filter(|p| p.starts_with(|c: char| c.is_ascii_uppercase()));
                if let Some(enum_ty) = enum_ty {
                    return Some(named(&enum_ty, scope));
                }
            }
            let name = type_name(name, src).unwrap_or_else(|| text(name, src).to_owned());
            Some(named(&name, scope))
        }
        "call_expression" => {
            let f = v.child_by_field_name("function")?;
            if f.kind() != "scoped_identifier" {
                return None;
            }
            let func = text(f.child_by_field_name("name")?, src).to_owned();
            match path_receiver(f.child_by_field_name("path")?, scope, src)? {
                Receiver::Type(ty) => Some(Receiver::Returned { ty, func }),
                Receiver::External => Some(Receiver::External),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Every struct in the file with named fields, by name.
fn struct_fields<'t>(root: SyntaxNode<'t>, src: &[u8]) -> HashMap<String, StructInfo<'t>> {
    let mut out: HashMap<String, StructInfo<'t>> = HashMap::new();
    let mut twice = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "struct_item"
            && let (Some(name), Some(body)) = (
                node.child_by_field_name("name"),
                node.child_by_field_name("body"),
            )
            && body.kind() == "field_declaration_list"
        {
            let mut info = StructInfo::default();
            add_bounds(node, src, &mut info.bounds);
            let mut cursor = body.walk();
            for f in body.named_children(&mut cursor) {
                if let (Some(n), Some(t)) =
                    (f.child_by_field_name("name"), f.child_by_field_name("type"))
                {
                    info.fields.insert(text(n, src).to_owned(), t);
                }
            }
            let name = text(name, src).to_owned();
            if out.insert(name.clone(), info).is_some() {
                // Two structs of one name (in different modules of the file):
                // which one a value has is not known.
                twice.push(name);
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    for name in twice {
        out.remove(&name);
    }
    out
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

/// The first and last line in the file of a node of a tree whose first row is
/// `row_offset` in the file.
fn rows(node: SyntaxNode<'_>, row_offset: usize) -> (u32, u32) {
    (
        line(node.start_position().row + row_offset),
        line(node.end_position().row + row_offset),
    )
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

    fn sites(src: &str) -> Vec<(u32, String, Receiver)> {
        call_sites(src)
            .unwrap()
            .into_iter()
            .map(|c| (c.line, c.name, c.receiver))
            .collect()
    }

    fn ty(n: &str) -> Receiver {
        Receiver::Type(n.to_owned())
    }

    fn bounds(n: &[&str]) -> Receiver {
        Receiver::Bounds(n.iter().map(|s| (*s).to_owned()).collect())
    }

    #[test]
    fn call_sites_of_the_rust_notes_flow() {
        let handler = "\
pub fn create_note<S: Store>(
    svc: &mut NoteService<S>,
    req: &Request,
) -> Result<Response, NotesError> {
    let note = svc.create(&req.title, &req.body)?;
    Ok(Response { status: 201, text: format!(\"created {}\", note.id) })
}
";
        assert_eq!(sites(handler), [(5, "create".into(), ty("NoteService"))]);

        let service = "\
pub struct NoteService<S: Store> {
    store: S,
}

impl<S: Store> NoteService<S> {
    pub fn with_store(store: S) -> Self {
        NoteService { store }
    }

    pub fn create(&mut self, title: &str, body: &str) -> Result<Note, NotesError> {
        self.store.save(title, body)
    }

    pub fn fetch(&self, id: u64) -> Result<Note, NotesError> {
        self.store.load(id).cloned()
    }
}
";
        assert_eq!(
            sites(service),
            [
                (11, "save".into(), bounds(&["Store"])),
                (15, "cloned".into(), Receiver::Unknown),
                (15, "load".into(), bounds(&["Store"])),
            ]
        );

        let app = "\
pub fn handle_request(req: &Request) -> Response {
    let mut svc = NoteService::with_store(MemoryStore::empty());
    match dispatch(&mut svc, req) {
        Ok(resp) => resp,
        Err(e) => Response { status: 400, text: e.to_string() },
    }
}
";
        assert_eq!(
            sites(app),
            [
                (2, "empty".into(), ty("MemoryStore")),
                (2, "with_store".into(), ty("NoteService")),
                (5, "to_string".into(), Receiver::Unknown),
            ]
        );
    }

    #[test]
    fn receivers_from_lets_fields_pointers_and_bounds() {
        let src = "\
struct Holder { inner: Box<dyn Shape>, n: Counter, list: std::vec::Vec<u8> }
trait Shape { fn area(&self) -> u32; fn twice(&self) -> u32 { self.area() * 2 } }
impl Holder {
    fn go<T>(&self, t: T, i: impl Shape, g: &Arc<Counter>) where T: Shape + Clone {
        let a: Counter = make();
        let b = Counter { v: 0 };
        let c = Self::new();
        let d = other();
        self.inner.area();
        self.n.bump();
        self.list.push(1);
        t.area();
        i.area();
        g.bump();
        a.bump(); b.bump(); c.bump(); d.bump();
        (*g).bump();
        Self::helper();
        Counter::new();
        crate::util::free();
        self.missing.go();
    }
}
";
        let got = sites(src);
        let at = |line: u32, name: &str| {
            got.iter()
                .find(|(l, n, _)| *l == line && n == name)
                .map(|(_, _, r)| r.clone())
                .unwrap_or_else(|| panic!("no {name} on line {line} in {got:#?}"))
        };
        assert_eq!(at(2, "area"), bounds(&["Shape"]));
        assert_eq!(at(9, "area"), bounds(&["Shape"]));
        assert_eq!(at(10, "bump"), ty("Counter"));
        assert_eq!(at(11, "push"), Receiver::External);
        assert_eq!(at(12, "area"), bounds(&["Shape", "Clone"]));
        assert_eq!(at(13, "area"), bounds(&["Shape"]));
        assert_eq!(at(14, "bump"), ty("Counter"));
        let line15: Vec<_> = got.iter().filter(|(l, _, _)| *l == 15).collect();
        assert_eq!(
            line15.iter().map(|(_, _, r)| r.clone()).collect::<Vec<_>>(),
            [
                ty("Counter"),
                ty("Counter"),
                Receiver::Returned {
                    ty: "Holder".into(),
                    func: "new".into()
                },
                Receiver::Unknown
            ]
        );
        assert_eq!(at(16, "bump"), ty("Counter"));
        assert_eq!(at(17, "helper"), ty("Holder"));
        assert_eq!(at(18, "new"), ty("Counter"));
        // A module path names the module, for the resolver (#113).
        assert_eq!(
            at(19, "free"),
            Receiver::Module(vec!["crate".into(), "util".into()])
        );
        assert_eq!(at(20, "go"), Receiver::Unknown);
    }

    #[test]
    fn a_name_bound_to_two_types_is_unknown() {
        let src = "fn f(x: A) { x.run(); let x = B { }; x.run(); }\n";
        assert!(sites(src).iter().all(|(_, _, r)| *r == Receiver::Unknown));
        let src = "struct S { a: A }\nmod m { struct S { a: B } }\nimpl S { fn f(&self) { self.a.run(); } }\n";
        assert_eq!(sites(src), [(3, "run".into(), Receiver::Unknown)]);
    }

    #[test]
    fn call_sites_survive_broken_and_deep_input() {
        let full = "impl A { fn f(&self, x: B) { self.g(); x.h(); Self::k(); } }\n";
        for cut in 0..=full.len() {
            let _ = call_sites(&full[..cut]).unwrap();
        }
        let chain = format!("fn f(&self) {{ self{}.go(); }}", ".a".repeat(50_000));
        assert_eq!(call_sites(&chain).unwrap()[0].receiver, Receiver::Unknown);
        let deep = format!("fn d() {{ {} }}", "{".repeat(50_000));
        let _ = call_sites(&deep).unwrap();
    }

    #[test]
    fn names_rebound_by_other_patterns_are_unknown() {
        let src = "\
fn f(s: Svc, x: A, p: P, q: Q) {
    v.iter().map(|s| s.run());
    match y { Some(x) => x.run(), _ => {} }
    for p in list { p.run(); }
    if let Some(q) = o { q.run(); }
    let (a, b) = pair;
    a.run();
}
";
        assert!(
            sites(src).iter().all(|(_, _, r)| *r == Receiver::Unknown),
            "{:#?}",
            sites(src)
        );
    }

    #[test]
    fn calls_inside_macro_arguments_are_read() {
        let src = "\
fn t(s: Svc) {
    assert!(s.run());
    println!(\"{}\", s.go());
    let v = vec![s.mk()];
    assert_eq!(
        s.deep(Counter::new()),
        format!(\"{}\", s.inner()),
    );
    s.plain();
}
macro_rules! m { ($x:expr) => { $x.hidden() } }
";
        let got = sites(src);
        let names: Vec<(u32, &str)> = got.iter().map(|(l, n, _)| (*l, n.as_str())).collect();
        assert_eq!(
            names,
            [
                (2, "run"),
                (3, "go"),
                (4, "mk"),
                (6, "deep"),
                (6, "new"),
                (7, "inner"),
                (9, "plain")
            ]
        );
        assert!(
            got.iter()
                .filter(|(_, n, _)| n != "new")
                .all(|(_, _, r)| *r == ty("Svc"))
        );
    }

    #[test]
    fn paths_pointers_dyn_bounds_and_variants() {
        let src = "\
fn f(a: std::sync::Arc<Counter>, b: Box<dyn Shape + Send>, c: &(impl Shape + Sync), t: T, d: std::process::Command) where T: Tr {
    a.bump();
    b.area();
    c.area();
    T::Item::make();
    std::process::Command::new(\"git\");
    d.arg();
    let e = Shape::Circle { r: 1 };
    e.area();
    let k = Client::builder();
    k.timeout();
    let n = String::new();
    n.len();
}
";
        let got = sites(src);
        let at = |line: u32| {
            got.iter()
                .find(|(l, _, _)| *l == line)
                .map(|(_, _, r)| r.clone())
                .unwrap_or_else(|| panic!("nothing on line {line} in {got:#?}"))
        };
        assert_eq!(at(2), ty("Counter"));
        assert_eq!(at(3), bounds(&["Shape", "Send"]));
        assert!(matches!(at(4), Receiver::Bounds(b) if b.contains(&"Shape".to_owned())));
        assert!(
            !got.iter().any(|(_, n, _)| n == "make"),
            "through a generic: {got:#?}"
        );
        assert_eq!(at(6), Receiver::External);
        assert_eq!(at(7), Receiver::External);
        assert_eq!(at(9), ty("Shape"));
        assert_eq!(
            at(11),
            Receiver::Returned {
                ty: "Client".into(),
                func: "builder".into()
            }
        );
        assert_eq!(
            at(13),
            Receiver::Returned {
                ty: "String".into(),
                func: "new".into()
            }
        );
    }

    #[test]
    fn module_paths_expand_through_use_items() {
        let src = "\
use crate::commands::{self, serve as srv};
use super::util;
use std::fs;
use std::{env, io::{self}};
fn f<T: Tr>() {
    commands::serve::run();
    srv::start();
    util::helper();
    self::local();
    super::super::up();
    other_crate::thing();
    fs::read();
    env::var();
    io::stdin();
    std::process::exit();
    T::make();
    plain();
}
";
        let got = sites(src);
        let at = |name: &str| {
            got.iter()
                .find(|(_, n, _)| n == name)
                .map(|(_, _, r)| r.clone())
                .unwrap_or_else(|| panic!("no {name} in {got:#?}"))
        };
        let m = |p: &[&str]| Receiver::Module(p.iter().map(|s| (*s).to_owned()).collect());
        assert_eq!(at("run"), m(&["crate", "commands", "serve"]));
        assert_eq!(at("start"), m(&["crate", "commands", "serve"]));
        assert_eq!(at("helper"), m(&["super", "util"]));
        assert_eq!(at("local"), m(&["self"]));
        assert_eq!(at("up"), m(&["super", "super"]));
        assert_eq!(at("thing"), m(&["other_crate"]));
        // Into std, through a generic, or a plain call: never a module path.
        for other in ["read", "var", "stdin", "exit", "make", "plain"] {
            assert!(
                got.iter()
                    .all(|(_, n, r)| n != other || !matches!(r, Receiver::Module(_))),
                "{other}: {got:#?}"
            );
        }
    }

    #[test]
    fn a_plain_call_of_a_function_imported_from_a_crate_is_a_site() {
        let src = "\
use notes_core::create_note;
use notes_core::store::open as open_store;
use crate::util::helper;
use super::up;
use std::process::exit;
fn f(shadow: u8) {
    create_note();
    open_store();
    helper();
    up();
    exit();
    local();
}
fn g() {
    let create_note = |x: u8| x;
    create_note(1);
}
mod tests {
    use notes_core::validate;
    fn t() {
        validate();
    }
}
mod helpers {
    fn create_note() {}
    pub fn t() {
        create_note();
    }
}
fn h() {
    fn create_note() {}
    create_note();
}
fn k() {
    use crate::other::open_store;
    open_store();
    fn inner() {
        create_note();
    }
    {
        fn create_note() {}
    }
}
";
        let got = sites(src);
        let imported = |p: &[&str], w: &str| Receiver::Imported {
            path: p.iter().map(|s| (*s).to_owned()).collect(),
            written: w.to_owned(),
        };
        assert!(
            got.contains(&(
                7,
                "create_note".to_owned(),
                imported(&["notes_core"], "create_note")
            )),
            "{got:#?}"
        );
        // An `as` keeps the function's own name.
        assert!(
            got.contains(&(
                8,
                "open".to_owned(),
                imported(&["notes_core", "store"], "open_store")
            )),
            "{got:#?}"
        );
        // `crate`, `super`, std, an unbound name, a shadowing `let`, a `use`
        // inside an inline module, a call inside an inline module, and a name
        // a `fn` item or a `use` in the body (or the enclosing function's)
        // binds are not: graphify links those plain calls itself, they are no
        // function of another crate, or the name may be another one at the
        // call.
        assert_eq!(
            got.iter()
                .filter(|(_, _, r)| matches!(r, Receiver::Imported { .. }))
                .count(),
            2,
            "{got:#?}"
        );
    }

    /// In an inline module, `super` leads back to the file's module, also in
    /// a `use`; a path that stays in the inline module is left out. The
    /// bodies of functions and inline modules are listed as nested.
    #[test]
    fn module_paths_in_inline_modules_are_seen_from_the_file() {
        let src = "\
use crate::x::y as z;
fn a() {
    fn inner() {}
    super::up();
}
mod tests {
    use super::b;
    use self::c as d;
    fn t() {
        super::parse();
        self::helper();
        b::h();
        super::super::up();
        d::x();
    }
    mod deeper {
        fn u() { super::k(); super::super::f(); }
    }
}
";
        let got = sites(src);
        let at = |line: u32, name: &str| {
            got.iter()
                .find(|(l, n, _)| *l == line && n == name)
                .map(|(_, _, r)| r.clone())
        };
        let m = |p: &[&str]| {
            Some(Receiver::Module(
                p.iter().map(|s| (*s).to_owned()).collect(),
            ))
        };
        assert_eq!(at(4, "up"), m(&["super"]));
        assert_eq!(at(10, "parse"), m(&["self"]));
        assert_eq!(at(11, "helper"), None);
        assert_eq!(at(12, "h"), m(&["self", "b"]));
        assert_eq!(at(13, "up"), m(&["super"]));
        assert_eq!(at(14, "x"), m(&["d"]));
        assert_eq!(at(17, "k"), None);
        assert_eq!(at(17, "f"), m(&["self"]));
        let nested = file_calls(src).unwrap().nested;
        assert_eq!(
            nested,
            [(2, 5), (3, 3), (6, 19), (9, 15), (16, 18), (17, 17)]
        );
    }

    #[test]
    fn declared_modules_are_the_file_modules_at_the_top_level() {
        let src = "pub mod a;\n#[cfg(test)]\nmod b;\nmod inline { mod c; }\nfn f() {}\n";
        let got = declared_modules(src).unwrap();
        assert_eq!(got, HashSet::from(["a".to_owned(), "b".to_owned()]));
    }

    #[test]
    fn std_imports_aliases_associated_types_and_guards() {
        let src = "\
use std::io;
use std::process::Command;
use std::{fmt, collections::{self, HashMap as Map}};
use crate::model::Note;
fn f<I: Iterator>(x: I::Item, e: Self::Err, m: Map<u8, u8>, n: Note, svc: Svc, o: Option<u8>) {
    io::Error::new(1);
    Command::new();
    x.process();
    e.show();
    m.get(1);
    n.title();
    fmt::Error::default();
    collections::HashMap::new();
    match o { Some(k) if svc.ok(k) => {}, Kind::A => {}, _ => {} }
    svc.save();
}
";
        let got = sites(src);
        let at = |name: &str| {
            got.iter()
                .find(|(_, n, _)| n == name)
                .map(|(_, _, r)| r.clone())
                .unwrap_or_else(|| panic!("no {name} in {got:#?}"))
        };
        assert_eq!(at("new"), Receiver::External, "io::Error::new: {got:#?}");
        assert_eq!(
            got.iter().filter(|(_, n, _)| n == "new").count(),
            3,
            "io::Error, Command and collections::HashMap"
        );
        assert!(
            got.iter()
                .filter(|(_, n, _)| n == "new")
                .all(|(_, _, r)| *r == Receiver::External)
        );
        assert_eq!(at("process"), Receiver::Unknown);
        assert_eq!(at("show"), Receiver::Unknown);
        assert_eq!(at("get"), Receiver::External);
        assert_eq!(at("title"), ty("Note"));
        assert_eq!(at("default"), Receiver::External);
        assert_eq!(at("ok"), ty("Svc"));
        assert_eq!(at("save"), ty("Svc"), "a guard binds nothing");
    }
}
