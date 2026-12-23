------------------------------- MODULE Runner -------------------------------
(***************************************************************************)
(* The agent runner on Unix: one call per binary at a time (`call_lock`),  *)
(* each call's process group, its scratch directory, and every way a call  *)
(* ends (exit, timeout, I/O error, a dropped future, `kill_running`, the   *)
(* pipe grace period, and Cairn itself exiting).                           *)
(*                                                                         *)
(* README.md maps every variable and action to the Rust item it stands     *)
(* for, at commit ca073a8, and says what the model leaves out. A proof      *)
(* here covers this model, not the code.                                    *)
(*                                                                         *)
(* A "call" is one narration request. Calls with the same flight key share *)
(* one provider call through the narration's `OnceCell` (FV2); the one     *)
(* that runs the cell's initialiser goes on to `complete`, which takes     *)
(* `call_lock`. That is the only lock order there is: cell, then call_lock. *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    Calls,          \* call ids (model values)
    Files,          \* the binaries on disk, named by their canonical paths
    Link,           \* one more spelling: a path through a symlink (the file
                    \* or a directory on it) to one of Files
    Flights,        \* narration cache keys (FV2's single-flight cells)
    RETARGET,       \* the symlink may be pointed at another file (an update)
    VANISH,         \* a file may disappear and come back (a reinstall)
    ESCAPE,         \* a grandchild may leave the process group (setsid)
    EXIT_MODE,      \* how Cairn ends: "none", "serve", "bake", "crash", or
                    \* "bake-exit" (bake before #260 was fixed: a mutation)
    WAITER_TIMEOUT, \* a caller waiting on call_lock may time out
    KEY_MODE        \* call_lock's key: "path" (the fix for #259) or
                    \* "canonical" (before it: a mutation that must fail)

Spellings == Files \cup {Link}
None == "none"

VARIABLES
    path,       \* path[c]: the spelling call c's provider locates
    flight,     \* flight[c]: the narration key call c asks for
    target,     \* target[s]: the file spelling s resolves to now
    present,    \* present[f]: file f exists
    pc,         \* where call c is
    how,        \* how call c ended: "ok", "err", "timeout", "dropped"
    key,        \* key[c]: the call_lock key c computed
    queue,      \* queue[k]: callers waiting on call_lock k, oldest first
    holder,     \* holder[k]: the caller holding call_lock k, or None
    cell,       \* cell[f]: "empty" or "set" (the flight's OnceCell)
    initer,     \* initer[f]: the call running the cell's initialiser, or None
    ran,        \* ran[c]: the file c's child executes, or None
    leader,     \* leader[c]: "none", "alive", "zombie" or "reaped"
    gc,         \* gc[c]: the grandchild: "none", "alive" or "dead"
    inGroup,    \* inGroup[c]: the grandchild is still in c's process group
    scratch,    \* scratch[c]: "none", "present" or "removed"
    running,    \* RUNNING: the calls whose group is listed
    grabbed,    \* the groups kill_running took and has not killed yet
    cairn,      \* "up", "stopping", "shutdown" or "gone"
    reusedKill  \* a kill_group was sent to a reaped leader's pgid

vars == <<path, flight, target, present, pc, how, key, queue, holder, cell,
          initer, ran, leader, gc, inGroup, scratch, running, grabbed, cairn,
          reusedKill>>

PCs == {"idle", "cellwait", "locate", "locking", "waiting", "holding",
        "scratched", "spawned", "running", "exited", "killed", "draining",
        "cl_guard", "cl_child", "cl_scratch", "cl_lock", "cl_cell", "done"}

TypeOK ==
    /\ path \in [Calls -> Spellings]
    /\ flight \in [Calls -> Flights]
    /\ target \in [Spellings -> Files]
    /\ present \in [Files -> BOOLEAN]
    /\ pc \in [Calls -> PCs]
    /\ how \in [Calls -> {None, "ok", "err", "timeout", "dropped"}]
    /\ key \in [Calls -> Spellings \cup {None}]
    /\ queue \in [Spellings -> Seq(Calls)]
    /\ holder \in [Spellings -> Calls \cup {None}]
    /\ cell \in [Flights -> {"empty", "set"}]
    /\ initer \in [Flights -> Calls \cup {None}]
    /\ ran \in [Calls -> Files \cup {None}]
    /\ leader \in [Calls -> {"none", "alive", "zombie", "reaped"}]
    /\ gc \in [Calls -> {"none", "alive", "dead"}]
    /\ inGroup \in [Calls -> BOOLEAN]
    /\ scratch \in [Calls -> {"none", "present", "removed"}]
    /\ running \subseteq Calls
    /\ grabbed \subseteq Calls
    /\ cairn \in {"up", "stopping", "shutdown", "gone"}
    /\ reusedKill \in BOOLEAN

Init ==
    /\ path \in [Calls -> Spellings]
    /\ flight \in [Calls -> Flights]
    /\ \E f \in Files : target = [s \in Spellings |-> IF s = Link THEN f ELSE s]
    /\ present = [f \in Files |-> TRUE]
    /\ pc = [c \in Calls |-> "idle"]
    /\ how = [c \in Calls |-> None]
    /\ key = [c \in Calls |-> None]
    /\ queue = [k \in Spellings |-> <<>>]
    /\ holder = [k \in Spellings |-> None]
    /\ cell = [f \in Flights |-> "empty"]
    /\ initer = [f \in Flights |-> None]
    /\ ran = [c \in Calls |-> None]
    /\ leader = [c \in Calls |-> "none"]
    /\ gc = [c \in Calls |-> "none"]
    /\ inGroup = [c \in Calls |-> FALSE]
    /\ scratch = [c \in Calls |-> "none"]
    /\ running = {}
    /\ grabbed = {}
    /\ cairn = "up"
    /\ reusedKill = FALSE

(***************************************************************************)
(* Helpers                                                                 *)
(***************************************************************************)

\* `call_lock`'s key. "path": `lock_key`, the path as located, which no
\* update or reinstall changes. "canonical": the key before #259 was fixed,
\* canonicalize() or the path as given when that fails.
LockKey(c) ==
    IF KEY_MODE = "path" THEN path[c]
    ELSE IF present[target[path[c]]] THEN target[path[c]] ELSE path[c]

Remove(s, x) == SelectSeq(s, LAMBDA y : y # x)

\* SIGKILL to c's process group: the leader if it still runs, and the
\* grandchild if it is still in the group. A pgid whose leader was reaped
\* may name someone else's group by now.
KillGroup(c) ==
    /\ leader' = [leader EXCEPT ![c] = IF @ = "alive" THEN "zombie" ELSE @]
    /\ gc' = [gc EXCEPT ![c] = IF @ = "alive" /\ inGroup[c] THEN "dead" ELSE @]
    /\ reusedKill' = (reusedKill \/ leader[c] = "reaped")

Alive(c) == leader[c] = "alive" \/ gc[c] = "alive"

\* A call is still a live task of Cairn's (not ended, Cairn not gone).
CanStep == cairn # "gone"

\* Await points where the caller's future may be dropped.
DropPoints == {"cellwait", "waiting", "scratched", "running", "killed",
               "draining"}

\* Await points covered by the request's timeout.
TimeoutPoints == (IF WAITER_TIMEOUT THEN {"waiting"} ELSE {})
                 \cup {"running", "killed"}

\* Where a call goes when it stops early, by what it holds at that point.
CleanupFrom(p) ==
    CASE p = "running"                      -> "cl_guard"   \* guard alive
      [] p \in {"killed", "draining"}       -> "cl_child"   \* guard dropped
      [] p \in {"scratched", "holding"}     -> "cl_scratch" \* no child yet
      [] p = "waiting"                      -> "cl_lock"
      [] p \in {"locate", "locking"}        -> "cl_cell"
      [] OTHER                              -> "done"

(***************************************************************************)
(* A call's own steps                                                      *)
(***************************************************************************)

\* A request arrives: read the cell, join the flight or start it.
Begin(c) ==
    /\ pc[c] = "idle" /\ cairn \in {"up", "stopping"}
    /\ LET f == flight[c] IN
       IF cell[f] = "set" THEN
            /\ pc' = [pc EXCEPT ![c] = "done"] /\ how' = [how EXCEPT ![c] = "ok"]
            /\ UNCHANGED initer
       ELSE IF initer[f] = None THEN
            /\ initer' = [initer EXCEPT ![f] = c]
            /\ pc' = [pc EXCEPT ![c] = "locate"] /\ UNCHANGED how
       ELSE /\ pc' = [pc EXCEPT ![c] = "cellwait"] /\ UNCHANGED <<initer, how>>
    /\ UNCHANGED <<path, flight, target, present, key, queue, holder, cell,
                   ran, leader, gc, inGroup, scratch, running, grabbed, cairn,
                   reusedKill>>

\* A follower waiting on the cell: the value arrives, or the initialiser was
\* dropped and this caller runs its own.
CellWake(c) ==
    /\ pc[c] = "cellwait" /\ CanStep
    /\ LET f == flight[c] IN
       IF cell[f] = "set" THEN
            /\ pc' = [pc EXCEPT ![c] = "done"] /\ how' = [how EXCEPT ![c] = "ok"]
            /\ UNCHANGED initer
       ELSE /\ initer[f] = None
            /\ initer' = [initer EXCEPT ![f] = c]
            /\ pc' = [pc EXCEPT ![c] = "locate"] /\ UNCHANGED how
    /\ UNCHANGED <<path, flight, target, present, key, queue, holder, cell,
                   ran, leader, gc, inGroup, scratch, running, grabbed, cairn,
                   reusedKill>>

\* `binary()`: `locate` finds an executable file, or the call fails.
Locate(c) ==
    /\ pc[c] = "locate" /\ CanStep
    /\ IF present[target[path[c]]]
       THEN pc' = [pc EXCEPT ![c] = "locking"] /\ UNCHANGED how
       ELSE pc' = [pc EXCEPT ![c] = "cl_cell"] /\ how' = [how EXCEPT ![c] = "err"]
    /\ UNCHANGED <<path, flight, target, present, key, queue, holder, cell,
                   initer, ran, leader, gc, inGroup, scratch, running, grabbed,
                   cairn, reusedKill>>

\* `call_lock(&bin)` computes the key; the first poll of `lock_owned()`
\* joins the lock's queue.
Enqueue(c) ==
    /\ pc[c] = "locking" /\ CanStep
    /\ LET k == LockKey(c) IN
       /\ key' = [key EXCEPT ![c] = k]
       /\ queue' = [queue EXCEPT ![k] = Append(@, c)]
    /\ pc' = [pc EXCEPT ![c] = "waiting"]
    /\ UNCHANGED <<path, flight, target, present, how, holder, cell, initer,
                   ran, leader, gc, inGroup, scratch, running, grabbed, cairn,
                   reusedKill>>

\* tokio's Mutex is fair: the oldest waiter gets the lock when it is free.
Acquire(c) ==
    /\ pc[c] = "waiting" /\ CanStep
    /\ LET k == key[c] IN
       /\ holder[k] = None /\ queue[k] # <<>> /\ Head(queue[k]) = c
       /\ holder' = [holder EXCEPT ![k] = c]
       /\ queue' = [queue EXCEPT ![k] = Tail(@)]
    /\ pc' = [pc EXCEPT ![c] = "holding"]
    /\ UNCHANGED <<path, flight, target, present, how, key, cell, initer, ran,
                   leader, gc, inGroup, scratch, running, grabbed, cairn,
                   reusedKill>>

\* `Scratch::create` (and writing the system prompt into it), or an I/O
\* error, such as a scratch root inside the analysed repository.
MakeScratch(c) ==
    /\ pc[c] = "holding" /\ CanStep
    /\ \/ /\ scratch' = [scratch EXCEPT ![c] = "present"]
          /\ pc' = [pc EXCEPT ![c] = "scratched"] /\ UNCHANGED how
       \/ /\ pc' = [pc EXCEPT ![c] = "cl_lock"] /\ how' = [how EXCEPT ![c] = "err"]
          /\ UNCHANGED scratch
    /\ UNCHANGED <<path, flight, target, present, key, queue, holder, cell,
                   initer, ran, leader, gc, inGroup, running, grabbed, cairn,
                   reusedKill>>

\* `spawn_retrying`: exec resolves the spelling now. A missing file is
\* NotFound; any other spawn error is Io.
Spawn(c) ==
    /\ pc[c] = "scratched" /\ CanStep
    /\ LET f == target[path[c]] IN
       \/ /\ present[f]
          /\ leader' = [leader EXCEPT ![c] = "alive"]
          /\ ran' = [ran EXCEPT ![c] = f]
          /\ pc' = [pc EXCEPT ![c] = "spawned"] /\ UNCHANGED how
       \/ /\ pc' = [pc EXCEPT ![c] = "cl_scratch"] /\ how' = [how EXCEPT ![c] = "err"]
          /\ UNCHANGED <<leader, ran>>
    /\ UNCHANGED <<path, flight, target, present, key, queue, holder, cell,
                   initer, gc, inGroup, scratch, running, grabbed, cairn,
                   reusedKill>>

\* `GroupGuard::new` lists the group in RUNNING. No await lies between the
\* spawn and this step, so the future cannot be dropped in between; another
\* thread (kill_running) can still run in between.
Register(c) ==
    /\ pc[c] = "spawned" /\ CanStep
    /\ running' = running \cup {c}
    /\ pc' = [pc EXCEPT ![c] = "running"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   cell, initer, ran, leader, gc, inGroup, scratch, grabbed,
                   cairn, reusedKill>>

\* `leader_exited` sees the leader gone (waitid NOWAIT: not reaped).
Observe(c) ==
    /\ pc[c] = "running" /\ CanStep /\ leader[c] = "zombie"
    /\ pc' = [pc EXCEPT ![c] = "exited"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   cell, initer, ran, leader, gc, inGroup, scratch, running,
                   grabbed, cairn, reusedKill>>

\* `drop(guard)` in `waited`: unlist, then kill the group, before reaping.
DropGuard(c) ==
    /\ pc[c] = "exited" /\ CanStep
    /\ running' = running \ {c}
    /\ KillGroup(c)
    /\ pc' = [pc EXCEPT ![c] = "killed"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   cell, initer, ran, inGroup, scratch, grabbed, cairn>>

\* `child.wait()` reaps the leader; its pid (and pgid) are free again.
Reap(c) ==
    /\ pc[c] = "killed" /\ CanStep
    /\ leader' = [leader EXCEPT ![c] = "reaped"]
    /\ pc' = [pc EXCEPT ![c] = "draining"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   cell, initer, ran, gc, inGroup, scratch, running, grabbed,
                   cairn, reusedKill>>

\* The pipes close, or PIPE_GRACE passes; `run` returns Ok.
Drain(c) ==
    /\ pc[c] = "draining" /\ CanStep
    /\ pc' = [pc EXCEPT ![c] = "cl_scratch"]
    /\ how' = [how EXCEPT ![c] = "ok"]
    /\ UNCHANGED <<path, flight, target, present, key, queue, holder, cell,
                   initer, ran, leader, gc, inGroup, scratch, running, grabbed,
                   cairn, reusedKill>>

\* The call stops early at an await point: it leaves the lock's queue if it
\* was waiting, then runs the drops for what it holds.
StopEarly(c, why) ==
    /\ pc' = [pc EXCEPT ![c] = CleanupFrom(pc[c])]
    /\ how' = [how EXCEPT ![c] = why]
    /\ queue' = IF pc[c] = "waiting"
                THEN [queue EXCEPT ![key[c]] = Remove(@, c)] ELSE queue
    /\ UNCHANGED <<path, flight, target, present, key, holder, cell, initer,
                   ran, leader, gc, inGroup, scratch, running, grabbed, cairn,
                   reusedKill>>

\* The request's timeout fires at an await point it covers.
Timeout(c) == pc[c] \in TimeoutPoints /\ CanStep /\ StopEarly(c, "timeout")

\* The caller drops the future at an await point (an HTTP client went away,
\* a `select!` lost, the runtime shut down).
Drop(c) == pc[c] \in DropPoints /\ CanStep /\ StopEarly(c, "dropped")

\* `waitid` or `child.wait` fails: `run` returns Io.
IoError(c) == pc[c] \in {"running", "killed"} /\ CanStep /\ StopEarly(c, "err")

(***************************************************************************)
(* Cleanup: the drops, in the order Rust runs them: `run`'s future         *)
(* (GroupGuard, then the Child with kill_on_drop), then `scratch`, then    *)
(* `_one_at_a_time`, then the narration cell.                              *)
(***************************************************************************)

ClGuard(c) ==
    /\ pc[c] = "cl_guard" /\ CanStep
    /\ running' = running \ {c}
    /\ KillGroup(c)
    /\ pc' = [pc EXCEPT ![c] = "cl_child"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   cell, initer, ran, inGroup, scratch, grabbed, cairn>>

\* kill_on_drop: SIGKILL to the leader's pid if it is not reaped yet; tokio
\* reaps it later (OrphanReap).
ClChild(c) ==
    /\ pc[c] = "cl_child" /\ CanStep
    /\ leader' = [leader EXCEPT ![c] = IF @ = "alive" THEN "zombie" ELSE @]
    /\ pc' = [pc EXCEPT ![c] = "cl_scratch"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   cell, initer, ran, gc, inGroup, scratch, running, grabbed,
                   cairn, reusedKill>>

ClScratch(c) ==
    /\ pc[c] = "cl_scratch" /\ CanStep
    /\ scratch' = [scratch EXCEPT ![c] = IF @ = "present" THEN "removed" ELSE @]
    /\ pc' = [pc EXCEPT ![c] = "cl_lock"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   cell, initer, ran, leader, gc, inGroup, running, grabbed,
                   cairn, reusedKill>>

ClLock(c) ==
    /\ pc[c] = "cl_lock" /\ CanStep
    /\ holder' = IF key[c] # None /\ holder[key[c]] = c
                 THEN [holder EXCEPT ![key[c]] = None] ELSE holder
    /\ pc' = [pc EXCEPT ![c] = "cl_cell"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, cell,
                   initer, ran, leader, gc, inGroup, scratch, running, grabbed,
                   cairn, reusedKill>>

\* `get_or_init`: a returned value (Ok or Err) sets the cell; a dropped
\* initialiser leaves it empty for the next waiter.
ClCell(c) ==
    /\ pc[c] = "cl_cell" /\ CanStep
    /\ LET f == flight[c] IN
       IF initer[f] = c THEN
            /\ initer' = [initer EXCEPT ![f] = None]
            /\ cell' = IF how[c] = "dropped" THEN cell
                       ELSE [cell EXCEPT ![f] = "set"]
       ELSE UNCHANGED <<initer, cell>>
    /\ pc' = [pc EXCEPT ![c] = "done"]
    /\ UNCHANGED <<path, flight, target, present, how, key, queue, holder,
                   ran, leader, gc, inGroup, scratch, running, grabbed, cairn,
                   reusedKill>>

CallStep(c) ==
    \/ CellWake(c) \/ Locate(c) \/ Enqueue(c) \/ Acquire(c) \/ MakeScratch(c)
    \/ Spawn(c) \/ Register(c) \/ Observe(c) \/ DropGuard(c) \/ Reap(c)
    \/ Drain(c) \/ IoError(c)
    \/ ClGuard(c) \/ ClChild(c) \/ ClScratch(c) \/ ClLock(c) \/ ClCell(c)

(***************************************************************************)
(* The processes, the filesystem and Cairn's own lifetime                  *)
(***************************************************************************)

ProcUnchanged == UNCHANGED <<path, flight, target, present, pc, how, key,
                             queue, holder, cell, initer, ran, scratch,
                             running, grabbed, cairn, reusedKill>>

\* The agent starts a helper; it inherits the process group.
Fork(c) ==
    /\ leader[c] = "alive" /\ gc[c] = "none"
    /\ gc' = [gc EXCEPT ![c] = "alive"] /\ inGroup' = [inGroup EXCEPT ![c] = TRUE]
    /\ UNCHANGED leader /\ ProcUnchanged

\* The helper calls setsid() or setpgid(): kill_group no longer reaches it.
\* Nothing in Cairn ends it then; that is a documented limit on Unix (#261,
\* the runner's module docs and README), so Escape.cfg stays violated.
Escape(c) ==
    /\ ESCAPE /\ gc[c] = "alive" /\ inGroup[c]
    /\ inGroup' = [inGroup EXCEPT ![c] = FALSE]
    /\ UNCHANGED <<leader, gc>> /\ ProcUnchanged

LeaderExits(c) ==
    /\ leader[c] = "alive"
    /\ leader' = [leader EXCEPT ![c] = "zombie"]
    /\ UNCHANGED <<gc, inGroup>> /\ ProcUnchanged

HelperExits(c) ==
    /\ gc[c] = "alive"
    /\ gc' = [gc EXCEPT ![c] = "dead"]
    /\ UNCHANGED <<leader, inGroup>> /\ ProcUnchanged

\* tokio's orphan queue reaps a dropped Child that was not waited for.
OrphanReap(c) ==
    /\ leader[c] = "zombie" /\ CanStep
    /\ pc[c] \in {"cl_scratch", "cl_lock", "cl_cell", "done"}
    /\ leader' = [leader EXCEPT ![c] = "reaped"]
    /\ UNCHANGED <<gc, inGroup>> /\ ProcUnchanged

\* An update points the symlink at another version.
Retarget ==
    /\ RETARGET
    /\ \E f \in Files \ {target[Link]} : target' = [target EXCEPT ![Link] = f]
    /\ UNCHANGED <<path, flight, present, pc, how, key, queue, holder, cell,
                   initer, ran, leader, gc, inGroup, scratch, running, grabbed,
                   cairn, reusedKill>>

\* A reinstall removes a file and writes it again.
Vanish ==
    /\ VANISH
    /\ \E f \in Files : present' = [present EXCEPT ![f] = ~@]
    /\ UNCHANGED <<path, flight, target, pc, how, key, queue, holder, cell,
                   initer, ran, leader, gc, inGroup, scratch, running, grabbed,
                   cairn, reusedKill>>

\* Ctrl-C or SIGTERM: kill_running takes RUNNING ...
Interrupt ==
    /\ EXIT_MODE \in {"serve", "bake", "bake-exit"} /\ cairn = "up"
    /\ cairn' = "stopping"
    /\ grabbed' = running /\ running' = {}
    /\ UNCHANGED <<path, flight, target, present, pc, how, key, queue, holder,
                   cell, initer, ran, leader, gc, inGroup, scratch, reusedKill>>

\* ... then kills each group it took, one by one, without the lock.
KillGrabbed(c) ==
    /\ c \in grabbed /\ CanStep
    /\ grabbed' = grabbed \ {c}
    /\ KillGroup(c)
    /\ UNCHANGED <<path, flight, target, present, pc, how, key, queue, holder,
                   cell, initer, ran, inGroup, scratch, running, cairn>>

\* serve: the runtime shuts down and drops every task (Drop is then fair).
\* bake: the handler tells the main future, which drops its work, then the
\* runtime shuts down. Calls may still take steps that do not await before
\* they are dropped, as in serve.
Shutdown ==
    /\ EXIT_MODE \in {"serve", "bake"} /\ cairn = "stopping" /\ grabbed = {}
    /\ cairn' = "shutdown"
    /\ UNCHANGED <<path, flight, target, present, pc, how, key, queue, holder,
                   cell, initer, ran, leader, gc, inGroup, scratch, running,
                   grabbed, reusedKill>>

\* bake: std::process::exit once the work and the runtime are gone. In the
\* mutation "bake-exit" (bake before #260 was fixed) it comes right after
\* kill_running, and no destructor runs. bake's fallback exit, for work that
\* does not yield within STOP_GRACE, is left out like serve's
\* SHUTDOWN_GRACE (see README).
Exit ==
    /\ \/ EXIT_MODE = "bake-exit" /\ cairn = "stopping" /\ grabbed = {}
       \/ EXIT_MODE = "bake" /\ cairn = "shutdown"
          /\ \A c \in Calls : pc[c] \in {"idle", "done"}
    /\ cairn' = "gone"
    /\ UNCHANGED <<path, flight, target, present, pc, how, key, queue, holder,
                   cell, initer, ran, leader, gc, inGroup, scratch, running,
                   grabbed, reusedKill>>

\* Cairn dies without running anything (SIGKILL, OOM, abort).
Crash ==
    /\ EXIT_MODE = "crash" /\ cairn = "up"
    /\ cairn' = "gone"
    /\ UNCHANGED <<path, flight, target, present, pc, how, key, queue, holder,
                   cell, initer, ran, leader, gc, inGroup, scratch, running,
                   grabbed, reusedKill>>

\* Nothing left to do: every call ended or never came, or Cairn is gone.
Terminated ==
    /\ (\A c \in Calls : pc[c] \in {"idle", "done"}) \/ cairn = "gone"
    /\ UNCHANGED vars

Next ==
    \/ \E c \in Calls :
          \/ Begin(c) \/ CallStep(c) \/ Timeout(c) \/ Drop(c)
          \/ Fork(c) \/ Escape(c) \/ LeaderExits(c) \/ HelperExits(c)
          \/ OrphanReap(c) \/ KillGrabbed(c)
    \/ Retarget \/ Vanish \/ Interrupt \/ Shutdown \/ Exit \/ Crash
    \/ Terminated

(***************************************************************************)
(* Fairness: a task that can make progress is polled; the timer fires; on  *)
(* shutdown the runtime drops every task. The agent itself, the user, the  *)
(* filesystem and signals get no fairness: they may never act.             *)
(***************************************************************************)
Fairness ==
    /\ \A c \in Calls :
          /\ WF_vars(CallStep(c))
          /\ WF_vars(Timeout(c))
          /\ WF_vars(KillGrabbed(c))
          /\ WF_vars(cairn = "shutdown" /\ Drop(c))
    /\ WF_vars(Shutdown)

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* Properties                                                              *)
(***************************************************************************)

\* Two calls name one binary when their providers locate the same path. That
\* is one configured CLI: one Cairn process locates each CLI the same way. A
\* symlink and the file it points at, configured separately, are two binaries
\* here (see README).
SameBinary(c1, c2) == path[c1] = path[c2]

\* Two calls to the same binary never have processes running at once.
OneCallPerBinary ==
    \A c1, c2 \in Calls :
        c1 # c2 /\ SameBinary(c1, c2) => ~(Alive(c1) /\ Alive(c2))

\* A call has ended once its future has completed or been dropped, or once
\* Cairn is gone.
Ended(c) == pc[c] = "done" \/ cairn = "gone"

\* No child or grandchild outlives the call that started it.
NoOrphan == \A c \in Calls : Ended(c) => ~Alive(c)

\* The scratch directory is removed in every way a call can end.
ScratchRemoved == \A c \in Calls : Ended(c) => scratch[c] # "present"

\* kill_group never targets a pgid whose leader was already reaped (and
\* whose number may have been reused).
KillOnlyLiveGroups == ~reusedKill

\* At most one holder per lock, and the holder is one of its callers.
LockSane ==
    \A k \in Spellings :
        holder[k] # None => key[holder[k]] = k /\ pc[holder[k]] \notin
            {"idle", "cellwait", "locate", "locking", "waiting", "done"}

\* A caller waiting on call_lock gets it, however the holder ends, unless it
\* is itself dropped or times out first.
WaiterRuns ==
    \A c \in Calls :
        pc[c] = "waiting" ~> (pc[c] = "holding" \/ how[c] \in {"dropped", "timeout"})

\* Every call that starts ends (this also rules out a deadlock between the
\* narration cells and call_lock).
EveryCallEnds ==
    \A c \in Calls : pc[c] # "idle" ~> (pc[c] = "done" \/ cairn = "gone")

\* Calls are interchangeable: safety runs may check one ordering of them.
CallSymmetry == Permutations(Calls)

=============================================================================
