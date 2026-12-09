# Fixtures

Three tiny source trees written for this repository (all original), and the
graphify output for each, so crates can be tested without running graphify.

| Tree | Language | Exercises |
| --- | --- | --- |
| `repos/rust-notes` | Rust (~12 files) | traits and impls (`Store` / `MemoryStore`), generics (`NoteService<S: Store>`), a binary entry point, cross-file calls, imports, unit and integration tests |
| `repos/py-inventory` | Python | inheritance (`PerishableStock(Stock)`), cross-module imports and calls, a `__main__` entry, pytest-style tests |
| `repos/ts-shapes` | TypeScript | `implements` (`BaseShape implements Shape`), `extends` (`Circle`, `Rect`), imports across files, a graph-only test file calling `totalArea` (no TS toolchain, not runnable) |

## Rust tree: designed flow

- Entry point: `main` in `src/main.rs`.
- Flow: `main` -> `app::run` -> `router::dispatch` -> `handler::create_note`
  -> `NoteService::create` -> `MemoryStore::insert` (the `Store` impl)
  -> `validate::check_title`.
- Leaf: `validate::check_title` in `src/validate.rs`; it calls nothing else in the crate.
- Tests: `tests/flow.rs` (integration) and `validate::tests::rejects_empty_title`.

The Rust crate has its own `[workspace]` table and builds on its own:
`cd fixtures/repos/rust-notes && cargo build && cargo test`. No dependencies.
The repository root excludes `fixtures/`.

## Graphs

`graphs/<tree>/<graphify version>/` holds `graph.json`, `manifest.json` (keys
sorted, so diffs are stable) and `queries.txt`, the recorded output of
`graphify path`, `explain` and `affected` for named queries, for T07 to
cross-check. Graphs are generated with graphify 0.9.128, `extract --code-only`
(plus `--cargo` for the Rust tree); no LLM and no key.

Status: graphs are not committed yet; the script has not been run because
graphify was not available when the trees were written.

## Regenerate

```bash
uv tool install graphifyy==0.9.128
scripts/make-fixtures.sh
```

The script checks the version, extracts from a temporary copy of each tree and
rewrites `graphs/`. Idempotence (identical output on a second run) is expected but unverified until the first real run; check with `git diff` after running it twice, and review `queries.txt` for error text before committing.
