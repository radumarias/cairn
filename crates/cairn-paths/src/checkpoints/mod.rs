//! Checkpoints graded by the graph: questions whose right answer the graph
//! already holds, so no model is needed to ask or to grade them.
//!
//! A [`Generator`] builds a [`Checkpoint`] for one subject node and one
//! [`QuestionTemplate`]. The answer set is read from the graph, and the
//! distractors are nodes the graph has no such edge for, so the expected set is
//! the only right one. No question depends on an `AMBIGUOUS` edge.
//! `WhoCalls` and `AffectedByChange` may rest on `INFERRED` `calls` edges whose
//! score is at least [`Options::min_inferred_score`] (decided in #71); the edges
//! of the checkpoint carry their confidence and score, and
//! [`weakest_confidence`] says which is the weakest, so a UI can show it with
//! the answer. `Implements` and `DefinedIn` use `EXTRACTED` edges only.
//!
//! In a system, an edge whose two ends lie in different repositories may back
//! a question only while [`Options::across_repositories`] is on (the owner's
//! answer of 2026-12-12, #140: it is, by default), and then only as an
//! `INFERRED` `calls` edge may: for `WhoCalls` or `AffectedByChange`, at a
//! score of at least [`Options::min_inferred_score`]. Such an edge is never
//! taken as `EXTRACTED`, whatever it says, and its copy in the checkpoint is
//! at most `INFERRED`, so its confidence is shown with the answer. An edge
//! with no direction ([`cairn_core::Relation::is_undirected`],
//! `same_type_as`) never backs a question; the nodes it joins to the subject
//! are still never offered as wrong choices.
//!
//! Generation is deterministic for a given graph, subject, template and seed.
//! [`grade`] checks an answer against the checkpoint alone, with no graph.

mod grade;
mod truth;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use cairn_core::{Checkpoint, Edge, Node, NodeId, NodeKind, QuestionTemplate, Relation};
use cairn_graph::load::Graph;

use crate::areas::Areas;

pub use grade::{Verdict, grade, weakest_confidence};

/// The templates, in the order [`Generator::generate_any`] tries them.
pub const TEMPLATES: [QuestionTemplate; 4] = [
    QuestionTemplate::WhoCalls,
    QuestionTemplate::Implements,
    QuestionTemplate::DefinedIn,
    QuestionTemplate::AffectedByChange,
];

/// The fewest wrong choices a question may have.
const MIN_DISTRACTORS: usize = 2;

/// Settings for question generation.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The lowest score an `INFERRED` `calls` edge may have and still back a
    /// question. An `INFERRED` edge with no score never qualifies. Default 0.8.
    pub min_inferred_score: f64,
    /// The most nodes the right answer may hold; a subject with a larger answer
    /// gets no question. Default 3.
    pub max_expected: usize,
    /// How many wrong choices to offer, at most. A question with fewer than 2
    /// is not made, so a value below 2 gives no questions. Default 3.
    pub distractors: usize,
    /// How far `AffectedByChange` follows callers (at least 1). If the answer is too large
    /// at this depth, shallower depths are tried. Default 2.
    pub max_depth: u32,
    /// Whether an edge between two repositories of a system may back a
    /// question, as an `INFERRED` `calls` edge at [`Options::min_inferred_score`]
    /// or more. When off, a caller in another repository is left out of the
    /// answer, and is still never a wrong choice. Default `true`, the owner's
    /// answer to question 3 of `docs/design/multi-repo.md`.
    pub across_repositories: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            min_inferred_score: 0.8,
            max_expected: 3,
            distractors: 3,
            max_depth: 2,
            across_repositories: true,
        }
    }
}

/// Builds checkpoints over one graph.
pub struct Generator<'g> {
    graph: &'g Graph,
    areas: Option<&'g Areas>,
    opts: Options,
    incoming: HashMap<&'g NodeId, Vec<&'g Edge>>,
    outgoing: HashMap<&'g NodeId, Vec<&'g Edge>>,
    /// Nodes in id order, so choices do not depend on the order of the file.
    sorted: Vec<&'g Node>,
}

impl std::fmt::Debug for Generator<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Generator")
            .field("nodes", &self.sorted.len())
            .field("opts", &self.opts)
            .finish_non_exhaustive()
    }
}

impl<'g> Generator<'g> {
    /// Indexes `graph`. With `areas`, distractors come from the subject's own
    /// area first.
    pub fn new(graph: &'g Graph, areas: Option<&'g Areas>, opts: Options) -> Self {
        let mut incoming: HashMap<&NodeId, Vec<&Edge>> = HashMap::new();
        let mut outgoing: HashMap<&NodeId, Vec<&Edge>> = HashMap::new();
        for e in graph.edges() {
            incoming.entry(&e.target).or_default().push(e);
            outgoing.entry(&e.source).or_default().push(e);
        }
        let key = |e: &&Edge| {
            (
                e.source.clone(),
                e.target.clone(),
                e.relation.clone(),
                e.line,
            )
        };
        incoming.values_mut().for_each(|v| v.sort_by_key(key));
        outgoing.values_mut().for_each(|v| v.sort_by_key(key));
        let mut sorted: Vec<&Node> = graph.nodes().collect();
        sorted.sort_by(|a, b| a.id.cmp(&b.id));
        Self {
            graph,
            areas,
            opts,
            incoming,
            outgoing,
            sorted,
        }
    }

    /// One question of `template` about `subject`, or `None` when the graph
    /// cannot back one: the answer is empty or larger than
    /// [`Options::max_expected`], or there are too few distractors.
    pub fn generate(
        &self,
        subject: &NodeId,
        template: QuestionTemplate,
        seed: u64,
    ) -> Option<Checkpoint> {
        let subject_node = self.graph.node(subject)?;
        let truth = self.truth(subject_node, template)?;
        let expected = truth.expected;
        if expected.is_empty() || expected.len() > self.opts.max_expected {
            return None;
        }
        let mut excluded = truth.excluded;
        excluded.extend(self.linked(&subject_node.id));
        let tag = match template {
            QuestionTemplate::WhoCalls => 1,
            QuestionTemplate::Implements => 2,
            QuestionTemplate::DefinedIn => 3,
            QuestionTemplate::AffectedByChange => 4,
        };
        let mut rng = Rng::new(seed ^ fnv(subject.as_str()) ^ (tag * 0x9E37_79B9));
        let wrong = self.distractors(subject_node, template, &expected, &excluded, &mut rng)?;
        let mut choices: Vec<NodeId> = expected.iter().cloned().chain(wrong).collect();
        rng.shuffle(&mut choices);
        Some(Checkpoint {
            template,
            subject: subject.clone(),
            choices,
            expected,
            edges: truth.edges,
        })
    }

    /// The first template, starting from one picked by `seed`, that gives a
    /// question about `subject`.
    pub fn generate_any(&self, subject: &NodeId, seed: u64) -> Option<Checkpoint> {
        let start = (seed % TEMPLATES.len() as u64) as usize;
        (0..TEMPLATES.len())
            .map(|i| TEMPLATES[(start + i) % TEMPLATES.len()])
            .find_map(|t| self.generate(subject, t, seed))
    }

    fn distractors(
        &self,
        subject: &Node,
        template: QuestionTemplate,
        expected: &[NodeId],
        excluded: &HashSet<NodeId>,
        rng: &mut Rng,
    ) -> Option<Vec<NodeId>> {
        let exp_nodes: Vec<&Node> = expected.iter().filter_map(|i| self.graph.node(i)).collect();
        let area = self
            .areas
            .and_then(|a| a.area_of(&subject.id))
            .map(|a| a.id.clone());
        let mut same: Vec<&NodeId> = Vec::new();
        let mut other: Vec<&NodeId> = Vec::new();
        for n in &self.sorted {
            if n.id == subject.id
                || excluded.contains(&n.id)
                || expected.contains(&n.id)
                || !self.fits(n, template, &exp_nodes)
            {
                continue;
            }
            let in_area = area.is_some()
                && self.areas.and_then(|a| a.area_of(&n.id)).map(|a| &a.id) == area.as_ref();
            if in_area {
                same.push(&n.id);
            } else {
                other.push(&n.id);
            }
        }
        rng.shuffle(&mut same);
        rng.shuffle(&mut other);
        // Choices carry ids only, so two with one label cannot be told apart.
        let mut labels: HashSet<&str> = HashSet::from([subject.label.as_str()]);
        labels.extend(exp_nodes.iter().map(|n| n.label.as_str()));
        let mut picked: Vec<NodeId> = Vec::new();
        for id in same.into_iter().chain(other) {
            if picked.len() == self.opts.distractors {
                break;
            }
            let label = self.graph.node(id)?.label.as_str();
            if labels.insert(label) {
                picked.push(id.clone());
            }
        }
        (picked.len() >= MIN_DISTRACTORS).then_some(picked)
    }

    /// Every node joined to `id` by any edge, either way, at any confidence,
    /// and every type it implements or inherits from, however far. None of
    /// these can be a wrong choice: the graph says they are related.
    fn linked(&self, id: &NodeId) -> HashSet<NodeId> {
        let mut out = HashSet::new();
        for e in self.incoming.get(id).into_iter().flatten() {
            out.insert(e.source.clone());
        }
        for e in self.outgoing.get(id).into_iter().flatten() {
            out.insert(e.target.clone());
        }
        let mut stack = vec![id];
        let mut seen = HashSet::from([id]);
        while let Some(u) = stack.pop() {
            for e in self.outgoing.get(u).into_iter().flatten() {
                if matches!(
                    e.relation.as_str(),
                    Relation::IMPLEMENTS | Relation::INHERITS
                ) && seen.insert(&e.target)
                {
                    out.insert(e.target.clone());
                    stack.push(&e.target);
                }
            }
        }
        out
    }

    /// Whether `n` is the same sort of thing as the right answers, so a
    /// distractor is not told apart by its kind.
    fn fits(&self, n: &Node, template: QuestionTemplate, expected: &[&Node]) -> bool {
        // An external answer (a library trait) must not stand out as the only one.
        if (n.kind == NodeKind::External) != expected.iter().any(|e| e.kind == NodeKind::External)
            && template == QuestionTemplate::Implements
            || (n.kind == NodeKind::External && template != QuestionTemplate::Implements)
        {
            return false;
        }
        match template {
            QuestionTemplate::DefinedIn => truth::is_file_node(n),
            // An unmatched node (`Unknown`) says nothing about its kind, so it
            // only qualifies as something other nodes implement or inherit.
            QuestionTemplate::Implements => {
                !truth::is_file_node(n)
                    && ((n.kind != NodeKind::Unknown && expected.iter().any(|e| e.kind == n.kind))
                        || self.incoming.get(&n.id).is_some_and(|v| {
                            v.iter().any(|e| {
                                matches!(
                                    e.relation.as_str(),
                                    Relation::IMPLEMENTS | Relation::INHERITS
                                )
                            })
                        }))
            }
            // Something that takes part in calls, so it could be a caller.
            QuestionTemplate::WhoCalls | QuestionTemplate::AffectedByChange => {
                !truth::is_file_node(n)
                    && [&self.incoming, &self.outgoing].iter().any(|m| {
                        m.get(&n.id).is_some_and(|v| {
                            v.iter().any(|e| e.relation.as_str() == Relation::CALLS)
                        })
                    })
            }
        }
    }
}

/// splitmix64: a small seeded generator, so output is the same on every
/// platform and release.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
