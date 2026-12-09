# End-to-end tests

The milestone 1 gate: the real `cairn` binary with the embedded UI, graphify, a
browser and no agent. `global-setup.ts` copies `fixtures/repos/rust-notes` to a
temporary directory, starts `cairn serve <copy> --no-open --port 0`, and passes
the printed URL to the tests. `m1.spec.ts` walks Start here, search, the node
panel, the map and trace.

```bash
(cd ui && npm ci && npm run build)
touch crates/cairn-server/build.rs   # only if the binary was built before the UI
cargo build -p cairn-cli --bin cairn
cd tests/e2e && npm ci
npx playwright install chromium      # or set CAIRN_CHROMIUM to a Chromium binary
npx playwright test
```

With graphify installed, that runs against the real graphify. Without it, point
`CAIRN_GRAPHIFY_BIN` at the stand-in, which copies `fake-graphify/graph.json`
(real graphify 0.9.128 output for rust-notes) into `graphify-out/`:

```bash
CAIRN_GRAPHIFY_BIN=$PWD/fake-graphify/graphify npx playwright test
```

| Variable | Meaning |
| --- | --- |
| `CAIRN_BIN` | the binary to run (default `target/debug/cairn`) |
| `CAIRN_E2E_REPO` | serve this directory instead of a temporary copy (CI uses it to keep `graphify-out/`) |
| `CAIRN_GRAPHIFY_BIN` | the graphify to use (default: `graphify` on `PATH`) |
| `CAIRN_CHROMIUM` | a Chromium executable, instead of Playwright's download |

The server's output is in `test-results/server.log`.

`graph-summary.mjs <graph.json>` prints counts by relation, confidence and file
type; CI adds it, with `cairn build`'s counts, to the job summary.
