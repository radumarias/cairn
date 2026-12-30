//! `cairn trail`: check the chapters a repository brings along
//! (`.cairn/trail/*.json`, see `docs/design/learn.md`), or have the developer's
//! own agent write them (`cairn_narrate::trail`).
//!
//! Everything printed from a trail file or from an answer goes through
//! [`escape`] first: the repository may be a stranger's.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use cairn_agent::Provider;
use cairn_core::trail::{Anchor, Trail, TrailAuthor, TrailProblem};
use cairn_graph::engine::Engine;
use cairn_narrate::domain::BuildOptions;
use cairn_narrate::narration::RepoFiles;
use cairn_narrate::progress::count;
use cairn_narrate::trail::{
    Code, Desk, DeskError, Material, Place, Standing, TRAIL_FILE, Task, Writer,
};
use cairn_paths::trail::files::{self, Places, TRAIL_DIR};
use cairn_server::Snapshot;

use super::build::load;
use super::plan::escape;
use super::progress::{self, Progress};

/// The most characters of the README that are read.
const README_CHARS: usize = 8 * 1024;

/// `cairn trail check`. Prints the problems; an error when the exit code is 1.
pub fn check(engine: &Engine, repo: &Path) -> Result<()> {
    let served = load(engine, repo)?.into_served()?;
    let trail = cairn_server::trail_of(&served.repo, &Arc::new(served.snapshot));
    for problem in &trail.problems {
        println!("{}", line(problem));
    }
    println!(
        "trail: {}, {}",
        sum(&trail),
        count(trail.problems.len(), "problem")
    );
    if !trail.problems.is_empty() {
        bail!("the trail files have problems");
    }
    Ok(())
}

/// The written chapters of a trail in numbers.
fn sum(trail: &Trail) -> String {
    let written = trail.chapters.iter();
    let written = written.filter(|c| c.author == TrailAuthor::Written);
    let (mut chapters, mut stops, mut questions) = (0, 0, 0);
    for chapter in written {
        chapters += 1;
        stops += chapter.stops.len();
        let asks = chapter.stops.iter().filter(|s| s.question.is_some());
        questions += asks.count();
    }
    [
        count(chapters, "chapter"),
        count(stops, "stop"),
        count(questions, "question"),
    ]
    .join(", ")
}

/// Looks up what the agent says in the files of the repository.
struct Lookup<'a> {
    repo: &'a Path,
    snapshot: &'a Arc<Snapshot>,
    places: Places<'a>,
}

/// `text`, or `None` when it is empty.
fn given(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

impl Code for Lookup<'_> {
    fn find(&self, place: &Place) -> Result<Anchor, String> {
        self.places.find(&place.f, given(&place.s), given(&place.m))
    }

    fn find_line(&self, at: &Place, line: &str) -> Result<(), String> {
        self.places.find_line(&at.f, given(&at.s), line).map(|_| ())
    }

    fn trail(&self, text: &str) -> Trail {
        cairn_server::trail_with(self.repo, self.snapshot, TRAIL_FILE, text)
    }
}

/// `cairn trail write`. Asks the agent for the chapters, `jobs` at a time, and
/// saves what holds. `replace` lets the new file take the place of one that
/// somebody changed.
pub fn write(engine: &Engine, repo: &Path, replace: bool, jobs: Option<u32>) -> Result<()> {
    let served = load(engine, repo)?.into_served()?;
    let mut desk = Desk::open(&served.repo, replace)?;
    may_write(&served.repo, &desk, replace)?;

    let repos = served.analysed_dirs();
    let snapshot = Arc::new(served.snapshot);
    let atlas = cairn_server::atlas_of(&served.repo, &snapshot);
    let readme = cairn_server::readme(&served.repo, README_CHARS);
    let source = RepoFiles::new(snapshot.roots().clone());
    let code = Lookup {
        repo: &served.repo,
        snapshot: &snapshot,
        places: Places::new(&atlas, snapshot.graph(), snapshot.roots()),
    };
    let material = Material {
        readme: readme.as_deref(),
        atlas: &atlas,
        source: &source,
        code: &code,
    };
    let mut writer = Writer::new(material, desk.draft().cloned());

    let work = async {
        // All of it can be there already, and wait only for its place.
        if writer.todo().is_empty() {
            return finish(&writer, &mut desk);
        }
        let provider = cairn_agent::first_ready(cairn_agent::providers::all()).await;
        let provider = provider.context(
            "no agent is ready to write the chapters. Cairn asks the agent CLI on this machine, \
             such as Claude Code; `cairn doctor` says which ones it finds",
        )?;
        let choice = served
            .config
            .agent
            .tuning()
            .choice(provider.id(), cairn_agent::Task::Other);
        let options = BuildOptions {
            model: choice.model,
            effort: choice.effort,
            timeout: served.config.domain_timeout(),
            repos,
            parallel: progress::parallel(provider.id(), jobs),
        };
        ask_all(&mut writer, &mut desk, provider.as_ref(), &options).await?;
        finish(&writer, &mut desk)
    };
    super::agent::run(work, || {
        println!("\ntrail: stopped. `cairn trail write` goes on with what is not finished");
    })?
}

/// Whether a trail can be written here: nobody else's words are lost or said
/// twice.
fn may_write(repo: &Path, desk: &Desk, replace: bool) -> Result<()> {
    let files = files::read(repo).parse();
    let others: Vec<String> = files
        .telling()
        .filter(|name| *name != TRAIL_FILE)
        .map(|name| format!("`{}`", escape(name)))
        .collect();
    if !others.is_empty() {
        bail!(
            "{TRAIL_DIR} tells a trail already, in {}. `cairn trail write` writes a whole one, and \
             everything would be said twice; move these files away to have your agent write it",
            others.join(", ")
        );
    }
    if desk.standing() == Standing::Changed && !replace {
        bail!(
            "somebody has changed {TRAIL_DIR}/{TRAIL_FILE} since Cairn wrote it, or it came with \
             the repository, so it is left as it is; `cairn trail write --replace` writes a new one \
             in its place"
        );
    }
    Ok(())
}

/// Makes the requests that are left, and keeps what comes of them.
async fn ask_all(
    writer: &mut Writer<'_>,
    desk: &mut Desk,
    provider: &dyn Provider,
    options: &BuildOptions,
) -> Result<()> {
    let left = writer.todo();
    let chapters = writer.most_requests() - 1;
    let begins = matches!(left[..], [Task::Outline | Task::Survey(_), ..]);
    let how_many = if !begins {
        format!(
            "going on with what is not finished: {}",
            count(left.len(), "request")
        )
    } else if writer.batches() == 0 {
        format!("one request to plan the chapters, then at most {chapters} for them")
    } else {
        let read = left.iter().filter(|t| matches!(t, Task::Survey(_))).count();
        let read = match read {
            0 => "every file was read before".to_owned(),
            n => format!("{} to read every file", count(n, "request")),
        };
        format!(
            "{read}, one to plan the chapters, then one for each chapter: up to {chapters}, and one \
             more for each other flow that is found"
        )
    };
    println!(
        "trail: asking {}, {}: {how_many}. An answer with something in it that is not in the code \
         is sent back once, so there can be twice as many. Each can take up to {} s ([agent] \
         domain_timeout_secs). Ctrl-C keeps what is finished",
        provider.id(),
        progress::at_a_time(options.parallel),
        options.timeout.as_secs()
    );
    let shown = Progress::new();
    let mut keep = |writer: &Writer<'_>| desk.keep(writer.draft(), &writer.file()).map(|_| ());
    let work = writer.write_all(provider, options, &shown, &mut keep);
    let stop = shown.during(work).await?;
    let left = writer.todo().len();
    if left > 0 {
        let why = stop.map_or_else(String::new, |s| format!(": {}", escape(&s)));
        bail!(
            "{} left{why}. `cairn trail write` goes on from here",
            count(left, "request")
        );
    }
    Ok(())
}

/// An error when Cairn does not read a trail file with this `text`.
fn readable(text: &str) -> Result<()> {
    if text.len() as u64 > files::MAX_TRAIL_BYTES {
        bail!(
            "{TRAIL_DIR}/{TRAIL_FILE} is larger than the {} MiB that Cairn reads of one file, so \
             its chapters are not shown; move some of them to a second file in {TRAIL_DIR}",
            files::MAX_TRAIL_BYTES >> 20
        );
    }
    Ok(())
}

/// Saves the trail once nothing is left to ask for.
fn finish(writer: &Writer<'_>, desk: &mut Desk) -> Result<()> {
    if !writer.draft().has_chapters() {
        // Kept, it would leave nothing to ask for, and end every later run here.
        desk.forget()?;
        bail!(
            "no chapter that the agent wrote holds; `cairn trail write` asks for all of them again"
        );
    }
    let text = writer.file();
    match desk.finish(&text) {
        Err(DeskError::Changed) => bail!(
            "somebody changed {TRAIL_DIR}/{TRAIL_FILE} meanwhile, so it is left as it is. What the \
             agent wrote is kept: `cairn trail write --replace` puts it there and asks for nothing"
        ),
        saved => saved?,
    }
    readable(&text)?;
    println!(
        "{TRAIL_DIR}/{TRAIL_FILE}: {}. Your agent wrote this, so read it before you commit it",
        sum(&writer.trail())
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trail_file_that_cairn_would_not_read_is_not_called_done() {
        let most = usize::try_from(files::MAX_TRAIL_BYTES).unwrap();
        assert!(readable(&" ".repeat(most)).is_ok());
        let says = readable(&" ".repeat(most + 1)).unwrap_err().to_string();
        assert!(says.contains("16 MiB"), "{says}");
        assert!(says.contains(".cairn/trail/agent.json"), "{says}");
    }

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
