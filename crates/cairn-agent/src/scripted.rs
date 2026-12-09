//! An in-process provider that answers from a script, for tests of crates
//! that use agents (narration, Ask, domains) without spawning anything.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::{AgentError, BoxFuture, Detection, Provider, Request, Response, Status};

/// One scripted answer.
pub type Reply = Result<serde_json::Value, AgentError>;

/// Answers each request with the next scripted reply and records the
/// requests. When the script runs out, requests fail with
/// [`AgentError::Failed`].
#[derive(Debug)]
pub struct ScriptedProvider {
    id: &'static str,
    replies: Mutex<VecDeque<Reply>>,
    requests: Mutex<Vec<Request>>,
}

impl ScriptedProvider {
    /// A ready provider with id `"scripted"` and these replies, in order.
    pub fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
        ScriptedProvider {
            id: "scripted",
            replies: Mutex::new(replies.into_iter().collect()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// Uses `id` as the provider id.
    pub fn with_id(mut self, id: &'static str) -> Self {
        self.id = id;
        self
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<Request> {
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Provider for ScriptedProvider {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &'static str {
        "Scripted"
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        Box::pin(async move { Detection::new(self.id, "Scripted", Status::Ready) })
    }

    fn complete(&self, req: Request) -> BoxFuture<'_, Result<Response, AgentError>> {
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(req);
        let next = self
            .replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front();
        let id = self.id;
        Box::pin(async move {
            match next {
                Some(Ok(output)) => Ok(Response::new(id, output)),
                Some(Err(e)) => Err(e),
                None => Err(AgentError::Failed {
                    provider: id,
                    message: "the script has no more replies".into(),
                }),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn replays_in_order_and_records() {
        let p = ScriptedProvider::new([
            Ok(serde_json::json!({"a": 1})),
            Err(AgentError::Timeout {
                provider: "scripted",
                after: std::time::Duration::from_secs(1),
            }),
        ]);
        let schema = serde_json::json!({"type": "object"});
        let r = p
            .complete(Request::new("one", schema.clone()))
            .await
            .unwrap();
        assert_eq!(r.output, serde_json::json!({"a": 1}));
        assert!(matches!(
            p.complete(Request::new("two", schema.clone())).await,
            Err(AgentError::Timeout { .. })
        ));
        assert!(matches!(
            p.complete(Request::new("three", schema)).await,
            Err(AgentError::Failed { .. })
        ));
        let prompts: Vec<_> = p.requests().into_iter().map(|r| r.prompt).collect();
        assert_eq!(prompts, ["one", "two", "three"]);
        assert_eq!(p.detect().await.status, Status::Ready);
    }
}
