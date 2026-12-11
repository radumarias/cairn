use cairn_core::NodeKind;
use cairn_core::api::SearchResults;

use crate::load::Graph;

/// Fuzzy search over node labels, file paths and signatures, best match first.
///
/// Every whitespace-separated word of `q` must match; a node scores its
/// weakest word. Per word, best first: the label equals it (ignoring case,
/// `()` and a leading `.`), the label starts with it, the label contains it,
/// the file name or path contains it, the signature contains it (so
/// `save note` finds `fn save(&mut self, note: Note)`), its letters appear in
/// order in the label. An ambiguous name returns every candidate, up to `limit`; no match
/// is empty. Ties go to a node with source in the repository over an
/// external or file-less one (graphify adds a file-less stub for an import it
/// could not resolve, named like the real symbol), then the shorter name, then
/// label, then id.
pub fn search(g: &Graph, q: &str, kind: Option<NodeKind>, limit: usize) -> SearchResults {
    search_with(g, q, kind, limit, &|n| n.signature.as_deref())
}

/// As [`search`], with each node's signature read by `signature`: the
/// graph's own nodes carry none until enrichment, which a caller may hold
/// apart from the graph.
pub fn search_with<'g>(
    g: &'g Graph,
    q: &str,
    kind: Option<NodeKind>,
    limit: usize,
    signature: &dyn Fn(&'g cairn_core::Node) -> Option<&'g str>,
) -> SearchResults {
    let words: Vec<String> = q
        .split_whitespace()
        .map(|w| normalise(&w.to_lowercase()).to_owned())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return SearchResults { nodes: vec![] };
    }
    let mut hits: Vec<(u32, &cairn_core::Node)> = g
        .nodes()
        .filter(|n| kind.is_none_or(|k| n.kind == k))
        .filter_map(|n| {
            let label = n.label.to_lowercase();
            let label = normalise(&label);
            let file = n.file.as_deref().map(str::to_lowercase);
            // Lower-cased only when a word reaches the signature tier.
            let lowered = std::cell::OnceCell::new();
            let sig = || {
                lowered
                    .get_or_init(|| signature(n).map(str::to_lowercase))
                    .as_deref()
            };
            words
                .iter()
                .map(|w| word_score(w, label, file.as_deref(), &sig))
                .min()
                .filter(|&s| s > 0)
                .map(|s| (s, n))
        })
        .collect();
    let outside = |n: &cairn_core::Node| n.kind == NodeKind::External || n.file.is_none();
    let name_len = |n: &cairn_core::Node| normalise(&n.label).len();
    hits.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| outside(a).cmp(&outside(b)))
            .then_with(|| name_len(a).cmp(&name_len(b)))
            .then_with(|| a.label.cmp(&b.label))
            .then_with(|| a.id.as_str().cmp(b.id.as_str()))
    });
    SearchResults {
        nodes: hits
            .into_iter()
            .take(limit)
            .map(|(_, n)| n.clone())
            .collect(),
    }
}

fn word_score<'s>(
    w: &str,
    label: &str,
    file: Option<&str>,
    signature: &dyn Fn() -> Option<&'s str>,
) -> u32 {
    if label == w {
        100
    } else if label.starts_with(w) {
        80
    } else if label.contains(w) {
        60
    } else if let Some(f) = file.filter(|f| f.contains(w)) {
        if f.rsplit('/').next().is_some_and(|b| b.contains(w)) {
            50
        } else {
            40
        }
    } else if signature().is_some_and(|s| s.contains(w)) {
        30
    } else if is_subsequence(w, label) {
        20
    } else {
        0
    }
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

/// A label as typed or as graphify shows it, without a leading `.` or a
/// trailing `()`, so `.create()` and `create` are the same name.
fn normalise(s: &str) -> &str {
    s.trim_start_matches('.').trim_end_matches("()")
}
