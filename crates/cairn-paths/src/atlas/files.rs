//! The files of the atlas with what the map shows of each.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use cairn_core::atlas::{AtlasFile, AtlasSymbol};
use cairn_core::{Node, NodeCategory, NodeId, NodeKind};
use cairn_enrich::classify;
use cairn_graph::load::SourceRoots;

use super::read::{holds_a_secret, is_plain_file, read_text};
use super::{Input, text};

/// Everything but the layer, the group and what needs them: the files the
/// graph names and the text files git tracks beside them, sorted by path.
/// `owners` names the type each method or variant belongs to.
pub(super) fn list(input: &Input<'_>, owners: &HashMap<NodeId, String>) -> Vec<AtlasFile> {
    let mut in_graph: BTreeMap<&str, Vec<&Node>> = BTreeMap::new();
    for node in input.nodes.nodes() {
        if node.kind == NodeKind::External {
            continue;
        }
        if let Some(file) = node.file.as_deref()
            && input.roots.locate(file).is_some()
            && !holds_a_secret(file)
        {
            in_graph.entry(file).or_default().push(node);
        }
    }
    let beside = input.git.tracked.iter().map(String::as_str).filter(|file| {
        !in_graph.contains_key(file)
            && !holds_a_secret(file)
            && !is_left_out(input.roots, file)
            && is_plain_file(input.roots, file)
    });
    let mut paths: BTreeMap<&str, Vec<&Node>> = beside.map(|file| (file, Vec::new())).collect();
    paths.extend(in_graph.iter().map(|(file, nodes)| (*file, nodes.clone())));

    paths
        .into_iter()
        .filter(|(path, _)| !input.plan.leaves_out(path))
        .filter_map(|(path, nodes)| file(input, owners, path, &nodes))
        .collect()
}

fn file(
    input: &Input<'_>,
    owners: &HashMap<NodeId, String>,
    path: &str,
    nodes: &[&Node],
) -> Option<AtlasFile> {
    let source = read_text(input.roots, path);
    // graphify gives a package that is imported the name of a file too
    // (`svelte`), and a file can be gone since the graph was made. One that is
    // there but too large to read stays, with the symbols the graph has.
    if source.is_none() && (nodes.is_empty() || !is_there(input.roots, path)) {
        return None;
    }
    let whole = nodes.iter().find(|n| n.kind == NodeKind::File);
    let mut symbols: Vec<AtlasSymbol> = nodes
        .iter()
        .filter(|n| n.kind != NodeKind::File)
        .filter_map(|n| {
            Some(AtlasSymbol {
                id: n.id.clone(),
                name: text::bare_name(&n.label).to_owned(),
                kind: n.kind,
                span: n.span?,
                complexity: n.complexity,
                summary: n.doc.as_deref().and_then(text::sentence),
                signature: n.signature.as_deref().map(text::signature),
                owner: owners.get(&n.id).cloned(),
            })
        })
        .collect();
    symbols.sort_by(|a, b| {
        let place = |s: &AtlasSymbol| (s.span.start, Reverse(s.span.end));
        (place(a), &a.name, &a.id).cmp(&(place(b), &b.name, &b.id))
    });
    // A file that cannot be read still has the lines its symbols say.
    let last = symbols.iter().map(|s| s.span.end).max().unwrap_or(0);
    let lines = source.as_deref().map_or(0, count_lines).max(last);
    Some(AtlasFile {
        path: path.to_owned(),
        category: match whole.or(nodes.first()) {
            Some(node) => node.category,
            None => classify(inner(input.roots, path)),
        },
        layer: 0,
        group: 0,
        lines,
        complexity: whole.and_then(|n| n.complexity),
        summary: whole
            .and_then(|n| n.doc.as_deref())
            .and_then(text::sentence)
            .or_else(|| text::opening(path, source.as_deref()?)),
        node: whole.map(|n| n.id.clone()),
        in_graph: !nodes.is_empty(),
        changed_days: input.git.changed_days.get(path).copied(),
        symbols,
    })
}

fn is_there(roots: &SourceRoots, file: &str) -> bool {
    roots
        .locate(file)
        .is_some_and(|(root, inner)| root.join(inner).is_file())
}

fn count_lines(text: &str) -> u32 {
    u32::try_from(text.lines().count()).unwrap_or(u32::MAX)
}

/// The path inside the file's repository, which the rules about names read.
fn inner<'a>(roots: &'a SourceRoots, file: &'a str) -> &'a str {
    roots.locate(file).map_or(file, |(_, inner)| inner)
}

/// Whether a file that only git names is of no use on a map of the codebase:
/// a picture or a generated file, or sample data of the tests.
fn is_left_out(roots: &SourceRoots, file: &str) -> bool {
    let inner = inner(roots, file).to_ascii_lowercase();
    let (dirs, name) = inner.rsplit_once('/').unwrap_or(("", &inner));
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    let sample = dirs.split('/').any(|d| {
        matches!(
            d,
            "fixtures"
                | "__fixtures__"
                | "testdata"
                | "test-data"
                | "test_data"
                | "snapshots"
                | "__snapshots__"
        )
    });
    matches!(ext, "svg" | "map" | "snap")
        || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || (sample && classify(&inner) != NodeCategory::Docs)
}
