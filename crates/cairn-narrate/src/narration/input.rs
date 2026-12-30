//! What one narration slot is about: graph facts, the source shown to the
//! model, and what to show when there is no narration.
//!
//! The builders [`SlotInput::node`], [`SlotInput::step`], [`SlotInput::area`]
//! and [`SlotInput::path_intro`] collect these through a [`Context`]: the
//! loaded graph for neighbours, a [`EnrichedNodes`] for the enriched nodes
//! (kind, span, signature and doc comment come from enrichment, not from
//! graphify), and a [`SourceText`] for the code; [`RepoFiles`] reads it from
//! the repository, or from each member of a system.

use std::collections::HashMap;
use std::path::{Component, Path as FsPath, PathBuf};

use cairn_core::{Area, NarrationSlot, Node, NodeId, NodeKind, Path, SlotKind, Span, Step};
use cairn_graph::engine::is_member_name;
use cairn_graph::load::{Graph, SourceRoots};
use cairn_graph::query::{callees, callers, tests_for};

/// Most lines of one slice of the subject's own source.
pub const MAX_SLICE_LINES: u32 = 150;
/// Most lines of a slice that only supports the subject (an area's hub, a
/// path's first steps).
pub const MAX_SUPPORT_LINES: u32 = 60;
/// Most bytes of source text in one input, over all its slices.
pub const MAX_SOURCE_BYTES: usize = 48 * 1024;
/// Most slices in one input.
pub const MAX_SLICES: usize = 4;
/// Most neighbours (callers, callees, tests, hubs, steps) listed in the facts
/// for each kind.
pub const MAX_LISTED: usize = 12;

/// A range of lines of one file, as it was shown to the model. Citations are
/// valid only inside a slice.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SourceSlice {
    /// The file, relative to the repository root with `/` between segments.
    pub file: String,
    /// The lines `text` holds. `end` is the last line actually present.
    pub span: Span,
    /// The text of those lines, joined with `\n`.
    pub text: String,
    /// The part of `file` that names its repository: empty for one
    /// repository, `<name>/` for a member of a system (see
    /// [`SourceText::path_in_repo`]). Only the content hash reads it.
    repo: String,
}

impl SourceSlice {
    /// A slice of `text`, which holds the lines from `start` on. The span ends
    /// at the last line `text` holds. `None` when `text` is empty or `start`
    /// is 0.
    /// One final `\n` is dropped, so `text` and the span always agree.
    pub fn new(file: impl Into<String>, start: u32, text: impl Into<String>) -> Option<Self> {
        let mut text = text.into();
        if text.ends_with('\n') {
            text.pop();
        }
        let lines = u32::try_from(text.split('\n').count()).ok()?;
        if start == 0 || text.is_empty() {
            return None;
        }
        Some(SourceSlice {
            file: file.into(),
            span: Span {
                start,
                end: start.checked_add(lines - 1)?,
            },
            text,
            repo: String::new(),
        })
    }

    /// The file as a path inside its repository: `src/lib.rs` for
    /// `core/src/lib.rs` in a system; `file` for one repository.
    fn file_in_repo(&self) -> &str {
        self.file.strip_prefix(&self.repo).unwrap_or(&self.file)
    }

    /// Whether `line` is inside the slice.
    pub fn covers(&self, line: u32) -> bool {
        self.span.start <= line && line <= self.span.end
    }
}

/// What a slot shows when there is no narration: the doc comment and the
/// signature, as the source has them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fallback {
    /// The declaration without its body, if the subject has one.
    pub signature: Option<String>,
    /// The doc comment, or for an area its one-line summary.
    pub doc: Option<String>,
}

impl Fallback {
    /// The signature and doc comment of `node`.
    pub fn of_node(node: &Node) -> Self {
        Fallback {
            signature: node.signature.clone(),
            doc: node.doc.clone(),
        }
    }

    /// Whether there is nothing to show.
    pub fn is_empty(&self) -> bool {
        self.signature.is_none() && self.doc.is_none()
    }
}

/// Everything a prompt for one slot is built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotInput {
    /// The slot this input fills.
    pub slot: NarrationSlot,
    /// Facts from the graph, one per line, for example `kind: function`.
    /// Text from the repository (names, signatures, doc comments) is data
    /// here, never instructions.
    pub facts: Vec<String>,
    /// The source shown to the model, in reading order. A narration can only
    /// cite lines inside these.
    pub sources: Vec<SourceSlice>,
    /// What the narration is about beyond the source, with no line numbers
    /// or counts: a node's signature and doc comment, a path's title and step
    /// titles, an area's name and hubs. These count in
    /// [`content_hash`](SlotInput::content_hash), so a change to them makes
    /// the narration stale while moving a caller does not.
    pub about: Vec<String>,
    /// What to show without a narration.
    pub fallback: Fallback,
}

/// Finds a node by id, enriched where possible.
pub trait EnrichedNodes {
    /// The node with this id, or `None`.
    fn node(&self, id: &NodeId) -> Option<Node>;
}

/// The graph's own nodes, as graphify wrote them (not enriched).
impl EnrichedNodes for Graph {
    fn node(&self, id: &NodeId) -> Option<Node> {
        Graph::node(self, id).cloned()
    }
}

impl EnrichedNodes for HashMap<NodeId, Node> {
    fn node(&self, id: &NodeId) -> Option<Node> {
        self.get(id).cloned()
    }
}

impl<F: Fn(&NodeId) -> Option<Node>> EnrichedNodes for F {
    fn node(&self, id: &NodeId) -> Option<Node> {
        self(id)
    }
}

/// What the builders read: the graph for callers, callees and tests, the
/// enriched nodes, and the source.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    /// The loaded graph.
    pub graph: &'a Graph,
    /// The enriched nodes. A node it does not know is taken from `graph`.
    pub nodes: &'a dyn EnrichedNodes,
    /// The areas, for steps whose slot is an area.
    pub areas: &'a [Area],
    /// The repository's source.
    pub source: &'a dyn SourceText,
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context").finish_non_exhaustive()
    }
}

impl Context<'_> {
    fn node(&self, id: &NodeId) -> Option<Node> {
        self.nodes.node(id).or_else(|| self.graph.node(id).cloned())
    }

    fn lift(&self, nodes: Vec<&Node>) -> Vec<Node> {
        nodes
            .into_iter()
            .map(|n| self.nodes.node(&n.id).unwrap_or_else(|| n.clone()))
            .collect()
    }
}

/// Reads lines of a repository file.
pub trait SourceText {
    /// The text of lines `span.start..=span.end` of `file` (fewer when the
    /// file is shorter), joined with `\n`. `None` when the file cannot be
    /// read or the lines do not exist.
    fn lines(&self, file: &str, span: Span) -> Option<String>;

    /// The path of `file` inside its repository, a suffix of `file`: `file`
    /// itself for one repository, the part after `<name>/` for a file of a
    /// system. The content hash is taken over it, so a slot whose source lies
    /// in one repository has the same hash in a system as alone.
    fn path_in_repo<'f>(&self, file: &'f str) -> &'f str {
        file
    }
}

/// Reads source from the repositories on disk. A file of one repository is
/// a path under its root; a file of a system is `<name>/<path>` and is read
/// from the root of the member `name` (a name that passes
/// [`is_member_name`]). Only plain relative paths whose canonical path stays
/// inside the canonical root of the file's own repository are read, so a
/// file of one member is never read under another member's name.
#[derive(Debug, Clone)]
pub struct RepoFiles {
    roots: SourceRoots,
}

impl RepoFiles {
    /// Reads files under `roots`.
    pub fn new(roots: SourceRoots) -> Self {
        RepoFiles { roots }
    }

    /// The root of `file`'s repository and the path inside it.
    fn locate<'f>(&self, file: &'f str) -> Option<(&FsPath, &'f str)> {
        if !self.roots.is_system() {
            return Some((self.roots.roots().first()?.1, file));
        }
        let (name, rest) = file.split_once('/')?;
        let root = self.roots.root_of(name).filter(|_| is_member_name(name))?;
        Some((root, rest))
    }

    fn resolve(&self, file: &str) -> Option<PathBuf> {
        let (root, file) = self.locate(file)?;
        let rel = FsPath::new(file);
        if file.is_empty()
            || file.contains('\0')
            || !rel.components().all(|c| matches!(c, Component::Normal(_)))
        {
            return None;
        }
        let root = root.canonicalize().ok()?;
        let path = root.join(rel).canonicalize().ok()?;
        path.starts_with(&root).then_some(path)
    }
}

impl SourceText for RepoFiles {
    fn lines(&self, file: &str, span: Span) -> Option<String> {
        let path = self.resolve(file)?;
        let bytes = std::fs::read(path).ok()?;
        take_lines(&String::from_utf8_lossy(&bytes), span)
    }

    fn path_in_repo<'f>(&self, file: &'f str) -> &'f str {
        self.locate(file).map_or(file, |(_, rest)| rest)
    }
}

/// Lines `span.start..=span.end` of `text`, or `None` when there are none.
pub fn take_lines(text: &str, span: Span) -> Option<String> {
    if span.start == 0 || span.end < span.start {
        return None;
    }
    let skip = usize::try_from(span.start - 1).ok()?;
    let take = usize::try_from(span.end - span.start + 1).ok()?;
    let lines: Vec<&str> = text
        .lines()
        .skip(skip)
        .take(take)
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Collects slices under the count and byte budgets.
struct Slices<'a> {
    src: &'a dyn SourceText,
    out: Vec<SourceSlice>,
    bytes: usize,
}

impl<'a> Slices<'a> {
    fn new(src: &'a dyn SourceText) -> Self {
        Slices {
            src,
            out: Vec::new(),
            bytes: 0,
        }
    }

    /// Adds up to `max_lines` lines of `file` from `span.start`, unless that
    /// range overlaps a slice already taken or the budget is spent.
    fn add(&mut self, file: &str, span: Span, max_lines: u32) {
        if self.out.len() >= MAX_SLICES || span.start == 0 || file.chars().any(char::is_control) {
            return;
        }
        let end = span
            .end
            .max(span.start)
            .min(span.start.saturating_add(max_lines - 1));
        if self
            .out
            .iter()
            .any(|s| s.file == file && s.span.start <= end && span.start <= s.span.end)
        {
            return;
        }
        let Some(text) = self.src.lines(
            file,
            Span {
                start: span.start,
                end,
            },
        ) else {
            return;
        };
        let text = cut_to_bytes(&text, MAX_SOURCE_BYTES.saturating_sub(self.bytes));
        if let Some(mut slice) = SourceSlice::new(file, span.start, text) {
            // A suffix of `file` (anything else is taken as the whole file).
            let rest = self.src.path_in_repo(file);
            slice.repo = file.strip_suffix(rest).unwrap_or_default().to_owned();
            self.bytes += slice.text.len();
            self.out.push(slice);
        }
    }

    fn add_node(&mut self, node: &Node, max_lines: u32) {
        let Some(file) = node.file.as_deref() else {
            return;
        };
        // A file, or a node with no line, is shown from the top of its file.
        // A node enrichment did not reach has only its first line; it is
        // shown from there.
        let span = match node.span {
            Some(s) if node.kind == NodeKind::File => Span {
                start: 1,
                end: max_lines.max(s.end),
            },
            Some(s) if s.end <= s.start && node.content_hash.is_none() => Span {
                start: s.start,
                end: s.start.saturating_add(max_lines - 1),
            },
            Some(s) => s,
            None => Span {
                start: 1,
                end: max_lines,
            },
        };
        self.add(file, span, max_lines);
    }
}

/// The whole lines of `text` that fit in `max` bytes. A first line longer
/// than `max` is cut at a character boundary.
fn cut_to_bytes(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut out = String::new();
    for line in text.split('\n') {
        let extra = if out.is_empty() { 0 } else { 1 };
        if out.len() + extra + line.len() > max {
            if out.is_empty() {
                let mut cut = max;
                while !line.is_char_boundary(cut) {
                    cut -= 1;
                }
                out.push_str(&line[..cut]);
            }
            break;
        }
        if extra == 1 {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

/// The wire name of a unit enum value, such as `core_abstractions`.
pub(crate) fn word<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// `kind`'s word, such as `function`.
pub(crate) fn kind_word(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::File => "file",
        NodeKind::Module => "module",
        NodeKind::Struct => "struct",
        NodeKind::Enum => "enum",
        NodeKind::Variant => "enum variant",
        NodeKind::Trait => "trait",
        NodeKind::Impl => "impl block",
        NodeKind::Function => "function",
        NodeKind::Method => "method",
        NodeKind::Const => "constant",
        NodeKind::Type => "type alias",
        NodeKind::Macro => "macro",
        NodeKind::Test => "test",
        NodeKind::External => "external name",
        NodeKind::Unknown => "symbol",
    }
}

/// `create_note() (function, src/handler.rs:12)`.
fn describe(node: &Node) -> String {
    let place = match (&node.file, node.span) {
        (Some(f), Some(s)) => format!(", {f}:{}", s.start),
        (Some(f), None) => format!(", {f}"),
        (None, _) => String::new(),
    };
    format!("{} ({}{place})", node.label, kind_word(node.kind))
}

fn list(facts: &mut Vec<String>, name: &str, nodes: &[Node]) {
    if nodes.is_empty() {
        return;
    }
    let shown: Vec<String> = nodes.iter().take(MAX_LISTED).map(describe).collect();
    let more = nodes.len().saturating_sub(MAX_LISTED);
    let tail = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    facts.push(format!("{name}: {}{tail}", shown.join("; ")));
}

/// The facts about one node: what it is, where, its declaration, and (with
/// `neighbours`) what calls it, what it calls and what tests it.
fn node_facts(cx: &Context, node: &Node, facts: &mut Vec<String>, neighbours: bool) {
    facts.push(format!("name: {}", node.label));
    facts.push(format!("kind: {}", kind_word(node.kind)));
    match (&node.file, node.span) {
        (Some(f), Some(s)) if s.end > s.start => {
            facts.push(format!("defined in: {f}, lines {}-{}", s.start, s.end))
        }
        (Some(f), Some(s)) => facts.push(format!("defined in: {f}, from line {}", s.start)),
        (Some(f), None) => facts.push(format!("defined in: {f}")),
        (None, _) => {}
    }
    if let Some(sig) = &node.signature {
        facts.push(format!("signature: {sig}"));
    }
    if let Some(doc) = &node.doc {
        facts.push(format!("doc comment: {doc}"));
    }
    if let Some(c) = node.complexity {
        facts.push(format!("complexity: {}", word(&c)));
    }
    if neighbours {
        let g = cx.graph;
        list(facts, "called by", &cx.lift(callers(g, &node.id)));
        list(facts, "calls", &cx.lift(callees(g, &node.id)));
        list(facts, "tested by", &cx.lift(tests_for(g, &node.id)));
    }
}

/// What a node's narration rests on besides its source: its name, kind,
/// signature and doc comment (which enrichment keeps outside the span).
fn about_node(node: &Node) -> Vec<String> {
    let mut v = vec![node.label.clone(), kind_word(node.kind).to_owned()];
    v.extend(node.signature.clone());
    v.extend(node.doc.clone());
    v
}

impl SlotInput {
    /// The input for a node slot: the node's facts, its callers, callees and
    /// tests, and its own source. `None` when there is no such node.
    pub fn node(cx: &Context, id: &NodeId) -> Option<SlotInput> {
        let node = cx.node(id)?;
        let mut facts = vec!["subject: one symbol or file of the repository".to_owned()];
        node_facts(cx, &node, &mut facts, true);
        let mut slices = Slices::new(cx.source);
        slices.add_node(&node, MAX_SLICE_LINES);
        Some(SlotInput {
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: id.as_str().to_owned(),
            },
            facts,
            sources: slices.out,
            about: about_node(&node),
            fallback: Fallback::of_node(&node),
        })
    }

    /// The input for a step's slot. A step shares its slot's narration
    /// (ARCHITECTURE.md: two steps about the same node share one), so a step
    /// whose slot is a node or an area gets that node's or area's input, and
    /// only a step with a slot of its own is narrated as a step.
    pub fn step(cx: &Context, step: &Step) -> SlotInput {
        match step.slot.kind {
            SlotKind::Node => {
                if let Some(input) = SlotInput::node(cx, &NodeId::new(step.slot.id.clone())) {
                    return input;
                }
            }
            SlotKind::Area => {
                if let Some(area) = cx.areas.iter().find(|a| a.id.as_str() == step.slot.id) {
                    return SlotInput::area(cx, area);
                }
            }
            SlotKind::Step | SlotKind::PathIntro => {}
        }
        SlotInput::own_step(cx, step)
    }

    /// A step with a slot of its own: the step's title, its focus nodes (the
    /// first with its neighbours) and the code the step shows, then the
    /// focus nodes' own source.
    fn own_step(cx: &Context, step: &Step) -> SlotInput {
        let mut facts = vec![
            "subject: one step of a learning path".to_owned(),
            format!("step title: {}", step.title),
        ];
        let focus: Vec<Node> = step
            .focus
            .iter()
            .filter_map(|id| cx.node(id))
            .take(3)
            .collect();
        for (i, node) in focus.iter().enumerate() {
            facts.push(format!("focus {}: {}", i + 1, describe(node)));
            node_facts(cx, node, &mut facts, i == 0);
        }
        let mut slices = Slices::new(cx.source);
        if let Some(s) = &step.source {
            slices.add(&s.file, s.span, MAX_SLICE_LINES);
        }
        for node in &focus {
            slices.add_node(node, MAX_SUPPORT_LINES);
        }
        let mut about = vec![step.title.clone()];
        about.extend(focus.iter().flat_map(about_node));
        // A step narrated as itself hashes its files with their members'
        // names, even under a node slot (one no longer in the graph): its
        // source need not lie in that node's member.
        let mut sources = slices.out;
        for s in &mut sources {
            s.repo.clear();
        }
        SlotInput {
            slot: step.slot.clone(),
            facts,
            sources,
            about,
            fallback: focus.first().map(Fallback::of_node).unwrap_or_default(),
        }
    }

    /// The input for an area slot: its name, size, summary and hubs, and the
    /// source of its first hubs.
    pub fn area(cx: &Context, area: &Area) -> SlotInput {
        let mut facts = vec![
            "subject: one area of the codebase, a group of related modules".to_owned(),
            format!("area name: {}", area.name),
            format!("nodes in the area: {}", area.size),
        ];
        if let Some(s) = &area.summary {
            facts.push(format!("summary: {}", s.text));
        }
        let hubs: Vec<Node> = area.hubs.iter().filter_map(|id| cx.node(id)).collect();
        list(&mut facts, "most connected members", &hubs);
        let mut slices = Slices::new(cx.source);
        for hub in hubs.iter().take(3) {
            slices.add_node(hub, MAX_SUPPORT_LINES);
        }
        SlotInput {
            slot: NarrationSlot {
                kind: SlotKind::Area,
                id: area.id.as_str().to_owned(),
            },
            facts,
            sources: slices.out,
            about: std::iter::once(area.name.clone())
                .chain(area.summary.as_ref().map(|s| s.text.clone()))
                .chain(hubs.iter().map(|n| n.label.clone()))
                .collect(),
            fallback: Fallback {
                signature: None,
                doc: area.summary.as_ref().map(|s| s.text.clone()),
            },
        }
    }

    /// The input for the opening of a path: its title, its steps in order,
    /// and the code of its first steps.
    pub fn path_intro(cx: &Context, path: &Path) -> SlotInput {
        let mut facts = vec![
            "subject: the opening of a learning path".to_owned(),
            format!("path title: {}", path.title),
            format!("path kind: {}", word(&path.kind).replace('_', " ")),
            format!("number of steps: {}", path.steps.len()),
        ];
        for (i, step) in path.steps.iter().take(MAX_LISTED).enumerate() {
            facts.push(format!("step {}: {}", i + 1, step.title));
        }
        let mut slices = Slices::new(cx.source);
        for step in path.steps.iter().take(3) {
            match &step.source {
                Some(s) => slices.add(&s.file, s.span, MAX_SUPPORT_LINES),
                None => {
                    if let Some(n) = step.focus.first().and_then(|id| cx.node(id)) {
                        slices.add_node(&n, MAX_SUPPORT_LINES);
                    }
                }
            }
        }
        SlotInput {
            slot: NarrationSlot {
                kind: SlotKind::PathIntro,
                id: path.id.as_str().to_owned(),
            },
            facts,
            sources: slices.out,
            about: [path.title.clone(), word(&path.kind)]
                .into_iter()
                .chain(path.steps.iter().map(|s| s.title.clone()))
                .collect(),
            fallback: Fallback::default(),
        }
    }

    /// A hash of what the narration rests on: each slice's file, lines and
    /// text, so equal hashes mean the same code at the same lines and a
    /// cached narration's citations still hold, and [`SlotInput::about`].
    /// BLAKE3, first 16 bytes in hex.
    ///
    /// The hasher is fed the number of `about` lines and then each line, and
    /// for each slice its file, first and last line and text. Every string has
    /// its length before it and every number a fixed width, so no two lists of
    /// lines and slices feed it the same bytes.
    ///
    /// For a node's own input ([`SlotInput::node`]) whose slices lie in one
    /// repository, a slice's file is hashed as its path inside that repository, so a node of a member
    /// has the same hash in a system as when the member is served alone,
    /// and a lesson baked there is found here (its citations gain the
    /// member's name on import, see `cairn_store::bundle::import_member`).
    /// A node's id names its member, so the member cannot change under the
    /// same key. For one repository that path is the file itself.
    ///
    /// Every other slot (a step, an area, a path's opening, a node with
    /// slices in several members) hashes each file with its member's name:
    /// their ids are minted by Cairn and need not name a member, so the same
    /// text at the same lines in another member's file is not the same code
    /// (the lesson would cite the other file). No member bundle holds them.
    ///
    /// Facts (callers, callees, tests, where the subject is defined) are not
    /// hashed: callers in another repository do not make a lesson stale.
    pub fn content_hash(&self) -> String {
        let in_repo = self.slot.kind == SlotKind::Node
            && self.sources.windows(2).all(|w| w[0].repo == w[1].repo);
        let mut h = blake3::Hasher::new();
        h.update(&(self.about.len() as u64).to_le_bytes());
        for item in &self.about {
            h.update(&(item.len() as u64).to_le_bytes());
            h.update(item.as_bytes());
        }
        for s in &self.sources {
            let file = if in_repo { s.file_in_repo() } else { &s.file };
            for part in [
                &(file.len() as u64).to_le_bytes(),
                file.as_bytes(),
                &s.span.start.to_le_bytes(),
                &s.span.end.to_le_bytes(),
                &(s.text.len() as u64).to_le_bytes(),
                s.text.as_bytes(),
            ] {
                h.update(part);
            }
            h.update(&[0]);
        }
        h.finalize().as_bytes()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_span_ends_at_last_line_present() {
        let s = SourceSlice::new("a.rs", 10, "one\ntwo\nthree").unwrap();
        assert_eq!(s.span, Span { start: 10, end: 12 });
        assert!(s.covers(10) && s.covers(12));
        assert!(!s.covers(9) && !s.covers(13));
        assert!(SourceSlice::new("a.rs", 1, "").is_none());
        let blank_end = SourceSlice::new("a.rs", 10, "a\nb\n\n").unwrap();
        assert_eq!(blank_end.span, Span { start: 10, end: 12 });
        assert_eq!(blank_end.text.split('\n').count(), 3);
        let trailing = SourceSlice::new("a.rs", 1, "a\nb\n").unwrap();
        assert_eq!(trailing.span, Span { start: 1, end: 2 });
        assert!(SourceSlice::new("a.rs", 0, "x").is_none());
    }

    #[test]
    fn take_lines_clamps_to_the_file() {
        let t = "a\r\nb\nc\n";
        assert_eq!(take_lines(t, Span { start: 2, end: 9 }).unwrap(), "b\nc");
        assert_eq!(take_lines(t, Span { start: 1, end: 1 }).unwrap(), "a");
        assert_eq!(take_lines(t, Span { start: 4, end: 9 }), None);
        assert_eq!(take_lines(t, Span { start: 0, end: 2 }), None);
    }

    #[test]
    fn cut_keeps_whole_lines_and_char_boundaries() {
        assert_eq!(cut_to_bytes("ab\ncd\nef", 5), "ab\ncd");
        assert_eq!(cut_to_bytes("ab\ncd", 100), "ab\ncd");
        assert_eq!(cut_to_bytes("ééé", 3), "é");
        assert_eq!(cut_to_bytes("x", 0), "");
    }

    #[test]
    fn repo_files_stay_inside_the_repository() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/a.rs"), "l1\nl2\nl3\n").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "s\n").unwrap();
        let files = RepoFiles::new(SourceRoots::single(&repo));
        let span = Span { start: 2, end: 3 };
        assert_eq!(files.lines("src/a.rs", span).unwrap(), "l2\nl3");
        assert_eq!(files.lines("../secret.txt", span), None);
        assert_eq!(files.lines("src/../../secret.txt", span), None);
        let abs = dir.path().join("secret.txt");
        assert_eq!(files.lines(abs.to_str().unwrap(), span), None);
        assert_eq!(files.lines("", span), None);
        assert_eq!(files.lines("src/missing.rs", span), None);
        #[cfg(any(unix, windows))]
        {
            #[cfg(unix)]
            use std::os::unix::fs::symlink as symlink_file;
            // Windows: creating a link needs Developer Mode or an
            // administrator, which CI runners have.
            #[cfg(windows)]
            use std::os::windows::fs::symlink_file;
            symlink_file(dir.path().join("secret.txt"), repo.join("link")).unwrap();
            assert_eq!(files.lines("link", Span { start: 1, end: 1 }), None);
        }
    }

    #[test]
    fn repo_files_read_each_member_under_its_own_root() {
        let dir = tempfile::tempdir().unwrap();
        // The members' directories are not called by their member names.
        let core = dir.path().join("notes-core");
        let cli = dir.path().join("notes-cli");
        std::fs::create_dir_all(core.join("src")).unwrap();
        std::fs::create_dir_all(cli.join("src")).unwrap();
        std::fs::write(core.join("src/lib.rs"), "core 1\ncore 2\n").unwrap();
        std::fs::write(cli.join("src/main.rs"), "cli 1\n").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "s\n").unwrap();
        let files = RepoFiles::new(SourceRoots::system([("core", &core), ("cli", &cli)]));
        let span = Span { start: 1, end: 2 };
        assert_eq!(
            files.lines("core/src/lib.rs", span).unwrap(),
            "core 1\ncore 2"
        );
        assert_eq!(files.lines("cli/src/main.rs", span).unwrap(), "cli 1");
        // One member's file is not readable under the other's name.
        assert_eq!(files.lines("core/src/main.rs", span), None);
        assert_eq!(files.lines("cli/src/lib.rs", span), None);
        assert_eq!(files.lines("core/../notes-cli/src/main.rs", span), None);
        assert_eq!(files.lines("core/../secret.txt", span), None);
        // A file of no member, or with no member segment.
        assert_eq!(files.lines("notes-core/src/lib.rs", span), None);
        assert_eq!(files.lines("src/lib.rs", span), None);
        assert_eq!(files.lines("lib.rs", span), None);
        assert_eq!(files.lines("core/", span), None);
        #[cfg(any(unix, windows))]
        {
            #[cfg(unix)]
            use std::os::unix::fs::symlink as symlink_file;
            // Windows: creating a link needs Developer Mode or an
            // administrator, which CI runners have.
            #[cfg(windows)]
            use std::os::windows::fs::symlink_file;
            symlink_file(cli.join("src/main.rs"), core.join("src/linked.rs")).unwrap();
            assert_eq!(files.lines("core/src/linked.rs", span), None);
        }
        // A name that breaks `is_member_name` is never a member.
        let odd = RepoFiles::new(SourceRoots::system([("Core", &core), ("..", &core)]));
        assert_eq!(odd.lines("Core/src/lib.rs", span), None);
        assert_eq!(odd.lines("../src/lib.rs", span), None);
    }

    #[test]
    fn hash_changes_with_text_lines_and_file() {
        let input = |file: &str, start: u32, text: &str| SlotInput {
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: "n".into(),
            },
            facts: vec![],
            sources: vec![SourceSlice::new(file, start, text).unwrap()],
            about: vec![],
            fallback: Fallback::default(),
        };
        let base = input("a.rs", 1, "fn a() {}").content_hash();
        // Pinned: a change to the bytes hashed makes every cached lesson stale.
        assert_eq!(base, "49c62c68c7780ec959e94a04acdab43e");
        assert_eq!(base, input("a.rs", 1, "fn a() {}").content_hash());
        assert_ne!(base, input("a.rs", 1, "fn b() {}").content_hash());
        assert_ne!(base, input("a.rs", 2, "fn a() {}").content_hash());
        assert_ne!(base, input("b.rs", 1, "fn a() {}").content_hash());
    }

    type Enriched = (Graph, HashMap<NodeId, Node>, RepoFiles);

    /// `notes-core` of `fixtures/system-notes`, served alone and as the
    /// member `core` of the system, each enriched as the server does it.
    fn notes_core_alone_and_in_the_system() -> (Enriched, Enriched) {
        use cairn_graph::load::{SystemMember, load_graph, load_system_graph};
        let fixtures = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let graphs = fixtures.join("graphs/system-notes/0.9.128");
        let repos = fixtures.join("repos/system-notes");
        let enriched = |graph: Graph, roots: SourceRoots| {
            let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
            cairn_enrich::enrich(&roots, &mut nodes);
            let nodes = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
            (graph, nodes, RepoFiles::new(roots))
        };
        let alone = enriched(
            load_graph(&graphs.join("core")).unwrap(),
            SourceRoots::single(repos.join("notes-core")),
        );
        let members = [
            SystemMember {
                name: "core".into(),
                out_dir: graphs.join("core"),
            },
            SystemMember {
                name: "cli".into(),
                out_dir: graphs.join("cli"),
            },
        ];
        let system = enriched(
            load_system_graph(&graphs.join("merged-graph.json"), &members).unwrap(),
            SourceRoots::system([
                ("core", repos.join("notes-core")),
                ("cli", repos.join("notes-cli")),
            ]),
        );
        (alone, system)
    }

    #[test]
    fn a_node_of_a_member_hashes_the_same_alone_and_in_its_system() {
        let ((g1, n1, f1), (g2, n2, f2)) = notes_core_alone_and_in_the_system();
        let alone = Context {
            graph: &g1,
            nodes: &n1,
            areas: &[],
            source: &f1,
        };
        let system = Context {
            graph: &g2,
            nodes: &n2,
            areas: &[],
            source: &f2,
        };
        let mut with_source = 0;
        for node in g2.nodes().filter(|n| g2.repo_of(&n.id) == Some("core")) {
            let local = g2.node_extra(&node.id).unwrap()["local_id"]
                .as_str()
                .unwrap();
            let a = SlotInput::node(&alone, &NodeId::new(local)).unwrap();
            let s = SlotInput::node(&system, &node.id).unwrap();
            assert_eq!(a.content_hash(), s.content_hash(), "{local}");
            // What differs is outside the hash: the files the narration
            // cites and the facts carry the member's name.
            assert_eq!(a.about, s.about, "{local}");
            assert_eq!(a.sources.len(), s.sources.len(), "{local}");
            for (x, y) in a.sources.iter().zip(&s.sources) {
                assert_eq!(y.file, format!("core/{}", x.file));
                assert_eq!(y.file_in_repo(), x.file);
                assert_eq!((x.span, &x.text), (y.span, &y.text));
            }
            with_source += usize::from(!s.sources.is_empty());
        }
        assert!(with_source >= 10, "{with_source}");
        // Pinned over real source, as above.
        let id = NodeId::new("src_validate_check_title");
        let a = SlotInput::node(&alone, &id).unwrap();
        assert!(
            a.facts
                .contains(&"defined in: src/validate.rs, lines 2-11".to_owned()),
            "{:?}",
            a.facts
        );
        assert_eq!(a.content_hash(), "1151ca41affbb9986c8b25bb24ae5775");
        let s = SlotInput::node(&system, &NodeId::new("core::src_validate_check_title")).unwrap();
        assert_ne!(a.facts, s.facts);
    }

    #[test]
    fn only_a_node_of_one_member_drops_the_member_name_from_the_hash() {
        // Two members with the same file, line for line, and the repository
        // `core` alone.
        let dir = tempfile::tempdir().unwrap();
        for m in ["core", "cli"] {
            std::fs::create_dir_all(dir.path().join(m).join("src")).unwrap();
            std::fs::write(dir.path().join(m).join("src/x.rs"), "fn x() {}\n").unwrap();
        }
        let alone = RepoFiles::new(SourceRoots::single(dir.path().join("core")));
        let system = RepoFiles::new(SourceRoots::system([
            ("core", dir.path().join("core")),
            ("cli", dir.path().join("cli")),
        ]));
        let span = Span { start: 1, end: 1 };
        let input = |kind: SlotKind, src: &dyn SourceText, files: &[&str]| {
            let mut slices = Slices::new(src);
            for f in files {
                slices.add(f, span, MAX_SLICE_LINES);
            }
            assert_eq!(slices.out.len(), files.len());
            SlotInput {
                slot: NarrationSlot {
                    kind,
                    id: "s".into(),
                },
                facts: vec![],
                sources: slices.out,
                about: vec![],
                fallback: Fallback::default(),
            }
        };
        let hash =
            |kind, src: &dyn SourceText, files: &[&str]| input(kind, src, files).content_hash();
        let node = SlotKind::Node;
        assert_eq!(
            hash(node, &alone, &["src/x.rs"]),
            hash(node, &system, &["core/src/x.rs"])
        );
        assert_eq!(
            input(node, &system, &["core/src/x.rs"]).sources[0].file_in_repo(),
            "src/x.rs"
        );
        // A step's id does not name a member: the same code in another
        // member's file is another hash, or its lesson would cite `core`.
        for kind in [SlotKind::Step, SlotKind::Area, SlotKind::PathIntro] {
            assert_ne!(
                hash(kind, &system, &["core/src/x.rs"]),
                hash(kind, &system, &["cli/src/x.rs"])
            );
        }
        // A step under a node slot whose node is gone is narrated as itself:
        // its source keeps the member's name.
        let graph = cairn_graph::load::parse_graph(
            br#"{"graph":{"schema_version":1},"nodes":[],"links":[]}"#,
        )
        .unwrap();
        let step = |file: &str| Step {
            id: cairn_core::StepId::new("s1"),
            title: "Read x".into(),
            focus: vec![],
            source: Some(cairn_core::SourceSpan {
                file: file.into(),
                span,
            }),
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: "core::gone".into(),
            },
            checkpoint: None,
            minutes: 1,
            note: None,
        };
        let empty: HashMap<NodeId, Node> = HashMap::new();
        let cx = Context {
            graph: &graph,
            nodes: &empty,
            areas: &[],
            source: &system,
        };
        let (a, b) = (
            SlotInput::step(&cx, &step("core/src/x.rs")),
            SlotInput::step(&cx, &step("cli/src/x.rs")),
        );
        assert_eq!((a.slot.kind, a.sources.len()), (SlotKind::Node, 1));
        assert_ne!(a.content_hash(), b.content_hash());
        // Slices of several members keep their names, even for a node.
        let both = hash(node, &system, &["core/src/x.rs", "cli/src/x.rs"]);
        assert_ne!(
            both,
            hash(node, &system, &["cli/src/x.rs", "core/src/x.rs"])
        );
        // A file the slice was not built from is hashed as it is.
        let mut moved = input(node, &system, &["core/src/x.rs"]);
        moved.sources[0].file = "x.rs".into();
        assert_eq!(moved.sources[0].file_in_repo(), "x.rs");
    }

    #[test]
    fn what_the_slot_is_about_counts_in_the_hash_and_other_facts_do_not() {
        let mk = |fact: &str, about: &str| SlotInput {
            slot: NarrationSlot {
                kind: SlotKind::PathIntro,
                id: "x".into(),
            },
            facts: vec![fact.to_owned()],
            sources: vec![SourceSlice::new("a.rs", 1, "fn a() {}").unwrap()],
            about: vec![about.to_owned()],
            fallback: Fallback::default(),
        };
        let base = mk("called by: a (a.rs:1)", "step one");
        assert_eq!(
            base.content_hash(),
            mk("called by: a (a.rs:9)", "step one").content_hash()
        );
        assert_ne!(
            base.content_hash(),
            mk("called by: a (a.rs:1)", "step two").content_hash()
        );
    }
}
