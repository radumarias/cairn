//! The `cairn` binary: serve, build, doctor, bake.

pub mod commands;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-cli");
    }
}
