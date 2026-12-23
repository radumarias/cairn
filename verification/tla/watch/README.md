# TLA+ model of the live refresh

`Watch.tla` models the live refresh of `cairn serve`
(`crates/cairn-server/src/watch/`), the snapshot swap in `AppState`, the
broadcast of events, the SSE stream of `routes/explorer.rs`, the tab's rule
in `ui/src/lib/live/live.svelte.ts`, and the paths warmer in
`routes/paths.rs`. TLC checks it. Issue #246 (FV1), epic #245.

**A check covers this model, not the Rust.** The table below is what links
the two; review it first. Line numbers in `watch/mod.rs` are at FV6 (#251),
which split `run` into `run`, which builds the refresh, and `run_loop`, the
loop itself, unchanged; `live.svelte.ts` is described as of the fix of #258
(PR #268); the others are at commit `ca073a8` (main when the model was
written). A change to a mapped item updates this table and the spec in the
same pull request.

`crates/cairn-server/src/watch/interleavings.rs` (FV6) runs the real
`run_loop` under seeded schedules with paused time, a scripted refresh in place
of graphify, and the safety properties below as assertions (see "Checked on
the code").

## Mapping

### Variables

| Variable | Rust item | Left out |
| --- | --- | --- |
| `src[m]` | The source files of member `m` on disk, as a version number. | Which files; their content. |
| `edits`, `noise`, `fails` | Bounds on the environment (no Rust item). | |
| `chan` | The unbounded `mpsc` channel, `watch/mod.rs:175`; its messages `Msg::Path`, `Msg::Rescan` (`mod.rs:512`). `k = "noise"` is a `Msg::Path` that `Filter::relative` (`mod.rs:595`) refuses. | The paths themselves, the `.gitignore` and worktree logic of `Filter` (`mod.rs:518-671`): a message is accepted or not. |
| `lpc` | Where `run_loop` (`mod.rs:281`, which `run`, `:229`, calls) is: `"recv"` at `rx.recv()` (`:306`), `"debounce"` in the `timeout_at` loop (`:322-339`), also while a failed refresh waits to run again (`again`, `:303-304`), `"running"` awaiting the `JoinHandle` `start` returned (`:350`). | The length of every wait: the debounce, and the retry's backoff (`backoff`, `RETRY_FIRST`, `RETRY_MAX`, `:300-301`: 1 s doubling to 60 s, and never shorter than the failed refresh took). |
| `touched` | `touched` (`mod.rs:290`). | `files` (`:289`), which only feeds `UpdateStarted.files`. |
| `retry` | `retry` (`mod.rs:295`). | |
| `attempted` | `attempted` (`mod.rs:344`). | |
| `bpc`, `todo`, `failed`, `result`, `stale` | The `spawn_blocking` closure that `run` passes to `run_loop` as `start` (`mod.rs:251-267`): the step it is at, the members whose graphify has not run, those whose run failed, how it ended (`Ok`, `Err(Failure)`, `JoinError`), `Failure::stale` (`system.rs:42`). | |
| `changedOut` | Whether `GraphUpdated.changed` (from `diff`, `mod.rs:445`) is non-empty; the model takes it as "the snapshot differs". | Edges: `diff` compares nodes only (see "Left out"). |
| `disk[m]` | `graphify-out/graph.json` of member `m`; `Corrupt` is a graph a failed or killed graphify left. | Its content. |
| `staged[m]` | The staged copy of `m`'s graph that `engine::merge_current` merges (system only). | The merged graph file. |
| `snap` | The `Arc<Snapshot>` in `RwLock` (`state.rs:441`, read by `AppState::snapshot` `state.rs:504`, swapped by `replace_snapshot` `state.rs:514`), as the graph version of each member it was built from. | Hierarchy, enrichment, files; the incremental `rebuild` (#226). |
| `running` | Blocking refresh tasks alive. | |
| `q[s]`, `lag[s]`, `sub[s]` | The `broadcast` channel (`state.rs:453`, capacity 64; `Cap` in the model): each receiver's unread messages, whether it lagged (its next `recv` gives `Lagged`), whether it exists. | Message payloads (`files`, `changed`, `message`). |
| `tpc`, `tview`, `tloaded`, `treload` | A browser tab: open or not, the snapshot its views show, whether its first load happened, a bumped `live.version` whose views have not refetched yet (`live.svelte.ts:56`, `:70`; `App.svelte:44-47`). | The views and their cache (`WorkspaceData`): one load stands for all. |
| `wpc`, `wview` | `warm_in_background` (`routes/paths.rs:311`): building or waiting, and the snapshot the paths were built from. | The cache fingerprint. |
| `handed` (ghost) | No Rust item: members handed to a refresh whose graphify has not succeeded since, so their graph may be stale on disk. | |
| `inUpdate` (ghost) | No Rust item: an `UpdateStarted` was sent and its terminal event not yet. | |
| `builds` (ghost) | No Rust item: every value the snapshot was assigned from a whole build. | |

### Actions

| Action | Rust item | Left out |
| --- | --- | --- |
| `Edit(m)` | A file of `m` changes; the notify callback sends `Msg::Path` (`mod.rs:188-191`). | The callback thread; event coalescing. |
| `Lost(m)` | A file changes, the event is lost; notify reports an error or `need_rescan`, the callback sends `Msg::Rescan` (`mod.rs:182-187`). | |
| `Noise(m)` | An event in an ignored path (`.git`, `graphify-out`, `target`, a worktree, a gitignored file). | |
| `Recv` | `rx.recv()` outside a debounce, `accept` (`mod.rs:236-246`, `:305-316`). | |
| `DebounceRecv` | A message inside the debounce (`mod.rs:323-331`), also while a failed refresh waits to run again. | **Time.** The deadline is not modelled: `Deadline` is enabled whenever the channel is empty, which covers every timing. So "the deadline restarts only on accepted messages" cannot be told apart from "restarts on every message"; either gives the same behaviours here. |
| `Deadline` | The debounce (or the retry's wait) ends: `touched.append(&mut retry)`, `attempted`, `UpdateStarted`, `start` (`mod.rs:337-350`), which is `spawn_blocking` (`:251`); in one repository `names.is_empty()` runs member 0 (`:256`). | |
| `GraphifyOk(m)`, `GraphifyFail(m)` | One graphify run: `engine::update` in one repository (`mod.rs:401`), `engine::ensure_graph` per member in `update_all` in a system (`system.rs:84-89`, `:134`). A failure may leave `Corrupt`. | Members run in parallel (`thread::scope`, `system.rs:145`): the model interleaves them one at a time. Extract vs update. |
| `GraphifyDone` | All runs ended: a system with failures returns `Failure { stale: failed }` (`system.rs:90-98`); one repository returns `stale: []` (`mod.rs:258-263`). | |
| `PreflightFail` | `preflight` or `check_system` refuses before graphify: `stale = changed` (`system.rs:81-83`). | |
| `MergeOk`, `MergeFail` | `engine::merge_current` (`system.rs:101-102`): every staged copy that differs is restaged; failure: `stale = changed`. | A merge that fails after restaging some copies (the next `MergeOk` restages all anyway). |
| `BuildOk` | `load_graph` / `load_system_graph`, `rebuild` / `rebuild_system`, `diff`, `replace_snapshot` (`mod.rs:402-407`, `system.rs:112-126`). One atomic step: the swap is one `Arc` assignment under the write lock. | |
| `BuildFail` | The load or the build fails: `stale = []` (`mod.rs:402-404`, `system.rs:113`, `:123`). | |
| `Panic` | The closure panics: `JoinError`, `retry.extend(attempted)` (`mod.rs:362-367`). A panic during a graphify run may leave that graph `Corrupt`. | The runtime shutting down (the other cause of a `JoinError`). |
| `Collect` | The `match result` and `events.send(event)` (`mod.rs:351-385`). After a failure it arms the wait again (`:369-384`, #256): `lpc` becomes `"debounce"` with `retry`, or every attempted member when `retry` is empty. | The backoff's length (time). |
| `OpenPage(t)` | A tab opens. | |
| `Load(t)` | The tab's first data requests (`GET /api/hierarchy` and the rest), each answered from `state.snapshot()` (`routes/explorer.rs:58-197`). | |
| `Connect(t)` | `GET /api/events`: `stream_events` subscribes (`explorer.rs:204`); the browser fires `open`, which loads the views if none are loaded and loads them again otherwise (`live.svelte.ts:42-60`, `main.ts`, #258). | Subscribe and `open` are one step: events sent between them are queued and delivered after `open`. |
| `TabRecv(t)` | The SSE stream yields its next item: `Lagged` ends it (`take_while`, `explorer.rs:205-207`) and the `EventSource` reconnects; `graph_updated` with a non-empty `changed` bumps `live.version` (`live.svelte.ts:66-70`). | The reconnect delay; `update_started`/`update_failed` only change the notice. |
| `Fetch(t)` | The views load again after `live.version` changed. | |
| `WarmBuild`, `WarmRecv` | `built(&state)` and the receive loop of `warm_in_background` (`paths.rs:316-328`): `GraphUpdated` or `Lagged` builds again. | |

### Left out of the model

- Real time: the debounce length, graphify's timeout and the kill of its
  process group (`cairn-graph/src/engine/proc.rs`); only their outcomes
  (a failure) are modelled.
- Partial reads by graphify: a run reads `src[m]` at one instant. An edit that
  lands while graphify runs is always followed by its own event, so the next
  refresh covers it.
- A refresh that writes into a watched, non-ignored path (it would loop).
- Other writers: a `cairn` command run by hand in another terminal that runs
  graphify in a member while the server refreshes.
- `diff` compares nodes, not edges: the model takes "the snapshot differs" as
  "`changed` is non-empty". An update that only changes edges would send an
  empty `changed`, and a tab would not reload (not checked).
- The worktree set of `Filter` and PR #242: the loop's behaviour only depends
  on whether a message is accepted.
- Dropping `WatchHandle` (`task.abort()`), which happens only at shutdown.

## Properties

| Name | Kind | Statement |
| --- | --- | --- |
| `CompleteBuild` | invariant | The served snapshot holds no broken graph and is exactly one build's output; so are every tab's view and the warm paths. |
| `StartedThenOneEnd` | action | `UpdateStarted` is sent only when no update is open, a terminal event only when one is. |
| `OneRefresh` | invariant | At most one refresh task is alive. |
| `StaleRunsAgain` | action | A refresh that starts runs every member whose graph may be stale (`handed`), and at least one member (`system::refresh` given none returns at once, without a merge); a successful build never happens while one is left. |
| `StartedEnds` | liveness | Every `UpdateStarted` is followed by its terminal event. |
| `Fresh` | liveness | After the last change, the served snapshot eventually covers it: `<>[](snap = src)`. |
| `TabsFresh` | liveness | Every open tab eventually shows the latest snapshot. |
| `WarmFresh` | liveness | The warm paths are eventually built from the latest snapshot. |

Liveness is checked under weak fairness for the loop, the task, each tab's
steps and the warmer, not for the environment (edits, noise), with at most
`MaxFail` failures.

### What was expected before checking

From reading the code, before the first TLC run:

- `CompleteBuild`, `OneRefresh`, `StartedThenOneEnd`: expected to hold; they
  follow from one `Arc` swap under a write lock and from `run` awaiting each
  task before it reads the channel again.
- `StaleRunsAgain`: expected to hold. In one repository `Failure::stale` is
  always empty, but every refresh of one repository runs graphify anyway
  (`names.is_empty()`), so nothing is left out. In a system `stale` is the
  failed members, or all of `changed` when nothing ran, and a `JoinError`
  retries every attempted member.
- `Fresh`: **expected to fail.** `retry` is only read when another accepted
  change starts a refresh; nothing runs a failed refresh again by itself.
- `TabsFresh`: **expected to fail.** A tab's first data load and its event
  stream are separate requests, and `live.svelte.ts` did not reload on the
  first `open`: an update between the two was lost to that tab. A lagging tab
  was expected to be fine (the stream ends, the reconnect reloads).
- `WarmFresh`: expected to hold (it subscribes before its first build and
  treats `Lagged` as `GraphUpdated`).

These predictions were made while reading the code; they were written into
this file after the runs, which matched them.

## Results

`./check.sh` (TLA+ tools 2026.12.16, 2 workers, on a shared 4-core machine;
rerun with the fix of #256, which made the retry part of the model):

| Config | Model | Properties | Result |
| --- | --- | --- | --- |
| `Watch.cfg` | system of 2 members, 3 edits, 1 noise, 2 failures, `Cap = 1`, 1 tab | safety | holds (14,299,492 states) |
| `WatchLive.cfg` | same, 2 edits, 1 failure | safety, `StartedEnds`, `Fresh`, `TabsFresh`, `WarmFresh` | holds (420,308 states) |
| `WatchSingle.cfg` | one repository, 3 edits, 2 failures | safety, `StartedEnds`, `Fresh`, `TabsFresh`, `WarmFresh` | holds (989,053 states) |

`Cap = 1` makes every receiver lag after one refresh (each sends two
events), so the `Lagged` paths of the stream and of the warmer are always
exercised. The bounds cover a burst of changes during the debounce, a change
during a running refresh, a failing graphify run, a failing preflight, merge
and load, a `JoinError`, and a `Rescan`.

The safety properties were mutation-tested so that they are known to bite:
dropping `Failure::stale` from `retry`, dropping `attempted` on a
`JoinError`, or leaving `retry` out of the next refresh each violates
`StaleRunsAgain` (and the first violates `CompleteBuild`); assigning one
member of a build to the snapshot instead of the whole violates
`CompleteBuild`. `TabsFresh` was too: putting back the tab's old rule (only
a second `open` reloads) violates it. For the retry of #256 (on `WatchLive.cfg`): taking the re-arm
out of `Collect` (the code before the fix) violates `Fresh` (a panic, then
stuttering with the old snapshot), and re-arming only `retry`, never the
attempted members, violates `StaleRunsAgain` (a failed build leaves `retry`
empty, and the next refresh would run no member).

### Bug #256: a failed refresh is never run again by itself (fixed)

Trace: a file of `b` changes; the debounce ends; the refresh fails (graphify,
preflight, merge, load, or a panic); `UpdateFailed`. Nothing else changes.
The loop waited for the next change and the old snapshot was served for good.
Reproduced by `crates/cairn-server/tests/fv_FV1_watch.rs::a_failed_refresh_runs_again_without_another_change`.

Fixed in PR #267: after a failure the loop arms its wait again by itself, for
the members left in `retry`, or every attempted member when the failure left
none there (a failed load or build; always in one repository). The wait is
1 s, doubling after each failure in a row up to 60 s, and never shorter than
the failed refresh took; a success or an accepted change puts it back to
1 s, and a change during the wait starts the usual debounce. This is now the model's `Collect` (the `FixRetry` constant
and `WatchBug256.cfg` are gone) and `Fresh` holds in `WatchLive.cfg`,
and `WatchSingle.cfg`. The backoff itself is time, which the
model leaves out; the paused-time tests in `fv_FV1_watch.rs` check it
(1, 2, 4, ... 60 s; as long as a slow failed run took; reset by a change;
stops after a success; in a system the retry runs only the member that
failed, then merges all).

### Bug #258: a tab whose event stream opens after an update kept the old graph (fixed)

Trace: a tab opens; its first load reads snapshot S1; a refresh swaps in S2
and sends `GraphUpdated`; only then does the tab's stream subscribe; its first
`open` did not reload. The tab showed S1 until a later update. The fix:
`main.ts` loads the app from `connect` in `live.svelte.ts`, at the first
`open`, so the stream is subscribed before the first data request and nothing
is loaded twice. If the stream fails or has not opened after one second the
app loads without it, and the `open` that follows loads the views again. The
model's `Load` may come before or after `Connect`, which covers both.
`ui/src/lib/live/live.test.ts` replays the race against `connect`.
`crates/cairn-server/tests/fv_FV1_watch.rs::a_tab_whose_stream_opens_after_an_update_shows_the_latest_graph`
checks the server half the fix rests on: `GET /api/events` subscribes before
it answers.

### Hypotheses that are not bugs

- **`Failure::stale` is always empty in one repository.** Right as it is:
  every refresh of one repository runs graphify again, whatever `retry` holds
  (`WatchSingle.cfg`, `StaleRunsAgain`). What was missing is a re-run without
  a change, which was #256 and the same in a system.
- **On a `JoinError` every attempted member is retried.** Conservative and
  correct: members whose graphify did succeed run once more, nothing is lost.
- **`explorer.rs` ends the stream on `Lagged`, `paths.rs` treats it as
  `GraphUpdated`.** Both reach the latest snapshot: the tab through the
  reconnect, whose `open` reloads, the warmer by
  building again (`TabsFresh`, `WarmFresh`). The browser
  reconnecting after the server ends an event stream normally is an
  assumption about `EventSource` (the HTML standard reconnects on end of
  stream), not something the model checks.
- **The snapshot is an `Arc` under an `RwLock`.** A reader keeps the `Arc`
  it cloned, so it holds one whole build for its whole request; only
  `replace_snapshot` writes it, once per refresh (`CompleteBuild`). Whether
  every handler clones the snapshot once per request is a code fact, not a
  model one: the explorer handlers each call `state.snapshot()` once.

## Checked on the code (FV6)

`src/watch/interleavings.rs` drives the real `run_loop` with 10,000 seeded schedules
in `cargo test` (a million in `scripts/verify.sh schedules-watch`): systems of two or
three members and one repository; edits, lost events and noise at any time, also
during a refresh; graphify, preflight, merge, load and build failures and panics,
at most three per schedule; refreshes that take no time, longer than the debounce,
or 90 s. Each runs on a current-thread runtime with paused time, so a seed replays
exactly, and a failure prints it. The scripted refresh keeps this model's `src`,
`disk` (with `Corrupt`), `snap` and `handed`.

| Property | On the code |
| --- | --- |
| `CompleteBuild` | asserted for what the loop decides: a successful refresh never builds over a broken graph. The swap itself (`replace_snapshot`) is not in the loop and is not run |
| `StartedThenOneEnd` | asserted on the events the loop sends |
| `OneRefresh` | asserted: at most one scripted refresh alive |
| `StaleRunsAgain` | asserted: every refresh runs every member in `handed`, and at least one; no success while one is left |
| `StartedEnds`, `Fresh` | asserted in bounded form: 30 minutes after the last step, no update is open and `snap = src` |
| `TabsFresh`, `WarmFresh` | not the loop's (the event stream, the UI, the warmer): not asserted here. #258 is about these |

Reverting the fix of #256 locally makes the schedules fail at seed 1 with `Fresh` (one
repository, `snap = [3]`, `src = [7]`), and so does a loop that drops the messages that
came in during a refresh (graphify reads the sources at the start or the end of a
refresh, by seed, so such a message is the only way its edit gets in). Of the
mutations listed under "Results",
leaving `retry` out of the next refresh and re-running only `retry` fail the same
way; dropping `retry.extend(attempted)` on a `JoinError`, or `Failure::stale` from
`retry`, do not, and cannot: since #256 a failure that leaves `retry` empty re-runs
every attempted member, a superset. They are equivalent mutants of the code as it
is now (the model's `StaleRunsAgain` finding about them was made before #256).

## Running

```sh
TLA2TOOLS_JAR=/path/to/tla2tools.jar ./check.sh          # must hold, about 50 minutes
TLA2TOOLS_JAR=/path/to/tla2tools.jar ./check.sh --bugs   # no open bug to replay
TLA2TOOLS_JAR=/path/to/tla2tools.jar ./check.sh WatchLive.cfg
```

It needs Java 11 or later and `tla2tools.jar`
(<https://github.com/tlaplus/tlaplus/releases>, MIT), nothing else. When a
bug is fixed in the code, make the fixed behaviour the model's (drop the
`Fix*` constant), move its property into the configurations that must hold,
remove its `WatchBug*.cfg`, and remove its `CAIRN_FV_BUGS` gate.
