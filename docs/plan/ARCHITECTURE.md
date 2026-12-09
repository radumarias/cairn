# Architecture

Cairn is one Rust binary that reads the graph produced by the local `graphify` CLI,
enriches it, and serves a web UI on localhost. This file describes the target design.
The order of work is in [PLAN.md](PLAN.md). How agents carry out the work is in
[AGENT_WORKFLOW.md](AGENT_WORKFLOW.md).

## Hard requirements

These were decided by the project owner on 2026-12-09. Do not relax them in a task
without the owner changing this file first.

| Id | Requirement |
| --- | --- |
| R1 | The local `graphify` CLI is a mandatory runtime dependency. Cairn refuses to run without a compatible version and prints how to install it. |
| R2 | Cairn never uses hosted Graphify. No call to `api.graphify.com`, no Graphify account, no hosted MCP server. |
| R3 | LLM work goes through agent CLIs that the developer has already installed and signed in to (Claude Code first). Cairn never asks for, reads, or stores an API key. |
| R4 | Everything except prose works with no agent at all: map, paths, traces, checkpoints, progress. |
| R5 | Understand-Anything is inspiration for feature ideas only. No code, assets or data format from that project enter this repository. |

## Shape of the system

```mermaid
flowchart LR
  repo[Developer's repository] -->|parse| gfy[graphify CLI, local, required]
  gfy -->|writes| gj[graphify-out/graph.json + manifest.json]
  subgraph cairn [cairn: one Rust binary]
    graphc[cairn-graph: engine check, adapter, queries]
    enrich[cairn-enrich: tree-sitter kind, span, signature, doc]
    paths[cairn-paths: hierarchy, areas, curriculum, checkpoints]
    agent[cairn-agent: local agent providers]
    narrate[cairn-narrate: prompts, citations, cache]
    store[cairn-store: SQLite]
    server[cairn-server: axum API + embedded UI]
  end
  gj --> graphc --> enrich --> paths --> server
  repo -->|source text| enrich
  agent --> narrate --> store --> server
  server -->|HTTP on 127.0.0.1| ui[Browser UI: Svelte, Sigma.js, CodeMirror]
  agent -.->|spawns, optional| cli[claude / codex / gemini / ollama on this machine]
```

## Workspace layout

```
Cargo.toml                 workspace
crates/
  cairn-core/              shared types and errors; the contract every crate compiles against
  cairn-graph/             graphify detection and runner, graph.json adapter, graph queries
  cairn-enrich/            tree-sitter enrichment, one module per language
  cairn-paths/             hierarchy, areas, learning order, path generators, checkpoints
  cairn-agent/             Provider trait, process runner, one adapter per agent CLI
  cairn-narrate/           prompt builders, citation validator, narration cache logic, Ask
  cairn-store/             SQLite schema and migrations
  cairn-server/            axum routes, SSE, embedded UI assets
  cairn-cli/               the `cairn` binary: serve, build, doctor, bake
ui/                        Svelte + TypeScript single-page app
api/openapi.yaml           HTTP contract; the UI client is generated from it
fixtures/                  saved graphify outputs and tiny source trees used by tests
docs/plan/                 this file, PLAN.md, AGENT_WORKFLOW.md
```

One crate has one owner task at a time. `cairn-core` and `api/openapi.yaml` are the
shared contract: changing them is its own small pull request, never a side effect.

### Module tree

The scaffold task declares these modules empty, each in its parent, so tasks that
run in parallel own different files and never edit the same `lib.rs` or `mod.rs`.
A task that needs a new module adds it to this list in the same pull request.

```
cairn-graph     engine  load  query
cairn-enrich    lang::{rust, python, typescript}  concepts
cairn-paths     hierarchy  areas  order  generators::{follow_request}  entry
                checkpoints  progress  change
cairn-agent     providers::{claude_code, codex, gemini, ollama}
cairn-narrate   ask
cairn-store     bundle
cairn-server    routes::{paths, progress, narration, ask, change, agents}  watch
cairn-cli       commands::{doctor, bake}
```

Two files per crate stay shared: `Cargo.toml` and the crate root. Adding a
dependency line to `Cargo.toml` is allowed from any task in that crate; keep the
list sorted so conflicts stay trivial.

## graphify integration (R1, R2)

Facts below were checked against graphify 0.9.128 on 2026-12-09.

| Topic | Behaviour |
| --- | --- |
| Locate | `CAIRN_GRAPHIFY_BIN` if set, otherwise `graphify` on `PATH`. |
| Version | `graphify --version` prints `graphify 0.9.128` and exits 0. Supported range starts at `>=0.9.128, <0.10`. A newer minor version is a warning plus a schema check, not a silent pass. |
| Missing or too old | `cairn` exits non-zero before doing anything else and prints `uv tool install graphifyy` (the PyPI name has a double y; Python 3.11.5 to 3.14). `cairn doctor` prints the same diagnosis. |
| First build | `graphify extract <repo> --code-only`. Code is parsed by tree-sitter with no LLM. Measured: axum 0.8.4, 61 code files, 1,617 nodes, 3,144 edges, about 3 seconds. Add `--cargo` when a `Cargo.toml` is present. |
| Update | `graphify update <repo>`. Incremental, no LLM. Measured: about 1 second after a one-file change. |
| Output | `<repo>/graphify-out/graph.json` and `manifest.json`. The directory name follows graphify's `GRAPHIFY_OUT` environment variable. Cairn uses graphify's standard location so the developer's coding agent and Cairn share one graph. |
| Contract | `graph.json` is NetworkX node-link JSON. `graph.schema_version` must be `1`; `graph.graphify_version` is recorded. Unknown fields are kept, not rejected. |
| Never | `--backend`, any `*_API_KEY`, `graphify label`, `api.graphify.com`, the hosted MCP server. Cairn passes a scrubbed environment so graphify's optional LLM passes cannot start by accident. |

What `graph.json` gives per node: `id`, `label`, `file_type`, `source_file`,
`source_location` (start line such as `L609`), `community`, and for external names
`external: true`. Per edge: `source`, `target`, `relation` (`contains`, `method`,
`calls`, `imports_from`, `references`, `implements`, `inherits`, `case_of`, ...),
`confidence` (`EXTRACTED`, `INFERRED`, `AMBIGUOUS`), `confidence_score`,
`source_file`, `source_location`, optional `context`.

What it does not give, and Cairn adds: symbol kind, end line, signature, doc
comment, a readable hierarchy, named areas, learning order, explanations.

## Core model (`cairn-core`)

| Type | Fields that matter |
| --- | --- |
| `Node` | `id`, `label`, `kind` (file, module, struct, enum, trait, impl, function, method, const, type, macro, test, external, unknown), `file`, `span` (start and end line), `signature`, `doc`, `community`, `content_hash` |
| `Edge` | `source`, `target`, `relation`, `confidence`, `score`, `file`, `line`, `context` |
| `HierarchyItem` | `id`, `level` (repo, package, module, file, symbol), `parent`, `children`, `node` |
| `Area` | `id`, `name`, `members`, `cohesion`, `hubs` |
| `Path` / `Step` | path kind, ordered steps; a step has focus nodes, a source span, a narration slot and an optional checkpoint |
| `Checkpoint` | question template, expected node ids, the edges that justify the answer |
| `Narration` | text broken into sentences, each with at least one citation (`file`, `line`) |
| `Progress` | learner, step id, state, `content_hash` seen |

Ids from graphify are kept verbatim so a coding agent using graphify's own tools
and Cairn talk about the same nodes.

## Enrichment (`cairn-enrich`)

For each code node, open `source_file` at `source_location` and use tree-sitter to
record kind, full line range, signature and leading doc comment. Languages are
modules behind one trait; Rust ships first, then Python and TypeScript. Results are
cached by file content hash. A node that cannot be matched keeps `kind: unknown`
and is still shown.

## Curriculum (`cairn-paths`)

All of this is computed from the graph with no model.

1. Hierarchy from paths and `contains` edges: repo, package, module, file, symbol.
2. Areas: roll Leiden communities up along the module tree into 5 to 9 areas, named
   from the module paths they cover.
3. Learning order: condense cycles into strongly connected components, sort the
   condensation topologically, rank inside a layer by PageRank.
4. Path generators: Orientation, Core abstractions, Follow a request, Area deep
   dive, Task path.
5. Checkpoints: questions built from `EXTRACTED` edges only, graded by graph lookup.

## Local agents (`cairn-agent`, R3)

A provider is an agent CLI on the developer's machine. Cairn detects which ones
exist, asks each whether it is signed in, and spawns it as a child process for one
request at a time. Whatever account, subscription, model or local model the
developer configured for that CLI is what gets used. Cairn has no key setting.

```rust
trait Provider {
    fn id(&self) -> &'static str;                 // "claude-code", "codex", "gemini", "ollama"
    async fn detect(&self) -> Detection;          // installed? version? signed in?
    async fn complete(&self, req: Request) -> Result<Response, AgentError>;
}
```

### Claude Code adapter

Checked against the Claude Code documentation on 2026-12-09
([headless](https://code.claude.com/docs/en/headless),
[CLI reference](https://code.claude.com/docs/en/cli-reference)).

| Step | Command or rule |
| --- | --- |
| Installed | `claude` on `PATH`, or `CAIRN_CLAUDE_BIN`. |
| Signed in | `claude auth status` prints JSON and exits 0 when logged in, 1 when not. `authMethod` is one of `none`, `claude.ai`, `oauth_token`, `api_key`, `api_key_helper`, `third_party`. Cairn accepts whatever the developer set up and reports it in `cairn doctor`. |
| Call | `claude -p --output-format json --json-schema <schema> --tools "" --disallowedTools "mcp__*" --strict-mcp-config --disable-slash-commands --no-session-persistence --permission-mode dontAsk --system-prompt-file <file>` with the prompt on stdin. |
| Model and effort | Not passed by default, so the developer's own Claude Code configuration applies. `.cairn/config.toml` may set `--model` and `--effort` per kind of request. |
| Result | The JSON envelope carries `result`, `structured_output`, `session_id` and `total_cost_usd`. A missing `structured_output` is a failed call. Exit code is non-zero on failure; an authentication failure arrives as the result text. |
| Never `--bare` | Bare mode does not read the subscription login or the keychain and needs `ANTHROPIC_API_KEY`. Using it would break R3. |
| Working directory | Without `--bare`, `claude -p` loads hooks and MCP servers from the directory it runs in, even an untrusted one. Cairn therefore runs it in an empty directory it owns, never inside the analysed repository, and sends code as text on stdin (limit 10 MB). |
| Concurrency | One call at a time per provider by default. |
| Limits | Calls count against the developer's plan limits. Cairn shows the provider's own error text when a limit is hit and keeps working without prose. |

The implementer of the adapter must confirm each flag against the installed CLI
with a recorded fixture before relying on it, and must confirm the smallest
`--max-turns` value that still returns `structured_output`.

### Other adapters

Codex CLI ([non-interactive mode](https://developers.openai.com/codex/noninteractive)),
Gemini CLI ([headless mode](https://geminicli.com/docs/cli/headless/)) and Ollama
(local HTTP on `127.0.0.1:11434`) follow the same trait. Their flags are not yet
verified; each adapter task starts by reading the linked page.

Tests use a `fake-agent` binary that replays recorded envelopes, so CI needs no
agent and no account.

## Narration and Ask (`cairn-narrate`)

- A prompt is built from graph facts (kind, signature, callers, callees, area) plus
  the node's source span. The model is asked for sentences with citations, through
  a JSON schema.
- The citation validator drops any sentence whose citation does not point at an
  existing file and line. A narration with no surviving sentence is discarded.
- Cache key: content hash of the source span, prompt version, provider id, model,
  reader level, language. A changed hash marks the lesson stale.
- With no provider, the slot shows the doc comment and signature instead.
- Ask retrieves a subgraph (seed match, bounded breadth-first walk, source slices
  within a token budget) and answers with citations that the UI can click.

## Server and UI

- `cairn-server` binds `127.0.0.1` only, on a free port, with a random token in the
  URL. It is read-only on the repository. Source slices are served only for files
  named in the graph or manifest, after path normalisation.
- `api/openapi.yaml` is the contract. The UI client is generated from it, and the
  UI is developed against mock responses built from `fixtures/`.
- Live updates use server-sent events: file change, `graphify update`, reload, push.
- The UI is Svelte and TypeScript (decided by the owner on 2026-12-09) with
  Sigma.js for the map and CodeMirror 6 for code. It is built to static assets and
  embedded in the binary with `rust-embed`.

## Storage and sharing (`cairn-store`)

SQLite in `<repo>/.cairn/cairn.db` holds the narration cache, progress, notes and
settings. `cairn bake` exports narrations to `<repo>/.cairn/bundle/` as JSON so a
team can commit them; teammates then read lessons with no agent installed.

## Testing

| Layer | How |
| --- | --- |
| Adapter | Contract tests against saved `graph.json` files in `fixtures/`, one per supported graphify version. |
| Enrichment | Golden files per language: source in, enriched nodes out. |
| Curriculum | Property tests: order respects dependencies, every step cites existing nodes, checkpoints have exactly one graph-true answer set. |
| Agents | `fake-agent` replay; one opt-in manual test per real CLI. |
| End to end | Playwright against `cairn serve fixtures/<repo>`; runs with graphify installed and no agent. |

## Naming and licence notes

"graphify" and its logo are marks of Graphify Labs. Cairn's README says it is built
on graphify and is not affiliated with or endorsed by Graphify Labs. graphify is
Apache-2.0 and is used as an external program, not vendored.

Cairn is licensed under Apache-2.0, decided by the owner on 2026-12-09; the text is
in `LICENSE` at the repository root. A new dependency must carry a licence
compatible with Apache-2.0 (for example MIT, BSD, ISC, Zlib or Apache-2.0 itself).
Copyleft licences such as GPL, AGPL and LGPL need the owner's agreement first.
