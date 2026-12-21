---------------------------- MODULE Narration ----------------------------
(***************************************************************************)
(* Single-flight narration calls and the narration cache of               *)
(* crates/cairn-narrate/src/narration/ (mod.rs, cache.rs) at ca073a8.     *)
(* README.md maps every variable and action to the Rust it stands for.    *)
(* A proof covers this model, not the code.                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Reqs,            \* concurrent requests on one Narrator
    Hashes,          \* content hashes of one slot: each is one CacheKey
    KeyOf,           \* [Reqs -> Hashes]: Narrator::key of each request
    MaxCancels,      \* how many request futures may be dropped
    ProviderMayFail, \* provider.complete may return an error
    ReadMayFail,     \* NarrationCache::get may fail (a miss)
    WriteMayFail,    \* each statement of NarrationCache::put may fail
    Mutant,          \* "none", or a deliberately broken FlightGuard::drop
    None, Empty      \* model values

ASSUME KeyOf \in [Reqs -> Hashes]
ASSUME Mutant \in {"none", "no_ptr_eq", "no_count"}

Flights == 1..Cardinality(Reqs)  \* each request creates at most one flight

Narr == [key : Hashes, by : Reqs]  \* a narration: which call wrote it
NarrOf(r) == [key |-> KeyOf[r], by |-> r]  \* what r's provider call returns
Outcomes == [kind : {"agent", "cache"}, n : Narr]
            \cup [kind : {"failed"}, n : {None}]

VARIABLES
    pc,        \* [Reqs -> ...]: where the request's future is
    map,       \* Inner::in_flight
    next,      \* next fresh flight id
    holds,     \* FlightGuard::cell of each request
    lock,      \* holder of the in_flight mutex across GuardLock..GuardDrop
    cell,      \* OnceCell value of each flight
    permit,    \* who runs generate inside get_or_init
    calling,   \* requests inside provider.complete
    job,       \* spawn_blocking(put) task of each request
    rows,      \* cached narrations, one per hash
    latest,    \* the "written last" row of the slot
    out,       \* what each request returns
    ours, done,\* locals of FlightGuard::drop
    cancelled, cancels,
    ran        \* history only: requests that took each flight's permit

vars == <<pc, map, next, holds, lock, cell, permit, calling, job,
          rows, latest, out, ours, done, cancelled, cancels, ran>>

Holders(f) == {r \in Reqs : holds[r] = f}

TypeOK ==
    /\ pc \in [Reqs -> {"idle", "read", "join", "acquire", "genread", "call",
                        "awaitput", "guardlock", "guarddrop", "done",
                        "cancelled"}]
    /\ map \in [Hashes -> Flights \cup {None}]
    /\ next \in 1..(Cardinality(Reqs) + 1)
    /\ holds \in [Reqs -> Flights \cup {None}]
    /\ lock \in Reqs \cup {None}
    /\ cell \in [Flights -> Outcomes \cup {Empty}]
    /\ permit \in [Flights -> Reqs \cup {None}]
    /\ calling \subseteq Reqs
    /\ job \in [Reqs -> {None, "row", "latest", "finished"}]
    /\ rows \in [Hashes -> Narr \cup {None}]
    /\ latest \in Hashes \cup {None}
    /\ out \in [Reqs -> Outcomes \cup {None}]
    /\ ours \in [Reqs -> BOOLEAN]
    /\ done \in [Reqs -> BOOLEAN]
    /\ cancelled \in [Reqs -> BOOLEAN]
    /\ cancels \in 0..MaxCancels
    /\ ran \in [Flights -> SUBSET Reqs]

Init ==
    /\ pc = [r \in Reqs |-> "idle"]
    /\ map = [h \in Hashes |-> None]
    /\ next = 1
    /\ holds = [r \in Reqs |-> None]
    /\ lock = None
    /\ cell = [f \in Flights |-> Empty]
    /\ permit = [f \in Flights |-> None]
    /\ calling = {}
    /\ job = [r \in Reqs |-> None]
    /\ rows = [h \in Hashes |-> None]
    /\ latest = None
    /\ out = [r \in Reqs |-> None]
    /\ ours = [r \in Reqs |-> FALSE]
    /\ done = [r \in Reqs |-> FALSE]
    /\ cancelled = [r \in Reqs |-> FALSE]
    /\ cancels = 0
    /\ ran = [f \in Flights |-> {}]

Fail == [kind |-> "failed", n |-> None]

\* Settle the request's flight with v: generate returned and get_or_init
\* called set_value, which closes the semaphore (no permit any more).
Settle(r, v) ==
    LET f == holds[r] IN
    /\ cell' = [cell EXCEPT ![f] = v]
    /\ permit' = [permit EXCEPT ![f] = None]
    /\ out' = [out EXCEPT ![r] = v]
    /\ pc' = [pc EXCEPT ![r] = "guardlock"]

\* narrate is called.
Start(r) ==
    /\ pc[r] = "idle"
    /\ pc' = [pc EXCEPT ![r] = "read"]
    /\ UNCHANGED <<map, next, holds, lock, cell, permit, calling, job,
                   rows, latest, out, ours, done, cancelled, cancels, ran>>

\* outcome: self.cached(&key).await (mod.rs:273). A failed read is a miss.
Read(r) ==
    /\ pc[r] = "read"
    /\ \/ /\ rows[KeyOf[r]] # None
          /\ out' = [out EXCEPT ![r] = [kind |-> "cache", n |-> rows[KeyOf[r]]]]
          /\ pc' = [pc EXCEPT ![r] = "done"]
       \/ /\ rows[KeyOf[r]] = None \/ ReadMayFail
          /\ pc' = [pc EXCEPT ![r] = "join"]
          /\ UNCHANGED out
    /\ UNCHANGED <<map, next, holds, lock, cell, permit, calling, job,
                   rows, latest, ours, done, cancelled, cancels, ran>>

\* Narrator::join (mod.rs:294-306): under the lock, the entry or a new one,
\* cloned into the guard.
Join(r) ==
    LET h == KeyOf[r] IN
    /\ pc[r] = "join"
    /\ lock = None
    /\ IF map[h] = None
          THEN /\ map' = [map EXCEPT ![h] = next]
               /\ holds' = [holds EXCEPT ![r] = next]
               /\ next' = next + 1
          ELSE /\ holds' = [holds EXCEPT ![r] = map[h]]
               /\ UNCHANGED <<map, next>>
    /\ pc' = [pc EXCEPT ![r] = "acquire"]
    /\ UNCHANGED <<lock, cell, permit, calling, job, rows, latest, out,
                   ours, done, cancelled, cancels, ran>>

\* cell.get_or_init(..) (mod.rs:285-288): a set cell gives its value; a free
\* permit makes this request the one that runs generate; else wait.
Acquire(r) ==
    LET f == holds[r] IN
    /\ pc[r] = "acquire"
    /\ \/ /\ cell[f] # Empty
          /\ out' = [out EXCEPT ![r] = cell[f]]
          /\ pc' = [pc EXCEPT ![r] = "guardlock"]
          /\ UNCHANGED <<permit, ran>>
       \/ /\ cell[f] = Empty
          /\ permit[f] = None
          /\ permit' = [permit EXCEPT ![f] = r]
          /\ ran' = [ran EXCEPT ![f] = @ \cup {r}]
          /\ pc' = [pc EXCEPT ![r] = "genread"]
          /\ UNCHANGED out
    /\ UNCHANGED <<map, next, holds, lock, cell, calling, job, rows,
                   latest, ours, done, cancelled, cancels>>

\* generate: self.cached(key).await (mod.rs:328). Hit settles the flight;
\* a miss starts provider.complete (mod.rs:342).
GenRead(r) ==
    /\ pc[r] = "genread"
    /\ \/ /\ rows[KeyOf[r]] # None
          /\ Settle(r, [kind |-> "cache", n |-> rows[KeyOf[r]]])
          /\ UNCHANGED calling
       \/ /\ rows[KeyOf[r]] = None \/ ReadMayFail
          /\ calling' = calling \cup {r}
          /\ pc' = [pc EXCEPT ![r] = "call"]
          /\ UNCHANGED <<cell, permit, out>>
    /\ UNCHANGED <<map, next, holds, lock,  job, rows, latest, ours,
                   done, cancelled, cancels, ran>>

\* The provider answers with cited sentences: spawn the put (mod.rs:358-360).
CallOk(r) ==
    /\ pc[r] = "call"
    /\ calling' = calling \ {r}
    /\ job' = [job EXCEPT ![r] = "row"]
    /\ pc' = [pc EXCEPT ![r] = "awaitput"]
    /\ UNCHANGED <<map, next, holds, lock, cell, permit, rows, latest, out,
                   ours, done, cancelled, cancels, ran>>

\* The provider fails, or no sentence is cited (mod.rs:343-355).
CallFail(r) ==
    /\ pc[r] = "call"
    /\ ProviderMayFail
    /\ calling' = calling \ {r}
    /\ Settle(r, Fail)
    /\ UNCHANGED <<map, next, holds, lock,  job, rows, latest, ours,
                   done, cancelled, cancels, ran>>

\* When the put ends: "finished" for the request awaiting it, nothing left
\* for a cancelled one (the job is orphaned; no one reads its result).
JobEnd(r) == IF pc[r] = "awaitput" THEN "finished" ELSE None

\* NarrationCache::put, first statement: the narration row (cache.rs:108,
\* cache.rs:156-159). A failure skips the latest row (and_then, cache.rs:109).
\* The job belongs to the blocking pool and runs on after a cancel.
JobRow(r) ==
    /\ job[r] = "row"
    /\ \/ /\ rows' = [rows EXCEPT ![KeyOf[r]] = NarrOf(r)]
          /\ job' = [job EXCEPT ![r] = "latest"]
       \/ /\ WriteMayFail
          /\ job' = [job EXCEPT ![r] = JobEnd(r)]
          /\ UNCHANGED rows
    /\ UNCHANGED <<pc, map, next, holds, lock, cell, permit, calling,
                   latest, out, ours, done, cancelled, cancels, ran>>

\* Second statement: the "written last" row (cache.rs:110, cache.rs:160-163).
JobLatest(r) ==
    /\ job[r] = "latest"
    /\ \/ latest' = KeyOf[r]
       \/ /\ WriteMayFail
          /\ UNCHANGED latest
    /\ job' = [job EXCEPT ![r] = JobEnd(r)]
    /\ UNCHANGED <<pc, map, next, holds, lock, cell, permit, calling,
                   rows, out, ours, done, cancelled, cancels, ran>>

\* The put is awaited, its result ignored; generate returns origin Agent and
\* get_or_init sets the cell (mod.rs:360-361).
AwaitPut(r) ==
    /\ pc[r] = "awaitput"
    /\ job[r] = "finished"
    /\ job' = [job EXCEPT ![r] = None]
    /\ Settle(r, [kind |-> "agent", n |-> NarrOf(r)])
    /\ UNCHANGED <<map, next, holds, lock, calling, rows, latest,
                   ours, done, cancelled, cancels, ran>>

\* The request's future is dropped at an .await. get_or_init's future goes
\* first (the provider call with it, then the permit); the guard after.
Cancel(r) ==
    /\ cancels < MaxCancels
    /\ pc[r] \in {"read", "acquire", "genread", "call", "awaitput"}
    /\ cancels' = cancels + 1
    /\ cancelled' = [cancelled EXCEPT ![r] = TRUE]
    /\ calling' = calling \ {r}
    /\ IF pc[r] = "read"
          THEN /\ pc' = [pc EXCEPT ![r] = "cancelled"]
               /\ UNCHANGED permit
          ELSE /\ pc' = [pc EXCEPT ![r] = "guardlock"]
               /\ permit' = IF permit[holds[r]] = r
                               THEN [permit EXCEPT ![holds[r]] = None]
                               ELSE permit
    /\ UNCHANGED <<map, next, holds, lock, cell,  job, rows, latest,
                   out, ours, done, ran>>

\* FlightGuard::drop, first half (mod.rs:376-386): lock, take the clone,
\* compare with the map's entry, read whether the cell is set.
GuardLock(r) ==
    LET f == holds[r] IN
    /\ pc[r] = "guardlock"
    /\ lock = None
    /\ lock' = r
    /\ ours' = [ours EXCEPT ![r] = (map[KeyOf[r]] = f)]
    /\ done' = [done EXCEPT ![r] = (cell[f] # Empty)]
    /\ pc' = [pc EXCEPT ![r] = "guarddrop"]
    /\ UNCHANGED <<map, next, holds, cell, permit, calling, job, rows,
                   latest, out, cancelled, cancels, ran>>

\* Second half (mod.rs:389-398), still under the lock: drop the clone; remove
\* the entry if it is ours and done, or only the map still holds it.
\* The cell may have been set since GuardLock: set_value takes no map lock.
GuardDrop(r) ==
    LET h == KeyOf[r]
        f == holds[r]
        others == Holders(f) \ {r}
        oursNow == IF Mutant = "no_ptr_eq" THEN map[h] # None ELSE ours[r]
        countOne == IF Mutant = "no_count" THEN TRUE
                    ELSE IF Mutant = "no_ptr_eq"
                         THEN {q \in Reqs \ {r} : holds[q] = map[h]} = {}
                         ELSE others = {}
    IN
    /\ pc[r] = "guarddrop"
    /\ holds' = [holds EXCEPT ![r] = None]
    /\ map' = IF oursNow /\ (done[r] \/ countOne)
                 THEN [map EXCEPT ![h] = None]
                 ELSE map
    /\ lock' = None
    /\ pc' = [pc EXCEPT ![r] = IF cancelled[r] THEN "cancelled" ELSE "done"]
    \* Locals end with the call. A flight that is out of the map and held by
    \* no one can never be seen again (the Arc is freed): clear its cell so
    \* such states are not told apart.
    /\ ours' = [ours EXCEPT ![r] = FALSE]
    /\ done' = [done EXCEPT ![r] = FALSE]
    /\ cell' = IF map'[h] # f /\ others = {}
                  THEN [cell EXCEPT ![f] = Empty]
                  ELSE cell
    /\ ran' = IF map'[h] # f /\ others = {}
                 THEN [ran EXCEPT ![f] = {}]
                 ELSE ran
    /\ UNCHANGED <<next, permit, calling, job, rows, latest, out,
                   cancelled, cancels>>

Next ==
    \E r \in Reqs :
        \/ Start(r) \/ Read(r) \/ Join(r) \/ Acquire(r) \/ GenRead(r)
        \/ CallOk(r) \/ CallFail(r) \/ JobRow(r) \/ JobLatest(r)
        \/ AwaitPut(r) \/ Cancel(r) \/ GuardLock(r) \/ GuardDrop(r)

\* Requests need not start, nor be cancelled; everything else makes progress
\* (the provider call ends at the latest at its timeout).
Fairness ==
    \A r \in Reqs :
        /\ WF_vars(Read(r)) /\ WF_vars(Join(r)) /\ WF_vars(Acquire(r))
        /\ WF_vars(GenRead(r)) /\ WF_vars(CallOk(r) \/ CallFail(r))
        /\ WF_vars(JobRow(r)) /\ WF_vars(JobLatest(r)) /\ WF_vars(AwaitPut(r))
        /\ WF_vars(GuardLock(r)) /\ WF_vars(GuardDrop(r))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Safety *)

\* At most one agent call per cache key at a time.
SingleCall ==
    \A h \in Hashes : Cardinality({r \in calling : KeyOf[r] = h}) <= 1

\* A waiter never gets another key's narration; no row holds one either.
OwnKey ==
    /\ \A r \in Reqs : out[r] # None /\ out[r].n # None => out[r].n.key = KeyOf[r]
    /\ \A h \in Hashes : rows[h] # None => rows[h].key = h

\* The map never keeps a flight that nobody holds, finished or not: the guard
\* that drops last always removes it.
NoStrandedFlight ==
    \A h \in Hashes : map[h] # None => Holders(map[h]) # {}

\* Two unfinished flights for one key are never both held.
OneLiveFlight ==
    \A f, g \in Flights :
        (/\ f # g /\ f < next /\ g < next
         /\ cell[f] = Empty /\ cell[g] = Empty
         /\ \E r, q \in Reqs : holds[r] = f /\ holds[q] = g /\ KeyOf[r] = KeyOf[q])
        => FALSE

\* The "written last" row names a narration that is in the cache.
LatestIsCached == latest # None => rows[latest] # None

\* A flight still in use (unfinished, held) is never removed from the map.
InUseNeverRemoved ==
    [][\A h \in Hashes :
          (map[h] # None /\ map'[h] # map[h])
          => (cell[map[h]] # Empty \/ \A r \in Reqs : holds'[r] # map[h])]_vars

-----------------------------------------------------------------------------
(* Liveness *)

\* Every started request ends: a narration (agent or cache), the fallback, or
\* it was cancelled itself. Also when the request running generate is
\* cancelled while others wait on its flight.
EveryRequestEnds ==
    \A r \in Reqs : (pc[r] # "idle") ~> (pc[r] \in {"done", "cancelled"})

\* Every request that ends "done" has an outcome.
DoneHasOutcome ==
    \A r \in Reqs : pc[r] = "done" => out[r] # None

\* A flight in the map eventually leaves it.
FinishedFlightLeaves ==
    \A h \in Hashes, f \in Flights : (map[h] = f) ~> (map[h] # f)

-----------------------------------------------------------------------------
(* Witnesses: each must be VIOLATED, which shows the checked states include *)
(* the case. check.sh runs them with WitnessCfg.                            *)

\* A cancelled request that ran generate hands the flight to a waiter.
NoTakeover == \A f \in Flights : Cardinality(ran[f]) <= 1

\* A cancelled leader's put is still running while another call is made.
NoOrphanPutDuringCall ==
    ~\E q \in Reqs : /\ cancelled[q] /\ job[q] \in {"row", "latest"}
                    /\ \E r \in calling : KeyOf[r] = KeyOf[q]

\* Three requests wait on one flight while it is unfinished.
NoThreeOnOneFlight ==
    \A f \in Flights : cell[f] = Empty => Cardinality(Holders(f)) < 3

=============================================================================
