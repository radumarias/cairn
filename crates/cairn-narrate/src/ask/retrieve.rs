//! Retrieval: the part of the graph that bears on a question, and the source
//! that is shown to the model. Needs no agent (R4).
//!
//! 1. Seeds: what the reader has open, then what the question names: its
//!    identifier-like terms go through [`cairn_graph::query::search`], and a
//!    node scores the matches it collects. What was talked about before comes
//!    after them, so that a follow-up ("and why?") still has its code. Where
//!    none of these has code, the most connected code of the graph stands in.
//!    [`Basis`] says which it was.
//! 2. Walk: a bounded breadth-first walk from the seeds over every edge,
//!    in both directions, scoring each node reached by its parent's score,
//!    the hop and the relation.
//! 3. Ranking: the best [`Budget::max_nodes`] nodes form the subgraph, with
//!    every edge of the graph between two of them.
//! 4. Packing: in rank order, a slice of each node's source, until the token
//!    budget is spent. An answer may cite only lines inside these slices,
//!    and every slice belongs to a node of the subgraph.

use std::collections::{HashMap, HashSet, VecDeque};

use cairn_core::api::{Direction, Subgraph};
use cairn_core::{
    Citation, Confidence, Edge, Node, NodeCategory, NodeId, NodeKind, Relation, Span,
};
use cairn_graph::query::{neighbours, search};
use serde::Deserialize;

use crate::domain::degree;
use crate::narration::cite::clean_cut as cut;
use crate::narration::{Context, SourceSlice};

/// Longest question kept, in characters. The rest is cut.
pub const MAX_QUESTION_CHARS: usize = 1000;

/// Most turns of a conversation kept, the last ones.
pub const MAX_TURNS: usize = 6;

/// Longest earlier reply kept, in characters.
pub const MAX_REPLY_CHARS: usize = 1500;

/// Longest name of what the reader has open, in characters.
const MAX_READING_CHARS: usize = 200;

/// Most nodes the reader has open, or an earlier reply cited, that are used.
const MAX_ABOUT: usize = 4;

/// Rough size of one token, in bytes, for the source budget.
pub const BYTES_PER_TOKEN: usize = 4;

/// Bytes each source line costs in the prompt besides its text: its number
/// and the ` | ` after it.
const LINE_OVERHEAD: usize = 9;

/// Bytes each slice costs in the prompt besides its lines and its file name:
/// the lines that open and close its block, with room for the line numbers.
const SLICE_OVERHEAD: usize = 48;

/// A slice is not started with less than this many bytes of budget left.
const MIN_SLICE_BYTES: usize = 160;

/// How far a retrieval may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    /// Most seed nodes taken from the question.
    pub max_seeds: usize,
    /// Most hops walked from a seed.
    pub max_depth: u32,
    /// Most neighbours followed from one node.
    pub max_fanout: usize,
    /// Most nodes in the subgraph.
    pub max_nodes: usize,
    /// Most edges in the subgraph.
    pub max_edges: usize,
    /// Most source slices.
    pub max_slices: usize,
    /// Most lines of a seed's slice.
    pub seed_lines: u32,
    /// Most lines of any other node's slice.
    pub other_lines: u32,
    /// Most tokens of source, line numbers and block lines included,
    /// estimated at [`BYTES_PER_TOKEN`] bytes each.
    pub max_source_tokens: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            max_seeds: 6,
            max_depth: 2,
            max_fanout: 12,
            max_nodes: 24,
            max_edges: 80,
            max_slices: 20,
            seed_lines: 80,
            other_lines: 40,
            max_source_tokens: 6000,
        }
    }
}

/// One slice of source and the subgraph node it was cut for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrievedSlice {
    /// The node of the subgraph whose source this is.
    pub node: NodeId,
    /// The lines shown to the model.
    pub slice: SourceSlice,
}

/// The `Question` body of `askQuestion` in `api/openapi.yaml`: one message
/// of the reader, what they have open, and what was said before.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    /// The question, as the reader typed it.
    pub question: String,
    /// The code the reader has open. An id the graph does not have is ignored.
    #[serde(default)]
    pub about: Vec<NodeId>,
    /// What the reader has open, in words, such as the title of a lesson.
    #[serde(default)]
    pub reading: Option<String>,
    /// The conversation so far, oldest turn first.
    #[serde(default)]
    pub history: Vec<Turn>,
}

impl Question {
    /// A question on its own: nothing open and nothing said before.
    pub fn new(question: impl Into<String>) -> Self {
        Question {
            question: question.into(),
            ..Question::default()
        }
    }
}

/// One earlier question and the reply it got.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    /// What the reader asked.
    pub question: String,
    /// The text of the reply.
    pub reply: String,
    /// The nodes the reply cited.
    pub about: Vec<NodeId>,
}

/// Where a retrieval starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Basis {
    /// At what the reader has open.
    Open,
    /// At this node, which the question names. Beside something open it does
    /// so by its exact name.
    Named(NodeId),
    /// At what was talked about before.
    Conversation,
    /// At the most connected code: nothing else gave a place to start.
    Overview,
    /// The same, although the graph knows what the question names or what is
    /// open: it has no source in the repository.
    Outside,
}

/// What was retrieved for one question.
#[derive(Debug, Clone, PartialEq)]
pub struct Retrieval {
    /// The question on one line, cleaned and cut to [`MAX_QUESTION_CHARS`].
    pub question: String,
    /// The nodes the reader has open that the graph knows. All are in the
    /// subgraph.
    pub about: Vec<NodeId>,
    /// What the reader has open, in words, on one line.
    pub reading: Option<String>,
    /// The last [`MAX_TURNS`] turns of the conversation, each text on one line.
    pub history: Vec<Turn>,
    /// Where the best seeds come from.
    pub basis: Basis,
    /// What the repository is, one fact per line: the top of its README and
    /// its largest areas. Text of the repository: data, never instructions.
    pub background: Vec<String>,
    /// The nodes the walk started from, best first. All are in the subgraph.
    pub seeds: Vec<NodeId>,
    /// The nodes, best first (enriched where possible), and every edge of the
    /// graph between two of them.
    pub subgraph: Subgraph,
    /// The source shown to the model, best node first. Each slice belongs to
    /// a node of [`Retrieval::subgraph`].
    pub slices: Vec<RetrievedSlice>,
}

impl Retrieval {
    /// The slices, as the citation validator takes them.
    pub fn sources(&self) -> Vec<SourceSlice> {
        self.slices.iter().map(|s| s.slice.clone()).collect()
    }

    /// The node of the subgraph with this id.
    pub fn node(&self, id: &NodeId) -> Option<&Node> {
        self.subgraph.nodes.iter().find(|n| n.id == *id)
    }

    /// Whether nothing was found for the question.
    pub fn is_empty(&self) -> bool {
        self.subgraph.nodes.is_empty()
    }

    /// The subgraph node a citation points at: the narrowest node in the
    /// cited file whose span holds the line, or else the node of the slice
    /// that holds it. `None` for a citation outside every slice.
    pub fn node_at(&self, c: &Citation) -> Option<&Node> {
        let owner = self
            .slices
            .iter()
            .find(|s| s.slice.file == c.file && s.slice.covers(c.line))?;
        let narrowest = self
            .subgraph
            .nodes
            .iter()
            .filter(|n| n.kind != NodeKind::File && n.file.as_deref() == Some(c.file.as_str()))
            .filter_map(|n| n.span.map(|s| (n, s)))
            .filter(|(_, s)| s.start <= c.line && c.line <= s.end)
            .min_by_key(|(n, s)| (s.end - s.start, n.id.as_str()))
            .map(|(n, _)| n);
        narrowest.or_else(|| self.node(&owner.node))
    }

    /// Estimated tokens of the source shown, as the budget counts them.
    pub fn source_tokens(&self) -> usize {
        self.slices
            .iter()
            .map(|s| slice_cost(&s.slice.file, &s.slice.text))
            .sum::<usize>()
            .div_ceil(BYTES_PER_TOKEN)
    }
}

/// The first [`MAX_ABOUT`] of `ids` that the graph has, each once.
fn known(cx: &Context, ids: &[NodeId]) -> Vec<NodeId> {
    let mut out: Vec<NodeId> = Vec::new();
    for id in ids {
        if out.len() < MAX_ABOUT && !out.contains(id) && cx.graph.node(id).is_some() {
            out.push(id.clone());
        }
    }
    out
}

/// Retrieves the part of the graph that bears on `asked`, within `budget`.
/// `readme` is the text of the repository's README, if it has one. Never calls
/// an agent. Only a graph in which nothing has text gives an empty retrieval.
pub fn retrieve(
    cx: &Context,
    asked: &Question,
    readme: Option<&str>,
    budget: &Budget,
) -> Retrieval {
    let question = cut(&asked.question, MAX_QUESTION_CHARS);
    let skipped = asked.history.len().saturating_sub(MAX_TURNS);
    let history: Vec<Turn> = asked.history[skipped..]
        .iter()
        .map(|t| Turn {
            question: cut(&t.question, MAX_QUESTION_CHARS),
            reply: cut(&t.reply, MAX_REPLY_CHARS),
            about: known(cx, &t.about),
        })
        .collect();
    let about = known(cx, &asked.about);
    let named = seeds(cx, &question, budget.max_seeds);
    // What was talked about stays in sight, whatever a follow-up names.
    let talked = earlier(cx, &history);
    // Where to start: at the first of these that has code to show.
    let has_code = |id: &NodeId| cx.graph.node(id).is_some_and(|n| !outside(n));
    let open = about.iter().any(has_code);
    let words = terms(&question);
    let by_name = |id: &NodeId| {
        enriched(cx, id).is_some_and(|n| words.iter().any(|t| match_quality(&t.text, &n) >= 1.0))
    };
    let first = named
        .iter()
        .map(|(id, _)| id)
        .find(|id| has_code(id) && (!open || by_name(id)));
    let (basis, overview) = if let Some(id) = first {
        (Basis::Named(id.clone()), Vec::new())
    } else if open {
        (Basis::Open, Vec::new())
    } else if talked.iter().any(|(id, _)| has_code(id)) {
        (Basis::Conversation, Vec::new())
    } else {
        let known = !named.is_empty() || !about.is_empty();
        let basis = if known {
            Basis::Outside
        } else {
            Basis::Overview
        };
        (basis, most_connected(cx, budget.max_seeds))
    };
    // Best first, each group before the next one.
    let all = |ids: &[NodeId], score| ids.iter().map(|id| (id.clone(), score)).collect();
    let mut seeds: Vec<(NodeId, f64)> = all(&about, 1.5);
    for (id, score) in [named, talked, all(&overview, WEAKEST)].concat() {
        if !seeds.iter().any(|(s, _)| *s == id) {
            seeds.push((id, score));
        }
    }
    let nodes: Vec<Node> = walk(cx, &seeds, budget)
        .iter()
        .filter_map(|id| enriched(cx, id))
        .collect();
    let ranked: Vec<NodeId> = nodes.iter().map(|n| n.id.clone()).collect();
    let edges = edges_between(cx, &ranked, budget.max_edges);
    let slices = pack(cx, &nodes, &seeds, budget);
    let kept = |id: &NodeId| ranked.contains(id);
    Retrieval {
        question,
        about: about.into_iter().filter(kept).collect(),
        reading: asked
            .reading
            .as_deref()
            .map(|r| cut(r, MAX_READING_CHARS))
            .filter(|r| !r.is_empty()),
        history,
        basis,
        background: background(cx, readme),
        seeds: seeds.into_iter().map(|(id, _)| id).filter(kept).collect(),
        subgraph: Subgraph { nodes, edges },
        slices,
    }
}

/// What was talked about last, with scores: what the last reply that cites
/// something cited, then what the last question after it that names something
/// names.
fn earlier(cx: &Context, history: &[Turn]) -> Vec<(NodeId, f64)> {
    let cites = |t: &&Turn| !t.about.is_empty();
    let cited = history.iter().rev().find(cites).map(|t| &t.about);
    let named = history
        .iter()
        .rev()
        .take_while(|t| !cites(t))
        .map(|t| seeds(cx, &t.question, MAX_ABOUT))
        .find(|s| !s.is_empty());
    let cited = cited.into_iter().flatten().map(|id| (id.clone(), WEAKEST));
    // Its scores are at most 1, so all of it comes after what was cited.
    let named = named.into_iter().flatten();
    cited
        .chain(named.map(|(id, s)| (id, s * WEAKEST / 2.0)))
        .collect()
}

/// The symbols with the most links, one from each file, so that a question
/// about the whole repository sees more than one corner of it. Where there is
/// no code, whatever has text.
fn most_connected(cx: &Context, max: usize) -> Vec<NodeId> {
    let links = degree(cx.graph);
    let mut nodes: Vec<(&Node, usize)> = cx
        .graph
        .nodes()
        .filter(|n| !outside(n))
        .map(|n| (n, links.get(&n.id).copied().unwrap_or(0)))
        .collect();
    nodes.sort_by(|(a, la), (b, lb)| lb.cmp(la).then_with(|| a.id.as_str().cmp(b.id.as_str())));
    // Only an enriched node says what it is.
    let is_code = |n: &Node| {
        enriched(cx, &n.id).is_some_and(|n| {
            n.category == NodeCategory::Code && !matches!(n.kind, NodeKind::File | NodeKind::Test)
        })
    };
    let pick = |keep: &dyn Fn(&Node) -> bool| -> Vec<NodeId> {
        let mut files = HashSet::new();
        nodes
            .iter()
            .filter(|(n, _)| keep(n) && files.insert(n.file.as_deref()))
            .take(max)
            .map(|(n, _)| n.id.clone())
            .collect()
    };
    let code = pick(&is_code);
    if code.is_empty() {
        pick(&|_| true)
    } else {
        code
    }
}

/// Most lines of the README in the background.
const README_LINES: usize = 40;

/// Most areas named in the background.
const MAX_AREAS: usize = 12;

/// What the repository is: see [`Retrieval::background`].
fn background(cx: &Context, readme: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = readme
        .unwrap_or_default()
        .lines()
        .take(README_LINES)
        .map(|l| cut(l, MAX_READING_CHARS))
        .filter(|l| !l.is_empty())
        .map(|l| format!("readme: {l}"))
        .collect();
    let mut areas: Vec<_> = cx.areas.iter().collect();
    areas.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    out.extend(areas.into_iter().take(MAX_AREAS).map(|a| {
        let about = a.summary.as_ref().map(|s| cut(&s.text, MAX_READING_CHARS));
        let about = about.map(|s| format!(": {s}")).unwrap_or_default();
        format!("area: {} ({} symbols){about}", a.name, a.size)
    }));
    out
}

fn enriched(cx: &Context, id: &NodeId) -> Option<Node> {
    cx.nodes.node(id).or_else(|| cx.graph.node(id).cloned())
}

/// Question words that name no code. Compared in lower case.
const STOPWORDS: &[&str] = &[
    "am",
    "an",
    "as",
    "at",
    "be",
    "by",
    "do",
    "go",
    "he",
    "if",
    "in",
    "is",
    "it",
    "me",
    "my",
    "no",
    "of",
    "on",
    "or",
    "so",
    "to",
    "up",
    "us",
    "we",
    "about",
    "after",
    "all",
    "also",
    "and",
    "any",
    "are",
    "back",
    "been",
    "before",
    "being",
    "between",
    "both",
    "but",
    "can",
    "code",
    "codebase",
    "could",
    "did",
    "does",
    "doing",
    "done",
    "each",
    "explain",
    "for",
    "from",
    "get",
    "gets",
    "happen",
    "happens",
    "has",
    "have",
    "how",
    "into",
    "its",
    "just",
    "know",
    "like",
    "make",
    "makes",
    "many",
    "more",
    "most",
    "much",
    "must",
    "not",
    "one",
    "only",
    "other",
    "our",
    "out",
    "over",
    "please",
    "really",
    "repo",
    "repository",
    "same",
    "should",
    "show",
    "some",
    "such",
    "tell",
    "than",
    "that",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "thing",
    "things",
    "this",
    "those",
    "through",
    "under",
    "use",
    "used",
    "uses",
    "using",
    "very",
    "want",
    "was",
    "way",
    "were",
    "what",
    "when",
    "where",
    "whether",
    "which",
    "while",
    "who",
    "why",
    "will",
    "with",
    "work",
    "works",
    "would",
    "you",
    "your",
];

/// Most distinct words of a question that are searched for.
const MAX_WORDS: usize = 16;

/// One thing to look up in the search index.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Term {
    /// The term, in lower case.
    pub text: String,
    /// How much a match counts.
    pub weight: f64,
    /// Whether only a node whose name is exactly the term matches: a short
    /// word such as `db` would otherwise be inside half the names.
    pub exact: bool,
}

/// Which kind of character `c` is for cutting a question into words: an
/// identifier character in Latin script (with accents), another letter or
/// digit, or a separator. A change of kind ends a word, so `create_noteは`
/// gives `create_note` even in a script written without spaces, while
/// `naïve_parse` stays whole.
fn char_class(c: char) -> u8 {
    if c == '_' || (c.is_alphanumeric() && c <= '\u{024F}') {
        1
    } else if c.is_alphanumeric() {
        2
    } else {
        0
    }
}

/// The words of `question`, in lower case, in order.
fn words(question: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut class = 0;
    for c in question.chars() {
        let k = char_class(c);
        if k != class && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        class = k;
        if k != 0 {
            word.push(c);
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out.into_iter()
        .map(|w| w.trim_matches('_').to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// `w` without a trailing `:<line>` or `:<line>:<column>`.
fn without_line_number(w: &str) -> &str {
    let mut w = w;
    for _ in 0..2 {
        match w.rsplit_once(':') {
            Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => w = head,
            _ => break,
        }
    }
    w
}

/// The search terms in `question`: identifier-like words
/// (`NoteService::create` gives `NoteService` and `create`) not in
/// [`STOPWORDS`], at most [`MAX_WORDS`] of them; a shorter form of an
/// English inflection (`notes`, `saved`); and two neighbouring words joined
/// with `_` (`create note`). Two-letter words match exact names only. A
/// word written like a file name or path (`store.rs`, `src/app.rs`) is also
/// looked up whole.
pub(crate) fn terms(question: &str) -> Vec<Term> {
    let words = words(question);
    let paths = question
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !(c.is_alphanumeric() || c == '_')))
        .map(without_line_number)
        .filter(|w| w.contains(['.', '/']) && !w.contains(['(', ':']))
        .map(str::to_lowercase)
        .take(MAX_WORDS)
        .collect::<Vec<_>>();
    let len = |w: &str| w.chars().count();
    let keep = |w: &str| len(w) >= 2 && !STOPWORDS.contains(&w);
    let mut out: Vec<Term> = Vec::new();
    let mut add = |text: String, weight: f64| {
        if let Some(e) = out.iter_mut().find(|t| t.text == text) {
            e.weight = e.weight.max(weight);
        } else {
            let exact = len(&text) < 3;
            out.push(Term {
                text,
                weight,
                exact,
            });
        }
    };
    let mut kept: Vec<&String> = Vec::new();
    for w in &words {
        if keep(w) && !kept.contains(&w) && kept.len() < MAX_WORDS {
            kept.push(w);
        }
    }
    for w in &kept {
        add((*w).clone(), 1.0);
        if let Some(stem) = stem(w).filter(|s| len(s) >= 3 && keep(s)) {
            add(stem, 0.7);
        }
    }
    let pairs = words
        .windows(2)
        .filter(|p| kept.contains(&&p[0]) && kept.contains(&&p[1]))
        .take(MAX_WORDS);
    for pair in pairs {
        add(format!("{}_{}", pair[0], pair[1]), 1.2);
    }
    for p in paths {
        add(p, 1.5);
    }
    out
}

/// `w` without a common English ending, if it has one.
fn stem(w: &str) -> Option<String> {
    let n = w.chars().count();
    for (suffix, min) in [("ing", 6), ("ies", 5), ("ed", 5), ("s", 4)] {
        if n >= min && w.ends_with(suffix) && !w.ends_with("ss") {
            let base = &w[..w.len() - suffix.len()];
            return Some(if suffix == "ies" {
                format!("{base}y")
            } else {
                base.to_owned()
            });
        }
    }
    None
}

/// `.route()` as people write it: `route`.
fn bare_label(node: &Node) -> &str {
    node.label.trim_start_matches('.').trim_end_matches("()")
}

/// How well `term` names `node`: 0 when only its letters appear in order,
/// which [`search`] accepts but is noise for free text.
fn match_quality(term: &str, node: &Node) -> f64 {
    let label = bare_label(node).to_lowercase();
    if label == term {
        return 1.0;
    }
    if label.starts_with(term) {
        return 0.8;
    }
    if within_words(&node.label, term) {
        return 0.6;
    }
    let Some(file) = node.file.as_deref().map(str::to_lowercase) else {
        return 0.0;
    };
    if file == term || file.ends_with(&format!("/{term}")) {
        return if node.kind == NodeKind::File {
            1.0
        } else {
            0.5
        };
    }
    match file.rsplit('/').next() {
        Some(base) if base.contains(term) => 0.5,
        _ if file.contains(term) => 0.35,
        _ => 0.0,
    }
}

/// Whether `label` holds `term` (in lower case) as people read it: from the
/// start of a word of the name, or inside one word. `mean` is in
/// `LEVEL_MEANINGS`, but in `nameAndExtra` only the letters are.
fn within_words(label: &str, term: &str) -> bool {
    let lower = label.to_lowercase();
    // The positions in `label` are those in `lower` for ASCII only.
    if !label.is_ascii() {
        return lower.contains(term);
    }
    let c = label.as_bytes();
    let starts = |i: usize| {
        i == 0
            || !c[i - 1].is_ascii_alphanumeric()
            || (c[i].is_ascii_uppercase()
                // The `H` of `XMLHttp` starts a word too.
                && (!c[i - 1].is_ascii_uppercase()
                    || c.get(i + 1).is_some_and(u8::is_ascii_lowercase)))
    };
    lower
        .match_indices(term)
        .any(|(at, m)| starts(at) || term.contains('_') || !(at + 1..at + m.len()).any(starts))
}

/// Whether a node can be neither cited nor walked from: it has no source in
/// the repository.
fn outside(node: &Node) -> bool {
    node.kind == NodeKind::External || node.file.is_none()
}

/// Matches of one term that count as seeds.
const HITS_PER_TERM: usize = 16;

/// Matches of one term read from the search index to judge how rare it is.
const HITS_COUNTED: usize = 256;

/// The least a seed scores beside the best one.
const WEAKEST: f64 = 0.25;

/// The seeds of `question`, best first, with their scores: 1 for the best.
fn seeds(cx: &Context, question: &str, max: usize) -> Vec<(NodeId, f64)> {
    let mut score: HashMap<NodeId, f64> = HashMap::new();
    for term in terms(question) {
        let hits: Vec<(Node, f64)> = search(cx.graph, &term.text, None, HITS_COUNTED)
            .nodes
            .into_iter()
            .map(|n| {
                let q = match_quality(&term.text, &n);
                (n, q)
            })
            .filter(|(_, q)| if term.exact { *q >= 1.0 } else { *q > 0.0 })
            .collect();
        if hits.is_empty() {
            continue;
        }
        // A term that names many nodes says less about each of them.
        let rarity = 1.0 / (hits.len() as f64).sqrt();
        for (n, q) in hits.into_iter().take(HITS_PER_TERM) {
            *score.entry(n.id.clone()).or_default() += term.weight * q * rarity * reach(&n);
        }
    }
    let mut ranked: Vec<(NodeId, f64)> = score.into_iter().collect();
    sort_ranked(&mut ranked);
    let best = ranked.first().map_or(0.0, |(_, s)| *s);
    ranked.retain(|(_, s)| *s > best * WEAKEST || *s >= best);
    ranked.truncate(max);
    ranked.iter_mut().for_each(|(_, s)| *s /= best);
    ranked
}

/// How much a node is worth keeping: one with no source in the repository
/// can be neither shown nor cited.
fn reach(node: &Node) -> f64 {
    if outside(node) { 0.3 } else { 1.0 }
}

/// Best score first, then id, so equal inputs give equal order.
fn sort_ranked(v: &mut [(NodeId, f64)]) {
    v.sort_by(|(a, sa), (b, sb)| sb.total_cmp(sa).then_with(|| a.as_str().cmp(b.as_str())));
}

/// Score lost on each hop.
const DECAY: f64 = 0.5;

/// How much an edge says about what is next to a node: a call most,
/// containment and type relations next, a mention or an import least.
fn edge_weight(e: &Edge) -> f64 {
    let relation = match e.relation.as_str() {
        Relation::CALLS => 1.0,
        Relation::IMPLEMENTS | Relation::INHERITS => 0.8,
        _ if e.relation.is_containment() => 0.7,
        Relation::REFERENCES => 0.6,
        Relation::IMPORTS_FROM => 0.4,
        _ => 0.5,
    };
    let confidence = match e.confidence {
        Confidence::Extracted => 1.0,
        Confidence::Inferred => e.score.unwrap_or(0.8).clamp(0.0, 1.0),
        Confidence::Ambiguous => 0.4,
    };
    relation * confidence
}

#[derive(Debug, Clone, Copy)]
struct Reached {
    score: f64,
    depth: u32,
}

/// The nodes reached from `seeds`, best first, at most
/// [`Budget::max_nodes`].
fn walk(cx: &Context, seeds: &[(NodeId, f64)], budget: &Budget) -> Vec<NodeId> {
    let mut reached: HashMap<NodeId, Reached> = HashMap::new();
    let mut queue = VecDeque::new();
    for (id, score) in seeds {
        reached.insert(
            id.clone(),
            Reached {
                score: *score,
                depth: 0,
            },
        );
        queue.push_back(id.clone());
    }
    while let Some(id) = queue.pop_front() {
        let here = reached[&id];
        if here.depth >= budget.max_depth {
            continue;
        }
        // An external name or a file-less stub is kept but not walked from:
        // one `String::new` would pull in everything that calls it.
        if cx.graph.node(&id).is_none_or(outside) {
            continue;
        }
        let Some(sub) = neighbours(cx.graph, &id, Direction::Both, None) else {
            continue;
        };
        let mut next: HashMap<NodeId, f64> = HashMap::new();
        for e in &sub.edges {
            let other = if e.source == id { &e.target } else { &e.source };
            if *other == id {
                continue;
            }
            let discount = cx.graph.node(other).map_or(1.0, reach);
            let s = here.score * DECAY * edge_weight(e) * discount;
            let best = next.entry(other.clone()).or_default();
            *best = best.max(s);
        }
        let mut next: Vec<(NodeId, f64)> = next.into_iter().collect();
        sort_ranked(&mut next);
        next.truncate(budget.max_fanout);
        for (other, score) in next {
            match reached.get_mut(&other) {
                Some(r) => r.score = r.score.max(score),
                None => {
                    reached.insert(
                        other.clone(),
                        Reached {
                            score,
                            depth: here.depth + 1,
                        },
                    );
                    queue.push_back(other);
                }
            }
        }
    }
    // Seeds first: a node the question named is never cut for a neighbour.
    let mut ranked: Vec<(NodeId, Reached)> = reached.into_iter().collect();
    ranked.sort_by(|(a, ra), (b, rb)| {
        (ra.depth > 0)
            .cmp(&(rb.depth > 0))
            .then_with(|| rb.score.total_cmp(&ra.score))
            .then_with(|| ra.depth.cmp(&rb.depth))
            .then_with(|| a.as_str().cmp(b.as_str()))
    });
    ranked
        .into_iter()
        .take(budget.max_nodes)
        .map(|(id, _)| id)
        .collect()
}

/// Every edge of the graph whose two ends are in `ranked`, by source rank
/// then file order, at most `max`.
fn edges_between(cx: &Context, ranked: &[NodeId], max: usize) -> Vec<Edge> {
    let set: HashSet<&NodeId> = ranked.iter().collect();
    let mut out = Vec::new();
    for id in ranked {
        let Some(sub) = neighbours(cx.graph, id, Direction::Out, None) else {
            continue;
        };
        for e in sub.edges {
            if out.len() >= max {
                return out;
            }
            if e.source == *id && set.contains(&e.target) {
                out.push(e);
            }
        }
    }
    out
}

/// Bytes a slice of `text` from `file` costs in the prompt.
fn slice_cost(file: &str, text: &str) -> usize {
    SLICE_OVERHEAD
        + file.len()
        + text
            .split('\n')
            .map(|l| l.len() + LINE_OVERHEAD)
            .sum::<usize>()
}

/// The first lines of `text` from `file` whose cost fits in `max` bytes;
/// `None` when not even one does.
fn fit(file: &str, text: &str, max: usize) -> Option<String> {
    let mut used = SLICE_OVERHEAD + file.len();
    let mut lines = Vec::new();
    for line in text.split('\n') {
        used += line.len() + LINE_OVERHEAD;
        if used > max {
            break;
        }
        lines.push(line);
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The lines of `node` to show, at most `max_lines`, or `None` for a node
/// with no source in the repository.
fn span_to_show(node: &Node, max_lines: u32) -> Option<Span> {
    if outside(node) {
        return None;
    }
    // A symbol with no line would be shown as the top of its file, and a
    // citation there would point at it wrongly.
    let start = match (node.kind, node.span) {
        (NodeKind::File, _) => 1,
        (_, None) => return None,
        (_, Some(s)) => s.start.max(1),
    };
    // A node enrichment did not reach has only its first line; it is shown
    // from there. An enriched node that is one line long (a variant, a
    // constant) is shown as that line.
    let end = match node.span {
        Some(s)
            if node.kind != NodeKind::File && (s.end > s.start || node.content_hash.is_some()) =>
        {
            s.end.max(s.start)
        }
        _ => u32::MAX,
    };
    Some(Span {
        start,
        end: end.min(start.saturating_add(max_lines.max(1) - 1)),
    })
}

/// `span`, the top of `file`, ended before the first symbol of `nodes` in
/// that file, so the file's slice holds its header (imports, module doc)
/// and leaves the symbols to their own slices. `None` when a symbol starts
/// on the first line.
fn header(nodes: &[Node], file: &str, span: Span) -> Option<Span> {
    let first = nodes
        .iter()
        .filter(|n| n.kind != NodeKind::File && n.file.as_deref() == Some(file))
        .filter_map(|n| n.span.map(|s| s.start))
        .filter(|&s| s >= span.start)
        .min();
    match first {
        Some(1) => None,
        Some(s) if s <= span.end => Some(Span {
            start: span.start,
            end: s - 1,
        }),
        _ => Some(span),
    }
}

/// The first part of `span` of `file` that no slice has taken yet, or `None`
/// when they hold all of it. A file's top lines stop where a symbol's slice
/// begins, and a method goes on where the slice of its class ends.
fn free_part(taken: &[RetrievedSlice], file: &str, mut span: Span) -> Option<Span> {
    let mut of_file: Vec<Span> = taken
        .iter()
        .filter(|s| s.slice.file == file)
        .map(|s| s.slice.span)
        .collect();
    of_file.sort_by_key(|s| s.start);
    for s in of_file {
        if s.start <= span.start {
            span.start = span.start.max(s.end.saturating_add(1));
        } else if s.start <= span.end {
            span.end = s.start - 1;
            break;
        }
    }
    (span.start <= span.end).then_some(span)
}

/// Source slices for `nodes`, seeds first, within the budget. A file's own
/// slice (its top lines) is taken only for a file the question named.
pub(super) fn pack(
    cx: &Context,
    nodes: &[Node],
    seeds: &[(NodeId, f64)],
    budget: &Budget,
) -> Vec<RetrievedSlice> {
    let is_seed = |id: &NodeId| seeds.iter().any(|(s, _)| s == id);
    let mut left = budget.max_source_tokens.saturating_mul(BYTES_PER_TOKEN);
    // Every seed has a fair share of the bytes: what it needs of its share is
    // kept for it while the ones before it are shown, and no more than that.
    let mut kept: HashMap<&NodeId, usize> = nodes
        .iter()
        .filter(|n| is_seed(&n.id))
        .filter_map(|n| {
            let span = span_to_show(n, budget.seed_lines)?;
            let file = n.file.as_deref()?;
            Some((&n.id, slice_cost(file, &cx.source.lines(file, span)?)))
        })
        .collect();
    let share = left / kept.len().max(1);
    kept.values_mut().for_each(|cost| *cost = share.min(*cost));
    let mut out: Vec<RetrievedSlice> = Vec::new();
    // Seeds first, in rank order, so a node the question named is never left
    // without source; a named file shows its top, up to the first symbol of
    // the subgraph in it. Then the other symbols. Other files are not shown:
    // their symbols are.
    let named = nodes.iter().filter(|n| is_seed(&n.id));
    let others = nodes
        .iter()
        .filter(|n| n.kind != NodeKind::File && !is_seed(&n.id));
    for node in named.chain(others) {
        // What is kept for a short seed can be less than that.
        let too_little = left < MIN_SLICE_BYTES && !is_seed(&node.id);
        if out.len() >= budget.max_slices || too_little {
            break;
        }
        kept.remove(&node.id);
        let may_use = left.saturating_sub(kept.values().sum());
        let lines = if is_seed(&node.id) {
            budget.seed_lines
        } else {
            budget.other_lines
        };
        let (Some(file), Some(span)) = (node.file.as_deref(), span_to_show(node, lines)) else {
            continue;
        };
        let span = if node.kind == NodeKind::File {
            header(nodes, file, span)
        } else {
            Some(span)
        };
        let Some(span) = span.and_then(|span| free_part(&out, file, span)) else {
            continue;
        };
        if file.chars().any(char::is_control) {
            continue;
        }
        let Some(text) = cx.source.lines(file, span) else {
            continue;
        };
        let Some(text) = fit(file, &text, may_use) else {
            continue;
        };
        if let Some(slice) = SourceSlice::new(file, span.start, text) {
            left = left.saturating_sub(slice_cost(file, &slice.text));
            out.push(RetrievedSlice {
                node: node.id.clone(),
                slice,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node() -> Node {
        Node {
            id: NodeId::new("a"),
            label: "a".into(),
            kind: NodeKind::Function,
            file: Some("src/a.rs".into()),
            span: Some(Span {
                start: 10,
                end: 200,
            }),
            signature: None,
            doc: None,
            community: None,
            content_hash: None,
            category: Default::default(),
            complexity: None,
            summary: None,
        }
    }

    #[test]
    fn terms_drop_question_words_and_join_neighbours() {
        let t = terms("How does NoteService::create save notes?");
        let names: Vec<&str> = t.iter().map(|t| t.text.as_str()).collect();
        assert!(names.contains(&"noteservice"));
        assert!(names.contains(&"create"));
        assert!(names.contains(&"save"));
        assert!(names.contains(&"notes"));
        assert!(names.contains(&"note"), "{names:?}");
        assert!(names.contains(&"create_save"));
        assert!(!names.iter().any(|n| *n == "how" || *n == "does"));
        assert!(terms("how does it work?").is_empty());
        let t = terms("What is in src/store.rs? And in .save()?");
        assert!(t.iter().any(|t| t.text == "src/store.rs" && t.weight > 1.0));
        assert!(!t.iter().any(|t| t.text.contains('(')));
        let t = terms("What happens at src/store.rs:12:4?");
        assert!(t.iter().any(|t| t.text == "src/store.rs"));
        let long: String = (0..200).map(|i| format!("w{} ", i % 16 + 100)).collect();
        assert!(terms(&long).len() <= 3 * MAX_WORDS);
        assert!(terms("").is_empty());
    }

    #[test]
    fn words_split_where_code_meets_text_without_spaces() {
        assert_eq!(
            words("create_noteはどうやって保存しますか"),
            ["create_note", "はどうやって保存しますか"]
        );
        assert_eq!(words("`NoteService::create()`"), ["noteservice", "create"]);
        assert_eq!(words("__init__ é"), ["init", "é"]);
        assert_eq!(words("naïve_parse"), ["naïve_parse"]);
    }

    #[test]
    fn short_words_match_exact_names_only_and_words_are_capped() {
        let t = terms("how does the db module work?");
        let db = t.iter().find(|t| t.text == "db").unwrap();
        assert!(db.exact);
        assert!(!t.iter().find(|t| t.text == "module").unwrap().exact);
        assert!(!t.iter().any(|t| t.text == "is" || t.text == "it"));
        let many: String = (0..100).map(|i| format!("word{i} ")).collect();
        let t = terms(&many);
        assert_eq!(
            t.iter().filter(|t| !t.text.contains('_')).count(),
            MAX_WORDS
        );
    }

    #[test]
    fn a_word_does_not_match_across_the_words_of_a_name() {
        let named = |label: &str| Node {
            label: label.into(),
            file: Some("src/zip.ts".into()),
            ..node()
        };
        assert_eq!(match_quality("mean", &named("nameAndExtra()")), 0.0);
        // The word after an acronym is a word too.
        for (term, label) in [
            ("httprequest", "XMLHttpRequest"),
            ("serverconfig", "HTTPServerConfig"),
            ("connectionpool", "DBConnectionPool"),
        ] {
            assert_eq!(match_quality(term, &named(label)), 0.6, "{label}");
        }
        assert_eq!(match_quality("mean", &named("LEVEL_MEANINGS")), 0.6);
        assert_eq!(match_quality("base", &named("openDatabase()")), 0.6);
        assert_eq!(match_quality("title", &named("checkTitle()")), 0.6);
        assert_eq!(match_quality("eck_ti", &named("check_title()")), 0.6);
        assert_eq!(match_quality("zip", &named("other()")), 0.5);
    }

    #[test]
    fn free_part_stops_before_a_slice_already_taken() {
        let taken = vec![RetrievedSlice {
            node: NodeId::new("n"),
            slice: SourceSlice::new("a.rs", 10, "x\ny\nz").unwrap(),
        }];
        let span = |start, end| Span { start, end };
        assert_eq!(free_part(&taken, "a.rs", span(1, 40)), Some(span(1, 9)));
        assert_eq!(free_part(&taken, "a.rs", span(11, 12)), None);
        // A method that goes on after the part of its class that is shown.
        assert_eq!(free_part(&taken, "a.rs", span(11, 40)), Some(span(13, 40)));
        assert_eq!(free_part(&taken, "a.rs", span(13, 40)), Some(span(13, 40)));
        assert_eq!(free_part(&taken, "b.rs", span(1, 40)), Some(span(1, 40)));
    }

    #[test]
    fn stems_are_plain_and_short_words_are_left() {
        assert_eq!(stem("saved").as_deref(), Some("sav"));
        assert_eq!(stem("titles").as_deref(), Some("title"));
        assert_eq!(stem("entries").as_deref(), Some("entry"));
        assert_eq!(stem("routing").as_deref(), Some("rout"));
        assert_eq!(stem("class"), None);
        assert_eq!(stem("bus"), None);
    }

    #[test]
    fn fit_keeps_whole_lines_within_the_bytes() {
        let text = "aaaa\nbbbb\ncccc";
        let one = SLICE_OVERHEAD + 5 + 4 + LINE_OVERHEAD;
        assert_eq!(fit("src/a", text, one).as_deref(), Some("aaaa"));
        assert_eq!(fit("src/a", text, one - 1), None);
        assert_eq!(fit("src/a", text, usize::MAX).as_deref(), Some(text));
        assert_eq!(
            slice_cost("src/a", text),
            SLICE_OVERHEAD + 5 + 3 * (4 + LINE_OVERHEAD)
        );
    }

    #[test]
    fn span_to_show_caps_lines_and_reads_unenriched_nodes_from_their_line() {
        let mut n = node();
        assert_eq!(span_to_show(&n, 40), Some(Span { start: 10, end: 49 }));
        n.span = Some(Span { start: 10, end: 12 });
        assert_eq!(span_to_show(&n, 40), Some(Span { start: 10, end: 12 }));
        n.span = Some(Span { start: 10, end: 10 });
        assert_eq!(span_to_show(&n, 40), Some(Span { start: 10, end: 49 }));
        n.content_hash = Some("h".into());
        assert_eq!(
            span_to_show(&n, 40),
            Some(Span { start: 10, end: 10 }),
            "an enriched one-line node is that line"
        );
        n.kind = NodeKind::File;
        assert_eq!(span_to_show(&n, 40), Some(Span { start: 1, end: 40 }));
        n.kind = NodeKind::External;
        assert_eq!(span_to_show(&n, 40), None);
        n.kind = NodeKind::Function;
        n.span = None;
        assert_eq!(span_to_show(&n, 40), None, "a symbol with no line");
    }
}
