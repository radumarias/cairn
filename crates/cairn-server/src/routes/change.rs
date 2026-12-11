//! `getChangePrep`: what depends on a symbol, which tests cover it and what to
//! read first. All of it comes from the graph; no agent is involved.

use std::collections::HashSet;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use cairn_core::{
    Error, NarrationSlot, Node, NodeId, Path, PathId, PathKind, SlotKind, Step, StepId,
};
use cairn_paths::change::{ChangeInput, Options, prepare};
use cairn_paths::order::{Granularity, LearningOrder};
use serde::{Deserialize, Serialize};

use super::paths::Q;
use crate::error::ApiResult;
use crate::state::AppState;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/change", get(get_change_prep))
}

#[derive(Deserialize)]
struct ChangeQuery {
    id: NodeId,
}

#[derive(Serialize)]
struct ChangePrep {
    target: NodeId,
    affected: Vec<NodeId>,
    tests: Vec<NodeId>,
    reading: Path,
    nodes: Vec<Node>,
}

async fn get_change_prep(
    State(state): State<AppState>,
    Q(q): Q<ChangeQuery>,
) -> ApiResult<ChangePrep> {
    let snap = state.snapshot();
    // `prepare` maps an unknown id to nothing: say so here instead.
    let target = snap
        .node(&q.id)
        .ok_or_else(|| Error::NotFound(format!("node {}", q.id)))?
        .id
        .clone();
    let prep = tokio::task::spawn_blocking(move || {
        let nodes: Vec<Node> = snap
            .graph()
            .nodes()
            .map(|n| snap.node(&n.id).unwrap_or(n).clone())
            .collect();
        let order = LearningOrder::build(snap.graph(), snap.hierarchy(), Granularity::File);
        let prep = prepare(
            snap.graph(),
            &order,
            &nodes,
            &ChangeInput::Symbol(target.clone()),
            &Options::default(),
        );
        let affected: Vec<NodeId> = prep.dependents.iter().map(|d| d.node.clone()).collect();
        let mut tests: Vec<NodeId> = Vec::new();
        for t in &prep.tests {
            if !tests.contains(&t.test) {
                tests.push(t.test.clone());
            }
        }
        let mut steps = Vec::new();
        for (i, item) in prep.reading_list.iter().enumerate() {
            let focus: Vec<NodeId> = if item.changed.is_empty() {
                snap.hierarchy()
                    .get(&item.unit)
                    .and_then(|h| h.node.clone())
                    .into_iter()
                    .collect()
            } else {
                item.changed.clone()
            };
            let Some(first) = focus.first().cloned() else {
                continue;
            };
            let label = item.file.clone().unwrap_or_else(|| item.unit.to_string());
            steps.push(Step {
                id: StepId::new(format!("change/{target}/{i}")),
                title: label,
                focus,
                source: None,
                slot: NarrationSlot {
                    kind: SlotKind::Node,
                    id: first.to_string(),
                },
                checkpoint: None,
                minutes: 1,
                note: None,
            });
        }
        let title = snap
            .node(&target)
            .map_or_else(|| target.to_string(), |n| n.label.clone());
        let reading = Path {
            id: PathId::new(format!("change/{target}")),
            kind: PathKind::Task,
            title: format!("Before changing {title}"),
            steps,
            problems: Vec::new(),
        };
        // Every node named above, once.
        let mut seen = HashSet::new();
        let named: Vec<Node> = std::iter::once(&target)
            .chain(&affected)
            .chain(&tests)
            .chain(reading.steps.iter().flat_map(|s| &s.focus))
            .filter(|id| seen.insert(*id))
            .filter_map(|id| snap.node(id).cloned())
            .collect();
        ChangePrep {
            target,
            affected,
            tests,
            reading,
            nodes: named,
        }
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))?;
    Ok(Json(prep))
}
