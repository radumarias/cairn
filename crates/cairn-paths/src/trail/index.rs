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
    names: OnceCell<HashMap<String, Vec<usize>>>,
    functions: OnceCell<HashSet<String>>,
    /// The files that give something of their own a name.
    defined: OnceCell<HashMap<String, HashSet<usize>>>,
    /// For each word in a name of a symbol or a file, the files of code that have
    /// it outside a comment.
    words: OnceCell<HashMap<String, Vec<usize>>>,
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
            functions: OnceCell::new(),
            defined: OnceCell::new(),
            words: OnceCell::new(),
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
    /// graphify hangs the methods of `impl<T> Store<T>` on that block and not on
    /// the type.
    pub fn children(&self, s: usize) -> Vec<usize> {
        let mut children = self.children[s].clone();
        let name = &self.symbol(s).name;
        let beside = || self.symbols_of(self.file_of(s));
        // Two types can have one name, each in a module of its own.
        let one = !beside().any(|t| {
            let other = self.symbol(t);
            t != s && other.name == *name && other.owner.is_none() && !names_only(other.kind)
        });
        if one {
            let of_blocks = beside().filter(|&t| self.symbol(t).owner.as_ref() == Some(name));
            for t in of_blocks {
                if !children.contains(&t) {
                    children.push(t);
                }
            }
        }
        children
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
    /// `mod.rs` and its like, and the crate or the package for its root.
    fn stem(&self, f: usize) -> String {
        let path = self.file(f).path.as_str();
        let (dirs, name) = path.rsplit_once('/').unwrap_or(("", path));
        let stem = name.split_once('.').map_or(name, |(s, _)| s);
        let root = name == "lib.rs";
        if !root && (!matches!(stem, "mod" | "__init__" | "index") || dirs.is_empty()) {
            return stem.to_owned();
        }
        let mut above = dirs.rsplit('/').skip_while(|d| *d == "src");
        let folder = above.next().filter(|d| !d.is_empty());
        let folder = folder.unwrap_or(&self.atlas.name);
        if root {
            folder.replace('-', "_")
        } else {
            folder.to_owned()
        }
    }

    /// The types of a file that no other file has a namesake of.
    fn types_of(&self, f: usize) -> impl Iterator<Item = usize> {
        self.symbols_of(f).filter(|&s| {
            let kind = self.symbol(s).kind;
            matches!(
                kind,
                NodeKind::Struct | NodeKind::Enum | NodeKind::Trait | NodeKind::Type
            ) && self.is_named(s)
                && self.alone(s)
        })
    }

    /// The types of a file that other files use.
    pub fn shared_types(&self, f: usize) -> Vec<usize> {
        self.types_of(f)
            .filter(|&s| self.is_used_outside(s))
            .collect()
    }

    /// Whether the text of `f` names the file `other` or a type of it. The graph
    /// misses a link now and then.
    pub fn may_use(&self, f: usize, other: usize) -> bool {
        if self.mentions(f, None, &self.stem(other)) {
            return true;
        }
        let Some(lines) = self.lines(f) else {
            return true;
        };
        let types = self.types_of(other).map(|s| self.symbol(s).name.as_str());
        let (plain, odd): (HashSet<&str>, HashSet<&str>) = types.partition(|name| is_word(name));
        lines.iter().any(|l| {
            words(l).any(|w| plain.contains(w)) || odd.iter().any(|name| has_word(l, name))
        })
    }

    /// The files outside its own that name `s` in their code, whether the graph
    /// has a link or not.
    fn files_naming(&self, s: usize) -> impl Iterator<Item = usize> {
        let by = self.naming(&self.symbol(s).name).into_iter();
        by.filter(move |&f| self.file(f).in_graph && self.can_mean(f, s))
    }

    /// Whether the name of `s` in the code of `f` can stand for `s`. A file with
    /// a namesake of its own, such as a variant, means that one.
    fn can_mean(&self, f: usize, s: usize) -> bool {
        let defined = self.defined.get_or_init(|| {
            let mut defined: HashMap<String, HashSet<usize>> = HashMap::new();
            for (f, s) in self.symbols.iter().filter(|(_, s)| !names_only(s.kind)) {
                defined.entry(s.name.clone()).or_default().insert(*f);
            }
            defined
        });
        let own = defined.get(&self.symbol(s).name);
        self.can_import(f, self.file_of(s)) && own.is_none_or(|files| !files.contains(&f))
    }

    /// The files that name one of `symbols` in their code and that the graph has
    /// no link for: they are not in `using`.
    pub fn missed(&self, using: &[Neighbour], symbols: &[usize]) -> BTreeSet<usize> {
        let naming = symbols.iter().flat_map(|&s| self.files_naming(s));
        naming
            .filter(|f| using.iter().all(|n| n.file != *f))
            .collect()
    }

    /// Whether `f` is another file of code, in a language that can use `other`.
    fn can_import(&self, f: usize, other: usize) -> bool {
        self.is_code(f)
            && f != other
            && language(&self.file(f).path) == language(&self.file(other).path)
    }

    fn is_code(&self, f: usize) -> bool {
        matches!(
            self.file(f).category,
            NodeCategory::Code | NodeCategory::Test
        )
    }

    /// Whether the code of another file reads as if it used `f`: it names a type
    /// of it, or the file.
    pub fn seems_used(&self, f: usize) -> bool {
        let types: Vec<usize> = self.types_of(f).collect();
        if !self.missed(&[], &types).is_empty() {
            return true;
        }
        if self.is_code(f) {
            let by = self.naming(&self.stem(f));
            by.into_iter().any(|by| self.can_import(by, f))
        } else {
            !self.naming(name_of(&self.file(f).path)).is_empty()
        }
    }

    /// Whether a line outside `s` and `known` reads like a call of `s`.
    pub fn seems_called(&self, s: usize, known: &HashSet<usize>) -> bool {
        let (own, name) = (self.file_of(s), &self.symbol(s).name);
        self.naming(name)
            .into_iter()
            .filter(|&f| f == own || self.can_import(f, own))
            .any(|f| {
                let Some(lines) = self.lines(f) else {
                    return false;
                };
                // The lines of `s` and `known`, and those that begin a namesake.
                let mut told = HashSet::new();
                for t in self.symbols_of(f) {
                    let span = self.symbol(t).span;
                    if t == s || known.contains(&t) {
                        told.extend(numbered(&lines, Some(span)).map(|(n, _)| n));
                    } else if self.symbol(t).name == *name {
                        told.insert(span.start);
                    }
                }
                let mut comments = Comments::of(&self.file(f).path);
                numbered(&lines, None)
                    .filter(|(_, l)| !comments.has(l))
                    .any(|(n, l)| !told.contains(&n) && has_call(l, name))
            })
    }

    /// Whether a line of `s` reads like a call of another function here.
    pub fn seems_to_call(&self, s: usize) -> bool {
        let symbol = self.symbol(s);
        let own = self.file_of(s);
        let Some(lines) = self.lines(own) else {
            return true;
        };
        let mut comments = Comments::of(&self.file(own).path);
        numbered(&lines, Some(symbol.span))
            .filter(|(_, l)| !comments.has(l))
            .flat_map(|(_, l)| calls_in(l))
            .any(|called| called != symbol.name && self.functions().contains(called))
    }

    /// The names of the functions here.
    fn functions(&self) -> &HashSet<String> {
        self.functions.get_or_init(|| {
            let all = (0..self.symbols.len()).filter(|&s| self.is_function(s));
            all.map(|s| self.symbol(s).name.clone()).collect()
        })
    }

    /// `[a][b]`: whether the code of layer `a` names a type of layer `b`.
    pub fn layers_naming(&self) -> Vec<Vec<bool>> {
        let layer = self.atlas.files.iter().map(|f| Some(f.layer as usize));
        self.parts_naming(&layer.collect::<Vec<_>>(), self.atlas.layers.len())
    }

    /// The same for any division of the files into `parts`: `part` says of each
    /// file which one it is in.
    pub fn parts_naming(&self, part: &[Option<usize>], parts: usize) -> Vec<Vec<bool>> {
        let mut out = vec![vec![false; parts]; parts];
        for f in (0..self.atlas.files.len()).filter(|&f| self.is_code(f)) {
            let Some(b) = part[f] else { continue };
            for s in self.types_of(f) {
                let by = self.naming(&self.symbol(s).name).into_iter();
                for a in by.filter(|&by| self.can_mean(by, s)) {
                    if let Some(a) = part[a] {
                        out[a][b] = true;
                    }
                }
            }
        }
        out
    }

    /// The files of code that have `name`, a symbol's or a file's, outside a
    /// comment.
    fn naming(&self, name: &str) -> Vec<usize> {
        let all = self.words.get_or_init(|| self.read_words());
        let mut of_words = words(name).map(|w| all.get(w).map_or(&[][..], Vec::as_slice));
        let mut files = of_words.next().unwrap_or_default().to_vec();
        for of_word in of_words {
            files.retain(|f| of_word.binary_search(f).is_ok());
        }
        if !is_word(name) {
            files.retain(|&f| self.names_in_code(f, name));
        }
        files
    }

    /// Every file is read once here. Looking for one name after the other took
    /// minutes on a large codebase.
    fn read_words(&self) -> HashMap<String, Vec<usize>> {
        let files = || 0..self.atlas.files.len();
        let mut out: HashMap<String, Vec<usize>> = HashMap::new();
        let mut look_for = |name: &str| {
            for word in words(name) {
                if !out.contains_key(word) {
                    out.insert(word.to_owned(), Vec::new());
                }
            }
        };
        self.symbols.iter().for_each(|(_, s)| look_for(&s.name));
        for f in files() {
            look_for(&self.stem(f));
            look_for(name_of(&self.file(f).path));
        }
        for f in files().filter(|&f| self.is_code(f)) {
            let Some(text) = read_text(self.roots, &self.file(f).path) else {
                continue;
            };
            let mut comments = Comments::of(&self.file(f).path);
            for word in text.lines().filter(|l| !comments.has(l)).flat_map(words) {
                if let Some(files) = out.get_mut(word)
                    && files.last() != Some(&f)
                {
                    files.push(f);
                }
            }
        }
        out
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

    /// Whether `name` stands in a file on a line that is not all comment.
    fn names_in_code(&self, f: usize, name: &str) -> bool {
        let mut comments = Comments::of(&self.file(f).path);
        self.lines(f)
            .is_some_and(|lines| lines.iter().any(|l| !comments.has(l) && has_word(l, name)))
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

    /// Whether nothing else that a reader could look for has the name of `s`:
    /// a second one of its kind, or one of any kind that another file defines.
    pub fn alone(&self, s: usize) -> bool {
        let names = self.names.get_or_init(|| {
            let mut names: HashMap<String, Vec<usize>> = HashMap::new();
            for s in 0..self.symbols.len() {
                names.entry(self.name(s)).or_default().push(s);
            }
            names
        });
        let (kind, file) = (self.symbol(s).kind, self.file_of(s));
        names[&self.name(s)].iter().all(|&other| {
            let its = self.symbol(other).kind;
            other == s || (its != kind && (names_only(its) || self.file_of(other) == file))
        })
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

/// What a file is called, without its folders.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(super) fn extension(path: &str) -> &str {
    let name = name_of(path);
    name.rsplit_once('.').map_or("", |(_, e)| e)
}

/// What a file is written in, as far as an import can tell: a TypeScript file
/// can use a JavaScript one, and no Rust one.
fn language(path: &str) -> &str {
    match extension(path) {
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "svelte" | "vue" => "js",
        "c" | "h" | "cc" | "cpp" | "cxx" | "hh" | "hpp" => "c",
        "kt" | "java" | "scala" => "java",
        "pyi" => "py",
        other => other,
    }
}

/// Whether a comment in the file can go from `/*` to a `*/` on another line. In a
/// shell script `/*)` is a case, and in Python it can only stand in a text. A
/// script without an ending can be in any language.
fn has_blocks(path: &str) -> bool {
    !matches!(
        extension(path),
        "" | "py"
            | "pyi"
            | "rb"
            | "rake"
            | "sh"
            | "bash"
            | "zsh"
            | "ksh"
            | "fish"
            | "pl"
            | "pm"
            | "ps1"
            | "psm1"
            | "psd1"
            | "ex"
            | "exs"
            | "jl"
            | "r"
            | "R"
            | "lua"
            | "luau"
    )
}

/// Whether a symbol of this kind names something that is defined elsewhere.
fn names_only(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Impl | NodeKind::External | NodeKind::Unknown
    )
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

/// Tells which lines of a file are all comment, asked for one after the other.
#[derive(Debug)]
struct Comments {
    /// Whether the language has blocks from `/*` to `*/`.
    blocks: bool,
    /// A block that a line began with goes on.
    within: bool,
}

impl Comments {
    fn of(path: &str) -> Self {
        Self {
            blocks: has_blocks(path),
            within: false,
        }
    }

    fn has(&mut self, line: &str) -> bool {
        let line = line.trim_start();
        let begun = line.strip_prefix("/*").filter(|_| self.blocks);
        if self.within || begun.is_some() {
            self.within = !begun.unwrap_or(line).contains("*/");
            return true;
        }
        let marks = ["//", "/*", "# ", "<!--"];
        if marks.iter().any(|mark| line.starts_with(mark)) {
            return true;
        }
        // Where the block began behind some code, only its stars tell. Code such as
        // `*slot = save();` has no blank behind them. Without blocks two stars are
        // code, such as `**{"a": save()}`, and one can begin a point of a list.
        let Some(rest) = line.strip_prefix('*') else {
            return false;
        };
        let code = |c: char| in_name(Some(c)) || c == '(';
        if self.blocks {
            !rest.trim_start_matches('*').starts_with(code)
        } else {
            !rest.starts_with(|c| code(c) || c == '*')
        }
    }
}

/// The names in a line, and whatever else has letters in it.
fn words(line: &str) -> impl Iterator<Item = &str> {
    let words = line.split(|c| !in_name(Some(c)));
    words.filter(|w| !w.is_empty())
}

/// Whether `name` is one of the [`words`] of a line, and not more than one.
fn is_word(name: &str) -> bool {
    name.chars().all(|c| in_name(Some(c)))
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
    let typed = line.rfind(">(");
    !name.is_empty()
        && line.match_indices(name).any(|(i, _)| {
            is_called(line, i + name.len(), typed) && !in_name(line[..i].chars().next_back())
        })
}

/// The names in `line` that have a bracket behind them, also after `::<T>`.
fn calls_in(line: &str) -> impl Iterator<Item = &str> {
    let typed = line.rfind(">(");
    words(line).filter(move |word| {
        let start = word.as_ptr().addr() - line.as_ptr().addr();
        is_called(line, start + word.len(), typed)
    })
}

/// Whether a bracket follows the name that ends at `end`. `typed` is where the
/// last `>(` of the line is, found once: a stranger's line can begin a million
/// of them.
fn is_called(line: &str, end: usize, typed: Option<usize>) -> bool {
    let rest = line[end..].trim_start();
    let rest = rest.strip_prefix("::").unwrap_or(rest);
    if rest.starts_with('<') {
        typed.is_some_and(|last| last > line.len() - rest.len())
    } else {
        rest.starts_with('(')
    }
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
        assert_eq!(calls_in(&"save,".repeat(200_000)).count(), 0);
        let line = "let é = save::<T>(a, b.read (c), stop, 1 < 2);";
        assert_eq!(calls_in(line).collect::<Vec<_>>(), ["save", "read"]);
    }

    #[test]
    fn a_line_that_begins_with_a_star_can_be_code() {
        for line in [
            "  * Saves it.",
            " *",
            " */",
            "** Saves it with save().",
            "**/",
            "/** Saves it. */",
            "// Saves it.",
        ] {
            assert!(Comments::of("a.c").has(line), "{line}");
        }
        for line in ["*slot = save();", "    *(at) = save();", "**both = save();"] {
            assert!(!Comments::of("a.c").has(line), "{line}");
        }
        let text = "/* Of save(). */\n*a = 1;\n/**\n *Calls save().\n save()\n */\n*b = save();";
        let code = |path: &str, text: &'static str| -> Vec<&str> {
            let mut comments = Comments::of(path);
            text.lines().filter(|l| !comments.has(l)).collect()
        };
        assert_eq!(code("a.c", text), ["*a = 1;", "*b = save();"]);

        // In these languages `/*` hides nothing but its own line.
        let text = "case $1 in\n  /*) at=$1 ;;\nesac\n# Of save.\nsave";
        let all = ["case $1 in", "esac", "save"];
        assert_eq!(code("run.sh", text), all);
        assert_eq!(code("bin/run", text), all);
        let text = "/*/versions/*\n* A point.\n**{\"a\": save()},\n** save()";
        let all = ["**{\"a\": save()},", "** save()"];
        assert_eq!(code("a.py", text), all);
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
