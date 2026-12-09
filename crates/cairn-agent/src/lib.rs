//! Provider trait, process runner, one adapter per agent CLI.

pub mod providers;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "cairn-agent");
    }
}

pub fn ci_probe() { let _x = 1; let v: Vec<i32> = Vec::new(); if v.len() == 0 {} }
