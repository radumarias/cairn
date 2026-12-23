# Formal verification

Checks of Cairn's concurrent parts and of the incremental rebuild (epic #245, design
note [`docs/design/formal-verification.md`](../docs/design/formal-verification.md)).

**A proof covers the model, not the code.** The TLA+ and Lean files are models written
beside the code. The mapping table at the top of each spec's README is what links the
two, and it is what a reviewer checks. The Kani harnesses and the interleaving tests (below) run on the Rust itself.

## Keeping a spec up to date

A pull request that changes a Rust item named in a mapping table updates that spec (the
model and its table) **in the same pull request**, even when its issue does not list the
directory. CI cannot notice a stale model: a TLA+ or Lean check of an outdated model
still passes. The "Update when" column below says which changes to look for.

## Specs and proofs

| Spec or proof | Covers | Leaves out | Update when you change |
| --- | --- | --- | --- |
| [`tla/watch/`](tla/watch/README.md) (TLA+) | The live refresh: debounce, graphify per member, merge, snapshot swap, retry of stale members, events to tabs, the paths warmer. Open counterexamples: #256, #258 | Time, the content of files and graphs, edges in `diff`, the `.gitignore` and worktree filtering, the incremental rebuild | `cairn-server`: `watch/`, `state.rs` (snapshot swap), `routes/explorer.rs` (event stream), `routes/paths.rs` (warmer); `ui/src/lib/live/live.svelte.ts` |
| [`tla/narration/`](tla/narration/README.md) (TLA+) | Narration single-flight and the cache: one agent call per key, dropped leaders, "written last" row | Deleting and pruning rows, bundle import, several `Narrator`s over one cache, the prompt and the citation check | `cairn-narrate`: `narration/`; the agent runner's kill on drop; adding a caller of prune or delete |
| [`tla/runner/`](tla/runner/README.md) (TLA+) | The agent runner on Unix: `call_lock`, process group, scratch directory, every way a call ends. Open counterexamples: #259, #260, #261 | Windows job objects, time, several Cairn processes, `detect`, the Ollama provider | `cairn-agent`: `runner.rs`, `providers/`; how `serve` and `bake` shut down; the flight in `narration/mod.rs` |
| [`lean/`](lean/README.md) (Lean 4) | For all inputs: rebuild equals build, `diff` is exact, system node ids do not depend on checkout paths | The bodies of the parsers and passes, errors, edits during a build, what graphify does | `Snapshot` build and rebuild in `state.rs`; `cairn-enrich` caches and keys; `diff` and `regrouped` in `watch/mod.rs`; `cairn-graph` `engine/merge.rs` |
| [Kani, watcher](../crates/cairn-server/src/watch/proofs.rs) | `is_remote` on short strings; ignored directories are never accepted, and `relative` does not leave the root (listed paths only) | Symbolic paths, `.gitignore` and worktrees (stubbed), `names_entry`, `replace_path` | `IGNORED_DIRS`, `Filter::relative`, `is_remote` |
| [Kani, cache key](../crates/cairn-narrate/src/narration/proofs.rs) | Inputs that differ feed different bytes to the content hash, for a few small shapes. Open counterexample: #265 | BLAKE3 itself, several slices, a symbolic file name together with symbolic text | `SlotInput::content_hash`, `Narrator::key`, the fields of `CacheKey` |

## Interleaving tests (FV6)

The real concurrent code, run under many orderings with the safety properties of the
TLA+ specs above as assertions (#251). Each spec's README has a "Checked on the code"
section that says which property is asserted and how.

| Test | Runs | Under | Asserts (spec) | `verify.sh` part |
| --- | --- | --- | --- | --- |
| [`cairn-narrate/tests/single_flight_interleavings.rs`](../crates/cairn-narrate/tests/single_flight_interleavings.rs) | `Flights::join`, `Flights::leave` (the `in_flight` bookkeeping) | loom, every ordering up to a preemption bound (`--cfg cairn_loom`) | `SingleCall`, `OwnKey`, `NoStrandedFlight`, `OneLiveFlight`, `EveryRequestEnds` (`tla/narration/`) | `loom` |
| same file | same | shuttle, random and PCT orderings (`--cfg shuttle`) | same | `shuttle` |
| [`cairn-server/src/watch/interleavings.rs`](../crates/cairn-server/src/watch/interleavings.rs) | `run_loop`, the watch loop, with a scripted refresh | seeded schedules, paused tokio time; 10,000 in `cargo test` | `CompleteBuild` (the loop's part), `StartedThenOneEnd`, `OneRefresh`, `StaleRunsAgain`, bounded `StartedEnds` and `Fresh` (`tla/watch/`) | `schedules-watch` (1,000,000) |
| [`cairn-agent/tests/runner_interleavings.rs`](../crates/cairn-agent/tests/runner_interleavings.rs) | `ClaudeCode::complete`, `runner::run`, `call_lock`, `kill_running` with `fake-agent` | seeded schedules, real tokio, Linux; 12 in `cargo test` | `OneCallPerBinary`, `NoOrphan`, `ScratchRemoved`, bounded `EveryCallEnds` (`tla/runner/`) | `schedules-runner` (200) |

loom and shuttle replace `std`'s `Mutex` and `Arc` in the bookkeeping through
`cairn-narrate/src/narration/sync.rs`; a normal build uses `std`'s and has neither
dependency. The cfg is `cairn_loom`, not `loom`, which tokio reads too. A failure prints
its seed (`CAIRN_WATCH_SEED`, `CAIRN_RUNNER_SEED`) or, for shuttle, its schedule.

Each fixed bug that falls in this code has a schedule that fails with the fix
reverted: #256 (watch, `Fresh`) and #259 (runner, `OneCallPerBinary`). #258 is in the
UI and the event stream, #260 in `bake`'s exit, #261 is a documented limit and #265 is
an encoding, so none of those is in reach of these tests; their own `fv_*` tests guard
them.

## Running them

```bash
scripts/verify.sh               # TLA+, Lean, Kani and the interleaving tests; skips
                                # what is not installed
scripts/verify.sh lean          # one part: tla-watch, tla-narration, tla-runner, lean,
                                #           kani-cairn-server, kani-cairn-narrate, loom,
                                #           shuttle, schedules-watch, schedules-runner
scripts/verify.sh interleavings # the four interleaving parts
scripts/verify.sh bugs          # the tests that reproduce open bugs (below)
scripts/verify.sh --help
```

With `--require`, a missing tool is a failure instead of a skip.

| Tool | Version | Install | Time |
| --- | --- | --- | --- |
| Java + `tla2tools.jar` (MIT) | Java 11 or later (CI: 21); TLA+ tools 1.8 (CI builds commit `7c00e6c`) | The jar of the [1.8.0 release](https://github.com/tlaplus/tlaplus/releases); set `TLA2TOOLS=/path/to/tla2tools.jar`. A 1.7 jar does not work | watch about 10 minutes on 2 workers, runner 6, narration 4 (`TLC_WORKERS`) |
| Lean (Apache-2.0) | `lean/lean-toolchain` | [elan](https://github.com/leanprover/elan) | under a minute |
| Kani (MIT or Apache-2.0) | 0.68.0 | `cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup` | about 30 minutes for all harnesses; up to about 11 GB of memory for one harness |
| loom (MIT), shuttle (Apache-2.0) | 0.7, 0.9 (`Cargo.lock`) | nothing: cargo fetches them for the cfg builds | loom under a minute, shuttle seconds, each after a release build of about two minutes in its own target directory (`target/cfg-cairn_loom`, `target/cfg-shuttle`); watch schedules under a minute; runner schedules about three minutes |

One Kani harness: `cargo kani -p cairn-server -Z stubbing --harness NAME`. One TLA+
configuration: see that directory's README.

## In CI

[`.github/workflows/verify.yml`](../.github/workflows/verify.yml) runs on pull requests
that touch `verification/`, the watcher, `state.rs`, narration, `runner.rs`,
`claude_code.rs`, the `fv_*` and `*_interleavings` tests, the script or the workflow,
every Monday on `main`, and by hand. A change to another mapped item (the table above)
does not start it: run the workflow by hand or wait for Monday. It is separate from
`ci.yml`, and every job has a 15 minute limit. The Kani harnesses are split into slices
(`KANI_SHARD`), and the interleaving tests run as four jobs, one per part.

Versions are pinned at the top of the workflow. The TLA+ jar is built from a commit,
not downloaded: the 1.8.0 release is replaced in place, so neither its content nor a
checksum of it stays the same.

## Tests that reproduce open bugs

A counterexample counts as a bug once a Rust test reproduces it. Those tests
(`crates/*/tests/fv_*.rs`) fail until the bug is fixed, and CI also runs ignored tests,
so each one returns early unless `CAIRN_FV_BUGS=1` is set.

`scripts/verify.sh bugs` runs each gated test with it set and expects a failure. The
`open bugs still reproduce` job runs that and is allowed to fail: red means a gated test
now passes (or does not build).

**The pull request that fixes a bug removes that test's gate** (the `CAIRN_FV_BUGS`
check at the start of the test), so the test guards the fix in the normal CI from then
on. It also updates the model, its expected result and the README:

- watch: remove the `WatchBug*.cfg` and its entry in `tla/watch/check.sh`, make the fixed
  behaviour the model's and add the property to a configuration that must hold;
- runner: flip the configuration's expectation in `tla/runner/check.sh` to `pass`;
- #265: add a harness or a shape that covers the fixed encoding, and update the table
  above.

The script finds gated tests by the `var_os("CAIRN_FV_BUGS")` line inside a test
function under `crates/*/tests/`; write new ones the same way.
