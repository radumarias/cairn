//! Shared types and errors; the contract every crate compiles against.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-core");
    }
}
