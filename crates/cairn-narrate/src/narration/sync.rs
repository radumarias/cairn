//! The `Mutex` and `Arc` of the single-flight bookkeeping ([`super::flights`]).
//!
//! A normal build uses `std`'s. The interleaving tests of FV6
//! (`tests/single_flight_interleavings.rs`) build with `--cfg cairn_loom`, which
//! swaps in loom's, or `--cfg shuttle`, which swaps in shuttle's, so the
//! checker sees, and reorders, every lock and every reference count change of
//! the real code. The cfg is `cairn_loom` rather than `loom` because tokio
//! reads `loom` too, and then leaves out `tokio::process` and `tokio::net`.

#[cfg(all(cairn_loom, not(shuttle)))]
pub(crate) use loom::sync::{Arc, Mutex};

// shuttle schedules its own `Mutex`; its `Arc` is `std`'s.
#[cfg(all(shuttle, not(cairn_loom)))]
pub(crate) use shuttle::sync::{Arc, Mutex};

#[cfg(not(any(cairn_loom, shuttle)))]
pub(crate) use std::sync::{Arc, Mutex};

#[cfg(all(cairn_loom, shuttle))]
compile_error!("build with one of `--cfg cairn_loom` and `--cfg shuttle`, not both");
