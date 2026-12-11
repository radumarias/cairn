# Fixtures

Three tiny source trees (and two small systems, below) written for this repository (all original), and the
graphify output for each, so crates can be tested without running graphify.

| Tree | Language | Exercises |
| --- | --- | --- |
| `repos/rust-notes` | Rust (~12 files) | traits and impls (`Store` / `MemoryStore`), generics (`NoteService<S: Store>`), a binary entry point, cross-file calls, imports, unit and integration tests |
| `repos/py-inventory` | Python | inheritance (`PerishableStock(Stock)`), cross-module imports and calls, a `__main__` entry, pytest-style tests |
| `repos/ts-shapes` | TypeScript | `implements` (`BaseShape implements Shape`), `extends` (`Circle`, `Rect`), imports across files, a graph-only test file calling `totalArea` (no TS toolchain, not runnable) |

## Rust tree: designed flow

- Entry point: `main` in `src/main.rs`.
- Flow: `main` -> `app::handle_request` -> `router::dispatch` -> `handler::create_note`
  -> `NoteService::create` -> `MemoryStore::save` (the `Store` impl)
  -> `validate::check_title`.
- Names are chosen on purpose: graphify 0.9.128's Rust extractor blocklists
  trait-method names such as `insert`, `get`, `run` and `new` and never resolves
  cross-file calls to them, so the flow functions use `save`, `load`,
  `handle_request`, `with_store`, `empty` and `build` instead.
- Second route: `show` -> `handler::show_note` -> `NoteService::fetch` ->
  `Store::load`; a non-numeric id is a `BadId` error, not id 0. `handle_request` builds a fresh
  store per call and maps every error to 400, so `show` is a graph path, not a
  working lookup through the entry point.
- Leaf: `validate::check_title` in `src/validate.rs`; it calls nothing else in the crate.
- Tests: `tests/flow.rs` (integration) and `validate::tests::rejects_empty_title`.

The Rust crate has its own `[workspace]` table and builds on its own:
`cd fixtures/repos/rust-notes && cargo build && cargo test`. No dependencies.
The repository root excludes `fixtures/`. Fixture crates are test data with no
dependencies, so they are exempt from the workspace rule to use `thiserror` for
errors (`NotesError` implements `Display` by hand).

## Graphs

`graphs/<tree>/<graphify version>/` holds real graphify output for each tree:
`graph.json`, `manifest.json` (keys sorted, so diffs are stable) and
`queries.txt`. Graphs are generated with graphify 0.9.128, `extract --code-only`
(plus `--cargo` for the Rust tree); no LLM and no key.

`queries.txt` keeps graphify's stdout for named queries (`path --undirected`,
`explain`, `affected`) as `#` comments, with unique symbol names as endpoints.
After each `path` and each `callers` query (`explain --all`, incoming `calls`
connections only) the script writes one check line that
`cairn-graph`'s `matches_recorded_graphify_queries` compares with its own answer:

```text
path <from id> <to id> <undirected hops, or ->
callers <id> <caller ids, comma-separated, or ->
```

Ids are the ones graphify's `explain` reports for the endpoint; a caller label
is resolved to the node in the reported file whose start line is the nearest
one at or before the call. The script fails if any query exits non-zero, an
incoming `calls` connection cannot be read, a label cannot be resolved, or
`path` ran between other nodes than the ones `explain` reports.

Who reads them: the `cairn-graph` loader and query tests, and the `cairn-enrich`
golden test, which starts from the Rust graph's nodes.

## Regenerate

```bash
uv tool install graphifyy==0.9.128
scripts/make-fixtures.sh
```

The script checks the version, runs with `HOME` and `GRAPHIFY_OUT` neutralised and
API-key variables unset, extracts from a temporary copy of each tree, strips
volatile fields (`mtime`, `seen`) and temp paths from the JSON, and writes into a
work dir. `fixtures/graphs/` is replaced only after every tree and query
succeeds. Output is idempotent: run it twice and `git diff` shows nothing.

Python tree: `cd fixtures/repos/py-inventory && python -m pytest` (an empty
`conftest.py` puts the root on the path) or `python -m inventory`.

## Systems: two pairs of repositories

For the multi-repository work ([design note](../docs/design/multi-repo.md)).
Each system is two members that depend on each other. Members are extracted on
their own, then merged with `graphify merge-graphs` from copies staged under the
short names `core`, `cli`, `lib` and `app`, which become the repository tags in
node ids (`core::src_store_store`).

| System | Members | Exercises |
| --- | --- | --- |
| `repos/system-notes` (Rust) | `notes-core`, `notes-cli` (path dependency) | `src/validate.rs` exists in both (same relative path, distinct ids); `notes-cli` imports `notes_core::Store` (a `pub use` re-export of `src/store.rs`), `notes_core::store::MemoryStore` (module path) and `notes_core::create_note` (defined in `lib.rs`), calls the function and `MemoryStore::empty`/`load`. graphify leaves all three as external stubs `store`, `memorystore`, `create_note`, so the merged graph has no edge between the repositories. |
| `repos/system-shapes` (TypeScript) | `shapes-lib`, `shapes-app` | `shapes-app` calls `c.area()` on a `Circle` and the free function `totalArea`. The merge adds one `calls` edge, `context: "cross_repo"`, from `app::src_main_report` to `lib::src_circle_circle_area`; `totalArea` and the import stay unlinked. |

Each Rust crate has its own `[workspace]` table and builds on its own
(`cargo test` in `notes-core` and in `notes-cli`).

`graphs/<system>/0.9.128/` holds `<short>/graph.json`, `<short>/manifest.json` and
`<short>/queries.txt` for each member (the load and query tests find these nested graphs too, so each member keeps one recorded query), and `merged-graph.json`. Members are
staged from their normalised graphs, in declared order (`core`, `cli`; `lib`,
`app`), so the merge is reproducible. `crates/cairn-graph/tests/systems.rs`
asserts the cross-repository facts above.
