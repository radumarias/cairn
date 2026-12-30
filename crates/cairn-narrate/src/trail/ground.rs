//! What the atlas says about the code, looked up in advance: what is where, what
//! matters most, and who uses what.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use cairn_core::atlas::{Atlas, AtlasFile, AtlasSymbol};
use cairn_core::trail::{Anchor, longest_match};
use cairn_core::{NodeCategory, NodeId, NodeKind, Relation};

use super::Limits;
use crate::modules::{self, Module};

/// How many files of each module are named before the rest of any.
const FIRST_FILES: usize = 2;

/// The most rounds in which modules are put to those they are linked with.
const ROUNDS: usize = 8;

/// An [`Atlas`] made easy to ask. Symbols and files go by their numbers.
#[derive(Debug)]
pub(super) struct Ground<'a> {
    pub atlas: &'a Atlas,
    symbols: Vec<(usize, &'a AtlasSymbol)>,
    first: Vec<usize>,
    by_id: HashMap<&'a NodeId, usize>,
    /// How many links go from one file to another.
    uses: BTreeMap<(usize, usize), usize>,
    /// The same without those of tests, the pair with the most links first.
    links: Vec<(usize, usize, usize)>,
    calls: Vec<Vec<usize>>,
    callers: Vec<Vec<usize>>,
    /// How often other files use a symbol.
    weight: Vec<usize>,
    /// How many links a file has with others.
    busy: Vec<usize>,
    modules: Vec<Module>,
    /// The module of each file.
    module_of: Vec<Option<usize>>,
}

impl<'a> Ground<'a> {
    pub fn new(atlas: &'a Atlas) -> Self {
        let mut symbols = Vec::new();
        let mut first = Vec::with_capacity(atlas.files.len());
        for (f, file) in atlas.files.iter().enumerate() {
            first.push(symbols.len());
            symbols.extend(file.symbols.iter().map(|s| (f, s)));
        }
        let modules = modules::of(atlas);
        let mut ground = Self {
            atlas,
            by_id: symbols.iter().map(|(_, s)| &s.id).zip(0..).collect(),
            uses: BTreeMap::new(),
            links: Vec::new(),
            calls: vec![Vec::new(); symbols.len()],
            callers: vec![Vec::new(); symbols.len()],
            weight: vec![0; symbols.len()],
            busy: vec![0; atlas.files.len()],
            module_of: modules::of_files(&modules, atlas.files.len()),
            modules,
            symbols,
            first,
        };
        ground.link();
        ground.links = ground.sorted_links();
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
            c if modules::is_product(c) => 0,
            NodeCategory::Test => 2,
            _ => 1,
        };
        let mut files: Vec<usize> = (0..self.atlas.files.len())
            .filter(|&f| rank(f) < 2)
            .collect();
        files.sort_by_key(|&f| (rank(f), Reverse(self.busy[f]), f));
        files
    }

    /// The files of [`Ground::ranked`], with the first of every module before all
    /// others: a list that is cut off then has something of each. What is not told
    /// comes last.
    pub fn spread(&self) -> Vec<usize> {
        let ranked = self.ranked();
        let is_main = |m: &usize| self.modules[*m].is_main();
        let turns = modules::turns(ranked.iter().map(|&f| self.module_of[f].filter(is_main)));
        let mut files: Vec<(usize, usize)> = turns.into_iter().zip(ranked).collect();
        files.sort_by_key(|&(turn, f)| (!self.is_told(f), turn.min(FIRST_FILES)));
        files.into_iter().map(|(_, f)| f).collect()
    }

    // ---- modules

    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// How much an outline of this codebase can hold.
    pub fn limits(&self) -> Limits {
        Limits::of(&self.modules)
    }

    /// Whether a file is told of: code of the product, in no folder beside it.
    pub fn is_told(&self, f: usize) -> bool {
        modules::is_product(self.file(f).category)
            && self.module_of[f].is_none_or(|m| !self.modules[m].aside)
    }

    /// The name of the module that the file `path` is in: its last folder.
    pub fn module_name(&self, path: &str) -> Option<&str> {
        let module = &self.modules[self.module_of[self.find_file(path)?]?];
        let name = module.path.trim_end_matches('/').rsplit('/').next()?;
        (!name.is_empty()).then_some(name)
    }

    /// The modules that some of `files` are in.
    pub fn modules_of(&self, files: &[usize]) -> Vec<usize> {
        let modules = files.iter().filter_map(|&f| self.module_of[f]);
        modules.collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// The modules of the product. The top folder is none of them, since no path
    /// stands for it alone.
    pub fn main_modules(&self) -> impl Iterator<Item = (usize, &Module)> {
        let modules = self.modules.iter().enumerate();
        modules.filter(|(_, m)| m.is_main() && !m.path.is_empty())
    }

    /// The modules of the product of which less than half is under one of
    /// `paths`.
    pub fn outside(&self, paths: &[&[String]]) -> Vec<usize> {
        let is_in = |f: &&usize| {
            let file = &self.file(**f).path;
            paths.iter().copied().flatten().any(|p| file.starts_with(p))
        };
        self.main_modules()
            .filter(|(_, m)| m.files.iter().filter(is_in).count() * 2 < m.files.len())
            .map(|(m, _)| m)
            .collect()
    }

    /// Where each module that is outside of all `groups` belongs, by the paths of
    /// the groups: in the one that it has the most links with, `None` when it has
    /// links with none.
    pub fn nearest(&self, groups: &[&[String]]) -> Vec<(usize, Option<usize>)> {
        let mut outside = self.outside(groups);
        let mut home = self.homes(groups);
        let mut placed = Vec::new();
        for _ in 0..ROUNDS {
            let mut links: BTreeMap<(usize, usize), usize> = BTreeMap::new();
            for (&(a, b), &n) in &self.uses {
                for (mine, other) in [(a, b), (b, a)] {
                    if let (Some(m), Some(g)) = (self.module_of[mine], home[other]) {
                        *links.entry((m, g)).or_insert(0) += n;
                    }
                }
            }
            let nearest = |m: usize| {
                let of = links.range((m, 0)..=(m, usize::MAX));
                let best = of.max_by_key(|&(&(_, g), &n)| (n, Reverse(g)));
                best.map(|(&(_, g), _)| g)
            };
            let before = placed.len();
            outside.retain(|&m| {
                let group = nearest(m);
                placed.extend(group.map(|g| (m, Some(g))));
                group.is_none()
            });
            // What has to do only with these can be put to them next.
            for &(m, g) in &placed[before..] {
                for &f in &self.modules[m].files {
                    home[f] = g;
                }
            }
            if placed.len() == before {
                break;
            }
        }
        placed.extend(outside.into_iter().map(|m| (m, None)));
        placed.sort_unstable();
        placed
    }

    /// The names of a module that other files use most, each once.
    pub fn names_of(&self, module: &Module, most: usize) -> Vec<String> {
        let symbols = module.files.iter().flat_map(|&f| self.symbols_of(f));
        let mut symbols: Vec<usize> = symbols.collect();
        symbols.sort_by_key(|&s| (Reverse(self.weight[s]), s));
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
        let mut uses = vec![BTreeMap::new(); self.modules.len()];
        for (&(a, b), &n) in &self.uses {
            if let (Some(a), Some(b)) = (self.module_of[a], self.module_of[b])
                && a != b
            {
                *uses[a].entry(b).or_insert(0) += n;
            }
        }
        let sorted = |uses: BTreeMap<usize, usize>| {
            let mut uses: Vec<(usize, usize)> = uses.into_iter().collect();
            uses.sort_by_key(|&(m, n)| (Reverse(n), m));
            uses.into_iter().map(|(m, _)| m).collect()
        };
        uses.into_iter().map(sorted).collect()
    }

    /// The links between two files, the pair with the most first.
    pub fn links(&self) -> &[(usize, usize, usize)] {
        &self.links
    }

    fn sorted_links(&self) -> Vec<(usize, usize, usize)> {
        let is_test = |f: usize| self.file(f).category == NodeCategory::Test;
        let pairs = self.uses.iter().map(|(&(a, b), &n)| (a, b, n));
        let mut pairs: Vec<_> = pairs
            .filter(|&(a, b, _)| !is_test(a) && !is_test(b))
            .collect();
        pairs.sort_by_key(|&(a, b, n)| (Reverse(n), a, b));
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
        let of = self.homes(boxes);
        let pairs = self.uses.keys();
        pairs
            .filter_map(|&(a, b)| Some((of[a]?, of[b]?)))
            .filter(|(a, b)| a != b)
            .collect()
    }

    /// The box that each file is in.
    fn homes(&self, boxes: &[&[String]]) -> Vec<Option<usize>> {
        let home = |f: &AtlasFile| longest_match(boxes.iter().copied(), &f.path);
        self.atlas.files.iter().map(home).collect()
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
        symbols.sort_by_key(|&s| (Reverse(self.weight[s]), s));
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
