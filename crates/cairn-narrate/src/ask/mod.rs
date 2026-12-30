//! Ask: a conversation about the code, each reply written from a retrieved
//! piece of the graph, with citations the UI can follow.
//!
//! 1. [`retrieve`] finds the part of the graph that bears on the question
//!    and the source shown to the model, within a [`Budget`]. It needs no
//!    agent (R4) and is synchronous, so a server can run it and hold only the
//!    owned [`Retrieval`] across an await. The caller sends the conversation
//!    along; nothing is kept between two questions.
//! 2. [`Asker::answer`] asks the provider, if there is one. A sentence of its
//!    reply may cite nothing (a greeting, general knowledge, what could not be
//!    found), and the client shows which ones do not. A sentence with a
//!    citation outside the retrieval's slices is dropped, as in narration.
//!    Every slice belongs to a node of the subgraph, so a reply cites only
//!    retrieved nodes; [`Retrieval::node_at`] names the node a citation
//!    points at.
//! 3. The [`Outcome`] says what came of it: a reply, "the code does not tell"
//!    in the agent's words, no agent, or why the agent's reply was not kept.
//!    It never fails.
//! 4. [`AnswerBody`] is the `Answer` body of `askQuestion` in
//!    `api/openapi.yaml`. It always holds a [`Reply`]: where the agent gave
//!    none, Cairn says why and what the graph knows.
//!
//! Sentences are plain text. A client must never render them as HTML.

mod prompt;
mod retrieve;
mod say;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cairn_agent::{AgentError, DEFAULT_TIMEOUT, Effort, Provider, Request};
use cairn_core::api::Subgraph;
use cairn_core::{NodeId, Sentence};
use serde::Serialize;
use serde_json::Value;

use crate::narration::cite::{DropReason, clean_cut, sentence};

pub use prompt::{
    ANSWERED, CANNOT_TELL, MAX_SENTENCES, PROMPT_VERSION, schema, system_prompt, user_prompt,
};
pub use retrieve::{
    BYTES_PER_TOKEN, Basis, Budget, MAX_QUESTION_CHARS, MAX_REPLY_CHARS, MAX_TURNS, Question,
    Retrieval, RetrievedSlice, Turn, retrieve,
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

/// Who wrote a [`Reply`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// The developer's local agent.
    Agent,
    /// Cairn itself, from the graph alone.
    Cairn,
}

/// What is said back to the reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reply {
    /// Who wrote it.
    pub author: Author,
    /// The paragraphs. Never empty.
    pub paragraphs: Vec<Paragraph>,
}

/// A paragraph of a [`Reply`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Paragraph {
    /// The sentences. Never empty. Unlike in a narration, one may cite nothing.
    pub sentences: Vec<Sentence>,
}

impl Reply {
    /// An agent's reply of one sentence, `text`, that cites nothing.
    pub fn plain(text: String) -> Self {
        let citations = Vec::new();
        Reply {
            author: Author::Agent,
            paragraphs: vec![Paragraph {
                sentences: vec![Sentence { text, citations }],
            }],
        }
    }

    /// The sentences of every paragraph, in reading order.
    pub fn sentences(&self) -> impl Iterator<Item = &Sentence> {
        self.paragraphs.iter().flat_map(|p| &p.sentences)
    }
}

/// Why there is no answer although nothing went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CannotTell {
    /// Nothing in the graph matched the question, and there is no agent to
    /// make sense of it; or the graph holds nothing to ask about.
    NothingRetrieved,
    /// Nodes matched, but none has source that could be read (external
    /// names, or files gone since the graph was built); no agent was asked.
    NoSource,
    /// The agent read the retrieved code and said it does not hold the
    /// answer.
    NotInGraph {
        /// Provider id.
        provider: String,
        /// What it said about that, if anything.
        reply: Option<Reply>,
    },
}

/// What came of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The agent's reply. Every citation in it is of a slice of the retrieval.
    Answered {
        /// The reply.
        reply: Reply,
        /// Provider id.
        provider: String,
    },
    /// The retrieved part of the graph does not hold the answer.
    CannotTell(CannotTell),
    /// No provider is configured or ready, and the retrieval has source an
    /// agent could have answered from. The retrieval is all there is.
    NoAgent,
    /// The provider call failed.
    AgentFailed {
        /// Provider id.
        provider: String,
        /// What went wrong, for the reader: the end of a sentence that starts
        /// with "Your agent could not answer".
        reason: String,
    },
    /// The provider answered, but no sentence was left to show.
    NoCitedSentence {
        /// Provider id.
        provider: String,
    },
}

impl Outcome {
    /// The agent's reply, if there is one.
    pub fn reply(&self) -> Option<&Reply> {
        match self {
            Outcome::Answered { reply, .. } => Some(reply),
            Outcome::CannotTell(CannotTell::NotInGraph { reply, .. }) => reply.as_ref(),
            _ => None,
        }
    }

    /// The `AnswerOutcome` of `api/openapi.yaml`.
    pub fn name(&self) -> &'static str {
        match self {
            Outcome::Answered { .. } => "answered",
            Outcome::NoAgent => "no_agent",
            Outcome::CannotTell(CannotTell::NothingRetrieved) => "nothing_retrieved",
            Outcome::CannotTell(CannotTell::NoSource) => "no_source",
            Outcome::CannotTell(CannotTell::NotInGraph { .. }) => "not_in_graph",
            Outcome::NoCitedSentence { .. } => "no_cited_sentence",
            Outcome::AgentFailed { .. } => "agent_failed",
        }
    }
}

/// The `Answer` body of `askQuestion`: the reply, what came of the question,
/// and the retrieved subgraph.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnswerBody {
    /// The agent's reply, or Cairn's own where the agent gave none.
    pub reply: Reply,
    /// [`Outcome::name`].
    pub outcome: &'static str,
    /// The nodes the agent's reply cites, in reading order. Empty where Cairn
    /// wrote it.
    pub cited: Vec<NodeId>,
    /// The part of the graph retrieved for the question.
    pub subgraph: Subgraph,
}

impl AnswerBody {
    /// The body for `retrieval` and what came of it.
    pub fn new(retrieval: &Retrieval, outcome: &Outcome) -> Self {
        let mut cited: Vec<NodeId> = Vec::new();
        let sentences = outcome.reply().into_iter().flat_map(Reply::sentences);
        for n in sentences
            .flat_map(|s| &s.citations)
            .filter_map(|c| retrieval.node_at(c))
        {
            if !cited.contains(&n.id) {
                cited.push(n.id.clone());
            }
        }
        AnswerBody {
            reply: outcome
                .reply()
                .cloned()
                .unwrap_or_else(|| say::reply(retrieval, outcome)),
            outcome: outcome.name(),
            cited,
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
            return match retrieval.basis {
                Basis::Outside => Outcome::CannotTell(CannotTell::NoSource),
                Basis::Overview => Outcome::CannotTell(CannotTell::NothingRetrieved),
                _ => Outcome::NoAgent,
            };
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
                    reason: reason(&e),
                };
            }
        };
        let id = provider.id().to_owned();
        let outcome = judge(&output, retrieval, id);
        if let Some(r) = outcome.reply() {
            r.sentences().for_each(&mut on_sentence);
        }
        outcome
    }
}

/// Why `e` happened, for the reader. A CLI's own words are kept only where
/// they say when a limit resets: others can name a directory of this machine.
fn reason(e: &AgentError) -> String {
    match e {
        AgentError::NotInstalled { .. } | AgentError::NotImplemented { .. } => {
            "it is not installed".to_owned()
        }
        AgentError::NotSignedIn { .. } => "it is not signed in".to_owned(),
        AgentError::LimitReached { message, .. } => {
            format!(
                "your plan reached a usage limit ({})",
                clean_cut(message, 200)
            )
        }
        AgentError::Timeout { after, .. } => {
            format!("it took longer than {} seconds", after.as_secs())
        }
        AgentError::InputTooLarge { .. } => {
            "the question and its code are more than it accepts".to_owned()
        }
        AgentError::BadOutput { .. } => "it replied in a form Cairn cannot read".to_owned(),
        _ => "the call failed".to_owned(),
    }
}

/// What the agent's `output` comes to. With no verdict it is an answer.
fn judge(output: &Value, retrieval: &Retrieval, provider: String) -> Outcome {
    let (reply, dropped) = read(output, retrieval);
    if output.get("verdict").and_then(Value::as_str) == Some(CANNOT_TELL) {
        return Outcome::CannotTell(CannotTell::NotInGraph { provider, reply });
    }
    match reply {
        // "Good question." is no answer when all it said about the code is gone.
        Some(reply) if !dropped || reply.sentences().any(|s| !s.citations.is_empty()) => {
            Outcome::Answered { reply, provider }
        }
        _ => Outcome::NoCitedSentence { provider },
    }
}

/// The sentences of `output` that can be shown, in paragraphs, or `None` when
/// there is none; and whether one with a citation was dropped.
fn read(output: &Value, retrieval: &Retrieval) -> (Option<Reply>, bool) {
    let sources = retrieval.sources();
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    // A dropped sentence that opened a paragraph leaves that to the next one.
    let mut opens = true;
    let mut left = MAX_SENTENCES;
    let mut dropped = false;
    let entries = output.get("sentences").and_then(Value::as_array);
    for entry in entries.into_iter().flatten() {
        if left == 0 {
            break;
        }
        opens |= entry.get("new_paragraph").and_then(Value::as_bool) == Some(true);
        let s = match sentence(entry, &sources, true) {
            Ok(s) => s,
            Err(why) => {
                dropped |= matches!(why, DropReason::OutsideSource(_) | DropReason::BadCitation);
                continue;
            }
        };
        match paragraphs.last_mut() {
            Some(p) if !opens => p.sentences.push(s),
            _ => paragraphs.push(Paragraph { sentences: vec![s] }),
        }
        opens = false;
        left -= 1;
    }
    let reply = (!paragraphs.is_empty()).then_some(Reply {
        author: Author::Agent,
        paragraphs,
    });
    (reply, dropped)
}

#[cfg(test)]
mod tests;
