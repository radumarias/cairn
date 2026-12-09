//! The grader: answer ids in, verdict and justifying edges out.

use std::collections::BTreeSet;

use cairn_core::{Checkpoint, Confidence, Edge, NodeId};

/// The result of grading one answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    /// The answer is exactly the expected set.
    pub correct: bool,
    /// Expected nodes the answer left out, in id order.
    pub missed: Vec<NodeId>,
    /// Nodes in the answer that are not expected, in id order.
    pub wrong: Vec<NodeId>,
    /// The graph edges that justify the expected set, with their confidence
    /// and score.
    pub edges: Vec<Edge>,
    /// The weakest confidence among `edges` and the lowest score at that level, to show with
    /// the answer. `None` when there are no edges.
    pub confidence: Option<(Confidence, Option<f64>)>,
}

/// Grades `answer` against `checkpoint`. The order of the answer and repeated
/// ids do not matter.
pub fn grade(checkpoint: &Checkpoint, answer: &[NodeId]) -> Verdict {
    let given: BTreeSet<&NodeId> = answer.iter().collect();
    let want: BTreeSet<&NodeId> = checkpoint.expected.iter().collect();
    let missed: Vec<NodeId> = want.difference(&given).map(|n| (*n).clone()).collect();
    let wrong: Vec<NodeId> = given.difference(&want).map(|n| (*n).clone()).collect();
    Verdict {
        correct: missed.is_empty() && wrong.is_empty(),
        missed,
        wrong,
        edges: checkpoint.edges.clone(),
        confidence: weakest_confidence(&checkpoint.edges),
    }
}

/// The weakest confidence among `edges` and the lowest score among the edges at
/// that confidence that have one, or `None` for no edges. An `INFERRED` answer shows both, for example
/// "inferred, 0.85".
pub fn weakest_confidence(edges: &[Edge]) -> Option<(Confidence, Option<f64>)> {
    let weakest = edges.iter().map(|e| e.confidence).min()?;
    let score = edges
        .iter()
        .filter(|e| e.confidence == weakest)
        .filter_map(|e| e.score)
        .min_by(f64::total_cmp);
    Some((weakest, score))
}
