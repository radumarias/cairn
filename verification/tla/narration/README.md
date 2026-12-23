# Narration single-flight and cache: TLA+ model (FV2)

Issue #247, epic #245. Design note: `docs/design/formal-verification.md`.

A proof covers this model, not the Rust. The table below is what links them; review it
first. Line numbers in `mod.rs` and `flights.rs` are at FV6 (#251), which moved the
`in_flight` bookkeeping into `flights.rs` unchanged; those in `cache.rs` and elsewhere
are at commit `ca073a8` (main when this spec was written). `mod.rs` is
`crates/cairn-narrate/src/narration/mod.rs`, `flights.rs` and `cache.rs` are beside it.
`crates/cairn-narrate/tests/single_flight_interleavings.rs` (FV6) runs the real
`Flights::join` and `Flights::leave` under loom and shuttle with the safety properties
below as assertions.

## Mapping table

### Variables

| Model | Rust | What the model leaves out |
| --- | --- | --- |
| `Reqs`, `KeyOf` | concurrent `Narrator::narrate` / `Narrator::outcome` futures (`mod.rs:270`, `mod.rs:281`) on one `Narrator` (and its clones); `KeyOf[r]` is `Narrator::key` (`mod.rs:227`) | The `SlotInput` itself. Every request has a provider and a non-empty `sources`, so the `NoProvider` and `NoSource` early returns (`mod.rs:282-293`), which touch no shared state, are not modelled. All keys are one slot with different content hashes (`Hashes`), the case the "written last" row is for. |
| `pc[r]` | where request `r`'s future is suspended (see actions) | Polling, wakers, the runtime. A step is one atomic change of shared state. |
| `map` | `Inner::in_flight: Flights<CacheKey, OnceCell<Outcome>>` (`mod.rs:185`); its `map: Mutex<HashMap<K, Arc<C>>>` (`flights.rs:32`), the map's own `Arc` | The `HashMap` is a total function `Hashes -> Flights \cup {None}`. |
| `Flights`, `next` | each `Flight = Arc<OnceCell<Outcome>>` (`mod.rs:178`) gets a fresh id when `Flights::join` creates it (`flights.rs:53-55`) | Flight ids are never reused; `Arc::ptr_eq` (`flights.rs:63`) is equality of ids. |
| `holds[r]` | `FlightGuard::cell: Option<Flight>` (`mod.rs:378`), the request's own `Arc` clone | |
| `Holders(f)`, `Count(f)` | `Arc::strong_count` (`flights.rs:68`) = the map's clone + one per guard | Assumes the only clones are the map's and the guards' (checked by reading: `Flights::join` at `flights.rs:53-55` is the only `.clone()` of a `Flight`, `outcome` only borrows it with `as_deref` at `mod.rs:296`, and `tokio::sync::OnceCell::get_or_init` takes `&self`). No `Weak`. |
| `lock` | the `in_flight` mutex guard held by `Flights::join` (`flights.rs:51-56`) or `Flights::leave` (`flights.rs:61-71`), which `FlightGuard::drop` calls (`mod.rs:381-387`) | Poisoning (`unwrap_or_else(into_inner)` makes it irrelevant). |
| `cell[f]` | the `OnceCell` value: `Empty` or the `Outcome` (`mod.rs:174`) | An `Outcome` is `[kind, n]` with `kind` in `{"agent", "cache", "failed"}`; `AgentFailed` and `NoCitedSentence` are both `"failed"`. |
| `permit[f]` | the `OnceCell`'s internal semaphore permit: the request running `generate` inside `get_or_init` (tokio 1.54 `sync/once_cell.rs`) | Semaphore fairness. The model lets any waiter take a released permit. |
| `calling` | the set of requests inside `provider.complete(req).await` (`mod.rs:349`) | What the agent does. Dropping the call future is taken to end the call at once. That holds for the CLI agents: the runner's `GroupGuard::drop` sends `SIGKILL` to the group synchronously (`crates/cairn-agent/src/runner.rs:481-490`); FV3 checks that side. It does not hold for Ollama: its HTTP call runs on `spawn_blocking` and keeps going after a drop, holding the process-wide `GATE` until it ends (`crates/cairn-agent/src/providers/ollama.rs:53`, `ollama.rs:324-330`). A waiter that takes over then waits on `GATE`, so two Ollama calls still never overlap, but by that lock, which the model does not have. |
| `job[r]` | the `spawn_blocking(move \|\| cache.put(&k, &n))` task (`mod.rs:365-367`) | A blocking task keeps running when the awaiting future is dropped, so `job` is separate from `pc` and survives a cancel. The cache reads (`mod.rs:317-324`) are also on `spawn_blocking`, but an orphaned read changes nothing, so a read is one atomic step. |
| `rows[h]` | the narration row for key-with-hash `h`: `MemoryCache::entries` (`cache.rs:124`) or the `narration` table row (`cache.rs:108`) | Its text; only which call wrote it (`[key, by]`). |
| `latest` | the "written last" row: `MemoryCache::latest` (`cache.rs:125`) or the row whose `content_hash` is `LATEST_HASH_MARKER` (`cache.rs:110`) | Pruning (`Store::prune_narrations`), which has no caller at `ca073a8`; bundle import (`crates/cairn-store/src/bundle/`). See "Left out". |
| `out[r]` | the `Outcome` request `r` returns (`mod.rs:271`) | The caller's own `Fallback` added in `narrate` (`mod.rs:274-277`). |
| `cancelled[r]`, `cancels` | the request's future was dropped (the browser tab closed and hyper dropped the handler, or a timeout) | At most `MaxCancels` cancels per run. |
| `ours[r]`, `done[r]` | the locals `ours` and `done` of `Flights::leave` (`flights.rs:63-64`) | Cleared when the drop ends. |
| `ran[f]` | nothing: a history variable, the requests that took flight `f`'s permit | Used only by the witness `NoTakeover`. |

### Actions

| Model action | Rust | Notes |
| --- | --- | --- |
| `Start(r)` | `narrate` called | |
| `Read(r)` | `self.cached(&key).await` in `outcome` (`mod.rs:285`) | `ReadMayFail`: a failed read is a miss (`.ok().flatten()`, `mod.rs:320-323`). A hit ends the request with origin `Cache`. |
| `Join(r)` | `self.join(&key)` (`mod.rs:294`, `mod.rs:306-313`), which calls `Flights::join` (`flights.rs:51-56`) | Under `lock`: `entry(key).or_insert_with(..).clone()`. |
| `Acquire(r)` | `cell.get_or_init(...)` (`mod.rs:297-300`) | Initialised: take the value. Permit free: become the one that runs `generate`. Else wait. |
| `GenRead(r)` | `self.cached(key).await` at the top of `generate` (`mod.rs:335`) | A hit settles the cell with origin `Cache`; a miss starts the provider call. |
| `CallOk(r)`, `CallFail(r)` | `provider.complete(req).await` returns (`mod.rs:349-362`) | `ProviderMayFail`. A failure (or no cited sentence) settles the cell with `failed` (`mod.rs:352-361`). Success spawns the put. |
| `JobRow(r)`, `JobLatest(r)` | `NarrationCache::put`: row, then "written last" row (`cache.rs:106-113` for `Store`, `cache.rs:155-165` for `MemoryCache`) | `WriteMayFail`: either statement may fail; a failed row write skips the latest write (`and_then`, `cache.rs:109`). `MemoryCache` never fails. |
| `AwaitPut(r)` | `let _ = spawn_blocking(put).await; Ok((narration, Origin::Agent))` (`mod.rs:367-368`) then `set_value` inside `get_or_init` | The write result is ignored. Setting the cell is part of the same poll, so it is atomic with the end of `generate`. |
| `Cancel(r)` | the `outcome` future is dropped at an `.await` | Drops `get_or_init`'s future first (its `generate` future, so `calling` ends, then the permit), then the guard. A running `job` keeps going, and so does an Ollama HTTP call (see `calling`). |
| `GuardLock(r)`, `GuardDrop(r)` | `FlightGuard::drop` (`mod.rs:381-387`), that is `Flights::leave` (`flights.rs:61-71`) | Two steps, both under `lock`, so the cell can be set between reading `done` (`flights.rs:64`) and the count check (`flights.rs:68`). `GuardLock` reads `ours` and `done`; `GuardDrop` drops the clone and maybe removes the entry. |

## Properties

Safety (`Narration.cfg`, `INVARIANTS` and `PROPERTIES`):

| Name | Issue wording | Formula, informally |
| --- | --- | --- |
| `SingleCall` | at most one agent call per cache key at a time | for every key, at most one request is in `calling` |
| `OwnKey` | a waiter never gets another key's narration | every `out[r]` and every `rows[h]` holds a narration of its own key |
| `NoStrandedFlight` | the map never keeps a finished flight | every map entry has at least one guard holding it (so whoever drops last removes it), in particular a finished one |
| `InUseNeverRemoved` | a flight still in use is never removed | an action property: an unfinished flight leaves the map only when no guard holds it; and the state invariant `OneLiveFlight`: two unfinished flights for one key are never both held |
| `LatestIsCached` | the "written last" row always names a narration that is in the cache | `latest # None => rows[latest] # None` |

Liveness (`PROPERTIES`, weak fairness on every step but `Start` and `Cancel`):

| Name | Issue wording |
| --- | --- |
| `EveryRequestEnds` | every started request ends: a narration, a cache hit or a fallback, or it was cancelled itself; also when the request that started the call is cancelled while others wait |
| `FinishedFlightLeaves` | a flight in the map eventually leaves it |

## What I expected before checking

Written from reading the code, before the first TLC run.

- `SingleCall`: expected to **hold**. A new flight is created only when the map has none
  for the key; an unfinished flight leaves the map only when its count is one, and the
  request running `generate` holds a guard until `get_or_init` returns, so it can't be
  removed under a running call. A cancelled leader's call ends when its future is
  dropped, before its permit is released, so a waiter that takes over can't overlap it.
  Risk: the orphaned `spawn_blocking` put of a cancelled leader is still running when a
  waiter takes over, so the waiter may miss the cache and call the agent again. That is a
  second call, but after the first ended, so not a violation (only a wasted call).
- `OwnKey`: expected to **hold**; flights are looked up by the full `CacheKey`.
- `NoStrandedFlight`: expected to **hold**, but this is where the reference count matters:
  `done` is read under the lock but the cell is set without it, so a waiter that reads
  `done = false` can see the leader finish before it checks the count. Then the count is
  at least two (the leader's guard is still alive), and the leader's own guard sees
  `done = true` later.
- `InUseNeverRemoved`: expected to **hold** for the same reason. `ptr_eq` is what keeps a
  late guard of a finished, already removed flight from removing a newer flight for the
  same key; without it this and `SingleCall` should fail (checked as a mutant, below).
- `LatestIsCached`: expected to **hold** in the model (row is written before the latest
  row, and a failed row write skips the latest write), but likely to fail once rows can
  be deleted, which the model leaves out.
- `EveryRequestEnds`: expected to **hold** given tokio's `OnceCell` contract that a
  cancelled initialiser releases its permit so a waiter takes over. This is the one
  claim about a library the model relies on; `crates/cairn-narrate/tests/fv_FV2_cancelled_leader.rs`
  checks it against the real code.

## Bounds

`MCNarration.tla` fixes the constants. `check.sh` runs:

| Run | Requests | What it is for |
| --- | --- | --- |
| `Main` (`Narration.cfg`) | `r1`, `r2`, `r3` all for `h1` | the single-flight core, all safety and liveness properties |
| `TwoKeys` | `r1`, `r2` for `h1`, `r3` for `h2` (same slot) | own key and the "written last" row under concurrent puts of two hashes, all properties |
| `FourReqs` | `r1`..`r4` for `h1`, symmetry | safety only (symmetry is unsound for liveness) |

All runs: up to 2 cancels, a provider that may fail, cache reads that may fail
(a miss) and either statement of a cache write that may fail.

## Results

`./check.sh` (about 4 minutes on 2 workers; counts for the runs that stop at a
violation vary a little between runs, since TLC's workers race):

```
PASS  Main: all properties hold (161345 distinct states found, 64s)
PASS  TwoKeys: all properties hold (214536 distinct states found, 119s)
PASS  FourReqs: all properties hold (365465 distinct states found, 20s)
PASS  MutantNoCount: Invariant SingleCall is violated, as expected (11023 distinct states found, 2s)
PASS  MutantNoPtrEq: Action property InUseNeverRemoved is violated, as expected (15584 distinct states found, 3s)
PASS  MutantNoPtrEq4: Invariant SingleCall is violated, as expected (1056441 distinct states found, 19s)
PASS  WitnessNoTakeover: Invariant NoTakeover is violated, as expected (588 distinct states found, 1s)
PASS  WitnessNoOrphanPutDuringCall: Invariant NoOrphanPutDuringCall is violated, as expected (2351 distinct states found, 1s)
PASS  WitnessNoThreeOnOneFlight: Invariant NoThreeOnOneFlight is violated, as expected (700 distinct states found, 1s)
```

| Property | Result |
| --- | --- |
| `SingleCall` | holds (all three bounds) |
| `OwnKey` | holds |
| `NoStrandedFlight` | holds |
| `OneLiveFlight`, `InUseNeverRemoved` | hold |
| `LatestIsCached` | holds |
| `EveryRequestEnds` | holds (`Main`, `TwoKeys`) |
| `FinishedFlightLeaves` | holds (`Main`, `TwoKeys`) |

Every prediction above held. No counterexample came up against the model of the code,
so there is no bug to file. The comment in `FlightGuard::drop` is right: the only
clones are the map's and the guards', all made and dropped under the lock, and the
removal rule (ours, and done or count one) is correct even though `done` can go
stale before the count is read.

### Why the result is not vacuous

- **Mutants.** `Mutant = "no_count"` removes the entry whenever a guard leaves; TLC
  finds a waiter that is dropped while the leader calls the agent, which removes the
  flight, so a third request starts a second call at the same time (`SingleCall`).
  `Mutant = "no_ptr_eq"` drops the `Arc::ptr_eq` check; TLC finds a waiter of a
  finished, already removed flight that removes the newer flight for the same key
  (`InUseNeverRemoved`), and with four requests a second call at the same time
  (`SingleCall`).
- **Witnesses** are properties that say a case never happens, and TLC shows each one
  does: a dropped leader hands its flight to a waiter (`NoTakeover`); a dropped
  leader's cache write is still running while the next call runs (`NoOrphanPutDuringCall`);
  three requests wait on one unfinished flight (`NoThreeOnOneFlight`).
- **The library assumption.** Liveness rests on tokio's `OnceCell::get_or_init`
  releasing its permit when the initialising future is dropped, so a waiter runs its own
  `generate`. `crates/cairn-narrate/tests/fv_FV2_cancelled_leader.rs` checks this on
  the real `Narrator`: three requests, the one calling the provider is aborted, both
  waiters get a narration from one second call that starts only after the first was
  dropped, and a later request hits the cache; and a second test drops two leaders in a
  row and lets the third call fail.

### Things the model shows that are by design, not bugs

- A leader dropped while its cache write runs leaves that write running on the
  blocking pool. The waiter that takes over may read the cache before it lands and call
  the agent a second time (after the first call ended). One wasted call, no overlap.
- Not in the model, but the same kind: a leader dropped during an Ollama call leaves
  the HTTP call running to its end. The waiter that takes over waits for it on Ollama's
  `GATE` and then asks again, so Ollama writes the narration twice, one after the other.
- With puts of two content hashes of one slot racing, the "written last" row names the
  hash whose second statement finished last, which need not be the hash whose
  narration row was written last. Both rows are in the cache, so `LatestIsCached`
  holds; `Narrator::lookup` may then show the older of two stale narrations.
- A failed write leaves a narration row without its "written last" row (or with an
  older one). `lookup` then shows an older stale narration, or none.

## Left out

- **Deleting rows.** `Store::prune_narrations` and `Store::delete_narration` have no
  caller outside `cairn-store` (and its tests) at `ca073a8`, so rows only appear. If pruning is wired in,
  `LatestIsCached` can fail: `touched_at` is in whole seconds and set by each statement
  of `put` separately, and a hit on any hash of the slot refreshes the "written last"
  row (`cache.rs:100-102`) but not the row it names, so a prune can delete the named
  row and keep the marker. `lookup` then reports `Missing` rather than an older stale
  narration. Model deletion before wiring a caller.
- **Bundle import** (`crates/cairn-store/src/bundle/`) writes narration and
  "written last" rows itself; not modelled.
- **Several `Narrator`s over one cache.** Single-flight is per `Narrator` and its
  clones. `crates/cairn-server/src/routes/narration.rs` keeps one per root, provider id
  and `Choice`; two choices that differ only in effort share cache keys but not
  `in_flight`, so two calls for one key can run at once. That is outside this module and
  outside the model.
- `NoProvider` and `NoSource` early returns, the citation validator and the prompt:
  they touch no shared state.
- Panics inside `generate`, and the runtime shutting down (a failed `spawn_blocking`
  is a failed read, which the model has).
- Semaphore fairness: the model lets any waiter take a released permit, which covers
  tokio's FIFO order.

## Checked on the code (FV6)

`crates/cairn-narrate/tests/single_flight_interleavings.rs` runs the real
`Flights::join` and `Flights::leave` (built with loom's or shuttle's `Mutex` and
`Arc`, `narration/sync.rs`) from three or four threads: requests that wait, that are
dropped during their own call, or that are dropped while they wait; one key, or two.
A stand-in replaces tokio's `OnceCell`, which needs a runtime neither checker has:
one initialiser at a time, and a dropped initialiser leaves it empty (that contract
is checked on the real `Narrator` by `fv_FV2_cancelled_leader.rs`). loom tries every
ordering up to three preemptions (two for four threads); shuttle 100,000 random and
100,000 PCT orderings per scenario.

| Property | On the code |
| --- | --- |
| `SingleCall` | asserted: two calls for one key never run at once |
| `OwnKey` | asserted: each request gets its own key's answer |
| `NoStrandedFlight`, `FinishedFlightLeaves` | asserted once every request has ended: the map is empty |
| `OneLiveFlight` (`InUseNeverRemoved`) | asserted: two unfinished flights for one key are never both held |
| `EveryRequestEnds` | asserted: every request that waits gets an answer; loom also fails on a deadlock |
| `LatestIsCached` | not here: it is about the cache's rows, not the bookkeeping |

Both mutants of "Why the result is not vacuous" fail under loom: `no_count` in four
of the five scenarios, `no_ptr_eq` in the four-request one (`OneLiveFlight`); shuttle
finds `no_ptr_eq` too.

## Running

```bash
verification/tla/narration/check.sh   # TLA2TOOLS=/path/to/tla2tools.jar, TLC_WORKERS=2
```

It exits non-zero if any run ends differently from the table above.
