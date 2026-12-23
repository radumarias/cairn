import CairnVerify.Memo

/-!
# `Snapshot::rebuild` equals `Snapshot::build`

`Snapshot::assemble` (`crates/cairn-server/src/state.rs:153`) is modelled step by step.
Every step that does not touch a cache is an arbitrary function (a field of `Steps`),
so the theorem holds whatever those steps compute: it does not depend on how imports
are resolved, how calls are matched, how the hierarchy or the areas are built. What it
depends on is which inputs each step receives, and the model passes each step exactly
what the Rust passes it.

`Snapshot::build` (`state.rs:64`) runs `assemble` with empty caches; `Snapshot::rebuild`
(`state.rs:71`) and `Snapshot::rebuild_system` (`state.rs:113`) run it with the
previous snapshot's `parsed: Arc<Enricher>`. That `Arc` is the only thing a rebuild
takes from the previous snapshot. One repository and a system differ only in the
roots, the readme and the hierarchy closure, which are all in `Input`.
-/

namespace Cairn

/-- The types of the model. Each is opaque: the theorem holds for any of them. -/
structure Sig where
  /-- `SourceRoots`: the repository, or each member of a system. -/
  Roots : Type
  /-- `cairn_graph::load::Graph`. -/
  Graph : Type
  /-- The enriched nodes, `Vec<Node>`. -/
  Nodes : Type
  /-- A list of edges. -/
  Edges : Type
  /-- A file path as the graph names it. -/
  File : Type
  /-- A file's bytes. -/
  Bytes : Type
  /-- The README text the summary carries. -/
  Readme : Type
  Hier : Type
  Areas : Type
  Summary : Type
  /-- The `files` set `getSource` may serve. -/
  Files : Type
  /-- Input, key and value of each of the three caches of `Enricher`
  (`crates/cairn-enrich/src/lib.rs:73`). -/
  OI : Type
  OK : Type
  OV : Type
  CI : Type
  CK : Type
  CV : Type
  BI : Type
  BK : Type
  BV : Type
  [decOK : DecidableEq OK]
  [decCK : DecidableEq CK]
  [decBK : DecidableEq BK]

attribute [instance] Sig.decOK Sig.decCK Sig.decBK

variable {S : Sig}

/-- What `read_inside` (`lib.rs:505`) gives for each file: its bytes, or `none` when it
is missing, unreadable, too large or outside the repository. Read at build time. -/
abbrev Disk (S : Sig) := S.File → Option S.Bytes

/-- The steps of `assemble`, as functions of what the Rust passes them. -/
structure Steps (S : Sig) where
  /-- `Graph::resolve_crate_imports` (`augment.rs:170`); reads manifests from disk. -/
  resolveImports : S.Roots → Disk S → S.Graph → S.Graph
  /-- `graph.nodes().cloned().collect()`. -/
  nodesOf : S.Graph → S.Nodes
  /-- `graph.edges()`. -/
  edgesOf : S.Graph → S.Edges
  /-- `Graph::add_inferred_edges` (`augment.rs:79`). -/
  addEdges : S.Graph → S.Edges → S.Graph
  /-- `categorise` over every node, the first loop of `Enricher::enrich` (`lib.rs:309`). -/
  categorise : S.Roots → S.Nodes → S.Nodes
  /-- The keys of `by_file` in `Enricher::enrich`: the files of nodes in a registered
  language, sorted. -/
  codeFiles : S.Nodes → List S.File
  /-- `(lang::for_path(file), bytes)`: what an outline is computed from. -/
  outlineIn : S.File → S.Bytes → S.OI
  /-- `(lang.name(), file_hash(&bytes))` (`lib.rs:417`). -/
  outlineKey : S.OI → S.OK
  /-- `lang.outline(&lf_endings(from_utf8_lossy(bytes)))` (`lib.rs:419`). -/
  outline : S.OI → S.OV
  /-- The rest of `enrich_file` and `enrich`: matching each node against its file's
  outline (with the file's path and bytes) and writing the result into it. -/
  enrich : S.Roots → Disk S → S.Nodes → List (S.File × S.OV) → S.Nodes
  /-- The `.rs` files of non-external nodes (`calls.rs:225`). -/
  rustFiles : S.Nodes → List S.File
  callsIn : S.File → S.Bytes → S.CI
  /-- `file_hash(&bytes)` (`calls.rs:235`). -/
  callsKey : S.CI → S.CK
  /-- `file_calls(&from_utf8_lossy(&bytes))` (`calls.rs:236`). -/
  calls : S.CI → S.CV
  /-- The rest of `calls::infer_with`: `Index::build`, `drop_nested`, `resolve`. -/
  inferCalls : S.Roots → Disk S → S.Nodes → S.Edges → List (S.File × S.CV) → S.Edges
  /-- Edges that are not guesses by name (`state.rs:173`). -/
  sure : S.Graph → S.Edges
  /-- Files with a callable node (`complexity.rs:213`). -/
  gradeFiles : S.Nodes → List S.File
  /-- `(is_rust, bytes)`. -/
  branchIn : S.File → S.Bytes → S.BI
  /-- `(is_rust, file_hash(&bytes))` (`complexity.rs:220`). -/
  branchKey : S.BI → S.BK
  /-- `BranchLines::rust` or `BranchLines::keywords` (`complexity.rs:221`). -/
  branches : S.BI → S.BV
  /-- The rest of `complexity::grade_with`. -/
  grade : S.Roots → Disk S → S.Nodes → S.Edges → List (S.File × S.BV) → S.Nodes
  /-- `cairn_enrich::summary::summarise_nodes`. -/
  summarise : S.Nodes → S.Edges → S.Nodes
  /-- `Areas::build` then `areas.describe(&nodes)`. -/
  areas : S.Graph → S.Hier → S.Nodes → S.Areas
  /-- The `files` set (`state.rs:179`). -/
  filesOf : S.Graph → S.Files
  /-- `summarise` (`state.rs:257`). -/
  summary : S.Roots → S.Readme → S.Graph → S.Nodes → S.Hier → S.Areas → S.Summary

/-- What a build is given: everything but the cache. `tree` is the hierarchy closure
`state.rs:87` (`Hierarchy::build(graph, Some(repo_root))`) or `state.rs:149`
(`Hierarchy::build_system(graph, label, ..)`); it may read the disk. -/
structure Input (S : Sig) where
  roots : S.Roots
  disk : Disk S
  readme : S.Readme
  tree : S.Graph → S.Hier
  graph : S.Graph

/-- `Enricher`: the three caches. -/
structure Caches (S : Sig) where
  outlines : Memo S.OK S.OV
  calls : Memo S.CK S.CV
  branches : Memo S.BK S.BV

/-- `Snapshot` (`state.rs:47`). `nodes` stands for the `HashMap<NodeId, Node>`. -/
structure Snap (S : Sig) where
  graph : S.Graph
  nodes : S.Nodes
  hierarchy : S.Hier
  areas : S.Areas
  summary : S.Summary
  files : S.Files
  roots : S.Roots
  parsed : Caches S
  filesParsed : Nat

/-- The files of `fs` that can be read, each with the input its cache computes from. -/
def reads {I : Type} (disk : Disk S) (fs : List S.File) (mk : S.File → S.Bytes → I) :
    List (S.File × I) :=
  fs.filterMap (fun f => (disk f).map (fun b => (f, mk f b)))

variable (P : Steps S)

/-- `Snapshot::assemble` (`state.rs:153`), with the given caches. -/
def assemble (inp : Input S) (c : Caches S) : Snap S :=
  let g1 := P.resolveImports inp.roots inp.disk inp.graph
  let n0 := P.categorise inp.roots (P.nodesOf g1)
  let o := Memo.run P.outlineKey P.outline c.outlines
    (reads inp.disk (P.codeFiles n0) P.outlineIn)
  let n1 := P.enrich inp.roots inp.disk n0 o.1
  let cs := Memo.run P.callsKey P.calls c.calls (reads inp.disk (P.rustFiles n1) P.callsIn)
  let g2 := P.addEdges g1 (P.inferCalls inp.roots inp.disk n1 (P.edgesOf g1) cs.1)
  let br := Memo.run P.branchKey P.branches c.branches
    (reads inp.disk (P.gradeFiles n1) P.branchIn)
  let n2 := P.grade inp.roots inp.disk n1 (P.sure g2) br.1
  let n3 := P.summarise n2 (P.sure g2)
  let h := inp.tree g2
  let a := P.areas g2 h n3
  { graph := g2, nodes := n3, hierarchy := h, areas := a,
    summary := P.summary inp.roots inp.readme g2 n3 h a,
    files := P.filesOf g2, roots := inp.roots,
    parsed := ⟨o.2.1, cs.2.1, br.2.1⟩, filesParsed := o.2.2 }

def emptyCaches : Caches S := ⟨Memo.empty, Memo.empty, Memo.empty⟩

/-- `Snapshot::build` / `Snapshot::build_system`. -/
def build (inp : Input S) : Snap S := assemble P inp emptyCaches

/-- `Snapshot::rebuild` / `Snapshot::rebuild_system`: `Arc::clone(&self.parsed)`. -/
def rebuild (old : Snap S) (inp : Input S) : Snap S := assemble P inp old.parsed

/-- The assumptions on the caches: in each, the key decides the value. -/
structure KeysDetermine : Prop where
  outlines : Memo.KeyDetermines P.outlineKey P.outline
  calls : Memo.KeyDetermines P.callsKey P.calls
  branches : Memo.KeyDetermines P.branchKey P.branches

/-- Every value in every cache is the parse of some input with its key. -/
structure CachesSound (c : Caches S) : Prop where
  outlines : Memo.Sound P.outlineKey P.outline c.outlines
  calls : Memo.Sound P.callsKey P.calls c.calls
  branches : Memo.Sound P.branchKey P.branches c.branches

theorem emptyCaches_sound : CachesSound P (emptyCaches : Caches S) :=
  ⟨Memo.empty_sound _ _, Memo.empty_sound _ _, Memo.empty_sound _ _⟩

theorem assemble_sound (inp : Input S) {c : Caches S} (h : CachesSound P c) :
    CachesSound P (assemble P inp c).parsed :=
  ⟨Memo.run_sound h.outlines _, Memo.run_sound h.calls _, Memo.run_sound h.branches _⟩

/-- **The rebuild theorem, for any sound cache.** Assembling with a sound cache gives
exactly what assembling with empty caches gives, the cache it leaves included; only
the count of files parsed differs. -/
theorem assemble_eq (hd : KeysDetermine P) (inp : Input S) {c : Caches S}
    (h : CachesSound P c) :
    assemble P inp c = { assemble P inp emptyCaches with
      filesParsed := (assemble P inp c).filesParsed } := by
  have e := emptyCaches_sound P
  simp only [assemble,
    Memo.run_fst h.outlines hd.outlines, Memo.run_fst e.outlines hd.outlines,
    Memo.run_fst h.calls hd.calls, Memo.run_fst e.calls hd.calls,
    Memo.run_fst h.branches hd.branches, Memo.run_fst e.branches hd.branches,
    Memo.run_cache_eq h.outlines e.outlines hd.outlines,
    Memo.run_cache_eq h.calls e.calls hd.calls,
    Memo.run_cache_eq h.branches e.branches hd.branches]

/-- The snapshots the server can hold: a build, or a rebuild of one it held. -/
inductive Reachable : Snap S → Prop
  | build (inp : Input S) : Reachable (build P inp)
  | rebuild {old : Snap S} (inp : Input S) : Reachable old → Reachable (rebuild P old inp)

theorem Reachable.sound {s : Snap S} (h : Reachable P s) : CachesSound P s.parsed := by
  induction h with
  | build inp => exact assemble_sound P inp (emptyCaches_sound P)
  | rebuild inp _ ih => exact assemble_sound P inp ih

/-- **Rebuild equals build.** For every snapshot the server can hold and every next
input (any graph, any disk), `rebuild` gives the snapshot `build` gives, field by field
and cache included, except `files_parsed`. -/
theorem rebuild_eq_build (hd : KeysDetermine P) {old : Snap S} (hr : Reachable P old)
    (inp : Input S) :
    rebuild P old inp = { build P inp with filesParsed := (rebuild P old inp).filesParsed } :=
  assemble_eq P hd inp hr.sound

/-- The issue's form: start from a build over `disk`, change any set of files
(`changed`), and take any next graph. The rebuild is the full build of the new state. -/
theorem rebuild_after_changes (hd : KeysDetermine P) (inp : Input S)
    (changed : S.File → Prop) (disk' : Disk S) (_ : ∀ f, ¬ changed f → disk' f = inp.disk f)
    (graph' : S.Graph) :
    let inp' := { inp with disk := disk', graph := graph' }
    rebuild P (build P inp) inp' =
      { build P inp' with filesParsed := (rebuild P (build P inp) inp').filesParsed } :=
  rebuild_eq_build P hd (.build inp) _

/-- With nothing changed, a rebuild parses nothing (the first assertion of
`crates/cairn-server/tests/rebuild.rs`). -/
theorem rebuild_unchanged_parses_nothing {c : Caches S} (inp : Input S) :
    (assemble P inp (assemble P inp c).parsed).filesParsed = 0 := by
  -- The second run reads the files the first did: the nodes it outlines from do not
  -- depend on the cache.
  simp only [assemble]
  exact Memo.run_hits _ _ (Memo.run_has _ _)

/-- A rebuild parses at most one file per readable code file whose
`(language, content hash)` the previous snapshot's cache lacks. -/
theorem rebuild_parses_only_new (old : Snap S) (inp : Input S) :
    (rebuild P old inp).filesParsed ≤
      ((reads inp.disk (P.codeFiles (P.categorise inp.roots
          (P.nodesOf (P.resolveImports inp.roots inp.disk inp.graph)))) P.outlineIn).filter
        (fun p => (old.parsed.outlines.get (P.outlineKey p.2)).isNone)).length :=
  Memo.lookupAll_count_le _ _

end Cairn
