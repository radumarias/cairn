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
cairn-graph     engine::{merge}  load::{system}  query
cairn-enrich    lang::{rust, python, typescript}  concepts  calls
cairn-paths     hierarchy  areas  order  generators::{follow_request}  entry
                checkpoints  progress  change  plans
cairn-agent     providers::{claude_code, codex, gemini, ollama}
cairn-narrate   ask
cairn-store     bundle
cairn-server    routes::{paths, progress, narration, ask, change, agents, team}  watch
cairn-cli       commands::{doctor, bake, plan}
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
| Missing or too old | `cairn` exits non-zero before doing anything else. A missing graphify prints `uv tool install "graphifyy>=0.9.128,<0.10"` (the PyPI name has a double y; the range is the supported one; Python 3.11.5 to 3.14); a graphify older than the supported range prints `uv tool install --force "graphifyy>=0.9.128,<0.10"`, because `uv tool upgrade` keeps the constraint given at install and could never pass a new minimum (`GRAPHIFY_INSTALL_COMMAND` and `GRAPHIFY_UPGRADE_COMMAND` in `cairn-core`). `cairn doctor` prints the same diagnosis. |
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

Measured in the M1 gate run on the Rust fixture (`fixtures/repos/rust-notes`,
graphify 0.9.128, 53 nodes, 107 edges). Later tasks must plan for these:

- Labels: a function is `check_title()`, a method `.save()`, an enum variant the
  bare name, a file node the bare file name.
- Every `calls` edge is `INFERRED`; the other relations are `EXTRACTED`. A rule
  that takes `EXTRACTED` edges only sees no call, so checkpoints accept
  `INFERRED` calls above a score threshold (see "Curriculum", item 5;
  [#71](https://github.com/radumarias/cairn/issues/71)).
- A method called on a value (`svc.create(..)`) gets no `calls` edge, and an
  import through the crate's own name becomes an `external`, file-less node named
  like the real symbol ([#69](https://github.com/radumarias/cairn/issues/69)).

## Core model (`cairn-core`)

`cairn-core` holds the types every crate compiles against, and `api/openapi.yaml`
holds the same shapes as the HTTP contract. A test in `cairn-core` keeps the two
equal. The table below is a summary; the field-by-field reference is the
documentation of the Rust types and of the schemas.

| Type | Fields |
| --- | --- |
| `Node` | `id`, `label`, `kind` (file, module, struct, enum, variant, trait, impl, function, method, const, type, macro, test, external, unknown), `file`, `span` (start and end line), `signature`, `doc`, `community`, `content_hash`, `category` (code, config, docs, infra, data, test), `complexity` (simple, moderate, complex, or none), `summary` (a `Summary`, or none) |
| `Summary` | `text` (one line), `source` (doc_comment, graph, agent) |
| `Edge` | `source`, `target`, `relation`, `confidence` (`EXTRACTED`, `INFERRED`, `AMBIGUOUS`), `score`, `file`, `line`, `context` |
| `HierarchyItem` | `id`, `level` (system, repo, package, module, file, symbol), `label`, `parent`, `children`, `node`, `counts` (a `CategoryCount` for each category in the subtree: `category`, `files`, `symbols`) |
| `Area` | `id`, `name`, `members`, `size`, `cohesion`, `hubs`, `summary`, `complexity` |
| `Link` | `source`, `target`, `relation`, `count`, `confidence`: the edges between two areas, or between two hierarchy items, rolled up for the map |
| `Path` | `id`, `kind` (orientation, core_abstractions, follow_request, area_deep_dive, task, plan), `title`, `steps`, `problems` (a list of `PlanProblem`, empty unless the path is a plan with something wrong) |
| `Step` | `id`, `title`, `focus` (nodes), `source` (file and span), `slot` (narration slot), `checkpoint`, `minutes`, `note` (the lead's words in a plan, or none) |
| `PlanProblem` | `kind` (unreadable, target_missing, note_outdated), `step` (none when the problem is the plan's), `message` |
| `Checkpoint` | `template` (who_calls, implements, defined_in, affected_by_change), `subject`, `choices`, `expected`, `edges` (the edges that justify the answer) |
| `Narration` | `sentences`; a `Sentence` has `text` and at least one `Citation` (`file`, `line`) |
| `NarrationSlot` | `kind` (node, step, area, path_intro), `id` |
| `Progress` | `learner`, `step`, `state` (read, passed, failed, stale), `content_hash` seen |
| `ProgressExport` | `schema_version`, `learner` (a name the person typed), `exported_on` (a day, in UTC), `progress` (a list of `Progress`) |
| `Domain` | `id`, `name`, `summary` (a `Summary` whose source is agent), `entities` (the nodes that model it, never empty) |
| `DomainFlow` | `id`, `name`, `steps`; a `FlowStep` has `text`, `within` (its domain) and `cites` (nodes, never empty) |
| `Error` | one enum: engine missing, engine too old, graph schema unsupported, invalid graph, not found, invalid request, unauthorized, internal |

Ids from graphify are kept verbatim so a coding agent using graphify's own tools
and Cairn talk about the same nodes.

Each type has one path: the model is at the crate root (`cairn_core::Node`) and
the bodies of the M1 and workspace operations are in `cairn_core::api`, those of
the Learn view in `cairn_core::atlas` and `cairn_core::trail`. The crate depends
on `serde`, `serde_json` and `thiserror` and on nothing else, and it holds data
and the rules for what its fields mean: no I/O, no graph algorithms, no petgraph.
The indexed graph that queries run on belongs to `cairn-graph`.

### Decisions

Taken in T03 on 2026-12-09. Each one is a rule for the tasks that follow.

| Decision | Reason |
| --- | --- |
| Ids are opaque strings behind a type each: `NodeId`, `HierarchyId`, `AreaId`, `PathId`, `StepId`. Nothing parses an id. | graphify's ids stay verbatim, and a node id cannot be passed where a step id is wanted. |
| `Relation` is an open string with constants for the relations known today. | graphify's list of relations is open-ended; an unknown one is passed through, not rejected. |
| `Confidence` keeps graphify's spelling and orders `AMBIGUOUS` < `INFERRED` < `EXTRACTED`. | The weakest of a set is its minimum, which is what a `Link` and a trace report. |
| `Span` is two line numbers, from 1, both included. The adapter sets `end = start`; enrichment widens it. | graphify gives only the start line. |
| `content_hash` is opaque: compare it for equality only. | The enrichment task picks the algorithm; progress and the narration cache only ask whether the text changed. |
| `Area.members` are the topmost hierarchy items wholly inside the area, not node ids, and `Area.size` counts the nodes beneath them. | The summary stays small on a large graph, and an area leads straight into the hierarchy for semantic zoom. |
| `Link` carries one row for each source, target and relation, with a count and the weakest confidence. | The map draws rolled-up edges at every level without loading the whole graph. |
| A `Step` names a `NarrationSlot` instead of holding prose. | Two steps about the same node share one narration, and a path is complete with no agent (R4). |
| A `Checkpoint` carries its `expected` answer and justifying `edges`. Grading still goes through the server's grader only. | One model serves the generator, the grader and the player. The contract pull request of T24 confirms whether the answer is sent before it is graded. |
| `Progress.learner` is `local` (`LOCAL_LEARNER`) in a single-user build. | The store and the progress logic write the same value until team features exist. |
| A crate may keep a richer error of its own. What crosses a crate boundary towards the HTTP API is `cairn_core::Error`, which maps to one `ErrorCode` and one HTTP status. | One error enum, and one table of codes in the spec. |
| The too-old error names `uv tool install --force "graphifyy>=0.9.128,<0.10"` (`GRAPHIFY_UPGRADE_COMMAND`); the missing error names `uv tool install "graphifyy>=0.9.128,<0.10"` (`GRAPHIFY_INSTALL_COMMAND`). | `uv tool upgrade` keeps the constraint given at install, so it cannot reach a new minimum; re-installing with `--force` and the current range replaces it (checked with uv 0.11.32). This refines the "Missing or too old" row of the graphify table above. |
| No type has a field for a credential or for the address of a service. A test fails on such a field name. | R2 and R3. (Extended in MR0: nor for a directory of the machine; see "Decisions for several repositories".) |

### Decisions for the workspace

Taken in UX0 ([#75](https://github.com/radumarias/cairn/issues/75)) on
2026-12-09, for the tasks UX1 to UX10. The shapes were designed here, from the
issue and this repository, without reading Understand-Anything's code or files
(R5). The category and grade words are the ones the issue lists.

| Decision | Reason |
| --- | --- |
| A field added to a type is required in the spec and has an empty value that a document without it reads as (`#[serde(default)]`): `code` for `category`, none for `complexity` and `summary`, an empty list for `counts`. | The server always writes the field, so "every property is always present" stays the one rule, and JSON written by an earlier build (a bundle, a cache row) still loads. |
| `category` is never empty. A symbol has the category of its file, and a node that was never classified, or has no file, is `code`. | One rule hides a whole file with its symbols, and a client needs no third state. Until UX3 classifies files, a manifest and a test read `code` too, which is wrong for them; the category chips and the counts arrive with UX3, and nothing filters by category before it. |
| `Complexity` is a grade of three steps, ordered `simple` < `moderate` < `complex`. The measures behind it stay out of the contract. | A file or an area takes its grade from its members by comparing; UX4 can tune thresholds without a contract change. |
| One `Summary` type serves nodes, areas and domains and always says where its line came from: `doc_comment`, `graph` or `agent`. | The reader can tell the author's words from a derived line and from a model's, and one card component shows all three. The first two sources need no agent (R4). |
| Category counts sit on `HierarchyItem`, as a list with one entry for each category present in the item's subtree, the item itself included. | The chips of the current scope read the opened item and each card reads its own item, in the one `getHierarchy` call. A list keeps a new category from changing the shape. |
| The domain view is `Domain`, `DomainFlow` and `FlowStep`. Flows are not nested in a domain: each step says which domain it is `within`, so a flow can cross domains. A domain's `entities` and a step's `cites` are node ids and are never empty. | A claim with no existing node behind it is dropped, as in narration, so every card leads to code. |
| A step names its domain as `within`, not `domain`. The guard for R2 and R3 now refuses the plurals as well (`domains`, `hosts`, `endpoints`, `uris`), with one allowance: `DomainView.domains`, for as long as it is the list of `Domain` objects. | A field called `domain` reads as a host name. The list of domains has no other honest name, so the test names it as the exception and checks its type. |
| `getDomains` only reads the view that is kept. It never starts an agent. `status` is `agent_required` when none is kept, whether or not an agent is installed; telling those apart waits for `listAgents`, an M3 sketch. | A `GET` that spends the developer's plan limits would be a surprise. What starts the build (`cairn bake`, or an operation added later) is UX8's to settle. |
| A kept domain view outlives a change of the graph: what cited a node that is gone is dropped, a step is dropped with its domain, and `status` is `stale` until an agent builds the view again. | With live refresh the graph changes on every save; a view that vanished each time would be useless, and one shown as current would mislead. |
| `getDiff` compares the files on disk with a commit, and answers `git_required` outside a git work tree instead of failing. It lists hierarchy items as well as nodes (`changed_items`, `affected_items`). | The graph describes the files on disk. A directory or an area stands for no node, so its card can only be marked through the items; an area is marked when one of its `members` is listed. |
| `base` of `getDiff` goes to git as a revision, never as an option. A value that starts with `-`, or that git cannot resolve to a commit, gets `400`, not `404`. | A request must not be able to add an option to a git command. `404` is what a build that does not serve the operation answers, so a client can tell the two apart. |
| Cairn starts git in one place, `cairn_graph::git`. It switches off every filter, hook and other program that the settings of a repository can name, and fetches nothing. graphify gets the same settings for the git it starts. A diff compares the files as they are on the disk, so a file that Git LFS or another filter manages can count as changed when git had to read it again. | A folder that somebody hands over brings its `.git` along. Opening it in Cairn is reading, and must not run anything. |
| `affected` in `getDiff` follows every edge backwards except containment (`Relation::is_containment`). | Callers, importers, implementers and tests depend on a node; the file or type that merely holds it does not. (Narrowed in MR0: an edge with no direction, `Relation::is_undirected`, is not followed either. graphify writes one only when it merges a system.) |
| `exportGraph` is a `POST` whose body is a `GraphFilter`, and the export records that filter and a `schema_version`. | The filter holds area ids, which can contain any character, so it travels in a JSON body like every other id. A file that says what was left out cannot be mistaken for the whole graph. |
| `GraphFilter` is read strictly: every list must be written and an unknown field is refused. It is the one type that does not default what is missing. | It is a request, not stored data. A misspelt list read as "no filter" would answer with the whole graph where a `400` is due. |
| A graph export is for other tools. Cairn has no code path that loads one. | R1: the graph Cairn serves always comes from the local graphify CLI. (Narrowed in TM0 from "an export": a progress export is read back, by Import and by the team view. No graph is loaded from either.) |
| The workspace operations and fields are settled, not `x-unstable`, although the code that fills them comes later. Until then the server answers a workspace operation with `404` and writes the empty values. | UX1 to UX10 build against the Rust types and the mocks in `fixtures/api/`, and a client has to show a missing grade or summary anyway. |

### Decisions for teams

Decided by the owner on 2026-12-11 for the team features of M4
([#45](https://github.com/radumarias/cairn/issues/45)): files in the
repository, no server. The design is in
[docs/design/teams.md](../design/teams.md); the rows below are its decisions,
recorded here in TM0 ([#162](https://github.com/radumarias/cairn/issues/162))
for the tasks TM1 to TM9. The file formats and names were designed from the
issue and this repository, without reading Understand-Anything's code or files
(R5).

| Decision | Reason |
| --- | --- |
| Team features are files in the repository. There is no Cairn server for a team, no account and no sync. Decided by the owner on 2026-12-11. | Local-first is the product; R1 to R5 hold with nothing added to trust. |
| An onboarding plan is `.cairn/plans/<name>.toml`, written by hand, committed, and never rewritten by Cairn except for `content_hash` by `cairn plan pin`. | A plan is a source, reviewed in a pull request like code. |
| A plan names code by file path and symbol name, never by a graph id, and is resolved against the graph on each load. | Graph ids change when code moves; a plan must outlive that and must be writable by hand. |
| A plan is a `Path` of kind `plan`, `plan:<name>`. An own step is `plan:<name>/<id>` with `id` given in the file; an included step keeps its generated id. | The player, checkpoints, narration and progress work unchanged, and a step read once is read everywhere. |
| A plan's file step has the file node alone as focus; a symbol step has the nodes the name resolves to. | `step_hash` digests the ids and hashes of the focus. A focus picked by rank would change, and with it the hash, when code elsewhere changed. |
| What a plan cannot resolve is a `PlanProblem` on the path. The lead's note is always shown; only the code beside it degrades. | A plan that silently lost a step would mislead a newcomer more than one that says what is missing. |
| A plan file is untrusted: strict and bounded parsing, files only from the graph's own list, text rendered as text. | It arrives with a cloned repository. |
| The store holds the progress of `local` only. Another person's progress is read from an exported file each time and never stored. | No identity to manage, nothing to leak, and removing a person is deleting a file. |
| A progress export holds step ids, states and content hashes, a typed name and a date. Wrong answers are left out unless asked for. It is written only on request and never into the repository. | The person can read all of it before handing it over. |
| `.cairn/team/` is ignored by git through a `.gitignore` inside it, which `cairn serve` writes at start when there is none. Cairn changes no other `.gitignore`. | Other people's progress does not reach a remote by accident, also when the files are saved before the team view is first opened, and a `.cairn/.gitignore` a team committed is never rewritten. |
| Plans are not part of the bundle, and `bake` never touches progress. | The bundle is replaceable output; a plan is a source; progress is personal. |

Four product choices in the design note are still open with the owner. The
contract is built on the note's defaults: wrong answers are left out of an
export unless asked for, `.cairn/team/` is ignored by git, a note is plain
text, and a plan is written by hand. The first is the one the contract shows,
as `wrong_answers` in the request of `exportProgress`.

Taken in TM0 on 2026-12-11, where the design note left the shape to the
contract:

| Decision | Reason |
| --- | --- |
| A step id names one step, and the same step can stand in a generated path and in a plan. Within one path an id appears once. This replaces "unique across all paths" on `Step.id`, on `StepId` and in the spec. | An included step keeps its generated id so that progress, which is kept by step alone, counts in both paths. Nobody may key every step of every path by id and expect no repeat. |
| `Step.note` and `Path.problems` are required in the spec and read as none and as an empty list from a document without them. Only a path of kind `plan` has either. | The rule of the workspace fields: the server always writes a field, and JSON from an earlier build still loads. |
| `PlanProblem.kind` has three values, `unreadable`, `target_missing` and `note_outdated`, in a type of its own, `PlanProblemKind`. The reason in detail is the `message`. | The three are what a client acts on: a plan it cannot show, a step shown without its code, a note to read with care. A new reason then needs no contract change. |
| A step has no code only when its `source` is none and its `focus` is empty. | A generated step can have focus nodes and no span of its own, and still shows their code; a note-only step of a plan has neither. |
| `listPaths` puts the plans first, in the order of their file names. | The lead's plan is the first suggestion, and Continue and Start here follow the order of the list. |
| `ProgressExport` is a `cairn-core` type at the crate root, with `PROGRESS_EXPORT_SCHEMA_VERSION`. The other bodies of the team operations (`ProgressExportOptions`, `ProgressImportResult`, `TeamView`, `TeamMember`, `UnreadableFile`) are schemas in the spec and types in the server, like `ProgressReport`. | The server writes an export and reads it back, in two routes. The split of the M2 progress bodies is kept until those are promoted. |
| Reading a `ProgressExport` refuses a `schema_version` other than the one this build writes, in the type itself. | Import and the team view both read exports; neither can forget the check, and the error names the version before any other complaint about the file. |
| An export that lacks a property is refused, also when a record in it lacks one: `Progress.content_hash` must be written, as `null` when there is none. A property this build does not know is passed over, and the spec says so beside the schema, which describes what is written. | A file cut short is not an export, and a record read without its hash would count as one that never goes stale. A team runs builds of different ages, and a field added later must not lock an older build out of the rest. |
| `exported_on` is text of the form `YYYY-MM-DD` and no type checks it. A reader shows it as text. | `cairn-core` has no dependency that knows dates, and the value is shown, not computed with. A file from someone else can hold anything there. |
| `Progress.learner` is `local` in the store and in the records of an export. In a `TeamMember`'s report it is the name typed into that file. | One record type serves the store, the file and the team view, and a report says whose it is. |
| `getTeam` lists members and unreadable files in the order of their file names, and reads the first 200 by name. The four counts of `importProgress` add up to the number of records in the file. | A view read on each request must not reorder its rows, and a count a client can check against the file shows that nothing was dropped unseen. |
| The team operations, the kind `plan`, `Step.note`, `Path.problems` and every schema added for them carry `x-unstable: true`. The M2 path and progress operations were not promoted here. | They extend `Path`, `Step`, `Progress` and `ProgressReport`, which still carry the marker although T24 is closed, and the contract test refuses a settled operation that uses a sketched schema. Promoting the M2 operations, and deciding whether their bodies move into `cairn-core`, is one step with promoting these; it waits for the owner to say who takes it. |
| No error code is added and `cairn-store` does not change. A team operation that is not served yet answers `404`. | A body that is not an export is an `invalid_request`; the store already keeps `(learner, step, state, content_hash)`. |
| Plans have mock variants, not a changed main mock: `listPaths.plan.json`, `getPath.plan.json` and `getTeam.plan.json`. The main mocks of the team operations name only steps of `listPaths.json`. `getTeam` also has `getTeam.empty.json` and `getTeam.unusable.json`; a learner with a wrong answer is `getProgress.failed.json`, exported without it (`exportProgress.failed.json`) and with it (`exportProgress.wrong-answers.json`). | The UI tests of M2 read `listPaths.json`, `getPath.json` and `getProgress.json` as they are; TM5, TM6 and TM9 need each state of a plan, of an export and of the team view to build against, and mocks that are served together must agree. |

### Decisions for several repositories

For the multi-repository work of M4
([#43](https://github.com/radumarias/cairn/issues/43)). The design is in
[docs/design/multi-repo.md](../design/multi-repo.md); the rows below are its
decisions, recorded here in MR0
([#140](https://github.com/radumarias/cairn/issues/140)) for the tasks MR1 to
MR14. The owner answered the six open questions of the note on 2026-12-12 and
took each default; the rows that rested on a question carry the answer. The
design was made from the issue, graphify's CLI and this repository, without
reading Understand-Anything's code or files (R5).

| Decision | Reason |
| --- | --- |
| A set of repositories served together is a system, declared in `[system]` of `.cairn/config.toml` of a directory that is not itself a member. One repository is not a system of one. The word is "system" in the config, the contract and the UI; decided by the owner on 2026-12-12. | Every repository's own ids, database and bundle stay valid and it can still be served alone; "workspace" keeps its one meaning. |
| The merged graph is always written by `graphify merge-graphs`. Cairn has no merge of its own and does not read or write graphify's global graph. | R1; ids stay graphify's; Cairn writes only inside `.cairn/`. |
| Cairn stages each member's graph under a directory named after its declared name before merging. | graphify takes the repository tag from the directory name and widens colliding tags, which would change ids when a repository joins. |
| In a system a file is `<name>/<path>`, and no type has a field for the repository. | One string names a file everywhere; the contract grows by a level and a list. |
| Functions that open source files take `SourceRoots`, and check the canonical path against the root of that file's repository. | One rule for one repository and for several; no path can leave its repository. |
| Areas are computed for each repository. An area never spans repositories. | The repository boundary is the first thing to learn. |
| No edge between repositories is `EXTRACTED`. Cairn's own carry 0.8 with a declared dependency and a unique path match, 0.5 without the declaration. | The checkout on disk may not be the version the code is built against. |
| In a system no walk passes through an external node. | graphify shares one stub among all members, so it would join unrelated repositories with `EXTRACTED` hops. |
| An import is resolved across repositories per edge, on the path recorded on that edge. | graphify shares one external stub among all repositories that use the same last name. |
| `same_type_as` is shown and is never followed as a dependency. | It has no direction. |
| A checkpoint may rest on an edge between repositories when the edge's score is 0.8 or more, and it shows the edge's confidence with its answer. Decided by the owner on 2026-12-12. | The rule of [#71](https://github.com/radumarias/cairn/issues/71) was decided for one repository; the owner extended it. Such an edge is `INFERRED` at most, so the score is what separates one resolved on a declared dependency (0.8, and graphify's own 0.85) from a match on the path alone (0.5). |
| A member's directory path is never in a response, a bundle or a prompt. | Nothing machine-specific leaves the server. |

The other answers of 2026-12-12, each the default of the note:

| Question | Answer |
| --- | --- |
| Which systems come first | Repositories that depend on each other in code: a library and the programs that use it. Links between services over HTTP, a queue or a database are not inferred. |
| How a system is declared | `[system]` in `.cairn/config.toml` is the only way. No `cairn serve a b c`, no declaration inside a member, nothing read from `graphify global list`. |
| What size the gate proves (MR12) | Five repositories and 50,000 nodes in all, on a developer laptop. |
| Whether work done in one repository follows it into a system | No. Progress and notes start fresh in a system; only bundled lessons are reused (MR14). |

Taken in MR0 on 2026-12-12, where the design note left the shape to the
contract:

| Decision | Reason |
| --- | --- |
| `HierarchyLevel::System` is the first level. With one repository no item has it and the `repo` item is the root, as before. In a system the root is the system item and its children are the repository items. A client finds the root in `RepoSummary.root` and never infers it from a level. | One tree and one `getHierarchy` serve both, and a tree of one repository is byte for byte what it was. |
| `RepoSummary.repos` is required in the spec and reads as an empty list from a document without it. Empty means one repository; it is the one way a client tells the two apart. | The rule of the workspace fields. A second signal, such as the level of the root, could disagree with the first. |
| `RepoEntry` is a body type in `cairn_core::api` with `name`, `item`, `readme`, `areas` (area ids) and `entry_points` (node ids). It has no size and no directory. | The size of a repository is the `counts` of its hierarchy item, which `getHierarchy` of the root already returns; an entry holds only what no other response says. |
| `repos` follows the order of the children of `root`. Every area and every entry point of the summary is in exactly one entry, and an entry names no other. `RepoSummary.nodes` resolves the entries' ids because they are among the summary's own. | A client can lay out the top of the map from `getRepo` alone and index areas by repository without a leftover. A test holds the mocks to it. |
| A `RepoEntry.name` is the label of its hierarchy item and the first segment of every file path of that repository. The spec gives it the design note's rule for a name (one plain path segment, lower case, at most 64 characters, no Windows device name) as a `pattern` with a `not` for the device names, and in words. A client finds the repository of a file from that segment and of an area from `repos`, and never reads one out of an id. | Ids stay opaque. The name is declared, so it does not move with a checkout. A name with `/`, or one that is `..`, would make the first segment name no repository. |
| Area names are unique inside one repository, not across a system. | Areas are named per repository; the UI shows an area under its repository. The system mock has two areas called `validate`. |
| The predicate is `Relation::is_undirected`, true for `same_type_as` alone. A relation Cairn has not seen is directed. It is separate from `is_containment`; the blast radius leaves out both. An `Edge` and a `Link` of such a relation keep a `source` and a `target`, and which is which says nothing. | It names what the relation is, so each caller says what it skips and why. No shape changes for one relation, and the UI draws it without an arrow from the relation alone. |
| The rollup into links does not treat an undirected relation apart: `same_type_as` edges between two items can come as two links, one in each order, and a client that shows them adds the two up. | The design note keeps the existing rollup for the links between repositories. "One link for each source, target and relation" stays true without an exception, and the sum is one line in the client. |
| `Relation::CRATE_DEPENDS_ON` is graphify's word and is directed: the edge leaves the package that depends. | It is a dependency like any other for whoever orders repositories (MR9). |
| `getDiff` takes an optional `repo`, the `name` of one of `repos`. A system needs it. A value that names no repository of `repos` is `400`, which with one repository is every value. `DiffOverlay` keeps its shape: `changed` lies in the named repository and `affected` can reach into the others. The server reads it since MR8. | One git history per repository. One rule covers the missing name, the unknown name and the name sent to a single repository. |
| `exportGraph` keeps its shape and `EXPORT_SCHEMA_VERSION`. An export of a system carries the merged ids and the files named `<name>/<path>`, and does not list the repositories. | The design note leaves the export unchanged. A reader of the file reads it as one graph, which it is; the file field already says what a file is in a system. A task that needs the repositories in an export adds them in a contract change of its own. |
| The spec states that no edge between repositories is `EXTRACTED`, on `Edge.confidence`. | A client shows confidence; the rule is a promise of the server, not only of the tasks that write the edges. |
| The test that guards field names for R2 and R3 also refuses the words `dir`, `directory`, `folder` and `cwd`, with their plurals. | "No directory in a response" starts with no field to put one in. |
| The system level, `repos`, `RepoEntry` and the `repo` parameter are settled, not `x-unstable`, although nothing serves a system before MR7. Until then the server serves one repository and writes `repos` as `[]`. | They extend settled M1 and workspace shapes, and MR10 and MR11 build against the Rust types and the mocks. |
| A system has mock variants, not a changed main mock: `getRepo.system.json` and `getHierarchy.system.json` describe `fixtures/repos/system-notes` staged as `cli` and `core`, linked as MR6 will link them (three imports, two calls and one package dependency, all `INFERRED`). Ids, files, spans, signatures and doc comments are those of the fixture; the areas, the summaries, the hashes and the README of `core` are written for the mock (the fixture crates have no README). The main `getRepo.json` gains only `"repos": []`. The system mocks show no `same_type_as` link. | The UI tests of M1 to M3 read the main mocks as they are. A mock shows each state a client must draw, here a repository with a README and one without; it is not the expected output of a server test. graphify writes no `same_type_as` for these two crates, and a mock that invented one would misstate what graphify does for Rust; a UI test that needs one adds it. |

### Decisions for the Learn view

Taken in LN0 on 2026-12-24 ([#275](https://github.com/radumarias/cairn/issues/275))
for the tasks LN1 to LN10. The design is in
[docs/design/learn.md](../design/learn.md).

| Decision | Reason |
| --- | --- |
| `Atlas` names files, layers, groups and symbols by their position in its lists, and `AtlasLinks` is columns of numbers. Everywhere else ids stay ids. | It is the whole graph in one answer. As objects with ids Cairn's own links are about ten times larger. |
| An end of a link in the atlas is a symbol's position, or `-1 - n` for file `n`. | One column of numbers holds both, and the sign tells them apart. |
| `Atlas.files` lists the text files git tracks beside those of the graph, when they have a category, marked with `in_graph`; `getSource` serves them. Only regular files, never a symbolic link, and none whose name says that it holds a secret (`.env`, private keys). | Documents and settings are part of a codebase and graphify leaves many of them out. A tracked link could lead to a file that git does not track. |
| Trail files are untrusted input, like plans: real files only, no links followed, limits on their size and number, and a file that cannot be read is a problem in the list and never an error of the request. | They arrive with a cloned repository. |
| A `Stop.id` is given by the trail file, or made from the stop's symbol or file. It never holds a position. | Progress, routes and links to a stop hold on to it. With a position in it, a stop added in the middle would hand every later mark to another stop. |
| An `Anchor` is the only way a lesson points at code, and the server checks each one: the file is served, the lines exist, the node is in the graph. | A trail file is written by hand or by an agent and goes stale. A place that is gone is left out and listed in `Trail.problems`, so a wrong line is never shown. |
| `StopQuestion` carries its answer. A `Checkpoint` is still graded by the server. | Nothing is recorded for a team from the Learn view, and a page that grades at once can explain at once. |
| `Drawing.kind` is an open string and `Drawing.data` is any JSON (`serde_json::Value`), the one open value in the contract. A place inside it is a whole `Anchor` and never a bare line, file or id; one that is gone is `null`. | A drawing is between the trail file and the page. A new kind needs no contract change, and a page that does not know one shows the code. The server can still find and check every place in it. |
| What a trail file means is said once, in `cairn_core::trail`: what the `{1}` to `{9}` in a text become when a place is gone (`Pins`), and which box or part a file belongs to (`longest_match`). `Relation::is_call` says which links are calls to the Learn view. | `cairn-paths` reads these files and `cairn-narrate` checks what an agent writes for one, and neither uses the other. Two copies would come to differ. |
| Text in a trail is plain text with three marks: `` `code` ``, `**strong**` and `{1}` to `{9}` for the stop's places. It is never HTML or Markdown. Of two marks that cross, the one that begins first counts; one with no end, or with nothing in it, is text; a number in code is code, and one in strong text is a number. The page (`MARK` in `ui/src/lib/atlas/text.ts`) and `Pins` both read them, and `fixtures/trails/marks.json` is the test of both. | It comes from files of the repository, which can be someone else's. |
| `TrailProgress` is one document, replaced as a whole, and separate from `Progress`. | One reader on one machine writes it. `Progress` is about steps of the generated paths and is exported to a team. |

### HTTP contract (`api/openapi.yaml`)

The spec is OpenAPI 3.1, so its schemas are JSON Schema and the test validates
with them directly. Its opening description is the reference; in short:

- **Token.** The random token of a run is the first path segment of every URL:
  `http://127.0.0.1:{port}/{token}/` is the UI and
  `http://127.0.0.1:{port}/{token}/api/...` is the API. Anything else gets `401`,
  and so does a request whose `Host` is not the server's own. The UI uses
  relative URLs, so it never handles the token, and `EventSource` needs no
  header. For relative URLs to resolve, the UI keeps its routes in the URL
  fragment (`/{token}/#/map`). A cookie was ruled out because cookies on `127.0.0.1` are
  shared across ports; a header was ruled out because `EventSource` cannot send one.
- **Ids travel as query parameters or in a JSON body**, never as a path segment,
  because a graphify id can contain any character.
- **Every property is always present.** A value that does not exist is `null`.
  Rust `Option` fields are never skipped when serialising.
- **A `nodes` list resolves ids.** `getRepo`, `getHierarchy`, `getNeighbours` and
  `getTrace` name nodes by id and carry each of those nodes once in `nodes`.
- **A trace is a path between two nodes.** "Path" alone always means a learning path.
- **One repository or a system.** The same operations serve both. `getRepo`
  lists the repositories of a system in `repos`, which is `[]` for one
  repository. In a system the root of the hierarchy is the system, a file is
  `<name>/<path>`, and `getDiff` names the repository to compare.
- **Errors** are an `ErrorBody` with a stable `code` and a message for the reader.
- **`x-unstable: true`** marks the M2 and M3 operations and the schemas only they
  use. They are sketches: the server does not implement them yet, and T24 (M2) and
  T36 (M3) each start with a contract pull request that settles and promotes them.
  The team operations of M4 (`exportProgress`, `importProgress`, `getTeam`) and
  what plans add to a path carry the marker too; see "Decisions for teams".
- **Mock responses** live in `fixtures/api/`, one per operation and named after
  the `operationId`; the naming table is in the spec. The UI is built against them.

The M1 operations are `getRepo`, `getHierarchy`, `getNode`, `getSource`,
`searchNodes`, `getNeighbours`, `getTrace` and `streamEvents`. The workspace
operations are `getDomains`, `getDiff` and `exportGraph`. The operations of the
Learn view are `getAtlas`, `getIdeas`, `getTrail`, `getTrailProgress` and
`saveTrailProgress`.

### Changing the contract

`crates/cairn-core`, `api/openapi.yaml` and `fixtures/api/` are the contract.

1. A change to any of them is its own pull request. It carries the label
   `contract` and contains nothing else.
2. It is reviewed at tier T4 (`claude-fable-5-2`, effort high) before it merges.
3. It changes the Rust type, the schema, its example and the fixtures together;
   `cargo test -p cairn-core` fails when they disagree.
4. Adding a field or an operation is a small change. Removing or renaming one
   breaks every task that compiled against it, so prefer adding. A new field
   stops every place that writes the type out in full from compiling, in Rust
   and in the UI, so the same pull request sets the field to its empty value
   in each of those places and regenerates any golden file that prints the
   type. Those lines are part of the contract change in the sense of rule 1;
   it touches nothing else outside the contract. (Added in UX0, where it was
   first needed; the owner confirms it by merging that pull request.)
5. The contract is frozen inside a wave. A task that needs a change stops, opens
   the contract pull request, and continues once it is merged.

## Enrichment (`cairn-enrich`)

For each code node, open `source_file` at `source_location` and use tree-sitter to
record kind, full line range, signature and leading doc comment. Languages are
modules behind one trait; Rust ships first, then Python and TypeScript. Results are
cached by file content hash. A node that cannot be matched keeps `kind: unknown`
and is still shown.

## Curriculum (`cairn-paths`)

All of this is computed from the graph with no model.

1. Hierarchy from paths and `contains` edges: repo, package, module, file, symbol.
   In a system the root is the system and each repository is a subtree of it.
2. Areas: roll Leiden communities up along the module tree into 5 to 9 areas, named
   from the module paths they cover. In a system each repository gets its own.
3. Learning order: condense cycles into strongly connected components, sort the
   condensation topologically, rank inside a layer by PageRank.
4. Path generators: Orientation, Core abstractions, Follow a request, Area deep
   dive, Task path.
5. Checkpoints: questions built from `EXTRACTED` edges, graded by graph lookup.
   `who_calls` and `affected_by_change` may also use `INFERRED` `calls` edges whose
   score is at least 0.8 (a setting), and such a question shows the edge's
   confidence with its answer. No question uses an `AMBIGUOUS` edge. Decided by
   the owner on 2026-12-09 ([#71](https://github.com/radumarias/cairn/issues/71)):
   graphify 0.9.128 marks every Rust `calls` edge `INFERRED` (score 0.85), while
   its Python and TypeScript `calls` edges are `EXTRACTED`. In a system the same
   threshold lets a question rest on an edge between repositories, which is
   never `EXTRACTED`; decided by the owner on 2026-12-12
   ([#140](https://github.com/radumarias/cairn/issues/140)). No question
   follows `same_type_as`.
6. Calls graphify misses (a method called on a value) are resolved by Cairn from
   the Rust source enrichment already parses
   ([#69](https://github.com/radumarias/cairn/issues/69)) and added to the loaded
   graph as `INFERRED` `calls` edges whose `context` says Cairn inferred them: score
   0.8 when the receiver's type is known (so checkpoints may use them), 0.5 when
   resolved by name alone (shown, never used by a checkpoint). #69 also merges the
   external stubs that crate-name imports create into the in-repo node. "Follow a
   request" (T21) waits for this. Done in #69: `cairn_enrich::calls::infer` returns
   the edges (`context` starts `cairn:`; `is_cairn_inferred`), `Graph::add_inferred_edges`
   adds them (`_origin: "cairn"` in the edge extras; `Graph::is_cairn_edge`) and
   `Graph::resolve_crate_imports` moves the imports; `Snapshot::build` runs both.
   Name-only matching stays inside the caller's Cargo package and skips method
   names std types commonly have. Because areas merge by edge affinity, the
   added edges can change how files group into areas.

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
| Model and effort | `[agent.<id>]` in `.cairn/config.toml` sets `model` and `effort` (Ask, domain view) and `explain_model` and `explain_effort` (explanations and lessons) per agent. Unset, Ask and the domain view pass neither, so the developer's own configuration applies; explanations ask Claude Code for `--model=sonnet --effort=low` and Codex and Gemini for low effort, since a developer's default may be the largest model and a reader waits for the answer. |
| Ollama model | `[agent] ollama_model = "llama3.2"` (or `[agent.ollama] model`) in `.cairn/config.toml` names the model asked of Ollama for narration and Ask; without it the first installed chat model is used. It is sent only to Ollama. |
| Result | The JSON envelope carries `result`, `structured_output`, `session_id` and `total_cost_usd`. A missing `structured_output` is a failed call. Exit code is non-zero on failure; an authentication failure arrives as the result text. |
| Never `--bare` | Bare mode does not read the subscription login or the keychain and needs `ANTHROPIC_API_KEY`. Using it would break R3. |
| Working directory | Without `--bare`, `claude -p` loads hooks and MCP servers from the directory it runs in, even an untrusted one. Cairn therefore runs it in an empty directory it owns, never inside the analysed repository, and sends code as text on stdin (limit 10 MB). |
| Concurrency | One call at a time per provider by default. |
| Limits | Calls count against the developer's plan limits. Cairn shows the provider's own error text when a limit is hit and keeps working without prose. |

The implementer of the adapter must confirm each flag against the installed CLI
with a recorded fixture before relying on it, and must confirm the smallest
`--max-turns` value that still returns `structured_output`.

### Other adapters

Codex CLI, the Antigravity CLI (provider id `gemini`) and Ollama (local HTTP on
`127.0.0.1:11434`) follow the same trait. The CLI flags were read against their
documentation, not yet run against real binaries.

Codex, checked against the documentation on 2026-12-12 (no real binary yet, so the
signed-out exit code, error texts and effort values are unconfirmed and the
fixtures are written, not recorded): the login check is `codex login status`, which exits 0
when logged in. A call is `codex exec --json --ephemeral --skip-git-repo-check
--sandbox=read-only --output-schema=<file> [--model=<m>] [-c
model_reasoning_effort="<e>"] -` with the prompt on stdin. `--json` prints JSON
Lines; the answer is the last `agent_message` item. Codex has no system-prompt
flag, so the system prompt is put before the prompt. No API key variable is read
or set; the CLI's own login is used.

The `gemini` provider id is the Antigravity CLI (`agy`). Google replaced Gemini CLI
with it on 2026-06-18 ([notice](https://geminicli.com/docs/cli/headless/)), so the
adapter targets `agy` and does not look for the old `gemini` binary. Verified
2026-12-12 against the [CLI](https://antigravity.google/docs/cli),
[headless](https://antigravity.google/docs/cli/headless) and
[sign-in](https://antigravity.google/docs/install?tab=cli) pages:

- Call: `agy -p <prompt> --output-format json --json-schema <schema> --sandbox [--model <m>]
  [--effort <e>]`. `-p` takes the prompt as its value (stdin is not documented), so
  the prompt is capped near 100 KiB; a system prompt is prepended to it.
- Output: one JSON envelope with `status` (`SUCCESS` or `ERROR`), `response`,
  `error` and, with `--json-schema`, `structured_output`.
- Login: the CLI's own cached login; `authentication required` when missing. There
  is no status command, so detection checks `agy --version` only and the first call
  reports `NotSignedIn`. The API-key mode is never used.
- Tools: headless mode soft-denies any action needing approval, so no tool runs
  unless the developer allowed it in their own settings.

Ollama is verified (2026-12-12) against its [chat](https://docs.ollama.com/api/chat) and
[list models](https://docs.ollama.com/api/tags) pages. It is plain local HTTP, no CLI:

- Server `http://127.0.0.1:11434`. Cairn contacts only a loopback IP address (`CAIRN_OLLAMA_ADDR`
  may change the port or loopback IP; host names and other IPs are refused), follows no redirect
  and uses no proxy.
- `GET /api/tags` lists installed models (`models[].name`). Detect is ready when it answers with
  at least one model; a refused connection is "not installed".
- `POST /api/chat` with `{"model", "messages", "stream": false, "format": <JSON Schema>}`; the
  answer is the JSON text in `message.content`, checked against the schema's `type` and `required`.
- Model: `Request::model`, else the first installed model. Effort is ignored.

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
- Ask is a conversation. It retrieves a subgraph (what the reader has open, seed
  match, bounded breadth-first walk, source slices within a token budget) and
  replies in sentences, with citations that the UI can click. The page sends the
  last six turns along; the server keeps none.
- A sentence of a reply may cite nothing: a greeting, general knowledge, the agent's
  judgement, or what it could not find. The page says that such sentences are the
  agent's own words. A sentence that cites a line the agent was not shown is dropped,
  as in a lesson. Lessons keep the stricter rule: no sentence without a citation.
- There always is a reply. A question that names nothing in the code is asked with
  the most connected code, the top of the README and the areas. With no agent, or
  when none of its words can be shown, Cairn says why and what the graph knows (R4).
- Semantic search says in a few words what it found. The agent sees names, signatures
  and comments there, not code, so those words cite nothing.

## Server and UI

- `cairn-server` binds `127.0.0.1` only, on a free port, with a random token in the
  URL. It is read-only on the repository. Source slices are served only for files
  named in the graph, the manifest or the atlas, after path normalisation.
- The only outbound connection the server can open is the development proxy:
  `cairn serve --dev <vite-url>` sends what the API does not claim to a Vite
  server, which must be on this machine (`localhost`, `127.0.0.1` or `[::1]`).
  Any other host is refused before graphify runs. Decided in the M1 gate review
  on 2026-12-09, so that nothing leaves the machine. As of M1 the binary links
  no TLS stack, so it cannot open an HTTPS connection at all.
- `api/openapi.yaml` is the contract. The UI client is generated from it, and the
  UI is developed against mock responses built from `fixtures/`.
- Live updates use server-sent events: file change, `graphify update`, reload, push.
- The UI is Svelte and TypeScript (decided by the owner on 2026-12-09) with
  Sigma.js for the map and CodeMirror 6 for code. It is built to static assets and
  embedded in the binary with `rust-embed`.

## Storage and sharing (`cairn-store`)

SQLite in `<repo>/.cairn/cairn.db` holds the narration cache, progress, notes and
settings. The progress it holds is that of one learner, `local`; nobody else's
is ever stored. The database is kept out of git by the `.gitignore` Cairn
writes into `.cairn/`.

A team shares files in the repository. There is no Cairn server for a team, no
account and no sync (see "Decisions for teams" and
[docs/design/teams.md](../design/teams.md)).

| | `.cairn/plans/` | `.cairn/bundle/` | `.cairn/team/` | exported progress |
| --- | --- | --- | --- | --- |
| Holds | onboarding plans, one `<name>.toml` each | narrations, areas and domains as JSON | the progress files a lead was handed | one person's progress, as a `ProgressExport` |
| Written by | the lead, by hand | `cairn bake` | the lead, saving files | the browser, on request |
| Committed | yes | yes | no, by default | never written into the repository |
| Read by | `serve`, `plan`, `bake` | `serve` | the team view | Import, the team view |

- **Lessons.** `cairn bake` exports narrations to `.cairn/bundle/` so a team can
  commit them; teammates then read lessons with no agent installed.
- **Plans.** A lead writes `.cairn/plans/<name>.toml` and commits it. A plan is
  a source, not part of the bundle: Cairn resolves it against the graph on each
  load and never rewrites it, except that `cairn plan pin` writes
  `content_hash` values. It is untrusted input, since it arrives with a cloned
  repository.
- **Progress.** A person's progress leaves their checkout only as a file they
  export from the Progress page and hand over themselves. Import reads such a
  file into the reader's own progress. The team view reads the files a lead
  saved under `.cairn/team/` on each request and stores nothing.
- **`.cairn/team/` stays out of git.** `cairn serve` makes the directory at
  start and writes a `.gitignore` into it that ignores everything there, unless
  one exists. `getTeam` does the same before it reads, in case the directory
  was made anew while the server ran; it is the only thing that operation
  writes. Cairn changes no other `.gitignore`.
- **No links.** `.cairn/plans`, `.cairn/team` and the files in them are read
  and written only when they are real directories and files inside the
  repository; a symbolic link is not followed.

## Several repositories

A system is a set of repositories learned together in one map. The design, the
facts it rests on (checked against graphify 0.9.128) and the tasks MR0 to MR14
are in [docs/design/multi-repo.md](../design/multi-repo.md); its decisions are
under "Decisions for several repositories" above. In short:

- **Declared** in a `[system]` table of `.cairn/config.toml`, in a directory
  that is not itself one of the repositories: an optional `name` and two or
  more `[[system.repos]]`, each with a `name` and a `path`. `cairn serve`,
  `build`, `doctor` and `bake` take that directory as they take a repository.
  With no `[system]` table a directory is one repository and nothing changes:
  no prefix, no system level, the same ids.
- **Built per repository.** Each member keeps its own `graphify-out/`, built
  and refreshed as for one repository. Cairn copies each graph to
  `.cairn/system/graphs/<name>/graphify-out/`, has `graphify merge-graphs`
  write `.cairn/system/merged-graph.json`, and records what it was made from
  in `inputs.json` beside it (`cairn-graph`, `engine::merge`). `.cairn/system/`
  is derived and can be deleted. Only the member that changed runs
  `graphify update`.
- **Loaded as one graph** (`cairn-graph`, `load::system`). Node ids are
  graphify's merged ids, `<name>::<id in that repository>`, verbatim; an
  external name keeps its bare id and belongs to no repository. A file is
  `<name>/<path in that repository>` wherever a file is named, and
  `SourceRoots` maps it to its place on disk.
- **One tree.** The root is the system, its children are the repositories,
  and below each the tree is what one repository has today. Each repository
  has its own areas.
- **Edges between repositories** are graphify's own (`calls` for member calls
  in the languages it links, and `same_type_as`) and what Cairn infers where
  graphify leaves an external stub, Rust first: imports, the calls that
  follow them, and the dependency between packages. None is `EXTRACTED`.
- **State** lives in the system directory's `.cairn/`: its database and its
  bundle, keyed by the system's ids. A member's own `.cairn/` is never
  written and its config is not read, so a member is still served alone
  exactly as before. One repository and a system are different id spaces.

The contract for all of this was settled in MR0: the level `system`,
`RepoSummary.repos` and `RepoEntry`, the file naming, `Relation::SAME_TYPE_AS`,
`Relation::CRATE_DEPENDS_ON` and `Relation::is_undirected`, and the `repo`
parameter of `getDiff`.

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
