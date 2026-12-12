//! Prompt builders, citation validator, narration cache logic, Ask.

pub mod ask;
pub mod domain;
pub mod narration;
pub mod rerank;
#[cfg(test)]
mod testutil;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-narrate");
    }
}
