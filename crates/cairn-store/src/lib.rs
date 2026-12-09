//! SQLite schema and migrations.

pub mod bundle;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-store");
    }
}
