//! Ask: a free-form question answered from a retrieved piece of the graph,
//! with citations the UI can follow.
//!
//! 1. [`retrieve`] finds the part of the graph that bears on the question
//!    and the source shown to the model, within a [`Budget`]. It needs no
//!    agent (R4) and is synchronous, so a server can run it and hold only the
//!    owned [`Retrieval`] across an await.
//! 2. [`Asker::answer`] asks the provider, if there is one, and keeps only
//!    the sentences whose every citation is inside the retrieval's slices
//!    (narration's [`validate`](crate::narration::validate)). Every slice
//!    belongs to a node of the subgraph, so an answer cites only retrieved
//!    nodes; [`Retrieval::node_at`] names the node a citation points at.
//! 3. The [`Outcome`] says what came of it: an answer, an explicit "the graph
//!    does not tell", no agent, or why the agent's answer was not kept. It
//!    never fails.
//! 4. [`AnswerBody`] is the `Answer` body of `askQuestion` in
//!    `api/openapi.yaml`.
//!
//! Sentences are plain text. A client must never render them as HTML.

mod prompt;
mod retrieve;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cairn_agent::{DEFAULT_TIMEOUT, Effort, Provider, Request};
use cairn_core::api::Subgraph;
use cairn_core::{Narration, Sentence};
use serde::Serialize;
use serde_json::Value;

use crate::narration::validate;

pub use prompt::{ANSWERED, CANNOT_TELL, PROMPT_VERSION, schema, system_prompt, user_prompt};
pub use retrieve::{
    BYTES_PER_TOKEN, Budget, MAX_QUESTION_CHARS, Retrieval, RetrievedSlice, retrieve,
};

/// How an [`Asker`] asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskOptions {
    /// Language tag of the answer, such as `en`.
    pub language: String,
    /// Model to ask for. `None` keeps the developer's configured model.
    pub model: Option<String>,
    /// Effort to ask for. `None` keeps the developer's configured effort.
    pub effort: Option<Effort>,
    /// Time one provider call may take.
    pub timeout: Duration,
    /// The analysed repositories (one, or every member of a system and the
    /// system's own directory), so the agent runs inside none of them.
    pub repos: Vec<PathBuf>,
}

impl Default for AskOptions {
    fn default() -> Self {
        AskOptions {
            language: "en".to_owned(),
            model: None,
            effort: None,
            timeout: DEFAULT_TIMEOUT,
            repos: Vec::new(),
        }
    }
}

/// Why there is no answer although nothing went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CannotTell {
    /// Nothing in the graph matched the question; no agent was asked.
    NothingRetrieved,
    /// Nodes matched, but none has source that could be read (external
    /// names, or files gone since the graph was built); no agent was asked.
    NoSource,
    /// The agent read the retrieved code and said it does not hold the
    /// answer.
    NotInGraph {
        /// Provider id.
        provider: String,
    },
}

/// What came of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// An answer whose every sentence cites a slice of the retrieval.
    Answered {
        /// The answer.
        narration: Narration,
        /// Provider id.
        provider: String,
    },
    /// The retrieved part of the graph does not hold the answer.
    CannotTell(CannotTell),
    /// No provider is configured or ready, and the retrieval has source an
    /// agent could have answered from. The retrieval is all there is.
    NoAgent,
    /// The provider call failed; the provider's own words.
    AgentFailed {
        /// Provider id.
        provider: String,
        /// What went wrong.
        message: String,
    },
    /// The provider answered, but no sentence had valid citations.
    NoCitedSentence {
        /// Provider id.
        provider: String,
    },
}

impl Outcome {
    /// The answer, if there is one.
    pub fn narration(&self) -> Option<&Narration> {
        match self {
            Outcome::Answered { narration, .. } => Some(narration),
            _ => None,
        }
    }
}

/// The `Answer` body of `askQuestion`: the answer, `null` without one, and
/// the retrieved subgraph.
///
/// The body as the contract has it today cannot say why `answer` is `null`:
/// no agent, the graph does not tell, or a failed call all look the same.
/// [`Outcome`] says which; carrying it to the client needs a field in the
/// `Answer` schema, which is a contract change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnswerBody {
    /// The answer, citing only code inside `subgraph`.
    pub answer: Option<Narration>,
    /// The part of the graph retrieved for the question.
    pub subgraph: Subgraph,
}

impl AnswerBody {
    /// The body for `retrieval` and what came of it.
    pub fn new(retrieval: &Retrieval, outcome: &Outcome) -> Self {
        AnswerBody {
            answer: outcome.narration().cloned(),
            subgraph: retrieval.subgraph.clone(),
        }
    }
}

/// Answers retrieved questions through a local agent. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Asker {
    provider: Option<Arc<dyn Provider>>,
    options: AskOptions,
}

impl Asker {
    /// An asker that uses `provider`; with `None`, every answer is
    /// [`Outcome::NoAgent`].
    pub fn new(provider: Option<Arc<dyn Provider>>) -> Self {
        Self::with_options(provider, AskOptions::default())
    }

    /// As [`Asker::new`], with `options`.
    pub fn with_options(provider: Option<Arc<dyn Provider>>, options: AskOptions) -> Self {
        Asker { provider, options }
    }

    /// The provider, if there is one.
    pub fn provider(&self) -> Option<&Arc<dyn Provider>> {
        self.provider.as_ref()
    }

    /// The answer to the question of `retrieval`, from its slices only.
    pub async fn answer(&self, retrieval: &Retrieval) -> Outcome {
        self.answer_with(retrieval, |_| {}).await
    }

    /// As [`Asker::answer`], calling `on_sentence` with each kept sentence
    /// as soon as it is known, before the outcome is returned. The agent
    /// interface returns whole answers today, so the sentences come together
    /// once the answer is validated; a provider that streams can feed this
    /// one sentence at a time without changing callers.
    pub async fn answer_with<F>(&self, retrieval: &Retrieval, mut on_sentence: F) -> Outcome
    where
        F: FnMut(&Sentence) + Send,
    {
        // What needs no agent is said first, so "no agent" is reported only
        // when an agent would have been asked.
        if retrieval.is_empty() {
            return Outcome::CannotTell(CannotTell::NothingRetrieved);
        }
        if retrieval.slices.is_empty() {
            return Outcome::CannotTell(CannotTell::NoSource);
        }
        let Some(provider) = self.provider.clone() else {
            return Outcome::NoAgent;
        };
        let o = &self.options;
        let mut req = Request::new(user_prompt(retrieval), schema())
            .system(system_prompt(&o.language))
            .timeout(o.timeout);
        if let Some(m) = &o.model {
            req = req.model(m.clone());
        }
        if let Some(e) = o.effort {
            req = req.effort(e);
        }
        req = req.repos(o.repos.iter().cloned());
        let output = match provider.complete(req).await {
            Ok(r) => r.output,
            Err(e) => {
                return Outcome::AgentFailed {
                    provider: e.provider().to_owned(),
                    message: e.to_string(),
                };
            }
        };
        let id = provider.id().to_owned();
        let outcome = judge(&output, retrieval, id);
        if let Some(n) = outcome.narration() {
            n.sentences.iter().for_each(&mut on_sentence);
        }
        outcome
    }
}

/// What the agent's `output` comes to. A `cannot_tell` verdict wins over any
/// sentences sent with it; with no verdict, the sentences decide.
fn judge(output: &Value, retrieval: &Retrieval, provider: String) -> Outcome {
    if output.get("verdict").and_then(Value::as_str) == Some(CANNOT_TELL) {
        return Outcome::CannotTell(CannotTell::NotInGraph { provider });
    }
    match validate(output, &retrieval.sources()).narration {
        Some(narration) => Outcome::Answered {
            narration,
            provider,
        },
        None => Outcome::NoCitedSentence { provider },
    }
}

#[cfg(test)]
mod tests;
