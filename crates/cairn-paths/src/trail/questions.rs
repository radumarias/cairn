//! Questions whose answers are links of the graph.
//!
//! Every maker gives `None` when the graph cannot back its question. The graph
//! misses a call now and then, so a wrong choice must also be wrong by the
//! text: a function that is offered as "not called here" is not even named in
//! the lines, and a call that is asked for stands on the line the graph says.
//!
//! The wrong choices are picked by a hash of the stop and the symbol, so the
//! same code gives the same question, and a change elsewhere leaves it alone.

use std::collections::{BTreeSet, HashSet};

use cairn_core::NodeKind;
use cairn_core::trail::{Anchor, QuestionKind, StopQuestion};

use super::index::{Index, Link, Neighbour};
use super::words::{a, capital, code, count, kind, list};

/// How many options a question has.
const OPTIONS: usize = 4;

/// The longest function a reader is asked to find a line in.
const MOST_LINES: u32 = 140;

/// With more right files than this, any click would do.
const MOST_FILES: usize = 60;

/// A question with nothing but its text, for the maker to fill in.
pub(super) fn blank(kind: QuestionKind, text: String, why: String) -> StopQuestion {
    StopQuestion {
        kind,
        text,
        hint: None,
        why,
        proof: Vec::new(),
        options: Vec::new(),
        answers: Vec::new(),
        at: None,
        lines: Vec::new(),
        files: Vec::new(),
        parts: Vec::new(),
    }
}

/// `items` in an order that looks drawn by lot and is the same each time.
fn mixed(
    items: impl IntoIterator<Item = usize>,
    seed: &str,
    key: impl Fn(usize) -> String,
) -> Vec<usize> {
    let mut items: Vec<(u32, usize)> = items
        .into_iter()
        .map(|i| (hash(seed, &key(i)), i))
        .collect();
    items.sort_by_key(|(h, _)| *h);
    items.into_iter().map(|(_, i)| i).collect()
}

/// FNV-1a.
fn hash(seed: &str, key: &str) -> u32 {
    let bytes = seed.bytes().chain(key.bytes());
    bytes.fold(2_166_136_261, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16_777_619)
    })
}

/// The right and the wrong choices in one row, and where the right ones are.
fn choices(
    right: &[usize],
    wrong: &[usize],
    seed: &str,
    key: impl Fn(usize) -> String,
    show: impl Fn(usize) -> String,
) -> (Vec<String>, Vec<u32>) {
    let all = right.iter().chain(wrong).copied();
    let all = mixed(all, &format!("{seed} order"), key);
    let answers = (0..)
        .zip(&all)
        .filter(|(_, i)| right.contains(i))
        .map(|(at, _)| at)
        .collect();
    (all.into_iter().map(show).collect(), answers)
}

/// What a lesson adds when `n` files use something and the graph has no link
/// for them.
pub(super) fn more_by_the_code(n: usize) -> String {
    let more = count(n, "more file");
    format!(" The graph has no link for {more}, but the code says so.")
}

/// ` Choose all that do.` when more than one is right.
fn all_of(right: &[usize], words: &str) -> String {
    if right.len() > 1 {
        format!(" Choose all that {words}.")
    } else {
        String::new()
    }
}

impl Index<'_> {
    fn symbol_key(&self, s: usize) -> String {
        self.symbol(s).id.to_string()
    }

    fn file_key(&self, f: usize) -> String {
        self.file(f).path.clone()
    }

    fn layer_of(&self, f: usize) -> u32 {
        self.file(f).layer
    }

    /// Click the line where `s` hands over to `t`. The graph has one line for a
    /// pair of functions, so there is no question when the text has more.
    pub(super) fn ask_line(&self, s: usize, link: &Link, t: usize) -> Option<StopQuestion> {
        let span = self.symbol(s).span;
        let name = &self.symbol(t).name;
        if span.end - span.start > MOST_LINES {
            return None;
        }
        let calls = std::iter::once(link).chain(self.calls(s).filter(|l| l.to() == Some(t)));
        let lines: BTreeSet<u32> = calls
            .filter(|l| (span.start..=span.end).contains(&l.line))
            .filter_map(|l| self.line_naming(l, name))
            .collect();
        let line = self.line_naming(link, name)?;
        if !lines.contains(&line)
            || lines.len() as u32 > span.end - span.start
            || self.calls_elsewhere(s, name, &lines)
        {
            return None;
        }
        let (from, to) = (code(&self.name(s)), code(&self.name(t)));
        let file = self.file(self.file_of(s)).path.rsplit('/').next()?;
        Some(StopQuestion {
            hint: Some(format!("Look for {} followed by a bracket.", code(name))),
            proof: vec![self.at_link(link, Some(line), format!("{from} calls {to}"))],
            at: Some(Anchor {
                note: None,
                ..self.at_symbol(s, "")
            }),
            lines: lines.into_iter().collect(),
            ..blank(
                QuestionKind::Line,
                format!("Click the line where {from} calls {to}."),
                format!("The call is on line {line} of {}.", code(file)),
            )
        })
    }

    /// Which of these does `s` call?
    pub(super) fn ask_calls(&self, s: usize, seed: &str) -> Option<StopQuestion> {
        let own = self.name(s);
        let mut right: Vec<(usize, Link, u32)> = Vec::new();
        let mut called: HashSet<&str> = HashSet::new();
        for link in self.calls(s) {
            let t = link.to()?;
            called.insert(&self.symbol(t).name);
            if right.len() == 2
                || self.is_test(t)
                || self.name(t) == own
                || right
                    .iter()
                    .any(|r| r.0 == t || self.name(r.0) == self.name(t))
            {
                continue;
            }
            if let Some(line) = self.line_naming(link, &self.symbol(t).name) {
                right.push((t, *link, line));
            }
        }
        if right.is_empty() {
            return None;
        }
        let file = self.file_of(s);
        let layer = self.layer_of(file);
        let span = self.symbol(s).span;
        let pool: Vec<usize> = (0..self.symbol_count())
            .filter(|&t| {
                self.is_function(t)
                    && t != s
                    && !self.is_test(t)
                    && !called.contains(self.symbol(t).name.as_str())
            })
            .collect();
        let (near, far): (Vec<usize>, Vec<usize>) = pool
            .into_iter()
            .partition(|&t| self.layer_of(self.file_of(t)) == layer);
        let key = |t| self.symbol_key(t);
        let order = mixed(near, seed, key)
            .into_iter()
            .chain(mixed(far, seed, key));
        let numbers: Vec<usize> = right.iter().map(|r| r.0).collect();
        let wrong = self.different(&numbers, order, |t| {
            !self.mentions(file, Some(span), &self.symbol(t).name)
        });
        if wrong.len() < 2 {
            return None;
        }
        let show = |t| code(&self.name(t));
        let (options, answers) = choices(&numbers, &wrong, seed, key, show);
        let why: Vec<String> = right
            .iter()
            .map(|(t, _, line)| format!("{} is called on line {line}.", show(*t)))
            .collect();
        Some(StopQuestion {
            hint: Some("Every call is somewhere in the marked lines.".to_owned()),
            proof: right
                .iter()
                .map(|(t, l, line)| self.at_link(l, Some(*line), format!("calls {}", show(*t))))
                .collect(),
            options,
            answers,
            ..blank(
                QuestionKind::Choose,
                format!(
                    "Read the code. Which of these does {} call?{}",
                    code(&own),
                    all_of(&numbers, "it does")
                ),
                why.join(" "),
            )
        })
    }

    /// The first of `order` that fill the options up, each with a name of its
    /// own, for which `holds`.
    fn different(
        &self,
        right: &[usize],
        order: impl Iterator<Item = usize>,
        holds: impl Fn(usize) -> bool,
    ) -> Vec<usize> {
        let mut seen: HashSet<String> = right.iter().map(|&r| self.name(r)).collect();
        let mut wrong = Vec::new();
        for t in order {
            if right.len() + wrong.len() == OPTIONS {
                break;
            }
            let name = self.name(t);
            if !seen.contains(&name) && holds(t) {
                seen.insert(name);
                wrong.push(t);
            }
        }
        wrong
    }

    /// Click the file you expect to hold `t`.
    pub(super) fn ask_where(&self, t: usize, text: Option<String>) -> Option<StopQuestion> {
        if !self.alone(t) {
            return None;
        }
        let symbol = self.symbol(t);
        let file = self.file(self.file_of(t));
        let layer = &self.atlas.layers[file.layer as usize].title;
        let name = code(&self.name(t));
        let text = text.unwrap_or_else(|| format!("Click the file that defines {name}."));
        let what = match kind(symbol.kind, &file.path) {
            // Such as a package in a manifest.
            "name" => "The name".to_owned(),
            what => format!("{} called", capital(&a(what))),
        };
        Some(StopQuestion {
            hint: Some(format!("It is in the {layer} layer.")),
            proof: vec![self.at_symbol(t, "defined here")],
            files: vec![file.path.clone()],
            ..blank(
                QuestionKind::File,
                text,
                format!("{what} {name} is defined in {}.", code(&file.path)),
            )
        })
    }

    /// Which of these call `s`?
    pub(super) fn ask_callers(&self, s: usize, seed: &str) -> Option<StopQuestion> {
        let name = &self.symbol(s).name;
        let mut callers: Vec<(usize, Link, u32)> = Vec::new();
        for link in self.callers(s) {
            let by = link.from()?;
            if callers.iter().all(|c| self.name(c.0) != self.name(by))
                && by != s
                && let Some(line) = self.line_naming(link, name)
            {
                callers.push((by, *link, line));
            }
        }
        callers.sort_by_key(|c| self.is_test(c.0));
        callers.truncate(2);
        let right: Vec<usize> = callers.iter().map(|c| c.0).collect();
        if right.is_empty() {
            return None;
        }
        let known: HashSet<usize> = self.into(s).iter().filter_map(Link::from).collect();
        // A third caller is not among the options, and neither is its name: a
        // reader who knows of it would be told that they are wrong.
        let named: HashSet<String> = known.iter().map(|&t| self.name(t)).collect();
        let files: HashSet<usize> = right.iter().map(|&r| self.file_of(r)).collect();
        let layers: HashSet<u32> = files.iter().map(|&f| self.layer_of(f)).collect();
        let mut near: [Vec<usize>; 3] = Default::default();
        for t in 0..self.symbol_count() {
            let runs = self.is_function(t) || self.symbol(t).kind == NodeKind::Test;
            if !runs || known.contains(&t) || t == s || self.symbol(t).name == *name {
                continue;
            }
            let file = self.file_of(t);
            let far = match (files.contains(&file), layers.contains(&self.layer_of(file))) {
                (true, _) => 0,
                (false, true) => 1,
                (false, false) => 2,
            };
            near[far].push(t);
        }
        let key = |t| self.symbol_key(t);
        let order = near
            .into_iter()
            .flat_map(|l| mixed(l, &format!("{seed}w"), key));
        let wrong = self.different(&right, order, |t| {
            !named.contains(&self.name(t))
                && !self.mentions(self.file_of(t), Some(self.symbol(t).span), name)
        });
        if wrong.len() < 2 {
            return None;
        }
        let show = |t| code(&self.name(t));
        let (options, answers) = choices(&right, &wrong, seed, key, show);
        let why: Vec<String> = callers
            .iter()
            .map(|(by, _, line)| {
                let path = &self.file(self.file_of(*by)).path;
                let file = path.rsplit('/').next().unwrap_or(path);
                format!("{} calls it on line {line} of {}.", show(*by), code(file))
            })
            .collect();
        let verb = if right.len() > 1 { "call" } else { "calls" };
        Some(StopQuestion {
            proof: callers
                .iter()
                .map(|(by, l, line)| {
                    self.at_link(l, Some(*line), format!("{} calls it", show(*by)))
                })
                .collect(),
            options,
            answers,
            ..blank(
                QuestionKind::Choose,
                format!(
                    "Which of these {verb} {}?{}",
                    code(&self.name(s)),
                    all_of(&right, "do")
                ),
                why.join(" "),
            )
        })
    }

    /// Which of these files use the type `s`?
    pub(super) fn ask_files_using(&self, s: usize, seed: &str) -> Option<StopQuestion> {
        let (own, name) = (self.file_of(s), &self.symbol(s).name);
        let using = self.files_using(s);
        let users: Vec<(Neighbour, u32)> = using
            .iter()
            .filter_map(|n| Some((*n, self.line_naming(&n.first, name)?)))
            .take(2)
            .collect();
        let right: Vec<usize> = users.iter().map(|(n, _)| n.file).collect();
        let users_of: HashSet<usize> = using.iter().map(|n| n.file).collect();
        let pool = (0..self.atlas.files.len()).filter(|&f| {
            let file = self.file(f);
            file.in_graph
                && f != own
                && !users_of.contains(&f)
                && !file.symbols.is_empty()
                && file.category == self.file(own).category
        });
        let key = |f| self.file_key(f);
        let wrong: Vec<usize> = mixed(pool, seed, key)
            .into_iter()
            .filter(|&f| !self.mentions(f, None, name))
            .take(OPTIONS - right.len())
            .collect();
        if right.is_empty() || wrong.is_empty() {
            return None;
        }
        let (options, answers) = choices(&right, &wrong, seed, key, |f| self.file_code(f));
        let why: Vec<String> = users
            .iter()
            .map(|(n, line)| format!("{} names it on line {line}.", self.file_code(n.file)))
            .collect();
        let verb = if right.len() > 1 { "use" } else { "uses" };
        Some(StopQuestion {
            proof: users
                .iter()
                .map(|(n, line)| {
                    let note = format!("{} uses it", self.file_code(n.file));
                    self.at_link(&n.first, Some(*line), note)
                })
                .collect(),
            options,
            answers,
            ..blank(
                QuestionKind::Choose,
                format!(
                    "Which of these files {verb} {}?{}",
                    code(&self.name(s)),
                    all_of(&right, "do")
                ),
                why.join(" "),
            )
        })
    }

    /// Click any file that uses `what`, which is `symbols` or the file they are
    /// in. Tests are right too, but one file of the program must be among them,
    /// and so is a file that names one of `symbols` without a link in the graph.
    pub(super) fn ask_any_user(
        &self,
        using: &[Neighbour],
        symbols: &[usize],
        what: &str,
    ) -> Option<StopQuestion> {
        let (tests, mut files): (Vec<Neighbour>, Vec<Neighbour>) =
            using.iter().partition(|n| self.file_is_test(n.file));
        if files.is_empty() || using.len() > MOST_FILES {
            return None;
        }
        let others = self.missed(using, symbols);
        if using.len() + others.len() > MOST_FILES {
            return None;
        }
        let mut layers: Vec<String> = Vec::new();
        for n in &files {
            let title = &self.atlas.layers[self.layer_of(n.file) as usize].title;
            if layers.len() < 2 && !layers.contains(title) {
                layers.push(title.clone());
            }
        }
        files.extend(tests);
        let names: Vec<String> = files.iter().map(|n| self.file_code(n.file)).collect();
        let (which, mut why) = match names.as_slice() {
            [only] if others.is_empty() => ("the", format!("Only {only} does.")),
            [one] => ("a", format!("{one} does.")),
            _ if names.len() <= 3 => (
                "a",
                format!(
                    "{} would have been right: {}.",
                    capital(&count(names.len(), "file")),
                    list(&names)
                ),
            ),
            _ => (
                "a",
                format!(
                    "{} would have been right, among them {}.",
                    capital(&count(names.len(), "file")),
                    list(&names[..3])
                ),
            ),
        };
        if !others.is_empty() {
            why.push_str(&more_by_the_code(others.len()));
        }
        Some(StopQuestion {
            hint: Some(format!("Look in the {} layer.", layers.join(" or the "))),
            proof: files
                .iter()
                .take(2)
                .map(|n| {
                    let note = format!("{} uses it", self.file_code(n.file));
                    self.at_link(&n.first, None, note)
                })
                .collect(),
            files: files
                .iter()
                .map(|n| n.file)
                .chain(others)
                .map(|f| self.file_key(f))
                .collect(),
            ..blank(
                QuestionKind::File,
                format!("Click {which} file that uses {what}."),
                why,
            )
        })
    }

    /// What does this file lean on?
    pub(super) fn ask_leans_on(&self, f: usize, seed: &str) -> Option<StopQuestion> {
        let using: Vec<Neighbour> = self.uses(f).iter().take(2).copied().collect();
        let right: Vec<usize> = using.iter().map(|n| n.file).collect();
        let used: HashSet<usize> = self.uses(f).iter().map(|n| n.file).collect();
        let pool = (0..self.atlas.files.len()).filter(|&x| {
            let file = self.file(x);
            let alike = |r: &usize| {
                let r = self.file(*r);
                r.layer == file.layer && r.category == file.category
            };
            file.in_graph
                && x != f
                && !used.contains(&x)
                && !file.symbols.is_empty()
                && right.iter().any(alike)
        });
        let key = |x| self.file_key(x);
        let wrong: Vec<usize> = mixed(pool, seed, key)
            .into_iter()
            .filter(|&x| !self.may_use(f, x))
            .take(OPTIONS - right.len())
            .collect();
        if right.is_empty() || wrong.len() < 2 {
            return None;
        }
        let (options, answers) = choices(&right, &wrong, seed, key, |x| self.file_code(x));
        let why: Vec<String> = using
            .iter()
            .map(|n| match n.first.line {
                0 => format!("It uses {}.", self.file_code(n.file)),
                line => format!("It uses {} on line {line}.", self.file_code(n.file)),
            })
            .collect();
        Some(StopQuestion {
            hint: Some("The imports at the top of a file tell you most of it.".to_owned()),
            proof: using
                .iter()
                .map(|n| self.at_link(&n.first, None, format!("uses {}", self.file_code(n.file))))
                .collect(),
            options,
            answers,
            ..blank(
                QuestionKind::Choose,
                format!(
                    "What does {} lean on?{}",
                    self.file_code(f),
                    all_of(&right, "apply")
                ),
                why.join(" "),
            )
        })
    }

    /// Which of these files uses this file?
    pub(super) fn ask_who_uses(&self, f: usize, seed: &str) -> Option<StopQuestion> {
        let using = self.used_by(f);
        let user = using.iter().find(|n| !self.file_is_test(n.file))?;
        let known: HashSet<usize> = using.iter().map(|n| n.file).collect();
        let own = self.file(f);
        let pool = (0..self.atlas.files.len()).filter(|&x| {
            let file = self.file(x);
            file.in_graph
                && x != f
                && !known.contains(&x)
                && file.layer == own.layer
                && file.category == own.category
        });
        let key = |x| self.file_key(x);
        let wrong: Vec<usize> = mixed(pool, seed, key)
            .into_iter()
            .filter(|&x| !self.may_use(x, f))
            .take(OPTIONS - 1)
            .collect();
        if wrong.len() < 2 || user.first.line == 0 {
            return None;
        }
        let show = |x| self.file_code(x);
        let (options, answers) = choices(&[user.file], &wrong, seed, key, show);
        Some(StopQuestion {
            proof: vec![self.at_link(&user.first, None, format!("{} uses it", show(user.file)))],
            options,
            answers,
            ..blank(
                QuestionKind::Choose,
                format!("Which of these files uses something from {}?", show(f)),
                format!(
                    "{} does, for the first time on line {}.",
                    show(user.file),
                    user.first.line
                ),
            )
        })
    }
}
