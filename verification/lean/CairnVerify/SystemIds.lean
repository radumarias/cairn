/-!
# A system's node ids do not depend on where the checkouts are

`engine::merge::build` (`crates/cairn-graph/src/engine/merge.rs:233`) reads each
member's `graph.json` (`merge.rs:279`), stages a copy at
`<home>/.cairn/system/graphs/<name>/graphify-out/graph.json` (`merge.rs:295`), and runs
`graphify merge-graphs` on the staged copies by their relative paths, from the derived
directory (`run_merge`, `merge.rs:761`). The merged graph is reused when `inputs.json`
records the same names, the same hash of each staged copy and the same graphify
(`merge.rs:306`); `commit` (`merge.rs:818`) removes the record, renames the merged
graph into place, then writes the record.

What graphify does is an assumption, not code we can read: it tags each input with
the name of the directory that holds its `graphify-out/` and starts every id of that
input with the tag and `::` (the module comment of `merge.rs`, and ids such as
`core::src_validate_check_title` in `crates/cairn-graph/src/load/system_tests.rs`).
`load_system_graph` keeps ids verbatim (`load/system.rs:38`, `load/graph.rs:92`).

Names, paths and ids are lists of characters.
-/

namespace Cairn.SystemIds

set_option linter.unusedSectionVars false

abbrev Name := List Char
/-- A path, as its components. -/
abbrev Path := List (List Char)

/-- graphify's id for a node of an input tagged `tag`. -/
def mkId (tag : Name) (localId : List Char) : List Char := tag ++ [':', ':'] ++ localId

/-- graphify's tag for an input path: the directory that holds `graphify-out/`, the
third component from the end of `…/<tag>/graphify-out/graph.json`. -/
def tagOf (p : Path) : Name := (p.reverse.drop 2).headD []

/-- The path `run_merge` passes for a member: `graphs/<name>/graphify-out/graph.json`,
relative to the derived directory (`merge.rs:766`). -/
def stagedRel (n : Name) : Path := ["graphs".toList, n, "graphify-out".toList, "graph.json".toList]

theorem tagOf_staged (n : Name) : tagOf (stagedRel n) = n := rfl

/-- Why the copy is staged: graphify run on the member's own output directory would
tag it with the checkout's directory name, which is where the checkout is. -/
theorem tagOf_unstaged (root : Path) (dir : List Char) :
    tagOf (root ++ [dir] ++ ["graphify-out".toList, "graph.json".toList]) = dir := by
  simp [tagOf]

/-- A declared member (`engine::Member`): its name and its directory. -/
structure Member where
  name : Name
  root : Path

variable {Bytes H V : Type} [DecidableEq H] [DecidableEq V]

-- The ids graphify gives the nodes of one repository's own graph.
variable (localIds : Bytes → List (List Char))

/-- `graphify merge-graphs` on inputs given as `(path, bytes)`, as far as ids go. -/
def mergeIds (inputs : List (Path × Bytes)) : List (List Char) :=
  inputs.flatMap fun x => (localIds x.2).map (mkId (tagOf x.1))

/-- What `run_merge` hands graphify: each member's staged copy, which holds the bytes
read from the member's `graph.json` (`readGraph root`: `out_dir(root, out_env)`). The
members are sorted by name and checked (`checked_members`, `merge.rs:454`). -/
def staged (readGraph : Path → Bytes) (ms : List Member) : List (Path × Bytes) :=
  ms.map fun m => (stagedRel m.name, readGraph m.root)

/-- `inputs.json` (`inputs_record`, `merge.rs:376`): the graphify version, and each
member's name and the hash of its staged copy. -/
abbrev Record (H V : Type) := V × List (Name × H)

def record (hash : Bytes → H) (ver : V) (inputs : List (Name × Bytes)) : Record H V :=
  (ver, inputs.map fun x => (x.1, hash x.2))

/-- What the derived directory holds: `inputs.json` and the ids of `merged-graph.json`. -/
structure Derived (H V : Type) where
  stored : Option (Record H V)
  merged : Option (List (List Char))

/-- A record vouches for the merged graph beside it: it was merged from inputs with
that record. -/
def Vouches (hash : Bytes → H) (d : Derived H V) : Prop :=
  ∀ r ids, d.stored = some r → d.merged = some ids →
    ∃ inputs : List (Name × Bytes), ∃ ver, record hash ver inputs = r ∧
      ids = mergeIds localIds (inputs.map fun x => (stagedRel x.1, x.2))

theorem vouches_empty (hash : Bytes → H) : Vouches localIds hash (⟨none, none⟩ : Derived H V) := by
  unfold Vouches; intro r ids h; cases h

/-- The steps of `commit` (`merge.rs:818`), each a state a crash may leave. -/
def commitSteps (d : Derived H V) (r : Record H V) (ids : List (List Char)) :
    List (Derived H V) :=
  [⟨none, d.merged⟩, ⟨none, some ids⟩, ⟨some r, some ids⟩]

/-- `build` (`merge.rs:233`) from the staging on: the ids it serves and the derived
directory it leaves. -/
def mergeStep (hash : Bytes → H) (ver : V) (readGraph : Path → Bytes) (ms : List Member)
    (d : Derived H V) : List (List Char) × Derived H V :=
  let expected := record hash ver (ms.map fun m => (m.name, readGraph m.root))
  match d.merged, d.stored with
  | some ids, some r => if r = expected then (ids, d) else
      let ids' := mergeIds localIds (staged readGraph ms)
      (ids', ⟨some expected, some ids'⟩)
  | _, _ =>
      let ids' := mergeIds localIds (staged readGraph ms)
      (ids', ⟨some expected, some ids'⟩)

variable {localIds}

theorem staged_eq (readGraph : Path → Bytes) (ms : List Member) :
    staged readGraph ms =
      (ms.map fun m => (m.name, readGraph m.root)).map fun x => (stagedRel x.1, x.2) := by
  simp [staged, Function.comp_def]

/-- Every state `commit` passes through, a crash included, keeps the record honest. -/
theorem commit_vouches (hash : Bytes → H) (d : Derived H V) (ver : V)
    (inputs : List (Name × Bytes)) :
    ∀ s ∈ commitSteps d (record hash ver inputs)
        (mergeIds localIds (inputs.map fun x => (stagedRel x.1, x.2))),
      Vouches localIds hash s := by
  intro s hs
  simp only [commitSteps, List.mem_cons, List.mem_nil_iff, or_false] at hs
  rcases hs with rfl | rfl | rfl
  · unfold Vouches; intro r ids h; cases h
  · unfold Vouches; intro r ids h; cases h
  · unfold Vouches; intro r ids hr hi
    cases hr; cases hi
    exact ⟨inputs, ver, rfl, rfl⟩

/-- The record decides the merged ids, when the hash does not collide. -/
theorem record_determines (hash : Bytes → H) (hinj : ∀ a b, hash a = hash b → a = b)
    {ver ver' : V} {i₁ i₂ : List (Name × Bytes)}
    (h : record hash ver i₁ = record hash ver' i₂) : i₁ = i₂ := by
  simp only [record, Prod.mk.injEq] at h
  obtain ⟨_, h⟩ := h
  induction i₁ generalizing i₂ with
  | nil => cases i₂ with
    | nil => rfl
    | cons _ _ => cases h
  | cons x xs ih => cases i₂ with
    | nil => cases h
    | cons y ys =>
      simp only [List.map_cons, List.cons.injEq, Prod.mk.injEq] at h
      obtain ⟨⟨e1, e2⟩, e3⟩ := h
      have := hinj _ _ e2
      obtain ⟨x1, x2⟩ := x; obtain ⟨y1, y2⟩ := y
      simp only at e1 this
      subst e1; subst this
      rw [ih e3]

/-- **The served ids are what a merge of the staged copies gives**, whether the
previous merged graph was reused or not, and the directory stays honest. -/
theorem mergeStep_ids (hash : Bytes → H) (hinj : ∀ a b, hash a = hash b → a = b) (ver : V)
    (readGraph : Path → Bytes) (ms : List Member) {d : Derived H V}
    (hd : Vouches localIds hash d) :
    (mergeStep localIds hash ver readGraph ms d).1 = mergeIds localIds (staged readGraph ms) ∧
      Vouches localIds hash (mergeStep localIds hash ver readGraph ms d).2 := by
  have fresh : Vouches localIds hash
      (⟨some (record hash ver (ms.map fun m => (m.name, readGraph m.root))),
        some (mergeIds localIds (staged readGraph ms))⟩ : Derived H V) := by
    unfold Vouches; intro r ids hr hi
    cases hr; cases hi
    exact ⟨_, ver, rfl, by rw [staged_eq]⟩
  unfold mergeStep
  split
  · rename_i ids r hm hr
    dsimp only
    split
    · rename_i he
      refine ⟨?_, hd⟩
      obtain ⟨inputs, ver', hrec, rfl⟩ := hd r ids hr hm
      rw [he] at hrec
      rw [record_determines hash hinj hrec, staged_eq]
    · exact ⟨rfl, fresh⟩
  · exact ⟨rfl, fresh⟩

/-- An id of the merged graph is the declared name of a member, `::`, and an id of
that member's own graph. -/
theorem mem_mergeIds (readGraph : Path → Bytes) (ms : List Member) (x : List Char) :
    x ∈ mergeIds localIds (staged readGraph ms) ↔
      ∃ m ∈ ms, ∃ l ∈ localIds (readGraph m.root), x = mkId m.name l := by
  simp only [mergeIds, staged, List.flatMap_map, List.mem_flatMap, List.mem_map,
    tagOf_staged]
  constructor
  · rintro ⟨m, hm, l, hl, rfl⟩; exact ⟨m, hm, l, hl, rfl⟩
  · rintro ⟨m, hm, l, hl, rfl⟩; exact ⟨m, hm, l, hl, rfl⟩

/-- The merged ids, written with only the declared names and the ids of each member's own
graph: nothing else in a graph's bytes plays a part. -/
theorem mergeIds_staged (readGraph : Path → Bytes) (ms : List Member) :
    mergeIds localIds (staged readGraph ms) =
      (ms.map fun m => (m.name, localIds (readGraph m.root))).flatMap
        fun x => x.2.map (mkId x.1) := by
  simp [mergeIds, staged, List.flatMap_map, tagOf_staged]

/-- **Node ids do not depend on where the checkouts are.** Two systems whose members
have the same names and whose repositories' own graphs hold the same ids serve the same
ids, wherever the member directories and the home directory are, whatever else the
graphs' bytes hold (an absolute path graphify wrote, for one), and whatever each derived
directory held before (as long as it was left by Cairn). -/
theorem ids_location_independent (hash : Bytes → H) (hinj : ∀ a b, hash a = hash b → a = b)
    (ver : V) (rg₁ rg₂ : Path → Bytes) (ms₁ ms₂ : List Member)
    (same : ms₁.map (fun m => (m.name, localIds (rg₁ m.root))) =
      ms₂.map (fun m => (m.name, localIds (rg₂ m.root))))
    {d₁ d₂ : Derived H V} (h₁ : Vouches localIds hash d₁) (h₂ : Vouches localIds hash d₂) :
    (mergeStep localIds hash ver rg₁ ms₁ d₁).1 = (mergeStep localIds hash ver rg₂ ms₂ d₂).1 := by
  rw [(mergeStep_ids hash hinj ver rg₁ ms₁ h₁).1, (mergeStep_ids hash hinj ver rg₂ ms₂ h₂).1,
    mergeIds_staged, mergeIds_staged, same]

/-! ## Ids of different members never collide -/

/-- The characters `is_member_name` (`merge.rs:210`) allows: `a-z`, `0-9`, `-`, `_`, `.`. -/
def allowedChar (c : Char) : Bool :=
  ('a' ≤ c && c ≤ 'z') || ('0' ≤ c && c ≤ '9') || c == '-' || c == '_' || c == '.'

theorem colon_not_allowed : allowedChar ':' = false := by decide

theorem mkId_inj {n₁ n₂ : Name} (h₁ : ∀ c ∈ n₁, allowedChar c = true)
    (h₂ : ∀ c ∈ n₂, allowedChar c = true) {l₁ l₂ : List Char}
    (h : mkId n₁ l₁ = mkId n₂ l₂) : n₁ = n₂ ∧ l₁ = l₂ := by
  unfold mkId at h
  induction n₁ generalizing n₂ with
  | nil =>
    cases n₂ with
    | nil => simpa using h
    | cons c cs =>
      simp only [List.nil_append, List.cons_append, List.cons.injEq] at h
      have := h₂ c (List.mem_cons_self ..)
      rw [← h.1, colon_not_allowed] at this; cases this
  | cons c cs ih =>
    cases n₂ with
    | nil =>
      simp only [List.nil_append, List.cons_append, List.cons.injEq] at h
      have := h₁ c (List.mem_cons_self ..)
      rw [h.1, colon_not_allowed] at this; cases this
    | cons d ds =>
      simp only [List.cons_append, List.append_assoc, List.cons.injEq] at h
      obtain ⟨rfl, h⟩ := h
      have := ih (fun x hx => h₁ x (List.mem_cons_of_mem _ hx))
        (n₂ := ds) (fun x hx => h₂ x (List.mem_cons_of_mem _ hx)) (by simpa using h)
      exact ⟨by rw [this.1], this.2⟩

/-- Two members with different names never share an id. -/
theorem ids_disjoint {n₁ n₂ : Name} (h₁ : ∀ c ∈ n₁, allowedChar c = true)
    (h₂ : ∀ c ∈ n₂, allowedChar c = true) (hne : n₁ ≠ n₂) (l₁ l₂ : List Char) :
    mkId n₁ l₁ ≠ mkId n₂ l₂ := fun h => hne (mkId_inj h₁ h₂ h).1

end Cairn.SystemIds
