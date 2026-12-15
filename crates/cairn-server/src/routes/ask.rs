//! `askQuestion` and `searchSemantic`: the two endpoints where an agent reads
//! a part of the graph that Cairn chose.
//!
//! The retrieval and the candidate search are Cairn's own and run before any
//! agent is asked, on a blocking thread (a `Context` is not `Sync`). The agent
//! only answers from what was retrieved, or reorders what was found. Without
//! an agent the retrieval (or the candidates) is still the answer (R4).

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use cairn_agent::Task;
use cairn_core::api::Subgraph;
use cairn_core::{Error, Narration, Node, NodeKind};
use cairn_graph::query::search;
use cairn_narrate::ask::{AskOptions, Asker, Budget, CannotTell, Outcome, retrieve};
use cairn_narrate::narration::{Context, RepoFiles};
use cairn_narrate::rerank::{candidates, rerank};
use serde::{Deserialize, Serialize};

use super::agents::provider;
use super::paths::Body;
use crate::error::ApiResult;
use crate::state::AppState;

/// Most characters of a question; `retrieve` cuts it too.
const MAX_QUESTION: usize = 2000;

/// The most nodes a semantic search returns.
const MAX_LIMIT: usize = 40;

/// The routes, relative to the token.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/ask", post(ask_question))
        .route("/api/search/semantic", post(search_semantic))
}

fn internal(e: impl ToString) -> Error {
    Error::Internal(e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    question: String,
}

#[derive(Serialize)]
struct Answer {
    answer: Option<Narration>,
    outcome: &'static str,
    subgraph: Subgraph,
}

/// The wire name of what came of a question.
fn outcome_name(o: &Outcome) -> &'static str {
    match o {
        Outcome::Answered { .. } => "answered",
        Outcome::NoAgent => "no_agent",
        Outcome::CannotTell(CannotTell::NothingRetrieved) => "nothing_retrieved",
        Outcome::CannotTell(CannotTell::NoSource) => "no_source",
        Outcome::CannotTell(CannotTell::NotInGraph { .. }) => "not_in_graph",
        Outcome::NoCitedSentence { .. } => "no_cited_sentence",
        _ => "agent_failed",
    }
}

async fn ask_question(State(state): State<AppState>, Body(q): Body<Question>) -> ApiResult<Answer> {
    let question = q.question.trim().to_owned();
    if question.is_empty() || question.chars().count() > MAX_QUESTION {
        return Err(Error::InvalidRequest(format!(
            "the question must be 1 to {MAX_QUESTION} characters"
        ))
        .into());
    }
    let snap = state.snapshot();
    let root = state.repo_root().to_owned();
    let retrieval = {
        tokio::task::spawn_blocking(move || {
            let nodes = |id: &cairn_core::NodeId| snap.node(id).cloned();
            let source = RepoFiles::new(snap.roots().clone());
            let cx = Context {
                graph: snap.graph(),
                nodes: &nodes,
                areas: &snap.areas().areas,
                source: &source,
            };
            retrieve(&cx, &question, &Budget::default())
        })
        .await
        .map_err(internal)?
    };
    // Detecting an agent spawns its CLI: skip it when nothing could be asked.
    let provider = if retrieval.slices.is_empty() {
        None
    } else {
        provider(&root).await
    };
    let choice = provider
        .as_ref()
        .map(|p| state.choice(p.id(), Task::Other))
        .unwrap_or_default();
    let asker = Asker::with_options(
        provider,
        AskOptions {
            repos: state.analysed_dirs(),
            model: choice.model,
            effort: choice.effort,
            ..AskOptions::default()
        },
    );
    let outcome = asker.answer(&retrieval).await;
    Ok(Json(Answer {
        answer: outcome.narration().cloned(),
        outcome: outcome_name(&outcome),
        subgraph: retrieval.subgraph,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SemanticQuery {
    q: String,
    kind: Option<NodeKind>,
    limit: Option<usize>,
}

#[derive(Serialize)]
struct SemanticResults {
    nodes: Vec<Node>,
    ranked: usize,
}

async fn search_semantic(
    State(state): State<AppState>,
    Body(req): Body<SemanticQuery>,
) -> ApiResult<SemanticResults> {
    let q = req.q.trim().to_owned();
    if q.is_empty() || q.chars().count() > MAX_QUESTION {
        return Err(
            Error::InvalidRequest(format!("q must be 1 to {MAX_QUESTION} characters")).into(),
        );
    }
    let limit = req.limit.unwrap_or(20);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(Error::InvalidRequest(format!("limit must be 1 to {MAX_LIMIT}")).into());
    }
    let snap = state.snapshot();
    // Kinds are known only on the enriched nodes, so the filter looks at those.
    // `candidates` is capped across all kinds: when a kind is asked for and
    // too few candidates have it, Cairn's own search over the whole graph adds
    // the rest, as `searchNodes` does.
    let found: Vec<Node> = {
        let (q, kind) = (q.clone(), req.kind);
        tokio::task::spawn_blocking(move || {
            let of_kind =
                |n: &Node| kind.is_none_or(|k| snap.node(&n.id).map_or(n.kind, |e| e.kind) == k);
            let mut found: Vec<Node> = candidates(snap.graph(), &q)
                .into_iter()
                .filter(|n| of_kind(n))
                .map(|n| snap.lift(n.clone()))
                .collect();
            if kind.is_some() && found.len() < limit {
                let all = search(snap.graph(), &q, None, snap.graph().node_count().max(1));
                for n in all.nodes.into_iter().filter(|n| of_kind(n)) {
                    if found.len() >= MAX_LIMIT {
                        break;
                    }
                    if !found.iter().any(|f| f.id == n.id) {
                        found.push(snap.lift(n));
                    }
                }
            }
            found
        })
        .await
        .map_err(internal)?
    };
    let refs: Vec<&Node> = found.iter().collect();
    let ranked = match provider(state.repo_root()).await {
        Some(agent) => rerank(agent.as_ref(), &q, &refs).await.ok(),
        None => None,
    };
    let (nodes, count) = match ranked {
        Some(r) => {
            let by_id: std::collections::HashMap<_, _> = found.iter().map(|n| (&n.id, n)).collect();
            let nodes = r
                .ids
                .iter()
                .filter_map(|id| by_id.get(id).map(|n| (*n).clone()))
                .collect::<Vec<_>>();
            (nodes, r.ranked)
        }
        None => (found.clone(), 0),
    };
    Ok(Json(SemanticResults {
        nodes: nodes.into_iter().take(limit).collect(),
        ranked: count.min(limit),
    }))
}
