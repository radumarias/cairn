//! The `cairn` command line.

use clap::Parser;

/// Learn an unfamiliar codebase through guided paths, built on the local graphify CLI.
#[derive(Parser, Debug)]
#[command(name = "cairn", version, about)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}
