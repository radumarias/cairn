//! The `cairn` command line.

use clap::Parser;

/// Learn an unfamiliar codebase through guided paths, built on the local graphify CLI.
#[derive(Parser, Debug)]
#[command(name = "cairn", version)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(
            Cli::command().render_version(),
            format!("cairn {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
}
