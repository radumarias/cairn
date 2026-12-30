//! How a long run of requests to the agent shows where it is: a line for each
//! request that ended and, on a terminal, one below them that says what runs.

use std::cell::RefCell;
use std::future::Future;
use std::io::{IsTerminal as _, Write as _, stdout};
use std::time::{Duration, Instant};

use cairn_agent::providers::ollama;
use cairn_agent::runner::MAX_PARALLEL;
use cairn_narrate::progress::Watch;

use super::plan::escape;

/// How many requests run at once when nobody says.
const PARALLEL: u32 = 4;

/// The most things listed of what was left out of one answer.
const MAX_LISTED: usize = 5;

/// The most characters printed of each, and of the line about what runs: one that
/// wraps cannot be taken back.
const MAX_WIDTH: usize = 240;
const MAX_LIVE: usize = 76;

/// How many requests the agent `id` gets at once, when `jobs` were asked for. A
/// model on this machine answers one at a time.
pub fn parallel(id: &str, jobs: Option<u32>) -> u32 {
    if id == ollama::ID {
        return 1;
    }
    jobs.unwrap_or(PARALLEL).clamp(1, MAX_PARALLEL)
}

/// "one at a time" or "4 at a time".
pub fn at_a_time(parallel: u32) -> String {
    match parallel {
        1 => "one at a time".to_owned(),
        n => format!("{n} at a time"),
    }
}

/// Prints what it hears.
#[derive(Debug)]
pub struct Progress {
    state: RefCell<State>,
    /// Whether there is a line about what runs.
    live: bool,
}

#[derive(Debug, Default)]
struct State {
    known: usize,
    ended: usize,
    running: Vec<(String, Instant)>,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            state: RefCell::default(),
            live: stdout().is_terminal(),
        }
    }

    /// Does `work`, with the line about what runs kept up to date.
    pub async fn during<T>(&self, work: impl Future<Output = T>) -> T {
        let mut work = std::pin::pin!(work);
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                done = &mut work => {
                    self.wipe();
                    return done;
                }
                _ = tick.tick(), if self.live => self.draw(),
            }
        }
    }

    fn draw(&self) {
        if self.live {
            print!("{}", drawn(&self.state.borrow().line()));
            let _ = stdout().flush();
        }
    }

    /// Takes the line about what runs away.
    fn wipe(&self) {
        if self.live {
            print!("\r\x1b[K");
            let _ = stdout().flush();
        }
    }
}

/// What puts `line` in the place of the one before. A terminal that is too narrow
/// for it does not wrap it, since only one row can be taken back.
fn drawn(line: &str) -> String {
    format!("\r\x1b[K\x1b[?7l{line}\x1b[?7h")
}

impl State {
    /// What runs now, and for how long the first of it has.
    fn line(&self) -> String {
        let Some((_, first)) = self.running.first() else {
            return String::new();
        };
        let names: Vec<String> = self.running.iter().map(|(n, _)| escape(n)).collect();
        let line = format!(
            "  {} of {} done, {} running, {} s: {}",
            self.ended,
            self.known,
            self.running.len(),
            first.elapsed().as_secs(),
            names.join(", ")
        );
        cut(line, MAX_LIVE)
    }
}

impl Watch for Progress {
    fn known(&self, total: usize) {
        self.state.borrow_mut().known = total;
    }

    fn began(&self, name: &str) {
        let running = (name.to_owned(), Instant::now());
        self.state.borrow_mut().running.push(running);
        self.draw();
    }

    fn ended(&self, name: &str, outcome: &str, left_out: &[String]) {
        self.wipe();
        let mut state = self.state.borrow_mut();
        let at = state.running.iter().position(|(n, _)| n == name);
        let took = at.map(|at| state.running.remove(at).1.elapsed().as_secs());
        state.ended += 1;
        println!(
            "  [{}/{}] {}: {} ({} s)",
            state.ended,
            state.known.max(state.ended),
            escape(name),
            escape(outcome),
            took.unwrap_or(0)
        );
        for what in left_out.iter().take(MAX_LISTED) {
            println!("    left out: {}", cut(escape(what), MAX_WIDTH));
        }
        if left_out.len() > MAX_LISTED {
            println!("    and {} more", left_out.len() - MAX_LISTED);
        }
        drop(state);
        self.draw();
    }
}

/// `text` up to `max` characters.
fn cut(mut text: String, max: usize) -> String {
    if let Some((end, _)) = text.char_indices().nth(max) {
        text.truncate(end);
        text.push('…');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_model_is_asked_one_thing_at_a_time() {
        assert_eq!(parallel("ollama", Some(8)), 1);
        assert_eq!(parallel("claude-code", None), 4);
        assert_eq!(parallel("claude-code", Some(0)), 1);
        assert_eq!(parallel("claude-code", Some(999)), MAX_PARALLEL);
    }

    #[test]
    fn a_narrow_terminal_cuts_the_line_and_does_not_wrap_it() {
        let drawn = drawn("  1 of 2 done");
        assert_eq!(drawn, "\r\x1b[K\x1b[?7l  1 of 2 done\x1b[?7h");
    }

    #[test]
    fn the_line_about_what_runs_stays_on_one_line() {
        let progress = Progress::new();
        progress.known(40);
        progress.began("Reading packages/a, packages/b and 12 more\u{1b}[2J");
        progress.began("Send a message");
        let line = progress.state.borrow().line();
        assert!(
            line.starts_with("  0 of 40 done, 2 running, 0 s: Reading "),
            "{line}"
        );
        assert!(line.chars().count() <= MAX_LIVE + 1);
        assert!(!line.contains('\u{1b}'));
        progress.ended("Send a message", "8 steps", &[]);
        let state = progress.state.borrow();
        assert_eq!((state.ended, state.running.len()), (1, 1));
    }

    #[tokio::test]
    async fn work_is_done_to_its_end() {
        let progress = Progress::new();
        assert_eq!(progress.during(async { 7 }).await, 7);
    }
}
