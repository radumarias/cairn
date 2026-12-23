/-!
# The parse cache: `cairn_enrich::Memo`

`Memo<K, V>` (`crates/cairn-enrich/src/lib.rs:94`) maps a key to the value computed
for it. `get_or` (`lib.rs:117`) returns the cached value, or computes `make()`, stores
it and reports that it computed. `keep_only` (`lib.rs:128`) drops every key a run did
not use.

The model is sequential: a run is a fold over the files in order. The Rust runs the
files in parallel, with one `OnceLock` per key; since `make` is a function of the
input, every thread that could fill a cell would put the same value there, so the
order does not change any value. This is an assumption of the model, not a theorem
(see the README).

Each input `I` goes with the file `F` it came from, as the Rust tuples do
(`calls.rs:231`, `complexity.rs:213`, the `FileOutcome` of `lib.rs:405`).
-/

namespace Cairn

/-- What a `Memo` holds: for each key, the value stored for it, if any. -/
structure Memo (K V : Type) where
  get : K → Option V

namespace Memo

variable {F I K V : Type} [DecidableEq K]

/-- `Memo::default()`, the cache of `Arc::default()` in `Snapshot::build`. -/
def empty : Memo K V := ⟨fun _ => none⟩

def insert (m : Memo K V) (k : K) (v : V) : Memo K V :=
  ⟨fun k' => if k' = k then some v else m.get k'⟩

/-- `Memo::keep_only`. -/
def keepOnly (m : Memo K V) (used : List K) : Memo K V :=
  ⟨fun k => if k ∈ used then m.get k else none⟩

/-- The key decides the value: two inputs with one key give one value. For the
outline cache the key is `(language name, blake3 of the bytes)` and the value is the
language's outline of those bytes, so this holds when no two languages share a name and
blake3 does not collide on the files seen. -/
def KeyDetermines (key : I → K) (make : I → V) : Prop :=
  ∀ i j, key i = key j → make i = make j

/-- Every stored value is what `make` gives for some input with that key. Only
`get_or` stores, and it stores `make()` of the input it was called with. -/
def Sound (key : I → K) (make : I → V) (m : Memo K V) : Prop :=
  ∀ k v, m.get k = some v → ∃ i, key i = k ∧ make i = v

/-- `Memo::get_or`: the value, the cache after, and whether this call computed. -/
def getOr (key : I → K) (make : I → V) (m : Memo K V) (i : I) : V × Memo K V × Bool :=
  match m.get (key i) with
  | some v => (v, m, false)
  | none => (make i, m.insert (key i) (make i), true)

/-- One `get_or` per file, in order: the values with their files, the cache, and how
many values were computed (`files_parsed` for the outline cache). -/
def lookupAll (key : I → K) (make : I → V) (m : Memo K V) :
    List (F × I) → List (F × V) × Memo K V × Nat
  | [] => ([], m, 0)
  | (f, i) :: rest =>
    let r := getOr key make m i
    let s := lookupAll key make r.2.1 rest
    ((f, r.1) :: s.1, s.2.1, s.2.2 + (if r.2.2 then 1 else 0))

/-- One run over one cache: look every file up, then `keep_only` the keys used. -/
def run (key : I → K) (make : I → V) (m : Memo K V) (ins : List (F × I)) :
    List (F × V) × Memo K V × Nat :=
  let r := lookupAll key make m ins
  (r.1, r.2.1.keepOnly (ins.map (fun p => key p.2)), r.2.2)

omit [DecidableEq K] in
theorem ext' {m₁ m₂ : Memo K V} (h : ∀ k, m₁.get k = m₂.get k) : m₁ = m₂ := by
  cases m₁; cases m₂; simp only [mk.injEq]; funext k; exact h k

omit [DecidableEq K] in
theorem empty_sound (key : I → K) (make : I → V) : Sound key make (empty : Memo K V) := by
  intro k v h; simp [empty] at h

section
variable {key : I → K} {make : I → V}

theorem getOr_fst {m : Memo K V} (hs : Sound key make m) (hd : KeyDetermines key make)
    (i : I) : (getOr key make m i).1 = make i := by
  unfold getOr
  cases h : m.get (key i) with
  | none => rfl
  | some v =>
    obtain ⟨j, hj, rfl⟩ := hs _ _ h
    exact hd j i hj

theorem getOr_sound {m : Memo K V} (hs : Sound key make m) (i : I) :
    Sound key make (getOr key make m i).2.1 := by
  unfold getOr
  cases m.get (key i) with
  | some v => exact hs
  | none =>
    intro k v h
    simp only [insert] at h
    split at h
    · cases h; exact ⟨i, by simp_all⟩
    · exact hs _ _ h

/-- A key once stored stays stored through a `get_or`. -/
theorem getOr_mono {m : Memo K V} (i : I) (k : K) (h : m.get k ≠ none) :
    (getOr key make m i).2.1.get k ≠ none := by
  unfold getOr
  cases m.get (key i) with
  | some v => exact h
  | none => simp only [insert]; split <;> simp_all

theorem getOr_has (m : Memo K V) (i : I) : (getOr key make m i).2.1.get (key i) ≠ none := by
  unfold getOr
  cases h : m.get (key i) with
  | some v => simp [h]
  | none => simp [insert]

theorem lookupAll_fst {m : Memo K V} (hs : Sound key make m) (hd : KeyDetermines key make)
    (ins : List (F × I)) :
    (lookupAll key make m ins).1 = ins.map (fun p => (p.1, make p.2)) := by
  induction ins generalizing m with
  | nil => rfl
  | cons p rest ih =>
    obtain ⟨f, i⟩ := p
    simp only [lookupAll, List.map_cons, getOr_fst hs hd, ih (getOr_sound hs i)]

theorem lookupAll_sound {m : Memo K V} (hs : Sound key make m) (ins : List (F × I)) :
    Sound key make (lookupAll key make m ins).2.1 := by
  induction ins generalizing m with
  | nil => exact hs
  | cons p rest ih => obtain ⟨f, i⟩ := p; exact ih (getOr_sound hs i)

theorem lookupAll_mono {m : Memo K V} (ins : List (F × I)) (k : K) (h : m.get k ≠ none) :
    (lookupAll key make m ins).2.1.get k ≠ none := by
  induction ins generalizing m with
  | nil => exact h
  | cons p rest ih => obtain ⟨f, i⟩ := p; exact ih (getOr_mono i k h)

theorem lookupAll_has (m : Memo K V) (ins : List (F × I)) :
    ∀ p ∈ ins, (lookupAll key make m ins).2.1.get (key p.2) ≠ none := by
  induction ins generalizing m with
  | nil => intro p hp; cases hp
  | cons q rest ih =>
    obtain ⟨f, i⟩ := q
    intro p hp
    cases hp with
    | head => exact lookupAll_mono rest _ (getOr_has m i)
    | tail _ hp => exact ih _ p hp

/-- When every key is already stored, a run computes nothing and changes nothing. -/
theorem lookupAll_hits (m : Memo K V) (ins : List (F × I))
    (h : ∀ p ∈ ins, m.get (key p.2) ≠ none) :
    (lookupAll key make m ins).2.1 = m ∧ (lookupAll key make m ins).2.2 = 0 := by
  induction ins with
  | nil => exact ⟨rfl, rfl⟩
  | cons q rest ih =>
    obtain ⟨f, i⟩ := q
    have hq := h (f, i) (List.mem_cons_self ..)
    have hr := ih (fun p hp => h p (List.mem_cons_of_mem _ hp))
    cases hk : m.get (key i) with
    | none => exact absurd hk hq
    | some v => simp_all [lookupAll, getOr]

theorem run_fst {m : Memo K V} (hs : Sound key make m) (hd : KeyDetermines key make)
    (ins : List (F × I)) : (run key make m ins).1 = ins.map (fun p => (p.1, make p.2)) :=
  lookupAll_fst hs hd ins

theorem run_sound {m : Memo K V} (hs : Sound key make m) (ins : List (F × I)) :
    Sound key make (run key make m ins).2.1 := by
  intro k v h
  simp only [run, keepOnly] at h
  split at h
  · exact lookupAll_sound hs ins _ _ h
  · cases h

theorem run_has (m : Memo K V) (ins : List (F × I)) :
    ∀ p ∈ ins, (run key make m ins).2.1.get (key p.2) ≠ none := by
  intro p hp
  have hu : key p.2 ∈ ins.map (fun p => key p.2) := List.mem_map.2 ⟨p, hp, rfl⟩
  simp only [run, keepOnly, hu, ite_true]
  exact lookupAll_has m ins p hp

/-- The cache a run leaves is decided by the files it read: from any two sound caches,
the same inputs leave the same cache. So a rebuilt snapshot holds the cache a fresh
build would hold. -/
theorem run_cache_eq {m₁ m₂ : Memo K V} (h₁ : Sound key make m₁) (h₂ : Sound key make m₂)
    (hd : KeyDetermines key make) (ins : List (F × I)) :
    (run key make m₁ ins).2.1 = (run key make m₂ ins).2.1 := by
  apply ext'
  intro k
  simp only [run, keepOnly]
  split
  · rename_i hk
    obtain ⟨p, hp, rfl⟩ := List.mem_map.1 hk
    have a₁ := lookupAll_has (key := key) (make := make) m₁ ins p hp
    have a₂ := lookupAll_has (key := key) (make := make) m₂ ins p hp
    cases e₁ : (lookupAll key make m₁ ins).2.1.get (key p.2) with
    | none => exact absurd e₁ a₁
    | some v₁ =>
      cases e₂ : (lookupAll key make m₂ ins).2.1.get (key p.2) with
      | none => exact absurd e₂ a₂
      | some v₂ =>
        obtain ⟨j₁, hj₁, rfl⟩ := lookupAll_sound h₁ ins _ _ e₁
        obtain ⟨j₂, hj₂, rfl⟩ := lookupAll_sound h₂ ins _ _ e₂
        rw [hd j₁ j₂ (hj₁.trans hj₂.symm)]
  · rfl

/-- A run over a cache that already holds every key it needs computes nothing. -/
theorem run_hits (m : Memo K V) (ins : List (F × I))
    (h : ∀ p ∈ ins, m.get (key p.2) ≠ none) : (run key make m ins).2.2 = 0 :=
  (lookupAll_hits m ins h).2

/-- A run computes at most one value per input whose key the cache it started from
lacked: unchanged contents are never parsed again. -/
theorem lookupAll_count_le (m : Memo K V) (ins : List (F × I)) :
    (lookupAll key make m ins).2.2 ≤ (ins.filter (fun p => (m.get (key p.2)).isNone)).length := by
  induction ins generalizing m with
  | nil => simp [lookupAll]
  | cons q rest ih =>
    obtain ⟨f, i⟩ := q
    have step := ih (getOr key make m i).2.1
    -- The cache after the first lookup holds every key `m` held.
    have mono : (rest.filter (fun p => ((getOr key make m i).2.1.get (key p.2)).isNone)).length
        ≤ (rest.filter (fun p => (m.get (key p.2)).isNone)).length := by
      apply filter_length_mono
      intro p hp
      cases e : m.get (key p.2) with
      | none => rfl
      | some v =>
        have := getOr_mono (key := key) (make := make) (m := m) i (key p.2) (by simp [e])
        cases e' : (getOr key make m i).2.1.get (key p.2) with
        | none => exact absurd e' this
        | some _ => simp [e'] at hp
    simp only [lookupAll, List.filter_cons]
    cases hk : m.get (key i) with
    | none =>
      simp only [getOr, hk, Option.isNone_none, ite_true, List.length_cons] at step mono ⊢
      omega
    | some v =>
      simp only [getOr, hk, Option.isNone_some] at step mono ⊢
      simp
      omega
where
  filter_length_mono {α : Type} {p q : α → Bool} :
      ∀ {l : List α}, (∀ x, p x = true → q x = true) →
        (l.filter p).length ≤ (l.filter q).length
    | [], _ => by simp
    | x :: xs, h => by
      have ih := filter_length_mono (l := xs) h
      simp only [List.filter_cons]
      by_cases hp : p x = true
      · simp [hp, h x hp]; omega
      · by_cases hq : q x = true
        · simp [hp, hq]; omega
        · simp [hp, hq]; omega

end

end Memo

end Cairn
