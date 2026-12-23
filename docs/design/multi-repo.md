# Several repositories in one map

Design note for [#43](https://github.com/radumarias/cairn/issues/43), milestone M4
Reach. It decides how Cairn teaches a system that spans repositories: how the
repositories are declared, how their graphs become one, how ids, the hierarchy and
the areas behave, where edges between repositories come from, and what the UI
shows. It ends with the task issues that carry it out.

Facts marked "checked" were checked against graphify 0.9.128 on 2026-12-11, by
running the CLI on small repositories written for the purpose and by reading the
installed package. How to repeat each check is in
[Facts checked](#facts-checked). A task that relies on one checks it again.

Nothing in this note changes `crates/cairn-core` or `api/openapi.yaml`. The
changes it needs there are listed in [Contract changes](#contract-changes) and are
made by the first task, MR0, in a pull request labelled `contract`.

## Summary

| Question | Decision |
| --- | --- |
| Word | A set of repositories learned together is a **system**. "Workspace" already names the explorer shell in the UI and the contract, and a Cargo workspace, so it is not used for this. The word is the owner's to confirm ([question 4](#open-questions-for-the-owner)). |
| Declaration | A `[system]` table in `.cairn/config.toml` of a directory that is not itself one of the repositories, listing each repository with a `name` and a `path`. `cairn serve <dir>` and the other commands take that directory as they take a repository today. No new command and no new flag ([question 2](#open-questions-for-the-owner)). |
| Per-repository graphs | Each repository keeps its own `graphify-out/`, built and refreshed exactly as today (`graphify extract` once, `graphify update` after). An existing graph is reused. |
| Merge | `graphify merge-graphs`, run by Cairn on copies of the graphs staged under directories named after the declared names, so graphify's repository tag is the declared name. Cairn has no merge of its own. |
| graphify's global graph | Not read and not written. It is one file per user in `~/.graphify/`, outside `.cairn/`, and it lacks what Cairn's loader checks. |
| Node ids | graphify's merged ids, verbatim: `<name>::<id in that repository>`. An external name keeps its bare id and is shared by all repositories. |
| Stability | An id depends on the declared name and on the repository's own graph, and on nothing else: not on the directory, the order of the list, or which other repositories are in the system. |
| Files | In a system a file is named `<name>/<path in that repository>` everywhere a file is named today. No type gains a "repository" field. |
| Hierarchy | One tree with a new root level: system, repository, then package, module, file, symbol as today. |
| Areas | Computed for each repository on its own, five to nine each, as today. The top of the map shows repositories; opening one shows its areas. |
| Edges between repositories | graphify's own (`calls` for member calls in nine language families, `same_type_as`), kept verbatim, plus what Cairn infers for the cases graphify leaves as external stubs (Rust first). Every such edge is at most `INFERRED` and carries a score. |
| Freshness | Per repository: only the repository that changed runs `graphify update`; the merge is redone from the staged copies; a record of the inputs says when the merged graph is current. |
| One repository | Nothing changes. No prefix, no system level, the same ids as today. |

## What exists today

Read on `main` at `7ad5736`.

- `cairn serve|build|doctor|bake <path>` take one directory. `.cairn/config.toml`
  there has `[serve]` and `[graph]` and refuses unknown fields
  (`crates/cairn-cli/src/config.rs`).
- `engine::ensure_graph` runs `graphify update <repo>` when
  `<repo>/graphify-out/graph.json` exists and `graphify extract <repo> --code-only`
  (plus `--cargo`) when it does not, in a scrubbed environment
  (`crates/cairn-graph/src/engine/`).
- `load::load_graph` reads one `graph.json` and its `manifest.json` into one
  `Graph`. A node id that repeats is dropped (the first entry wins). Paths are
  made relative to the one repository root (`crates/cairn-graph/src/load/`).
- `NodeId` is graphify's id, verbatim and never parsed. `HierarchyId` and `AreaId`
  are minted by Cairn: `repo`, `pkg:<dir>`, `mod:<dir>`, `file:<path>`,
  `sym:<node id>`, `area:<largest member id>` (`crates/cairn-core/src/id.rs`,
  `crates/cairn-paths/src/hierarchy/mod.rs`, `crates/cairn-paths/src/areas/mod.rs`).
- `Node.file` is "relative to the repository root". The hierarchy groups nodes by
  that path, the server serves source only for files the graph or manifest names,
  after checking that the canonical path lies inside the one repository root
  (`crates/cairn-server/src/source.rs`), and enrichment has the same check
  (`cairn_enrich::read_inside`).
- `HierarchyLevel` is `repo`, `package`, `module`, `file`, `symbol`; `repo` is
  the root.
- `Areas::build` cuts the whole tree into five to nine areas.
- `Snapshot::build(repo_root, graph)` resolves crate-name imports, enriches, infers
  the calls graphify misses, and builds the hierarchy and the areas
  (`crates/cairn-server/src/state.rs`). The watcher watches one root and rebuilds
  the whole snapshot after each `graphify update` (`crates/cairn-server/src/watch/`).
- `Store::open(dir)` opens `<dir>/.cairn/cairn.db`. Narrations, progress and notes
  are keyed by ids and content hashes (`crates/cairn-store/src/lib.rs`).
- The UI breadcrumb is repository, area, package, module, file, symbol
  (`ui/src/lib/workspace/model.ts`, `trail.ts`). The canvas shows the areas at the
  top and follows the breadcrumb down (`ui/src/features/canvas/`). Twelve UI
  files read `getRepo`.

If two graphs were simply loaded together today, files with the same relative
path (`src/lib.rs`) would become one file item, and equal ids (`src_lib`) would
drop one node. Both happen as soon as two crates each have a `src/lib.rs`.

## What graphify 0.9.128 gives

All checked. graphify has two ways to combine graphs.

### `graphify merge-graphs <g1> <g2> [...] --out <path>`

| Topic | Behaviour |
| --- | --- |
| Input | Two or more `graph.json` files. Fewer is a usage error. An input over 512 MiB is refused. No LLM, no network. |
| Output | One node-link JSON file with `graph.schema_version: 1` and `graph.graphify_version`, edges under `links`, written atomically. The same inputs in the same order give a byte-identical file. No manifest is written and `built_at_commit` is dropped. |
| Repository tag | The name of the directory that holds `graphify-out/` (`<tag>/graphify-out/graph.json`). There is no flag to set it. When two inputs have the same directory name graphify widens the colliding tags with their parent directory's name (`teamA_app`, `teamB_app`), so a tag can change when another repository joins. A symbolic link or a copy under another directory name gives that name as the tag. |
| Node ids | `<tag>::<id>` for every node that is not external. The node also gains `repo: <tag>` and `local_id: <id>`. `source_file` stays relative to its own repository. |
| External names | A node with `external: true` keeps its bare id, gets no `repo`, and nodes with the same id from different inputs become one. The id is a lower-cased last name (`store` for `notes_core::Store`), so one stub can stand for different things. |
| Communities | The first input keeps its numbers and gets no `local_community`; each later input is shifted past the ones before it and keeps its own number in `local_community`. External nodes are not shifted. So the numbers depend on input order; the partition inside a repository does not. |
| Direction | `source` and `target` are the true direction in the written file. |
| Speed | Two inputs of 5,020 nodes and 12,154 edges each: 0.86 s, 9,814 nodes (226 external names unified), 11 MB. Extracting one of them (this repository) took 9.3 s. |

After composing, `merge-graphs` runs two linking passes of its own:

| Pass | Adds | When |
| --- | --- | --- |
| Member calls | A `calls` edge, `INFERRED`, score 0.85, `context: "cross_repo"`, `_cross_repo_call: true`, with the call site's file and line | A caller node carries `metadata.unresolved_calls` (the extractor "parks" `obj.method()` when the receiver's type is not in its own repository), and the type resolves to exactly one declaration in another repository, in the same language family. Extractors that park calls: C++, C#, Go, Java, Kotlin, Objective-C, Swift, PHP, TypeScript and JavaScript. Not Rust, not Python. |
| Shared types | A `same_type_as` edge, `INFERRED`, score 0.85, `context: "cross_repo"` | Two type declarations in different repositories share both `metadata.namespace` and label. |

The member-calls pass was seen at work on a TypeScript pair. The list of
languages, and the shared-types pass, are read from the package and were not run.

What it does not link, seen on the test repositories:

- **Imports.** A Rust `use notes_core::Store;` points at the external stub `store`.
  A Python `from inventory.stock import Stock` points at the external stub
  `inventory_stock`. A TypeScript `import { Circle } from "shapes-lib"` points at
  `<tag>::ref_shapes_lib`, a reference node of the importing repository. None
  reaches the other repository's node.
- **Calls to free functions.** `create_note(..)` (Rust), `restock(..)` (Python) and
  `totalArea(..)` (TypeScript) across repositories give no edge.
- **Package dependencies.** A `Cargo.toml` path dependency on a crate outside the
  repository gives no edge (`--cargo` links crates of one scan only, with
  `crate_depends_on`). A `package.json` dependency stays inside the importing
  repository as `declares`.

What the merged graph does carry for Cairn to use: on a Rust import edge the
extras `_rust_use_module_path` (`root: "notes_core"`, `segments`), and in the
other repository a `type: "package"` node labelled `notes-core`. That is exactly
what `Graph::resolve_crate_imports` already reads inside one repository. For
Python, the stub's id equals the `local_id` of the module's file node in the other
repository (`inventory_stock`).

### The global graph (`graphify global add|remove|list|path`, `extract --global`)

| Topic | Behaviour |
| --- | --- |
| Where | `~/.graphify/global-graph.json` and `global-manifest.json`: one graph per user, for every project the user ever added. |
| Tag | `--as <tag>`, default the repository directory's name. Adding an unchanged graph again is skipped by a hash of the file. |
| Shape | `graph` is `{}`: no `schema_version`, no `graphify_version`. Community numbers are not shifted, so they collide across repositories. The stored `source`/`target` order can be the reverse of the direction (seen on a call between repositories); the `_src`/`_tgt` markers carry it. |
| Linking | The member-calls pass runs on every add. The shared-types pass does not. |
| Removal | `global remove <tag>` leaves the external names that repository brought. |

### Decision: merge with `merge-graphs`, leave the global graph alone

- `merge-graphs` writes a file Cairn chooses the place of, with the schema version
  the loader checks, deterministic for the same inputs, and it holds exactly the
  repositories of this system.
- The global graph is shared by everything the user does with graphify. Writing
  it would put Cairn's choices into a file outside `.cairn/` (PLAN.md, non-goals:
  Cairn "writes inside its own `.cairn/` directory"), and reading it would show
  repositories the developer did not list. Its file also fails the loader's
  schema check.
- Cairn does not merge graphs itself. A merge in Rust would mint ids graphify did
  not write and would have to copy graphify's linking passes to keep up with
  them. With `merge-graphs` the ids stay graphify's, so
  `graphify query --graph <system>/.cairn/system/merged-graph.json` and Cairn
  name the same nodes, as they do for one repository.
- Keeping N graphs side by side with no merged graph was ruled out: every query
  (trace, neighbours, search, learning order) would have to span them.

Cairn never calls `graphify clone` (network), `graphify-mcp`, `cluster-only`,
`label`, or the hosted combined graph (R2, R3).

## Declaring a system

A directory is a system when its `.cairn/config.toml` has a `[system]` table:

```toml
[system]
name = "notes"            # optional: the label of the root. Default: the directory's name.

[[system.repos]]
name = "core"
path = "notes-core"

[[system.repos]]
name = "cli"
path = "../elsewhere/notes-cli"
```

| Rule | Reason |
| --- | --- |
| `cairn serve`, `build`, `doctor` and `bake` take the directory as they take a repository today. With no `[system]` table the directory is one repository, as today. | One way in. The directory that holds `.cairn/` is where the system's database, bundle and derived files live. |
| `path` is relative to the system directory, or absolute. | A folder of checkouts with one config names them by their folder names. |
| The system directory is not a member and does not lie inside one. Members may lie inside it. | The system's `.cairn/` holds the system's database and bundle, keyed by system ids. A member's own `.cairn/` holds its own, keyed by its own ids. Kept apart, a member is still served alone from its own directory exactly as today, and nothing it stored or committed is orphaned or overwritten. |
| `name` is required and unique: 1 to 64 characters of `a-z`, `0-9`, `-`, `_`, `.`, starting with a letter or a digit, not ending with `.`, and with no device name Windows reserves (`con`, `prn`, `aux`, `nul`, `com1` to `com9`, `lpt1` to `lpt9`) as the whole name or as the part before its first `.`. | The name is part of every id and the first segment of every file path, and it is a directory name on disk. Lower case only, so two names never differ by case alone on a file system that ignores case. Required, so that renaming a directory never changes an id. |
| At least two repositories. Each `path` is an existing directory; no two resolve to the same directory, and none lies inside another. | `merge-graphs` needs two inputs. A file must belong to one repository. |
| `[system] name` is a label only. It is in no id. | Renaming the system loses nothing. |
| A member's own `.cairn/config.toml` is not read. `[graph]` and `[serve]` of the system directory apply. A `[system]` table inside a member is ignored. | One place for settings; no nesting. |
| Unknown fields are refused, as in the rest of the file. | The existing rule against a pasted key. |
| `build` and `serve` print each member's name and resolved directory before graphify runs. | The config is trusted like a path typed on the command line: it decides where graphify runs and writes `graphify-out/`, and a `path` may be absolute or lead out of the system directory. A developer who serves a folder someone else prepared sees where it reaches before anything is written. |
| A member's directory path never leaves the server: no response carries it. | Nothing machine-specific reaches the browser, a bundle or a prompt. |

A config error names the field and the line, and never echoes the file's text (the
existing rule in `Config::parse`).

## Building the merged graph

```
<system dir>/.cairn/
  config.toml                               written by the developer
  cairn.db                                  as today
  bundle/                                   as today (`cairn bake`)
  system/                                   derived; holds a `.gitignore` with `*`
    graphs/<name>/graphify-out/graph.json   a copy of the member's graph
    merged-graph.json                       what `graphify merge-graphs` wrote
    inputs.json                             what the merged graph was made from
```

Steps, at start and again after a change:

1. **Engine check** first, as today (R1).
2. **Each repository**: `engine::ensure_graph(<path>)`, unchanged. The graph is
   written to the member's own `graphify-out/`, graphify's standard place, so the
   developer's coding agent and Cairn keep sharing one graph per repository, and
   a graph that is already there is reused. Members run in parallel, a few at a
   time; `[graph] timeout_secs` applies to each run. `GRAPHIFY_OUT` is passed
   through as today and is taken inside each member. A value that is absolute
   or climbs out with `..` would make members write the same graph, so in a
   system it is refused before anything runs, and the resolved output
   directories are checked to be distinct and inside their members. Staging, the manifests and the watcher find a member's output
   through the engine's one `out_dir` rule.
3. **Check** each member's `graph.schema_version` before merging, so the error
   names the repository. A member whose graph holds no nodes, though its directory holds
   source files, is refused the same way, with the advice to delete its graphify output and run again: graphify can
   leave an empty graph (a hand-run `update` did, #229), and Cairn does not serve
   part of a system.
4. **Stage**: copy each `graph.json` to `system/graphs/<name>/graphify-out/` when
   its hash differs from the staged copy. A copy, not a symbolic link: it works on
   Windows, and it is a snapshot that cannot change under the merge.
5. **Merge** when `inputs.json` does not match (below):
   `graphify merge-graphs graphs/<a>/graphify-out/graph.json graphs/<b>/... --out merged-graph.json`
   run in `system/`, in the scrubbed environment, inputs sorted by name. The
   directory names are the declared names and are unique, so graphify uses them as
   tags and never widens them.
6. **Record** `inputs.json` after a successful merge: for each repository its
   name, the hash of its staged graph and that graph's `graphify_version`; and
   the version of the graphify that merged.
7. **Load** `merged-graph.json` and each member's `manifest.json`.

`inputs.json` matches when the set of names, each staged hash and the merging
graphify's version are all equal. Then `merged-graph.json` is reused as it is.
Anything else, or a missing or unreadable file, means merge again. `system/` can
be deleted at any time.

A directory that is not there, a member whose graph cannot be built, or a failed
merge stops `serve` and `build` with an error that names the repository. Cairn
does not serve part of a system.

### Loading

The loader reads the merged file with the existing lenient reader and then, using
the `repo` extra graphify wrote on each node:

| Field | In a system |
| --- | --- |
| `Node.id` | graphify's merged id, verbatim. |
| `Node.file` | `<name>/<source_file>`. An absolute path under that member's root is made relative first, as today. |
| `Edge.file` | `<name>/<source_file>` with the name of the edge's source node's repository; the target's when the source is external. graphify writes the call site's file on its cross-repository `calls` edges, and the call site is in the caller's repository. |
| Manifest | Each member's `manifest.json`, keys prefixed with `<name>/`. |
| `repo`, `local_id` | Kept in the node extras. `Graph` answers "which repository is this node in" from `repo`; nothing parses an id. |
| External nodes | No repository. As today they have no file and no hierarchy item. Their `community` is ignored. |

A small type in `cairn-graph` maps a file to its place on disk: `SourceRoots`,
either one root (a repository, as today) or a list of name and root (a system).
`cairn-enrich` takes `cairn-graph` as a dependency to use it (today it is only a
dev-dependency there); the other home for the type, `cairn-core`, would put
machine paths into the contract crate.
`locate("core/src/lib.rs")` gives the root of `core` and `src/lib.rs`. Every
function that opens a source file takes it in place of `repo: &Path`
(`cairn_enrich::enrich`, `calls::infer`, `complexity::grade_nodes`,
`concepts::tag_nodes`, `hierarchy::detect_packages`, the server's `source`
module, and `cairn_narrate::narration::RepoFiles`, which reads the source that
narration and Ask cite). Each keeps its own check that the canonical path lies
inside the canonical root, now the root of that file's repository. The agent
runner's guard that its scratch directory is not inside the analysed repository
(`cairn-agent`, `runner.rs`) checks every member's root and the system directory.

Rules that read a path as a path in a repository are given the path inside the
repository, not the prefixed one. `Graph` answers it for a node, beside the
node's repository. The rules found on `main`: the category of a file
(`cairn_enrich::classify`), what stands beside the program
(`entry::is_beside_the_program`, also used by the entry-point filter in the
server's `summarise`), what is a test (`is_test` behind `query::tests_for`, and
the check in `generators/step.rs`), and where a package manifest is. Otherwise a
member named `tests`, `docs` or `fixtures` would turn every file in it into a
test, a document or a fixture. `Curriculum::with_repo` and `count_lines` in
`cairn-paths` open files under one root and move to `SourceRoots` too.

Rejected: a directory of symbolic links (`system/root/<name>` pointing at each
member) passed as the one root. It needs no signature change, but both
canonical-path checks refuse it by design, and links need privileges on Windows.

## Ids

| Id | One repository (today, unchanged) | In a system |
| --- | --- | --- |
| `NodeId` | `src_validate_check_title` | `core::src_validate_check_title`; an external name stays `store` |
| `HierarchyId`, root | `repo` | `system` |
| `HierarchyId`, repository | (the root) | `repo:core` |
| `HierarchyId`, below | `pkg:.`, `mod:src`, `file:src/lib.rs`, `sym:<node id>` | the same scheme over the prefixed paths and ids: `pkg:core`, `mod:core/src`, `file:core/src/lib.rs`, `sym:core::src_lib` |
| `AreaId` | `area:mod:src` | `area:mod:core/src` |
| `PathId`, `StepId` | minted by `cairn-paths` | minted by `cairn-paths`; the ids of a repository's own paths carry its name (MR9) |

- **Unique.** graphify's prefix makes node ids unique. Every id Cairn mints is
  built from a prefixed path or a node id, so it is unique for the same reason.
- **Stable.** The tag is the declared name, because Cairn stages each graph under
  a directory of that name. So an id changes only when the repository's own graph
  changes it or the developer renames the member. Moving a checkout, reordering
  the list and adding or removing another member change no id.
- **Opaque.** The rule "nothing parses an id" stays. Code that needs a node's
  repository asks the graph; the UI reads the hierarchy.
- **Not stable:** `Node.community`. The numbers shift when a member is added
  before another in name order. Areas use the partition inside one repository,
  not the numbers, so area ids and names are not affected.
- **One repository and a system are different id spaces.** `src_lib` on its own
  is `core::src_lib` in a system. Progress, notes and cached narrations made while
  serving `notes-core` alone live in that repository's `.cairn/` and are not
  carried into the system's. graphify keeps `local_id` on every node, so a later
  task can map them (MR14 tries it for bundled lessons); this design does not.
- **Renaming a member** changes its ids, so what was stored under the old name
  is no longer found. The config's documentation says so; nothing detects it,
  because that would mean reading a name out of an id.

## Hierarchy and areas

```
system "notes"                    level system   (new root)
  repo:core "core"                level repo
    pkg:core                      package, module, file, symbol as today
  repo:cli "cli"
```

- The hierarchy is one tree. Under each repository item the tree is what
  `Hierarchy::build` makes for that repository today, with its package manifests
  looked up under that member's root.
- `HierarchyLevel` gains `system`, above `repo`. In a system `repo` is no longer
  the root; with one repository it still is. A repository item has no graph node.
- `getHierarchy` of the root lists the repositories, with their category counts,
  and `links` between them: every edge between two repositories rolled up by
  relation with its count and weakest confidence. This is the existing rollup; it
  needs nothing new.
- **Areas are computed for each repository on its own**: the existing cut and merge,
  run on that repository's subtree, giving five to nine areas (fewer for a tiny
  one, as today). An area never spans repositories. Cohesion counts an edge that
  leaves the repository as leaving the area.
- `RepoSummary.areas` lists every repository's areas and `area_links` the links
  between any two areas, across repositories too. Which areas belong to which
  repository is said by the new `RepoSummary.repos` (see
  [Contract changes](#contract-changes)).
- Area names stay unique inside a repository. Two repositories can both have an
  area called `store`; the UI always shows an area under its repository.

Rejected: five to nine areas for the whole system. With four repositories it would
either hide the repository boundary, which is the first thing a newcomer needs, or
make each repository one area and lose the map inside it.

## Edges between repositories

Every edge between repositories rests on the checkouts on disk. A sibling checkout
may not be the version the code is built against (a registry release, another
branch). So no edge between repositories is ever `EXTRACTED`, whoever wrote it.

| Edge | Who | Evidence | Confidence |
| --- | --- | --- | --- |
| `calls`, member call | graphify | The receiver's type resolves to one declaration in another repository | `INFERRED` 0.85, kept verbatim |
| `same_type_as` | graphify | Same namespace and name in two repositories | `INFERRED` 0.85, kept verbatim |
| Package depends on package (`crate_depends_on` between graphify's `type: "package"` nodes; graphify's own word for Cargo) | Cairn | A member's manifest declares a dependency whose name is a package another member declares | `INFERRED` 0.8 |
| `imports_from`, moved from an external stub to the node it names | Cairn | The import path's root names a package of another member, the importer's package declares that dependency, and the rest of the path resolves to exactly one node, directly or through that crate's own re-exports | `INFERRED` 0.8; the stub's id is recorded under `cairn_resolved_from`, as today |
| The same, with no declared dependency | Cairn | Path match alone | `INFERRED` 0.5 |
| `calls` Cairn infers (#69) whose target is in another repository | Cairn | The existing table in `cairn_enrich::calls`, applied through the imports resolved above | 0.8 through a known type or module path, 0.5 otherwise, as today |

Today's `Graph::resolve_crate_imports` builds its table of packages over the
whole graph and keeps the confidence of an edge it moves. Run unchanged on a
merged graph it would already move imports into another repository, as
`EXTRACTED`, with no check of a declared dependency, and with the last of two
packages of one name winning. So the work in MR6 is to restrict and downgrade as
much as to extend, and it lands before anything serves a system: MR7 is blocked
by it.

The graph does not say what a package depends on outside its own scan: graphify's
package node carries a name and a version. The declared dependencies are read
from each member's manifests on disk, through `SourceRoots`.

Most public names of a real crate are re-exported from its root
(`pub use store::Store;` in `lib.rs`, imported elsewhere as `notes_core::Store`).
Today's path match only finds a symbol defined in the module file the path
names, so on its own it would leave most imports between repositories on their
stubs and the map would show the repositories almost unlinked. graphify writes
the re-export as an `imports_from` edge from the root file to the symbol; MR6
follows those edges, to exactly one symbol of the name.

Rules:

- **Resolution is per edge, never per stub.** A stub is shared by every repository
  that names it and can stand for different things. An edge is moved only on its
  own recorded path. A stub with no edge left is removed, as today.
- **No match by name alone across repositories.** The existing rule keeps
  name-only matching inside the caller's Cargo package. It stays.
- **Ambiguity writes nothing.** An import whose root names a package of the
  importer's own repository resolves there first, as today. For an import that
  would cross, two other members that declare the package name, or two nodes
  that fit, leave the stub as it is.
- **Marked as Cairn's.** `context` starts with `cairn:` and says which repository
  the edge was resolved in; the extras carry `_origin: "cairn"`. graphify's edges
  are recognised by `context: "cross_repo"`.
- **A shared external name is not a link between repositories.** graphify
  keeps one node for `fmt` or `serde` and every member's `EXTRACTED` import
  points at it. That answers "which repositories use this", and
  `getNeighbours` of the stub shows it. But in a system no walk passes through
  a node that belongs to no repository: not an undirected trace, not Ask's
  retrieval. Otherwise two unrelated repositories would be two `EXTRACTED` hops
  apart. With one repository the walks stay as they are today.
- **`same_type_as` is not a dependency.** It has no direction. Learning order,
  the blast radius (`getDiff`, change prep) and checkpoints skip it. The map and
  the trace show it.
- **Checkpoints.** The default this note assumes is the rule of
  [#71](https://github.com/radumarias/cairn/issues/71) unchanged: an `INFERRED`
  call is usable at 0.8 or more and shown with its confidence. Whether that rule
  extends across repositories is the owner's to decide
  ([question 3](#open-questions-for-the-owner)).
- **Languages.** Rust first, because `resolve_crate_imports` and
  `calls::infer` exist for Rust. Python and TypeScript imports follow in MR13.
  For the nine language families whose member calls graphify links itself,
  Cairn adds nothing.

Not inferred at all: links between services that talk over HTTP, a queue or a
database. See [question 1](#open-questions-for-the-owner).

## Caching and staleness, per repository

| What | Rule |
| --- | --- |
| A member's graph | `graphify update <path>` for that member only. Its `manifest.json` says which files changed. |
| The merged graph | Current when `inputs.json` matches. One member's change restages one file and merges again (under a second for 10,000 nodes). |
| Live refresh | One watcher per member root, one debounce for the system. A change in `cli` runs `graphify update` in `cli` only, then stage, merge, load, snapshot. `UpdateStarted.files` are named `<name>/<path>`. If any step fails the previous snapshot stays, `UpdateFailed` names the repository, and the refresh runs again by itself for the members that failed: 1 s later, doubling after each failure in a row up to a minute (and never sooner than the failed refresh took), until it succeeds or a new change comes (#256). |
| Snapshot | Rebuilt whole after each update, as today (the M1 note in `watch/mod.rs`). In a system this costs the size of the whole system on every save. Rebuilding only the changed repository's part is a later optimisation; MR12 measures whether it is needed. |
| Enrichment | Keyed by file content hash, as today. An unchanged member's files hash the same. |
| Narration cache | Keyed by slot id and content hash, as today. The hash covers each cited slice's file path as well as its text. A change in one repository leaves the lessons of the others valid. A lesson is stale when its own source changed, not when a caller in another repository did; the same rule as inside one repository. |
| Progress | `content_hash` per step, as today. |
| Domain view | One per system, `stale` when any member's graph changes, as today for one repository. |
| Database | `<system dir>/.cairn/cairn.db`. `cairn-store` needs no schema change: every key is an id that is already unique. |
| `cairn bake` | Writes the system's `.cairn/bundle/`. |
| `getDiff` | Each member has its own git history, so a comparison is made for one repository at a time (see [Contract changes](#contract-changes)). |
| `cairn doctor <system dir>` | One line per member: the directory exists, its graph exists and is fresh, its graphify version; then whether the merged graph is current. |

## What the UI shows

With one repository the UI is unchanged. In a system:

| Place | Shows |
| --- | --- |
| Breadcrumb | System, repository, area, package, module, file, symbol. `CrumbLevel` gains `system`. |
| Explore canvas, top | One container per repository holding its areas, with the links between repositories drawn from `getHierarchy` of the root: relation, count, weakest confidence. The 60-card budget and `+N more` folding apply as they are. |
| Explore canvas, a repository | Its areas, as the top level looks today for one repository. |
| Info panel, a repository | Its README opening, its entry points, and "depends on" and "used by" lists of other repositories with counts, from the root's links. `same_type_as` is in neither list; it is shown as "shares types with". |
| Category chips, map breadcrumb | A repository is a scope like a package: the chips count that repository, and its crumb on the map frames it. Only the system item means "everything". |
| Start here | The system's name, then one section per repository: README opening and entry points. |
| Files tab | The repositories as the top folders. This follows from the hierarchy. |
| Search, code view, citations | A file is shown as `<name>/<path>`, so the repository is always visible. |
| Edges | A link or a hop whose two ends are in different repositories is marked as crossing, next to the confidence style the map already has. `same_type_as` is drawn as a plain association, without an arrow. |
| Overview graph (Sigma) | Repositories at the top level, a repository's areas (at most nine, as today) when it is opened, and an overlay that colours nodes by repository, through the existing overlay registry. |
| Diff | A repository picker before the comparison. |
| Paths | The system's orientation path first, then each repository's paths under its name (MR9). |

The contract is shaped so that the existing UI keeps working on a system before
MR10 lands, showing every repository's areas together at the top and files with
their prefixed paths. That is the intent and has not been tried; MR7 tries it.
The Overview graph is the exception: it folds the top level to nine areas, so
until MR11 it mixes the areas of different repositories.

## Contract changes

For MR0, a pull request labelled `contract` and reviewed at tier T4. Proposed, in
order of need; MR0 settles the field-by-field shape.

| Change | Kind | Why |
| --- | --- | --- |
| `HierarchyLevel::System`, first in order | New enum value | The root above the repositories. A client that switches on the level must learn it. |
| `RepoSummary.repos`, a list of `RepoEntry`, empty with one repository (`#[serde(default)]`) | New required field with an empty value | Says that a system is served and what is in it. |
| `RepoEntry`: `name`, `item` (its `HierarchyId`), `readme`, `areas` (ids), `entry_points` (node ids) | New type | What the top of the canvas, the Info panel and Start here need for each repository. Counts come from the hierarchy item. No directory path. |
| `RepoSummary` in a system: `name` is the system's, `root` the system item, `stats`, `hubs`, `entry_points`, `areas` and `area_links` cover all repositories, `readme` is the system directory's own or `null` | Wording | Every feature that reads `getRepo` keeps working unchanged. |
| The wording of every field that names a file (`Node.file`, `Edge.file`, `SourceSlice.file`, a citation's `file`, a step's source, `UpdateStarted.files`, the `file` parameter of `getSource`): "in a system, the repository's name, `/`, then the path in that repository" | Wording | One string still names a file. |
| `Relation::SAME_TYPE_AS` and `Relation::CRATE_DEPENDS_ON` constants, and one predicate that learning order, the blast radius and checkpoints use to skip `same_type_as` | New constants | graphify's words, named once. |
| `getDiff`: an optional `repo` parameter (a member's name). In a system it is required and its absence is `400`; with one repository it is not sent | New optional parameter | One git history per repository. |
| Mocks: `getRepo.system.json`, `getHierarchy.system.json` | Fixtures | MR10 and MR11 build against them. |
| ARCHITECTURE.md: the decisions below, the module tree (`cairn-graph engine::merge`, `load::system`), a "Several repositories" section that points here | Docs | Where later tasks look. |

Not changed: `Node`, `Edge`, `Area`, `Link`, `NodeDetail`, `HierarchyItem`, paths,
steps, progress, narration, events (shape), `exportGraph`, and every id type.

Considered and not proposed: a `repo` field on `Node`, `Edge`, `Area` and every
type that names a file (a wide change for what one path prefix already says); a
separate `getSystem` operation with a required `repo` parameter on `getRepo`
(every one of the twelve UI files that read `getRepo` would break in a system
until rewritten).

### Decisions to record in ARCHITECTURE.md

This task owns `docs/design/multi-repo.md` only, so the table is written here in
ARCHITECTURE.md's form and MR0 copies it there. A row that rests on an open
question (the word "system", checkpoints across repositories) is recorded with
the owner's answer.

| Decision | Reason |
| --- | --- |
| A set of repositories served together is a system, declared in `[system]` of `.cairn/config.toml` of a directory that is not itself a member. One repository is not a system of one. | Every repository's own ids, database and bundle stay valid and it can still be served alone; "workspace" keeps its one meaning. |
| The merged graph is always written by `graphify merge-graphs`. Cairn has no merge of its own and does not read or write graphify's global graph. | R1; ids stay graphify's; Cairn writes only inside `.cairn/`. |
| Cairn stages each member's graph under a directory named after its declared name before merging. | graphify takes the repository tag from the directory name and widens colliding tags, which would change ids when a repository joins. |
| In a system a file is `<name>/<path>`, and no type has a field for the repository. | One string names a file everywhere; the contract grows by a level and a list. |
| Functions that open source files take `SourceRoots`, and check the canonical path against the root of that file's repository. | One rule for one repository and for several; no path can leave its repository. |
| Areas are computed for each repository. An area never spans repositories. | The repository boundary is the first thing to learn. |
| No edge between repositories is `EXTRACTED`. Cairn's own carry 0.8 with a declared dependency and a unique path match, 0.5 without the declaration. | The checkout on disk may not be the version the code is built against. |
| In a system no walk passes through an external node. | graphify shares one stub among all members, so it would join unrelated repositories with `EXTRACTED` hops. |
| An import is resolved across repositories per edge, on the path recorded on that edge. | graphify shares one external stub among all repositories that use the same last name. |
| `same_type_as` is shown and is never followed as a dependency. | It has no direction. |
| Whether a checkpoint may rest on an edge between repositories: the owner's answer to question 3. | The rule of #71 was decided for one repository. |
| A member's directory path is never in a response, a bundle or a prompt. | Nothing machine-specific leaves the server. |

## The hard requirements

| Id | How this design keeps it |
| --- | --- |
| R1 | Every member graph is built by the local graphify CLI and the merged graph is written by it. The engine check still comes first. Cairn has no code that merges or loads graphs without it. |
| R2 | Only `extract`, `update` and `merge-graphs` are run, all local and offline. No hosted combined graph, no `graphify-mcp`, no `graphify clone`. The environment stays scrubbed. |
| R3 | `merge-graphs` uses no model. Nothing here reads a key. `cluster-only` and `label` are never run. |
| R4 | Everything in this note works with no agent. |
| R5 | Designed from the issue, graphify's CLI and this repository. Nothing from Understand-Anything was read. |

## Out of scope

- Links between services over HTTP routes, message topics, gRPC or OpenAPI
  contracts, or shared database tables.
- Fetching repositories. The developer checks them out; Cairn reads directories.
- graphify's global graph, in either direction, and the hosted combined graph.
- Git submodules as members of their parent, and a monorepo's packages as
  separate repositories. A monorepo is one repository; packages are a level in it.
- Two revisions of one repository side by side.
- Checking that a sibling checkout is the version a manifest asks for.
- Carrying progress and notes from a single repository's `.cairn/` into a system.
- Areas or communities that span repositories.
- Hiding or filtering by repository in the filter menu, and "ghost" cards for
  neighbouring repositories inside a repository's view.
- Rebuilding only the changed repository's part of the snapshot.
- A system inside a system.

## Open questions for the owner

**Answered on 2026-12-12.** The owner asked Claude to decide, and every default below was taken: code-level dependencies first; `[system]` in the config is the only way to declare a system; a checkpoint may rest on an edge between repositories at a score of 0.8 or more, shown with its confidence; the word is "system"; the gate proves five repositories and 50,000 nodes; progress does not follow a repository into a system.

These are product direction. Each has a default this note assumes; none is
decided here.

1. **Which systems come first?** This design links repositories that depend on
   each other in code: a library and the programs that use it, in one language.
   Services that only talk over the network get the repository level, a shared
   map and graphify's `same_type_as` for shared contract types, and no other
   edge between them. If service systems are the main target, route and topic
   matching becomes the next epic and may reorder the tasks below. Default:
   code-level dependencies first.
2. **Is a config file enough to declare a system?** Default: yes, `[system]` in
   `.cairn/config.toml` of a directory that is not itself a repository is the
   only way. Alternatives that could be added: `cairn serve a b c` for a quick
   look (it needs a place for the database); a repository that declares its
   siblings in its own committed config (its `.cairn/` would then hold two id
   spaces, so system state needs its own place and the commands a way to serve
   the repository alone); or offering the repositories listed by
   `graphify global list` as candidates (read-only).
3. **May a checkpoint rest on an edge between repositories?** Default: yes, at a
   score of 0.8 or more and shown with its confidence, extending the decision of
   [#71](https://github.com/radumarias/cairn/issues/71). The other choice is to
   show such edges and never ask about them, since the sibling checkout may not
   be the version in use.
4. **The word.** Default: "system", in the config, the contract and the UI.
   "Workspace" is taken; "group" and "project" were the other candidates.
5. **What size must the gate prove?** Default: five repositories and 50,000 nodes
   in all, on a developer laptop. Only extraction and merge were measured here;
   Cairn's own snapshot at that size was not.
6. **Should work done in one repository follow it into a system?** Default: no;
   only bundled lessons are reused (MR14). Progress and notes start fresh.

## Facts checked

graphify 0.9.128, installed with `uv tool install graphifyy==0.9.128`, run with a
scratch `HOME` so the global graph commands touched nothing real.

| Fact | How |
| --- | --- |
| Commands and flags | `graphify --help`: `merge-graphs`, the four `global` subcommands, `extract --global --as`. |
| Tags, ids, external names, communities | Two Rust crates (`notes-core`, and `notes-cli` with a path dependency on it), each `graphify extract <dir> --code-only --cargo`, then `graphify merge-graphs a/graphify-out/graph.json b/graphify-out/graph.json --out merged.json`; read the JSON. |
| Determinism and input order | The same merge twice (`cmp`), then with the inputs swapped. |
| Tag widening | Two copies under `teamA/app` and `teamB/app` merged with a third. |
| Staging | Two directories with other names holding links to the `graphify-out` directories, merged; the tags were the staging names. |
| Member calls | A TypeScript pair (`shapes-lib`, `shapes-app`): one `calls` edge appeared for `c.area()`, none for `totalArea(..)`, and the import stayed on `ref_shapes_lib`. |
| Python | A pair (`inventory`, `shop`): no edge between them; the stub `inventory_stock`. |
| Global graph | `graphify global add` four times, `list`, `remove`; read both files in the scratch `~/.graphify/`. |
| Linking passes, tag rule, size cap | `graphify/cross_repo_calls.py`, `cross_repo_types.py`, `build.py` (`prefix_graph_for_global`, `distinct_repo_tags`), `global_graph.py`, `security.py` in the installed package. |
| Speed | `time` on extracting this repository and on merging two copies of its graph. |
| `.cairn/` is not indexed | A repository with JSON files under `.cairn/` extracted; no node named them. |
| Documentation | graphify's own article on combining repositories describes the same `update`, `merge-graphs` route, the prefix, the "exactly one declaration" rule and the stubs: <https://graphify.com/blog/multi-repo-code-graph.md>. Its hosted route is the one R2 rules out. |

Not checked: Cairn's loader and snapshot on a merged graph (nothing was built for
this note), any graphify version other than 0.9.128, and Windows.

## Tasks

Proposed issues, in the format of `.github/ISSUE_TEMPLATE/task.md`. They are not
created yet; MR0 to MR14 are placeholders until the lead creates them. Waves
continue from T43 (wave 8): a task is in the wave after its latest blocker. The
labels `wave:11` to `wave:16` do not exist yet. Each task also gets a row in
PLAN.md's task table when it is created.

```mermaid
flowchart LR
  MR0[MR0 contract] --> MR3[MR3 loader]
  MR0 --> MR10[MR10 UI: canvas]
  MR10 --> MR11[MR11 UI: map, filters, diff, trace]
  MR1[MR1 fixtures] --> MR2[MR2 declare and merge]
  MR1 --> MR3
  MR3 --> MR4[MR4 source roots]
  MR3 --> MR5[MR5 hierarchy and areas]
  MR4 --> MR6[MR6 edges between repositories]
  MR2 --> MR7[MR7 serve a system]
  MR5 --> MR7
  MR6 --> MR7
  MR7 --> MR8[MR8 live refresh and diff]
  MR5 --> MR9[MR9 paths]
  MR6 --> MR9
  MR8 --> MR12[MR12 gate]
  MR9 --> MR12
  MR11 --> MR12
  MR12 --> MR13[MR13 Python and TypeScript imports]
  MR12 --> MR14[MR14 lessons from member bundles]
```

| Wave | Tasks |
| --- | --- |
| 9 | MR0, MR1 |
| 10 | MR2, MR3, MR10 |
| 11 | MR4, MR5, MR11 |
| 12 | MR6 |
| 13 | MR7, MR9 |
| 14 | MR8 |
| 15 | MR12 |
| 16 | MR13, MR14 |

### MR0: Contract: the system level and the repositories of a system

Labels: `contract`, `area:core`, `wave:9`, `model:fable`, `effort:high`, `parallel-ok`

#### Outcome

`cairn-core`, `api/openapi.yaml` and `fixtures/api/` can describe a system of
several repositories, and ARCHITECTURE.md records the decisions of the design
note. Nothing serves a system yet.

#### Acceptance criteria

- [ ] `HierarchyLevel::System` exists, sorts before `Repo`, and is `system` on the wire.
- [ ] `RepoSummary.repos` is a list of `RepoEntry`; a document without it reads as an empty list; `fixtures/api/getRepo.json` has `"repos": []`.
- [ ] `fixtures/api/getRepo.system.json` and `getHierarchy.system.json` describe two repositories with a link between them and validate against the spec.
- [ ] `Relation::SAME_TYPE_AS` and `Relation::CRATE_DEPENDS_ON` exist, and a predicate tells a relation with no direction from a dependency; a test covers `same_type_as`.
- [ ] `getDiff` documents the optional `repo` parameter and its `400`.
- [ ] Every field and parameter that names a file says what it holds in a system.
- [ ] The test that guards R2 and R3 field names passes; no type has a field for a directory path.
- [ ] ARCHITECTURE.md has the decisions table of the design note, the two new modules in the module tree, and a short "Several repositories" section that links to `docs/design/multi-repo.md`.
- [ ] `cargo test --workspace` and `cd ui && npm run check && npm run lint && npm test` pass.

#### Subtasks

- [ ] Settle the shapes against "Contract changes" in the design note; change the Rust types, the schemas and their examples together. — model: claude-fable-5-2, effort: high (shared contract)
- [ ] Write the two system mocks from the `notes-core` and `notes-cli` example of the design note. — model: claude-sonnet-5-5, effort: medium (fixtures that must validate)
- [ ] Set the new field to its empty value wherever `RepoSummary` is written out in full, in Rust and in the UI, and add `system` where the UI switches on a level; regenerate `ui/src/api/schema.d.ts`. — model: claude-sonnet-5-5, effort: low (the lines rule 4 of "Changing the contract" allows)
- [ ] Copy the decisions into ARCHITECTURE.md and add the module tree lines. — model: claude-haiku-5-5, effort: low (text)

#### Execution

- **Model:** claude-fable-5-2 · **Effort:** high — the contract every later task compiles against.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 9 · **Parallel with:** MR1
- **Blocked by:** #43, and the owner's answers to questions 3 (checkpoints) and 4 (the word) of the design note
- **Owns:** `crates/cairn-core/`, `api/openapi.yaml`, `fixtures/api/`, `docs/plan/ARCHITECTURE.md`, and the lines elsewhere that rule 4 of "Changing the contract" allows

#### Context

- `docs/design/multi-repo.md`, "Contract changes" and "Decisions to record in ARCHITECTURE.md".
- ARCHITECTURE.md, "Changing the contract": the pull request carries the label `contract` and contains nothing else.
- The packaging epic proposes a contract task in the same wave that touches `crates/cairn-core/src/error.rs` and another part of ARCHITECTURE.md. Merge one, rebase the other.
- If the owner picks another word than "system" (question 4), it changes here and nowhere else yet.

### MR1: Fixtures: two pairs of repositories and their graphs

Labels: `area:graph`, `wave:9`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

`fixtures/` holds two small systems, one in Rust and one in TypeScript, with each
member's graph and the merged graph, so later tasks test without running graphify.

#### Acceptance criteria

- [ ] `fixtures/repos/system-notes/notes-core` and `notes-cli` are original Rust crates; `notes-cli` depends on `notes-core` by path, imports a type, a trait and a free function from it, calls the function and a method on the type, and has a file with the same relative path as one in `notes-core` (`src/validate.rs`). One import goes through a `pub use` re-export at the crate root of `notes-core` (`notes_core::Store`, defined in `src/store.rs`), one through the module path (`notes_core::store::MemoryStore`), and one names an item defined in `lib.rs`.
- [ ] `fixtures/repos/system-shapes/shapes-lib` and `shapes-app` are original TypeScript packages; `shapes-app` calls a method on a class of `shapes-lib` and a free function of it.
- [ ] `fixtures/graphs/system-notes/0.9.128/` and `system-shapes/0.9.128/` hold each member's `graph.json` and `manifest.json` and a `merged-graph.json` made with the members staged as `core`, `cli`, `lib` and `app`.
- [ ] The merged TypeScript graph has one `calls` edge with `context: "cross_repo"`; the merged Rust graph has none between the repositories and has the stubs `store`, `memorystore` and `create_note`. A test asserts both.
- [ ] `scripts/make-fixtures.sh` regenerates all of it with graphify 0.9.128 and no network, and is idempotent.
- [ ] Both Rust crates build and test on their own (`cargo test` in each); the repository root still excludes `fixtures/`.
- [ ] `fixtures/README.md` describes the two systems and what each exercises.

#### Subtasks

- [ ] Write the four source trees. — model: claude-sonnet-5-5, effort: medium (small programs designed to exercise named cases)
- [ ] Extend `scripts/make-fixtures.sh`: extract each member, stage under the short names, merge, sort manifest keys. — model: claude-sonnet-5-5, effort: medium (script with a determinism check)
- [ ] Add the assertions on the merged graphs and the README section. — model: claude-haiku-5-5, effort: low (fully specified)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — fixtures with a fully described result.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 9 · **Parallel with:** MR0
- **Blocked by:** #43
- **Owns:** `fixtures/repos/system-notes/`, `fixtures/repos/system-shapes/`, `fixtures/graphs/system-notes/`, `fixtures/graphs/system-shapes/`, `scripts/make-fixtures.sh`, `fixtures/README.md`, one new test file under `crates/cairn-graph/tests/`

#### Context

- `docs/design/multi-repo.md`, "What graphify 0.9.128 gives" and "Facts checked" describe the pairs this note used and what graphify wrote for them.
- `fixtures/README.md`: graphify's Rust extractor never resolves cross-file calls to names such as `new`, `get`, `insert` and `run`. Use names like `save`, `load`, `empty`.
- Everything original; nothing copied from another project (R5).

### MR2: Declare a system and merge its graphs

Labels: `area:graph`, `wave:10`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

`.cairn/config.toml` can declare a system, and one function makes sure every
member's graph exists, stages them and has graphify merge them, redoing only what
changed.

#### Acceptance criteria

- [ ] `Config` reads `[system]` with `name` and `[[system.repos]]` (`name`, `path`) and refuses: an unknown field, fewer than two repositories, a name outside the rule of the design note, a repeated name, a path that is not a directory, two paths that resolve to one directory, a path inside another member, a member that is the system directory or contains it. Each error names the field and never echoes the file's text.
- [ ] `engine::merge` (new module) runs `ensure_graph` for each member, stages copies under `.cairn/system/graphs/<name>/graphify-out/`, runs `graphify merge-graphs` with the inputs sorted by name in the scrubbed environment, and writes `inputs.json` after success.
- [ ] A second call with nothing changed runs `graphify update` for each member and does not run `merge-graphs` (asserted with a fake graphify that logs its arguments).
- [ ] Changing one member's graph restages that one and merges again; removing a member from the config merges again.
- [ ] A second entry point refreshes one named member: it runs `graphify update` for that member only, restages it and merges. The watcher of MR8 calls it.
- [ ] A member whose `graph.schema_version` is not 1 fails before the merge with an error that names the member.
- [ ] With a `GRAPHIFY_OUT` that is absolute or has a `..` segment the call fails before graphify runs; with a plain relative one each member's graph is read from that directory inside the member.
- [ ] A failed merge leaves the previous `merged-graph.json` and `inputs.json` as they were.
- [ ] `.cairn/system/.gitignore` holds `*`.
- [ ] With real graphify (`#[ignore = "needs graphify"]`): the merged graph of `fixtures/repos/system-notes` has ids that start with `core::` and `cli::` whatever the directories are called.
- [ ] `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` pass.

#### Subtasks

- [ ] `[system]` in `config.rs` with its validation and tests. — model: claude-sonnet-5-5, effort: medium (parsing against a written rule table)
- [ ] `engine/merge.rs`: staging, the `inputs.json` record, the merge call, failure handling. — model: claude-opus-5-5, effort: high (cache invalidation and process handling)
- [ ] Tests with the fake graphify and the ignored test with the real one. — model: claude-sonnet-5-5, effort: medium (tests against a contract)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — decides when a cached merge may be trusted.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 10 · **Parallel with:** MR3, MR10
- **Blocked by:** MR1
- **Owns:** `crates/cairn-cli/src/config.rs`, `crates/cairn-graph/src/engine/merge.rs`, `crates/cairn-graph/src/engine/mod.rs` (the module line and re-exports only), `crates/cairn-graph/src/engine/run.rs` (making `out_dir` usable from `merge.rs`, nothing else)

#### Context

- `docs/design/multi-repo.md`, "Declaring a system" and "Building the merged graph".
- The tag graphify gives a repository is the name of the directory that holds `graphify-out/`; that is why the copies are staged under the declared names. Do not pass the members' own paths to `merge-graphs`.
- R1 and R2: only `extract`, `update` and `merge-graphs`, through `scrubbed_command`. Never `global`, `clone`, `cluster-only` or `label`.
- The commands of `cairn-cli` are wired in MR7, not here.

### MR3: Load a merged graph

Labels: `area:graph`, `wave:10`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

`cairn-graph` loads the merged graph of a system into one `Graph` whose files are
named `<name>/<path>`, knows each node's repository, and has the `SourceRoots`
type that maps such a file to its place on disk.

#### Acceptance criteria

- [ ] `load::load_system_graph` reads a merged graph and each member's `manifest.json`; on `fixtures/graphs/system-notes` both `core/src/validate.rs` and `cli/src/validate.rs` exist as different files and no node is dropped as a duplicate.
- [ ] `Graph::repo_of(&NodeId)` answers from the `repo` extra and is `None` for an external node; no code parses an id (a test loads a graph whose ids do not contain `::`).
- [ ] `Graph::file_in_repo(&NodeId)` gives the node's path inside its repository (`src/validate.rs` for `core/src/validate.rs`); for one repository it equals `Node.file`.
- [ ] An edge's file carries the name of its source node's repository; the cross-repository `calls` edge of `fixtures/graphs/system-shapes` has a file under `app/`.
- [ ] Manifest keys are prefixed; `Manifest::hash("core/src/lib.rs")` answers.
- [ ] `SourceRoots::single(root)` and `SourceRoots::system(..)` exist; `locate` returns the root and the path inside it, and `None` for a name that is not a member, an absolute path and a path with `..`.
- [ ] `load_graph` on a single repository behaves exactly as before (existing tests unchanged).
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] `load/system.rs`: the prefixing of node, edge and manifest paths, `repo_of`. — model: claude-sonnet-5-5, effort: medium (adapter against fixtures)
- [ ] `SourceRoots` with its tests. — model: claude-sonnet-5-5, effort: medium (small type; the path rules matter)
- [ ] Loader tests on both fixture systems. — model: claude-sonnet-5-5, effort: low (assertions on saved graphs)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — an adapter against saved graphs and a written rule table.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 10 · **Parallel with:** MR2, MR10
- **Blocked by:** MR0, MR1
- **Owns:** `crates/cairn-graph/src/load/` except `augment.rs`

#### Context

- `docs/design/multi-repo.md`, "Loading".
- graphify writes `repo` and `local_id` on every node that is not external; external nodes have neither and share one id across repositories. `local_community` is missing on the nodes of the member that sorts first, so read `community`, never `local_community`.
- `SourceRoots` holds paths but opens nothing; the callers keep their own canonical-path checks (MR4).

### MR4: Readers take source roots

Labels: `area:enrich`, `wave:11`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

Every function that opens a source file takes `SourceRoots` in place of one
repository path, so the same code reads one repository or a system. Behaviour for
one repository is unchanged.

#### Acceptance criteria

- [ ] `cairn_enrich::enrich`, `calls::infer`, `complexity::grade_nodes` and `concepts::tag_nodes` take `&SourceRoots`; every caller in `cairn-server`, `cairn-cli`, `cairn-narrate` and `cairn-paths`, tests included, passes `SourceRoots::single(..)`.
- [ ] `cairn_narrate::narration::RepoFiles` is built from `SourceRoots` and reads `core/src/lib.rs` from the root of `core`, with its canonical-path check inside that root; with two roots a file of one member is not readable under the other's name.
- [ ] The agent runner refuses a scratch directory inside any root it is given, not only one.
- [ ] `Curriculum::with_repo` and `count_lines` in `cairn-paths` read through `SourceRoots`, and `routes/paths.rs` passes it: a whole-file step of `core/src/lib.rs` covers the whole file when the member's directory is not called `core`.
- [ ] `cairn-enrich` depends on `cairn-graph` (a dev-dependency today) and on nothing else new.
- [ ] `read_inside` checks the canonical path against the root of the file's own repository; a test with two roots shows that `core/../cli/src/main.rs` and a link from one member into the other are refused.
- [ ] Enriching the nodes of `fixtures/graphs/system-notes` (loaded by MR3) with two roots matches both `validate.rs` files to their own text.
- [ ] `classify` and every other rule in `cairn-enrich` that reads a path sees the path inside the repository: with a member staged as `tests`, its source files are still `code`.
- [ ] `query::tests_for` in `cairn-graph` decides what is a test from the path inside the repository: with a member staged as `tests`, its functions are not listed as tests covering what they call.
- [ ] No test of single-repository behaviour changes its expected output.
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] Change the signatures; move the canonical-path checks of `read_inside`, `RepoFiles`, `count_lines` and the agent scratch guard to the root of each file's own repository. — model: claude-opus-5-5, effort: high (path security)
- [ ] Update every caller, tests and examples included. — model: claude-haiku-5-5, effort: low (mechanical)
- [ ] The path rules that must see the path inside the repository (`classify` callers, `is_test` behind `tests_for`). — model: claude-sonnet-5-5, effort: medium (rule against a written list)
- [ ] The two-root tests: `..`, a link from one member into the other, a name that is not a member. — model: claude-opus-5-5, effort: high (path security)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — mostly mechanical, but it rewrites every check that keeps a read inside its repository.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 11 · **Parallel with:** MR5 (it owns `cairn-paths/src/hierarchy/` and changes `detect_packages` itself), MR11
- **Blocked by:** MR3
- **Owns:** `crates/cairn-enrich/Cargo.toml` (the one dependency line), `crates/cairn-enrich/src/` (signatures and `read_inside`), `crates/cairn-enrich/tests/`, `crates/cairn-enrich/examples/`, `crates/cairn-graph/src/query/neighbours.rs` (the `is_test` rule only), `crates/cairn-narrate/src/narration/input.rs` (`RepoFiles`), `crates/cairn-narrate/tests/`, `crates/cairn-agent/src/runner.rs` (the scratch guard only) with its callers in `crates/cairn-agent/src/provider.rs` and `providers/`, and the call sites in `crates/cairn-server/src/state.rs`, `crates/cairn-server/src/routes/` (where `RepoFiles` and the agent request are built), `crates/cairn-cli/src/commands/build.rs`, `crates/cairn-narrate/src/` and `crates/cairn-paths/src/{change,entry,generators,progress}/`

#### Context

- `docs/design/multi-repo.md`, "Loading".
- It touches call sites in five crates. In its wave only MR5 runs beside it, on `cairn-paths/src/hierarchy/` and `areas/`, which this task leaves alone; merge it quickly so nothing else meets those lines.
- Not here: the server's `source` module (MR7) and `hierarchy::detect_packages` (MR5).

### MR5: Hierarchy and areas with a repository level

Labels: `area:paths`, `wave:11`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

For a system the hierarchy has the system at its root and one item per repository,
and each repository has its own five to nine areas.

#### Acceptance criteria

- [ ] On `fixtures/graphs/system-notes` the root is `system` (level `system`), its children are `repo:cli` and `repo:core` (level `repo`), and below them the ids follow the table in the design note.
- [ ] `view` of the root has one link from `repo:cli` to `repo:core` per relation between them, with the count and the weakest confidence.
- [ ] Every code node has exactly one item; `core/src/validate.rs` and `cli/src/validate.rs` are different items.
- [ ] Package manifests are looked up under each member's own root.
- [ ] `Areas` holds each repository's areas; no area has members in two repositories; every code node is in exactly one area; area ids are unique across the system.
- [ ] The hierarchy and areas of a single repository are byte-identical to today's (the existing golden and property tests pass unchanged).
- [ ] The output does not depend on the order of nodes and edges in the merged graph, nor on the order of the repositories (property test).
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] The system root and repository items in `hierarchy/build.rs`; `detect_packages` over `SourceRoots`. — model: claude-opus-5-5, effort: high (the tree every view depends on)
- [ ] Areas per repository subtree in `areas/`, with cohesion counting edges that leave the repository. — model: claude-opus-5-5, effort: high (curriculum algorithm)
- [ ] Property tests for uniqueness and order independence. — model: claude-sonnet-5-5, effort: medium (tests with real logic)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — changes the tree and the areas every view is built on.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 11 · **Parallel with:** MR4, MR11
- **Blocked by:** MR0, MR3
- **Owns:** `crates/cairn-paths/src/hierarchy/`, `crates/cairn-paths/src/areas/`

#### Context

- `docs/design/multi-repo.md`, "Ids" and "Hierarchy and areas".
- `Hierarchy::build` and `Areas::build` keep their single-repository behaviour; add the system case beside it.
- Whether a node is in a system is asked of the graph (`Graph::repo_of`), never read from an id.
- `hierarchy/build.rs` classifies each file by its path for the category counts: give `cairn_enrich::classify` the path inside the repository, not the prefixed one.

### MR6: Edges between repositories that graphify leaves as stubs (Rust)

Labels: `area:graph`, `wave:12`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

In a system, a Rust import of another member's symbol points at that symbol, the
packages are linked by their declared dependency, and the calls Cairn infers
follow those imports into the other repository, each with the confidence the
design note gives.

#### Acceptance criteria

- [ ] On `fixtures/graphs/system-notes`: the three imports of `cli/src/main.rs` point at `Store` (re-exported from the crate root with `pub use`), `MemoryStore` (imported by its module path) and `create_note` (defined in `lib.rs`) of `core`, `INFERRED` 0.8, with `cairn_resolved_from` naming the stub and a `context` that starts with `cairn:`; the three stubs are gone.
- [ ] A `crate_depends_on` edge joins the package node of `cli` to that of `core`, `INFERRED` 0.8, marked as Cairn's.
- [ ] `calls::infer` adds `main` to `create_note` and `main` to `MemoryStore::empty` at 0.8.
- [ ] With the dependency line removed from `notes-cli/Cargo.toml` (a test copy), the imports resolve at 0.5 and no call is inferred above 0.5.
- [ ] With two members that declare the same package name, an import from a third member is left on its stub, and an import inside either of the two through its own crate name still resolves inside it, as when it is served alone.
- [ ] A stub that another repository also uses for a different path keeps that other edge.
- [ ] No edge between repositories is `EXTRACTED`; no name-only match crosses a repository.
- [ ] In a system an undirected `getTrace` between a node of `cli` and a node of `core` never passes through an external node, and neither does Ask's retrieval; a test uses a stub both members import. With one repository both behave as today.
- [ ] Single-repository output is unchanged (existing tests pass unchanged).
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] Make `resolve_crate_imports` tell the importer's own repository from another member: inside it, as today; across, per edge, with the declared-dependency check (manifests read through `SourceRoots`), the downgrade to `INFERRED`, and the package edge. Update its call sites. — model: claude-opus-5-5, effort: high (subtle correctness)
- [ ] Let `calls::infer` follow an import resolved into another repository, keeping name-only matching inside the caller's package. — model: claude-opus-5-5, effort: high (the rule table of #69)
- [ ] Tests for each row of "Edges between repositories", including the two refusals. — model: claude-sonnet-5-5, effort: medium (tests against a table)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — an edge that is wrong here teaches something false.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 12 · **Parallel with:** none in this epic
- **Blocked by:** MR3, MR4
- **Owns:** `crates/cairn-graph/src/load/augment.rs`, `crates/cairn-enrich/src/calls.rs`, `crates/cairn-enrich/src/lang/rust.rs`, `crates/cairn-graph/src/query/trace.rs` and `crates/cairn-narrate/src/ask/` (the walk through external nodes only), and the lines that call `resolve_crate_imports` and `calls::infer` anywhere in the workspace, tests included (`crates/cairn-server/src/state.rs`, `crates/cairn-cli/src/commands/build.rs`, `crates/cairn-paths/src/generators/follow_request.rs`, the test files of `cairn-graph`, `cairn-enrich` and `cairn-server`)

#### Context

- `docs/design/multi-repo.md`, "Edges between repositories".
- graphify records the `use` path on the edge (`_rust_use_module_path`) and a `type: "package"` node per `Cargo.toml`; `Cargo.toml` can rename a dependency with `package = ".."`.
- ARCHITECTURE.md, "Curriculum", item 6, describes what #69 does inside one repository.
- graphify's own cross-repository edges (`context: "cross_repo"`) are left exactly as written.
- `resolve_path` in `augment.rs` never follows a `pub use`. graphify writes a re-export as an `imports_from` edge from the crate root file to the symbol (`core::src_lib` to `core::src_store_store`); follow it when exactly one symbol of the name is re-exported.
- `Graph::packages` is keyed by crate name over the whole graph today, and a moved edge keeps `EXTRACTED`. On a merged graph that already crosses repositories; this task is what stops it. The graph's package node has no dependency list, so the importer's `Cargo.toml` is read from disk.

### MR7: Serve a system

Labels: `area:server`, `wave:13`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

`cairn build`, `serve`, `doctor` and `bake` work on a directory that declares a
system: the server answers every settled operation over the merged graph and
reads source from the right repository.

#### Acceptance criteria

- [ ] `cairn build fixtures/repos/system-notes` (with a `[system]` config written by the test) prints each member's name and resolved directory before graphify runs, then one line per repository and the totals; `cairn serve` on it answers `getRepo` with two `repos`, each with its areas, entry points and README opening.
- [ ] `getSource?file=core/src/validate.rs` and `getSource?file=cli/src/validate.rs` return different text. A file of one member reached through another member's name, a name that is not a member, and a link that leaves its repository are all `404`.
- [ ] `getHierarchy` with no id returns the system item and the repository items.
- [ ] `getNode`, `searchNodes`, `getNeighbours` and `getTrace` answer over the merged graph; a trace from `cli`'s `main` to `core`'s `check_title` exists, and no edge between the two repositories is `EXTRACTED`.
- [ ] Entry points are chosen for each repository with `is_beside_the_program` on the path inside the repository: with a member staged as `fixtures`, its `main` is still an entry point.
- [ ] No response or error body holds a member's directory path.
- [ ] `cairn doctor <system dir>` prints one line per member and whether the merged graph is current, and exits 3 only when graphify is missing or unsupported.
- [ ] `cairn bake <system dir>` writes `<system dir>/.cairn/bundle/`.
- [ ] The UI as it is on `main` opens on the fixture system without an error: areas of both repositories at the top, a file of each in the code view (checked by hand and noted in the pull request if MR10 is not merged yet).
- [ ] A directory with no `[system]` table behaves exactly as today (existing tests and the e2e suite pass unchanged).
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] `AppState` and `Snapshot` over `SourceRoots` and a home directory (where `.cairn/` is); the `repos` of `getRepo`. — model: claude-opus-5-5, effort: high (shared state every route reads)
- [ ] `source.rs`: resolve the first segment to a member and keep the canonical-path check inside that member's root. — model: claude-opus-5-5, effort: high (path security)
- [ ] `commands/build.rs`, `serve.rs`, `doctor.rs`, `bake.rs`: detect a system from the config and call `engine::merge` and `load_system_graph`. — model: claude-sonnet-5-5, effort: medium (CLI plumbing with tests)
- [ ] Route tests on the fixture system with a fake graphify. — model: claude-sonnet-5-5, effort: medium (tests against the contract)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — shared server state and the one place the server opens files.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 13 · **Parallel with:** MR9
- **Blocked by:** MR2, MR5, MR6
- **Owns:** `crates/cairn-server/src/state.rs`, `crates/cairn-server/src/source.rs`, `crates/cairn-server/src/routes/` except `diff.rs`, `crates/cairn-server/src/watch/mod.rs` (the lines that build a snapshot, so it compiles; nothing else), `crates/cairn-server/tests/`, `crates/cairn-cli/src/commands/`, `crates/cairn-cli/src/main.rs` (help text only), `crates/cairn-cli/tests/`

#### Context

- `docs/design/multi-repo.md`, "Building the merged graph", "Loading", "Caching and staleness".
- `source.rs` documents its four rules at the top; rule 3 becomes "inside the canonical root of the file's repository".
- The watcher keeps serving a single repository until MR8; in a system start without live refresh and say so in the log.
- Routes that keep files under `.cairn/` (narration, domains, progress) take the home directory, not a member's root.

### MR8: Live refresh and diff, per repository

Labels: `area:server`, `wave:14`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

In a system, saving a file in one repository refreshes the map by updating that
repository's graph only, and `getDiff` compares one named repository with a commit
of its own history.

#### Acceptance criteria

- [ ] A change under one member runs `graphify update` for that member only, then stages, merges and swaps the snapshot (asserted with a fake graphify that logs its arguments).
- [ ] `UpdateStarted.files` are `<name>/<path>`; `GraphUpdated.changed` holds merged node ids.
- [ ] Changes in two members inside one debounce window give one merge.
- [ ] A failed update or merge keeps the previous snapshot and sends `UpdateFailed` with the member's name and no directory path.
- [ ] `.cairn/system/` and each member's `graphify-out/` never trigger an update.
- [ ] `getDiff?repo=cli` compares `cli` with its `HEAD`; `changed_items` include `repo:cli` and the system item; without `repo` in a system the answer is `400`; with one repository `getDiff` behaves as today.
- [ ] A `repo` that is not a member is `400`; a `base` that starts with `-` is still `400`.
- [ ] `affected` never follows a `same_type_as` edge, in either direction, through the predicate of MR0; a test has two repositories that share a type and nothing else.
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] Watch every member root with one debounce; route a change to its member. — model: claude-opus-5-5, effort: high (concurrency and cache invalidation)
- [ ] `routes/diff.rs`: the `repo` parameter, git run in that member's root, items lifted to the system tree. — model: claude-sonnet-5-5, effort: medium (endpoint against the contract)
- [ ] Tests with the fake graphify and temporary git repositories. — model: claude-sonnet-5-5, effort: medium (tests with real logic)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — concurrent updates over a cached merge.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 14 · **Parallel with:** none in this epic
- **Blocked by:** MR7
- **Owns:** `crates/cairn-server/src/watch/`, `crates/cairn-server/src/routes/diff.rs`, `crates/cairn-cli/src/commands/serve.rs` (where the watcher is started), `crates/cairn-server/tests/` (watch and diff tests)

#### Context

- `docs/design/multi-repo.md`, "Caching and staleness, per repository".
- MR7 starts a system without the watcher; this task turns it on in `serve.rs`. The refresh of one member is the entry point MR2 provides; do not call the function that updates every member.
- The whole snapshot is still rebuilt after each update. Do not optimise that here; MR12 measures it.
- ARCHITECTURE.md, "Decisions for the workspace": `base` goes to git as a revision, never as an option.

### MR9: Paths across repositories

Labels: `area:paths`, `wave:13`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

A system has an orientation path that introduces its repositories in dependency
order, each repository keeps its own paths, and "Follow a request" and the
checkpoints can cross into another repository over edges that are sure enough.

#### Acceptance criteria

- [ ] `Curriculum::paths()` on the fixture system returns one system orientation path with one step per repository, a repository others depend on before the ones that depend on it, and then each repository's own paths with its name in their title. (`listPaths` serves them unchanged; the route is not edited here.)
- [ ] Path and step ids are unique across the system and do not change when a repository is added or the list is reordered.
- [ ] Learning order runs over the merged graph and never follows `same_type_as`.
- [ ] "Follow a request" from `cli`'s `main` continues into `core` over a `calls` edge of score 0.8 or more and stops at one below it.
- [ ] A checkpoint whose justifying edge joins two repositories shows the edge's confidence; whether such a checkpoint is generated at all follows the owner's answer to question 3 of the design note, as one setting.
- [ ] Every step cites existing nodes and every checkpoint has exactly one graph-true answer set (the existing property tests, run on the fixture system).
- [ ] Paths of a single repository are unchanged.
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] The system orientation path and the per-repository naming of paths and ids. — model: claude-opus-5-5, effort: high (curriculum design)
- [ ] Order, "Follow a request" and checkpoints over edges between repositories, with the predicate of MR0 for `same_type_as`. — model: claude-opus-5-5, effort: high (subtle correctness)
- [ ] Property tests on the fixture system. — model: claude-sonnet-5-5, effort: medium (tests with real logic)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — curriculum algorithms.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 13 · **Parallel with:** MR7
- **Blocked by:** MR5, MR6
- **Owns:** `crates/cairn-paths/src/generators/`, `crates/cairn-paths/src/order/`, `crates/cairn-paths/src/checkpoints/`, `crates/cairn-paths/src/entry/`

#### Context

- `docs/design/multi-repo.md`, "Ids", "Edges between repositories" and question 3.
- ARCHITECTURE.md, "Curriculum", items 3 to 6.
- No contract change is expected: a path has no field for a repository; its title and id carry the name. If one turns out to be needed, stop and open a `contract` pull request.
- The order of the repositories comes from the links between the repository items, `crate_depends_on` included. `order::DEPENDENCY_RELATIONS` does not list `crate_depends_on` today; decide whether the symbol order needs it too, and say so in the pull request.
- The owner's answer to question 3 is in ARCHITECTURE.md by the time this starts (MR0 records it).
- Path rules (`entry::is_beside_the_program`, the test check in `generators/step.rs`) must see the path inside the repository, through `Graph::file_in_repo`. `Curriculum::with_repo` already takes `SourceRoots` (MR4). `generators/deep_dive.rs` reads a file path out of a hierarchy id (`file_path`); take it from the item's node instead, since nothing may parse an id.

### MR10: UI: the system level on the breadcrumb, the canvas and Start here

Labels: `area:ui`, `wave:10`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

In a system the UI shows the repositories first: on the breadcrumb, at the top of
the Explore canvas, on Start here, in the Info panel and in the Files tab, with
the links between repositories. With one repository it looks exactly as today.

#### Acceptance criteria

- [ ] Against `getRepo.system.json` and `getHierarchy.system.json`: the breadcrumb starts with the system and a node's breadcrumb reads system, repository, area, and on down.
- [ ] The top of the Explore canvas has one container per repository holding its areas, and an edge between the two repositories with its relation count and confidence; clicking a repository drills into it and shows its areas.
- [ ] A link whose ends are in different repositories is marked as crossing; `same_type_as` has no arrow.
- [ ] The Info panel for a repository shows its README opening, entry points and "depends on" and "used by" with counts; a `same_type_as` link is in neither and appears under "shares types with".
- [ ] Start here lists each repository with its README opening and entry points.
- [ ] `lib/workspace` exports a helper that says which repository an item, an area or a file is in, from `RepoSummary.repos`.
- [ ] Against the single-repository mocks every existing unit test passes unchanged, and no hard-coded colour is added (tokens only).
- [ ] `npm run check && npm run lint && npm test` pass.

#### Subtasks

- [ ] `lib/workspace`: `CrumbLevel` `system`, `buildTrail` and `rootTrail` for a system, the repository helper. — model: claude-sonnet-5-5, effort: medium (pure functions with tests)
- [ ] Canvas: the system level in `data.ts` and `model.ts`, repositories as containers of their areas, the crossing mark on edges. — model: claude-sonnet-5-5, effort: high (the level model and folding interact)
- [ ] Start here, Info panel and Files tab sections for repositories. — model: claude-sonnet-5-5, effort: medium (components against mocks)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — UI components against a settled contract and mocks.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 10 · **Parallel with:** MR2, MR3
- **Blocked by:** MR0
- **Owns:** `ui/src/lib/workspace/`, `ui/src/features/canvas/`, `ui/src/features/start/`, `ui/src/app/Breadcrumb.svelte`, `ui/src/app/ScopeInfo.svelte`, `ui/src/app/FilesTab.svelte`

#### Context

- `docs/design/multi-repo.md`, "What the UI shows".
- `ui/src/features/canvas/README.md` describes levels, folding and the overlay hooks.
- A system is recognised by `RepoSummary.repos` being non-empty. A file's repository is the first segment of its path; nothing parses a node id.
- The Overview graph, the filters, the diff and the trace are MR11.

### MR11: UI: the system level on the Overview graph, the filters, the diff and the trace

Labels: `area:ui`, `wave:11`, `model:sonnet`, `effort:high`, `parallel-ok`

#### Outcome

In a system the Overview graph shows repositories at its top level, the category
chips and the map breadcrumb treat a repository as a scope, the diff asks which
repository to compare, and a trace marks the hop that crosses repositories.

#### Acceptance criteria

- [ ] Against the system mocks the top of the Overview graph is one node per repository with the links between them; opening a repository shows its areas, at most nine, folded as today. Areas of different repositories are never folded together.
- [ ] The map has a "repository" overlay registered through `overlay-registry.ts` that colours nodes by repository, with tokens only.
- [ ] With a repository as the scope the category chips show that repository's counts, and its crumb on the Overview graph frames that repository; with the system item they show everything.
- [ ] The diff view asks for a repository before comparing and sends it as `repo`.
- [ ] A trace hop whose ends are in different repositories is marked as crossing.
- [ ] Against the single-repository mocks every existing unit test passes unchanged.
- [ ] `npm run check && npm run lint && npm test` pass.

#### Subtasks

- [ ] The repository level of the Overview graph in `map/model.ts` and `data.ts`, and the overlay. — model: claude-opus-5-5, effort: high (map rendering and folding)
- [ ] `FilterBar.svelte` and the map's `crumbHref` in `views.ts`: level `repo` is a scope, level `system` is everything. — model: claude-sonnet-5-5, effort: medium (two small changes with tests)
- [ ] The diff picker and the trace hop mark. — model: claude-sonnet-5-5, effort: medium (small additions to two features)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** high — UI work against mocks, with one map subtask a tier up.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 11 · **Parallel with:** MR4, MR5
- **Blocked by:** MR10
- **Owns:** `ui/src/features/map/`, `ui/src/features/filters/categories/`, `ui/src/features/diff/`, `ui/src/features/trace/`, `ui/src/app/views.ts`

#### Context

- `docs/design/multi-repo.md`, "What the UI shows".
- `foldAreas` in `ui/src/features/map/model.ts` caps the top level at nine areas. In a system `RepoSummary.areas` holds five to nine for each repository, so without a repository level the areas of different repositories would be folded into one "more areas" node.
- `FilterBar.svelte` and `crumbHref` in `views.ts` treat level `repo` as "the whole graph" today. In a system that is the `system` level.
- Use the repository helper of MR10; do not read a repository out of an id.

### MR12: Gate: a system end to end

Labels: `gate`, `area:e2e`, `wave:15`, `model:opus`, `effort:high`, `serial`

#### Outcome

A system of two repositories works end to end with real graphify and no agent,
the hard requirements hold, and the cost at the agreed size is measured.

#### Acceptance criteria

- [ ] Playwright against `cairn serve` on the fixture system: the top shows two repositories and the link between them; drilling into each shows its areas; a file of each opens in the code view; a trace crosses from `cli` to `core`; a saved change in one repository refreshes the map.
- [ ] CI runs it in the `e2e (graphify, no agent)` job with graphify 0.9.128 and no agent installed.
- [ ] R1: `cairn serve <system dir>` with no graphify exits 3 and writes nothing under `.cairn/system/`.
- [ ] R2 and R3: a fake graphify that logs its arguments and environment sees only `--version`, `extract`, `update` and `merge-graphs`, no `*_API_KEY` and no `GRAPHIFY_*` other than `GRAPHIFY_OUT`; nothing is written under the scratch `HOME`'s `.graphify/`.
- [ ] R4: every operation above passes with no agent.
- [ ] Measured and recorded in PLAN.md: time to first serve and time from a save to the refreshed map, for the fixture system and for a system of the size the owner agreed (question 5 of the design note). If the save-to-refresh time is above two seconds at that size, an issue for rebuilding only the changed repository's part of the snapshot is filed.
- [ ] The existing single-repository e2e suite passes unchanged.

#### Subtasks

- [ ] The e2e specs and the CI step. — model: claude-sonnet-5-5, effort: medium (tests against a running server)
- [ ] The R1 to R4 checks with the logging fake graphify. — model: claude-opus-5-5, effort: high (gate review)
- [ ] The measurements and the PLAN.md gate entry. — model: claude-opus-5-5, effort: high (judgement on what blocks)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — a gate review across every crate the epic touched.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 15 · **Parallel with:** none
- **Blocked by:** MR8, MR9, MR10, MR11, and the owner's answer to question 5 of the design note (the size to prove)
- **Owns:** `tests/e2e/` (system specs), `.github/workflows/ci.yml` (the e2e job only), `docs/plan/PLAN.md` (status and gate results only)

#### Context

- `docs/design/multi-repo.md`, "The hard requirements" and question 5.
- Serial: it fixes integration gaps across the paths of MR2 to MR11, so none of them should be in flight.
- New e2e specs need `page.addInitScript(() => localStorage.setItem("cairn.welcome","seen"))`.

### MR13: Python and TypeScript imports across repositories

Labels: `area:graph`, `wave:16`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

In a system, a Python or TypeScript import of another member's module points at
that module, with the confidence the design note gives.

#### Acceptance criteria

- [ ] Python: an import whose external stub's id equals the `local_id` of exactly one file node in another member, where the importer's `pyproject.toml` declares that member's package, is moved to that file node, `INFERRED` 0.8; without the declaration, 0.5.
- [ ] TypeScript: an import of a package name that another member's `package.json` declares, and that the importer's `package.json` lists as a dependency, gains an edge to that member's entry file (`main`, or `src/index.ts`), `INFERRED` 0.8.
- [ ] Two members that could answer leave the import as it is.
- [ ] A new Python fixture pair exists under `fixtures/repos/system-inventory/` with its graphs; the TypeScript case uses `system-shapes`.
- [ ] graphify's own `cross_repo` edges are unchanged.
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] The Python rule and its fixture pair. — model: claude-sonnet-5-5, effort: medium (rule against a fixture)
- [ ] The TypeScript rule. — model: claude-sonnet-5-5, effort: medium (rule against a fixture)
- [ ] Check both rules against a real pair of open-source repositories and note what they miss. — model: claude-opus-5-5, effort: high (judgement on false links)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — two rules against a written table, after the Rust one showed the pattern.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 16 · **Parallel with:** MR14
- **Blocked by:** MR12
- **Owns:** `crates/cairn-graph/src/load/augment.rs`, `fixtures/repos/system-inventory/`, `fixtures/graphs/system-inventory/`, `scripts/make-fixtures.sh`

#### Context

- `docs/design/multi-repo.md`, "What graphify 0.9.128 gives" (what the stubs look like) and "Edges between repositories".
- graphify links TypeScript member calls itself; this task adds only the import.
- Read graphify's current output first: a later version may link these itself, and then Cairn adds nothing.

### MR14: Lessons from member bundles

Labels: `area:store`, `wave:16`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

A lesson a team baked and committed in one repository is shown for the same code
when that repository is a member of a system, with no agent.

#### Acceptance criteria

- [ ] The content hash of a narration is computed over each slice's path inside its repository, so a slot whose sources all lie in one member has the same hash in a system as when that member is served alone. A test computes both for a node of `notes-core`.
- [ ] On `serve`, each member's `.cairn/bundle/narrations.json` is imported into the system's database: a node-slot entry with id `X` is stored for the node whose repository is that member and whose `local_id` is `X`, and every citation's file gains the member's name, so it opens through `getSource`.
- [ ] An entry whose node does not exist in the member, or whose slot is not a node slot, is skipped and counted.
- [ ] A lesson is shown for unchanged code and marked stale for changed code, as with the system's own bundle.
- [ ] The system's own bundle wins over a member's for the same key.
- [ ] A member bundle over the existing size limit, or of a newer format, is skipped with a warning and does not stop `serve`.
- [ ] The narration cache of a single repository still hits after the change (hashes of one repository are unchanged).
- [ ] The checks in AGENTS.md pass.

#### Subtasks

- [ ] Decide and write down how the hash treats paths, checking what else in `SlotInput` differs between a member alone and in a system (`about`, facts, callers). — model: claude-opus-5-5, effort: high (cache invalidation)
- [ ] An import that maps slot ids and citation files through a lookup the caller gives. — model: claude-sonnet-5-5, effort: medium (store code with tests)
- [ ] The call at `serve`, with the lookup built from `local_id`. — model: claude-sonnet-5-5, effort: medium (plumbing with tests)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — a cached lesson shown for the wrong code is worse than none.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 16 · **Parallel with:** MR13
- **Blocked by:** MR12
- **Owns:** `crates/cairn-store/src/bundle/`, `crates/cairn-narrate/src/narration/input.rs` (the hash only), `crates/cairn-cli/src/commands/serve.rs` (the import call only)

#### Context

- `docs/design/multi-repo.md`, "Ids" (one repository and a system are different id spaces) and question 6.
- `SlotInput::content_hash` hashes each slice's file, lines and text and the slot's `about`. In a system the file is `<name>/<path>`, so without the first criterion no member entry would ever match. For a node slot the hash covers the node's own slice, label, kind, signature and doc comment; callers are facts and are not hashed, so new callers in another repository do not make a lesson stale.
- Only node slots: their ids are graphify's and `local_id` maps them. Area, step and path ids are minted by Cairn and are not mapped.
- If the first subtask finds that too few lessons survive to be worth it, say so and stop; the task can be dropped without touching the rest of the epic.
- If the owner answers question 6 with "yes", progress and notes get their own task; they are not part of this one.
