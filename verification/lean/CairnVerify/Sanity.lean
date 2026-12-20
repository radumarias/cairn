import CairnVerify.Rebuild
import CairnVerify.Diff

/-!
# The hypotheses matter

Two small concrete cases, computed by Lean, showing that the theorems are not true for
trivial reasons.

1. If a cached value depended on something its key leaves out (here: the outline
   depends on the file's path, the key is the bytes alone), `rebuild` would differ from
   `build`. So `KeysDetermine` is what the rebuild theorem rests on, and the README
   records why it holds for the three caches of `Enricher`.
2. When two communities merge, `diff` lists a node whose content did not change. So the
   issue's "exactly added, removed or changed" holds only for a renumbering
   (`diff_exact_of_renumbered`); in general `diff` also lists the regrouped nodes
   (`mem_diff`), as the doc comment of `regrouped` says. The doc comment of `diff`
   says such a node is not listed; this case shows it is (see the README).
-/

namespace Cairn.Sanity

/-- A toy pipeline: files and bytes are numbers, the outline of a file is its path plus
its bytes (wrong on purpose), the key is the bytes alone, and the snapshot's nodes are
the outlines. -/
abbrev S : Sig where
  Roots := Unit
  Graph := List Nat
  Nodes := List Nat
  Edges := Unit
  File := Nat
  Bytes := Nat
  Readme := Unit
  Hier := Unit
  Areas := Unit
  Summary := Unit
  Files := Unit
  OI := Nat × Nat
  OK := Nat
  OV := Nat
  CI := Unit
  CK := Unit
  CV := Unit
  BI := Unit
  BK := Unit
  BV := Unit
  decOK := inferInstanceAs (DecidableEq Nat)
  decCK := inferInstanceAs (DecidableEq Unit)
  decBK := inferInstanceAs (DecidableEq Unit)

def P : Steps S where
  resolveImports _ _ g := g
  nodesOf g := g
  edgesOf _ := ()
  addEdges g _ := g
  categorise _ n := n
  codeFiles n := n
  outlineIn f b := (f, b)
  outlineKey i := i.2
  outline i := i.1 + i.2
  enrich _ _ _ o := o.map Prod.snd
  rustFiles _ := []
  callsIn _ _ := ()
  callsKey _ := ()
  calls _ := ()
  inferCalls _ _ _ _ _ := ()
  sure _ := ()
  gradeFiles _ := []
  branchIn _ _ := ()
  branchKey _ := ()
  branches _ := ()
  grade _ _ n _ _ := n
  summarise n _ := n
  areas _ _ _ := ()
  filesOf _ := ()
  summary _ _ _ _ _ _ := ()

/-- File 1 holds the bytes 5. -/
def before : Input S := ⟨(), fun (f : Nat) => if f = 1 then some (5 : Nat) else none, (), fun _ => (), [1]⟩
/-- File 1 is renamed to 2, same bytes. -/
def after : Input S := ⟨(), fun (f : Nat) => if f = 2 then some (5 : Nat) else none, (), fun _ => (), [2]⟩

/-- With a key that misses the path, the rebuild serves the old file's outline. -/
example : (rebuild P (build P before) after).nodes = ([6] : List Nat) ∧
    (build P after).nodes = ([7] : List Nat) := ⟨rfl, rfl⟩

/-- So the key must decide the value: here it does not. -/
example : ¬ Memo.KeyDetermines P.outlineKey P.outline := by
  intro h
  have := h (1, 5) (2, 5) rfl
  simp [P] at this

open Diff in
/-- Three nodes, same content before and after; nodes 1 and 2 are in community 1 and
node 3 in community 2, then all three are in community 1. -/
def merged : Diff.Snap Nat Unit × Diff.Snap Nat Unit :=
  (⟨[1, 2, 3], fun i => if i ≤ 3 ∧ 0 < i then some ⟨i, some (if i = 3 then 2 else 1), ()⟩
      else none⟩,
   ⟨[1, 2, 3], fun i => if i ≤ 3 ∧ 0 < i then some ⟨i, some 1, ()⟩ else none⟩)

/-- Node 3, unchanged in content, is listed: it is the smaller side of the merge. -/
example : Diff.diff merged.1 merged.2 [(1, 1), (2, 1)] = [3] := by decide

end Cairn.Sanity
