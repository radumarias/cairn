//! One-line summaries without an agent.
//!
//! A node with a doc comment gets its first sentence, marked
//! [`SummarySource::DocComment`]. Any other node gets a line built from the
//! graph, marked [`SummarySource::Graph`], for example `Struct in store.rs;
//! used by 4 functions in service.rs`. A summary an agent wrote
//! ([`SummarySource::Agent`]) is never replaced. External names get none.

use std::collections::BTreeMap;

use cairn_core::{Edge, Node, NodeId, NodeKind, Summary, SummarySource};

use crate::complexity::{Links, is_file_node};

/// The longest summary, in characters; a longer sentence is cut with `…`.
pub const MAX_CHARS: usize = 160;

/// The first sentence of a doc comment as one line, or `None` when it has no
/// text. A sentence ends at `.`, `!` or `?` followed by white space or the end,
/// or at the first blank line.
pub fn first_sentence(doc: &str) -> Option<String> {
    let paragraph = doc
        .lines()
        .skip_while(|l| l.trim().is_empty())
        .take_while(|l| !l.trim().is_empty())
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['`', '[', ']'], "");
    let chars: Vec<char> = paragraph.chars().collect();
    let end = chars
        .iter()
        .enumerate()
        .find(|&(i, &c)| {
            matches!(c, '.' | '!' | '?') && chars.get(i + 1).is_none_or(|n| n.is_whitespace())
        })
        .map_or(chars.len(), |(i, _)| i + 1);
    let sentence: String = chars[..end].iter().collect();
    let sentence = sentence.trim();
    if sentence.is_empty() {
        return None;
    }
    Some(clip(sentence))
}

/// Cuts `s` to [`MAX_CHARS`] characters, ending with `…` when it was cut.
pub fn clip(s: &str) -> String {
    if s.chars().count() <= MAX_CHARS {
        return s.to_owned();
    }
    let cut: String = s.chars().take(MAX_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// What a node is called in a graph line.
fn kind_word(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::File => "File",
        NodeKind::Module => "Module",
        NodeKind::Struct => "Struct",
        NodeKind::Enum => "Enum",
        NodeKind::Variant => "Variant",
        NodeKind::Trait => "Trait",
        NodeKind::Impl => "Impl",
        NodeKind::Function => "Function",
        NodeKind::Method => "Method",
        NodeKind::Const => "Constant",
        NodeKind::Type => "Type alias",
        NodeKind::Macro => "Macro",
        NodeKind::Test => "Test",
        NodeKind::External | NodeKind::Unknown => "Symbol",
    }
}

fn plural(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Function => "functions",
        NodeKind::Method => "methods",
        NodeKind::Test => "tests",
        NodeKind::Struct => "structs",
        NodeKind::Enum => "enums",
        NodeKind::Trait => "traits",
        NodeKind::File => "files",
        _ => "symbols",
    }
}

fn base(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// Sets `summary` on every node: see the module docs. Run after
/// [`crate::enrich`], which sets the kinds and the doc comments. Never fails.
pub fn summarise_nodes<'a>(nodes: &mut [Node], edges: impl IntoIterator<Item = &'a Edge>) {
    let links = Links::new(edges);
    let info: BTreeMap<NodeId, (NodeKind, Option<String>)> = nodes
        .iter()
        .map(|n| (n.id.clone(), (n.kind, n.file.clone())))
        .collect();
    // Symbols per file, for the line of a file node.
    let mut per_file: BTreeMap<&str, usize> = BTreeMap::new();
    for n in nodes.iter() {
        if let Some(f) = n.file.as_deref()
            && n.kind != NodeKind::External
            && !is_file_node(n)
        {
            *per_file.entry(f).or_default() += 1;
        }
    }
    let file_counts: BTreeMap<String, usize> = per_file
        .into_iter()
        .map(|(f, c)| (f.to_owned(), c))
        .collect();

    for n in nodes.iter_mut() {
        if n.summary
            .as_ref()
            .is_some_and(|s| s.source == SummarySource::Agent)
        {
            continue;
        }
        n.summary = None;
        if n.kind == NodeKind::External {
            continue;
        }
        let from_doc = n.doc.as_deref().and_then(first_sentence);
        n.summary = match from_doc {
            Some(text) => Some(Summary {
                text,
                source: SummarySource::DocComment,
            }),
            None => graph_line(n, &links, &info, &file_counts).map(|text| Summary {
                text,
                source: SummarySource::Graph,
            }),
        };
    }
}

fn graph_line(
    n: &Node,
    links: &Links,
    info: &BTreeMap<NodeId, (NodeKind, Option<String>)>,
    file_counts: &BTreeMap<String, usize>,
) -> Option<String> {
    let file = n.file.as_deref()?;
    if is_file_node(n) {
        let count = file_counts.get(file).copied().unwrap_or(0);
        return Some(match count {
            0 => format!("File {}", base(file)),
            1 => format!("File {} with 1 symbol", base(file)),
            c => format!("File {} with {c} symbols", base(file)),
        });
    }
    let mut line = format!("{} in {}", kind_word(n.kind), base(file));
    // Who uses it: the most common kind of user, in the most common file.
    let all: Vec<&(NodeKind, Option<String>)> = links
        .incoming
        .get(&n.id)
        .into_iter()
        .flatten()
        .filter_map(|id| info.get(id))
        .collect();
    // A file that imports the node is not a user of its own: its functions are.
    let mut users: Vec<&(NodeKind, Option<String>)> = all
        .iter()
        .copied()
        .filter(|(k, _)| *k != NodeKind::File)
        .collect();
    if users.is_empty() {
        users = all;
    }
    if !users.is_empty() {
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for (k, _) in &users {
            *kinds.entry(plural(*k)).or_default() += 1;
        }
        let word = best(kinds.iter().map(|(k, c)| (*k, *c)), |a, b| a.cmp(b))?;
        let total = kinds[word];
        let mut files: BTreeMap<&str, usize> = BTreeMap::new();
        for (k, f) in &users {
            if plural(*k) == word
                && let Some(f) = f
            {
                *files.entry(base(f)).or_default() += 1;
            }
        }
        let word = if total == 1 {
            word.trim_end_matches('s')
        } else {
            word
        };
        line.push_str(&format!("; used by {total} {word}"));
        if let Some(f) = best(files.into_iter(), |a, b| a.cmp(b)) {
            line.push_str(&format!(" in {f}"));
        }
    }
    Some(line)
}

/// The key with the highest count; the smallest key on a tie.
fn best<K: Copy>(
    counts: impl Iterator<Item = (K, usize)>,
    cmp: impl Fn(&K, &K) -> std::cmp::Ordering,
) -> Option<K> {
    counts
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| cmp(&b.0, &a.0)))
        .map(|(k, _)| k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sentence_is_one_line() {
        assert_eq!(
            first_sentence("Saves a note.\nMore detail here.").as_deref(),
            Some("Saves a note.")
        );
        assert_eq!(
            first_sentence("Holds\nnotes in memory\n\nSecond paragraph.").as_deref(),
            Some("Holds notes in memory")
        );
        assert_eq!(
            first_sentence("Uses v1.2 of it. Next.").as_deref(),
            Some("Uses v1.2 of it.")
        );
        assert_eq!(first_sentence("   \n "), None);
        assert_eq!(
            first_sentence("Holds notes\n \nSecond paragraph.").as_deref(),
            Some("Holds notes")
        );
        assert_eq!(
            first_sentence("The [`Item`] `x`.").as_deref(),
            Some("The Item x.")
        );
        let long = "word ".repeat(100);
        let s = first_sentence(&long).unwrap();
        assert_eq!(s.chars().count(), MAX_CHARS);
        assert!(s.ends_with('…'));
    }
}
