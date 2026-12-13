//! Tree-sitter enrichment, one module per language.
//!
//! graphify gives each code node an id, a label, a file and a start line.
//! Enrichment reads the file and fills in what graphify leaves out: the
//! node's [`NodeKind`], its full line range, its signature, its leading doc
//! comment and a hash of its text. It also sets each node's `category` from its
//! file path ([`classify`]) and names a file graphify lists without a kind
//! ([`NodeKind::File`]). It never changes a node's id, label, file or
//! community.
//!
//! Files are read through [`SourceRoots`]: one repository, or a system where a
//! file is `<name>/<path>` and is read from the root of the member `name`,
//! never from another member's. The rules that read a path (the category,
//! whether a label names its file) see the path inside the repository, so a
//! member called `tests` does not make its files tests.
//!
//! ```no_run
//! # let mut nodes: Vec<cairn_core::Node> = Vec::new();
//! let roots = cairn_graph::load::SourceRoots::single(".");
//! let report = cairn_enrich::enrich(&roots, &mut nodes);
//! println!("{} of {} code nodes matched", report.matched, report.code_nodes);
//! ```
//!
//! Each language implements [`Language`]; [`lang::LANGUAGES`] lists them. How a
//! node is matched to a definition is described on [`MatchRule`].

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use cairn_core::{Node, NodeId, NodeKind, Span};
use cairn_graph::engine::is_member_name;
pub use cairn_graph::load::SourceRoots;
use rayon::prelude::*;

pub mod calls;
pub mod category;
pub mod complexity;
pub mod concepts;
pub mod lang;
pub mod summary;

pub use category::classify;
pub use lang::{Language, Outline, OutlineError, Symbol};

/// Files larger than this are not read; their nodes stay unmatched.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Enriches `nodes` in place from the source files under `roots`, with a
/// fresh cache. See [`Enricher::enrich`].
pub fn enrich(roots: &SourceRoots, nodes: &mut [Node]) -> EnrichReport {
    Enricher::new().enrich(roots, nodes)
}

/// Enriches nodes, infers calls and grades complexity, and keeps what it
/// parsed between runs.
///
/// Each file is parsed for three things: its outline ([`Enricher::enrich`]),
/// its call sites ([`Enricher::infer_calls`]) and its branch points
/// ([`Enricher::grade_nodes`]). Each is a function of the file's bytes
/// alone, so each is cached by a hash of those bytes (and, for outlines, the
/// language): a second run over an unchanged repository parses nothing, and
/// gives exactly what a fresh `Enricher` would. After each run a cache keeps
/// only the entries that run used, so it stays the size of one repository (or
/// one system). Runs on one `Enricher` may overlap and each stays correct, but
/// a run drops entries that only another run used; keep one `Enricher` per
/// repository.
#[derive(Debug, Default)]
pub struct Enricher {
    outlines: Memo<CacheKey, Result<Outline, OutlineError>>,
    calls: Memo<ContentHash, lang::rust::FileCalls>,
    branches: Memo<complexity::BranchKey, complexity::BranchLines>,
}

/// A blake3 hash of a file's bytes.
pub(crate) type ContentHash = [u8; 32];

type CacheKey = (&'static str, ContentHash);

/// The hash a [`Memo`] is keyed by.
pub(crate) fn file_hash(bytes: &[u8]) -> ContentHash {
    *blake3::hash(bytes).as_bytes()
}

/// Values computed from a file's content, by a key that holds its hash.
///
/// One cell per key: the first thread to reach it computes, any other waits
/// for that result, so each content is computed once in a run and the counts
/// do not depend on scheduling.
pub(crate) struct Memo<K, V> {
    map: Mutex<HashMap<K, Arc<OnceLock<Arc<V>>>>>,
}

/// The number of entries only: a cache of a whole system is long.
impl<K, V> fmt::Debug for Memo<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let entries = self.map.lock().map_or(0, |m| m.len());
        f.debug_struct("Memo").field("entries", &entries).finish()
    }
}

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }
}

impl<K: std::hash::Hash + Eq, V> Memo<K, V> {
    /// The value for `key`, from `make` when no run has computed it yet, and
    /// whether this call computed it.
    pub(crate) fn get_or(&self, key: K, make: impl FnOnce() -> V) -> (Arc<V>, bool) {
        let cell = Arc::clone(self.lock().entry(key).or_default());
        let mut made = false;
        let value = cell.get_or_init(|| {
            made = true;
            Arc::new(make())
        });
        (Arc::clone(value), made)
    }

    /// Drops every entry whose key is not in `used`.
    pub(crate) fn keep_only(&self, used: &HashSet<K>) {
        self.lock().retain(|key, _| used.contains(key));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<K, Arc<OnceLock<Arc<V>>>>> {
        // The map holds no invariant a panicking thread could break.
        self.map.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What one enrichment run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnrichReport {
    /// Nodes whose file is in a registered language and that are not external.
    pub code_nodes: usize,
    /// Code nodes that got a kind other than [`NodeKind::Unknown`].
    pub matched: usize,
    /// Nodes whose kind and span were left alone: external, without a file, or not
    /// in a code file. Their `category` is still set when they have a file.
    pub skipped: usize,
    /// Distinct file contents parsed in this run.
    pub files_parsed: usize,
    /// Files whose outline was already cached, from an earlier run or from a
    /// file with the same content in this one.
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
/// Labels and symbol names are compared through [`match_keys`]. The
/// candidates are the definitions that share a key with the label. A label
/// that names an impl block (`impl ...`) only ever matches an impl block.
/// When several candidates fit a rule, those whose own first key equals the
/// label's first key are preferred, then, for a label that does not name an
/// impl block, those that are not impl blocks, then those that are not enum
/// variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchRule {
    /// The label is the file's name or path: the node is the file.
    File,
    /// A candidate whose head (leading docs and attributes down to the line of
    /// its name) holds the node's start line. Of several, the innermost.
    LineAndName,
    /// No candidate heads the line (or the node has none), and exactly one
    /// candidate is left after the preferences.
    NameOnly,
    /// Like [`MatchRule::NameOnly`], but several candidates were left and the
    /// one whose head is nearest the node's line was taken. A guess.
    NameNearest,
    /// No definition in the file shares a key with the label, but exactly one
    /// heads the line, counting enum variants only when nothing else does.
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
    /// The file path is absolute, has `..`, leads outside its repository, or
    /// (in a system) does not start with the name of a member.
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
            MatchRule::NameNearest => "name_nearest",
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

/// Sets the category of a node from its file, and names a file graphify lists
/// without a kind. An external node or one without a file stays as it is.
/// Both rules read the path inside the node's repository.
fn categorise(roots: &Roots, node: &mut Node) {
    if node.kind == NodeKind::External {
        return;
    }
    let Some(file) = node.file.as_deref() else {
        return;
    };
    let in_repo = roots.in_repo(file);
    node.category = category::classify(in_repo);
    if node.kind == NodeKind::Unknown
        && lang::for_path(file).is_none()
        && cairn_core::labels_file(&node.label, in_repo)
    {
        node.kind = NodeKind::File;
    }
}

impl Enricher {
    /// An enricher with an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enriches `nodes` in place from the source files under `roots`.
    ///
    /// For each node in a registered language this sets `kind`, `span`,
    /// `signature`, `doc` and `content_hash` when the node matches a
    /// definition. A node that does not match is reset to what the adapter
    /// gives: `kind: unknown`, `span` narrowed to its start line, no signature,
    /// doc or hash, so stale data from an earlier run never survives. External nodes,
    /// nodes without a file and nodes in files of no registered language are
    /// skipped. Files are read in parallel. The run never fails as a whole:
    /// every problem is a per-node entry in [`EnrichReport::unmatched`].
    pub fn enrich(&self, roots: &SourceRoots, nodes: &mut [Node]) -> EnrichReport {
        let mut report = EnrichReport::default();
        let roots = Roots::new(roots);
        for node in nodes.iter_mut() {
            categorise(&roots, node);
        }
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

        let view: &[Node] = nodes;
        let outcomes: Vec<FileOutcome> = by_file
            .into_par_iter()
            .map(|(file, (lang, indices))| self.enrich_file(&roots, file, lang, &indices, view))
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
                    Err(reason) => {
                        let line = node.span.map(|s| s.start);
                        node.kind = NodeKind::Unknown;
                        node.span = line.map(|l| Span { start: l, end: l });
                        node.signature = None;
                        node.doc = None;
                        node.content_hash = None;
                        report.unmatched.push(Unmatched {
                            id: node.id.clone(),
                            label: node.label.clone(),
                            file: node.file.clone(),
                            line,
                            reason,
                        });
                    }
                }
            }
        }
        report.unmatched.sort_by(|a, b| {
            (&a.file, a.line, &a.id, &a.label).cmp(&(&b.file, b.line, &b.id, &b.label))
        });
        self.outlines.keep_only(&used);
        report
    }

    /// [`calls::infer`], with call sites cached in this `Enricher`.
    pub fn infer_calls<'a>(
        &self,
        roots: &SourceRoots,
        nodes: &[Node],
        edges: impl IntoIterator<Item = &'a cairn_core::Edge>,
    ) -> Vec<cairn_core::Edge> {
        calls::infer_with(&self.calls, roots, nodes, edges)
    }

    /// [`complexity::grade_nodes`], with branch points cached in this
    /// `Enricher`.
    pub fn grade_nodes<'a>(
        &self,
        roots: &SourceRoots,
        nodes: &mut [Node],
        edges: impl IntoIterator<Item = &'a cairn_core::Edge>,
    ) {
        complexity::grade_with(&self.branches, roots, nodes, edges);
    }

    fn enrich_file(
        &self,
        roots: &Roots,
        file: &str,
        lang: &'static dyn Language,
        indices: &[usize],
        nodes: &[Node],
    ) -> FileOutcome {
        let fail = |reason: UnmatchedReason| FileOutcome {
            nodes: indices.iter().map(|&i| (i, Err(reason.clone()))).collect(),
            ..FileOutcome::default()
        };
        let bytes = match read_inside(roots, file) {
            Ok(bytes) => bytes,
            Err(reason) => return fail(reason),
        };

        let key = (lang.name(), file_hash(&bytes));
        let source = lf_endings(String::from_utf8_lossy(&bytes));
        let (outline, parsed) = self.outlines.get_or(key, || lang.outline(&source));
        let mut outcome = FileOutcome {
            cache_key: Some(key),
            cached: !parsed,
            parsed,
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
        let in_repo = roots.in_repo(file);
        outcome.nodes = indices
            .iter()
            .map(|&i| (i, match_node(&nodes[i], in_repo, &index, &lines)))
            .collect();
        outcome
    }
}

/// The roots of one run, each canonicalised once.
///
/// For one repository a file is a path under its root. For a system a file
/// is `<name>/<path>`: the first segment names the member, and only a member
/// whose name passes [`is_member_name`] is ever found, so a name with a `/`,
/// a `..` or a drive in it never leads anywhere.
#[derive(Debug)]
pub(crate) struct Roots {
    system: bool,
    /// The member names and their canonical roots; one entry named `""` for
    /// one repository.
    members: Vec<(String, io::Result<PathBuf>)>,
}

impl Roots {
    pub(crate) fn new(roots: &SourceRoots) -> Self {
        let members = roots
            .roots()
            .into_iter()
            .filter(|(name, _)| name.is_none_or(is_member_name))
            .map(|(name, root)| (name.unwrap_or("").to_owned(), root.canonicalize()))
            .collect();
        Roots {
            system: roots.is_system(),
            members,
        }
    }

    /// The canonical root of `file`'s repository and the path inside it.
    /// `None` when the first segment of a system's file names no member.
    /// The path inside is not checked here; [`crate::read_inside`] checks it.
    pub(crate) fn locate<'f>(&self, file: &'f str) -> Option<(&io::Result<PathBuf>, &'f str)> {
        if !self.system {
            return self.members.first().map(|(_, root)| (root, file));
        }
        let (name, rest) = file.split_once('/')?;
        self.members
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, root)| (root, rest))
    }

    /// `file` as a path inside its repository, for the rules that read a path
    /// (the category, whether a label names the file): `src/lib.rs` for
    /// `tests/src/lib.rs` in a system with a member `tests`. A file of one
    /// repository, or one whose first segment names no member, is returned
    /// as it is.
    pub(crate) fn in_repo<'f>(&self, file: &'f str) -> &'f str {
        if self.system {
            self.locate(file).map_or(file, |(_, rest)| rest)
        } else {
            file
        }
    }
}

/// Reads `file` under the root of its own repository, refusing a file of a
/// system whose first segment names no member, anything that leads outside
/// that root (in a system, into another member too) and anything that is not
/// a regular file.
pub(crate) fn read_inside(roots: &Roots, file: &str) -> Result<Vec<u8>, UnmatchedReason> {
    let (root, rel) = roots.locate(file).ok_or(UnmatchedReason::OutsideRepo)?;
    let root = root
        .as_ref()
        .map_err(|e| UnmatchedReason::Unreadable(format!("repository root: {e}")))?;
    let plain = Path::new(rel)
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if rel.is_empty() || !plain {
        return Err(UnmatchedReason::OutsideRepo);
    }
    let path = root.join(rel).canonicalize().map_err(io_reason)?;
    // The canonical root of this file's repository: a link or a name that
    // leads into another member is outside it.
    if !path.starts_with(root) {
        return Err(UnmatchedReason::OutsideRepo);
    }
    // A FIFO or device would block or never end.
    if !std::fs::metadata(&path).map_err(io_reason)?.is_file() {
        return Err(UnmatchedReason::Unreadable("not a regular file".to_owned()));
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

/// `source` with each CRLF read as LF, before it is parsed or sliced.
///
/// What enrichment derives from a file's text, `content_hash` and the
/// signature and doc that narration hashes with it, is compared across
/// machines (a lead's pin, an exported progress record, a baked lesson). The
/// same commit checked out with LF and with CRLF endings (`core.autocrlf=true`)
/// must give the same values, so the file is read as if it had LF endings.
/// Escapes are left alone: a `\r\n` written inside a string stays. A file with
/// no CRLF is not copied and reads as before; a lone `\r` is text and is kept.
fn lf_endings(source: Cow<'_, str>) -> Cow<'_, str> {
    if source.contains("\r\n") {
        Cow::Owned(source.replace("\r\n", "\n"))
    } else {
        source
    }
}

/// A hash of `text`: BLAKE3, the first 16 bytes in hex. Opaque.
///
/// The text is the span's whole lines, as the contract defines `content_hash`,
/// so other text on the first or last line (a trailing comment) counts too. It
/// is sliced from the source as [`lf_endings`] gives it, so CRLF reads as LF.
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
    /// Each symbol's first key: the first key of its first name.
    primary: Vec<Option<String>>,
    by_key: HashMap<String, Vec<usize>>,
}

impl<'a> SymbolIndex<'a> {
    fn new(outline: &'a Outline) -> Self {
        let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
        let mut primary = Vec::with_capacity(outline.symbols.len());
        for (i, symbol) in outline.symbols.iter().enumerate() {
            let mut keys: Vec<String> = symbol.names.iter().flat_map(|n| match_keys(n)).collect();
            primary.push(keys.first().cloned());
            keys.sort();
            keys.dedup();
            for key in keys {
                by_key.entry(key).or_default().push(i);
            }
        }
        Self {
            outline,
            primary,
            by_key,
        }
    }

    fn symbol(&self, i: usize) -> &'a Symbol {
        &self.outline.symbols[i]
    }

    /// Symbols that share a key with `keys`, each once, in source order.
    fn named(&self, keys: &[String]) -> Vec<usize> {
        let mut found: Vec<usize> = keys
            .iter()
            .filter_map(|k| self.by_key.get(k))
            .flatten()
            .copied()
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Applies the preferences of [`MatchRule`] to `candidates`: those whose
    /// first key is `primary`, then non-impl blocks unless `impl_label`, then
    /// non-variants. Each step only narrows when something is left.
    fn prefer(&self, candidates: &mut Vec<usize>, primary: Option<&str>, impl_label: bool) {
        narrow(candidates, |i| {
            primary.is_some() && self.primary[i].as_deref() == primary
        });
        if !impl_label {
            narrow(candidates, |i| self.symbol(i).kind != NodeKind::Impl);
        }
        // An enum variant can share its name with a type (`Circle(Circle)`) or,
        // on a one-line enum, its line with the enum; it wins only when nothing
        // else fits.
        narrow(candidates, |i| self.symbol(i).kind != NodeKind::Variant);
    }
}

/// Keeps the items that pass `keep`, unless none does.
fn narrow(items: &mut Vec<usize>, keep: impl Fn(usize) -> bool) {
    if items.iter().any(|&i| keep(i)) {
        items.retain(|&i| keep(i));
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
    if cairn_core::labels_file(label, file) {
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

    let keys = match_keys(label);
    let primary = keys.first().map(String::as_str);
    let impl_label = label.starts_with("impl ") || label.starts_with("impl<");
    let line = node.span.map(|s| s.start);
    let heads = |i: usize| {
        let head = index.symbol(i).head;
        line.is_some_and(|l| head.start <= l && l <= head.end)
    };

    let mut candidates = index.named(&keys);
    let any_named = !candidates.is_empty();
    if impl_label {
        candidates.retain(|&i| index.symbol(i).kind == NodeKind::Impl);
    }

    let mut at_line: Vec<usize> = candidates.iter().copied().filter(|&i| heads(i)).collect();
    index.prefer(&mut at_line, primary, impl_label);
    let chosen = if let Some(i) = innermost(index, &at_line) {
        (i, MatchRule::LineAndName)
    } else {
        index.prefer(&mut candidates, primary, impl_label);
        match candidates.as_slice() {
            [i] => (*i, MatchRule::NameOnly),
            [] if any_named => return Err(UnmatchedReason::NoSymbol),
            [] => {
                let mut at_line: Vec<usize> = (0..index.outline.symbols.len())
                    .filter(|&i| heads(i))
                    .collect();
                narrow(&mut at_line, |i| index.symbol(i).kind != NodeKind::Variant);
                match at_line.as_slice() {
                    [i] => (*i, MatchRule::LineOnly),
                    [] => return Err(UnmatchedReason::NoSymbol),
                    _ => return Err(UnmatchedReason::Ambiguous(at_line.len())),
                }
            }
            _ => match nearest(index, &candidates, line) {
                Some(i) => (i, MatchRule::NameNearest),
                None => return Err(UnmatchedReason::Ambiguous(candidates.len())),
            },
        }
    };

    let symbol = index.symbol(chosen.0);
    let found = Found {
        kind: symbol.kind,
        span: symbol.span,
        signature: symbol.signature.clone(),
        doc: symbol.doc.clone(),
        content_hash: content_hash(lines.text(symbol.span)),
    };
    Ok((found, chosen.1))
}

/// The innermost of several symbols: the one that starts last, then the
/// shortest.
fn innermost(index: &SymbolIndex<'_>, candidates: &[usize]) -> Option<usize> {
    candidates.iter().copied().max_by_key(|&i| {
        let span = index.symbol(i).span;
        (span.start, std::cmp::Reverse(span.end))
    })
}

/// The candidate whose head is nearest `line`, if exactly one is nearest.
fn nearest(index: &SymbolIndex<'_>, candidates: &[usize], line: Option<u32>) -> Option<usize> {
    let line = line?;
    let dist = |i: usize| {
        let head = index.symbol(i).head;
        head.start.abs_diff(line).min(head.end.abs_diff(line))
    };
    let best = candidates.iter().map(|&i| dist(i)).min()?;
    match candidates
        .iter()
        .filter(|&&i| dist(i) == best)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [i] => Some(**i),
        _ => None,
    }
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
/// Where brackets were removed a space separates the words around them,
/// except before `::`, `.`, `(` or `!`, so `Router<S>::route` gives
/// `Router::route`.
fn strip_generics(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut depth = 0usize;
    let mut prev = '\0';
    let mut gap = false;
    for c in label.chars() {
        match c {
            '<' => depth += 1,
            '>' if prev != '-' && depth > 0 => {
                depth -= 1;
                gap = depth == 0;
            }
            _ if depth == 0 => {
                if gap && !matches!(c, ':' | '.' | '(' | '!') {
                    out.push(' ');
                }
                gap = false;
                out.push(c);
            }
            _ => {}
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
        assert_eq!(match_keys("NoteService<S>::create"), ["create"]);
        assert_eq!(match_keys("Router<S>::route()"), ["route"]);
        assert_eq!(match_keys("impl<T>Foo<T>"), ["Foo"]);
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

    #[test]
    fn lf_endings_reads_crlf_as_lf_and_nothing_else() {
        let read = |t: &str| lf_endings(Cow::Borrowed(t)).into_owned();
        assert_eq!(read("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(read("a\r\nb\nc"), "a\nb\nc");
        // A lone CR is text, not a line ending.
        assert_eq!(read("a\rb\r"), "a\rb\r");
        assert_eq!(read("a\r\r\nb"), "a\r\nb");
        // Text with no CRLF is not copied.
        assert!(matches!(
            lf_endings(Cow::Borrowed("a\nb")),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_span_with_crlf_gets_the_content_hash_it_has_with_lf() {
        let lf = "fn a() {}\n\nfn b() {\n    1\n}\n";
        let crlf = lf_endings(Cow::Owned(lf.replace('\n', "\r\n")));
        let (l, c) = (LineIndex::new(lf), LineIndex::new(&crlf));
        assert_eq!(l.count(), c.count());
        for (start, end) in [(1, 1), (3, 5), (1, 5), (5, 9)] {
            let span = Span { start, end };
            assert_eq!(content_hash(c.text(span)), content_hash(l.text(span)));
        }
    }
}
