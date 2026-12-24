//! `cairn trail`: check the chapters a repository brings along
//! (`.cairn/trail/*.json`, see `docs/design/learn.md`).
//!
//! Everything printed from a trail file goes through [`escape`] first: the
//! repository may be a stranger's.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, bail};
use cairn_core::trail::{TrailAuthor, TrailProblem};
use cairn_graph::engine::Engine;
use cairn_paths::trail::files::TRAIL_DIR;

use super::build::load;
use super::plan::escape;

/// `cairn trail check`. Prints the problems; an error when the exit code is 1.
pub fn check(engine: &Engine, repo: &Path) -> Result<()> {
    let served = load(engine, repo)?.into_served()?;
    let trail = cairn_server::trail_of(&served.repo, &Arc::new(served.snapshot));
    for problem in &trail.problems {
        println!("{}", line(problem));
    }
    let written = trail
        .chapters
        .iter()
        .filter(|c| c.author == TrailAuthor::Written);
    let (mut chapters, mut stops, mut questions) = (0, 0, 0);
    for chapter in written {
        chapters += 1;
        stops += chapter.stops.len();
        questions += chapter
            .stops
            .iter()
            .filter(|s| s.question.is_some())
            .count();
    }
    println!(
        "trail: {}, {}, {}, {}",
        count(chapters, "chapter"),
        count(stops, "stop"),
        count(questions, "question"),
        count(trail.problems.len(), "problem"),
    );
    if !trail.problems.is_empty() {
        bail!("the trail files have problems");
    }
    Ok(())
}

/// A problem on one line, with its file as a path from the repository's root.
fn line(problem: &TrailProblem) -> String {
    let file = if problem.file.starts_with(".cairn") {
        problem.file.clone()
    } else {
        format!("{TRAIL_DIR}/{}", problem.file)
    };
    let mut out = escape(&file);
    if !problem.place.is_empty() {
        out.push_str(": ");
        out.push_str(&escape(&problem.place));
    }
    out.push_str(": ");
    out.push_str(&escape(&problem.message));
    out
}

fn count(n: usize, noun: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {noun}{s}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_is_one_line_that_cannot_drive_the_terminal() {
        let mut problem = TrailProblem {
            file: "store\u{1b}[2J.json".to_owned(),
            place: "store-1".to_owned(),
            message: "gone\nfor good".to_owned(),
        };
        assert_eq!(
            line(&problem),
            ".cairn/trail/store\\u{1b}[2J.json: store-1: gone\\u{a}for good"
        );
        problem.file = ".cairn".to_owned();
        problem.place.clear();
        assert_eq!(line(&problem), ".cairn: gone\\u{a}for good");
    }
}
