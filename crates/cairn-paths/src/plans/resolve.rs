//! A plan's `file` and `symbol`, resolved against the hierarchy.
//!
//! Labels are compared only through [`cairn_enrich::match_keys`]; the plan's
//! own text is compared as written, after `::` is read as `.`.

use cairn_core::{HierarchyItem, HierarchyLevel, NodeId};

use crate::generators::Curriculum;

/// A repository-relative path with `/` between segments and no `.` or empty
/// segment. `None` for anything else: absolute, `..`, `\`, NUL, a drive
/// letter, or nothing at all. The rule of every file path of the API.
pub(super) fn normalise(file: &str) -> Option<String> {
    if file.contains(['\\', '\0']) || file.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in file.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p => parts.push(p),
        }
    }
    if let Some(first) = parts.first()
        && first.len() == 2
        && first.as_bytes()[1] == b':'
        && first.as_bytes()[0].is_ascii_alphabetic()
    {
        return None;
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The hierarchy's item for a normalised file path: a file a code node of the
/// graph names.
pub(super) fn file_item<'a>(c: &Curriculum<'a>, path: &str) -> Option<&'a HierarchyItem> {
    let tree = c.tree();
    tree.get(&cairn_core::HierarchyId::new(format!("file:{path}")))
        .filter(|i| i.level == HierarchyLevel::File)
}

/// The repository path of a file item.
pub(super) fn item_path(item: &HierarchyItem) -> &str {
    item.id
        .as_str()
        .strip_prefix("file:")
        .unwrap_or(item.id.as_str())
}

/// The parts of a symbol as a plan writes it. `None` when a part is empty.
pub(super) fn parts(symbol: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = symbol
        .replace("::", ".")
        .split('.')
        .map(str::to_owned)
        .collect();
    parts.iter().all(|p| !p.is_empty()).then_some(parts)
}

/// The name a symbol's label stands for: its first match key, or the label
/// itself when it has none.
pub(super) fn label_name(label: &str) -> String {
    cairn_enrich::match_keys(label)
        .into_iter()
        .next()
        .unwrap_or_else(|| label.to_owned())
}

/// Whether a graph label answers to one part of a plan's symbol.
pub(super) fn answers_to(label: &str, part: &str) -> bool {
    cairn_enrich::match_keys(label).iter().any(|k| k == part)
}

/// A symbol of a file with the chain of labels from the file down to it.
#[derive(Debug, Clone)]
pub(super) struct Candidate<'a> {
    pub node: &'a NodeId,
    pub chain: Vec<&'a str>,
    pub line: Option<u32>,
}

impl Candidate<'_> {
    /// The chain as a plan would write it: each label's name, joined by `.`.
    pub fn name(&self) -> String {
        self.chain
            .iter()
            .map(|l| label_name(l))
            .collect::<Vec<_>>()
            .join(".")
    }

    /// Whether the chain ends in `parts`; with `whole`, is exactly `parts`.
    fn matches(&self, parts: &[String], whole: bool) -> bool {
        let n = parts.len();
        (if whole {
            self.chain.len() == n
        } else {
            self.chain.len() >= n
        }) && self.chain[self.chain.len() - n..]
            .iter()
            .zip(parts)
            .all(|(label, part)| answers_to(label, part))
    }
}

/// The symbols under a file item, each with its chain, in the hierarchy's
/// order.
pub(super) fn symbols<'a>(c: &Curriculum<'a>, file: &HierarchyItem) -> Vec<Candidate<'a>> {
    let tree = c.tree();
    let Some(start) = tree.index_of(&file.id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in start + 1..tree.subtree_end(start) {
        let item = tree.item_at(i);
        let Some(node) = item
            .node
            .as_ref()
            .filter(|_| item.level == HierarchyLevel::Symbol)
        else {
            continue;
        };
        let mut chain = Vec::new();
        let mut at = Some(i);
        while let Some(j) = at.filter(|&j| j != start) {
            chain.push(tree.item_at(j).label.as_str());
            at = tree.parent_at(j);
        }
        chain.reverse();
        out.push(Candidate {
            node,
            chain,
            line: c.node(node).and_then(|n| n.span).map(|s| s.start.max(1)),
        });
    }
    out
}

/// What a symbol resolved to.
#[derive(Debug)]
pub(super) enum Resolved<'a> {
    /// One symbol: its nodes, by line.
    Found(Vec<Candidate<'a>>),
    /// No symbol of the file answers to the name.
    NotFound,
    /// Several symbols answer to the name, by line.
    Ambiguous(Vec<Candidate<'a>>),
}

/// Resolves the parts of a symbol among the symbols of one file.
///
/// The matches are taken from the first of these that has any: nodes whose
/// chain of names is the symbol as written; nodes whose whole chain answers
/// to it (`NotesError` for an `impl Display for NotesError`); nodes whose
/// chain ends in it. The matches are one symbol when they carry the same
/// chain of names, as a type and its generic `impl` do, and an ambiguity
/// otherwise: two `fmt` of two trait impls of one type are two symbols.
pub(super) fn resolve<'a>(candidates: &[Candidate<'a>], parts: &[String]) -> Resolved<'a> {
    let written = parts.join(".");
    let whole: Vec<&Candidate<'a>> = candidates
        .iter()
        .filter(|c| c.matches(parts, true))
        .collect();
    let exact: Vec<&Candidate<'a>> = whole
        .iter()
        .copied()
        .filter(|c| c.name() == written)
        .collect();
    let mut found = if !exact.is_empty() {
        exact
    } else if !whole.is_empty() {
        whole
    } else {
        candidates
            .iter()
            .filter(|c| c.matches(parts, false))
            .collect()
    };
    if found.is_empty() {
        return Resolved::NotFound;
    }
    found.sort_by(|a, b| {
        (a.line.unwrap_or(u32::MAX), a.node).cmp(&(b.line.unwrap_or(u32::MAX), b.node))
    });
    let first = found[0].name();
    let found: Vec<Candidate<'a>> = found.into_iter().cloned().collect();
    if found.iter().all(|c| c.name() == first) {
        Resolved::Found(found)
    } else {
        Resolved::Ambiguous(found)
    }
}

/// Every file item of the hierarchy, with its path.
pub(super) fn files<'a>(c: &Curriculum<'a>) -> impl Iterator<Item = &'a HierarchyItem> {
    c.tree().items().filter(|i| i.level == HierarchyLevel::File)
}
