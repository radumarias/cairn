/-!
# `diff` reports exactly the nodes that changed

`same_content`, `diff` and `regrouped` in `crates/cairn-server/src/watch/mod.rs`
(lines 320, 352 and 380).

A node is its id, its community and everything else (`content`): label, kind, file,
span, signature, doc, content hash, category, complexity and summary. `same_content`
destructures `Node`, so a field added to it fails to compile there until it is put in
one group or the other; the split below is that destructuring.

`diff` collects into a `BTreeSet` and returns it as a sorted `Vec`; the model returns a
list with the same members (order and duplicates are left out). `regrouped` counts the
`(old, new)` community pairs in a `HashMap` and folds over it, in an order Rust does not
specify; the model folds over any list of the counted pairs, and the theorems hold for
every order.
-/

namespace Cairn.Diff

set_option linter.unusedSectionVars false

/-- A node: `cairn_core::Node`, split as `same_content` splits it. -/
structure Node (Id C : Type) where
  id : Id
  community : Option Nat
  content : C

variable {Id C : Type} [DecidableEq Id] [DecidableEq C]

/-- `same_content` (`watch/mod.rs:320`): every field but `community`. -/
def sameContent (a b : Node Id C) : Bool := decide (a.id = b.id ∧ a.content = b.content)

/-- `same_content` ignores the community. -/
theorem sameContent_community (a b : Node Id C) (x y : Option Nat) :
    sameContent { a with community := x } { b with community := y } = sameContent a b := rfl

/-- What `diff` reads of a snapshot: `graph().nodes()` (as ids, in order) and
`node(id)`, the enriched node of that id. -/
structure Snap (Id C : Type) where
  ids : List Id
  node : Id → Option (Node Id C)

/-- `nodes` is built from `graph.nodes()` keyed by id (`state.rs:175`): a node is found
exactly for the ids of the graph, and under its own id. -/
def Coherent (s : Snap Id C) : Prop :=
  (∀ i, (s.node i).isSome ↔ i ∈ s.ids) ∧ ∀ i n, s.node i = some n → n.id = i

abbrev Pair := Nat × Nat

/-- The order of Rust's `(u32, u32)`: lexicographic. -/
def lexLt (p q : Pair) : Bool := p.1 < q.1 || (p.1 == q.1 && p.2 < q.2)

/-- One step of the fold in `best` (`watch/mod.rs:397`):
`let slot = best.entry(key(pair)).or_insert((*pair, 0));`
`if *c > slot.1 || (*c == slot.1 && *pair < slot.0) { *slot = (*pair, *c); }` -/
def bestStep (key : Pair → Nat) (cnt : Pair → Nat) (acc : Nat → Option (Pair × Nat))
    (p : Pair) : Nat → Option (Pair × Nat) :=
  fun k =>
    if k = key p then
      let slot := (acc k).getD (p, 0)
      if cnt p > slot.2 || (cnt p == slot.2 && lexLt p slot.1) then some (p, cnt p)
      else some slot
    else acc k

/-- `best(key)`: the fold over the counted pairs, in the order `es`. -/
def best (key : Pair → Nat) (cnt : Pair → Nat) (es : List Pair) : Nat → Option (Pair × Nat) :=
  es.foldl (bestStep key cnt) (fun _ => none)

/-- The `(id, old community, new community)` of each node in both snapshots with a
community in both, in the order of the new graph. -/
def pairs (old new : Snap Id C) : List (Id × Pair) :=
  new.ids.filterMap fun i =>
    match old.node i, new.node i with
    | some o, some m =>
      match o.community, m.community with
      | some a, some b => some (i, (a, b))
      | _, _ => none
    | _, _ => none

/-- `lost`: nodes in both that gained or lost their community. -/
def lost (old new : Snap Id C) : List Id :=
  new.ids.filter fun i =>
    match old.node i, new.node i with
    | some o, some m => o.community.isSome != m.community.isSome
    | _, _ => false

/-- `count[(a, b)]`. -/
def cnt (ps : List (Id × Pair)) (p : Pair) : Nat := (ps.filter (fun x => x.2 == p)).length

/-- `by_old[a].0 != (a, b)`. The Rust indexes the map, which would panic on a missing
key; the key is always there (the pair itself was counted), and the model says `true`. -/
def notBest (b : Nat → Option (Pair × Nat)) (k : Nat) (p : Pair) : Bool :=
  match b k with
  | some (q, _) => q != p
  | none => true

/-- `regrouped` (`watch/mod.rs:380`), with `es` the order the `HashMap` gives. -/
def regrouped (old new : Snap Id C) (es : List Pair) : List Id :=
  let ps := pairs old new
  let byOld := best Prod.fst (cnt ps) es
  let byNew := best Prod.snd (cnt ps) es
  (ps.filter (fun x => notBest byOld x.2.1 x.2 || notBest byNew x.2.2 x.2)).map Prod.fst
    ++ lost old new

/-- `diff` (`watch/mod.rs:352`). -/
def diff (old new : Snap Id C) (es : List Pair) : List Id :=
  new.ids.filter (fun i =>
      !(match old.node i, new.node i with
        | some o, some m => sameContent o m
        | _, _ => false))
    ++ old.ids.filter (fun i => (new.node i).isNone)
    ++ regrouped old new es

/-- `es` is an order of the keys of `count`: exactly the pairs counted at least once. -/
def Enumerates (ps : List (Id × Pair)) (es : List Pair) : Prop :=
  ∀ p, p ∈ es ↔ 0 < cnt ps p

/-! ## The fold picks the best pair, in any order -/

/-- `p` is at least as good as `q`: counted more often, or as often and not greater. -/
def Beats (cnt : Pair → Nat) (p q : Pair) : Prop :=
  cnt q < cnt p ∨ (cnt q = cnt p ∧ (p = q ∨ lexLt p q = true))

theorem lexLt_irrefl (p : Pair) : lexLt p p = false := by
  simp [lexLt]

theorem lexLt_trans {p q r : Pair} (h₁ : lexLt p q = true) (h₂ : lexLt q r = true) :
    lexLt p r = true := by
  obtain ⟨p1, p2⟩ := p; obtain ⟨q1, q2⟩ := q; obtain ⟨r1, r2⟩ := r
  simp only [lexLt, Bool.or_eq_true, decide_eq_true_eq, Bool.and_eq_true, beq_iff_eq] at *
  omega

theorem lexLt_total (p q : Pair) : p = q ∨ lexLt p q = true ∨ lexLt q p = true := by
  obtain ⟨p1, p2⟩ := p; obtain ⟨q1, q2⟩ := q
  simp only [lexLt, Bool.or_eq_true, decide_eq_true_eq, Bool.and_eq_true, beq_iff_eq,
    Prod.mk.injEq]
  omega

theorem lexLt_asymm {p q : Pair} (h : lexLt p q = true) : lexLt q p = false := by
  obtain ⟨p1, p2⟩ := p; obtain ⟨q1, q2⟩ := q
  simp only [lexLt, Bool.or_eq_true, decide_eq_true_eq, Bool.and_eq_true, beq_iff_eq,
    Bool.or_eq_false_iff, decide_eq_false_iff_not, Bool.and_eq_false_imp] at *
  omega

theorem beats_refl (c : Pair → Nat) (p : Pair) : Beats c p p := Or.inr ⟨rfl, Or.inl rfl⟩

theorem beats_trans {c : Pair → Nat} {p q r : Pair} (h₁ : Beats c p q) (h₂ : Beats c q r) :
    Beats c p r := by
  unfold Beats at *
  rcases h₁ with h₁ | ⟨e₁, rfl | l₁⟩ <;> rcases h₂ with h₂ | ⟨e₂, rfl | l₂⟩
  all_goals first
    | (left; omega)
    | exact Or.inr ⟨by omega, Or.inl rfl⟩
    | exact Or.inr ⟨by omega, Or.inr ‹_›⟩
    | exact Or.inr ⟨by omega, Or.inr (lexLt_trans l₁ l₂)⟩

theorem beats_antisymm {c : Pair → Nat} {p q : Pair} (h₁ : Beats c p q) (h₂ : Beats c q p) :
    p = q := by
  unfold Beats at *
  rcases h₁ with h₁ | ⟨_, rfl | l₁⟩
  · rcases h₂ with h₂ | ⟨_, _⟩ <;> omega
  · rfl
  · rcases h₂ with h₂ | ⟨_, e | l₂⟩
    · omega
    · exact e.symm
    · rw [lexLt_asymm l₁] at l₂; cases l₂

/-- What the fold keeps for each key, after the pairs `seen`: nothing when no pair
seen has that key; otherwise a pair seen with that key, with its count, that beats
every pair seen with that key. -/
def Inv (key cnt : Pair → Nat) (acc : Nat → Option (Pair × Nat)) (seen : List Pair) : Prop :=
  ∀ k, match acc k with
    | none => ∀ q ∈ seen, key q ≠ k
    | some (p, c) => c = cnt p ∧ key p = k ∧ p ∈ seen ∧
        ∀ q ∈ seen, key q = k → Beats cnt p q

theorem inv_step {key cnt : Pair → Nat} {acc : Nat → Option (Pair × Nat)} {seen : List Pair}
    (h : Inv key cnt acc seen) (p : Pair) :
    Inv key cnt (bestStep key cnt acc p) (seen ++ [p]) := by
  intro k
  unfold bestStep
  by_cases hk : k = key p
  · subst hk
    simp only [↓reduceIte]
    have hk' := h (key p)
    cases ha : acc (key p) with
    | none =>
      rw [ha] at hk'
      -- The slot is `(p, 0)`; either way it becomes `(p, cnt p)`.
      have : (if cnt p > 0 || (cnt p == 0 && lexLt p p) then some (p, cnt p)
          else some (p, 0)) = some (p, cnt p) := by
        rw [lexLt_irrefl]; by_cases h0 : cnt p = 0 <;> simp [h0]
      simp only [Option.getD_none, this]
      refine ⟨by simp, by simp, by simp, ?_⟩
      intro q hq hqk
      rcases List.mem_append.1 hq with hq | hq
      · exact absurd hqk (hk' q hq)
      · simp at hq; subst hq; exact beats_refl _ _
    | some sc =>
      obtain ⟨s, c⟩ := sc
      rw [ha] at hk'
      obtain ⟨hc, hs, hsm, hb⟩ := hk'
      subst hc
      simp only [Option.getD_some]
      by_cases hw : (cnt p > cnt s || (cnt p == cnt s && lexLt p s)) = true
      · simp only [hw, ite_true]
        have ps : Beats cnt p s := by
          simp only [Bool.or_eq_true, decide_eq_true_eq, Bool.and_eq_true, beq_iff_eq] at hw
          rcases hw with hw | ⟨e, l⟩
          · exact Or.inl hw
          · exact Or.inr ⟨e.symm, Or.inr l⟩
        refine ⟨by simp, by simp, by simp, ?_⟩
        intro q hq hqk
        rcases List.mem_append.1 hq with hq | hq
        · exact beats_trans ps (hb q hq hqk)
        · simp at hq; subst hq; exact beats_refl _ _
      · simp only [Bool.not_eq_true] at hw
        simp only [hw]
        refine ⟨rfl, hs, by simp [hsm], ?_⟩
        intro q hq hqk
        rcases List.mem_append.1 hq with hq | hq
        · exact hb q hq hqk
        · simp at hq; subst hq
          simp only [Bool.or_eq_false_iff, decide_eq_false_iff_not, Bool.and_eq_false_imp,
            beq_iff_eq] at hw
          obtain ⟨h1, h2⟩ := hw
          by_cases e : cnt q = cnt s
          · rcases lexLt_total q s with r | r | r
            · exact Or.inr ⟨e, Or.inl r.symm⟩
            · rw [h2 e] at r; cases r
            · exact Or.inr ⟨e, Or.inr r⟩
          · exact Or.inl (by omega)
  · simp only [hk, ↓reduceIte]
    have hk' := h k
    cases ha : acc k with
    | none =>
      rw [ha] at hk'
      intro q hq
      rcases List.mem_append.1 hq with hq | hq
      · exact hk' q hq
      · simp at hq; subst hq; exact fun e => hk e.symm
    | some sc =>
      obtain ⟨s, c⟩ := sc
      rw [ha] at hk'
      obtain ⟨hc, hs, hsm, hb⟩ := hk'
      refine ⟨hc, hs, by simp [hsm], ?_⟩
      intro q hq hqk
      rcases List.mem_append.1 hq with hq | hq
      · exact hb q hq hqk
      · simp at hq; subst hq; exact absurd hqk.symm hk

theorem inv_foldl {key cnt : Pair → Nat} :
    ∀ (es : List Pair) {acc : Nat → Option (Pair × Nat)} {seen : List Pair},
      Inv key cnt acc seen → Inv key cnt (es.foldl (bestStep key cnt) acc) (seen ++ es)
  | [], acc, seen, h => by simpa using h
  | p :: es, acc, seen, h => by
    have := inv_foldl es (inv_step h p)
    simpa using this

theorem inv_best (key cnt : Pair → Nat) (es : List Pair) :
    Inv key cnt (best key cnt es) es := by
  have := inv_foldl (key := key) (cnt := cnt) es (acc := fun _ => none) (seen := [])
    (by intro k; simp)
  simpa [best] using this

/-- The best pair with key `k` among the counted pairs: counted most often, the least
of those that tie. -/
def IsBest (key cnt : Pair → Nat) (k : Nat) (p : Pair) : Prop :=
  0 < cnt p ∧ key p = k ∧ ∀ q, 0 < cnt q → key q = k → Beats cnt p q

theorem isBest_unique {key cnt : Pair → Nat} {k : Nat} {p q : Pair}
    (hp : IsBest key cnt k p) (hq : IsBest key cnt k q) : p = q :=
  beats_antisymm (hp.2.2 q hq.1 hq.2.1) (hq.2.2 p hp.1 hp.2.1)

/-- **The fold is the best pair, whatever the order.** For every key some counted pair
has, `best` holds the best pair with that key. -/
theorem best_isBest {key cnt : Pair → Nat} {es : List Pair} (he : ∀ p, p ∈ es ↔ 0 < cnt p)
    {p₀ : Pair} (h₀ : 0 < cnt p₀) :
    ∃ p, best key cnt es (key p₀) = some (p, cnt p) ∧ IsBest key cnt (key p₀) p := by
  have h := inv_best key cnt es (key p₀)
  cases hb : best key cnt es (key p₀) with
  | none =>
    rw [hb] at h
    exact absurd rfl (h p₀ ((he p₀).2 h₀))
  | some sc =>
    obtain ⟨s, c⟩ := sc
    rw [hb] at h
    obtain ⟨hc, hs, hsm, hbeat⟩ := h
    exact ⟨s, by rw [hc], (he s).1 hsm, hs, fun q hq hqk => hbeat q ((he q).2 hq) hqk⟩

/-! ## What `regrouped` and `diff` list -/

theorem cnt_pos_of_mem {ps : List (Id × Pair)} {x : Id × Pair} (h : x ∈ ps) : 0 < cnt ps x.2 := by
  unfold cnt
  exact List.length_pos_of_mem (List.mem_filter.2 ⟨h, by simp⟩)

theorem exists_of_cnt_pos {ps : List (Id × Pair)} {p : Pair} (h : 0 < cnt ps p) :
    ∃ x ∈ ps, x.2 = p := by
  unfold cnt at h
  obtain ⟨x, hx⟩ := List.exists_mem_of_length_pos h
  obtain ⟨hm, he⟩ := List.mem_filter.1 hx
  exact ⟨x, hm, by simpa using he⟩

theorem notBest_iff {key cnt : Pair → Nat} {es : List Pair} (he : ∀ p, p ∈ es ↔ 0 < cnt p)
    {p : Pair} (hp : 0 < cnt p) :
    notBest (best key cnt es) (key p) p = true ↔ ¬ IsBest key cnt (key p) p := by
  obtain ⟨q, hq, hbest⟩ := best_isBest (key := key) he hp
  unfold notBest
  rw [hq]
  simp only [bne_iff_ne, ne_eq]
  constructor
  · intro hne hp'; exact hne (isBest_unique hbest hp')
  · intro hn e; subst e; exact hn hbest

theorem mem_pairs {old new : Snap Id C} {i : Id} {p : Pair} :
    (i, p) ∈ pairs old new ↔ i ∈ new.ids ∧ ∃ o m, old.node i = some o ∧ new.node i = some m ∧
      o.community = some p.1 ∧ m.community = some p.2 := by
  unfold pairs
  rw [List.mem_filterMap]
  constructor
  · rintro ⟨j, hj, h⟩
    split at h
    · rename_i o m ho hm
      split at h
      · rename_i a b ha hb
        cases h
        exact ⟨hj, o, m, ho, hm, ha, hb⟩
      · cases h
    · cases h
  · rintro ⟨hi, o, m, ho, hm, ha, hb⟩
    exact ⟨i, hi, by simp [ho, hm, ha, hb]⟩

theorem mem_lost {old new : Snap Id C} {i : Id} :
    i ∈ lost old new ↔ i ∈ new.ids ∧ ∃ o m, old.node i = some o ∧ new.node i = some m ∧
      o.community.isSome ≠ m.community.isSome := by
  unfold lost
  rw [List.mem_filter]
  constructor
  · rintro ⟨hi, h⟩
    split at h
    · rename_i o m ho hm; exact ⟨hi, o, m, ho, hm, by simpa using h⟩
    · cases h
  · rintro ⟨hi, o, m, ho, hm, h⟩
    exact ⟨hi, by simp [ho, hm, h]⟩

/-- **What `regrouped` lists, without the fold.** A node is regrouped exactly when it
is in both snapshots and either gained or lost its community, or its pair
`(old community, new community)` is not the best pair of its old community or of its
new one. The `HashMap` order plays no part. -/
theorem mem_regrouped {old new : Snap Id C} {es : List Pair}
    (he : Enumerates (pairs old new) es) {i : Id} :
    i ∈ regrouped old new es ↔
      (∃ p, (i, p) ∈ pairs old new ∧
        (¬ IsBest Prod.fst (cnt (pairs old new)) p.1 p ∨
         ¬ IsBest Prod.snd (cnt (pairs old new)) p.2 p))
      ∨ i ∈ lost old new := by
  unfold regrouped
  simp only [List.mem_append, List.mem_map, List.mem_filter, Bool.or_eq_true]
  apply or_congr_left
  constructor
  · rintro ⟨⟨j, p⟩, ⟨hm, h⟩, rfl⟩
    have hp := cnt_pos_of_mem hm
    refine ⟨p, hm, ?_⟩
    rcases h with h | h
    · exact Or.inl ((notBest_iff (key := Prod.fst) he hp).1 h)
    · exact Or.inr ((notBest_iff (key := Prod.snd) he hp).1 h)
  · rintro ⟨p, hm, h⟩
    have hp := cnt_pos_of_mem hm
    refine ⟨(i, p), ⟨hm, ?_⟩, rfl⟩
    rcases h with h | h
    · exact Or.inl ((notBest_iff (key := Prod.fst) he hp).2 h)
    · exact Or.inr ((notBest_iff (key := Prod.snd) he hp).2 h)

/-- The `HashMap` order does not change what `regrouped` lists. -/
theorem regrouped_order_independent {old new : Snap Id C} {es₁ es₂ : List Pair}
    (h₁ : Enumerates (pairs old new) es₁) (h₂ : Enumerates (pairs old new) es₂) (i : Id) :
    i ∈ regrouped old new es₁ ↔ i ∈ regrouped old new es₂ := by
  rw [mem_regrouped h₁, mem_regrouped h₂]

/-- A regrouped node is in both snapshots and has a community in at least one. -/
theorem regrouped_in_both {old new : Snap Id C} {es : List Pair}
    (he : Enumerates (pairs old new) es) {i : Id} (h : i ∈ regrouped old new es) :
    ∃ o m, old.node i = some o ∧ new.node i = some m ∧
      (o.community.isSome ∨ m.community.isSome) := by
  rcases (mem_regrouped he).1 h with ⟨p, hm, _⟩ | hl
  · obtain ⟨_, o, m, ho, hm, ha, _⟩ := mem_pairs.1 hm
    exact ⟨o, m, ho, hm, Or.inl (by simp [ha])⟩
  · obtain ⟨_, o, m, ho, hm, hne⟩ := mem_lost.1 hl
    refine ⟨o, m, ho, hm, ?_⟩
    revert hne
    cases o.community <;> cases m.community <;> simp

/-- A node added to the new snapshot. -/
def Added (old new : Snap Id C) (i : Id) : Prop := i ∈ new.ids ∧ old.node i = none

/-- A node removed from the old snapshot. -/
def Removed (old new : Snap Id C) (i : Id) : Prop := i ∈ old.ids ∧ new.node i = none

/-- A node in both whose content (all but the community) changed. -/
def Changed (old new : Snap Id C) (i : Id) : Prop :=
  ∃ o m, old.node i = some o ∧ new.node i = some m ∧ o.content ≠ m.content

/-- **`diff` is exact.** Under coherent snapshots, an id is in `diff` exactly when the
node was added, removed, changed in content, or regrouped. -/
theorem mem_diff {old new : Snap Id C} (ho : Coherent old) (hn : Coherent new) {es : List Pair}
    (i : Id) :
    i ∈ diff old new es ↔
      Added old new i ∨ Removed old new i ∨ Changed old new i ∨ i ∈ regrouped old new es := by
  unfold diff Added Removed Changed
  simp only [List.mem_append, List.mem_filter, Bool.not_eq_true', Option.isNone_iff_eq_none]
  have side : (i ∈ new.ids ∧ (match old.node i, new.node i with
        | some o, some m => sameContent o m
        | _, _ => false) = false) ↔
      (i ∈ new.ids ∧ old.node i = none) ∨
        ∃ o m, old.node i = some o ∧ new.node i = some m ∧ o.content ≠ m.content := by
    constructor
    · rintro ⟨hi, h⟩
      cases eo : old.node i with
      | none => exact Or.inl ⟨hi, rfl⟩
      | some o =>
        have hs := (hn.1 i).2 hi
        cases em : new.node i with
        | none => rw [em] at hs; cases hs
        | some m =>
          rw [eo, em] at h
          refine Or.inr ⟨o, m, rfl, rfl, fun hc => ?_⟩
          have : o.id = m.id := (ho.2 i o eo).trans (hn.2 i m em).symm
          simp [sameContent, this, hc] at h
    · rintro (⟨hi, h⟩ | ⟨o, m, eo, em, hc⟩)
      · exact ⟨hi, by rw [h]⟩
      · refine ⟨(hn.1 i).1 (by simp [em]), ?_⟩
        rw [eo, em]; simp [sameContent, hc]
  rw [side]
  constructor
  · rintro (((h | h) | h) | h)
    · exact Or.inl h
    · exact Or.inr (Or.inr (Or.inl h))
    · exact Or.inr (Or.inl h)
    · exact Or.inr (Or.inr (Or.inr h))
  · rintro (h | h | h | h)
    · exact Or.inl (Or.inl (Or.inl h))
    · exact Or.inl (Or.inr h)
    · exact Or.inl (Or.inl (Or.inr h))
    · exact Or.inr h

/-- The communities are renumbered and nothing else: each common node's new
community is its old one under one injective renaming `σ`. -/
def Renumbered (old new : Snap Id C) (σ : Nat → Nat) : Prop :=
  (∀ a b, σ a = σ b → a = b) ∧
    ∀ i o m, old.node i = some o → new.node i = some m → m.community = o.community.map σ

/-- **A renumbering lists no node** (the doc comment of `regrouped`). -/
theorem regrouped_renumbered {old new : Snap Id C} {σ : Nat → Nat}
    (hσ : Renumbered old new σ) {es : List Pair} (he : Enumerates (pairs old new) es) :
    regrouped old new es = [] := by
  apply List.eq_nil_iff_forall_not_mem.2
  intro i hi
  -- Every counted pair is `(a, σ a)`.
  have shape : ∀ q, 0 < cnt (pairs old new) q → q.2 = σ q.1 := by
    intro q hq
    obtain ⟨⟨j, q'⟩, hm, rfl⟩ := exists_of_cnt_pos hq
    obtain ⟨_, o, m, ho, hm', ha, hb⟩ := mem_pairs.1 hm
    have := hσ.2 j o m ho hm'
    rw [ha, hb] at this
    simpa using this
  rcases (mem_regrouped he).1 hi with ⟨p, hm, h⟩ | hl
  · have hp := cnt_pos_of_mem hm
    have hp2 := shape p hp
    apply h.elim <;> intro hn <;> apply hn <;> refine ⟨hp, rfl, ?_⟩ <;> intro q hq hqk
    · have := shape q hq
      have : q = p := by
        obtain ⟨q1, q2⟩ := q; obtain ⟨p1, p2⟩ := p
        simp only at *; subst hqk; rw [this, hp2]
      subst this; exact beats_refl _ _
    · have hq2 := shape q hq
      have : q = p := by
        obtain ⟨q1, q2⟩ := q; obtain ⟨p1, p2⟩ := p
        simp only at *
        have e1 : q1 = p1 := hσ.1 _ _ (by rw [← hq2, ← hp2, hqk])
        rw [e1, hqk]
      subst this; exact beats_refl _ _
  · obtain ⟨_, o, m, ho, hm, hne⟩ := mem_lost.1 hl
    apply hne
    rw [hσ.2 i o m ho hm]
    cases o.community <;> rfl

/-- **The issue's statement**, which holds when communities are only renumbered: then
`diff` lists exactly the nodes added, removed or changed in content. With a real
regrouping it lists those and the regrouped nodes (`mem_diff`). -/
theorem diff_exact_of_renumbered {old new : Snap Id C} (ho : Coherent old)
    (hn : Coherent new) {σ : Nat → Nat} (hσ : Renumbered old new σ) {es : List Pair}
    (he : Enumerates (pairs old new) es) (i : Id) :
    i ∈ diff old new es ↔ Added old new i ∨ Removed old new i ∨ Changed old new i := by
  rw [mem_diff ho hn, regrouped_renumbered hσ he]
  simp

end Cairn.Diff
