//! Rolling graph edges up into [`Link`]s.

use std::collections::BTreeMap;

use cairn_core::{Confidence, Link, Relation};

/// Counts edges per (source, target, relation), keeping the weakest confidence.
///
/// `K` is an ordered key for the endpoints (an index), so the links come out
/// sorted by source, then target, then relation.
#[derive(Debug)]
pub(crate) struct Rollup<K> {
    rows: BTreeMap<(K, K, Relation), (u32, Confidence)>,
}

impl<K: Ord + Copy> Rollup<K> {
    pub(crate) fn new() -> Self {
        Self {
            rows: BTreeMap::new(),
        }
    }

    pub(crate) fn add(
        &mut self,
        source: K,
        target: K,
        relation: &Relation,
        confidence: Confidence,
    ) {
        self.rows
            .entry((source, target, relation.clone()))
            .and_modify(|(count, weakest)| {
                *count = count.saturating_add(1);
                *weakest = (*weakest).min(confidence);
            })
            .or_insert((1, confidence));
    }

    /// The links, with each key turned into an id by `id`.
    pub(crate) fn into_links<Id>(self, mut id: impl FnMut(K) -> Id) -> Vec<Link<Id>> {
        self.rows
            .into_iter()
            .map(|((s, t, relation), (count, confidence))| Link {
                source: id(s),
                target: id(t),
                relation,
                count,
                confidence,
            })
            .collect()
    }
}
