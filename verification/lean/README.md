# Lean proofs: incremental rebuild, `diff`, system node ids (FV4)

Machine-checked proofs, over an abstract model, of three claims the live refresh rests
on. Issue #249, epic #245, design note `docs/design/formal-verification.md`.

**A proof covers the model, not the code.** The tables below say what each Lean
definition stands for in the Rust (`path:line` at commit `ca073a8`), what the model
leaves out, and every assumption. That is what a reviewer checks. A change to a Rust
item listed here updates this directory in the same pull request.

```bash
verification/lean/check.sh   # lake build, no sorry/axiom, prints the axioms of each theorem
```

The toolchain is pinned in `lean-toolchain` (Lean 4.37.1); there are no dependencies
(no Mathlib), so the first build takes seconds.

## Results

| Claim | Lean theorem | Result |
| --- | --- | --- |
| `rebuild old` equals `build` for any next graph and disk, cache included, except `files_parsed` | `Cairn.rebuild_eq_build`, `Cairn.rebuild_after_changes` | proved |
| A rebuild with nothing changed parses nothing; in general it parses only contents the old cache lacks | `Cairn.rebuild_unchanged_parses_nothing`, `Cairn.rebuild_parses_only_new` | proved |
| `diff` = added ∪ removed ∪ changed in content (all but `community`) ∪ regrouped | `Cairn.Diff.mem_diff` | proved |
| What `regrouped` lists, stated without the fold, and the same for every `HashMap` order | `Cairn.Diff.mem_regrouped`, `Cairn.Diff.regrouped_order_independent` | proved |
| A pure renumbering of communities regroups nothing, so `diff` is exactly added ∪ removed ∪ changed | `Cairn.Diff.regrouped_renumbered`, `Cairn.Diff.diff_exact_of_renumbered` | proved |
| A system's ids depend only on the declared names and the ids in each repository's own graph (not on the rest of its bytes, such as an absolute path graphify wrote), not on where the checkouts or the home directory are, whether the merged graph is reused or not | `Cairn.SystemIds.ids_location_independent`, `Cairn.SystemIds.mergeStep_ids`, `Cairn.SystemIds.mem_mergeIds` | proved |
| A crash anywhere in `commit` never leaves a record that vouches for a graph it does not describe | `Cairn.SystemIds.commit_vouches` | proved |
| Ids of two members never collide | `Cairn.SystemIds.ids_disjoint` | proved |

No counterexample to what the code is meant to do was found. One statement of the issue
is false as worded and is proved in its precise form instead: `diff` does not return
*only* the nodes added, removed or changed in content; it also returns the regrouped
ones, on purpose (the doc comment of `regrouped`, `watch/mod.rs:372`, says so). It
returns exactly the first three when the communities are only renumbered.
`CairnVerify/Sanity.lean` computes a merge of two communities where `diff` lists a node
that differs only in its community number. That contradicts the doc comment of `diff`
itself (`watch/mod.rs:350`: "A node whose only difference is its community number is
not listed"), which is wrong for a regrouped node. The behaviour is intended and
already tested (`diff_lists_the_smaller_side_of_a_merge_or_split`, `watch/mod.rs:1045`),
so this is not filed as a bug: the comment should be reworded, in its own pull request.

`CairnVerify/Sanity.lean` also shows that the rebuild theorem needs its main
hypothesis: with a toy cache whose key leaves out the file's path while the value reads
it, Lean computes a rebuild that serves a renamed file's old outline, unlike the build.

## Files

| File | What it holds |
| --- | --- |
| `CairnVerify/Memo.lean` | The parse cache and its lemmas: a sound cache returns what parsing returns, and the cache a run leaves depends only on the files it read. |
| `CairnVerify/Rebuild.lean` | `Snapshot::assemble` step by step, `build`, `rebuild`, the rebuild theorems. |
| `CairnVerify/Diff.lean` | `same_content`, `diff`, `regrouped` and the fold in `best`, and their theorems. |
| `CairnVerify/SystemIds.lean` | Staging, graphify's tag, the merge and its reuse, `commit`, the id theorems. |
| `CairnVerify/Sanity.lean` | The two concrete cases above. |
| `Axioms.lean`, `check.sh` | Prints each headline theorem's axioms; `check.sh` fails on `sorry`, a new axiom, or any axiom beyond `propext`, `Quot.sound` and `Classical.choice`. |

## Mapping: rebuild (`CairnVerify/Memo.lean`, `CairnVerify/Rebuild.lean`)

| Lean | Rust | Left out |
| --- | --- | --- |
| `Memo K V` (`get : K → Option V`) | `Memo<K, V>`, `crates/cairn-enrich/src/lib.rs:94` | The `Mutex` and the `OnceLock` cells (see A3). |
| `Memo.getOr` | `Memo::get_or`, `lib.rs:117` | |
| `Memo.keepOnly` | `Memo::keep_only`, `lib.rs:128` | |
| `Memo.lookupAll`, `Memo.run` | the `par_iter` over files then `keep_only`: `Enricher::enrich` `lib.rs:309`/`lib.rs:375`, `calls::infer_with` `crates/cairn-enrich/src/calls.rs:231`/`calls.rs:244`, `complexity::grade_with` `crates/cairn-enrich/src/complexity.rs:213`/`complexity.rs:235` | Runs in file order instead of in parallel (A3). |
| `Caches` | `Enricher { outlines, calls, branches }`, `lib.rs:73` | |
| `Steps.outlineKey`, `Steps.outline` | `(lang.name(), file_hash(&bytes))` and `lang.outline(&lf_endings(from_utf8_lossy(bytes)))`, `lib.rs:417`-`lib.rs:419` | |
| `Steps.callsKey`, `Steps.calls` | `file_hash(&bytes)` and `file_calls(&from_utf8_lossy(&bytes))`, `calls.rs:235`-`calls.rs:236` | |
| `Steps.branchKey`, `Steps.branches` | `(is_rust, file_hash(&bytes))` and `BranchLines::rust` / `BranchLines::keywords`, `complexity.rs:220`-`complexity.rs:228` | |
| `Disk`, `reads` | `read_inside` (`lib.rs:505`), called in each of the three runs | The reason a read fails: the steps get the whole `Disk` and can compute it. |
| `Steps.resolveImports`, `nodesOf`, `categorise`, `codeFiles`, `enrich`, `rustFiles`, `inferCalls`, `addEdges`, `sure`, `gradeFiles`, `grade`, `summarise`, `areas`, `filesOf`, `summary` | the steps of `Snapshot::assemble`, `crates/cairn-server/src/state.rs:153`-`state.rs:207`: `Graph::resolve_crate_imports`, `categorise`, `by_file`, `enrich_file`'s matching, `Index::build`/`drop_nested`/`resolve`, `Graph::add_inferred_edges`, `is_guess`, `grade_with`'s grading, `summarise_nodes`, `Areas::build` + `describe`, the `files` set (`state.rs:179`), `summarise` | Their bodies: each is an arbitrary function of what the Rust passes it, so the theorem holds whatever they compute. |
| `Input.tree` | the hierarchy closure, `state.rs:87` (`Hierarchy::build`) and `state.rs:149` (`Hierarchy::build_system`) | |
| `Input` (roots, disk, readme, tree, graph) | the arguments of `build_with` (`state.rs:75`) and `build_system_with` (`state.rs:123`) | The `is_dir` checks that may return an error before `assemble`; they read only the arguments, so they agree for build and rebuild. |
| `Snap` | `Snapshot`, `state.rs:47` | `nodes` is the enriched node list; the Rust's `HashMap` by id is built from it. |
| `assemble` | `Snapshot::assemble`, `state.rs:153` | |
| `build` | `Snapshot::build`, `state.rs:64`, and `build_system`, `state.rs:100` (empty caches) | |
| `rebuild` | `Snapshot::rebuild`, `state.rs:71`, and `rebuild_system`, `state.rs:113` (`Arc::clone(&self.parsed)`) | |
| `Reachable` | the snapshots the server holds: the first build (`crates/cairn-cli/src/commands/build.rs:67`), then each refresh (`crates/cairn-server/src/watch/mod.rs:311`, `crates/cairn-server/src/watch/system.rs:122`) | |

Assumptions:

- **A1. The key decides the value** (`KeysDetermine`). For outlines: no two languages
  in `lang::LANGUAGES` (`crates/cairn-enrich/src/lang/mod.rs:15`) share a name (they are
  `rust`, `python`, `typescript`), each `Language::outline` reads only its `source`, and
  blake3 does not collide on the files seen. For calls: `file_calls` reads only its
  source (it runs on `.rs` files only, so the key needs no language), and blake3. For
  branches: the counter is chosen by `is_rust`, which is in the key, and blake3. I read
  each closure at `ca073a8`; none reads the path, the clock or a global.
- **A2. A rebuild takes nothing else from the previous snapshot.** `rebuild` and
  `rebuild_system` pass only `parsed`. The callers build their other arguments afresh,
  with two exceptions in the system refresh. It takes the label from the old hierarchy's
  root (`watch/system.rs:120`). That is the label the first build was given, because
  `hierarchy::build::build_system` stores it verbatim as the first item
  (`crates/cairn-paths/src/hierarchy/build.rs:164`). It also takes the member names and
  directories from the old snapshot's roots (`watch/system.rs:65`), not from
  `.cairn/config.toml`, and runs them through the merge as the first build did
  (`crates/cairn-cli/src/commands/build.rs:147`), so they are the roots the first build
  was given. Neither reads the config again: a label or a member changed in the config
  while the server runs reaches the snapshot only at the next `cairn serve`.
  The single-repository root is canonical both times
  (`crates/cairn-cli/src/commands/build.rs:104`, `watch/mod.rs:129`), but only the first
  build drops the `\\?\` prefix (`without_verbatim`, `build.rs:105`). On Windows the
  refresh's root is `\\?\C:\…` where the first build's was `C:\…`, so the rebuilt
  snapshot's `roots` spells the root differently from a fresh `cairn serve`. Every other
  field should be the same, since the hierarchy's label is the root's last component and
  the files read are the same files; this was read from the code, not run on Windows.
- **A3. Parallel runs give the sequential values.** Within a run, files are processed in
  parallel, with one `OnceLock` per key. Whichever thread fills a cell, it stores
  `make()` of an input with that key, which by A1 is the same value. Runs on one
  `Enricher` that overlap are out of the model; the watch loop runs one refresh at a
  time.
- **A4. The disk does not change during one build.** The three runs read each file
  again; the model gives them one `Disk`. An edit in the middle of a build makes build
  and rebuild equally inconsistent, and the next refresh corrects both.

Left out: `files_parsed` itself (it is the one field that differs, by design), errors,
memory, and time.

## Mapping: `diff` (`CairnVerify/Diff.lean`)

| Lean | Rust | Left out |
| --- | --- | --- |
| `Node` (`id`, `community`, `content`) | `cairn_core::Node` | `content` stands for every field but `id` and `community`; `same_content` destructures `Node`, so a new field cannot be added without deciding which side it is on. |
| `sameContent` | `same_content`, `crates/cairn-server/src/watch/mod.rs:320` | |
| `Snap` (`ids`, `node`), `Coherent` | `Snapshot::graph().nodes()` and `Snapshot::node`; `nodes` is built from the graph's nodes keyed by id, `state.rs:175` | |
| `diff` | `diff`, `watch/mod.rs:352` | The `BTreeSet`: the model returns a list with the same members, unsorted and possibly with repeats. |
| `pairs`, `lost`, `cnt` | `pairs`, `lost`, `count` in `regrouped`, `watch/mod.rs:380`-`watch/mod.rs:396` | |
| `bestStep`, `best` | the closure `best`, `watch/mod.rs:397`-`watch/mod.rs:407` | |
| the list `es` with `Enumerates` | the iteration order of `count: HashMap` | Any order: every theorem holds for all of them. |
| `notBest` | `by_old[a].0 != (*a, *b)`, `watch/mod.rs:411` | The index cannot panic (the pair was counted); the model answers `true` there. |
| `regrouped` | `regrouped`, `watch/mod.rs:380` | |
| `lexLt` | `<` on `(u32, u32)` | `Nat` for `u32`. |

Assumption: the snapshots are coherent (`Coherent`), which holds for every snapshot
`assemble` builds.

## Mapping: system node ids (`CairnVerify/SystemIds.lean`)

| Lean | Rust | Left out |
| --- | --- | --- |
| `Member` | `engine::Member`, `crates/cairn-graph/src/engine/merge.rs:65` | |
| the member list | `checked_members`, `merge.rs:454` (sorted by name, checked, no repeats) | The sort and the checks; the model takes the checked list. |
| `readGraph root` | `std::fs::read(out.join(GRAPH_FILE))`, `merge.rs:279` | `out_dir(root, out_env)` and its checks (`checked_out_dirs`, `merge.rs:616`). |
| `stagedRel`, `staged` | the staged copy at `graphs/<name>/graphify-out/graph.json` (`merge.rs:295`), passed by that relative path (`run_merge`, `merge.rs:761`) | `write_if_changed`, `remove_stale`, the `.gitignore`. |
| `tagOf`, `mkId`, `mergeIds` | `graphify merge-graphs` | Assumption A5. |
| `record`, `Record` | `inputs_record`, `merge.rs:376`; the hash is `content_hash`, `merge.rs:902` | |
| `Derived`, `mergeStep` | the reuse test and the merge, `merge.rs:306`-`merge.rs:313` | The `merge-graphs` run failing (it returns an error and changes nothing the model tracks). |
| `commitSteps`, `Vouches` | `commit`, `merge.rs:818` | |
| `allowedChar` | `is_member_name`, `merge.rs:210` | Length, first and last character, reserved device names: not needed. |

Assumptions:

- **A5. What graphify does.** It tags each input with the name of the directory that
  holds its `graphify-out/` and makes every id of that input `<tag>::<id in the input>`.
  This is what the module comment of `merge.rs` states and what
  `crates/cairn-graph/src/load/system_tests.rs` shows (`core::src_validate_check_title`);
  graphify is outside this repository. The model treats `merge-graphs` as one function
  of its inputs; the graphify version is in the record, so a new graphify merges again.
- **A6. A repository's own graph is its graph.** Whether graphify writes ids into a
  repository's `graph.json` that depend on where it is checked out is graphify's
  business; the theorem says the system adds no such dependence.
- **A7. The record hash does not collide** on the graphs seen (`content_hash` is 128-bit
  FNV-1a; its comment says it is not a defence against someone who can write the
  graph).
- **A8. Ids reach the snapshot unchanged.** `load_system_graph` keeps them verbatim
  (`crates/cairn-graph/src/load/system.rs:38`, `crates/cairn-graph/src/load/graph.rs:92`);
  `resolve_crate_imports` may remove Python stub nodes but renames none.

`tagOf_unstaged` shows why the copy is staged: run on a member's own output directory,
graphify would tag its ids with the checkout's directory name.

## What I expected, written before checking

Kept as written, so the result can be compared with it.

- **Rebuild equals build.** `Snapshot::rebuild` reuses only `parsed: Arc<Enricher>`,
  and every value an `Enricher` caches (outline, call sites, branch lines) is computed
  from the file's bytes alone, keyed by a hash of those bytes (plus the language for
  outlines and "is Rust" for branches). Cross-file call inference, the hierarchy, the
  areas and the summary are recomputed over the whole graph on every build, so they are
  not reused. I expect the theorem to hold under two assumptions: the hash does not
  collide on the files seen, and the parse functions read nothing but the bytes. The
  places where it could fail: a cached value that reads the file's path (it would then
  be wrong for a file with the same bytes at another path), a key that leaves out
  something the value depends on (the language), or an input taken from the old
  snapshot other than the cache (`watch/system.rs:120` takes the system label from the
  old hierarchy; that is the label the first build was given, since
  `Hierarchy::build_system` copies it verbatim).
- **`diff` is exact.** The issue states "the ids `diff` returns are exactly those added,
  removed or changed in content". The code also lists `regrouped` nodes, on purpose (a
  node that moved to another community has the same content but its group changed), so
  the statement as written is false for the real code in general. I expect the precise
  version to hold: `diff` = added ∪ removed ∪ changed ∪ regrouped, and `regrouped` is
  empty when communities are only renumbered (an injective renaming), so in that case
  `diff` is exactly added ∪ removed ∪ changed. A possible failure: `best` folds over a
  `HashMap`, whose order is unspecified, so the result could depend on the order; the
  tie-break on the pair should prevent that.
- **System node ids.** The staged copy sits at `graphs/<name>/graphify-out/graph.json`,
  so graphify's tag (the directory holding `graphify-out/`) is the declared name. I
  expect the ids to depend only on the names and the bytes of each repository's graph.
  A possible failure: the reuse of `merged-graph.json` when `inputs.json` matches, if the
  record and the merged graph could disagree after a crash between the writes.

All three held. A1 was also checked against the real `Enricher` once, outside this
directory: in a copy of `fixtures/repos/rust-notes`, after a first run, the contents of
the ten files under `src/` were rotated (each file took the next one's bytes), so every
key was a cache hit at another path. The kept `Enricher` parsed nothing and gave the
same nodes and inferred edges as a fresh one. That probe is not committed: it found no
counterexample, and `crates/cairn-enrich/tests/reuse.rs` and
`crates/cairn-server/tests/rebuild.rs` already test the claim on an edit.
