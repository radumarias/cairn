# Lean proofs: incremental rebuild, `diff`, system node ids (FV4)

DRAFT: the mapping table is filled in once the model is written.

## What I expect, written before checking

From reading the code at `ca073a8`:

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
