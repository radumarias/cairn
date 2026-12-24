//! An atlas made easy to ask: which symbol is where, what uses it, which
//! files use a file, and what stands on a line.

use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use cairn_core::atlas::{Atlas, AtlasFile, AtlasSymbol};
use cairn_core::trail::Anchor;
use cairn_core::{Confidence, NodeCategory, NodeId, NodeKind, Relation, Span};
use cairn_graph::load::{Graph, SourceRoots};

use crate::atlas::read_text;

use super::words::code;

/// How far below the line of an import the name it brings in can stand, when
/// the import is spread over several lines.
const IMPORT_LINES: u32 = 40;

/// One link of the atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Link {
    source: i32,
    target: i32,
    calls: bool,
    confidence: u32,
    score: u32,
    /// The line of the link in the file of its source. 0 when nobody knows it.
    pub line: u32,
}

impl Link {
    /// The symbol it leaves. `None` when a file does.
    pub fn from(&self) -> Option<usize> {
        usize::try_from(self.source).ok()
    }

    /// The symbol it reaches.
    pub fn to(&self) -> Option<usize> {
        usize::try_from(self.target).ok()
    }
}

/// The links between two files, counted from one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Neighbour {
    /// The other file.
    pub file: usize,
    /// How many links there are.
    pub count: usize,
    /// The first of them.
    pub first: Link,
}

/// The text of a file, split into lines.
type Lines = Rc<Vec<String>>;

/// An [`Atlas`] with everything looked up in advance. Symbols and files go by
/// their numbers in the atlas.
pub(super) struct Index<'a> {
    pub atlas: &'a Atlas,
    roots: &'a SourceRoots,
    symbols: Vec<(usize, &'a AtlasSymbol)>,
    first_symbol: Vec<usize>,
    by_id: HashMap<&'a NodeId, usize>,
    out: Vec<Vec<Link>>,
    into: Vec<Vec<Link>>,
    uses: Vec<Vec<Neighbour>>,
    used_by: Vec<Vec<Neighbour>>,
    children: Vec<Vec<usize>>,
    /// How many files a path ends the same way as.
    ends: HashMap<&'a str, usize>,
    text: RefCell<HashMap<usize, Option<Lines>>>,
    names: OnceCell<HashMap<(String, NodeKind), usize>>,
    /// The share of the calls that were worked out and not seen, in per cent.
    pub inferred_calls: u32,
}

impl<'a> Index<'a> {
    pub fn new(atlas: &'a Atlas, graph: &Graph, roots: &'a SourceRoots) -> Self {
        let mut symbols = Vec::new();
        let mut first_symbol = Vec::with_capacity(atlas.files.len());
        for (f, file) in atlas.files.iter().enumerate() {
            first_symbol.push(symbols.len());
            symbols.extend(file.symbols.iter().map(|s| (f, s)));
        }
        let by_id: HashMap<&NodeId, usize> = symbols.iter().map(|(_, s)| &s.id).zip(0..).collect();

        let mut children = vec![Vec::new(); symbols.len()];
        for edge in graph.edges().filter(|e| e.relation.is_containment()) {
            if let (Some(&a), Some(&b)) = (by_id.get(&edge.source), by_id.get(&edge.target)) {
                children[a].push(b);
            }
        }

        let mut ends = HashMap::new();
        for file in &atlas.files {
            for end in endings(&file.path) {
                *ends.entry(end).or_insert(0) += 1;
            }
        }

        let mut index = Self {
            atlas,
            roots,
            out: vec![Vec::new(); symbols.len()],
            into: vec![Vec::new(); symbols.len()],
            uses: vec![Vec::new(); atlas.files.len()],
            used_by: vec![Vec::new(); atlas.files.len()],
            symbols,
            first_symbol,
            by_id,
            children,
            ends,
            text: RefCell::default(),
            names: OnceCell::new(),
            inferred_calls: 0,
        };
        index.link();
        index
    }

    fn link(&mut self) {
        let l = &self.atlas.links;
        let calls: Vec<bool> = l.relations.iter().map(Relation::is_call).collect();
        let (mut called, mut inferred) = (0_usize, 0);
        let mut uses = vec![HashMap::<usize, usize>::new(); self.atlas.files.len()];
        let mut used_by = uses.clone();
        for i in 0..l.source.len() {
            let link = Link {
                source: l.source[i],
                target: l.target[i],
                calls: calls[l.relation[i] as usize],
                confidence: l.confidence[i],
                score: l.score[i],
                line: l.line[i],
            };
            if link.calls {
                called += 1;
                let how = &l.confidences[link.confidence as usize];
                inferred += usize::from(*how == Confidence::Inferred);
            }
            if let Some(s) = link.from() {
                self.out[s].push(link);
            }
            if let Some(s) = link.to() {
                self.into[s].push(link);
            }
            let (a, b) = (self.file_of_end(link.source), self.file_of_end(link.target));
            if a != b {
                add(&mut self.uses[a], &mut uses[a], b, link);
                add(&mut self.used_by[b], &mut used_by[b], a, link);
            }
        }
        if let Some(percent) = (100 * inferred + called / 2).checked_div(called) {
            self.inferred_calls = u32::try_from(percent).unwrap_or(100);
        }
    }

    fn file_of_end(&self, end: i32) -> usize {
        match usize::try_from(end) {
            Ok(symbol) => self.symbols[symbol].0,
            Err(_) => (-1 - end).unsigned_abs() as usize,
        }
    }

    /// The file a link stands in.
    pub fn user_of(&self, link: &Link) -> usize {
        self.file_of_end(link.source)
    }

    // ---- symbols

    pub fn symbol_count(&self) -> usize {
        self.symbols.len()
    }

    pub fn symbol(&self, s: usize) -> &'a AtlasSymbol {
        self.symbols[s].1
    }

    pub fn find(&self, id: &NodeId) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    /// The file a symbol is in.
    pub fn file_of(&self, s: usize) -> usize {
        self.symbols[s].0
    }

    /// The symbols of a file.
    pub fn symbols_of(&self, f: usize) -> std::ops::Range<usize> {
        let first = self.first_symbol[f];
        first..first + self.file(f).symbols.len()
    }

    /// What a symbol holds: the methods of a type, the variants of an enum.
    pub fn children(&self, s: usize) -> &[usize] {
        &self.children[s]
    }

    pub fn is_test(&self, s: usize) -> bool {
        self.symbol(s).kind == NodeKind::Test || self.file_is_test(self.file_of(s))
    }

    /// Whether its name is one that the code gives it. graphify names some
    /// nodes after a comment.
    pub fn is_named(&self, s: usize) -> bool {
        !self.symbol(s).name.contains(char::is_whitespace)
    }

    /// Whether another file uses it.
    pub fn is_used_outside(&self, s: usize) -> bool {
        let own = self.file_of(s);
        self.into[s].iter().any(|l| self.user_of(l) != own)
    }

    /// Whether it is code that runs when it is called.
    pub fn is_function(&self, s: usize) -> bool {
        matches!(self.symbol(s).kind, NodeKind::Function | NodeKind::Method)
    }

    /// The name as a lesson says it: a method with the type it belongs to.
    pub fn name(&self, s: usize) -> String {
        let symbol = self.symbol(s);
        match &symbol.owner {
            Some(owner) if *owner != symbol.name => {
                let rust = extension(&self.file(self.file_of(s)).path) == "rs";
                let between = if rust { "::" } else { "." };
                format!("{owner}{between}{}", symbol.name)
            }
            _ => symbol.name.clone(),
        }
    }

    /// The links that reach a symbol.
    pub fn into(&self, s: usize) -> &[Link] {
        &self.into[s]
    }

    /// The calls a symbol makes to other symbols.
    pub fn calls(&self, s: usize) -> impl Iterator<Item = &Link> {
        self.out[s].iter().filter(|l| l.calls && l.to().is_some())
    }

    /// The calls of a symbol by other symbols.
    pub fn callers(&self, s: usize) -> impl Iterator<Item = &Link> {
        self.into[s]
            .iter()
            .filter(|l| l.calls && l.from().is_some())
    }

    /// The files outside its own that use a symbol, the one with most links
    /// first.
    pub fn files_using(&self, s: usize) -> Vec<Neighbour> {
        let own = self.file_of(s);
        let (mut list, mut at) = (Vec::new(), HashMap::new());
        for link in &self.into[s] {
            let file = self.file_of_end(link.source);
            if file != own {
                add(&mut list, &mut at, file, *link);
            }
        }
        list
    }

    // ---- files

    pub fn file(&self, f: usize) -> &'a AtlasFile {
        &self.atlas.files[f]
    }

    pub fn find_file(&self, path: &str) -> Option<usize> {
        let files = &self.atlas.files;
        files.binary_search_by(|f| f.path.as_str().cmp(path)).ok()
    }

    pub fn file_is_test(&self, f: usize) -> bool {
        self.file(f).category == NodeCategory::Test
    }

    /// The other files a file uses, in the order the graph first says so.
    pub fn uses(&self, f: usize) -> &[Neighbour] {
        &self.uses[f]
    }

    /// The other files that use a file.
    pub fn used_by(&self, f: usize) -> &[Neighbour] {
        &self.used_by[f]
    }

    /// The shortest end of a path that no other file shares. `mod.rs` and its
    /// like say nothing without their folder.
    pub fn short(&self, f: usize) -> &'a str {
        let path = self.file(f).path.as_str();
        let name = path.rsplit('/').next().unwrap_or(path);
        let least = usize::from(matches!(name, "mod.rs" | "__init__.py" | "index.ts"));
        endings(path)
            .enumerate()
            .find(|(i, end)| *i >= least && self.ends[end] == 1)
            .map_or(path, |(_, end)| end)
    }

    /// What a file is called in code that imports it: the folder for
    /// `mod.rs` and its like.
    pub fn stem(&self, f: usize) -> &'a str {
        let path = self.file(f).path.as_str();
        let (dirs, name) = path.rsplit_once('/').unwrap_or(("", path));
        let stem = name.split_once('.').map_or(name, |(s, _)| s);
        if matches!(stem, "mod" | "__init__" | "index") && !dirs.is_empty() {
            dirs.rsplit('/').next().unwrap_or(dirs)
        } else {
            stem
        }
    }

    // ---- the text

    fn lines(&self, f: usize) -> Option<Lines> {
        let mut texts = self.text.borrow_mut();
        let read = || {
            let text = read_text(self.roots, &self.file(f).path)?;
            Some(Rc::new(text.lines().map(str::to_owned).collect()))
        };
        texts.entry(f).or_insert_with(read).clone()
    }

    /// Whether `name` stands in a file as a word, inside `span` when one is
    /// given. A file that cannot be read may have it.
    pub fn mentions(&self, f: usize, span: Option<Span>, name: &str) -> bool {
        let Some(lines) = self.lines(f) else {
            return true;
        };
        numbered(&lines, span).any(|(_, l)| has_word(l, name))
    }

    /// The lines that hold `text`, inside `span` when one is given. None for an
    /// empty text and for a file that cannot be read.
    pub fn lines_with(&self, f: usize, span: Option<Span>, text: &str) -> Vec<u32> {
        let Some(lines) = self.lines(f).filter(|_| !text.trim().is_empty()) else {
            return Vec::new();
        };
        let with = numbered(&lines, span).filter(|(_, l)| l.contains(text));
        with.map(|(n, _)| n).collect()
    }

    /// The line where the comment and the attributes above `line` begin.
    pub fn widened(&self, f: usize, line: u32) -> u32 {
        let Some(lines) = self.lines(f) else {
            return line;
        };
        let belongs = |l: &String| {
            let l = l.trim_start();
            ["///", "//!", "/**", "*", "#[", "@"]
                .iter()
                .any(|mark| l.starts_with(mark))
        };
        let above = lines.iter().take(line.saturating_sub(1) as usize);
        let above = above.rev().take_while(|l| belongs(l)).count();
        line - u32::try_from(above).unwrap_or(0)
    }

    /// The line where a link names `name`: its own line, or one a little below
    /// when an import is spread over several. `None` when the text does not
    /// bear the link out.
    pub fn line_naming(&self, link: &Link, name: &str) -> Option<u32> {
        let lines = self.lines(self.user_of(link))?;
        let end = match link.from() {
            Some(s) => self.symbol(s).span.end,
            None => link.line.saturating_add(IMPORT_LINES),
        };
        if link.line == 0 {
            return None;
        }
        let from = link.line as usize - 1;
        let within = lines.iter().take(end as usize).skip(from);
        within
            .zip(link.line..)
            .take(IMPORT_LINES as usize)
            .find(|(l, _)| has_word(l, name))
            .map(|(_, n)| n)
    }

    /// Whether a line of `s` that is none of `known` reads like a call of `name`.
    pub fn calls_elsewhere(&self, s: usize, name: &str, known: &BTreeSet<u32>) -> bool {
        let symbol = self.symbol(s);
        let Some(lines) = self.lines(self.file_of(s)) else {
            return true;
        };
        numbered(&lines, Some(symbol.span))
            // A function can have the name of the one it calls. Its own line is no call.
            .filter(|(n, _)| *n != symbol.span.start || symbol.name != name)
            .any(|(n, l)| !known.contains(&n) && has_call(l, name))
    }

    // ---- places

    /// The whole of a symbol.
    pub fn at_symbol(&self, s: usize, note: impl Into<String>) -> Anchor {
        let symbol = self.symbol(s);
        Anchor {
            file: self.file(self.file_of(s)).path.clone(),
            span: Some(symbol.span),
            node: Some(symbol.id.clone()),
            note: Some(note.into()),
            confidence: None,
            score: None,
        }
    }

    /// The whole of a file.
    pub fn at_file(&self, f: usize, note: impl Into<String>) -> Anchor {
        let file = self.file(f);
        Anchor {
            file: file.path.clone(),
            span: (file.lines > 0).then_some(Span {
                start: 1,
                end: file.lines,
            }),
            node: None,
            note: Some(note.into()),
            confidence: None,
            score: None,
        }
    }

    /// The line of a link, or `line` when it is known better.
    pub fn at_link(&self, link: &Link, line: Option<u32>, note: impl Into<String>) -> Anchor {
        let line = line.unwrap_or(link.line);
        Anchor {
            file: self.file(self.user_of(link)).path.clone(),
            span: (line > 0).then_some(Span {
                start: line,
                end: line,
            }),
            node: None,
            note: Some(note.into()),
            confidence: Some(self.confidence(link)),
            score: Some(f64::from(link.score) / 100.0),
        }
    }

    pub fn confidence(&self, link: &Link) -> Confidence {
        self.atlas.links.confidences[link.confidence as usize]
    }

    pub fn is_inferred(&self, link: &Link) -> bool {
        self.confidence(link) == Confidence::Inferred
    }

    /// The score of a link from 0 to 1.
    pub fn score(link: &Link) -> f64 {
        f64::from(link.score) / 100.0
    }

    /// A file's short name in backticks.
    pub fn file_code(&self, f: usize) -> String {
        code(self.short(f))
    }

    /// The files that use `list`, sorted by how much, most first.
    pub fn by_count(list: &[Neighbour]) -> Vec<Neighbour> {
        let mut list = list.to_vec();
        list.sort_by_key(|n| Reverse(n.count));
        list
    }

    /// How many symbols of the codebase have this name.
    pub fn named(&self, name: &str, kind: NodeKind) -> usize {
        let names = self.names.get_or_init(|| {
            let mut names = HashMap::new();
            for s in 0..self.symbols.len() {
                *names
                    .entry((self.name(s), self.symbol(s).kind))
                    .or_insert(0) += 1;
            }
            names
        });
        names.get(&(name.to_owned(), kind)).copied().unwrap_or(0)
    }
}

fn add(list: &mut Vec<Neighbour>, at: &mut HashMap<usize, usize>, file: usize, link: Link) {
    let i = *at.entry(file).or_insert_with(|| {
        list.push(Neighbour {
            file,
            count: 0,
            first: link,
        });
        list.len() - 1
    });
    list[i].count += 1;
}

pub(super) fn extension(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or("", |(_, e)| e)
}

/// The ends of a path, shortest first: `c.rs`, `b/c.rs`, `a/b/c.rs`.
fn endings(path: &str) -> impl Iterator<Item = &str> {
    let cuts = path.rmatch_indices('/').map(|(i, _)| i + 1);
    cuts.chain([0]).map(|i| &path[i..])
}

/// The lines inside `span`, or all of them, each with its number.
fn numbered(lines: &[String], span: Option<Span>) -> impl Iterator<Item = (u32, &String)> {
    let (from, to) = span.map_or((1, u32::MAX), |s| (s.start.max(1), s.end));
    let to = lines.len().min(to as usize);
    let inside = lines.get(from as usize - 1..to).unwrap_or_default();
    (from..).zip(inside)
}

/// Whether `word` stands in `line` and is not part of a longer name.
fn has_word(line: &str, word: &str) -> bool {
    !word.is_empty()
        && line.match_indices(word).any(|(i, _)| {
            !in_name(line[..i].chars().next_back())
                && !in_name(line[i + word.len()..].chars().next())
        })
}

/// Whether a name goes on with this character.
fn in_name(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// Whether `line` has `name` with a bracket behind it, also after `::<T>`.
fn has_call(line: &str, name: &str) -> bool {
    // Where the last `<T>(` ends. A stranger's line can begin a million of them.
    let typed = line.rfind(">(");
    !name.is_empty()
        && line.match_indices(name).any(|(i, _)| {
            let rest = line[i + name.len()..].trim_start();
            let rest = rest.strip_prefix("::").unwrap_or(rest);
            let called = if rest.starts_with('<') {
                typed.is_some_and(|end| end > line.len() - rest.len())
            } else {
                rest.starts_with('(')
            };
            called && !in_name(line[..i].chars().next_back())
        })
}

/// Hands out ids that are never the same twice.
#[derive(Debug, Default)]
pub(super) struct Ids(HashSet<String>);

impl Ids {
    /// `id`, or with a number behind it when it is taken.
    pub fn take(&mut self, id: String) -> String {
        let mut out = id.clone();
        let mut n = 2;
        while !self.0.insert(out.clone()) {
            out = format!("{id}-{n}");
            n += 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_not_part_of_a_longer_name() {
        assert!(has_word("store.save(note)?;", "save"));
        assert!(has_word("use a::{Note, NoteId};", "Note"));
        assert!(!has_word("NoteId", "Note"));
        assert!(!has_word("a_note", "note"));
        assert!(!has_word("anything", ""));
    }

    #[test]
    fn a_call_is_a_name_with_a_bracket_behind_it() {
        for line in [
            "save(a);",
            "self.save (a)",
            "é.save(a)",
            "save::<Vec<T>>(a)",
            "save<T>(a)",
        ] {
            assert!(has_call(line, "save"), "{line}");
        }
        for line in [
            "use a::save;",
            "resave(a)",
            "é_save(a)",
            "saved(a)",
            "save::all(a)",
            "",
        ] {
            assert!(!has_call(line, "save"), "{line}");
        }
        assert!(!has_call("(a)", ""));
        // A line with no end must not take the time of its length squared.
        assert!(!has_call(&"save<".repeat(200_000), "save"));
    }

    #[test]
    fn the_ends_of_a_path_go_from_short_to_long() {
        let ends: Vec<&str> = endings("a/b/c.rs").collect();
        assert_eq!(ends, ["c.rs", "b/c.rs", "a/b/c.rs"]);
    }

    #[test]
    fn an_id_is_handed_out_once() {
        let mut ids = Ids::default();
        assert_eq!(ids.take("a".into()), "a");
        assert_eq!(ids.take("a".into()), "a-2");
        assert_eq!(ids.take("a".into()), "a-3");
    }
}
