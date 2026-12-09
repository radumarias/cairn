//! Tree-sitter enrichment, one module per language.

pub mod concepts;
pub mod lang;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-enrich");
    }
}
