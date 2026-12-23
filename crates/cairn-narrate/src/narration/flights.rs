//! The bookkeeping of single-flight: which flight a request for a key joins,
//! and when a flight leaves the map. [`Narrator`](super::Narrator) keeps one
//! [`Flights`] of `tokio::sync::OnceCell`s; a request joins a flight, awaits
//! the cell, and leaves when its `FlightGuard` drops, however it ends.
//!
//! Nothing here awaits or needs a runtime, so the interleaving tests of FV6
//! (`tests/single_flight_interleavings.rs`) run this code under loom and
//! shuttle, with a stand-in for the cell. Its `Mutex` and `Arc` come from
//! [`super::sync`]. It is public only in those builds (`--cfg cairn_loom`,
//! `--cfg shuttle`), since an integration test sees only the public API.

use std::collections::HashMap;
use std::hash::Hash;

use super::sync::{Arc, Mutex};

/// A flight's cell: whether its value is set.
pub trait Settled {
    /// Whether the flight has its answer.
    fn settled(&self) -> bool;
}

impl<T> Settled for tokio::sync::OnceCell<T> {
    fn settled(&self) -> bool {
        self.initialized()
    }
}

/// The flights in progress, one per key.
#[derive(Debug)]
pub struct Flights<K, C> {
    map: Mutex<HashMap<K, Arc<C>>>,
}

impl<K: Eq + Hash + Clone, C: Default + Settled> Default for Flights<K, C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash + Clone, C: Default + Settled> Flights<K, C> {
    /// No flight.
    pub fn new() -> Self {
        Flights {
            map: Mutex::new(HashMap::new()),
        }
    }

    /// The flight for `key`, joined or started: the request's own clone of
    /// its cell. Hand it back to [`Flights::leave`] when the request ends.
    pub fn join(&self, key: &K) -> Arc<C> {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(key.clone())
            .or_insert_with(|| Arc::new(C::default()))
            .clone()
    }

    /// The request that joined `cell` for `key` leaves it. When the last
    /// request leaves, or the answer is in, the flight is removed, so a later
    /// request reads the cache or starts afresh.
    pub fn leave(&self, key: &K, cell: Arc<C>) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let ours = map.get(key).is_some_and(|c| Arc::ptr_eq(c, &cell));
        let done = cell.settled();
        // Every clone is made and dropped under this lock, so once ours is
        // gone a count of one means only the map still holds the flight.
        drop(cell);
        if ours && (done || map.get(key).is_some_and(|c| Arc::strong_count(c) == 1)) {
            map.remove(key);
        }
    }

    /// How many flights are in the map.
    #[cfg(any(test, cairn_loom, shuttle))]
    pub fn len(&self) -> usize {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Whether the map holds no flight.
    #[cfg(any(cairn_loom, shuttle))]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
