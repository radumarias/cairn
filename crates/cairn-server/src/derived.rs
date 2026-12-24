//! What is worked out from a snapshot: built once, kept while the snapshot
//! lives, and built ahead of the first request.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use cairn_core::api::Event;
use tokio::sync::broadcast::error::RecvError;

use crate::state::{AppState, Snapshot};

/// A value for each of the snapshots seen lately, with a key for what else it
/// is made from. It keeps no snapshot alive.
pub(crate) struct Derived<K, V>(Mutex<Vec<Entry<K, V>>>);

struct Entry<K, V> {
    snap: Weak<Snapshot>,
    key: K,
    value: Arc<V>,
}

impl<K: PartialEq, V> Derived<K, V> {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// The value of `snap` for `key`, built when there is none or when it was
    /// built for another key.
    pub(crate) fn get(&self, snap: &Arc<Snapshot>, key: K, build: impl FnOnce() -> V) -> Arc<V> {
        // The lock is held across the build, so requests that arrive together
        // build once.
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        seen.retain(|e| e.snap.strong_count() > 0);
        let at = seen
            .iter()
            .position(|e| e.snap.as_ptr() == Arc::as_ptr(snap));
        if let Some(at) = at {
            if seen[at].key == key {
                return Arc::clone(&seen[at].value);
            }
            seen.swap_remove(at);
        }
        let value = Arc::new(build());
        seen.push(Entry {
            snap: Arc::downgrade(snap),
            key,
            value: Arc::clone(&value),
        });
        value
    }
}

/// Runs `build` now and again after each `graph_updated`, so that the first
/// request finds its work done. The task lives as long as the runtime (the
/// state it holds owns the event channel), so call it once per server. A save
/// during a build does not stop it: the new snapshot is built when it ends.
pub(crate) fn warm<F, Fut>(state: &AppState, build: F)
where
    F: Fn(AppState) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    let state = state.clone();
    let mut events = state.events().subscribe();
    tokio::spawn(async move {
        loop {
            build(state.clone()).await;
            loop {
                match events.recv().await {
                    Ok(Event::GraphUpdated { .. }) | Err(RecvError::Lagged(_)) => break,
                    Ok(_) => {}
                    Err(RecvError::Closed) => return,
                }
            }
        }
    });
}
