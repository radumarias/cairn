------------------------------- MODULE Watch -------------------------------
(***************************************************************************)
(* The live refresh of `cairn serve`: crates/cairn-server/src/watch/.     *)
(*                                                                         *)
(* README.md beside this file maps every variable and action below to the *)
(* Rust item it stands for (path:line at commit ca073a8) and says what the *)
(* model leaves out. Read that table before trusting any result: a check  *)
(* covers this model, not the code.                                        *)
(*                                                                         *)
(* Processes:                                                              *)
(*   Env    file changes, lost events (Rescan), ignored-path noise.        *)
(*   Loop   `run`: first recv, debounce, start, collect the result.        *)
(*   Task   the `spawn_blocking` closure: graphify per member, merge,      *)
(*          load + build, swap. It can fail at every step or panic.        *)
(*   Tab    a browser tab: its first load, its event stream, reloads.      *)
(*   Warm   `warm_in_background` in routes/paths.rs.                       *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS
    Members,      \* watched directories; one element = a single repository
    System,       \* TRUE: a system (named members, system::refresh)
    MaxEdits,     \* how many file changes the environment makes
    MaxNoise,     \* how many events in ignored paths
    MaxFail,      \* how many failures (graphify, preflight, merge, load, panic)
    Cap,          \* capacity of the broadcast channel (64 in the code)
    Tabs,         \* browser tabs
    FixFirstOpen  \* proposed fix for bug 2: the tab reloads on its first open

ASSUME /\ System \in BOOLEAN /\ FixFirstOpen \in BOOLEAN
       /\ Members # {} /\ (~System => Cardinality(Members) = 1)
       /\ Cap >= 1 /\ MaxEdits >= 0 /\ MaxNoise >= 0 /\ MaxFail >= 0

Warm    == "warm"
Subs    == Tabs \cup {Warm}
Corrupt == -1          \* a graph.json that a failed or killed graphify left
NoView  == -2          \* a tab that has loaded nothing yet

VARIABLES
    \* Env
    src,        \* [Members -> Nat]  version of each member's source files
    edits, noise, fails,
    \* the unbounded mpsc channel from the notify callbacks
    chan,       \* Seq([m, k]), k \in {"path", "noise", "rescan"}
    \* Loop
    lpc,        \* "recv" | "debounce" | "running"
    touched,    \* members with an accepted change since the last start
    retry,      \* members to run again with the next refresh
    attempted,  \* the members of the refresh under way (`attempted`)
    \* Task (the spawn_blocking closure)
    bpc,        \* "none" | "graphify" | "merge" | "build" | "done"
    todo,       \* members whose graphify has not run yet in this refresh
    failed,     \* members whose graphify failed in this refresh
    result,     \* "none" | "ok" | "err" | "join"
    stale,      \* Failure::stale
    changedOut, \* the GraphUpdated `changed` list is non-empty
    \* on disk and in memory
    disk,       \* [Members -> Int]  graphify-out/graph.json of each member
    staged,     \* [Members -> Int]  the staged copies merge_current merges
    snap,       \* [Members -> Int]  the served snapshot (Arc under RwLock)
    running,    \* blocking refresh tasks alive
    \* the broadcast channel
    q,          \* [Subs -> Seq(event)]  what each receiver has not read
    lag,        \* [Subs -> BOOLEAN]     the receiver lost events
    sub,        \* [Subs -> BOOLEAN]     the receiver exists
    \* Tabs
    tpc,        \* [Tabs -> {"closed", "open"}]
    tview,      \* [Tabs -> [Members -> Int]]  the snapshot the tab shows
    tloaded,    \* [Tabs -> BOOLEAN]
    topened,    \* [Tabs -> BOOLEAN]  `opened` in live.svelte.ts
    treload,    \* [Tabs -> BOOLEAN]  live.version bumped, views not refetched
    \* Warm
    wpc,        \* "build" | "wait"
    wview,      \* the snapshot the warm paths were built from
    \* ghosts (no Rust counterpart; used by the properties)
    handed,     \* members handed to a refresh whose graphify has not
                \* succeeded since: their graph may be stale on disk
    inUpdate,   \* an UpdateStarted was sent and no terminal event yet
    builds      \* every whole build the snapshot was ever assigned from

env   == <<src, edits, noise, fails, chan>>
loop  == <<lpc, touched, retry, attempted>>
task  == <<bpc, todo, failed, result, stale, changedOut>>
store == <<disk, staged, snap, running>>
bc    == <<q, lag, sub>>
tab   == <<tpc, tview, tloaded, topened, treload>>
warmv == <<wpc, wview>>
ghost == <<handed, inUpdate, builds>>
vars  == <<env, loop, task, store, bc, tab, warmv, ghost>>

Msg(m, k)     == [m |-> m, k |-> k]
Accepted(msg) == msg.k \in {"path", "rescan"}
Ev(t, c)      == [t |-> t, c |-> c]
Zero          == [m \in Members |-> 0]

(* `events.send(ev)`: every live receiver gets it; a full one drops its    *)
(* oldest message and will see `Lagged` on its next recv.                  *)
Broadcast(ev) ==
    /\ q'   = [s \in Subs |->
                 IF ~sub[s] THEN q[s]
                 ELSE IF Len(q[s]) = Cap THEN Append(Tail(q[s]), ev)
                 ELSE Append(q[s], ev)]
    /\ lag' = [s \in Subs |-> lag[s] \/ (sub[s] /\ Len(q[s]) = Cap)]
    /\ UNCHANGED sub

TypeOK ==
    /\ src \in [Members -> 0..MaxEdits]
    /\ disk \in [Members -> {Corrupt} \cup 0..MaxEdits]
    /\ staged \in [Members -> {Corrupt} \cup 0..MaxEdits]
    /\ snap \in [Members -> {Corrupt} \cup 0..MaxEdits]
    /\ lpc \in {"recv", "debounce", "running"}
    /\ bpc \in {"none", "graphify", "merge", "build", "done"}
    /\ result \in {"none", "ok", "err", "join"}
    /\ touched \subseteq Members /\ retry \subseteq Members
    /\ handed \subseteq Members
    /\ \A s \in Subs : Len(q[s]) <= Cap

Init ==
    /\ src = Zero /\ edits = 0 /\ noise = 0 /\ fails = 0 /\ chan = <<>>
    /\ lpc = "recv" /\ touched = {} /\ retry = {} /\ attempted = {}
    /\ bpc = "none" /\ todo = {} /\ failed = {} /\ result = "none"
    /\ stale = {} /\ changedOut = FALSE
    /\ disk = Zero /\ staged = Zero /\ snap = Zero /\ running = 0
    /\ q = [s \in Subs |-> <<>>] /\ lag = [s \in Subs |-> FALSE]
    \* warm_in_background subscribes when the server starts
    /\ sub = [s \in Subs |-> s = Warm]
    /\ tpc = [t \in Tabs |-> "closed"]
    /\ tview = [t \in Tabs |-> [m \in Members |-> NoView]]
    /\ tloaded = [t \in Tabs |-> FALSE]
    /\ topened = [t \in Tabs |-> FALSE]
    /\ treload = [t \in Tabs |-> FALSE]
    /\ wpc = "build" /\ wview = [m \in Members |-> NoView]
    /\ handed = {} /\ inUpdate = FALSE /\ builds = {Zero}

-----------------------------------------------------------------------------
(* Env: the notify callbacks. *)

\* A file of member m changes and notify reports its path.
Edit(m) ==
    /\ edits < MaxEdits
    /\ src' = [src EXCEPT ![m] = @ + 1] /\ edits' = edits + 1
    /\ chan' = Append(chan, Msg(m, "path"))
    /\ UNCHANGED <<noise, fails, loop, task, store, bc, tab, warmv, ghost>>

\* A file of member m changes, the event is lost, notify asks for a rescan.
Lost(m) ==
    /\ edits < MaxEdits
    /\ src' = [src EXCEPT ![m] = @ + 1] /\ edits' = edits + 1
    /\ chan' = Append(chan, Msg(m, "rescan"))
    /\ UNCHANGED <<noise, fails, loop, task, store, bc, tab, warmv, ghost>>

\* A change in an ignored path (.git, graphify-out, target, a worktree...).
Noise(m) ==
    /\ noise < MaxNoise /\ noise' = noise + 1
    /\ chan' = Append(chan, Msg(m, "noise"))
    /\ UNCHANGED <<src, edits, fails, loop, task, store, bc, tab, warmv, ghost>>

-----------------------------------------------------------------------------
(* Loop: `run`. *)

\* `rx.recv()` outside a debounce; an ignored message is dropped.
Recv ==
    /\ lpc = "recv" /\ chan # <<>>
    /\ chan' = Tail(chan)
    /\ IF Accepted(Head(chan))
         THEN /\ touched' = touched \cup {Head(chan).m} /\ lpc' = "debounce"
         ELSE UNCHANGED <<touched, lpc>>
    /\ UNCHANGED <<src, edits, noise, fails, retry, attempted, task, store,
                   bc, tab, warmv, ghost>>

\* A message arrives before the deadline. Time is not modelled: whether the
\* deadline or a message comes first is the environment's choice (Deadline
\* is enabled exactly when nothing is waiting in the channel).
DebounceRecv ==
    /\ lpc = "debounce" /\ chan # <<>>
    /\ chan' = Tail(chan)
    /\ touched' = IF Accepted(Head(chan)) THEN touched \cup {Head(chan).m}
                                          ELSE touched
    /\ UNCHANGED <<src, edits, noise, fails, lpc, retry, attempted, task,
                   store, bc, tab, warmv, ghost>>

\* The set a refresh runs graphify for: in one repository always the one
\* member (`names.is_empty()`), in a system touched + retry.
RunSet == IF System THEN touched \cup retry ELSE Members

\* The debounce ends: UpdateStarted, then spawn_blocking.
Deadline ==
    /\ lpc = "debounce" /\ chan = <<>>
    /\ attempted' = touched \cup retry
    /\ retry' = {} /\ touched' = {}
    /\ Broadcast(Ev("started", FALSE))
    /\ bpc' = "graphify" /\ todo' = RunSet /\ failed' = {}
    /\ result' = "none" /\ stale' = {} /\ changedOut' = FALSE
    /\ running' = running + 1
    /\ lpc' = "running"
    /\ handed' = handed \cup RunSet
    /\ inUpdate' = TRUE
    /\ UNCHANGED <<env, disk, staged, snap, tab, warmv, builds>>

\* The members a failed refresh leaves to run again.
RetrySet == CASE result = "err"  -> retry \cup (IF System THEN stale ELSE {})
              [] result = "join" -> retry \cup attempted
              [] OTHER           -> retry

\* The JoinHandle resolves: update `retry`, send the terminal event. After a
\* failure the debounce is armed again by itself, with a backoff (#256): the
\* members in `retry`, or every attempted one when the failure left none
\* there (a failed load or build, one repository). The backoff is time,
\* which is not modelled: `Deadline` may come at any point after this.
Collect ==
    /\ lpc = "running" /\ bpc = "done"
    /\ retry' = RetrySet
    /\ Broadcast(IF result = "ok" THEN Ev("updated", changedOut)
                                  ELSE Ev("failed", FALSE))
    /\ IF result # "ok"
         THEN /\ lpc' = "debounce"
              /\ touched' = touched \cup (IF RetrySet = {} THEN attempted ELSE {})
         ELSE /\ lpc' = "recv" /\ UNCHANGED touched
    /\ bpc' = "none" /\ running' = running - 1
    /\ inUpdate' = FALSE
    /\ UNCHANGED <<env, attempted, todo, failed, result, stale, changedOut,
                   disk, staged, snap, tab, warmv, handed, builds>>

-----------------------------------------------------------------------------
(* Task: the spawn_blocking closure. *)

TaskUnchanged == UNCHANGED <<src, edits, noise, chan, loop, bc, tab, warmv,
                             inUpdate, running>>

GraphifyOk(m) ==
    /\ bpc = "graphify" /\ m \in todo
    /\ disk' = [disk EXCEPT ![m] = src[m]]
    /\ todo' = todo \ {m}
    /\ handed' = handed \ {m}
    /\ fails' = fails
    /\ UNCHANGED <<bpc, failed, result, stale, changedOut, staged, snap,
                   builds>>
    /\ TaskUnchanged

\* graphify fails (exit code, timeout and kill); it may leave a broken graph.
GraphifyFail(m) ==
    /\ bpc = "graphify" /\ m \in todo /\ fails < MaxFail
    /\ fails' = fails + 1
    /\ disk' \in {disk, [disk EXCEPT ![m] = Corrupt]}
    /\ todo' = todo \ {m} /\ failed' = failed \cup {m}
    /\ UNCHANGED <<bpc, result, stale, changedOut, staged, snap, handed,
                   builds>>
    /\ TaskUnchanged

\* Every graphify run has ended. A system with a failure returns
\* Failure { stale: failed }; one repository returns stale: [].
GraphifyDone ==
    /\ bpc = "graphify" /\ todo = {}
    /\ IF failed # {}
         THEN /\ bpc' = "done" /\ result' = "err"
              /\ stale' = IF System THEN failed ELSE {}
         ELSE /\ bpc' = IF System THEN "merge" ELSE "build"
              /\ UNCHANGED <<result, stale>>
    /\ fails' = fails
    /\ UNCHANGED <<todo, failed, changedOut, disk, staged, snap, handed,
                   builds>>
    /\ TaskUnchanged

\* preflight or check_system refuses before any graphify: stale = changed.
PreflightFail ==
    /\ System /\ bpc = "graphify" /\ todo = attempted /\ fails < MaxFail
    /\ fails' = fails + 1
    /\ bpc' = "done" /\ result' = "err" /\ stale' = attempted
    /\ UNCHANGED <<todo, failed, changedOut, disk, staged, snap, handed,
                   builds>>
    /\ TaskUnchanged

\* merge_current restages every graph that differs from its staged copy.
MergeOk ==
    /\ bpc = "merge"
    /\ staged' = disk /\ bpc' = "build"
    /\ fails' = fails
    /\ UNCHANGED <<todo, failed, result, stale, changedOut, disk, snap,
                   handed, builds>>
    /\ TaskUnchanged

MergeFail ==
    /\ bpc = "merge" /\ fails < MaxFail
    /\ fails' = fails + 1
    /\ bpc' = "done" /\ result' = "err" /\ stale' = attempted
    /\ UNCHANGED <<todo, failed, changedOut, disk, staged, snap, handed,
                   builds>>
    /\ TaskUnchanged

\* What the next snapshot is built from: the merged staged copies in a
\* system, graphify-out of the one repository otherwise.
Source == IF System THEN staged ELSE disk

\* load, rebuild, diff, replace_snapshot: one atomic swap of the Arc.
BuildOk ==
    /\ bpc = "build"
    /\ snap' = Source
    /\ changedOut' = (Source # snap)
    /\ builds' = builds \cup {Source}
    /\ bpc' = "done" /\ result' = "ok"
    /\ fails' = fails
    /\ UNCHANGED <<todo, failed, stale, disk, staged, handed>>
    /\ TaskUnchanged

\* load_graph / load_system_graph / rebuild fails: stale = [].
BuildFail ==
    /\ bpc = "build" /\ fails < MaxFail
    /\ fails' = fails + 1
    /\ bpc' = "done" /\ result' = "err" /\ stale' = {}
    /\ UNCHANGED <<todo, failed, changedOut, disk, staged, snap, handed,
                   builds>>
    /\ TaskUnchanged

\* The closure panics: the JoinHandle gives a JoinError. A panic during a
\* graphify run may leave that member's graph broken.
Panic ==
    /\ bpc \in {"graphify", "merge", "build"} /\ fails < MaxFail
    /\ fails' = fails + 1
    /\ bpc' = "done" /\ result' = "join"
    /\ IF bpc = "graphify" /\ todo # {}
         THEN \E m \in todo : disk' \in {disk, [disk EXCEPT ![m] = Corrupt]}
         ELSE UNCHANGED disk
    /\ UNCHANGED <<todo, failed, stale, changedOut, staged, snap, handed,
                   builds>>
    /\ TaskUnchanged

TaskStep ==
    \/ \E m \in Members : GraphifyOk(m) \/ GraphifyFail(m)
    \/ GraphifyDone \/ PreflightFail \/ MergeOk \/ MergeFail
    \/ BuildOk \/ BuildFail \/ Panic

-----------------------------------------------------------------------------
(* Tab: live.svelte.ts and the SSE stream of routes/explorer.rs. *)

TabUnchanged == UNCHANGED <<env, loop, task, store, warmv, ghost>>

\* The page is opened. Its first data load and its EventSource connect are
\* independent requests; either can reach the server first.
OpenPage(t) ==
    /\ tpc[t] = "closed"
    /\ tpc' = [tpc EXCEPT ![t] = "open"]
    /\ UNCHANGED <<tview, tloaded, topened, treload, bc>>
    /\ TabUnchanged

\* The first load of the open view (GET /api/hierarchy and the rest).
Load(t) ==
    /\ tpc[t] = "open" /\ ~tloaded[t]
    /\ tview' = [tview EXCEPT ![t] = snap]
    /\ tloaded' = [tloaded EXCEPT ![t] = TRUE]
    /\ UNCHANGED <<tpc, topened, treload, bc>>
    /\ TabUnchanged

\* GET /api/events: subscribe; the browser fires `open`. live.svelte.ts
\* reloads on every open after the first.
Connect(t) ==
    /\ tpc[t] = "open" /\ ~sub[t]
    /\ sub' = [sub EXCEPT ![t] = TRUE]
    /\ q'   = [q EXCEPT ![t] = <<>>]
    /\ lag' = [lag EXCEPT ![t] = FALSE]
    /\ treload' = [treload EXCEPT ![t] = @ \/ topened[t] \/ FixFirstOpen]
    /\ topened' = [topened EXCEPT ![t] = TRUE]
    /\ UNCHANGED <<tpc, tview, tloaded>>
    /\ TabUnchanged

\* The stream yields the next item. `Lagged` ends the stream (take_while);
\* the browser's EventSource then reconnects (Connect again).
TabRecv(t) ==
    /\ sub[t] /\ (lag[t] \/ q[t] # <<>>)
    /\ IF lag[t]
         THEN /\ sub' = [sub EXCEPT ![t] = FALSE]
              /\ q'   = [q EXCEPT ![t] = <<>>]
              /\ lag' = [lag EXCEPT ![t] = FALSE]
              /\ UNCHANGED treload
         ELSE /\ q' = [q EXCEPT ![t] = Tail(@)]
              /\ treload' = [treload EXCEPT ![t] =
                               @ \/ (Head(q[t]).t = "updated" /\ Head(q[t]).c)]
              /\ UNCHANGED <<sub, lag>>
    /\ UNCHANGED <<tpc, tview, tloaded, topened>>
    /\ TabUnchanged

\* live.version changed: the views fetch again from the current snapshot.
Fetch(t) ==
    /\ treload[t] /\ tloaded[t]
    /\ tview' = [tview EXCEPT ![t] = snap]
    /\ treload' = [treload EXCEPT ![t] = FALSE]
    /\ UNCHANGED <<tpc, tloaded, topened, bc>>
    /\ TabUnchanged

-----------------------------------------------------------------------------
(* Warm: warm_in_background in routes/paths.rs. *)

WarmUnchanged == UNCHANGED <<env, loop, task, store, tab, ghost>>

WarmBuild ==
    /\ wpc = "build"
    /\ wview' = snap /\ wpc' = "wait"
    /\ UNCHANGED bc
    /\ WarmUnchanged

\* GraphUpdated or Lagged: build again. The receiver keeps its queue.
WarmRecv ==
    /\ wpc = "wait" /\ (lag[Warm] \/ q[Warm] # <<>>)
    /\ IF lag[Warm]
         THEN /\ lag' = [lag EXCEPT ![Warm] = FALSE] /\ wpc' = "build"
              /\ UNCHANGED q
         ELSE /\ q' = [q EXCEPT ![Warm] = Tail(@)]
              /\ wpc' = IF Head(q[Warm]).t = "updated" THEN "build" ELSE "wait"
              /\ UNCHANGED lag
    /\ UNCHANGED <<sub, wview>>
    /\ WarmUnchanged

-----------------------------------------------------------------------------

LoopStep == Recv \/ DebounceRecv \/ Deadline \/ Collect

Next ==
    \/ \E m \in Members : Edit(m) \/ Lost(m) \/ Noise(m)
    \/ LoopStep
    \/ TaskStep
    \/ \E t \in Tabs : OpenPage(t) \/ Load(t) \/ Connect(t) \/ TabRecv(t)
                       \/ Fetch(t)
    \/ WarmBuild \/ WarmRecv

\* Weak fairness for every process but the environment. Failures are
\* finitely many because MaxFail bounds them.
Fairness ==
    /\ WF_vars(LoopStep)
    /\ WF_vars(TaskStep)
    /\ \A t \in Tabs : /\ WF_vars(Load(t)) /\ WF_vars(Connect(t))
                       /\ WF_vars(TabRecv(t)) /\ WF_vars(Fetch(t))
    /\ WF_vars(WarmBuild \/ WarmRecv)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Properties *)

\* S1. A reader only ever gets a whole build: no broken graph in it, and the
\* very record that one build produced. Also for every tab and the warm paths.
CompleteBuild ==
    /\ \A m \in Members : snap[m] # Corrupt
    /\ snap \in builds
    /\ \A t \in Tabs : tloaded[t] => tview[t] \in builds
    /\ wpc = "wait" => wview \in builds

\* S2. UpdateStarted and a terminal event alternate on the channel.
StartedThenOneEnd ==
    /\ [][Deadline => ~inUpdate]_vars
    /\ [][Collect => inUpdate]_vars

\* S3. Two refreshes never run at once.
OneRefresh == running <= 1 /\ (bpc # "none" <=> running = 1)

\* S4. A refresh that starts after a failed one runs every member whose
\* graph may be stale; so a success never merges a stale graph. And it runs
\* at least one: `system::refresh` given no member returns at once, without
\* a merge, so a retry with nothing to run would report a success it is not.
StaleRunsAgain ==
    /\ [][Deadline => handed \subseteq RunSet /\ RunSet # {}]_vars
    /\ [][BuildOk => handed = {}]_vars

\* L0. Every UpdateStarted is eventually followed by its terminal event.
StartedEnds == inUpdate ~> ~inUpdate

\* L1. After the last change, the served snapshot eventually covers it.
Fresh == <>[](snap = src)

\* L2. Every open tab eventually shows the latest snapshot.
TabsFresh == \A t \in Tabs : <>[](tloaded[t] => tview[t] = snap)

\* L3. The warm paths are eventually built from the latest snapshot.
WarmFresh == <>[](wpc = "wait" => wview = snap)
=============================================================================
