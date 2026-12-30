//! What the atlas says about the code, looked up in advance: what is where, what
//! matters most, and who uses what.

use std::collections::{BTreeMap, HashMap, HashSet};

use cairn_core::atlas::{Atlas, AtlasFile, AtlasSymbol};
use cairn_core::trail::{Anchor, longest_match};
use cairn_core::{NodeCategory, NodeId, NodeKind, Relation};

use super::Limits;
use crate::modules::{self, Module};

/// How many files of each module are named before the rest of any.
const FIRST_FILES: usize = 2;

/// An [`Atlas`] made easy to ask. Symbols and files go by their numbers.
pub(super) struct Ground<'a> {
    pub atlas: &'a Atlas,
    symbols: Vec<(usize, &'a AtlasSymbol)>,
    first: Vec<usize>,
    by_id: HashMap<&'a NodeId, usize>,
    /// How many links go from one file to another.
    uses: BTreeMap<(usize, usize), usize>,
    calls: Vec<Vec<usize>>,
    callers: Vec<Vec<usize>>,
    /// How often other files use a symbol.
    weight: Vec<usize>,
    /// How many links a file has with others.
    busy: Vec<usize>,
    modules: Vec<Module>,
}

impl<'a> Ground<'a> {
    pub fn new(atlas: &'a Atlas) -> Self {
        let mut symbols = Vec::new();
        let mut first = Vec::with_capacity(atlas.files.len());
        for (f, file) in atlas.files.iter().enumerate() {
            first.push(symbols.len());
            symbols.extend(file.symbols.iter().map(|s| (f, s)));
        }
        let mut ground = Self {
            atlas,
            by_id: symbols.iter().map(|(_, s)| &s.id).zip(0..).collect(),
            uses: BTreeMap::new(),
            calls: vec![Vec::new(); symbols.len()],
            callers: vec![Vec::new(); symbols.len()],
            weight: vec![0; symbols.len()],
            busy: vec![0; atlas.files.len()],
            modules: modules::of(atlas),
            symbols,
            first,
        };
        ground.link();
        ground
    }

    fn link(&mut self) {
        let links = &self.atlas.links;
        let is_call: Vec<bool> = links.relations.iter().map(Relation::is_call).collect();
        let mut seen = HashSet::new();
        for i in 0..links.source.len() {
            let (from, to) = (links.source[i], links.target[i]);
            let (a, b) = (self.file_of_end(from), self.file_of_end(to));
            if a != b {
                *self.uses.entry((a, b)).or_insert(0) += 1;
                self.busy[a] += 1;
                self.busy[b] += 1;
                if let Ok(to) = usize::try_from(to) {
                    self.weight[to] += 1;
                }
            }
            if let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to))
                && from != to
                && is_call[links.relation[i] as usize]
                && seen.insert((from, to))
            {
                self.calls[from].push(to);
                self.callers[to].push(from);
            }
        }
    }

    fn file_of_end(&self, end: i32) -> usize {
        match usize::try_from(end) {
            Ok(symbol) => self.symbols[symbol].0,
            Err(_) => (-1 - end).unsigned_abs() as usize,
        }
    }

    // ---- files

    pub fn file(&self, f: usize) -> &'a AtlasFile {
        &self.atlas.files[f]
    }

    pub fn find_file(&self, path: &str) -> Option<usize> {
        let files = &self.atlas.files;
        files.binary_search_by(|f| f.path.as_str().cmp(path)).ok()
    }

    /// Whether the name of a file begins with `path`.
    pub fn begins(&self, path: &str) -> bool {
        self.atlas.files.iter().any(|f| f.path.starts_with(path))
    }

    /// The files whose names end as `path` does, for who got the folder wrong.
    pub fn like(&self, path: &str) -> Vec<&'a str> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let files = self.atlas.files.iter().map(|f| f.path.as_str());
        files
            .filter(|p| !name.is_empty() && p.rsplit('/').next() == Some(name))
            .take(3)
            .collect()
    }

    /// The files that are not tests: those that the product is made of first,
    /// and of these the ones with the most links.
    pub fn ranked(&self) -> Vec<usize> {
        let rank = |f: usize| match self.file(f).category {
            NodeCategory::Code | NodeCategory::Data => 0,
            NodeCategory::Test => 2,
            _ => 1,
        };
        let mut files: Vec<usize> = (0..self.atlas.files.len())
            .filter(|&f| rank(f) < 2)
            .collect();
        files.sort_by_key(|&f| (rank(f), std::cmp::Reverse(self.busy[f]), f));
        files
    }

    /// The files of [`Ground::ranked`], with the first of every module before all
    /// others: a list that is cut off then has something of each.
    pub fn spread(&self) -> Vec<usize> {
        let mut module = vec![None; self.atlas.files.len()];
        for (m, of) in self.modules.iter().enumerate().filter(|(_, m)| m.main) {
            for &f in &of.files {
                module[f] = Some(m);
            }
        }
        let mut seen = vec![0; self.modules.len()];
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for f in self.ranked() {
            let nth = module[f].map(|m: usize| {
                seen[m] += 1;
                seen[m]
            });
            match nth {
                Some(n) if n <= FIRST_FILES => first.push((n, f)),
                _ => rest.push(f),
            }
        }
        first.sort_by_key(|(n, _)| *n);
        first.into_iter().map(|(_, f)| f).chain(rest).collect()
    }

    // ---- modules

    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// How much an outline of this codebase can hold.
    pub fn limits(&self) -> Limits {
        Limits::for_modules(self.modules.iter().filter(|m| m.main).count())
    }

    /// The names of a module that other files use most, each once.
    pub fn names_of(&self, module: &Module, most: usize) -> Vec<String> {
        let symbols = module.files.iter().flat_map(|&f| self.symbols_of(f));
        let mut symbols: Vec<usize> = symbols.collect();
        symbols.sort_by_key(|&s| (std::cmp::Reverse(self.weight[s]), s));
        let mut names = Vec::new();
        for name in symbols.into_iter().map(|s| self.name(s)) {
            if names.len() == most {
                break;
            }
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// The modules that each module uses, the most used first.
    pub fn module_uses(&self) -> Vec<Vec<usize>> {
        let mut module = vec![None; self.atlas.files.len()];
        for (m, of) in self.modules.iter().enumerate() {
            for &f in &of.files {
                module[f] = Some(m);
            }
        }
        let mut uses = vec![BTreeMap::new(); self.modules.len()];
        for (&(a, b), &n) in &self.uses {
            if let (Some(a), Some(b)) = (module[a], module[b])
                && a != b
            {
                *uses[a].entry(b).or_insert(0) += n;
            }
        }
        let sorted = |uses: BTreeMap<usize, usize>| {
            let mut uses: Vec<(usize, usize)> = uses.into_iter().collect();
            uses.sort_by_key(|&(m, n)| (std::cmp::Reverse(n), m));
            uses.into_iter().map(|(m, _)| m).collect()
        };
        uses.into_iter().map(sorted).collect()
    }

    /// The links between two files, the pair with the most first.
    pub fn links(&self) -> Vec<(usize, usize, usize)> {
        let is_test = |f: usize| self.file(f).category == NodeCategory::Test;
        let pairs = self.uses.iter().map(|(&(a, b), &n)| (a, b, n));
        let mut pairs: Vec<_> = pairs
            .filter(|&(a, b, _)| !is_test(a) && !is_test(b))
            .collect();
        pairs.sort_by_key(|&(a, b, n)| (std::cmp::Reverse(n), a, b));
        pairs
    }

    /// The test files that use one of `files`.
    pub fn tests_of(&self, files: &HashSet<usize>) -> Vec<usize> {
        let pairs = self.uses.keys();
        let mut tests: Vec<usize> = pairs
            .filter(|(a, b)| files.contains(b) && self.file(*a).category == NodeCategory::Test)
            .map(|(a, _)| *a)
            .collect();
        tests.dedup();
        tests
    }

    /// Which of `boxes` a link of the code leads from and to. A box holds the
    /// files whose names begin with one of its paths, and the longest match
    /// decides.
    pub fn linked(&self, boxes: &[&[String]]) -> HashSet<(usize, usize)> {
        let home = |f: &AtlasFile| longest_match(boxes.iter().copied(), &f.path);
        let of: Vec<Option<usize>> = self.atlas.files.iter().map(home).collect();
        let pairs = self.uses.keys();
        pairs
            .filter_map(|&(a, b)| Some((of[a]?, of[b]?)))
            .filter(|(a, b)| a != b)
            .collect()
    }

    // ---- symbols

    pub fn symbol(&self, s: usize) -> &'a AtlasSymbol {
        self.symbols[s].1
    }

    pub fn file_of(&self, s: usize) -> usize {
        self.symbols[s].0
    }

    /// The symbol a place is.
    pub fn at(&self, place: &Anchor) -> Option<usize> {
        self.by_id.get(place.node.as_ref()?).copied()
    }

    /// The name that finds a symbol in its file.
    pub fn name(&self, s: usize) -> String {
        let symbol = self.symbol(s);
        match &symbol.owner {
            Some(owner) if *owner != symbol.name => format!("{owner}::{}", symbol.name),
            _ => symbol.name.clone(),
        }
    }

    /// The symbols of a file that a lesson can be about, the ones that other
    /// files use most first.
    pub fn symbols_of(&self, f: usize) -> Vec<usize> {
        let first = self.first[f];
        let mut symbols: Vec<usize> = (first..first + self.file(f).symbols.len())
            .filter(|&s| {
                let symbol = self.symbol(s);
                // graphify names some nodes after a comment.
                !symbol.name.contains(char::is_whitespace)
                    && !matches!(symbol.kind, NodeKind::Test | NodeKind::Impl)
            })
            .collect();
        symbols.sort_by_key(|&s| (std::cmp::Reverse(self.weight[s]), s));
        symbols
    }

    /// The product's own symbols that a symbol calls, in the order of the
    /// graph.
    pub fn calls(&self, s: usize) -> impl Iterator<Item = usize> {
        self.calls[s]
            .iter()
            .copied()
            .filter(|&t| self.is_product(t))
    }

    /// The product's own symbols that call a symbol.
    pub fn callers(&self, s: usize) -> impl Iterator<Item = usize> {
        self.callers[s]
            .iter()
            .copied()
            .filter(|&t| self.is_product(t))
    }

    fn is_product(&self, s: usize) -> bool {
        self.symbol(s).kind != NodeKind::Test
            && self.file(self.file_of(s)).category != NodeCategory::Test
    }
}
