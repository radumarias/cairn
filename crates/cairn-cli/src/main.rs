//! The `cairn` command line.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use cairn_cli::commands::{
    self, EXIT_ENGINE, EXIT_FAILURE, EngineUnavailable, serve::ServeOptions,
};
use clap::{Parser, Subcommand};

// musl's malloc is slow under many threads; the static release builds use mimalloc.
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Learn an unfamiliar codebase through guided paths, built on the local graphify CLI.
///
/// Cairn needs the local `graphify` CLI (set CAIRN_GRAPHIFY_BIN to point at it).
/// Every command except `doctor`, `--help` and `--version` exits with code 3
/// and an install hint when graphify is missing or unsupported.
///
/// Exit codes: 0 success; 1 the command failed; 2 usage error;
/// 3 graphify missing or unsupported (also `doctor` when graphify is not usable).
///
/// Every command that takes a repository also takes a directory whose
/// `.cairn/config.toml` declares a system (`[system]` with two or more
/// `[[system.repos]]`): the repositories are then built, merged and served as one map.
#[derive(Parser, Debug)]
#[command(name = "cairn", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Check graphify, uv and the agents, and the graph's freshness for a repository.
    ///
    /// Prints what is found and exits non-zero (3) when something required,
    /// graphify, is missing or unsupported. A missing or stale graph is only a warning.
    Doctor {
        /// Repository (or system directory) to check. Without it, only the machine
        /// is checked, plus `.` when it holds graphify's output or `.cairn/`. For a
        /// system: one line per repository and whether the merged graph is current.
        path: Option<PathBuf>,
    },
    /// Build the graph, enrich it and print counts.
    ///
    /// Reuses an existing graph (graphify update); extracts only when there is none.
    /// Prints nodes, edges, enriched coverage and areas. For a system: each
    /// repository's name and directory first, then its graph is made current,
    /// the graphs are merged, and the counts are printed per repository.
    Build {
        /// Repository (or system directory) to build.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Build if needed, then serve the UI on localhost.
    Serve {
        /// Repository (or system directory) to serve.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Port to listen on (default: a free port, or `[serve] port` in .cairn/config.toml).
        #[arg(long)]
        port: Option<u16>,
        /// Do not open the browser.
        #[arg(long)]
        no_open: bool,
        /// Proxy the UI from a Vite dev server running on this machine, for example http://localhost:5173.
        #[arg(long, value_name = "VITE_URL")]
        dev: Option<String>,
    },
    /// Export narrations, area names and the domain view to .cairn/bundle for the team.
    ///
    /// Commit the bundle: a checkout with no agent then shows the lessons for
    /// unchanged code and marks the lessons of changed code stale. Lessons
    /// already in the bundle are kept. If no domain view is kept for this graph,
    /// the local agent is asked to build one; with no agent it is left out.
    Bake {
        /// Repository (or system directory) to bake.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// First ask the local agent for the missing lesson of every plan step
        /// that has code, one call at a time (they count against your agent's
        /// limits), stopping at the first limit.
        #[arg(long)]
        narrate_plans: bool,
        /// How many requests for the domain view run at once: 4 unless you say so,
        /// and always one with Ollama.
        #[arg(long)]
        jobs: Option<u32>,
    },
    /// Start, check and pin onboarding plans (`.cairn/plans/<name>.toml`).
    Plan {
        #[command(subcommand)]
        command: PlanCommand,
    },
    /// Check the chapters the repository brings along (`.cairn/trail/*.json`), or
    /// have your agent write them.
    Trail {
        #[command(subcommand)]
        command: TrailCommand,
    },
}

#[derive(Subcommand, Debug)]
enum TrailCommand {
    /// Ask your own agent for the chapters of this repository, and save them as
    /// `.cairn/trail/agent.json`. Every place they name is looked up in the
    /// code. It says how many requests it makes before it begins, they count
    /// against your agent's limits, and Ctrl-C keeps what is finished.
    Write {
        /// Repository.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Put the new file in place of one that somebody has changed.
        #[arg(long)]
        replace: bool,
        /// How many requests run at once: 4 unless you say so, and always one with
        /// Ollama.
        #[arg(long)]
        jobs: Option<u32>,
    },
    /// Check every chapter against the code. Exit 1 when a place, a name or a
    /// question in it no longer holds; Cairn leaves such a thing out.
    Check {
        /// Repository.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
}

#[derive(Subcommand, Debug)]
enum PlanCommand {
    /// Write a starting plan, `.cairn/plans/<name>.toml`; never overwrites.
    New {
        /// The plan's name: lower-case letters, digits and `-`.
        name: String,
        /// Repository.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    /// Check every plan against the code. Exit 1 on an unreadable plan or a missing target.
    Check {
        /// Repository.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Also fail on an outdated note.
        #[arg(long)]
        strict: bool,
    },
    /// Write the current hash of the code into `content_hash` of notes.
    ///
    /// With no step named: the steps with a note and no pin yet. With step
    /// ids: those steps, outdated or not. With --all: every step with a note.
    Pin {
        /// The plan's name.
        plan: String,
        /// Steps to pin.
        steps: Vec<String>,
        /// Pin every step with a note.
        #[arg(long, conflicts_with = "steps")]
        all: bool,
        /// Repository.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
}

/// Doctor already printed its findings; only the exit code is left.
#[derive(Debug, thiserror::Error)]
#[error("doctor found a missing requirement")]
struct DoctorFailed;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let doctor = e.downcast_ref::<DoctorFailed>().is_some();
            if !doctor {
                eprintln!("error: {e:#}");
            }
            if doctor || e.downcast_ref::<EngineUnavailable>().is_some() {
                ExitCode::from(EXIT_ENGINE)
            } else {
                ExitCode::from(EXIT_FAILURE)
            }
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    // R1: nothing but doctor runs without a compatible graphify, checked first.
    if let Command::Doctor { path } = &cli.command {
        let report = commands::doctor::diagnose(path.as_deref());
        print!("{}", report.text);
        if !report.ok {
            return Err(DoctorFailed.into());
        }
        return Ok(());
    }
    let engine = commands::require_engine()?;
    match cli.command {
        Command::Doctor { .. } => unreachable!("handled above"),
        Command::Build { path } => commands::build::run(&engine, &path),
        Command::Serve {
            path,
            port,
            no_open,
            dev,
        } => commands::serve::run(&engine, &path, &ServeOptions { port, no_open, dev }),
        Command::Bake {
            path,
            narrate_plans,
            jobs,
        } => commands::bake::run(&engine, &path, narrate_plans, jobs),
        Command::Plan { command } => match command {
            PlanCommand::New { name, repo } => commands::plan::new(&engine, &repo, &name),
            PlanCommand::Check { repo, strict } => commands::plan::check(&engine, &repo, strict),
            PlanCommand::Pin {
                plan,
                steps,
                all,
                repo,
            } => commands::plan::pin(
                &engine,
                &repo,
                &commands::plan::PinArgs { plan, steps, all },
            ),
        },
        Command::Trail { command } => match command {
            TrailCommand::Write {
                repo,
                replace,
                jobs,
            } => commands::trail::write(&engine, &repo, replace, jobs),
            TrailCommand::Check { repo } => commands::trail::check(&engine, &repo),
        },
    }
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
