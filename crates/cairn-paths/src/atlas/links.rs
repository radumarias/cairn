//! The links as columns of numbers.

use std::collections::HashMap;

use cairn_core::atlas::{AtlasFile, AtlasLinks};
use cairn_core::{NodeId, NodeKind, Relation};

use super::{Crates, Input, text};

/// The name of the type each method and enum variant belongs to.
pub(super) fn owners(input: &Input<'_>) -> HashMap<NodeId, String> {
    let holds = [Relation::METHOD, Relation::CASE_OF];
    input
        .graph()
        .edges()
        .filter(|e| holds.contains(&e.relation.as_str()))
        .filter_map(|e| {
            let owner = input.nodes.node(&e.source)?;
            (owner.kind != NodeKind::File)
                .then(|| (e.target.clone(), text::bare_name(&owner.label).to_owned()))
        })
        .collect()
}

/// Every edge between two different things of `files`, containment left out,
/// and links that the manifests of the crates rule out.
pub(super) fn columns(input: &Input<'_>, files: &[AtlasFile], crates: &Crates) -> AtlasLinks {
    let mut ends: HashMap<&NodeId, (i32, usize)> = HashMap::new();
    let mut next = 0;
    for (f, file) in files.iter().enumerate() {
        if let Some(node) = &file.node {
            ends.insert(node, (-1 - as_i32(f), f));
        }
        for symbol in &file.symbols {
            ends.insert(&symbol.id, (as_i32(next), f));
            next += 1;
        }
    }
    let mut out = AtlasLinks {
        relations: Vec::new(),
        confidences: Vec::new(),
        source: Vec::new(),
        target: Vec::new(),
        relation: Vec::new(),
        confidence: Vec::new(),
        score: Vec::new(),
        line: Vec::new(),
    };
    for edge in input.graph().edges() {
        if edge.relation.is_containment() || edge.source == edge.target {
            continue;
        }
        let (Some(&(a, from)), Some(&(b, to))) = (ends.get(&edge.source), ends.get(&edge.target))
        else {
            continue;
        };
        if from != to && !crates.allow(&files[from].path, &files[to].path) {
            continue;
        }
        out.source.push(a);
        out.target.push(b);
        out.relation
            .push(position(&mut out.relations, &edge.relation));
        out.confidence
            .push(position(&mut out.confidences, &edge.confidence));
        out.score.push(hundredths(edge.score));
        out.line.push(edge.line.unwrap_or(0));
    }
    out
}

/// Where `value` stands in `list`, which it is added to when it is new. The
/// lists hold a dozen entries at most.
fn position<T: Clone + PartialEq>(list: &mut Vec<T>, value: &T) -> u32 {
    let at = list.iter().position(|v| v == value).unwrap_or_else(|| {
        list.push(value.clone());
        list.len() - 1
    });
    u32::try_from(at).unwrap_or(u32::MAX)
}

fn hundredths(score: Option<f64>) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0 to 100 first"
    )]
    let score = (score.unwrap_or(1.0).clamp(0.0, 1.0) * 100.0).round() as u32;
    score
}

pub(super) fn as_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}
