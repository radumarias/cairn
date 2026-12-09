//! Tree-sitter enrichment, one module per language.
//!
//! graphify gives each code node an id, a label, a file and a start line.
//! Enrichment reads the file and fills in what graphify leaves out: the
//! node's [`NodeKind`], its full line range, its signature, its leading doc
//! comment and a hash of its text. It never changes a node's id, label, file or
//! community.
//!
//! ```no_run
//! # let mut nodes: Vec<cairn_core::Node> = Vec::new();
//! let report = cairn_enrich::enrich(std::path::Path::new("."), &mut nodes);
//! println!("{} of {} code nodes matched", report.matched, report.code_nodes);
//! ```
//!
//! Each language implements [`Language`]; [`lang::LANGUAGES`] lists them. How a
//! node is matched to a definition is described on [`MatchRule`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use cairn_core::{Node, NodeId, NodeKind, Span};
use rayon::prelude::*;

pub mod concepts;
pub mod lang;

pub use lang::{Language, Outline, OutlineError, Symbol};

/// Files larger than this are not read; their nodes stay unmatched.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Enriches `nodes` in place from the source files under `repo`, with a fresh
/// cache. See [`Enricher::enrich`].
pub fn enrich(repo: &Path, nodes: &mut [Node]) -> EnrichReport {
    Enricher::new().enrich(repo, nodes)
}

/// Enriches nodes and keeps parsed files between runs.
///
/// Outlines are cached by language and file content hash, so a second run over
/// an unchanged repository parses nothing. After each run the cache keeps only
/// the entries that run used.
#[derive(Debug, Default)]
pub struct Enricher {
    cache: Mutex<HashMap<CacheKey, CachedOutline>>,
}

type CacheKey = (&'static str, [u8; 32]);
type CachedOutline = Arc<Result<Outline, OutlineError>>;

/// What one enrichment run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnrichReport {
    /// Nodes whose file is in a registered language and that are not external.
    pub code_nodes: usize,
    /// Code nodes that got a kind other than [`NodeKind::Unknown`].
    pub matched: usize,
    /// Nodes left alone: external, without a file, or not in a code file.
    pub skipped: usize,
    /// Files parsed in this run.
    pub files_parsed: usize,
    /// Files whose outline came from the cache.
    pub files_cached: usize,
    /// How many code nodes each rule matched.
    pub rules: BTreeMap<MatchRule, usize>,
    /// Code nodes left at [`NodeKind::Unknown`], sorted by file, line and id.
    pub unmatched: Vec<Unmatched>,
}

impl EnrichReport {
    /// The share of code nodes that got a kind, from 0 to 1. 1 when there are
    /// no code nodes.
    pub fn coverage(&self) -> f64 {
        if self.code_nodes == 0 {
            1.0
        } else {
            self.matched as f64 / self.code_nodes as f64
        }
    }
}

/// How a node was matched to a definition, tried in this order.
///
/// Labels and symbol names are compared through [`match_keys`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchRule {
    /// The label is the file's name or path: the node is the file.
    File,
    /// A definition whose head (leading docs and attributes down to the line of
    /// its name) holds the node's start line, and whose name matches the label.
    LineAndName,
    /// No definition at the line has the name, but exactly one in the file has.
    NameOnly,
    /// No definition in the file has the name, but exactly one heads the line.
    LineOnly,
}

/// A code node that enrichment could not match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmatched {
    /// The node's id.
    pub id: NodeId,
    /// The node's label.
    pub label: String,
    /// The node's file.
    pub file: Option<String>,
    /// The node's start line.
    pub line: Option<u32>,
    /// Why it was not matched.
    pub reason: UnmatchedReason,
}

/// Why a code node was not matched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UnmatchedReason {
    /// The file path is absolute, has `..`, or leads outside the repository.
    #[error("the file is outside the repository")]
    OutsideRepo,
    /// The file does not exist.
    #[error("the file does not exist")]
    Missing,
    /// The file could not be read.
    #[error("the file could not be read: {0}")]
    Unreadable(String),
    /// The file is larger than [`MAX_FILE_BYTES`].
    #[error("the file is larger than {MAX_FILE_BYTES} bytes")]
    TooLarge,
    /// The language could not outline the file.
    #[error(transparent)]
    Outline(OutlineError),
    /// No definition in the file fits the node.
    #[error("no definition fits the label and line")]
    NoSymbol,
    /// Several definitions fit equally well.
    #[error("{0} definitions fit equally well")]
    Ambiguous(usize),
}

impl fmt::Display for MatchRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MatchRule::File => "file",
            MatchRule::LineAndName => "line_and_name",
            MatchRule::NameOnly => "name_only",
            MatchRule::LineOnly => "line_only",
        })
    }
}

/// What enrichment writes into one node.
#[derive(Debug)]
struct Found {
    kind: NodeKind,
    span: Span,
    signature: Option<String>,
    doc: Option<String>,
    content_hash: String,
}

type NodeOutcome = (usize, Result<(Found, MatchRule), UnmatchedReason>);

/// One file's results.
#[derive(Debug, Default)]
struct FileOutcome {
    nodes: Vec<NodeOutcome>,
    cache_key: Option<CacheKey>,
    cached: bool,
    parsed: bool,
}

impl Enricher {
    /// An enricher with an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enriches `nodes` in place from the source files under `repo`.
    ///
    /// For each node in a registered language this sets `kind`, `span`,
    /// `signature`, `doc` and `content_hash` when the node matches a
    /// definition, and leaves the node untouched otherwise. External nodes,
    /// nodes without a file and nodes in files of no registered language are
    /// skipped. Files are read in parallel. The run never fails as a whole:
    /// every problem is a per-node entry in [`EnrichReport::unmatched`].
    pub fn enrich(&self, repo: &Path, nodes: &mut [Node]) -> EnrichReport {
        let mut report = EnrichReport::default();
        let mut by_file: BTreeMap<&str, (&'static dyn Language, Vec<usize>)> = BTreeMap::new();
        for (i, node) in nodes.iter().enumerate() {
            let lang = node
                .file
                .as_deref()
                .filter(|_| node.kind != NodeKind::External)
                .and_then(|f| lang::for_path(f).map(|l| (f, l)));
            match lang {
                Some((file, lang)) => {
                    report.code_nodes += 1;
                    by_file.entry(file).or_insert((lang, Vec::new())).1.push(i);
                }
                None => report.skipped += 1,
            }
        }

        let root = repo.canonicalize();
        let view: &[Node] = nodes;
        let outcomes: Vec<FileOutcome> = by_file
            .into_par_iter()
            .map(|(file, (lang, indices))| self.enrich_file(&root, file, lang, &indices, view))
            .collect();

        let mut used = HashSet::new();
        for outcome in outcomes {
            report.files_parsed += usize::from(outcome.parsed);
            report.files_cached += usize::from(outcome.cached);
            used.extend(outcome.cache_key);
            for (i, result) in outcome.nodes {
                let node = &mut nodes[i];
                match result {
                    Ok((found, rule)) => {
                        report.matched += 1;
                        *report.rules.entry(rule).or_default() += 1;
                        node.kind = found.kind;
                        node.span = Some(found.span);
                        node.signature = found.signature;
                        node.doc = found.doc;
                        node.content_hash = Some(found.content_hash);
                    }
                    Err(reason) => report.unmatched.push(Unmatched {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        file: node.file.clone(),
                        line: node.span.map(|s| s.start),
                        reason,
                    }),
                }
            }
        }
        report.unmatched.sort_by(|a, b| {
            (&a.file, a.line, &a.id, &a.label).cmp(&(&b.file, b.line, &b.id, &b.label))
        });
        self.lock().retain(|key, _| used.contains(key));
        report
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<CacheKey, CachedOutline>> {
        // The cache holds no invariant a panicking thread could break.
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enrich_file(
        &self,
        root: &io::Result<PathBuf>,
        file: &str,
        lang: &'static dyn Language,
        indices: &[usize],
        nodes: &[Node],
    ) -> FileOutcome {
        let fail = |reason: UnmatchedReason| FileOutcome {
            nodes: indices.iter().map(|&i| (i, Err(reason.clone()))).collect(),
            ..FileOutcome::default()
        };
        let bytes = match read_inside(root, file) {
            Ok(bytes) => bytes,
            Err(reason) => return fail(reason),
        };

        let key = (lang.name(), *blake3::hash(&bytes).as_bytes());
        let source = String::from_utf8_lossy(&bytes);
        let cached = self.lock().get(&key).cloned();
        let (outline, was_cached) = match cached {
            Some(outline) => (outline, true),
            None => {
                let outline = Arc::new(lang.outline(&source));
                self.lock().insert(key, Arc::clone(&outline));
                (outline, false)
            }
        };
        let mut outcome = FileOutcome {
            cache_key: Some(key),
            cached: was_cached,
            parsed: !was_cached,
            ..FileOutcome::default()
        };
        let outline = match outline.as_ref() {
            Ok(outline) => outline,
            Err(e) => {
                outcome.nodes = fail(UnmatchedReason::Outline(e.clone())).nodes;
                return outcome;
            }
        };

        let lines = LineIndex::new(&source);
        let index = SymbolIndex::new(outline);
        outcome.nodes = indices
            .iter()
            .map(|&i| (i, match_node(&nodes[i], file, &index, &lines)))
            .collect();
        outcome
    }
}

/// Reads `file` under `root`, refusing anything that leads outside it.
fn read_inside(root: &io::Result<PathBuf>, file: &str) -> Result<Vec<u8>, UnmatchedReason> {
    let root = root
        .as_ref()
        .map_err(|e| UnmatchedReason::Unreadable(format!("repository root: {e}")))?;
    let rel = Path::new(file);
    if file.is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(UnmatchedReason::OutsideRepo);
    }
    let path = root.join(rel).canonicalize().map_err(io_reason)?;
    if !path.starts_with(root) {
        return Err(UnmatchedReason::OutsideRepo);
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .and_then(|f| f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io_reason)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(UnmatchedReason::TooLarge);
    }
    Ok(bytes)
}

fn io_reason(e: io::Error) -> UnmatchedReason {
    if e.kind() == io::ErrorKind::NotFound {
        UnmatchedReason::Missing
    } else {
        UnmatchedReason::Unreadable(e.to_string())
    }
}

/// Byte offsets of line starts, for slicing a span's text.
struct LineIndex<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    fn new(source: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(i, _)| i + 1))
            .filter(|&i| i < source.len() || i == 0)
            .collect();
        Self { source, starts }
    }

    /// The number of lines, at least 1.
    fn count(&self) -> u32 {
        u32::try_from(self.starts.len()).unwrap_or(u32::MAX).max(1)
    }

    /// The text of lines `span.start..=span.end`, clamped to the file.
    fn text(&self, span: Span) -> &'a str {
        let at = |line: u32| {
            usize::try_from(line)
                .ok()
                .and_then(|l| self.starts.get(l.saturating_sub(1)))
                .copied()
        };
        let from = at(span.start).unwrap_or(self.source.len());
        let to = span
            .end
            .checked_add(1)
            .and_then(at)
            .unwrap_or(self.source.len());
        self.source.get(from..to.max(from)).unwrap_or("")
    }
}

/// A hash of `text`: BLAKE3, the first 16 bytes in hex. Opaque.
fn content_hash(text: &str) -> String {
    let hash = blake3::hash(text.as_bytes());
    hash.as_bytes()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A file's symbols indexed by match key, built once per file and run.
struct SymbolIndex<'a> {
    outline: &'a Outline,
    by_key: HashMap<String, Vec<&'a Symbol>>,
}

impl<'a> SymbolIndex<'a> {
    fn new(outline: &'a Outline) -> Self {
        let mut by_key: HashMap<String, Vec<&'a Symbol>> = HashMap::new();
        for symbol in &outline.symbols {
            let mut keys: Vec<String> = symbol.names.iter().flat_map(|n| match_keys(n)).collect();
            keys.sort();
            keys.dedup();
            for key in keys {
                by_key.entry(key).or_default().push(symbol);
            }
        }
        Self { outline, by_key }
    }

    /// Symbols that share a key with `keys`, each once, in source order.
    fn named(&self, keys: &[String]) -> Vec<&'a Symbol> {
        let mut found: Vec<&'a Symbol> = keys
            .iter()
            .filter_map(|k| self.by_key.get(k))
            .flatten()
            .copied()
            .collect();
        found.sort_by_key(|s| (s.span.start, s.span.end, s.head.start));
        found.dedup_by(|a, b| std::ptr::eq(*a, *b));
        found
    }
}

/// Matches one node against a file's outline; see [`MatchRule`].
fn match_node(
    node: &Node,
    file: &str,
    index: &SymbolIndex<'_>,
    lines: &LineIndex<'_>,
) -> Result<(Found, MatchRule), UnmatchedReason> {
    let label = node.label.trim();
    let base = file.rsplit('/').next().unwrap_or(file);
    if label == base || label == file {
        let span = Span {
            start: 1,
            end: lines.count(),
        };
        let found = Found {
            kind: NodeKind::File,
            span,
            signature: None,
            doc: index.outline.file_doc.clone(),
            content_hash: content_hash(lines.text(span)),
        };
        return Ok((found, MatchRule::File));
    }

    let line = node.span.map(|s| s.start);
    let heads = |s: &&Symbol| line.is_some_and(|l| s.head.start <= l && l <= s.head.end);
    let mut by_name = index.named(&match_keys(label));

    let at_line_named: Vec<&Symbol> = by_name.iter().copied().filter(heads).collect();
    let (symbol, rule) = if let Some(s) = innermost(&at_line_named) {
        (s, MatchRule::LineAndName)
    } else {
        if by_name.len() > 1 && !label.starts_with("impl") {
            by_name.retain(|s| s.kind != NodeKind::Impl);
        }
        if let Some(l) = line
            && by_name.len() > 1
        {
            let dist = |s: &&Symbol| s.head.start.abs_diff(l).min(s.head.end.abs_diff(l));
            let best = by_name.iter().map(dist).min().unwrap_or(0);
            by_name.retain(|s| dist(s) == best);
        }
        match by_name.as_slice() {
            [s] => (*s, MatchRule::NameOnly),
            [_, _, ..] => return Err(UnmatchedReason::Ambiguous(by_name.len())),
            [] => {
                let at_line: Vec<&Symbol> = index.outline.symbols.iter().filter(heads).collect();
                match at_line.as_slice() {
                    [s] => (*s, MatchRule::LineOnly),
                    [] => return Err(UnmatchedReason::NoSymbol),
                    _ => return Err(UnmatchedReason::Ambiguous(at_line.len())),
                }
            }
        }
    };

    let found = Found {
        kind: symbol.kind,
        span: symbol.span,
        signature: symbol.signature.clone(),
        doc: symbol.doc.clone(),
        content_hash: content_hash(lines.text(symbol.span)),
    };
    Ok((found, rule))
}

/// The innermost of several symbols: the one that starts last, then the
/// shortest.
fn innermost<'a>(symbols: &[&'a Symbol]) -> Option<&'a Symbol> {
    symbols
        .iter()
        .copied()
        .max_by_key(|s| (s.span.start, std::cmp::Reverse(s.span.end)))
}

/// The keys a label or a symbol name is compared by.
///
/// Generic arguments, a trailing argument list, a leading `impl`, a trailing
/// `!` and path qualifiers (`a::b`, `.b`) are dropped and whitespace is
/// collapsed. A `Trait for Type` key also yields `Type`. So `Router<S>` gives
/// `Router`, `.save()` gives `save`, and `impl fmt::Display for NotesError`
/// gives `Display for NotesError` and `NotesError`.
pub fn match_keys(label: &str) -> Vec<String> {
    let no_generics = strip_generics(label);
    let head = no_generics.split('(').next().unwrap_or("");
    let mut tokens: Vec<&str> = head
        .split_whitespace()
        .map(|t| {
            let t = t.rsplit("::").next().unwrap_or(t);
            let t = t.trim_end_matches('!');
            t.rsplit('.').find(|s| !s.is_empty()).unwrap_or(t)
        })
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.first() == Some(&"impl") {
        tokens.remove(0);
    }
    let full = tokens.join(" ");
    let mut keys = Vec::new();
    if let Some((_, ty)) = full.split_once(" for ") {
        keys.push(ty.to_owned());
    }
    if !full.is_empty() {
        keys.insert(0, full);
    }
    keys
}

/// `label` without anything inside angle brackets. An arrow's `>` is kept.
fn strip_generics(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut depth = 0usize;
    let mut prev = '\0';
    for c in label.chars() {
        match c {
            '<' => depth += 1,
            '>' if prev != '-' && depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
        if depth > 0 && c == '<' {
            out.push(' ');
        }
        prev = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_keys_normalise_graphify_labels() {
        assert_eq!(match_keys("Router<S>"), ["Router"]);
        assert_eq!(match_keys("check_title()"), ["check_title"]);
        assert_eq!(match_keys(".save()"), ["save"]);
        assert_eq!(match_keys("NoteService::create"), ["create"]);
        assert_eq!(
            match_keys("impl Store for MemoryStore"),
            ["Store for MemoryStore", "MemoryStore"]
        );
        assert_eq!(
            match_keys("impl fmt::Display for NotesError"),
            ["Display for NotesError", "NotesError"]
        );
        assert_eq!(match_keys("impl<S: Store> NoteService<S>"), ["NoteService"]);
        assert_eq!(match_keys("my_macro!"), ["my_macro"]);
        assert_eq!(match_keys("f(x: Vec<u8>) -> u8"), ["f"]);
        assert!(match_keys("").is_empty());
        assert!(match_keys("<<<").is_empty());
    }

    #[test]
    fn line_index_slices_whole_lines() {
        let idx = LineIndex::new("a\nbb\nccc\n");
        assert_eq!(idx.count(), 3);
        assert_eq!(idx.text(Span { start: 2, end: 3 }), "bb\nccc\n");
        assert_eq!(idx.text(Span { start: 3, end: 99 }), "ccc\n");
        assert_eq!(idx.text(Span { start: 50, end: 60 }), "");
        let empty = LineIndex::new("");
        assert_eq!(empty.count(), 1);
        assert_eq!(empty.text(Span { start: 1, end: 1 }), "");
        let no_nl = LineIndex::new("x\ny");
        assert_eq!(no_nl.count(), 2);
        assert_eq!(no_nl.text(Span { start: 2, end: 2 }), "y");
    }

    #[test]
    fn content_hash_is_short_hex() {
        let h = content_hash("fn a() {}\n");
        assert_eq!(h.len(), 32);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(h, content_hash("fn b() {}\n"));
    }
}
