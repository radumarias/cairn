//! One module per language, behind the [`Language`] trait.
//!
//! A language turns source text into an [`Outline`]: a flat list of the
//! definitions a graph node can name. It knows nothing about graph nodes;
//! matching, caching and reporting are done once, in the crate root.

use cairn_core::{NodeKind, Span};

pub mod python;
pub mod rust;
pub mod typescript;

/// Every language Cairn knows, implemented or not. A file whose extension is
/// not listed here is not code to enrichment and its nodes are skipped.
///
/// Python and TypeScript are registered as [`NotImplemented`] entries; T41 and
/// T42 replace their entry with the type from `python.rs` or `typescript.rs`.
pub static LANGUAGES: &[&dyn Language] = &[&rust::Rust, &PYTHON, &TYPESCRIPT];

/// Python, until T41 implements it in `python.rs`.
pub static PYTHON: NotImplemented = NotImplemented {
    name: "python",
    extensions: &["py", "pyi"],
};

/// TypeScript and JavaScript, until T42 implements them in `typescript.rs`.
pub static TYPESCRIPT: NotImplemented = NotImplemented {
    name: "typescript",
    extensions: &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
};

/// A registered language with no implementation yet. Its files count as code,
/// and their nodes are reported as unmatched with the reason
/// [`OutlineError::NotImplemented`].
#[derive(Debug, Clone, Copy)]
pub struct NotImplemented {
    /// The language's name.
    pub name: &'static str,
    /// Its file extensions, without the dot.
    pub extensions: &'static [&'static str],
}

impl Language for NotImplemented {
    fn name(&self) -> &'static str {
        self.name
    }

    fn extensions(&self) -> &'static [&'static str] {
        self.extensions
    }

    fn outline(&self, _source: &str) -> Result<Outline, OutlineError> {
        Err(OutlineError::NotImplemented(self.name))
    }
}

/// The language for a file path, chosen by its extension.
pub fn for_path(path: &str) -> Option<&'static dyn Language> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (_, ext) = name.rsplit_once('.')?;
    LANGUAGES
        .iter()
        .copied()
        .find(|lang| lang.extensions().contains(&ext))
}

/// A language that enrichment can read.
pub trait Language: Send + Sync {
    /// A short lowercase name, for example `rust`.
    fn name(&self) -> &'static str;

    /// File extensions, without the dot.
    fn extensions(&self) -> &'static [&'static str];

    /// Every definition in `source` that a graph node can name.
    ///
    /// Must not panic on any input, broken or truncated source included; a
    /// definition that cannot be read is left out.
    fn outline(&self, source: &str) -> Result<Outline, OutlineError>;
}

/// The definitions in one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outline {
    /// The definitions, in source order.
    pub symbols: Vec<Symbol>,
    /// The file's own doc comment (`//!` in Rust), without markers.
    pub file_doc: Option<String>,
}

/// One definition in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// What it is.
    pub kind: NodeKind,
    /// What a graph label may call it, for example `save`, or for an
    /// `impl Store for MemoryStore` both `Store for MemoryStore` and
    /// `MemoryStore`. Labels and names are compared through
    /// [`crate::match_keys`], so generics and qualifiers may stay in.
    pub names: Vec<String>,
    /// From the first leading doc comment or attribute to the line of the
    /// name. A graph node whose start line falls here points at this symbol.
    pub head: Span,
    /// The lines of the definition itself, without leading docs and attributes.
    pub span: Span,
    /// The declaration without its body.
    pub signature: Option<String>,
    /// The leading doc comment, without comment markers.
    pub doc: Option<String>,
}

/// Why a file could not be outlined.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OutlineError {
    /// The language is registered but has no implementation yet.
    #[error("enrichment for {0} is not implemented yet")]
    NotImplemented(&'static str),
    /// The parser could not be set up for the language.
    #[error("the {0} parser could not be loaded")]
    Parser(&'static str),
    /// The parser gave no tree.
    #[error("the {0} parser gave no tree")]
    NoTree(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_chosen_by_extension() {
        assert_eq!(for_path("src/lib.rs").map(|l| l.name()), Some("rust"));
        assert_eq!(for_path("app/main.py").map(|l| l.name()), Some("python"));
        assert_eq!(for_path("web/a.tsx").map(|l| l.name()), Some("typescript"));
        assert!(for_path("README.md").is_none());
        assert!(for_path("Makefile").is_none());
        assert!(for_path("dir.rs/Makefile").is_none());
    }

    #[test]
    fn python_and_typescript_report_not_implemented() {
        for name in ["python", "typescript"] {
            let lang = LANGUAGES.iter().find(|l| l.name() == name).unwrap();
            assert_eq!(lang.outline(""), Err(OutlineError::NotImplemented(name)));
        }
    }
}
