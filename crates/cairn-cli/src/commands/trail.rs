//! `cairn trail`: check the chapters a repository brings along
//! (`.cairn/trail/*.json`, see `docs/design/learn.md`), or have the developer's
//! own agent write them (`cairn_narrate::trail`).
//!
//! Everything printed from a trail file or from an answer goes through
//! [`escape`] first: the repository may be a stranger's.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use cairn_agent::{AgentError, Provider};
use cairn_core::trail::{Anchor, Trail, TrailAuthor, TrailProblem};
use cairn_graph::engine::Engine;
use cairn_narrate::domain::BuildOptions;
use cairn_narrate::narration::RepoFiles;
use cairn_narrate::trail::{
    Code, Desk, DeskError, MAX_TASKS, Material, Place, Standing, TRAIL_FILE, Task, TrailError,
    Writer,
};
use cairn_paths::trail::files::{self, Places, TRAIL_DIR};
use cairn_server::Snapshot;

use super::build::load;
use super::plan::escape;

/// The most things listed of what was left out of one answer.
const MAX_LISTED: usize = 5;

/// The most bytes of a README that is read. The agent sees its beginning.
const MAX_README: u64 = 1024 * 1024;

/// How many requests in a row can fail before no more are made.
const MAX_FAILED: usize = 2;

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

/// `cairn trail write`. Asks the agent for one chapter after the other and saves
/// what holds. `replace` lets the new file take the place of one that somebody
/// changed.
pub fn write(engine: &Engine, repo: &Path, replace: bool) -> Result<()> {
    let served = load(engine, repo)?.into_served()?;
    let mut desk = Desk::open(&served.repo, replace)?;
    may_write(&served.repo, &desk, replace)?;

    let repos = served.analysed_dirs();
    let snapshot = Arc::new(served.snapshot);
    let atlas = cairn_server::atlas_of(&served.repo, &snapshot);
    let name = if snapshot.roots().is_system() {
        snapshot.summary().name.clone()
    } else {
        let folder = served.repo.file_name();
        folder.map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    };
    let readme = readme(&served.repo);
    let source = RepoFiles::new(snapshot.roots().clone());
    let code = Lookup {
        repo: &served.repo,
        snapshot: &snapshot,
        places: Places::new(&atlas, snapshot.graph(), snapshot.roots()),
    };
    let material = Material {
        name: &name,
        readme: readme.as_deref(),
        atlas: &atlas,
        source: &source,
        code: &code,
    };
    let mut writer = Writer::new(material, desk.draft().cloned());

    let work = async {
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
        };
        ask_all(&mut writer, &mut desk, provider.as_ref(), &options).await
    };
    super::agent::run(work, || {
        println!("\ntrail: stopped. `cairn trail write` goes on with what is not finished");
    })?
}

/// The text of the repository's README. A link is not followed: it could lead to
/// a file outside that nobody means to show.
fn readme(repo: &Path) -> Option<String> {
    let plain = |f: &PathBuf| {
        let meta = std::fs::symlink_metadata(f);
        meta.is_ok_and(|m| m.is_file() && m.len() <= MAX_README)
    };
    let files = ["README.md", "README"].map(|f| repo.join(f));
    let bytes = std::fs::read(files.into_iter().find(plain)?).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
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

/// Makes the requests that are left, and saves what comes of them.
async fn ask_all(
    writer: &mut Writer<'_>,
    desk: &mut Desk,
    provider: &dyn Provider,
    options: &BuildOptions,
) -> Result<()> {
    let left = writer.todo();
    if !left.is_empty() {
        let how_many = if left == [Task::Outline] {
            format!(
                "one request for an outline, then at most {} for the chapters",
                MAX_TASKS - 1
            )
        } else {
            format!(
                "going on with what is not finished: {}",
                count(left.len(), "request")
            )
        };
        println!(
            "trail: asking {}, one request after the other: {how_many}. An answer with something in \
             it that is not in the code is sent back once, so there can be twice as many. Each can \
             take up to {} s ([agent] domain_timeout_secs). Ctrl-C keeps what is finished",
            provider.id(),
            options.timeout.as_secs()
        );
    }
    let mut failed = 0;
    let mut tried: Vec<Task> = Vec::new();
    let mut stop = None;
    while let Some(task) = writer.todo().into_iter().find(|t| !tried.contains(t)) {
        tried.push(task);
        let begun = Instant::now();
        say(&format!("  {}: ", escape(&writer.title(task))));
        let mut sent_back = |problems: &[String]| {
            say(&format!("{} sent back, ", count(problems.len(), "thing")));
        };
        let wrote = writer.write(provider, options, task, &mut sent_back).await;
        let seconds = begun.elapsed().as_secs();
        match wrote {
            Ok(wrote) => {
                failed = 0;
                println!("{} ({seconds} s)", writer.count(task));
                list(&wrote.left_out);
                desk.keep(writer.draft(), &writer.file())?;
                if task == Task::Outline {
                    println!("  {} follow", count(writer.todo().len(), "request"));
                }
                if let Some(e @ AgentError::LimitReached { .. }) = wrote.not_mended {
                    stop = Some(e.to_string());
                    break;
                }
            }
            Err(TrailError::NothingHolds(why)) if task != Task::Outline => {
                println!("left out, too little of it holds ({seconds} s)");
                list(&why);
                desk.keep(writer.draft(), &writer.file())?;
            }
            Err(e) => {
                println!("no answer ({seconds} s)");
                failed += 1;
                let limit = matches!(e, TrailError::Agent(AgentError::LimitReached { .. }));
                if limit || failed == MAX_FAILED || task == Task::Outline {
                    stop = Some(e.to_string());
                    break;
                }
                println!("    {}", escape(&e.to_string()));
            }
        }
    }
    let left = writer.todo().len();
    if left > 0 {
        let why = stop.map_or_else(String::new, |s| format!(": {}", escape(&s)));
        bail!(
            "{} left{why}. `cairn trail write` goes on from here",
            count(left, "request")
        );
    }
    if !writer.draft().has_chapters() {
        bail!("no chapter that the agent wrote holds");
    }
    match desk.finish(&writer.file()) {
        Err(DeskError::Changed) => bail!(
            "somebody changed {TRAIL_DIR}/{TRAIL_FILE} meanwhile, so it is left as it is. What the \
             agent wrote is kept: `cairn trail write --replace` puts it there and asks for nothing"
        ),
        saved => saved?,
    }
    println!(
        "{TRAIL_DIR}/{TRAIL_FILE}: {}. Your agent wrote this, so read it before you commit it",
        sum(&writer.trail())
    );
    Ok(())
}

/// Prints `text` at once, without ending the line.
fn say(text: &str) {
    print!("{text}");
    let _ = std::io::stdout().flush();
}

fn list(left_out: &[String]) {
    for what in left_out.iter().take(MAX_LISTED) {
        println!("    left out: {}", escape(what));
    }
    if left_out.len() > MAX_LISTED {
        println!("    and {} more", left_out.len() - MAX_LISTED);
    }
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
    fn a_readme_is_a_file_of_the_repository() {
        let repo = tempfile::tempdir().unwrap();
        assert_eq!(readme(repo.path()), None);
        std::fs::write(repo.path().join("README"), b"Plain \xff").unwrap();
        #[cfg(unix)]
        {
            let elsewhere = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(elsewhere.path(), "secret").unwrap();
            let link = repo.path().join("README.md");
            std::os::unix::fs::symlink(elsewhere.path(), link).unwrap();
        }
        assert_eq!(readme(repo.path()).as_deref(), Some("Plain \u{fffd}"));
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
