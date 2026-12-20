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
