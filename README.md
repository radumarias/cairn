# cairn

Cairn is a local-first web app that teaches a developer an unfamiliar codebase through guided paths, an explorable map and graph-checked questions.

It is built on the local [graphify](https://github.com/Graphify-Labs/graphify) CLI, which turns a repository into a knowledge graph. Cairn is not affiliated with or endorsed by Graphify Labs.

## Status

Milestone 1, the read-only explorer, is built: open a repository, start from its entry points and areas, search any symbol, read it with its code and relationships, find it on the map and trace how two symbols connect. Guided paths and questions come in later milestones.

- [docs/plan/PLAN.md](docs/plan/PLAN.md): milestones, tasks, parallel waves
- [docs/plan/ARCHITECTURE.md](docs/plan/ARCHITECTURE.md): design and hard requirements
- [docs/plan/AGENT_WORKFLOW.md](docs/plan/AGENT_WORKFLOW.md): how coding agents carry out the tasks

## Quickstart

### Prerequisites

- Rust stable, 1.88 or newer (`rustup` picks the toolchain from `rust-toolchain.toml`).
- Node.js 22, to build the web UI that is embedded in the binary.
- The local graphify CLI, version 0.9.128 or newer in the 0.9 line. It is required: Cairn refuses to start without it and never uses hosted Graphify.

  ```bash
  uv tool install 'graphifyy>=0.9.128,<0.10'
  ```

  (The package is `graphifyy`, the command is `graphify`. To use a graphify that is not on `PATH`, set `CAIRN_GRAPHIFY_BIN` to its path.)

No API key, account or agent CLI is needed for milestone 1.

### Build and install

```bash
git clone https://github.com/radumarias/cairn.git
cd cairn
(cd ui && npm ci && npm run build)    # the UI is embedded at compile time
cargo install --locked --path crates/cairn-cli # installs `cairn`
```

Build the UI before the binary. If you build it later, run `touch crates/cairn-server/build.rs` and build the binary again, otherwise it serves a page that says the UI is not built.

### Run

```bash
cairn doctor path/to/repo   # checks graphify, the graph's freshness and the agents
cairn serve path/to/repo    # builds the graph if needed and opens the browser
```

`cairn serve` runs graphify on the repository the first time (it writes `graphify-out/` inside the repository), then serves the UI on `127.0.0.1` and opens it. The printed address carries an access token; open it as printed. Options: `--port <port>`, `--no-open`. While it runs, Cairn refreshes the graph when files change. Stop it with Ctrl-C.

`cairn build path/to/repo` builds the graph without serving and prints the node, edge, enrichment and area counts.

In the browser:

- **Start here** shows the repository, its areas, entry points and hubs.
- **Ctrl+K** (Cmd+K on Mac) searches any symbol by name or path.
- A **node** page shows a symbol's code and its relationships, each with graphify's confidence.
- The **map** zooms from areas to modules, files and symbols.
- **Trace** finds how two symbols connect and marks the weakest hop.

Every command except `doctor`, `--help` and `--version` exits with code 3 and the install hint when graphify is missing or too old.

## Development

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd ui && npm run check && npm run lint && npm test
```

The end-to-end test runs the real binary in a browser; see [tests/e2e/README.md](tests/e2e/README.md).

## What a later milestone adds

- Optional, for explanations and questions in plain language: an agent CLI you are already signed in to, such as Claude Code. Cairn uses your existing login and never asks for an API key.

## Licence

Apache-2.0. See [LICENSE](LICENSE).

## Relationship to other projects

Cairn is built on graphify and is not affiliated with or endorsed by Graphify Labs. "graphify" is a mark of Graphify Labs. The idea of learning a codebase through a UI was inspired by Understand-Anything; Cairn shares no code with it.
