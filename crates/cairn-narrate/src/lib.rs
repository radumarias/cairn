//! Prompt builders, citation validator, narration cache logic, Ask.

pub mod answers;
pub mod ask;
pub mod domain;
mod kept;
mod modules;
pub mod narration;
pub mod progress;
pub mod rerank;
#[cfg(test)]
mod testutil;
pub mod trail;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-narrate");
    }
}
