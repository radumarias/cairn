# TLA+ model of the agent runner (FV3)

`Runner.tla` models how Cairn runs an agent CLI on Unix: one call per binary at a time
(`call_lock`), the call's process group and scratch directory, and every way a call ends.
Issue #248, epic #245, design note `docs/design/formal-verification.md`.

**A proof covers the model, not the code.** The table below is what links the two.
Review it before you trust any result. Line numbers are at commit `ca073a8`, except in
rows that name the fix that changed them.

## Mapping table

Paths are under `crates/`. `runner.rs` is `cairn-agent/src/runner.rs`; `claude_code.rs`
is `cairn-agent/src/providers/claude_code.rs` (`codex.rs:207-243` and `gemini.rs:204-234`
follow the same steps).

### Variables

| Model | Rust | Left out |
| --- | --- | --- |
| `path[c]`, `Link` | the `bin` that `ClaudeCode::binary()` returns (`claude_code.rs:98`, `runner::locate`, `runner.rs:108`) | how it is found (`PATH`, `CAIRN_CLAUDE_BIN`); the model only needs the spelling. `Link` is a path through one symlink, the file itself (`~/.local/bin/claude`) or a directory on it (`~/.nix-profile/bin`): both are retargeted the same way |
| `target`, `present` | the filesystem: what a spelling resolves to, and whether the file exists | permissions, symlink chains longer than one |
| `key[c]`, `LockKey(c)` | the key `call_lock` computes, `lock_key(program)` (`runner.rs:551`, `:572-574`, after #259): the path as located, made absolute, nothing resolved. `KEY_MODE = "canonical"` is the key before #259 was fixed, `program.canonicalize()` or the path as given; only the mutation `UpdateCanonical.cfg` uses it | `std::path::absolute` of a relative path (Cairn's paths are absolute already) |
| `queue[k]`, `holder[k]` | the `tokio::sync::Mutex<()>` in `LOCKS` (`runner.rs:548-559`, after #259), awaited with `lock_owned()` under the request's timeout (`claude_code.rs:205-208`). tokio's mutex is fair (FIFO), and a dropped waiter gives back a permit it was handed | the `OwnedMutexGuard` type; a handed-over-but-not-yet-polled permit is folded into `Acquire` |
| `scratch[c]` | the call's `Scratch` (`runner.rs:162-214`), a `TempDir` removed on drop; made at `claude_code.rs:209`, dropped at `:240` or when the future ends | the contents of `work/` and `input/`; a failed `remove_dir_all` (ignored by `TempDir`) |
| `leader[c]` | the `tokio::process::Child`: `alive`, `zombie` (exited, not reaped: `leader_exited` uses `waitid` with `NOWAIT`, `runner.rs:380-395`), `reaped` (by `child.wait()`, `runner.rs:362`, or by tokio's orphan queue after `kill_on_drop`) | exit codes, stdout and stderr contents |
| `gc[c]`, `inGroup[c]` | one helper process the agent starts (fake-agent's `hang` and `leave-behind` scenarios), and whether it is still in the group (`process_group(0)`, `runner.rs:325`) | more than one helper; helpers of helpers behave the same |
| `running` | `RUNNING` (`runner.rs:454`): pgids of calls whose `GroupGuard` is alive | the pgid numbers themselves |
| `grabbed` | the `groups` vector `kill_running` took with `mem::take` and has not killed yet (`runner.rs:460-463`) | |
| `cairn` | the Cairn process: `up`; `stopping` (signal handled, `kill_running` running); `shutdown` (serve: `runtime.shutdown_timeout`, `cairn-cli/src/commands/serve.rs:371`, drops every task; bake, after #260: the main future drops its work at the `select!`, then `runtime.shutdown_timeout`, `bake.rs:275-293`); `gone` (bake's `std::process::exit`, `bake.rs:292`, or a crash) | `SHUTDOWN_GRACE` and bake's `STOP_GRACE` expiring with a task still running (drops are synchronous and short); bake's fallback `exit` in the signal task (`bake.rs:232-235`) when the work does not yield within `STOP_GRACE` |
| `reusedKill` | a `kill_group` (`runner.rs:496-504`) sent to a pgid whose leader was already reaped, whose number the kernel may have reused | the pid allocator |
| `flight[c]`, `cell[f]`, `initer[f]` | FV2's narration single-flight: the `OnceCell` per cache key (`cairn-narrate/src/narration/mod.rs:178`, `get_or_init` at `:298`; lines at FV6, #251) whose initialiser calls `provider.complete` (`:349`). A returned value, `Ok` or `Err`, sets the cell; a dropped initialiser leaves it empty for the next waiter | the `in_flight` map and `FlightGuard` (`:306`, `:381`, and `narration/flights.rs`): a `std` mutex held only between awaits; the SQLite cache's `Mutex<Connection>` (`cairn-store/src/lib.rs:134`), taken only inside `spawn_blocking`, never while `call_lock` is held. FV2 models these |
| `how[c]` | how the call ended: `Ok`, an `Err` (`NotInstalled`, `Io`, `Timeout`), or the future dropped | the error's text |

### Actions

| Model | Rust |
| --- | --- |
| `Begin`, `CellWake` | `Narrator::outcome` → `join` → `cell.get_or_init` (`narration/mod.rs:281-303`, at FV6) |
| `Locate` | `self.binary().ok_or(NotInstalled)` (`claude_code.rs:173-175`, `binary` at `:98`) |
| `Enqueue`, `Acquire` | `runner::call_lock(&bin).lock_owned()` under `tokio::time::timeout(req.timeout, ..)` (`claude_code.rs:205-208`) |
| `MakeScratch` | `self.scratch(&req.repos)?` and writing the system prompt (`claude_code.rs:209-220`); either may fail with `Io` |
| `Spawn` | `spawn_retrying(&mut cmd)` (`runner.rs:328`, `:438-451`): exec resolves the spelling now; a missing file is `NotFound` |
| `Register` | `GroupGuard::new(group)` (`runner.rs:339`, `:473-478`). No `.await` lies between the spawn and this step, so the future cannot be dropped in between, but another thread can run |
| `Fork`, `Escape`, `LeaderExits`, `HelperExits` | the agent and its helper (not Cairn's code). `Escape` is `setsid()`/`setpgid()` |
| `Observe` | `leader_exited(pid).await` returns (`runner.rs:352-354`) |
| `DropGuard` | `drop(guard)` in `waited` (`runner.rs:361`): unlist from `RUNNING`, then `kill_group`, before the reap |
| `Reap` | `child.wait().await` (`runner.rs:362`) |
| `Drain` | the grace period: `stdout.finish(grace)` and `stderr.finish(grace)`, `grace = min(PIPE_GRACE, time left)` but at least 100 ms (`runner.rs:369-374`, `:424-433`); then `run` returns `Ok` and `drop(scratch)` (`claude_code.rs:240`) |
| `IoError` | `waitid` or `child.wait` fails (`runner.rs:353`, `:362`) |
| `Timeout` | `tokio::time::timeout` fires: on the lock wait (`claude_code.rs:206`) or on `waited` (`runner.rs:366`). The grace period is not under it |
| `Drop` | the caller drops the future at an await point (an HTTP client gone, a `select!` lost, runtime shutdown) |
| `ClGuard` → `ClChild` → `ClScratch` → `ClLock` → `ClCell` | the drops, in the order Rust runs them when the future ends at an await point: `run`'s future (`GroupGuard`, then the `Child` with `kill_on_drop`, `runner.rs:323`), then `scratch`, then `_one_at_a_time` (declared first, dropped last), then the narration cell. Each step skips what does not apply (a call that ended before spawning has no guard) |
| `OrphanReap` | tokio reaps a dropped, unreaped `Child` from its orphan queue |
| `Interrupt`, `KillGrabbed` | `kill_running` (`runner.rs:459-464`): take `RUNNING` under its lock, then `kill_group` each pgid without it. Called by `serve.rs:368` and `bake.rs:231` (after #260) |
| `Shutdown` | serve: `runtime.shutdown_timeout` drops every task; bake (after #260): the signal task sends the exit code to the main future (`bake.rs:232`), whose `select!` drops the work (`:275-279`; a code sent while the work finished without yielding is read at `:282-283`), then `runtime.shutdown_timeout` (`:291`). `Drop` is then fair |
| `Exit` | bake (after #260): `std::process::exit(code)` once every call has ended (`bake.rs:292`). `EXIT_MODE = "bake-exit"` is bake before the fix, `exit` right after `kill_running` with no destructor run; only the mutations `BakeExit.cfg` and `BakeRace.cfg` use it |
| `Crash` | Cairn killed outright (SIGKILL, OOM killer, abort) |
| `Retarget`, `Vanish` | the CLI updating itself (symlink pointed at a new version) or being reinstalled (file briefly missing) |

### Left out on purpose

- Time. Timeouts and the grace period are events that may happen at any await point they
  cover. A `SIGKILL` kills at once; in the kernel a process may finish its current system
  call first, which no property here depends on.
- `detect` (`run_quick`, `claude_code.rs:120-134`) does not take `call_lock`, so a
  `--version` or `auth status` process may run beside a `-p` call. That is by design
  (detection is short and read-only) and not a "call" in the sense of the property.
- One Cairn process. `LOCKS` is per process: a `cairn bake` and a `cairn serve` on one
  machine each have their own lock.
- The environment, prompt and arguments (R3 is covered by tests, not by this model).
- The stdin writer task and the two pipe readers. They hold no lock; once the group is
  dead their pipes close. A reader left on a pipe held by an escaped helper is aborted
  after the grace period on the normal path and detached on the others.
- The Ollama provider (HTTP, its own `GATE`) and the server's `DETECTING` and `CHECKING`
  mutexes (`cairn-server/src/routes/agents.rs:109`, `:224`), which are held around
  detection only and never around `complete`.

## Properties

| Name | Kind | Says |
| --- | --- | --- |
| `OneCallPerBinary` | invariant | two calls whose providers locate the same path never have processes running at once, also across an update that retargets a symlink in it |
| `NoOrphan` | invariant | once a call has ended (its future completed or was dropped, or Cairn is gone), none of its processes runs |
| `ScratchRemoved` | invariant | once a call has ended, its scratch directory is gone |
| `KillOnlyLiveGroups` | invariant | `kill_group` is never sent to a pgid whose leader was already reaped |
| `LockSane` | invariant | a lock's holder is one of its callers, in a state that holds it |
| `WaiterRuns` | liveness | a caller waiting on `call_lock` gets it however the holder ends (including a dropped future), unless it is itself dropped or times out |
| `EveryCallEnds` | liveness | every call that starts ends; this also rules out a deadlock between FV2's narration cells and `call_lock` |
| deadlock | TLC | no reachable state has no next step |

Fairness: a task that can make progress is polled, the timer fires, and on serve's
shutdown the runtime drops every task. The agent, the user, the filesystem and signals
get no fairness: an agent may hang forever, which the timeout must cover.

## What we expected before checking

From reading the code, before running TLC:

- **Expected to hold:** all invariants with stable files, no escape and Cairn not
  exiting; the liveness properties (tokio's mutex is fair, and every holder ends because
  `run` is under a timeout and the grace period is bounded); no deadlock with FV2's
  locks (the only lock held across an await while `call_lock` is awaited is a narration
  cell, and nothing awaits a cell while holding `call_lock`).
- **Expected to fail** (before the fixes; see the results for what holds now):
  - `OneCallPerBinary` when the `claude` symlink is pointed at a new version during a
    call: `canonicalize` is computed per call, so calls before and after an update get
    two locks. Also when `canonicalize` fails and the fallback key differs.
  - `NoOrphan` when a helper calls `setsid()`: the code kills a process group, and the
    `PIPE_GRACE` comment already says something can escape it.
  - `ScratchRemoved` in `cairn bake` on Ctrl-C or SIGTERM: `std::process::exit` runs no
    destructor.
  - `NoOrphan` in bake for a child spawned but not yet in `RUNNING` when `kill_running`
    takes the list.
  - `KillOnlyLiveGroups`: `kill_running` kills after releasing `RUNNING`'s lock, so the
    call may unlist, kill and reap its own group in between.

## Results

`./check.sh` runs every config and compares the outcome with the expectation below; it
exits non-zero if any differs. Distinct states are from one run (2 workers, about 15 minutes in
all, on a shared 4-core machine, and up to 35 when it is busy; `Serve.cfg` is most of it); for a violated config TLC stops at the first violation, so its
count varies a little between runs.

| Config | Environment | Checks | Result | Distinct states |
| --- | --- | --- | --- | --- |
| `Runner.cfg` | 3 calls, 2 flights, a symlink and its file, stable; Cairn stays up | all invariants, deadlock | **holds** | 1,814,336 |
| `Serve.cfg` | as above, plus serve's Ctrl-C (kill_running, runtime shutdown) | all invariants but `KillOnlyLiveGroups`, deadlock | **holds** | 13,539,644 |
| `Live.cfg` | 2 calls, serve's shutdown, waiters without a timeout | `WaiterRuns`, `EveryCallEnds` | **holds** | 706,640 |
| `Update.cfg` | the symlink may be retargeted | all invariants, deadlock | **holds** (bug #259 fixed) | 433,014 |
| `UpdateCanonical.cfg` | as `Update.cfg`, with the lock keyed on `canonicalize()` as before the fix (a mutation) | `OneCallPerBinary` | violated, as it must be: **bug #259** | 94,466 |
| `Vanish.cfg` | a file may vanish and come back | all invariants, deadlock | **holds** (fixed with #259) | 119,384 |
| `Escape.cfg` | a helper may call `setsid()` | `NoOrphan` | violated: **#261**, reproduced; a documented limit on Unix (below) | 23,118 |
| `Bake.cfg` | bake's Ctrl-C/SIGTERM | all invariants but `KillOnlyLiveGroups`, deadlock | **holds** (bug #260 fixed) | 372,020 |
| `BakeExit.cfg` | as `Bake.cfg`, with bake exiting right after `kill_running` as before the fix (a mutation) | `ScratchRemoved` | violated, as it must be: **bug #260** | 2,027 |
| `BakeRace.cfg` | the same mutation | `NoOrphan` | violated, as it must be: real before the fix, not reproduced (below) | 3,333 |
| `Crash.cfg` | Cairn killed outright | `NoOrphan` | violated: out of scope on Unix (below) | 126 |
| `KillReuse.cfg` | serve's Ctrl-C/SIGTERM | `KillOnlyLiveGroups` | violated: real but harmless in practice (below) | 28,561 |

Each hazard config checks only the property it is about, so TLC prints that property's
shortest trace. Together they also show the base results are not vacuous: the same model
finds a violation as soon as the environment allows one.

### Confirmed bugs (reproduced with a failing Rust test, gated on `CAIRN_FV_BUGS=1` until fixed)

- **#259, `call_lock` across an update (fixed).** Call 1 locates `claude` (a symlink to
  version 1), takes the lock keyed on version 1 and runs. An update points the symlink at
  version 2. Call 2 locates the same `claude`, canonicalizes it to version 2, takes a
  different lock and runs beside call 1. Fix: `lock_key` keys on the path as located,
  resolving nothing, so no update of a symlink in it (the file or a directory) changes
  the key (`Update.cfg` holds; `UpdateCanonical.cfg` keeps the old key as a mutation that
  must fail). The test,
  `crates/cairn-agent/tests/fv_FV3_runner.rs::one_call_per_binary_across_an_update_of_its_symlink`,
  is no longer gated.
- **#260, bake leaves the scratch directory (fixed).** Bake's call creates its scratch
  directory and runs; SIGTERM runs `kill_running` and then `std::process::exit`, which
  runs no destructor, so the directory stays. Fix: the signal task hands the exit code to
  the main future, whose `select!` drops the work (so the call's `GroupGuard` and
  `Scratch` run their drops), then the runtime shuts down and bake exits with the code
  (`Bake.cfg` holds; `BakeExit.cfg` keeps the old exit as a mutation that must fail).
  The test, no longer gated:
  `crates/cairn-cli/tests/fv_FV3_bake_scratch.rs::sigterm_in_bake_removes_the_scratch_directory_of_the_call_in_flight`.
- **#261, a helper that leaves the group (a documented limit, not fixed).** The agent
  starts a helper that calls `setsid()`, then exits; `run` kills the group, which no
  longer holds the helper. The test,
  `crates/cairn-agent/tests/fv_FV3_runner.rs::a_helper_that_leaves_the_group_outlives_the_call`,
  is no longer gated. It asserts the limit: the helper outlives the call. If that ever
  stops being true, the test fails, and this entry, the runner's module docs and
  `Escape.cfg`'s expectation are updated. See "A helper that leaves the group" below for
  what happens on each system and the fixes that were not taken.

### Violations not filed as bugs, and why

- **`Vanish.cfg` (fixed with #259).** With the old key, the fallback differed from the
  canonical key only when `canonicalize` failed, which in practice means the file was
  missing. Then `locate` had already refused the call (`NotInstalled`) or the spawn
  failed (`NotFound`). Two calls ran at once only if the file vanished between `locate`
  and `call_lock` and was back before the spawn: two races of microseconds in a row. The
  new key does not depend on the file being there, so `Vanish.cfg` now holds.
- **`BakeRace.cfg` (fixed with #260).** Trace, before the fix: a call spawns its child; before `GroupGuard::new` lists it,
  SIGTERM's handler runs `kill_running` (the list is empty) and `exit`. The child runs
  on. The window is a few instructions between `cmd.spawn()` returning and the push into
  `RUNNING`, with no await, on another thread. A test cannot aim a signal into it without
  a hook in the code, so it is not reproduced. The fix for #260 (bake shutting down like
  serve, so the call's future is dropped) closes it as well: the guard then kills the
  group whatever `kill_running` saw, and `Bake.cfg` checks `NoOrphan`.
- **`KillReuse.cfg`.** Trace: `kill_running` takes `RUNNING`; before it kills a pgid, that
  call unlists itself, kills its own group, and its leader is reaped; then
  `kill_running` sends `SIGKILL` to that pgid. That number names a group again only if
  the kernel hands out the same pid in that window, which on Linux needs the pid counter
  to wrap (`pid_max` is 32,768 to 4,194,304) within microseconds. Not
  reproducible; harmless in practice. Killing while still holding `RUNNING`'s lock would
  close it, because a call unlists itself (under that lock) before it reaps.
- **`Crash.cfg`.** When Cairn is killed outright, no Cairn code runs, and on Unix nothing
  kills a process group whose parent died. The runner's docs promise the kill on exit,
  timeout and drop, not on Cairn's own death. On Linux, `PR_SET_PDEATHSIG` would end the
  leader (not its helpers). On Windows the job object does this already (below).

## What "one call per binary" means

`call_lock` keys on `lock_key(program)`: the path as the provider located it, made
absolute, with nothing resolved. So:

- Calls before and after an update share one lock, whether the update points the
  `claude` symlink at a new version or moves a symlinked directory on `PATH` (a Nix
  profile, a `current` directory): #259, `Update.cfg`, and the tests
  `one_call_per_binary_across_an_update_of_its_symlink` and
  `one_call_per_binary_across_an_update_of_its_directory`. So do calls during a
  reinstall that removes the file for a moment (`Vanish.cfg`).
- Two spellings of one binary (a symlink and its target, `bin/../bin/claude`, a path
  through a symlinked directory) get two locks. Before the fix a symlink and its target
  shared one, as long as the link did not change. This would matter only if one Cairn
  process were configured with two spellings of one CLI. It is not: each provider
  locates its CLI the same way on every call (`CAIRN_CLAUDE_BIN` or `PATH`), so in
  Cairn "one call per binary" is ARCHITECTURE.md's "one call at a time per provider".
  The model's `SameBinary` says the same: two calls name one binary when their paths
  are equal.
- Resolving only the directory (canonicalize the parent, keep the file name) would keep
  `bin/../bin/claude` and a symlinked directory on one lock, but an update that moves a
  symlinked directory on `PATH` would split the lock again, so it was not taken.
- A lock per provider id would match ARCHITECTURE.md's words exactly, but it would also
  make tests with separate `fake-agent` binaries, which run in parallel in one test
  process, wait for one another, so it was not taken either.

## A helper that leaves the group (#261)

The runner's module docs state the limit: on Unix, a process the agent starts that calls
`setsid()` or `setpgid()` is not killed, and it can outlive the call and Cairn.
`Escape.cfg` stays violated, as the model of that limit.

- **Linux.** When the agent exits, the kernel re-parents the helper to the nearest
  ancestor that is a child subreaper (`systemd --user`, a container's init), or else to
  `init`. It runs until it exits by itself. If it holds the agent's stdout or stderr,
  `run` stops waiting for them after `PIPE_GRACE` (`runner.rs:320`, after #261) and returns what
  arrived.
- **macOS.** It is the same, except that macOS has no subreaper: the helper goes to
  `launchd`. macOS offers neither a subreaper nor cgroups, so Cairn has no way to reach
  it either.
- **Windows.** The limit does not apply (see below).
- **How likely.** Cairn runs Claude Code with no tools and no MCP servers, so the model
  cannot start one. The developer's own hooks still run (Cairn never passes `--bare`,
  which would need an API key): a user-level `SessionStart` hook in
  `~/.claude/settings.json` that starts a background process with `setsid` (`nohup`
  alone keeps it in the group, which is killed) leaves one behind on every call. So may another adapter's CLI (Codex, Gemini), a
  future version, or a background updater; Node's `spawn(..., { detached: true })`
  calls `setsid()`.

These Linux fixes were considered and not taken:

- **Making Cairn a child subreaper** (`prctl(PR_SET_CHILD_SUBREAPER)`). Escaped helpers
  would come back to Cairn, but the setting is process-wide. Every orphan of every
  process Cairn starts, `graphify` and `git` included, would come back too. Cairn could
  not tell which call a re-parented process came from, or tell it from a child that
  another thread has just spawned. Its zombies would pile up in a long `cairn serve`
  unless Cairn reaped with `waitpid(-1)`, which would take exit statuses that tokio and
  `std::process` wait for.
- **A small subreaper between Cairn and each agent.** It is robust, but it needs a
  program to run. Re-executing Cairn does not work: the runner is a library, and in the
  tests `current_exe` is the test binary. Shipping a helper binary is a packaging
  change. Forking it in `pre_exec` means running a reaper loop in a forked child of a
  multi-threaded process, with only async-signal-safe calls and much `unsafe`.
- **A cgroup per call.** It is the most robust, but it needs cgroup v2 delegated to the
  user, which depends on how the system is set up.
- **A seccomp filter that refuses `setsid` and `setpgid` in the agent's tree.** It needs
  no privileges (`PR_SET_NO_NEW_PRIVS`) and is inherited by every descendant, but it
  changes what the agent may do. A CLI that spawns a detached helper would get `EPERM`
  and might fail, so it is a product decision, not a bug fix. It would also need raw BPF
  for each architecture, or a crate such as `seccompiler` (Apache-2.0). The `libseccomp`
  crate is LGPL, which needs the owner's agreement.

## Windows (not modelled)

Windows is a preview target; FV3 models Unix. What differs (`job.rs`, `runner.rs:327`,
`:335-336`, `:506-536`):

- The child starts suspended, is put in its own job object, then resumed, so every process
  it starts is in the job. There is no breakaway flag: **#261 cannot happen**.
- The job has `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, and Cairn holds its only handle. When
  Cairn exits or crashes the handle closes and the job dies: `Crash.cfg` and
  `BakeRace.cfg` do not apply to the processes. Since the fix for #260, bake drops the
  call's `Scratch` before it exits, as on Unix; its removal can still fail right after
  the kill (below).
- `GroupGuard` holds a job id (a counter), not a pid, and `kill_group` looks the job up in
  `JOBS`. `KillReuse.cfg` cannot happen; `run` can reap the child before dropping the guard.
- `contain` runs between the spawn and `GroupGuard::new`; if it fails, the suspended child
  is dropped and `kill_on_drop` ends it before it ran.
- `TerminateJobObject` does not wait for the processes to exit, and Windows refuses to
  delete a directory that is some process's working directory. A `Scratch` dropped right
  after the kill can therefore fail to be removed (`TempDir` ignores the error). Worth a
  Windows test once Windows is more than a preview.
- `kill_on_drop` and `call_lock` work the same way.

## Checked on the code (FV6)

`crates/cairn-agent/tests/runner_interleavings.rs` runs seeded schedules of two to four
`fake-agent` calls through the real `ClaudeCode::complete` and `runner::run`, under a
real multi-thread tokio runtime (neither loom nor shuttle can run `tokio::process`).
Every call goes through one `bin/claude` symlink that it points at its own agent first
(quick, slow, failing, hanging with a helper, leaving a helper behind), as an updating
CLI would; a seed also sets each call's start, timeout and whether its future is
dropped, and whether `kill_running` comes. 12 schedules in `cargo test`, 200 in
`scripts/verify.sh schedules-runner`.

| Property | On the code |
| --- | --- |
| `OneCallPerBinary` | asserted from `/proc`: never two agents alive at once (seen twice, 20 ms apart) |
| `NoOrphan` | asserted once every call has ended: no agent or helper left (#261's escaping helper, a documented limit, is not scheduled) |
| `ScratchRemoved` | asserted once every call has ended: the scratch root is empty |
| `EveryCallEnds`, `WaiterRuns` | asserted in bounded form: each call ends within its timeout and the pipe grace |
| `KillOnlyLiveGroups`, `LockSane` | not visible from outside the runner: not asserted |

Reverting the fix of #259 locally (`lock_key` back to `canonicalize`) fails seed 0 with
`OneCallPerBinary`. The fix of #260 is in `bake.rs`, which these schedules do not run
(they end calls the way `serve` and bake after the fix do: `kill_running`, then the
futures are dropped); `cairn-cli/tests/fv_FV3_bake_scratch.rs` guards it.

## Running it

```bash
TLA2TOOLS=/path/to/tla2tools.jar ./check.sh          # every config, about 15 minutes (Serve is most of it)
TLA2TOOLS=/path/to/tla2tools.jar ./check.sh Update   # one config
```

Needs Java 11 or later and `tla2tools.jar` (MIT). `TLC_WORKERS` sets the number of TLC
workers (default 2); `TLC_JAVA_OPTS` passes options to java, such as
`-Xmx2g -XX:MaxDirectMemorySize=1g` to keep `Serve.cfg` within about 3 GB. The reproducing tests:

```bash
CAIRN_FV_BUGS=1 cargo test -p cairn-agent --test fv_FV3_runner
cargo test -p cairn-cli --test fv_FV3_bake_scratch     # #260, fixed: not gated
```

When a mapped Rust item changes, update the table and the spec in the same pull request.
When one of the bugs is fixed, update the model (`LockKey`, `Exit`, or the escape note
on `Escape` in `Runner.tla`),
flip its config's expectation in `check.sh` to `pass`, and drop the test's `#[ignore]`.
