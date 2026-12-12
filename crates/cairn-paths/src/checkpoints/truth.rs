//! What the graph says is the right answer to each template.

use std::collections::{HashSet, VecDeque};

use cairn_core::{Confidence, Edge, Node, NodeId, QuestionTemplate, Relation};

use super::Generator;

/// The right answer to a question and the edges that justify it.
pub(super) struct Truth {
    pub expected: Vec<NodeId>,
    pub edges: Vec<Edge>,
    /// Nodes that must not be offered as wrong choices: anything the graph
    /// relates to the subject in this way at any confidence, so a weak or
    /// ambiguous edge never makes a "wrong" choice arguably right.
    pub excluded: HashSet<NodeId>,
}

pub(super) use cairn_enrich::complexity::is_file_node;

impl Generator<'_> {
    /// Whether `e` may back a question of `template`. An edge between two
    /// repositories counts as `INFERRED` at most, and only while
    /// [`Options::across_repositories`](super::Options::across_repositories)
    /// is on; an undirected edge never counts.
    fn usable(&self, e: &Edge, template: QuestionTemplate) -> bool {
        if e.relation.is_undirected() {
            return false;
        }
        let crosses = self.crosses(e);
        if crosses && !self.opts.across_repositories {
            return false;
        }
        let inferred_ok = || {
            matches!(
                template,
                QuestionTemplate::WhoCalls | QuestionTemplate::AffectedByChange
            ) && e.relation.as_str() == Relation::CALLS
                && e.score.is_some_and(|s| s >= self.opts.min_inferred_score)
        };
        match e.confidence {
            Confidence::Extracted if crosses => inferred_ok(),
            Confidence::Extracted => true,
            Confidence::Inferred => inferred_ok(),
            Confidence::Ambiguous => false,
        }
    }

    /// Whether `e` joins two repositories of a system.
    fn crosses(&self, e: &Edge) -> bool {
        match (self.graph.repo_of(&e.source), self.graph.repo_of(&e.target)) {
            (Some(a), Some(b)) => a != b,
            _ => false,
        }
    }

    /// The edges kept to back an answer, an edge between repositories
    /// stated no stronger than `INFERRED`.
    fn kept(&self, edges: Vec<Edge>, template: QuestionTemplate) -> Vec<Edge> {
        edges
            .into_iter()
            .filter(|e| self.usable(e, template))
            .map(|mut e| {
                if self.crosses(&e) {
                    e.confidence = e.confidence.min(Confidence::Inferred);
                }
                e
            })
            .collect()
    }

    pub(super) fn truth(&self, subject: &Node, template: QuestionTemplate) -> Option<Truth> {
        let id = &subject.id;
        let of = |m: &std::collections::HashMap<&NodeId, Vec<&Edge>>, rel: &[&str]| -> Vec<Edge> {
            m.get(id)
                .into_iter()
                .flatten()
                .filter(|e| rel.contains(&e.relation.as_str()) && e.source != e.target)
                .map(|e| (*e).clone())
                .collect()
        };
        match template {
            QuestionTemplate::WhoCalls => {
                let all = of(&self.incoming, &[Relation::CALLS]);
                let excluded = all.iter().map(|e| e.source.clone()).collect();
                let edges = self.kept(all, template);
                Some(pack(edges, excluded, |e| &e.source))
            }
            QuestionTemplate::Implements => {
                let all = of(&self.outgoing, &[Relation::IMPLEMENTS, Relation::INHERITS]);
                let excluded = all.iter().map(|e| e.target.clone()).collect();
                let edges = self.kept(all, template);
                Some(pack(edges, excluded, |e| &e.target))
            }
            QuestionTemplate::DefinedIn => {
                if is_file_node(subject) {
                    return None;
                }
                let all = of(&self.incoming, &[Relation::CONTAINS]);
                let all: Vec<Edge> = all
                    .into_iter()
                    .filter(|e| self.graph.node(&e.source).is_some_and(is_file_node))
                    .collect();
                let excluded = all.iter().map(|e| e.source.clone()).collect();
                let edges = self.kept(all, template);
                Some(pack(edges, excluded, |e| &e.source))
            }
            QuestionTemplate::AffectedByChange => self.affected(id),
        }
    }

    /// Callers, then their callers, up to `max_depth`, over usable edges. Falls
    /// back to shallower depths when the answer is too large to ask.
    fn affected(&self, id: &NodeId) -> Option<Truth> {
        // Everything that reaches `id` by calls at any confidence is excluded
        // from the wrong choices, however deep.
        let mut excluded = HashSet::from([id.clone()]);
        let mut queue = VecDeque::from([id]);
        while let Some(u) = queue.pop_front() {
            for e in self.incoming.get(u).into_iter().flatten() {
                if e.relation.as_str() == Relation::CALLS && excluded.insert(e.source.clone()) {
                    queue.push_back(&e.source);
                }
            }
        }
        for depth in (1..=self.opts.max_depth.max(1)).rev() {
            let mut seen = HashSet::from([id.clone()]);
            let mut level = vec![id];
            let mut edges = Vec::new();
            for _ in 0..depth {
                let mut next = Vec::new();
                for u in level {
                    for e in self.incoming.get(u).into_iter().flatten() {
                        if e.relation.as_str() == Relation::CALLS
                            && self.usable(e, QuestionTemplate::AffectedByChange)
                            && seen.insert(e.source.clone())
                        {
                            edges.extend(
                                self.kept(vec![(*e).clone()], QuestionTemplate::AffectedByChange),
                            );
                            next.push(&e.source);
                        }
                    }
                }
                level = next;
            }
            if edges.len() <= self.opts.max_expected {
                return Some(pack(edges, excluded, |e| &e.source));
            }
        }
        // Too large even one level deep.
        Some(Truth {
            expected: Vec::new(),
            edges: Vec::new(),
            excluded,
        })
    }
}

/// Collects the answer nodes from `edges` once each, in edge order.
fn pack(edges: Vec<Edge>, excluded: HashSet<NodeId>, answer: fn(&Edge) -> &NodeId) -> Truth {
    // One edge per answer node, the strongest, so the confidence shown for the
    // answer is not weaker than the evidence behind it.
    let mut best: Vec<Edge> = Vec::new();
    for e in edges {
        match best.iter().position(|b| answer(b) == answer(&e)) {
            Some(i) => {
                let rank = |e: &Edge| (e.confidence, e.score.map(f64::to_bits));
                if rank(&e) > rank(&best[i]) {
                    best[i] = e;
                }
            }
            None => best.push(e),
        }
    }
    let edges = best;
    let mut seen = HashSet::new();
    let expected = edges
        .iter()
        .map(answer)
        .filter(|n| seen.insert((*n).clone()))
        .cloned()
        .collect();
    Truth {
        expected,
        edges,
        excluded,
    }
}
