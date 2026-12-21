//! FV2 (issue #247): the narration model in `verification/tla/narration/`
//! assumes that when the request running the shared provider call is dropped,
//! a request waiting on the same flight takes the call over, and that the two
//! calls never overlap. These tests check that assumption against the real
//! `Narrator`. No agent, no network.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use cairn_agent::{AgentError, BoxFuture, Detection, Provider, Request, Response, Status};
use cairn_core::{NarrationSlot, SlotKind};
use cairn_narrate::narration::{
    Content, Fallback, FallbackReason, MemoryCache, Narrator, Origin, ReaderLevel, SlotInput,
    SourceSlice,
};
use serde_json::json;
use tokio::sync::Semaphore;

fn input() -> SlotInput {
    SlotInput {
        slot: NarrationSlot {
            kind: SlotKind::Node,
            id: "src_a_run".into(),
        },
        facts: vec!["name: run()".into()],
        sources: vec![SourceSlice::new("src/a.rs", 3, "pub fn run() {\n    step();\n}").unwrap()],
        about: vec!["run()".into()],
        fallback: Fallback {
            signature: Some("pub fn run()".into()),
            doc: None,
        },
    }
}

/// A provider whose calls wait for a permit the test hands out, and which
/// counts calls started and calls running at once.
#[derive(Debug)]
struct Gated {
    gate: Semaphore,
    fail: bool,
    started: AtomicUsize,
    running: Arc<AtomicUsize>,
    most_at_once: Arc<AtomicUsize>,
}

impl Gated {
    fn new(fail: bool) -> Arc<Gated> {
        Arc::new(Gated {
            gate: Semaphore::new(0),
            fail,
            started: AtomicUsize::new(0),
            running: Arc::new(AtomicUsize::new(0)),
            most_at_once: Arc::new(AtomicUsize::new(0)),
        })
    }

    fn started(&self) -> usize {
        self.started.load(Ordering::SeqCst)
    }
}

/// Counts a call as running until its future ends or is dropped.
struct Running(Arc<AtomicUsize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Provider for Gated {
    fn id(&self) -> &'static str {
        "gated"
    }

    fn name(&self) -> &'static str {
        "Gated"
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        Box::pin(async { Detection::new("gated", "Gated", Status::Ready) })
    }

    fn complete(&self, _req: Request) -> BoxFuture<'_, Result<Response, AgentError>> {
        self.started.fetch_add(1, Ordering::SeqCst);
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_at_once.fetch_max(now, Ordering::SeqCst);
        let running = Running(Arc::clone(&self.running));
        Box::pin(async move {
            let _running = running;
            self.gate.acquire().await.unwrap().forget();
            if self.fail {
                return Err(AgentError::Failed {
                    provider: "gated",
                    message: "no".into(),
                });
            }
            Ok(Response::new(
                "gated",
                json!({"sentences": [
                    {"text": "run calls step.", "citations": [{"file": "src/a.rs", "line": 4}]}
                ]}),
            ))
        })
    }
}

/// Waits (real time) until `f` holds, for at most five seconds.
async fn until(mut f: impl FnMut() -> bool) {
    for _ in 0..500 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out");
}

/// Three requests for one key; the one running the call is dropped (its tab
/// closed). Both waiters still get a narration, from a second call that only
/// starts once the first has ended, and a later request hits the cache.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dropped_leader_hands_the_call_to_a_waiter() {
    let p = Gated::new(false);
    let cache = Arc::new(MemoryCache::new());
    let n = Narrator::new(Some(p.clone() as Arc<dyn Provider>), cache.clone());
    let level = ReaderLevel::Intermediate;

    let leader = {
        let n = n.clone();
        tokio::spawn(async move { n.narrate(&input(), level).await })
    };
    until(|| p.started() == 1).await;
    let waiters: Vec<_> = (0..2)
        .map(|_| {
            let n = n.clone();
            tokio::spawn(async move { n.narrate(&input(), level).await })
        })
        .collect();
    // Give the waiters time to read the cache and join the flight.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(p.started(), 1, "the waiters share the leader's call");

    leader.abort();
    assert!(leader.await.unwrap_err().is_cancelled());
    until(|| p.started() == 2).await;
    p.gate.add_permits(1);

    let mut got = Vec::new();
    for w in waiters {
        got.push(
            tokio::time::timeout(Duration::from_secs(5), w)
                .await
                .unwrap()
                .unwrap(),
        );
    }
    assert!(got.iter().all(|c| c.narration().is_some()), "{got:?}");
    assert_eq!(got[0].narration(), got[1].narration());
    assert_eq!(p.started(), 2, "one call per leader, never one per waiter");
    assert_eq!(
        p.most_at_once.load(Ordering::SeqCst),
        1,
        "the second call starts only after the first is dropped"
    );
    assert_eq!(cache.len(), 1);

    let again = n.narrate(&input(), level).await;
    assert!(matches!(
        again,
        Content::Narration {
            origin: Origin::Cache,
            ..
        }
    ));
    assert_eq!(p.started(), 2);
}

/// The waiter that took over is dropped too, and its call fails for the last
/// one: the last request gets its fallback, and the next request asks again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_dropped_leaders_then_a_failure_still_end_every_request() {
    let p = Gated::new(true);
    let n = Narrator::new(
        Some(p.clone() as Arc<dyn Provider>),
        Arc::new(MemoryCache::new()),
    );
    let level = ReaderLevel::Expert;
    let spawn = || {
        let n = n.clone();
        tokio::spawn(async move { n.narrate(&input(), level).await })
    };

    let first = spawn();
    until(|| p.started() == 1).await;
    let second = spawn();
    tokio::time::sleep(Duration::from_millis(100)).await;
    first.abort();
    until(|| p.started() == 2).await;
    let third = spawn();
    tokio::time::sleep(Duration::from_millis(100)).await;
    second.abort();
    until(|| p.started() == 3).await;
    p.gate.add_permits(1);

    let last = tokio::time::timeout(Duration::from_secs(5), third)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        last,
        Content::Fallback {
            reason: FallbackReason::AgentFailed { .. },
            ..
        }
    ));
    assert_eq!(p.most_at_once.load(Ordering::SeqCst), 1);

    // The failed flight is gone: a new request calls the provider again.
    p.gate.add_permits(1);
    n.narrate(&input(), level).await;
    assert_eq!(p.started(), 4);
}
