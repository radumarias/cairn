//! FV6 (#251): the single-flight bookkeeping of narration under many thread
//! orderings, with the safety properties of the TLA+ model in
//! `verification/tla/narration/` (FV2) as assertions.
//!
//! The code under test is the real `narration::flights::Flights`, the
//! `join` and `leave` that `Narrator::outcome` and `FlightGuard::drop` call,
//! built with loom's or shuttle's `Mutex` and `Arc` (`narration/sync.rs`).
//! What stands in for the rest:
//!
//! - `Cell` stands for `tokio::sync::OnceCell<Outcome>`, which needs a tokio
//!   runtime that neither checker runs: one initialiser at a time (its
//!   permit), a value once set, and `initialized()` as a flag. A dropped
//!   initialiser leaves the cell empty for the next waiter. That contract of
//!   tokio's is checked on the real `Narrator` by `fv_FV2_cancelled_leader.rs`.
//! - "The agent call" is the span between taking the permit of an empty cell
//!   and setting it; `calling` counts the calls running per key.
//! - A request is cancelled (its future dropped) during its own call, or while
//!   it waits for the permit. Either way it leaves the flight, as the guard's
//!   drop does.
//!
//! Run with one of:
//!
//! ```text
//! RUSTFLAGS="--cfg cairn_loom" cargo test -p cairn-narrate --test single_flight_interleavings --release
//! RUSTFLAGS="--cfg shuttle" cargo test -p cairn-narrate --test single_flight_interleavings --release
//! ```
//!
//! A normal build compiles this file to nothing. loom tries every ordering
//! (up to `LOOM_MAX_PREEMPTIONS`, if set); shuttle tries random and PCT
//! orderings, `CAIRN_SHUTTLE_ITERATIONS` of each (default 100,000), and prints
//! the schedule of a failure so it can be replayed.
#![cfg(any(cairn_loom, shuttle))]

use cairn_narrate::narration::flights::{Flights, Settled};

#[cfg(cairn_loom)]
use loom::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    sync::{Arc, Mutex},
    thread,
};
#[cfg(shuttle)]
use shuttle::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    sync::{Arc, Mutex},
    thread,
};

/// The narration a call for `key` writes; a request for another key never
/// gets it (`OwnKey`).
fn answer(key: u8) -> u32 {
    100 + u32::from(key)
}

/// Stands for the flight's `tokio::sync::OnceCell`: `value`'s lock is the
/// permit, held by the one initialiser; `set` is `initialized()`.
#[derive(Debug)]
struct Cell {
    value: Mutex<Option<u32>>,
    set: AtomicBool,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            value: Mutex::new(None),
            set: AtomicBool::new(false),
        }
    }
}

impl Settled for Cell {
    fn settled(&self) -> bool {
        self.set.load(Ordering::SeqCst)
    }
}

/// How a request ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Waits for the answer.
    Waits,
    /// Dropped during its own agent call, if it is the one that runs it;
    /// otherwise it gets the answer.
    DroppedInCall,
    /// Dropped while it waits for the permit (before it ever gets a turn).
    DroppedWaiting,
}

/// The shared state of one run: the real bookkeeping, and the ghost state
/// the assertions read.
#[derive(Debug)]
struct World {
    flights: Flights<u8, Cell>,
    /// Agent calls running now, per key (`SingleCall`).
    calling: [AtomicUsize; 2],
    /// Agent calls made, per key.
    calls: [AtomicUsize; 2],
    /// The cells requests hold now, with their keys (`OneLiveFlight`).
    held: Mutex<Vec<(u8, Arc<Cell>)>>,
}

impl World {
    fn new() -> World {
        World {
            flights: Flights::new(),
            calling: [AtomicUsize::new(0), AtomicUsize::new(0)],
            calls: [AtomicUsize::new(0), AtomicUsize::new(0)],
            held: Mutex::new(Vec::new()),
        }
    }

    /// `get_or_init` on `cell`, with the agent call as initialiser.
    fn get_or_init(&self, key: u8, cell: &Cell, dropped: bool) -> Option<u32> {
        let mut value = cell.value.lock().unwrap();
        if let Some(v) = *value {
            return Some(v);
        }
        let k = usize::from(key);
        let now = self.calling[k].fetch_add(1, Ordering::SeqCst) + 1;
        assert_eq!(now, 1, "SingleCall: two agent calls for key {key} at once");
        self.calls[k].fetch_add(1, Ordering::SeqCst);
        self.calling[k].fetch_sub(1, Ordering::SeqCst);
        if dropped {
            // The call future is dropped (the call ends), then the permit.
            return None;
        }
        *value = Some(answer(key));
        cell.set.store(true, Ordering::SeqCst);
        Some(answer(key))
    }

    /// One request, as `Narrator::outcome` makes it once the cache missed.
    fn request(&self, key: u8, kind: Kind) -> Option<u32> {
        let cell = self.flights.join(&key);
        {
            let mut held = self.held.lock().unwrap();
            for (k, other) in held.iter() {
                assert!(
                    *k != key || Arc::ptr_eq(other, &cell) || other.settled() || cell.settled(),
                    "OneLiveFlight: two unfinished flights for key {key} are held at once"
                );
            }
            held.push((key, Arc::clone(&cell)));
        }
        let out = match kind {
            Kind::Waits => self.get_or_init(key, &cell, false),
            Kind::DroppedInCall => self.get_or_init(key, &cell, true),
            Kind::DroppedWaiting => None,
        };
        {
            let mut held = self.held.lock().unwrap();
            let i = held
                .iter()
                .position(|(_, c)| Arc::ptr_eq(c, &cell))
                .expect("this request's cell is held");
            held.swap_remove(i);
        }
        // `FlightGuard::drop`.
        self.flights.leave(&key, cell);
        out
    }
}

/// Runs one request per entry of `requests` on its own thread and checks
/// what holds once all have ended.
fn scenario(requests: &'static [(u8, Kind)]) {
    let world = Arc::new(World::new());
    let threads: Vec<_> = requests
        .iter()
        .map(|&(key, kind)| {
            let world = Arc::clone(&world);
            thread::spawn(move || (key, kind, world.request(key, kind)))
        })
        .collect();
    for t in threads {
        let (key, kind, out) = t.join().unwrap();
        match (kind, out) {
            (_, Some(v)) => assert_eq!(v, answer(key), "OwnKey: key {key} got {v}"),
            (Kind::Waits, None) => {
                panic!("EveryRequestEnds: a waiting request for key {key} got no answer")
            }
            (Kind::DroppedInCall | Kind::DroppedWaiting, None) => {}
        }
    }
    // Every request has left: a flight still in the map would be stranded,
    // and the next request would get its stale cell (`NoStrandedFlight`,
    // `FinishedFlightLeaves`).
    assert!(
        world.flights.is_empty(),
        "NoStrandedFlight: {} flight(s) left in the map after every request ended",
        world.flights.len()
    );
    assert!(world.held.lock().unwrap().is_empty());
    for (key, _) in requests {
        let k = usize::from(*key);
        assert_eq!(world.calling[k].load(Ordering::SeqCst), 0);
        if requests.iter().any(|r| r == &(*key, Kind::Waits)) {
            assert!(world.calls[k].load(Ordering::SeqCst) >= 1);
        }
    }
}

/// Three requests for one key, one of them dropped during its call: a waiter
/// takes over, the calls never overlap.
const DROPPED_LEADER: &[(u8, Kind)] =
    &[(0, Kind::DroppedInCall), (0, Kind::Waits), (0, Kind::Waits)];

/// A waiter dropped while another request calls the agent must not remove
/// the flight under it (the `no_count` mutant of FV2).
const DROPPED_WAITER: &[(u8, Kind)] = &[
    (0, Kind::DroppedInCall),
    (0, Kind::DroppedWaiting),
    (0, Kind::Waits),
];

/// Two dropped leaders in a row, then one that waits.
const TWO_DROPPED: &[(u8, Kind)] = &[
    (0, Kind::DroppedInCall),
    (0, Kind::DroppedInCall),
    (0, Kind::Waits),
];

/// Four requests for one key: a late guard of a finished, removed flight
/// must not remove the newer flight (the `no_ptr_eq` mutant of FV2 needs
/// four to show a second call).
const FOUR: &[(u8, Kind)] = &[
    (0, Kind::Waits),
    (0, Kind::Waits),
    (0, Kind::DroppedInCall),
    (0, Kind::Waits),
];

/// Two keys of one slot: each request gets its own key's narration.
const TWO_KEYS: &[(u8, Kind)] = &[
    (0, Kind::DroppedInCall),
    (0, Kind::Waits),
    (1, Kind::DroppedWaiting),
    (1, Kind::Waits),
];

#[cfg(cairn_loom)]
mod under_loom {
    use super::*;

    /// Every ordering with up to `preemptions` preemptions (a thread
    /// switch where the running thread could have gone on);
    /// `LOOM_MAX_PREEMPTIONS` sets another bound.
    fn model(requests: &'static [(u8, Kind)], preemptions: usize) {
        let mut builder = loom::model::Builder::new();
        if builder.preemption_bound.is_none() {
            builder.preemption_bound = Some(preemptions);
        }
        builder.check(move || scenario(requests));
    }

    #[test]
    fn three_requests_one_key_dropped_leader() {
        model(DROPPED_LEADER, 3);
    }

    #[test]
    fn dropped_waiter_beside_a_running_call() {
        model(DROPPED_WAITER, 3);
    }

    #[test]
    fn two_dropped_leaders_in_a_row() {
        model(TWO_DROPPED, 3);
    }

    #[test]
    fn four_requests_one_key() {
        model(FOUR, 2);
    }

    #[test]
    fn two_keys_of_one_slot() {
        model(TWO_KEYS, 2);
    }
}

#[cfg(shuttle)]
mod under_shuttle {
    use super::*;

    fn iterations() -> usize {
        std::env::var("CAIRN_SHUTTLE_ITERATIONS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(100_000)
    }

    fn check(requests: &'static [(u8, Kind)]) {
        shuttle::check_random(move || scenario(requests), iterations());
        shuttle::check_pct(move || scenario(requests), iterations(), 3);
    }

    #[test]
    fn three_requests_one_key_dropped_leader() {
        check(DROPPED_LEADER);
    }

    #[test]
    fn dropped_waiter_beside_a_running_call() {
        check(DROPPED_WAITER);
    }

    #[test]
    fn two_dropped_leaders_in_a_row() {
        check(TWO_DROPPED);
    }

    #[test]
    fn four_requests_one_key() {
        check(FOUR);
    }

    #[test]
    fn two_keys_of_one_slot() {
        check(TWO_KEYS);
    }
}
