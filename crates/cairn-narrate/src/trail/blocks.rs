//! The data blocks of a prompt.
//!
//! Text of the repository reaches the agent only inside them. Every line of it
//! has a mark in front and no line break in it, so nothing in the repository can
//! end a block, and the rules say that what is in a block is data.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::ops::RangeInclusive;

use cairn_core::trail::Trail;
use cairn_core::{NodeKind, Span};

use super::answer::{Outline, Place};
use super::found::Found;
use super::ground::Ground;
use super::{Material, Use};
use crate::narration::input::word;
use crate::narration::prompt::one_line;
use crate::progress::count;

/// The most lines of the README that are shown.
const README_LINES: usize = 60;

/// The most bytes of one entry of a list, and of one line of code.
const ENTRY_BYTES: usize = 1200;
const LINE_BYTES: usize = 400;

/// How many percent of the room of a request that reads a batch its files have.
const BATCH_FILES: usize = 70;

/// The most names shown of one file where there is no room for all, and how many
/// of them with what their comments say.
const NAMES: usize = 12;
const TOLD: usize = 4;
const TOLD_BYTES: usize = 90;

/// The most names shown of one module, and of the modules it uses.
const MODULE_NAMES: usize = 5;
const MODULE_USES: usize = 4;

/// The most bytes of what was found out about one module.
const MODULE_BYTES: usize = 300;

/// How far above a symbol its comment is looked for.
const COMMENT_LINES: usize = 15;

/// The most symbols listed that one calls, or that call it.
const NEIGHBOURS: usize = 12;

/// The blocks of one prompt.
pub(super) struct Blocks<'a> {
    material: &'a Material<'a>,
    ground: &'a Ground<'a>,
    /// About how many bytes there is room for.
    room: usize,
    out: String,
}

impl<'a> Blocks<'a> {
    pub fn new(material: &'a Material<'a>, ground: &'a Ground<'a>, room: usize) -> Self {
        Self {
            material,
            ground,
            room,
            out: String::new(),
        }
    }

    pub fn finish(self) -> String {
        self.out
    }

    /// `percent` of the room.
    fn share(&self, percent: usize) -> usize {
        self.room / 100 * percent
    }

    /// A block of entries, cut off after `max` bytes.
    fn list(&mut self, name: &str, max: usize, lines: impl IntoIterator<Item = String>) {
        let lines = lines.into_iter();
        let lines = lines.map(|line| cut(&one_line(line.trim_end()), ENTRY_BYTES));
        self.whole(name, max, lines);
    }

    /// A block of entries that are one line each, cut off after `max` bytes.
    fn whole(&mut self, name: &str, max: usize, lines: impl IntoIterator<Item = String>) {
        let mut text = String::new();
        for line in lines {
            if text.len() + line.len() > max {
                break;
            }
            let _ = writeln!(text, "- {line}");
        }
        if !text.is_empty() {
            let _ = write!(self.out, "BEGIN {name}\n{text}END {name}\n\n");
        }
    }

    pub fn repository(&mut self) {
        let atlas = self.ground.atlas;
        let symbols: usize = atlas.files.iter().map(|f| f.symbols.len()).sum();
        let lines = [
            format!("name: {}", self.material.atlas.name),
            format!("{} files, {symbols} symbols", atlas.files.len()),
        ];
        self.list("REPOSITORY", usize::MAX, lines);
    }

    pub fn readme(&mut self) {
        let Some(text) = self.material.readme else {
            return;
        };
        let lines = text.lines().filter(|l| !l.trim().is_empty());
        let lines: Vec<String> = lines.take(README_LINES).map(str::to_owned).collect();
        self.list("README", self.share(6), lines);
    }

    /// How the graph alone divides the codebase, and one chain of calls through
    /// it: `made` is the trail without the agent's file.
    pub fn first_look(&mut self, made: &Trail) {
        let atlas = self.ground.atlas;
        let mut files = vec![0; atlas.layers.len()];
        for file in &atlas.files {
            files[file.layer as usize] += 1;
        }
        let layers = atlas.layers.iter().zip(files);
        let layers: Vec<String> = layers
            .map(|(l, n)| format!("{} | {} | {}", l.title, l.summary, count(n, "file")))
            .collect();
        self.list("AREAS", self.share(6), layers);
        if let Some(stack) = &made.stack {
            let parts = stack.parts.iter();
            let parts: Vec<String> = parts
                .map(|p| {
                    let uses = stack.uses.iter().filter(|u| u.from == p.id);
                    let uses: Vec<&str> = uses.map(|u| u.to.as_str()).collect();
                    format!(
                        "{} | {} | uses {}",
                        p.id,
                        p.paths.join(", "),
                        or_none(&uses)
                    )
                })
                .collect();
            self.list("PARTS BY THE CODE", self.share(6), parts);
        }
        if let Some(flow) = made.flows.first() {
            let steps = flow.steps.iter().filter(|s| !s.returns);
            let steps: Vec<String> = steps
                .filter_map(|s| {
                    let at = s.at.as_ref()?;
                    Some(format!("{} | {}", at.file, s.message))
                })
                .collect();
            self.list("A CHAIN OF CALLS", self.share(4), steps);
        }
        let entries: Vec<String> = atlas
            .entry_points
            .iter()
            .take(20)
            .map(|&s| self.symbol_line(s as usize))
            .collect();
        self.list("WHERE EXECUTION STARTS", self.share(3), entries);
    }

    /// `file | name`.
    fn symbol_line(&self, s: usize) -> String {
        let g = self.ground;
        format!("{} | {}", g.file(g.file_of(s)).path, g.name(s))
    }

    /// `path | files | names | the modules it uses`, for every module of the
    /// product, with what it is instead of the names where that was `found`. Where
    /// there is no room for all of that the smallest have only their path, and
    /// where there is none for that they are counted.
    pub fn modules(&mut self, percent: usize, found: &Found) {
        let g = self.ground;
        if g.modules().len() < 2 {
            return;
        }
        let path = |m: usize| Some(g.modules()[m].path.as_str()).filter(|p| !p.is_empty());
        let mut shown: Vec<(usize, String)> = (0..g.modules().len())
            .map(|m| {
                let path = shown_path(&g.modules()[m].path);
                (
                    m,
                    format!("{path} | {}", count(g.modules()[m].files.len(), "file")),
                )
            })
            .collect();
        shown.sort_by_key(|&(m, _)| {
            let module = &g.modules()[m];
            (!module.is_main(), Reverse(module.files.len()), m)
        });
        let mut room = self.share(percent);
        let fits = |(_, line): &&(usize, String)| {
            let left = room.checked_sub(line.len() + 3);
            room = left.unwrap_or(room);
            left.is_some()
        };
        let named = shown.iter().take_while(fits).count();
        let left_out = shown.split_off(named).len();
        let uses = g.module_uses();
        for (m, line) in &mut shown {
            let module = &g.modules()[*m];
            let names = match found.modules.get(&module.path) {
                Some(says) => cut(says, MODULE_BYTES),
                None => g.names_of(module, MODULE_NAMES).join(", "),
            };
            let used = uses[*m].iter().filter_map(|&u| path(u)).take(MODULE_USES);
            let used: Vec<&str> = used.collect();
            let mut more = format!(" | {}", one_line(&names));
            if !used.is_empty() {
                let _ = write!(more, " | uses {}", used.join(", "));
            }
            let Some(left) = room.checked_sub(more.len()) else {
                break;
            };
            room = left;
            line.push_str(&more);
        }
        shown.sort_unstable_by_key(|(m, _)| *m);
        let mut lines: Vec<String> = shown.into_iter().map(|(_, line)| line).collect();
        if left_out > 0 {
            lines.push(format!("and {left_out} more, smaller ones"));
        }
        self.list("MODULES", usize::MAX, lines);
    }

    /// The files with what they say of themselves and what is in them: all the
    /// names in the files of the product when there is room for that, else the
    /// first of each. When there is no room for all files, those with the fewest
    /// links are counted and not named.
    pub fn files(&mut self, percent: usize) {
        let g = self.ground;
        let max = self.share(percent);
        let whole = self.sized().iter().map(|(_, bytes)| bytes).sum::<usize>() <= max;
        let (mut shown, mut left, mut bytes) = (Vec::new(), 0, 0);
        for f in g.spread() {
            let line = if whole && g.is_told(f) {
                self.whole_file(f)
            } else {
                self.file_line(f)
            };
            if bytes + line.len() > max {
                left += 1;
                continue;
            }
            bytes += line.len() + 3;
            shown.push((f, line));
        }
        shown.sort_unstable_by_key(|(f, _)| *f);
        let mut lines: Vec<String> = shown.into_iter().map(|(_, line)| line).collect();
        if left > 0 {
            lines.push(format!(
                "and {} more that little else uses",
                count(left, "file")
            ));
        }
        let tests = g.atlas.files.len() - g.ranked().len();
        if tests > 0 {
            lines.push(format!("and {} of tests", count(tests, "file")));
        }
        self.whole("FILES", usize::MAX, lines);
    }

    /// The modules of a batch of `files`, with how many of their files it has.
    pub fn modules_of(&mut self, files: &[usize]) {
        let g = self.ground;
        let modules = g.modules_of(files).into_iter().map(|m| {
            let module = &g.modules()[m];
            let here = module.files.iter().filter(|f| files.contains(f)).count();
            format!("{} | {}", shown_path(&module.path), count(here, "file"))
        });
        let modules: Vec<String> = modules.collect();
        self.list("MODULES", usize::MAX, modules);
    }

    /// A batch of `files`, each with every name in it.
    pub fn batch(&mut self, files: &[usize]) {
        let lines: Vec<String> = files.iter().map(|&f| self.whole_file(f)).collect();
        self.whole("FILES", usize::MAX, lines);
    }

    /// The most bytes that the files of a batch take.
    pub fn batch_bytes(&self) -> usize {
        self.share(BATCH_FILES)
    }

    /// The files of the product, and how much room each takes with every name.
    pub fn sized(&self) -> Vec<(usize, usize)> {
        let files = (0..self.ground.atlas.files.len()).filter(|&f| self.ground.is_told(f));
        files.map(|f| (f, self.whole_file(f).len() + 3)).collect()
    }

    /// The flows and the ideas that were found before.
    pub fn found(&mut self, percent: usize, found: &Found) {
        let key = |key: &[Place]| {
            let names = key.iter().map(|p| format!("{} {}", p.f, p.s));
            names.collect::<Vec<_>>().join(", ")
        };
        let flows = found.flows.iter();
        let flows = flows.map(|f| format!("{} | {} | {} | {}", f.id, f.title, f.ask, key(&f.key)));
        let flows: Vec<String> = flows.collect();
        self.list("FLOWS FOUND", self.share(percent) / 3 * 2, flows);
        let ideas = found.ideas.iter();
        let ideas = ideas.map(|i| format!("{} | {} | {}", i.title, i.about, key(&i.key)));
        let ideas: Vec<String> = ideas.collect();
        self.list("IDEAS FOUND", self.share(percent) / 3, ideas);
    }

    /// `path | lines | summary | names`, with the first names only.
    fn file_line(&self, f: usize) -> String {
        let names: Vec<String> = self.names_in(f, TOLD).take(NAMES).collect();
        let line = format!("{}{}", self.about_file(f), names.join(", "));
        cut(&line, ENTRY_BYTES)
    }

    /// `path | lines | summary | names`, with every name. Of a file that does not
    /// fit even a batch of its own, how many more there are.
    fn whole_file(&self, f: usize) -> String {
        const MORE: usize = 40;
        let max = self.batch_bytes().saturating_sub(MORE);
        let mut line = cut(&self.about_file(f), ENTRY_BYTES);
        let mut names = self.names_in(f, NAMES).enumerate();
        while let Some((i, name)) = names.next() {
            if line.len() + name.len() + 2 > max {
                let _ = write!(line, ", and {} more names", names.count() + 1);
                break;
            }
            line.push_str(if i == 0 { "" } else { ", " });
            line.push_str(&name);
        }
        line
    }

    /// `path | lines | summary | `.
    fn about_file(&self, f: usize) -> String {
        let file = self.ground.file(f);
        let says = file.summary.as_deref().unwrap_or("");
        one_line(&format!("{} | {} lines | {says} | ", file.path, file.lines))
    }

    /// The names in a file with their kinds, the first `told` with what their
    /// comments say.
    fn names_in(&self, f: usize, told: usize) -> impl Iterator<Item = String> {
        let g = self.ground;
        let symbols = g.symbols_of(f).into_iter();
        let symbols = symbols.filter(|&s| g.symbol(s).kind != NodeKind::Variant);
        symbols.enumerate().map(move |(i, s)| {
            let symbol = g.symbol(s);
            let says = symbol.summary.as_deref().filter(|_| i < told);
            let says = says.map_or_else(String::new, |t| format!(": {}", cut(t, TOLD_BYTES)));
            one_line(&format!("{} ({}{says})", g.name(s), word(&symbol.kind)))
        })
    }

    /// Which file uses which, the strongest links first. Only those from or to
    /// one of `files`, when there are any.
    pub fn links(&mut self, percent: usize, files: &[usize]) {
        let g = self.ground;
        let files: HashSet<usize> = files.iter().copied().collect();
        let lines: Vec<String> = g
            .links()
            .iter()
            .filter(|(a, b, _)| files.is_empty() || files.contains(a) || files.contains(b))
            .take(400)
            .map(|&(a, b, n)| format!("{} uses {} ({n})", g.file(a).path, g.file(b).path))
            .collect();
        self.list("LINKS BETWEEN FILES", self.share(percent), lines);
    }

    /// The boxes of the big picture with their arrows.
    pub fn boxes(&mut self, outline: &Outline) {
        let boxes = outline.boxes.iter().map(|b| {
            let files = if b.outside && b.paths.is_empty() {
                "outside the program".to_owned()
            } else {
                b.paths.join(", ")
            };
            format!("{} | {} | {} | {files}", b.id, b.title, b.summary)
        });
        let boxes: Vec<String> = boxes.collect();
        self.list("BOXES", usize::MAX, boxes);
        let arrows = outline.links.iter();
        let arrows: Vec<String> = arrows.map(|a| format!("{} to {}", a.from, a.to)).collect();
        self.list("ARROWS", usize::MAX, arrows);
    }

    /// The parts of the stack, and which one uses which.
    pub fn parts(&mut self, outline: &Outline, uses: &[Use]) {
        let parts = outline.parts.iter();
        let parts: Vec<String> = parts
            .map(|p| {
                let paths = p.paths.join(", ");
                format!("{} | {} | {} | {paths}", p.id, p.title, p.summary)
            })
            .collect();
        self.list("PARTS", usize::MAX, parts);
        let uses = uses.iter().map(|u| {
            let arrow = if u.drawn { "" } else { ", without an arrow" };
            format!("{} uses {}{arrow}", u.from, u.to)
        });
        let uses: Vec<String> = uses.collect();
        self.list("USES", usize::MAX, uses);
    }

    pub fn purposes(&mut self, outline: &Outline) {
        let purposes = outline.purposes.iter();
        let purposes: Vec<String> = purposes
            .map(|p| format!("{} | {} | {}", p.id, p.title, p.summary))
            .collect();
        self.list("PURPOSES", usize::MAX, purposes);
    }

    /// What the chapter is to be about, an entry for each subject.
    pub fn subjects(&mut self, name: &str, subjects: impl IntoIterator<Item = String>) {
        let subjects: Vec<String> = subjects.into_iter().collect();
        self.list(name, usize::MAX, subjects);
    }

    /// The code of `places`, and then of what they call when `along`, as long as
    /// there is room. A symbol comes with the comment above it, and `tops` adds
    /// the comment that opens a file.
    pub fn code(
        &mut self,
        places: &[Place],
        lines: usize,
        percent: usize,
        tops: bool,
        along: bool,
    ) {
        let g = self.ground;
        let max = self.out.len() + self.share(percent);
        let mut shown: Vec<(String, RangeInclusive<usize>)> = Vec::new();
        let mut symbols = Vec::new();
        let mut files = HashSet::new();
        for place in places {
            let Ok(at) = self.material.code.find(place) else {
                continue;
            };
            if tops && files.insert(at.file.clone()) {
                self.top(&at.file, max);
            }
            let symbol = g.at(&at);
            symbols.extend(symbol);
            let name = symbol.map(|s| g.name(s));
            let span = at.span.unwrap_or(Span {
                start: 1,
                end: u32::MAX,
            });
            self.excerpt(&at.file, name.as_deref(), span, lines, max, &mut shown);
        }
        if along {
            let known: HashSet<usize> = symbols.iter().copied().collect();
            let mut more = HashSet::new();
            for next in symbols.iter().flat_map(|&s| g.calls(s)) {
                if !known.contains(&next) && more.insert(next) {
                    let path = &g.file(g.file_of(next)).path;
                    let (name, span) = (g.name(next), g.symbol(next).span);
                    self.excerpt(path, Some(&name), span, lines, max, &mut shown);
                }
            }
        }
        self.neighbours(&symbols);
    }

    /// The comment that opens a file.
    fn top(&mut self, path: &str, max: usize) {
        let Some(text) = self.material.text(path) else {
            return;
        };
        let lines: Vec<&str> = text
            .lines()
            .take(COMMENT_LINES)
            // An attribute belongs to what comes after it.
            .take_while(|l| is_comment(l) && !l.starts_with("#["))
            .collect();
        if !lines.is_empty() {
            self.code_block(&format!("{path} | the top of the file"), &lines, max);
        }
    }

    fn excerpt(
        &mut self,
        path: &str,
        name: Option<&str>,
        span: Span,
        most: usize,
        max: usize,
        shown: &mut Vec<(String, RangeInclusive<usize>)>,
    ) {
        let Some(text) = self.material.text(path) else {
            return;
        };
        let all: Vec<&str> = text.lines().collect();
        let end = (span.end as usize).min(all.len());
        let Some(start) = (span.start as usize).checked_sub(1).filter(|s| *s < end) else {
            return;
        };
        if shown
            .iter()
            .any(|(p, s)| p == path && *s.start() <= start && end <= *s.end())
        {
            return;
        }
        let above = all[..start].iter().rev().take(COMMENT_LINES);
        let above = above.take_while(|l| is_comment(l)).count();
        let start = start - above;
        let cut_at = end.min(start + most + above);
        let mut title = path.to_owned();
        if let Some(name) = name {
            title.push_str(" | ");
            title.push_str(name);
        }
        if cut_at < end {
            let _ = write!(
                title,
                " | its first {} lines of {}",
                cut_at - start,
                end - start
            );
        }
        if self.code_block(&title, &all[start..cut_at], max) {
            shown.push((path.to_owned(), start..=cut_at));
        }
    }

    /// Whether there was room for it.
    fn code_block(&mut self, title: &str, lines: &[&str], max: usize) -> bool {
        let mut text = format!("BEGIN CODE {}\n", one_line(title));
        for line in lines {
            let _ = writeln!(text, "| {}", cut(&one_line(line), LINE_BYTES));
        }
        text.push_str("END CODE\n\n");
        let fits = self.out.len() + text.len() <= max;
        if fits {
            self.out.push_str(&text);
        }
        fits
    }

    /// Who calls what, for symbols whose code was shown.
    fn neighbours(&mut self, symbols: &[usize]) {
        let g = self.ground;
        let mut lines = Vec::new();
        let mut seen = HashSet::new();
        for &s in symbols.iter().filter(|s| seen.insert(**s)) {
            let line = |others: Vec<usize>, says: &str| {
                let more = others.len().saturating_sub(NEIGHBOURS);
                let names = others.iter().take(NEIGHBOURS);
                let names: Vec<String> = names
                    .map(|&o| format!("{} in {}", g.name(o), g.file(g.file_of(o)).path))
                    .collect();
                let more = if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                };
                format!("{} {says} {}{more}", g.name(s), names.join(", "))
            };
            let calls: Vec<usize> = g.calls(s).collect();
            if !calls.is_empty() {
                lines.push(line(calls, "calls"));
            }
            let callers: Vec<usize> = g.callers(s).collect();
            if !callers.is_empty() {
                lines.push(line(callers, "is called by"));
            }
        }
        self.list("CALLS", self.share(8), lines);
    }

    /// The tests that use the files of `places`.
    pub fn tests(&mut self, places: &[Place]) {
        let g = self.ground;
        let files = places.iter().filter_map(|p| g.find_file(&p.f)).collect();
        let tests: Vec<String> = g
            .tests_of(&files)
            .into_iter()
            .take(20)
            .map(|f| g.file(f).path.clone())
            .collect();
        self.list("TESTS OF THIS CODE", self.share(3), tests);
    }

    /// The earlier answer and what is wrong with it.
    pub fn sent_back(answer: &str, faults: &[String]) -> String {
        let mut out = format!(
            "\nBEGIN YOUR ANSWER\n- {}\nEND YOUR ANSWER\n\nBEGIN PROBLEMS\n",
            one_line(answer)
        );
        for fault in faults {
            let _ = writeln!(out, "- {}", one_line(fault));
        }
        out.push_str("END PROBLEMS\n");
        out
    }
}

/// `text` up to about `max` bytes.
fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let end = (0..=max).rev().find(|&i| text.is_char_boundary(i));
    format!("{}…", &text[..end.unwrap_or(0)])
}

/// Whether a line above some code belongs to it: a comment or an attribute.
fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "/*", "*", "#", "@", "\"\"\""]
        .iter()
        .any(|mark| line.starts_with(mark))
}

/// The path of a module as a prompt has it.
pub(super) fn shown_path(path: &str) -> &str {
    if path.is_empty() {
        "(the top folder)"
    } else {
        path
    }
}

fn or_none(names: &[&str]) -> String {
    if names.is_empty() {
        "nothing".to_owned()
    } else {
        names.join(", ")
    }
}
