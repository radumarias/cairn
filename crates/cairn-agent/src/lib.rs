//! Provider trait, process runner, one adapter per agent CLI.

pub mod providers;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-agent");
    }
}
