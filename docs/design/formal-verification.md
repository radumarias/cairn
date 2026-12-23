# Formal verification of Cairn's concurrent parts

Epic [#245](https://github.com/radumarias/cairn/issues/245), milestone M5 Verification.

## Where the idea comes from

In 2026 Boris Cherny asked Claude to formally verify the Claude Agent SDK. Claude wrote
the models in Lean and TLA+ (Boris says he doesn't know either language well), and the
results led to 16 pull requests fixing bugs and race conditions. The method doesn't need
a formal-methods specialist anymore. It does still need a person to review the spec,
because a proof covers the model and not the code, and when one agent writes both, the
two can share the same wrong assumption.

Formal models pay off where there are queues, retries, locks and shared state. They add
little to pure transforms, so most of Cairn (the parsers, path generation, the UI) is out
of scope. The exception in enrichment is the parse cache that the incremental rebuild
reuses.

## In scope

| Part | Code | Why it is worth a model |
| --- | --- | --- |
| Live refresh | `crates/cairn-server/src/watch/`, `AppState::replace_snapshot`, the event stream in `crates/cairn-server/src/routes/explorer.rs` | Debounce over an unbounded channel, graphify per member, merge, snapshot swap, a retry set for stale members, broadcast events to tabs that may lag. |
| Narration single-flight | `crates/cairn-narrate/src/narration/` | Concurrent requests share one agent call. A request that started a call can be dropped while others wait on it. Removal from `in_flight` depends on `Arc::strong_count` under a lock, and the SQLite cache has "written last" rows. |
| Agent runner | `crates/cairn-agent/src/runner.rs` | Each binary gets one lock (`call_lock`). A call can end by exit, timeout, I/O error, drop or `kill_running`, and in every case the process group has to be killed and the scratch directory removed. |
| Incremental rebuild | `Snapshot::rebuild` and `rebuild_system` in `crates/cairn-server/src/state.rs`, `Enricher` and `Memo` in `crates/cairn-enrich/src/lib.rs`, `diff` in `watch/mod.rs` | A rebuild reuses the previous snapshot's parse cache: one lock, a cell per key that one thread fills while others wait, and entries dropped after each run. The result must equal a full build (FV4). |

## Two layers

1. **Models.** We use TLA+ (checked with TLC or Apalache) for state machines with
   safety and liveness properties (FV1 to FV3), and Lean 4 for claims about all inputs:
   that the incremental rebuild equals a full build, that `diff` is exact, and that node
   ids in a system don't depend on where a repository is checked out (FV4).
2. **The real code.** Kani proves small pure functions exactly as written, for bounded
   inputs (FV5). Loom, shuttle and seeded paused-time tests run the concurrent code
   under many interleavings and assert the properties the models checked (FV6). This
   layer closes the gap between the model and the code.

FV7 runs everything in a separate `verify` workflow, and FV8 is the gate.

## How each tool checks the code

There are three different mechanisms. The TLA+ and Lean models are written by hand
beside the code and never touch it. Kani is the only tool that turns the Rust itself
into something it proves, and it does that automatically. loom, shuttle and the
paused-time tests run the real code. Kani and these tests need small changes to the
code, listed in the summary below.

### 1. Separate models: TLA+ and Lean (FV1 to FV4)

Nothing is added to the code. Claude reads the Rust and writes a small description of
the algorithm in another language, under `verification/`. For the watch loop the state
is the pending files, the retry set and the current snapshot, and the actions are "a
file changes", "the debounce ends", and "a refresh succeeds or fails".

- **TLA+ with TLC** (or Apalache) goes through every reachable state of the model, up
  to a bound such as 2 members and 3 changes, and checks each one, for example "no
  refresh starts while another is running". When a property fails it prints the exact
  sequence of steps that breaks it.
- **Lean** is a proof assistant. A proof is written that a statement holds for all
  inputs, for example "rebuilding only the changed files gives the same result as a
  full build", and Lean's kernel checks every step.

This proves the model, not the Rust. What links the two is the mapping table at the
top of each spec ("this variable is `retry` in `watch/mod.rs`"), and a person reviews
it. That is why a counterexample counts as a bug only once a Rust test reproduces it.
That test goes in the crate's `tests/` folder as `fv_FV<n>_<name>.rs`, so each model
task owns those files as well as its `verification/` folder.

### 2. Kani (FV5): the real code, plus a harness

Kani compiles the actual Rust functions into a logic formula and asks a solver whether
any input breaks an assertion. A harness looks like a unit test, but its inputs are
symbolic, meaning they stand for every possible value:

```rust
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(8)]
fn a_path_after_a_double_slash_is_remote() {
    let tail: [u8; 4] = kani::any(); // every 4-byte tail
    let Ok(tail) = std::str::from_utf8(&tail) else { return };
    assert!(is_remote(&format!("//{tail}")));
}
```

The property is proven for all values up to the bound, not just for a sample. Harnesses
sit behind `#[cfg(kani)]` and are only compiled by `cargo kani`. The normal build stays
the same once `cfg(kani)` is declared in `unexpected_cfgs` under `[workspace.lints.rust]`
in the root `Cargo.toml`; without that, `cargo clippy -- -D warnings` fails on an
unknown cfg. The crates use `lints.workspace = true`, so they cannot declare it
themselves.

Kani suits small, pure functions, not async code. It cannot follow file system calls,
so `Filter::relative` and `names_entry`, which stat paths and read `.git` files, need
their pure part split out first, or those calls stubbed with `#[kani::stub]`. Nor can
it see through a hash: for the narration cache key it proves that different inputs feed
different bytes to blake3, not that the hashes differ.

### 3. loom and shuttle (FV6): the real code under many interleavings

These are tests that run many thread orderings instead of whichever one the OS picks.

- **loom** runs a test repeatedly and goes through every possible interleaving of its
  threads, mutexes and atomics. It needs its own `Mutex` and `Arc`, so the code gets a
  shim, `narration/sync.rs`, which uses loom's types under `cfg(cairn_loom)` and
  re-exports `std` otherwise. The cfg is Cairn's own because `--cfg loom` reaches tokio
  too, which then leaves out `tokio::process` and `tokio::net`, and `cairn-agent` no
  longer builds. The shim uses shuttle's types under `cfg(shuttle)` the same way. loom
  and shuttle are `[target.'cfg(cairn_loom)'.dependencies]` and
  `[target.'cfg(shuttle)'.dependencies]` entries of `cairn-narrate`, not
  dev-dependencies, because the shim is library code and an integration test builds the
  library without dev-dependencies. A normal build uses the `std` types, as today.
- **shuttle** does the same with randomized orderings. It has its own async executor,
  but it schedules only its own primitives, not tokio's channels, timers or processes.
- Neither runs tokio. `Narrator::narrate` reads the cache with
  `tokio::task::spawn_blocking`, which panics outside a tokio runtime, and the flight is
  a `tokio::sync::OnceCell`, which the shim does not swap. So the bookkeeping of
  `in_flight` (joining a flight, and leaving it in `FlightGuard`'s drop) moves into a
  function that needs no runtime, and the loom and shuttle tests drive that function.
  It is public only under `cfg(cairn_loom)` and `cfg(shuttle)`, since an integration
  test sees only the public API.
- For the watch loop, tests pause tokio's clock and replay thousands of seeded
  schedules (edits, failures, slow refreshes), asserting the same properties the TLA+
  model checked. A seed replays only what it controls, so the loop takes its events and
  its refresh through a seam in `watch/mod.rs` instead of a real `notify` watcher and a
  graphify run. The seam stays private to the crate, so these tests are a unit-test
  module, `watch/interleavings.rs`, and nothing public runs the loop without graphify.
  A failure then prints its seed so it can be replayed.
- The agent runner is tokio from end to end (`tokio::process`, and `call_lock` is a
  `tokio::sync::Mutex`), so neither loom nor shuttle can run it and it gets no shim.
  Its tests run `fake-agent` processes under a real tokio runtime and vary, by seed,
  when each call exits, times out, is dropped or meets `kill_running`, then check that
  no process group or scratch directory is left. A failure prints its seed.

### Summary

| Tool | What it checks | What is added to the code |
| --- | --- | --- |
| TLA+, Lean | A model, exhaustively up to a bound (TLA+) or for all inputs (Lean) | Nothing in the code (separate `verification/` folder), plus a failing test in the crate's `tests/` for each counterexample |
| Kani | The real functions, for all inputs up to a bound | `#[cfg(kani)]` harness files, pure helpers split out of functions that touch the file system, and a check-cfg line |
| loom, shuttle, paused-time tests | The real concurrent code under many interleavings | A sync shim that compiles to `std` normally, seams for the single-flight bookkeeping and the watch loop, plus tests |

No verification tool ships in the binary. The split-out helpers and the seams do, as
ordinary code that behaves as before. Tools that verify the Rust itself end to end, such as
Verus (specs written as annotations in the code) or Aeneas (which translates Rust into
Lean), cost much more, so they are out of scope here (see below).

## Rules

- Every spec opens with a mapping table that lists each variable and action, the Rust
  item it stands for, and what the model leaves out. The table is short enough for a
  person to review, and the gate checks it against `main`.
- A counterexample isn't a bug until a failing Rust test reproduces it. Each bug is filed
  as an issue labelled `bug` and fixed in its own pull request.
- A change to a Rust item that a spec maps updates the spec in the same pull request.
  That spec counts as one of the paths the pull request owns, whatever its issue lists.
- Verification tools are only used in development and CI and never ship in the binary.
  Their licences are TLA+ tools MIT, Apalache Apache-2.0, Lean 4 and Mathlib
  Apache-2.0, Kani MIT or Apache-2.0, loom MIT, and shuttle Apache-2.0 or MIT. All of
  them are compatible with Apache-2.0.
- None of this changes R1 to R5. The checks need no agent, no network and no graphify.

## Out of scope for now

- Graph enrichment apart from its parse cache, path generation and the UI. These are pure
  transforms, and property tests serve them better.
- Windows job objects in the runner. FV3 models Unix and lists what Windows does
  differently.
- Verifying the Rust code itself end to end (Verus, Creusot, Aeneas). FV8 records
  whether that is worth a later epic.
