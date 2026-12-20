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
little to pure transforms, so most of Cairn (enrichment, path generation, the UI) is out
of scope.

## In scope

| Part | Code | Why it is worth a model |
| --- | --- | --- |
| Live refresh | `crates/cairn-server/src/watch/`, `AppState::replace_snapshot` | Debounce over an unbounded channel, graphify per member, merge, snapshot swap, a retry set for stale members, broadcast events to tabs that may lag. |
| Narration single-flight | `crates/cairn-narrate/src/narration/` | Concurrent requests share one agent call. A request that started a call can be dropped while others wait on it. Removal from `in_flight` depends on `Arc::strong_count` under a lock, and the SQLite cache has "written last" rows. |
| Agent runner | `crates/cairn-agent/src/runner.rs` | Each binary gets one lock (`call_lock`). A call can end by exit, timeout, I/O error, drop or `kill_running`, and in every case the process group has to be killed and the scratch directory removed. |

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

Nothing here turns the Rust into proofs automatically. There are three different
mechanisms. Two never touch the code, and the other two check the real code while
adding almost nothing to it.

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

### 2. Kani (FV5): the real code, plus a harness

Kani compiles the actual Rust functions into a logic formula and asks a solver whether
any input breaks an assertion. A harness looks like a unit test, but its inputs are
symbolic, meaning they stand for every possible value:

```rust
#[cfg(kani)]
#[kani::proof]
fn ignored_dirs_never_accepted() {
    let path: SmallPath = kani::any(); // every path up to N segments
    kani::assume(path.contains_ignored_dir());
    assert!(filter.relative(&path).is_none());
}
```

The property is proven for all values up to the bound, not just for a sample. Harnesses
sit behind `#[cfg(kani)]` and are only compiled by `cargo kani`, so the normal build
does not change. Kani suits small, mostly pure functions, not async code.

### 3. loom and shuttle (FV6): the real code under many interleavings

These are tests that run many thread orderings instead of whichever one the OS picks.

- **loom** runs a test repeatedly and goes through every possible interleaving of its
  threads, mutexes and atomics. It needs its own `Mutex` and `Arc`, so the one code
  change is a shim, `narration/sync.rs`, which uses loom's types under `cfg(loom)` and
  re-exports `std` otherwise. A normal build is the same as today.
- **shuttle** does the same with randomized orderings and supports async, so it suits
  the tokio parts.
- For the watch loop, tests pause tokio's clock and replay thousands of seeded
  schedules (edits, failures, slow refreshes), asserting the same properties the TLA+
  model checked. A failure prints its seed so it can be replayed.

### Summary

| Tool | What it checks | What is added to the code |
| --- | --- | --- |
| TLA+, Lean | A model, exhaustively up to a bound (TLA+) or for all inputs (Lean) | Nothing (separate `verification/` folder) |
| Kani | The real functions, for all inputs up to a bound | `#[cfg(kani)]` harness files |
| loom, shuttle, paused-time tests | The real concurrent code under many interleavings | A sync shim that compiles to `std` normally, plus tests |

Nothing ships in the binary. Tools that verify the Rust itself end to end, such as
Verus (specs written as annotations in the code) or Aeneas (which translates Rust into
Lean), cost much more, so they are out of scope here (see below).

## Rules

- Every spec opens with a mapping table that lists each variable and action, the Rust
  item it stands for, and what the model leaves out. The table is short enough for a
  person to review, and the gate checks it against `main`.
- A counterexample isn't a bug until a failing Rust test reproduces it. Each bug is filed
  as an issue labelled `bug` and fixed in its own pull request.
- A change to a Rust item that a spec maps updates the spec in the same pull request.
- Verification tools are only used in development and CI and never ship in the binary.
  Their licences are TLA+ tools MIT, Apalache Apache-2.0, Lean 4 and Mathlib
  Apache-2.0, Kani MIT or Apache-2.0, loom MIT, and shuttle Apache-2.0 or MIT. All of
  them are compatible with Apache-2.0.
- None of this changes R1 to R5. The checks need no agent, no network and no graphify.

## Out of scope for now

- Graph enrichment, path generation and the UI. These are pure transforms, and property
  tests serve them better.
- Windows job objects in the runner. FV3 models Unix and lists what Windows does
  differently.
- Verifying the Rust code itself end to end (Verus, Creusot, Aeneas). FV8 records
  whether that is worth a later epic.
