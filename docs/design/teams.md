# Team features: plans in the repository, progress by hand

Design note for [#45](https://github.com/radumarias/cairn/issues/45), milestone M4
Reach. It says how a lead gives newcomers an onboarding plan and sees how far they
got, with no server and no account, and ends with the task issues that carry it out.

Statements about the code were checked on 2026-12-11 against `main` at `591215d`;
the list is under [Facts checked](#facts-checked). The file formats and names below
were designed here, from the issue and this repository, without reading
Understand-Anything's code or files (R5).

## The owner's decision

Decided by the owner on 2026-12-11 (decision card): **files in the repository, no
server.**

| Question from #45 | Decision |
| --- | --- |
| Hosted or self-hosted | Neither. There is no Cairn server for a team to run or to sign up to. `cairn serve` stays a process on one developer's machine, bound to `127.0.0.1`. |
| Accounts | None. Nobody signs in to anything, and Cairn never learns who a person is unless they type a name into a file they export. |
| What is shared | A lead commits onboarding plans as files in the repository. Lessons are already shared the same way, through `cairn bake`. Each person's progress stays in their own checkout and leaves it only as a file they export and hand over themselves. |
| Hard requirements | R1 to R5 hold unchanged. No API key, no hosted service, no call to hosted Graphify. |

Everything below follows from that decision. Where it left a product choice open,
the choice is listed under [Open questions for the owner](#open-questions-for-the-owner)
with the default this note builds on.

## Summary

| Question | Design |
| --- | --- |
| Where a plan lives | `.cairn/plans/<name>.toml`, written by hand and committed. One file is one plan. |
| How a plan names code | By file path and symbol name, never by a graph id. Cairn resolves the names against the graph each time it loads. |
| How a plan is composed | An ordered list of entries. An entry includes a whole generated path, or is a step of the lead's own: a file or a symbol with a note, or a note alone. |
| What a plan is to the rest of Cairn | A `Path` of a new kind, `plan`. The path list, the player at `#/paths?id=...`, checkpoints, narration and progress work on it as on any path. |
| When the code moves | A name that no longer resolves is a problem on the plan, shown to the reader and reported by `cairn plan check`; the lead's note is never dropped. A learner's progress goes stale by the rule that already exists. A lead can pin a note to the code it was written for. |
| Progress export | A small JSON file the person saves from the Progress page: steps, states and content hashes. No source, no notes, no questions asked, no times. |
| Progress import | The same file read back into one's own progress, for a new clone or a new laptop. |
| Team view | A part of the Progress page that reads the exported files a lead has saved under `.cairn/team/` and shows them side by side. Nothing is merged, stored or sent. |
| `cairn bake` | Unchanged in what it writes. Plans are sources, not part of the bundle. Lessons baked for a node show on every plan step about that node. |
| Contract | One `contract` pull request: a path kind, two fields, two small types, three operations. No change to `cairn-store`. |

How a team uses it, end to end:

1. The lead runs `cairn plan new onboarding`, edits `.cairn/plans/onboarding.toml`,
   runs `cairn plan check`, and commits the file. With an agent installed the lead
   may also walk the plan once and run `cairn bake`, so the lessons come along.
2. A newcomer clones the repository and runs `cairn serve`. The plan is first on
   the Paths page. They walk it in the player; progress is kept in their own
   `.cairn/cairn.db`.
3. When asked, the newcomer opens Progress, chooses Export, reads what the file
   holds, saves it, and sends it to the lead however the team sends files.
4. The lead saves the files under `.cairn/team/` and opens the team view from
   the Progress page.

## What exists today

- **Paths.** `cairn_paths::generators::Curriculum::paths` builds Orientation, Core
  abstractions, Follow a request and one Area deep dive per area, from the graph
  alone. A path id is `orientation`, `core-abstractions`, `follow-request` or
  `area-deep-dive/<area id>`. A step id is built from what the step is about
  (`orientation/<area id>`, `core-abstractions/<node id>`, `follow-request/<node id>`,
  `area-deep-dive/<file item id>`), so progress survives a regenerated path.
- **Ids.** A graphify node id is derived from the file path and the symbol name
  (`src_store_memorystore_save` for `MemoryStore::save` in `src/store.rs`). It
  changes when the file is moved or the symbol renamed. An area id is
  `area:<its largest member>` and changes when the areas are re-cut.
- **Progress.** `cairn_paths::progress` is pure: `step_hash` digests the
  `content_hash` of each focus node of a step, `record_read` and
  `record_checkpoint` make a record, `mark_stale` returns the records whose step
  hash differs from the hash seen, and `coverage` counts nodes per area. A step
  with an unhashed focus node has no hash and never goes stale. The store keeps
  `(learner, step, state, content_hash)` with `learner` always `local`; there is
  no time column.
- **Server.** `routes/paths.rs` builds the paths once per snapshot, attaches a
  generated checkpoint to every step that has none, and serves `listPaths`,
  `getPath` and `answerCheckpoint`. `routes/progress.rs` serves `getProgress`
  (which runs `mark_stale` and stores what it finds) and `markProgress`. Both find
  a step by id across all paths.
- **UI.** `ui/src/features/paths/` has the list (`#/paths`) and the player
  (`#/paths?id=<path id>&step=<n>`), which marks a step read when it is shown.
  `ui/src/features/progress/` shows coverage per area, stale lessons and a
  Continue link; it flattens every step of every path. `ui/src/features/tour/`
  is a second player: the Tour tab of the side panel lists every path of
  `listPaths` and plays it beside the canvas. It is the first thing a newcomer
  sees, because the default persona is Learn.
- **Bundle.** `cairn bake` writes `.cairn/bundle/narrations.json`, `areas.json`
  and `domains.json`; `cairn serve` imports the narrations into the cache. An
  entry keeps its whole cache key, content hash included, and anything that holds
  an absolute path or an email address is left out (`bundle::looks_private`).
- **`.cairn/`.** `Store::open` creates it with a `.gitignore` that holds
  `cairn.db*`, so the directory itself is not ignored and `bundle/` can be
  committed. `.cairn/config.toml` is read with the `toml` crate and refuses
  unknown fields. The file watcher ignores `.cairn/`.
- **Contract.** `Progress.learner` exists and is documented as `local` "until team
  features exist". `listPaths`, `getPath`, `answerCheckpoint`, `getProgress` and
  `markProgress`, and the schemas only they use, still carry `x-unstable: true`
  in `api/openapi.yaml`, although T24 is closed.

## 1. The onboarding plan file

### Where it lives

`<repo>/.cairn/plans/<name>.toml`. One file is one plan; the file name without
`.toml` is the plan's name. A name is lower-case letters, digits and `-`, starts
with a letter or a digit and is at most 64 characters, the rule a step's `id`
follows: the name goes into every id of the plan, onto the terminal and into
exported files, and two names must not differ by case alone. Only `*.toml` files
directly in that directory are read. The directory sits beside `.cairn/bundle/` and `.cairn/config.toml`, inside
the one directory Cairn already owns, and nothing there is ignored by the
`.gitignore` Cairn writes.

TOML, not YAML: `.cairn/config.toml` already set the precedent, the `toml` crate is
already a dependency of the workspace, and YAML would add one.

A plan is written by hand. Cairn never rewrites a plan file except through
`cairn plan pin`, which changes only the `content_hash` values (see
[Notes that outlive their code](#notes-that-outlive-their-code)).

### Format

```toml
format = 1
title = "Backend onboarding"

# A step with only a note. Shown without code.
[[step]]
id = "welcome"
title = "Welcome"
note = """
This plan takes about an hour. Start with the map, then follow one request
from main to the store.
"""

# A whole generated path, in place.
[[step]]
include = "orientation"

[[step]]
include = "follow-request"

# A symbol in a file, with the lead's note.
[[step]]
id = "store-trait"
file = "src/store.rs"
symbol = "Store"
note = "Everything that persists goes through this trait. MemoryStore is the only implementation today."
content_hash = "9a3f1c0e5b7d2a48"

# A method, named through its type.
[[step]]
id = "save"
title = "Where a note is saved"
file = "src/store.rs"
symbol = "MemoryStore.save"

# A whole file.
[[step]]
id = "errors"
file = "src/error.rs"
note = "Every error a handler returns is one of these."

# The deep dive of whichever area holds this file.
[[step]]
include = "area-deep-dive"
file = "src/service.rs"
```

| Key | Where | Meaning |
| --- | --- | --- |
| `format` | top | The version of this format, `1`. Required. A file with a larger number is shown as a plan this build cannot read. |
| `title` | top | The plan's name in the list and the player. Required. |
| `[[step]]` | top | The entries, in reading order. An entry has either `include` or `id`, never both. |
| `include` | entry | A generated path to put here, whole: `orientation`, `core-abstractions`, `follow-request` or `area-deep-dive`. In a system of repositories, `<repo>/<generator>` (`core/core-abstractions`) names that repository's path; see [A system of repositories](#a-system-of-repositories). |
| `file` | entry | With `include = "area-deep-dive"`: a file inside the area meant. In a step of the lead's own: the file the step shows. Relative to the repository root, with `/`. |
| `id` | own step | The step's name inside this plan: lower-case letters, digits and `-`, unique in the file. Required. |
| `title` | own step | The step's heading. Required for a step with no `file`; otherwise it defaults to the symbol's label or the file path. |
| `symbol` | own step | A symbol inside `file`, as written in the source; nested names joined with `.` (`MemoryStore.save`). `::` is read as `.`. |
| `note` | own step | The lead's words for this step, as plain text. |
| `content_hash` | own step | The hash of the step's code when the note was last confirmed. Written by `cairn plan pin`, never by hand. |

An own step needs `file` or `note`. `symbol` needs `file`. Unknown keys are
refused, as in `.cairn/config.toml`, so a misspelt key is an error and not a
silently ignored line. Limits: 64 plan files, 256 KiB a file, 200 entries a plan,
120 characters a title, 4,000 characters a note.

Deliberately not in format 1, all of which can be added later without breaking a
file: a plan summary (the first step can be a note), section headings (a note-only
step reads as one), trimming an included path to some of its steps, notes on the
steps of an included path, reading-time overrides, questions written by the lead
(a question must be gradable from the graph), and line ranges (they move with
every edit).

### A system of repositories

In a system ([multi-repo](multi-repo.md)) a generated path of a repository has
the id `<repo>/<id it has alone>` (`generators::in_repo_id`), and its Orientation
over all of them is `orientation`. A plan names them so:

- `include = "<repo>/<generator>"`, with `<repo>` a member's declared name:
  `core/core-abstractions`, `cli/follow-request`, `core/orientation`. It is
  resolved with `in_repo_id`, so it is the id of the path the generator gave.
- A bare `orientation` is the system's Orientation. A bare `core-abstractions`
  or `follow-request` is the path of the one repository that has it. Where more
  than one repository has it, the name is ambiguous: the entry is a
  `target_missing` problem that lists the qualified names to choose from, and
  `cairn plan check` reports it.
- `area-deep-dive` takes no repository: the `file` (written as the system names
  files, `<repo>/<path>`) picks the area and so the repository. A qualified
  `<repo>/area-deep-dive` is accepted and is a `target_missing` problem when the
  file lies in another repository.
- With one repository nothing changes: ids have no prefix, and a qualified
  `include` is a `target_missing` problem ("this is one repository, not a
  system").
- `cairn plan new` writes an `include` for each Orientation, Core abstractions
  and Follow a request path, qualified as the system names it (a repository's own Orientation is left out: the system's covers it).

The format version stays `1`: a file that was valid is read as before.

### Names that survive a change of the code

A plan must still mean the same thing after a refactor, and after a newcomer
clones a newer commit than the lead wrote it for. So a plan never holds a graph
id. It holds the names a person would use:

- **A generated path** is named by its generator. `orientation`,
  `core-abstractions` and `follow-request` are the generators' fixed ids
  (`ORIENTATION_ID`, `CORE_ABSTRACTIONS_ID`, `FOLLOW_REQUEST_ID`). An area id is
  not stable, so a deep dive is named by a file inside the area: Cairn takes the
  area that holds a node of that file now (`Areas::area_of`) and includes its
  deep dive. The file only picks the area. A deep dive walks at most twelve
  files of its area and may leave the named one out; `cairn plan check` remarks
  on that without failing, and a lead who wants the file shown for certain adds
  a step for it.
- **A file** is named by its path. It must be a file that a node of the graph
  names; Cairn never opens a path because a plan says so (see [Plan files are untrusted input](#plan-files-are-untrusted-input)).
- **A symbol** is named by its label inside that file. Labels are graphify's own
  and are read through the hierarchy, so this works for every language graphify
  extracts, enriched by Cairn or not. A label is compared through
  `cairn_enrich::match_keys`, the one place that already normalises graphify's
  labels, exactly and with case: it drops generic arguments, a trailing argument
  list, a leading `impl`, a trailing `!` and path qualifiers, so `.save()` reads
  as `save`, `NoteService<S>` as `NoteService`, and an `impl Display for
  NotesError` answers to `NotesError`. Plans add no second rule.

  A name with several parts matches a node whose label is the last part and
  whose enclosing symbols, nearest first, carry the parts before it. A node
  whose whole chain, from the file down, is the name wins over nodes that only
  end in it: where a file has a top-level `Circle` and a variant `Shape.Circle`,
  `Circle` means the top-level one. With no such node, several matches are an
  ambiguity: `save` alone in `src/store.rs` matches `Store.save` and
  `MemoryStore.save`; `MemoryStore.save` matches one.

  Nodes that carry the very same chain of names are one symbol to the plan, not
  an ambiguity. graphify gives a Rust type and a generic `impl` block of it a
  node each: in `src/service.rs` the struct is `NoteService` and its `impl` is
  `NoteService<S>`, which holds `.create()`. So `NoteService.create` resolves
  through the `impl`, and `NoteService` means the struct and the `impl`
  together.

A rename or a move still breaks a name; nothing short of following git history
would not. What the design guarantees is that the break is seen, by the reader
and by the lead, and that it costs one line in the plan file to repair.

### How a plan becomes a path

`cairn_paths::plans` (a new module) turns one plan file and the `Curriculum` the
generated paths came from (the graph, the hierarchy, the areas, the enriched
nodes and the line count of each file a node names) into one `Path` of kind
`plan`. It reads nothing itself apart from one function that lists and reads
the plan directory.

| Entry | Becomes |
| --- | --- |
| `include` | The steps of that generated path, unchanged, ids included. |
| own step with `file` and `symbol` | A step whose `focus` is the resolved node (or nodes, for a type and its `impl`), by line, and whose `source` runs from the first line to the last of those nodes and everything nested in them in the same file, as Core abstractions shows a symbol. The narration slot is the first focus node's. |
| own step with `file` only | A step whose `source` is the whole file and whose `focus` is the file node alone. Where graphify gives the file no node of its own (a manifest such as `Cargo.toml`), the focus is the nodes the graph has in that file that are nested in no other node of it, by line, and the slot is the step's own. |
| own step with no `file` | A step with empty `focus`, `source` `null`, the slot `{kind: step, id: <step id>}` and a reading time from the length of the note. |

A step without code is one whose `source` is `null` **and** whose `focus` is
empty. Neither alone says it: a generated step whose focus nodes have no span
has focus and a `null` source (the steps of `fixtures/api/listPaths.json` are
written that way), and the player shows the first focus node's lines for it.

A file step does not take the deep dive's focus (the file node and its most
depended-on symbols). `step_hash` digests the ids in focus as well as their
hashes, and which symbols are most depended-on changes with edits elsewhere; a
pin on a file would then go out of date without the file changing. The file
node's hash covers the whole file, so the file node alone is the right focus.

The widening of a symbol's `source` is `unit_source` in `core_abstractions.rs`,
which TM1 makes visible inside the crate and calls; it is not copied. A step of
the lead's own carries `note`. A step with code gets a
checkpoint like any other step, where the graph has a question to ask about it,
because the server attaches one to every step that has none.

Ids:

- The plan's `PathId` is `plan:<name>`, and an own step's `StepId` is
  `plan:<name>/<id>`. The `id` in the file is what keeps a step's progress when
  the lead reorders the plan, rewrites a title or repairs a `symbol`. Renaming
  the file renames the plan and starts its own steps over.
- An included step keeps the id its generator gave it. Progress is keyed by step
  alone, so a step read in Orientation is read in the plan and the other way
  round. A step id therefore names one step that can stand in a generated path
  and in a plan; within one path it still appears once. Where two entries of a
  plan yield the same step, the first stays.
- Ids stay opaque to every client. Only the server builds them.

### Validation and staleness

Three different things can go out of date. Each has its own mechanism, and the
second and third reuse `cairn_paths::progress` as it is.

**1. A name in the plan no longer resolves.** Checked each time the plan is
composed, so against the code being served. The plan is always shown; what could
not be resolved becomes a `PlanProblem` on the path:

| What happened | Kind | What the reader gets |
| --- | --- | --- |
| The file is not valid TOML, has an unknown key, a repeated or malformed `id`, or breaks a limit | `unreadable` | The plan is listed with no steps and the message: a line number and one of a fixed list of reasons that Cairn words itself. |
| `format` is newer than this build reads | `unreadable` | The same, saying a newer Cairn is needed. |
| The file's name breaks the rule for a plan's name | `unreadable` | A plan with no steps under a placeholder id, with a message that states the rule and does not repeat the name. |
| There are more than 64 plan files | `unreadable` | The first 64 by name are read. One more plan with no steps, under a placeholder id, says how many files were not read. |
| The plan directory holds more than 1,000 entries, or is a link | `unreadable` | Nothing in it is read. One plan with no steps, under a placeholder id, says why. |
| `include` names no path Cairn generated (no entry point, so no Follow a request; the file of a deep dive is not in the graph, has no node, or lies in an area with no deep dive) | `target_missing` | Nothing is included for that entry; the message says which. |
| `file` is named by no node of the graph | `target_missing` | The step is kept with its title and note and no code. |
| `symbol` is not in the file, or is ambiguous | `target_missing` | The step is kept and shows the whole file. An ambiguous name lists the candidates with their lines. |

The rule behind the table: the lead's words always reach the reader; only the code
beside them degrades.

A placeholder id is `plan:_<n>`, with `n` counting such plans from 1 in the order
of the file names. `_` cannot be in a plan's name, so a placeholder never
collides with a plan and two of them never share an id.

A problem's message may quote the plan (the `symbol` that was not found) and the
graph (the candidates of an ambiguous name); both come from the repository. The
UI shows a message as text. On the terminal, `cairn plan check`, `serve` and
`bake` escape every character outside printable ASCII in whatever they print
from a plan file, its name included, and from the graph.

**2. A learner read a step and its code changed.** Nothing new. A plan step is a
`Step` with `focus` nodes, the plan is among the paths `mark_stale` and `coverage`
receive, and the record goes `stale` when `step_hash` differs from the hash seen.
A step that degraded from a symbol to its file has another focus, so another hash,
and goes stale too, which is right: what the learner read is no longer what the
step shows. A note-only step has no hash and never goes stale.

One case is left out on purpose. When a step's file is gone from the graph the
step has no code and so no hash, and `mark_stale` leaves a record alone when
there is nothing to compare; a learner who read the step keeps `read` or
`passed`, here, on Import and in the team view. What tells the reader and the
lead is the plan's problem, which stands beside "k of n read" on the plan's row
and on the team view. Marking such a record stale would need a rule in
`cairn_paths::progress` for a hash that is known to be missing rather than
unknown, which is part of the change listed under "Not proposed". The mirror
case is left out with it: a step read while it had no code (its file did not
resolve, or it was a note alone) keeps `read` after the lead gives it code under
the same `id`, because a record with no hash is never compared. A lead who turns
a note into a code step gives it a new `id`.

**3. A note was written for code that has since changed.** <a id="notes-that-outlive-their-code"></a>
The same idea as progress, applied to the lead: `content_hash` in the plan file is
the `step_hash` of the step when the lead last confirmed the note, exactly the
value `Progress.content_hash` holds for a learner. When the step has a hash now
and it differs, the path carries a `note_outdated` problem for the step and the
reader sees "this note was written for an earlier version of this code". A step
with no `content_hash` is never reported; pinning is optional. A step with a
`target_missing` problem is not reported as outdated as well: its hash is the
hash of what it fell back to, and one notice says enough.

`cairn plan pin` is how a lead says "I have read this note against the code as
it is now", so it must not say that for notes the lead did not read:

- `cairn plan pin <plan>` pins the steps that have a note and no `content_hash`
  yet. It leaves a pinned step alone, an outdated one included, and lists the
  outdated ones.
- `cairn plan pin <plan> <step id>...` pins those steps, outdated or not. This
  is how one note is confirmed after it was read again.
- `cairn plan pin <plan> --all` pins every step with a note.

In each form a step is pinned only if it has a hash and its target resolved; a
step with a `target_missing` problem is skipped and named.

`cairn plan check` prints every problem as `<file>:<line>: <message>`. It exits 1
when a plan is unreadable or a target is missing, so a team can run it in CI and
learn of a broken plan in the pull request that broke it. An outdated note is
printed as a warning and fails the command only with `--strict`. For a missing
symbol or file it also looks for the same symbol name elsewhere in the graph and
prints what it finds as a suggestion.

Limits worth knowing:

- **A hash covers the focus nodes, not every line a step shows.** This is how
  `step_hash` works for every path today, and plans inherit it. A file step is
  exact: the file node's hash is the file's. A symbol step watches the lines of
  the named symbol itself. For `symbol = "MemoryStore"` those are the struct's
  lines; its methods, which the step also shows, are nodes of their own in
  `impl` blocks, and an edit to one changes neither a learner's record nor a
  pin. A lead who wants a method watched names the method. (For `NoteService`
  the `impl` is a node, so its methods are covered.) Making a step's hash cover
  the lines it shows is a change to `cairn_paths::progress` for every path,
  Core abstractions included, and would turn every stored record stale once; it
  is put to the owner under "Not proposed", not designed here.
- **An included deep-dive step can go stale without its file changing.** Its
  focus is the file node and up to three symbols picked by rank, `step_hash`
  digests the ids in focus, and a change elsewhere can change the pick. That is
  today's behaviour of Area deep dive; a plan that includes one inherits it,
  and the team view counts it as "changed since". It belongs to the same change
  as the limit above.
- Staleness needs `content_hash`, which only enrichment fills. In a language Cairn
  does not enrich, a plan resolves and plays, but nothing goes stale and nothing
  can be pinned; `cairn plan pin` says so.
- A hash is compared across machines here (a lead's pin against a newcomer's
  checkout; an exported record against a lead's checkout), as the bundle already
  does for narrations. The gate found on 2026-12-11 (graphify 0.9.128) that
  `cairn-enrich` hashed the bytes of a span's lines, so a `git clone -c
  core.autocrlf=true` of an LF commit saw every pin as outdated and `--strict`
  exited 1. Since [#187](https://github.com/radumarias/cairn/issues/187)
  enrichment reads each CRLF in a source file as LF before it parses, slices
  and hashes it, so both checkouts give the same `content_hash`, signature and
  doc; the experiment now exits 0. A file with LF endings only reads as
  before, so nothing stored for one changes. Where a file has CRLF endings (a
  CRLF checkout, or CRLF committed), pins and progress stored by an earlier
  build read as outdated once, until pinned or read again; so does a lesson
  baked for a node whose doc or signature spans lines (narration hashes those
  with the source, whose lines it already read without `\r`). The plan file
  itself reads the same with either ending, and `cairn plan pin` keeps CRLF in
  a file whose every line ends in CRLF.
- Generated paths, and so included steps, are the same on two machines only for
  the same commit and a graphify version that writes the same ids. A team should
  stay inside one supported graphify range, which R1 already asks.

### Plan files are untrusted input

A plan arrives with a cloned repository, which may be a stranger's. So:

- Parsing is strict and bounded (the limits above). An error is a line number
  and a reason from a fixed list ("unknown key", "`id` is used twice", ...). It
  never carries text from the file, neither a key nor a value, so the parser's
  own message is not passed on. `Config::parse` is not the model here: it names
  the line but forwards the `toml` crate's message, which can quote a value.
- `file` is normalised like every file path of the API and must be a file that a
  node of the graph names, which is narrower than what `getSource` serves (it
  also serves files only the manifest names). A plan cannot make Cairn read or
  show any other file, and the length of every file a plan can show is already
  counted by `Curriculum::with_repo`.
- `title` and `note` are plain text. The UI renders them as text with line breaks:
  no HTML, no Markdown, no active links.
- `.cairn`, `.cairn/plans` and each plan file must be a real directory and real
  files inside the repository. A symbolic link at any of the three levels is
  not followed, for reading (`serve`, `plan check`) and for writing (`plan new`,
  `plan pin`): the directory then gives one `unreadable` placeholder plan, the
  file is an `unreadable` plan, and the two writing commands refuse. The same
  rule holds for `.cairn/team` (section 4).
- `cairn plan check` warns when a note holds an absolute path or an email address
  (`bundle::looks_private`), since the file is about to be committed.

## 2. How `cairn` loads and shows a plan

### Server

- `routes/paths.rs` composes the plans after the generated paths and puts them
  **first** in what it keeps, in the order of their file names. `listPaths`
  returns them first, so the lead's plan is the first suggestion; `getPath`,
  `answerCheckpoint`, `getProgress`, `markProgress` and the narration routes need
  no change, because they look a step up across everything kept.
- Paths are cached per snapshot today. The watcher ignores `.cairn/`, so an edit
  to a plan file makes no new snapshot. The cache therefore also keys on a
  fingerprint of the plan directory. Sizes and modification times are not
  enough, since an edit can keep the size and land in the same tick of the
  clock, so it hashes bytes; and since it runs on every request that needs the
  paths, it is bounded by the same limits as composing: the first 64 plan files
  by name and the count of the rest; for each, its name and a hash of its bytes
  when it is a regular file of at most 256 KiB, else its name and size only. A
  directory with more than 1,000 entries is not listed further. Composing, the
  expensive part, runs only when the fingerprint changed. A lead who
  edits a plan sees it on the next page load; no event is pushed in this version.
- A step with no `source` and empty `focus` is never sent to an agent:
  `generateNarration` for its slot answers `narration: null` without a call.
- `cairn serve` prints one line per plan with a problem when it starts (the line
  is the CLI's, TM3).

### UI

- **Paths page (`#/paths`).** Two groups: "From your team" with the plans, then
  "Generated" with the rest. A plan's row shows its title, "Plan", the number of
  steps, the time and "k of n read", as a path's row does. A plan with problems
  adds a line such as "2 steps point at code that was not found", and the
  message of every problem that belongs to no step (an `include` that found
  nothing). A plan with no steps is listed, not linked, with its message.
- **Player (`#/paths?id=plan:<name>&step=<n>`).** The URL scheme, `pathHref` and
  the keys are unchanged. A step with a `note` shows it in a block headed "From
  your team", above the lesson slot. A problem for the step shown is a notice
  under the heading; a problem that belongs to no step is a notice above the
  step list, on every step. A step whose `source` is `null` and whose `focus`
  is empty shows the note alone, asks for no source and no narration, and is
  drawn in the step list without a number, so a lead can use one to open a part
  of the plan. Every other step is shown as today, a generated step with focus
  nodes and no `source` of its own included.
- **Tour tab.** The side panel's Tour tab lists the same paths and is where a
  newcomer in the default Learn persona meets them first, so it gets the same
  treatment as the player: plans first, the note above the step's text, the
  problem notices, a note-only step shown as its note, and a plan with no steps
  listed with its message and not started. It labels the hops of Follow a
  request, and marks the weakest, only for a path of that kind. A plan is not
  one chain of calls, so in a plan it labels none and asks for none; an included
  Follow a request step still says in its title when it was reached over an
  inferred call.
- **Start here.** When there is a plan with steps, a line with the title of the
  first such plan and a Start (or Continue) link, above the areas. A plan with
  no steps is never linked.
- **Progress page.** A step that stands in a plan and in a generated path is
  listed once. Continue follows the order of `listPaths`, so it leads into the
  plan first.

### CLI

`cairn plan` is a new command with three subcommands. Like every command but
`doctor`, it needs graphify (R1): a plan can only be checked against a graph.
The repository is given with `--repo <path>` (default `.`), not as a last
argument as in `serve`, because `pin` ends in a list of step ids.

| Command | Does |
| --- | --- |
| `cairn plan new <name> [--repo <path>]` | Refuses a name that breaks the rule for a plan's name, before it builds any path from it. Writes `.cairn/plans/<name>.toml` with an `include` for each of Orientation, Core abstractions and Follow a request that this repository's graph generates (a library with no entry point has no Follow a request), and a commented example of every other kind of entry. Refuses to overwrite. |
| `cairn plan check [--repo <path>]` | Loads the graph, composes every plan and prints the problems. Exit 0 when none, 1 when a plan is unreadable or a target is missing; `--strict` also fails on an outdated note. |
| `cairn plan pin <plan> [<step id>...] [--all] [--repo <path>]` | Writes the current hash into `content_hash`: of the steps named; with none named, of the steps that have a note and no pin yet; with `--all`, of every step with a note. Only a step with a hash and a resolved target is pinned, and the steps skipped are named. Comments and layout are kept (`toml_edit`, MIT or Apache-2.0). |

## 3. Progress export and import

### The file

Progress leaves a checkout only when its owner exports it. The export is one JSON
document, saved by the browser as `cairn-progress-<name>.json`:

```json
{
  "schema_version": 1,
  "learner": "Ana",
  "exported_on": "2026-12-11",
  "progress": [
    { "learner": "local", "step": "orientation/area:mod:src", "state": "read", "content_hash": "f910ce1acb41936c" },
    { "learner": "local", "step": "plan:onboarding/store-trait", "state": "passed", "content_hash": "9a3f1c0e5b7d2a48" },
    { "learner": "local", "step": "plan:onboarding/welcome", "state": "read", "content_hash": null }
  ]
}
```

`progress` holds the `Progress` records as the store keeps them, after
`mark_stale` has run, sorted by step. A document the API writes is versioned
with `schema_version`, as `GraphExport` is; a file under `.cairn/` that a person
or `bake` writes uses `format`, as the bundle does.

### What it contains, and what it does not

| In the file | Why |
| --- | --- |
| `learner`: whatever the person typed in the export dialog; may be empty | So a lead can tell two files apart. Cairn never reads a name from git, the operating system or an agent. The browser remembers the last name typed. |
| `exported_on`: the date in UTC, without a time of day | So a lead knows how old a file is. Near midnight it can be a day off the person's own calendar; the dialog says "UTC". |
| For each step opened: its id, its state and the hash of the code seen | The progress itself. A step id holds names from the repository: a file path, a symbol's graph id, or a plan step's `id`. |

| Not in the file | |
| --- | --- |
| Wrong answers, unless asked for | By default a `failed` step is written as `read`. A checkbox, off by default, keeps `failed`, for someone moving their own progress to another machine. |
| When a step was read, how long it took, how often | Cairn does not record any of it. |
| Source code, lessons, the person's notes, questions asked through Ask, settings, the agent in use | None of it is progress. |
| Absolute paths, the machine's or the account's name | A record whose step id holds an absolute path is left out, as `bake` leaves out such a narration. |

The export dialog shows the counts and the exact JSON before anything is saved,
with the sentence "This is everything in the file." The file is made on request
and handed to the browser; Cairn never writes it into the repository, so it
cannot be committed by accident. A person who shares it outside the team shares
file and symbol names of the repository, and the dialog says so.

### Import

Import reads the same file into the reader's **own** progress. It is for a new
clone or a new machine, not for a lead reading a newcomer's file (that is the
team view, which merges nothing). The merge has no undo, so the page first shows
whose file it is (the name typed in, the date, the number of records) and asks;
a lead who picked a newcomer's file by mistake stops there. A record in a file may be `stale` because the
code moved on the machine that wrote it, which says nothing about the code here.
So a record from a file is judged by its hash alone: it is *current* when its
hash equals the step's hash now, and a current record that arrives as `stale`
counts as `read`. Where there is nothing to compare, because the record has no
hash or the step has none now, the record is current unless it arrived `stale`,
which is `mark_stale`'s own rule. A local record is current when its state is
not `stale` after `mark_stale` has run, which Import does first. For each record whose step exists in the paths
being served:

1. No local record: the incoming one is stored, as `stale` when it is not
   current.
2. One is current and the other is not: the current one stays or is stored.
3. Both are current: a record with a hash beats one without, so a step that can
   go stale here keeps that; between records alike in that, `passed` beats
   `failed` beats `read`, and equal states keep the local record.
4. Neither is current: the local record stays.

An export is at most 4 MiB, for Import and for the team view alike; Import sets
that as the limit of its request body, because the server's default is lower.
A record for a step that is in no path now is not stored and is counted as
`unknown`. The answer says how many records were added, updated, kept and
unknown. Importing the same file twice changes nothing the second time. Every
stored record has `learner` `local`: the store never holds anyone else's
progress.

## 4. The team view

A lead saves the files handed back under `<repo>/.cairn/team/`. The team view
is part of the Progress page (`#/progress?view=team`, behind a link there, so the
navigation gains nothing). It is not a view of its own: the app builds its views
from `routes` in `ui/src/lib/routes.ts`, every one of which is in the toolbar or
its More menu, and `hiddenRoutes` is no longer read. The page asks the server
for `getTeam`, which reads every `*.json` there (at most 200 files) and answers,
for each file that is a progress export:

- the file name, the `learner` typed into it and `exported_on`;
- a `ProgressReport`, the type the Progress page already reads: the records for
  steps this checkout has, each judged against the code being served by its hash
  alone, as Import judges a record (`stale` when the hash differs, `read` when a
  record that arrived `stale` matches), and coverage per area. Nothing is
  written;
- how many records were for steps this checkout does not have.

A file that is not a progress export is listed with the reason. The answer also
says how many files beyond the 200th were not read, and, when the directory as a
whole cannot be used, why; the page shows both above the table and does not
then tell the lead to save files there. The page shows
one row per file and one column per plan and generated path ("7 of 12, 1 changed
since"), and under a plan's heading its problems in this checkout; choosing a plan shows its steps against the people, which is where a
lead sees the step a whole group stopped at.

Properties:

- **Nothing is merged or stored.** The files are read on each request. The lead's
  own progress is untouched. Removing a person is deleting a file.
- **Nothing leaves the machine.** The view is served by the lead's own
  `cairn serve`, on `127.0.0.1` behind the token, like every other page.
- **Kept out of git by default, before the first file arrives.** When
  `cairn serve` starts, it makes `.cairn/team/` if it is missing and writes a
  `.gitignore` into it that ignores everything in the directory, itself
  included, unless one is there. `getTeam` does the same before it reads, in
  case the directory was made anew while the server ran. So in any checkout
  where `cairn serve` has run once, a file saved there is ignored whether or not
  the team view was ever opened. Cairn changes no other `.gitignore`: the one
  `Store::open` writes into `.cairn/`, which a team may have committed, stays
  as it is. A team that wants the files in the repository replaces that one
  file in `.cairn/team/` with its own (an empty one will do); Cairn never
  overwrites a `.gitignore` that exists. A lead who makes the directory by hand
  in a checkout where `cairn serve` never ran is told by the README to start
  Cairn before committing.
- **Never through a link.** A cloned repository could carry `.cairn/team` as a
  symbolic link to somewhere else. Cairn neither writes the `.gitignore` nor
  reads a file when `.cairn` or `.cairn/team` is a link or resolves outside the
  repository root; the team view then says the directory is not usable.
  (`Store::open` creates `.cairn/` without that check today; that is noted for
  the owner, not changed here.)
- **"Changed since" means against this checkout.** A newcomer on another branch
  or an older commit shows more steps as changed. The page says what it compared
  with.
- **One row per file.** Two files with the same name typed in are two rows, each
  with its file name. Nothing is guessed about who is who.

## 5. `cairn bake` and the bundle

| | `.cairn/plans/` | `.cairn/bundle/` | `.cairn/team/` | exported progress |
| --- | --- | --- | --- | --- |
| Written by | the lead, by hand | `cairn bake` | the lead, saving files | the browser, on request |
| Committed | yes | yes | no, by default | never written into the repository |
| Read by | `serve`, `plan`, `bake` | `serve` | the team view | Import, the team view |

- **Plans are not part of the bundle.** The bundle is output that `bake` may
  replace; a plan is a source. `bake` never writes, moves or rewrites a plan
  file, and `bundle::import` never reads one.
- **Baked lessons reach plan steps with no extra work.** A plan step about a
  symbol uses that node's narration slot, the same slot a generated step
  about the node uses, so a lesson baked for the node shows on the plan step, and
  shows stale when the code changed, by the cache key the bundle already keeps.
- **`bake` reports on plans.** After writing the bundle it composes the plans and
  prints one line: how many plans, how many with problems, and to run
  `cairn plan check`. It still exits 0; a broken plan is not a failed bake.
- **Progress is never baked.** `bake` does not read the progress table and the
  bundle has no place for it.
- **Later: lessons for a whole plan.** Today `bake` exports what the cache
  holds, so a lead gets lessons into the bundle by walking the plan with an
  agent. `cairn bake --narrate-plans` would ask the local agent for the missing
  lesson of every plan step first, so a newcomer with no agent reads a complete
  plan. The calls count against the limits of the lead's agent subscription, so
  it is a flag and a later task (TM8).

## Contract changes

One pull request labelled `contract`, reviewed at tier T4, before any other task
here (TM0). It changes `crates/cairn-core`, `api/openapi.yaml`, `fixtures/api/`
and the generated `ui/src/api/schema.d.ts` together, and sets each new field to
its empty value wherever a `Path` or a `Step` is written out in full (rule 4 of
"Changing the contract").

| Change | Shape | Empty value |
| --- | --- | --- |
| `PathKind` gains `plan` | A path composed from a plan file. | |
| `Step.note` | `string` or `null`: the lead's words for the step, plain text. | `null` |
| `Path.problems` | A list of `PlanProblem`. | `[]` |
| `PlanProblem` (new) | `kind` (`unreadable`, `target_missing`, `note_outdated`), `step` (a `StepId`, or `null` when the problem is the plan's), `message` (plain text for the reader). | |
| `ProgressExport` (new) | `schema_version`, `learner`, `exported_on`, `progress` (a list of `Progress`). | |
| `exportProgress` | `POST /api/progress/export`, body `{learner, wrong_answers}`, answers a `ProgressExport`. Changes nothing. | |
| `importProgress` | `POST /api/progress/import`, body a `ProgressExport`, answers `{added, updated, kept, unknown}`. A body that is not an export of a known `schema_version` gets `400` `invalid_request`. | |
| `getTeam` | `GET /api/team`, answers `{members, unreadable, not_read, message}`; a member is `{file, learner, exported_on, report, unknown}` with `report` a `ProgressReport`; an unreadable file is `{file, message}`; `not_read` counts the files past the 200th; the top `message` is `null`, or says why the directory as a whole cannot be used (it is a link). A directory with no file gives two empty lists, `0` and `null`. | |

Notes for the pull request:

- The three kinds of `PlanProblem` are what a client acts on: a plan it cannot
  show, a step shown without its code, a note to read with care. The finer
  reasons live in `cairn-paths` and reach the reader through `message`, so a new
  reason needs no contract change.
- "Unique across all paths" is said of a step id in three places: on `Step.id`
  in `learning.rs`, on `StepId` in `id.rs`, and in the `StepId` schema of the
  spec. All three become "names one step; the same step can stand in a
  generated path and in a plan", so nobody keys every step of every path by id
  and expects no repeat.
- ARCHITECTURE.md has the decision "An export is for other tools. Cairn has no
  code path that loads one.", made for `exportGraph` and tied to R1. It stays
  true of the graph and is no longer true of every export: TM0 rewords the row
  to "A graph export is for other tools...", since a progress export is read
  back by Import and by the team view. R1 is untouched; no graph is loaded from
  an export.
- `Progress.learner` stays. In the store and in an export's records it is
  `local`; in a team view's reports it is the name typed into that file.
- `ProgressExport` goes in `cairn-core`, because the server writes it and reads
  it back. The request and answer bodies of the three operations stay where the
  bodies of `getProgress` are today, in the server, with their schemas in the
  spec and a fixture each.
- **Everything added is `x-unstable: true` for now.** `Path`, `Step`, `Progress`,
  `ProgressState`, `StepId` and `ProgressReport` still carry the marker on
  `main`, and the contract test `unstable_marker_is_consistent` refuses a
  settled operation that uses a sketched schema, and a settled schema with no
  type in `cairn-core`. So the three operations, tagged `team`, and every schema
  added here carry the marker, like the M2 progress operations they extend.
  Until its task merges, the server answers a new operation with `404`.
  Promoting them is one step with promoting the M2 operations, which T24 was to
  do and which is still open; that step also decides whether the bodies move
  into `cairn-core`. It is not TM0's job, and nothing in this epic waits for it.
- No new field holds a credential or the address of a service; `learner`, `note`,
  `problems`, `file`, `exported_on`, `wrong_answers`, `members`, `unreadable`,
  `not_read`, `message` and `unknown` pass the `no_secrets` guard as it stands.
- No error code is added, and `cairn-store` does not change: no migration, no new
  table.

### Decisions to record in ARCHITECTURE.md

This task owns only this note, so TM0 adds the rows below as "Decisions for
teams", adds `plans` to `cairn-paths`, `team` to `cairn-server`'s routes and
`plan` to `cairn-cli`'s commands in the module tree, and rewrites "Storage and
sharing" to name `.cairn/plans/` and `.cairn/team/`.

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

## The hard requirements

| | How the design keeps it |
| --- | --- |
| R1 | A plan is only ever resolved against the graph the local graphify wrote. `cairn plan` needs graphify like every command but `doctor`. Nothing here reads a graph from a file a teammate sent. |
| R2 | Nothing calls a hosted service. The only files exchanged are ones people commit or hand over themselves. |
| R3 | No key and no account. An export holds no credential, and the `no_secrets` guard covers the new fields. `--narrate-plans` (TM8) goes through `cairn-agent` like every other call. |
| R4 | Plans, notes, checkpoints on plan steps, staleness, export, import and the team view all work with no agent. Only the lesson text beside a step needs one, and a baked bundle supplies it. |
| R5 | The plan file, the export file and the team view were designed here from the issue and this repository. |

## Out of scope

- **Accounts, sign-in, roles.** There is no "lead" to the software: whoever can
  commit to the repository can write a plan, and whoever holds the files can open
  the team view.
- **Sync and anything hosted.** No server to run, no relay, no shared database, no
  background upload, no "send to my lead" button. A person moves a file.
- **An editor for plans in the UI.** Format 1 is written by hand with
  `cairn plan new` and `cairn plan check`. See open question 4.
- **Assigning a plan to a person, due dates, reminders, completion certificates.**
- **Merging two people's progress, or a history of one person's progress over
  time.** The team view shows the files as they are.
- **Plans across several repositories.** A plan belongs to the repository it is
  committed to. What a system of repositories (T43) does with its members' plans
  is for that epic.
- **Markdown, images and active links in notes.**

## Open questions for the owner

**Answered on 2026-12-12.** The owner asked Claude to decide, and every default below was taken.

Each has the default this note is written to. None blocks TM0; changing an answer
later changes one task, named beside it.

1. **Wrong answers in an exported file.** Default: left out (a failed checkpoint
   is exported as read), with a checkbox to include them, off by default. The
   other choice is to always include them, which tells a lead where the plan is
   hard but makes the file a test result. (TM4, TM6)
2. **Handed-back files and git.** Default: `.cairn/team/` is ignored by git
   unless the team replaces the `.gitignore` Cairn wrote inside it. The other choice is to
   leave it to each team's own `.gitignore`, which makes it easy to push
   colleagues' progress to a remote by accident. (TM4)
3. **Notes as plain text.** Default: plain text with line breaks; no Markdown and
   no active links, because a plan file comes with a cloned repository. A lead
   will want to link the team's wiki; allowing `https` links that open in a new
   tab would be a small, separate change once the owner wants it. (TM5, TM9)
4. **Plans are written by hand.** Default: yes for this round, with `plan new`
   and `plan check` as the tooling. A "copy as plan step" button on a node's page
   would be the first step towards authoring in the UI and is not proposed yet.

## Tasks

Proposed issues, in the format of `.github/ISSUE_TEMPLATE/task.md`. They are not
created yet; TM0 to TM9 are placeholders until the owner creates them. The
numbers are names, not an order: the table gives the order. Waves
continue from T45 (wave 10): a task is in the wave after its latest blocker. The
labels `wave:11` to `wave:15` do not exist yet. Each task gets a row in PLAN.md's
task table when it is created, and the "Team features" row of PLAN.md's open
decisions is then answered by this note.

Tasks that can be open at the same time own different paths. Tasks of other epics
(packaging P1 to P7, several repositories MR0 to MR14) also edit
`crates/cairn-cli/src/main.rs`, `README.md`, `ARCHITECTURE.md` and the contract;
whoever creates these issues orders them against those that are open then. TM0
and MR0 both change the contract and merge one after the other, in either order.

```mermaid
flowchart LR
  TM0[TM0 contract] --> TM1[TM1 plans module]
  TM0 --> TM4[TM4 export, import, team API]
  TM0 --> TM5[TM5 UI: plans]
  TM0 --> TM6[TM6 UI: export, import, team view]
  TM0 --> TM9[TM9 UI: plans in the Tour tab]
  TM1 --> TM2[TM2 server: plans]
  TM1 --> TM3[TM3 CLI: cairn plan]
  TM2 --> TM7[TM7 gate]
  TM3 --> TM7
  TM4 --> TM7
  TM5 --> TM7
  TM6 --> TM7
  TM9 --> TM7
  TM7 --> TM8[TM8 bake: lessons for a plan]
```

| Task | Wave | Blocked by | Parallel with |
| --- | --- | --- | --- |
| TM0 Contract: plans, progress export, team view | 11 | #45 | none |
| TM1 Plans: read, resolve and compose | 12 | TM0 | TM4, TM5, TM6, TM9 |
| TM4 Progress export, import and the team view over HTTP | 12 | TM0 | TM1, TM5, TM6, TM9 |
| TM5 UI: plans in the path list and the player | 12 | TM0 | TM1, TM4, TM6, TM9 |
| TM6 UI: export, import and the team view | 12 | TM0 | TM1, TM4, TM5, TM9 |
| TM9 UI: plans in the Tour tab | 12 | TM0 | TM1, TM4, TM5, TM6 |
| TM2 Server: serve plans as paths | 13 | TM1 | TM3 |
| TM3 CLI: `cairn plan` | 13 | TM1 | TM2 |
| TM7 Gate: a plan from commit to team view | 14 | TM2, TM3, TM4, TM5, TM6, TM9 | none |
| TM8 `cairn bake --narrate-plans` | 15 | TM7 | none |

### TM0: Contract: plans, progress export, team view

Labels: `contract`, `area:core`, `wave:11`, `model:fable`, `effort:high`, `serial`

#### Outcome

The contract can say that a path is a plan, that a step carries a lead's note,
what a plan could not resolve, what an exported progress file holds, and what the
three new operations take and answer. Nothing serves them yet.

#### Acceptance criteria

- [ ] `PathKind::Plan`, `Step.note`, `Path.problems`, `PlanProblem` and `ProgressExport` exist in `cairn-core` and in `api/openapi.yaml` with the shapes in the design note's "Contract changes"; `Step.note` and `Path.problems` read as `null` and `[]` from a document without them.
- [ ] `exportProgress`, `importProgress` and `getTeam` are in the spec, tagged `team` and marked `x-unstable: true` with every schema added for them, each with a fixture in `fixtures/api/` (and a request fixture where it has a body); `getPath.json` or a variant of it shows a plan with a note and a problem.
- [ ] `cargo test -p cairn-core` passes: types, spec and fixtures agree, and `unstable_marker_is_consistent` and the `no_secrets` guard pass unchanged.
- [ ] Every place that writes a `Path` or a `Step` in full, in Rust and in `ui/`, sets the new fields to their empty values; `cargo test --workspace` and `cd ui && npm run check && npm run lint && npm test` pass.
- [ ] `ui/src/api/schema.d.ts` is regenerated with `npm run gen:api`.
- [ ] ARCHITECTURE.md has the "Decisions for teams" table from the design note, the three module-tree additions, the "Storage and sharing" text, the new types in the core model table, and the row about exports narrowed to the graph export.
- [ ] The pull request contains nothing else.

#### Subtasks

- [ ] Add the types and fields to `cairn-core` with their documentation, and the new wording about step ids on `Step.id`, on `StepId` and in the `StepId` schema. — model: claude-fable-5-2, effort: high (contract every later task compiles against)
- [ ] Add the schemas, the three operations and the `team` tag to `api/openapi.yaml`; write the fixtures. — model: claude-fable-5-2, effort: high (the spec is the contract)
- [ ] Set the empty values wherever `Path` and `Step` are written in full, regenerate golden files and `schema.d.ts`. — model: claude-sonnet-5-5, effort: low (mechanical, compiler-led)
- [ ] Record the decisions, the module tree and the storage text in ARCHITECTURE.md. — model: claude-haiku-5-5, effort: low (text from the design note)

#### Execution

- **Model:** claude-fable-5-2 · **Effort:** high — the contract for a whole epic.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 11 · **Parallel with:** none (the contract is frozen inside a wave)
- **Blocked by:** #45
- **Owns:** `crates/cairn-core/`, `api/openapi.yaml`, `fixtures/api/`, `ui/src/api/schema.d.ts`, `docs/plan/ARCHITECTURE.md`, and in every other crate and in `ui/` only the lines that set the new fields to their empty values

#### Context

- docs/design/teams.md, "Contract changes" and "Decisions to record in ARCHITECTURE.md".
- ARCHITECTURE.md, "Changing the contract", rule 4 in particular.
- `listPaths` and the other M2 operations still carry `x-unstable` although T24 is closed. Do not promote them here; mark what you add the same way (the test `unstable_marker_is_consistent` in `crates/cairn-core/tests/contract/spec.rs` fails otherwise) and say so in the pull request so the owner can decide who promotes.
- The bodies of `getProgress` (`ProgressReport`, `AreaCoverage`) are defined in `crates/cairn-server/src/routes/progress.rs`, not in `cairn-core`. Keep that split: of the bodies added for export, import and the team view, only `ProgressExport` is a `cairn-core` type.

### TM1: Plans: read, resolve and compose

Labels: `area:paths`, `wave:12`, `model:opus`, `effort:high`, `parallel-ok`

#### Outcome

`cairn_paths::plans` reads the plan files of a repository and turns each into a
`Path` of kind `plan` with its problems, from the graph alone, and can say what
hash to pin for each step.

#### Acceptance criteria

- [ ] The example plan of the design note, with file and symbol names from `fixtures/repos/rust-notes`, composes into a path with the steps the note's table gives: included steps keep their generated ids, own steps are `plan:<name>/<id>`, a symbol step's focus is the resolved node, a file step's the file node, a note-only step has empty focus and `source` `null`.
- [ ] `file = "Cargo.toml"` on the Rust fixture, where the graph's only node in that file is the package node `pkg_notes_fixture`, gives a step with the whole file as source, that node as focus, and no problem.
- [ ] `symbol = "save"` in `src/store.rs` yields a `target_missing` problem that lists `Store.save` and `MemoryStore.save`; `MemoryStore.save` resolves to `src_store_memorystore_save`.
- [ ] In a fixture file with a top-level symbol and a nested symbol of the same name, the bare name resolves to the top-level one and the two-part name to the nested one, with no problem.
- [ ] Labels are normalised by `cairn_enrich::match_keys` and by nothing else in `plans` (the labels of the three fixture graphs resolve; a unit test feeds `impl Display for NotesError` and `Router<S>::route()`).
- [ ] In `src/service.rs`, `NoteService.create` resolves to `src_service_noteservice_s_create`, and `NoteService` gives one step whose focus is `src_service_noteservice` then `src_service_noteservice_s` and whose source runs from the struct to the end of the `impl`, with no problem.
- [ ] A file step's focus is the file node alone: adding a caller of a symbol of `src/error.rs` in another file leaves `step_hash` of the step for `file = "src/error.rs"` unchanged, and editing `src/error.rs` changes it.
- [ ] The existing generator tests pass unmodified.
- [ ] Each row of the note's problem table has a fixture under `fixtures/plans/` and a test; in every `target_missing` case for an own step the step is still in the path with its note.
- [ ] A parse error is a line number and a reason from a fixed list, with no text from the file: tests put a recognisable string in as an unknown key, as a value of the wrong type and in broken TOML, and assert it is absent from each message.
- [ ] A `file` that is absolute, has `..`, or is not in the graph's file list never reaches a file read (a test with a file outside the repository).
- [ ] With `.cairn`, `.cairn/plans` or a plan file a symbolic link, nothing behind the link is read: the result is the `unreadable` plan the design note gives.
- [ ] A file named `Onboarding.toml`, one with a space and one with a control character in its name each give an `unreadable` plan whose id and message do not contain the name; the three ids differ.
- [ ] The limits of the note hold: a file over 256 KiB, a 201st entry and an over-long note each give an `unreadable` plan, the first without reading the file; with 70 plan files the first 64 by name are composed and one `unreadable` placeholder plan says that 6 were not read.
- [ ] A property test: for any plan composed over the Rust fixture, every step id is unique within the path, every focus node exists, and composing twice gives equal paths.
- [ ] `pin` returns, for each own step with a note, a hash and a resolved target, the value `cairn_paths::progress::step_hash` gives, and nothing for a step with a `target_missing` problem; a plan whose `content_hash` differs gets `note_outdated` for that step, one with no `content_hash` gets none, and a step with a `target_missing` problem never gets `note_outdated` too.
- [ ] `cargo test -p cairn-paths` passes with no network and no agent.

#### Subtasks

- [ ] Define the plan file types with `serde` and `toml` (unknown keys refused), the limits, and the directory reader. — model: claude-sonnet-5-5, effort: medium (parsing against a written format)
- [ ] Resolve `file` and `symbol` against the hierarchy, with `cairn_enrich::match_keys` for labels and the whole-chain and ambiguity rules of the design note; add one read-only lookup to `hierarchy` if it needs one. — model: claude-opus-5-5, effort: high (subtle correctness on real labels)
- [ ] Compose entries into a `Path` from a `Curriculum`; widen a symbol's source with `unit_source` and take a file's length from `Curriculum::file_lines`, both made visible inside the crate, never copied; collect problems. — model: claude-opus-5-5, effort: high (design latitude)
- [ ] Pin and `note_outdated`, on top of `progress::step_hash`. — model: claude-sonnet-5-5, effort: medium (small, well specified)
- [ ] For a missing symbol or file, find the same name elsewhere in the graph, for `cairn plan check` to print. — model: claude-sonnet-5-5, effort: medium (a graph query)
- [ ] Fixtures under `fixtures/plans/` and the tests, the property test included. — model: claude-sonnet-5-5, effort: medium (tests against fixtures)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — name resolution and untrusted input, with design latitude.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 12 · **Parallel with:** TM4, TM5, TM6, TM9
- **Blocked by:** TM0
- **Owns:** `crates/cairn-paths/src/plans/`, `crates/cairn-paths/src/lib.rs` (the `pub mod plans;` line), `crates/cairn-paths/Cargo.toml` (the `serde` and `toml` lines), `crates/cairn-paths/src/generators/core_abstractions.rs` (the visibility of `unit_source` only) and `crates/cairn-paths/src/generators/mod.rs` (crate-visible access to what `plans` reads from a `Curriculum`: `unit_source`, `file_lines`, `node`, the hierarchy and the areas; no change of behaviour), `crates/cairn-paths/src/hierarchy/mod.rs` (one read-only lookup), `fixtures/plans/`

#### Context

- docs/design/teams.md, section 1 in full.
- graphify labels: a function is `check_title()`, a method `.save()`, a type `MemoryStore`, a generic `impl` `NoteService<S>`, a file node the bare file name (ARCHITECTURE.md, "graphify integration"). Of the three fixture graphs only `NoteService<S>` needs more than dropping `()` and a leading `.`; other forms `match_keys` handles were not seen in graphify 0.9.128's output here.
- Keep plan fixtures out of `fixtures/repos/`: a plan inside a fixture repository would appear in every test that serves it. Tests copy the repository to a temporary directory and add the plan, as the `bake` tests do. The root `.gitignore` ignores `**/.cairn/*` except `bundle/`.
- The module reads nothing apart from the plan directory; the server and the CLI build the `Curriculum` (with `with_nodes` and `with_repo`, as `routes/paths.rs` does) and call it.

### TM2: Server: serve plans as paths

Labels: `area:server`, `wave:13`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

`cairn serve` in a repository with `.cairn/plans/` lists each plan first in
`listPaths` and plays it through `getPath`, `answerCheckpoint`, `markProgress`
and `getProgress`, and picks up an edited plan file without a restart.

#### Acceptance criteria

- [ ] With a plan added to a temporary copy of `fixtures/repos/rust-notes`, `GET /api/paths` returns it first with kind `plan`, and `GET /api/path?id=plan:<name>` returns it with the nodes its steps name; both validate against the spec.
- [ ] `POST /api/progress` on an own step and on an included step stores a record; the included step then counts as read in its generated path too.
- [ ] A symbol step of the plan has a checkpoint and `POST /api/checkpoint` grades it.
- [ ] After a source change that alters a plan step's node, `GET /api/progress` reports the step `stale`.
- [ ] Editing the plan file while the server runs changes the next `GET /api/paths` with no restart and no graph update, also when the edit keeps the file's size and modification time (the test sets them back); an unchanged directory does not recompose (a counter in a test).
- [ ] A plan file that cannot be read is in `listPaths` with no steps and an `unreadable` problem; the other plans and the generated paths are still served.
- [ ] The fingerprint never reads more than the limits allow: with a plan file of 300 KiB and with 2,000 files in the directory, a request reads no file over 256 KiB and at most 64 files (a test counts the bytes read).
- [ ] `POST /api/narration` for the slot of a note-only step answers `narration: null` and the fake agent records no call.
- [ ] With no `.cairn/plans/`, `listPaths` answers exactly what it answers today.

#### Subtasks

- [ ] Compose the plans in `build` and keep them first; key the cache on the snapshot and on the bounded fingerprint of the plan directory. — model: claude-sonnet-5-5, effort: medium (endpoint work over a finished module)
- [ ] The guard in `generateNarration` for a step with no source and empty focus. — model: claude-sonnet-5-5, effort: low (one early return and a test)
- [ ] Route tests against a temporary copy of the Rust fixture. — model: claude-sonnet-5-5, effort: medium (tests with the fake agent)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — endpoints over a finished module.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 13 · **Parallel with:** TM3
- **Blocked by:** TM1
- **Owns:** `crates/cairn-server/src/routes/paths.rs`, `crates/cairn-server/src/routes/narration.rs` (the guard only), `crates/cairn-server/tests/` (plan tests)

#### Context

- docs/design/teams.md, section 2 "Server".
- The watcher ignores `.cairn/` (`IGNORED_DIRS` in `watch/mod.rs`); do not change that. `bundle_keys` in `routes/narration.rs` re-reads on a change of modification time, which is not enough here.
- `Built::step` finds the first step with an id; an included step stands in two paths with equal content, so either is right.

### TM3: CLI: `cairn plan`

Labels: `area:cli`, `wave:13`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

A lead can start a plan, check every plan against the code and pin notes from the
command line, and `cairn bake` says whether the plans are sound.

#### Acceptance criteria

- [ ] `cairn plan new onboarding` writes `.cairn/plans/onboarding.toml`, which `cairn plan check` then accepts, both in a repository with an entry point and in one with none (where the file has no `include = "follow-request"`); a second run refuses to overwrite and exits 1. `cairn plan new ../x` and `cairn plan new Onboarding` exit 1 and write nothing.
- [ ] A plan file whose name holds an escape character, and a plan whose `symbol`, `file` or `title` holds one, are printed by `check`, `serve` and `bake` with that character escaped (tests assert the raw byte is absent from the output).
- [ ] `cairn plan check` prints `<file>:<line>: <message>` for each problem and exits 0 with none, 1 with an unreadable plan or a missing target; an outdated note is a warning and exits 1 only with `--strict`.
- [ ] For a missing symbol that exists under the same name in another file, `check` prints that file as a suggestion.
- [ ] For `include = "area-deep-dive"` whose `file` is not among the included steps, `check` prints a remark and still exits 0.
- [ ] `cairn plan pin <plan>` writes `content_hash` only for steps with a note and no pin, and lists the outdated ones without changing them; `cairn plan pin <plan> <step id>` re-pins that step and no other; `--all` pins every step with a note. Each form skips and names a step with no hash or a missing target, and changes nothing else in the file: comments, key order and blank lines are byte-for-byte the same (a test compares). In a fixture with no enrichment it says nothing can be pinned and exits 0.
- [ ] `check` warns about a note that holds an absolute path or an email address.
- [ ] `cairn bake` prints one line about the plans and still exits 0 when a plan has a problem; `cairn serve` prints one line per plan with a problem when it starts and serves all the same.
- [ ] With `.cairn` or `.cairn/plans` a symbolic link, `plan new` and `plan pin` exit 1 and write nothing behind the link.
- [ ] Every subcommand exits 3 with the install hint when graphify is missing.
- [ ] The README has a "Working as a team" section: the four steps of the design note's walk-through, that a repository whose `.gitignore` has `.cairn/` must change that line to `.cairn/*` and add `!.cairn/plans/` and `!.cairn/bundle/` (git cannot re-include a file under an ignored directory), and that `.cairn/team/` is kept out of git once `cairn serve` has run.
- [ ] Tests run over a fake `graphify` script as `crates/cairn-cli/tests/cli.rs` does, with no network and no agent.

#### Subtasks

- [ ] Add `commands::plan` with `new`, `check` and `pin`, and the `Plan` subcommand in `main.rs`. — model: claude-sonnet-5-5, effort: medium (CLI plumbing with tests)
- [ ] `pin` with `toml_edit`, after checking its licence is MIT or Apache-2.0. — model: claude-sonnet-5-5, effort: medium (format-preserving edit)
- [ ] The plans line in `bake` and in `serve`. — model: claude-haiku-5-5, effort: low (two messages)
- [ ] The README section. — model: claude-haiku-5-5, effort: low (text from the design note)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — CLI work against a written design.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 13 · **Parallel with:** TM2
- **Blocked by:** TM1
- **Owns:** `crates/cairn-cli/src/commands/plan.rs`, `crates/cairn-cli/src/commands/mod.rs` (one line), `crates/cairn-cli/src/main.rs` (the `Plan` subcommand only), `crates/cairn-cli/src/commands/bake.rs` and `crates/cairn-cli/src/commands/serve.rs` (the plans line only), `crates/cairn-cli/Cargo.toml` (the `toml_edit` line), `crates/cairn-cli/tests/` (plan tests), `README.md` (the "Working as a team" section only)

#### Context

- docs/design/teams.md, section 2 "CLI" and section 5.
- R1: `plan` goes through `commands::require_engine` like `build`, `serve` and `bake`.
- Problems are printed as `cairn_paths::plans` words them. Do not add the `toml` crate's own message to a plan error: it can quote the file.

### TM4: Progress export, import and the team view over HTTP

Labels: `area:server`, `wave:12`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

The server writes a person's progress as a `ProgressExport`, reads one back into
their own progress by the merge rule, and reports on the exports saved under
`.cairn/team/`.

#### Acceptance criteria

- [ ] `POST /api/progress/export` answers a `ProgressExport` that validates against the spec, holds every stored record sorted by step, has `failed` written as `read` unless `wrong_answers` is true, and stores nothing.
- [ ] The export of a store with a record whose step id holds an absolute path leaves that record out.
- [ ] `exported_on` is the current date in UTC as `YYYY-MM-DD` and the document holds no time of day.
- [ ] `POST /api/progress/import` follows the four rules of the design note; a table-driven test covers each rule, the case of a current local record with a hash against a current incoming `passed` record without one included (the local record stays), and importing the same file twice answers `added: 0, updated: 0` the second time.
- [ ] A record that arrives `stale` with the hash the step has now is stored, and shown in the team view, as `read`.
- [ ] A record for a step in no path is not stored and is counted as `unknown`; every stored record has `learner` `local`.
- [ ] A body with an unknown `schema_version` or an unknown state gets `400` with the code `invalid_request`. The import route sets its own body limit of 4 MiB, the size `getTeam` reads: a 3 MiB export is imported, and a 5 MiB one gets `400` (tests for both).
- [ ] `GET /api/team` with two exports in `.cairn/team/` answers one member per file with a `ProgressReport` whose states are judged by hash against the code being served; a file that is not an export is under `unreadable`; no directory gives two empty lists.
- [ ] `getTeam` changes neither the store nor the exported files.
- [ ] Starting the server makes `.cairn/team/` with a `.gitignore` that ignores everything, when there is none; an existing `.gitignore` there is untouched, byte for byte; `getTeam` writes the file again when the directory was replaced while the server ran. In a git repository, a file saved under `.cairn/team/` after the server started and before `getTeam` was ever called is not listed by `git status`.
- [ ] `getTeam` reads at most 200 files of at most 4 MiB each, lists a larger file as unreadable without reading it, and reads no file that is a link.
- [ ] With `.cairn/team` a symbolic link to a directory outside the repository, starting the server and calling `getTeam` write nothing and read nothing there (the target has no `.gitignore` afterwards), and `getTeam` answers no member and a top `message`. With 201 exports, `not_read` is 1.
- [ ] `cargo test --workspace` passes with no network and no agent.

#### Subtasks

- [ ] `export` and `merge` as pure functions in `cairn_paths::progress`, with the table-driven tests. — model: claude-sonnet-5-5, effort: medium (a specified rule with tests)
- [ ] The UTC date without a time of day, with no new dependency unless its licence is checked. — model: claude-sonnet-5-5, effort: low (a small calculation)
- [ ] `exportProgress` and `importProgress` in `routes/progress.rs`, under the existing write lock. — model: claude-sonnet-5-5, effort: medium (endpoints over pure functions)
- [ ] `getTeam` in a new `routes/team.rs`, registered in `routes/mod.rs`; fixtures under `fixtures/team/`. — model: claude-sonnet-5-5, effort: medium (bounded file reading)
- [ ] The `.gitignore` in `.cairn/team/`, written when the server starts and before `getTeam` reads, with `create_new` so nothing is overwritten. — model: claude-sonnet-5-5, effort: low (one small write with tests)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — implementation against a written contract with tests.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 12 · **Parallel with:** TM1, TM5, TM6, TM9
- **Blocked by:** TM0
- **Owns:** `crates/cairn-paths/src/progress/`, `crates/cairn-server/src/routes/progress.rs`, `crates/cairn-server/src/routes/team.rs`, `crates/cairn-server/src/routes/mod.rs` (the `team` module and its router, two lines), `crates/cairn-server/tests/` (export, import and team tests), `crates/cairn-server/src/serve.rs` (the one call that makes `.cairn/team/.gitignore` at start), `fixtures/team/`

#### Context

- docs/design/teams.md, sections 3 and 4.
- Files under `.cairn/team/` come from other people: read them as untrusted, with size limits before parsing, and treat every string in them as plain text.
- `routes/progress.rs` holds a lock across read, change and write; import takes it once for the whole file.
- No body limit is set on the server today, so axum's default of 2 MiB applies, and `Body<T>` in `routes/paths.rs` turns a body that is too large into `400 invalid_request`.
- Open questions 1 and 2 of the design note: build the defaults; each is one branch to change.

### TM5: UI: plans in the path list and the player

Labels: `area:ui`, `wave:12`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

A newcomer sees the team's plan first on the Paths page and on Start here, walks
it in the player with the lead's notes beside the code, and is told when a step
points at code that moved.

#### Acceptance criteria

- [ ] With a mock `listPaths` that holds a plan, `#/paths` shows it under "From your team" above the generated paths, with its steps, time and "k of n read"; a plan with problems shows how many; a plan with no steps is not a link and shows its message.
- [ ] The player at `#/paths?id=plan:<name>` shows a step's `note` as text under "From your team"; a note with `<b>` in it shows the characters, not bold text.
- [ ] A step with a `target_missing` or `note_outdated` problem shows the problem's message as a notice.
- [ ] A problem whose `step` is `null` on a plan that has steps shows its message on the plan's row in the list and above the step list in the player.
- [ ] A step whose `source` is `null` and whose `focus` is empty shows the note alone, requests no source and no narration (asserted on the fake API), is marked read when shown and is drawn without a number in the step list. The steps of `fixtures/api/listPaths.json` with `source: null` and focus nodes keep their numbers and their code.
- [ ] Start here shows a line with the title of the first plan that has steps and a link to it, also when an `unreadable` plan with no steps comes before it in `listPaths`, and nothing new when no plan has steps.
- [ ] `pathHref` and the keys are unchanged; the existing tests of `ui/src/features/paths/` pass.
- [ ] `npm run check && npm run lint && npm test` pass.

#### Subtasks

- [ ] Group the list and add the plan rows, problems included. — model: claude-sonnet-5-5, effort: medium (component work against mocks)
- [ ] The note block, the problem notice and the note-only step in the player and the step list. — model: claude-sonnet-5-5, effort: medium (component work against mocks)
- [ ] The plan line on Start here. — model: claude-sonnet-5-5, effort: low (one link)
- [ ] Mocks and component tests. — model: claude-sonnet-5-5, effort: medium (tests against mocks)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — UI components against a written contract.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 12 · **Parallel with:** TM1, TM4, TM6, TM9
- **Blocked by:** TM0
- **Owns:** `ui/src/features/paths/`, `ui/src/features/start/` (the plan line only)

#### Context

- docs/design/teams.md, section 2 "UI".
- Text from a plan is rendered as text only, never as HTML; use theme tokens, no hard-coded colours.
- The `KIND` table in `PathList.svelte` has no entry for `core_abstractions`, so that path shows its raw kind today. Add `plan` and fix that entry while there.
- Open question 3 of the design note: build plain text.

### TM6: UI: export, import and the team view

Labels: `area:ui`, `wave:12`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

A person can save their progress to a file after reading exactly what it holds,
load such a file into their own progress, and a lead can open a page that shows
the files saved under `.cairn/team/` side by side.

#### Acceptance criteria

- [ ] The Progress page has Export. Its dialog has a name field (remembered in `localStorage`), a "Include wrong answers" checkbox that is off, the counts, the exact JSON that will be saved and the sentence "This is everything in the file."; Save downloads `cairn-progress-<name>.json` whose bytes are the JSON shown.
- [ ] The Progress page has Import. Choosing a file shows the name typed into it, its date and its number of records, says that this adds to the reader's own progress and cannot be undone, and posts nothing until confirmed. Confirming posts it to `importProgress` and shows how many records were added, updated, kept and unknown; a `400` shows the server's message.
- [ ] `#/progress?view=team` shows one row per member of a mock `getTeam`, with a column per plan and per generated path ("7 of 12, 1 changed since"), under a plan's heading how many problems the plan has, the date of each file, the unreadable files with their reasons, and what the comparison is against.
- [ ] Choosing a plan on `#/progress?view=team` shows its steps against the members.
- [ ] With no member and no unreadable file, `#/progress?view=team` says where to save the files and that they are kept out of git.
- [ ] With a top `message`, the page shows it and not the advice to save files there; with `not_read` above 0, it says how many files were left out.
- [ ] `#/progress?view=team` is reached by a link on the Progress page, survives a reload, and adds no entry to the toolbar or its More menu; `#/progress` alone shows the page as today.
- [ ] On the Progress page a step that stands in a plan and in a generated path is listed once among the stale lessons.
- [ ] Every name and file name from a file is rendered as text.
- [ ] `npm run check && npm run lint && npm test` pass.

#### Subtasks

- [ ] The export dialog and the download. — model: claude-sonnet-5-5, effort: medium (component work against mocks)
- [ ] Import and its result. — model: claude-sonnet-5-5, effort: low (one request and a summary)
- [ ] The team view inside the Progress route, chosen by `view=team` in the fragment: table, plan detail, empty state. — model: claude-sonnet-5-5, effort: medium (a new panel over `progress/model.ts`)
- [ ] List a shared step once on the Progress page. — model: claude-sonnet-5-5, effort: low (a filter and a test)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — UI components against a written contract.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 12 · **Parallel with:** TM1, TM4, TM5, TM9
- **Blocked by:** TM0
- **Owns:** `ui/src/features/progress/`

#### Context

- docs/design/teams.md, sections 3 and 4.
- `steps`, `nodeStates` and `areaState` in `ui/src/features/progress/model.ts` take a `ProgressReport` and a `PathList`; a member's `report` is the same type, so the team view reuses them.
- The download is a `Blob` saved by the browser; nothing is posted anywhere to make it.
- Do not add a route: `canvasViews` in `ui/src/app/views.ts` is built from `routes` only, and an unknown view id falls back to Explore.
- Open question 1 of the design note: build the checkbox, off.

### TM7: Gate: a plan from commit to team view

Labels: `area:e2e`, `wave:14`, `model:opus`, `effort:high`, `serial`, `gate`

#### Outcome

One end-to-end run proves the whole of this note with no agent installed, and
the gaps between the tasks are closed.

#### Acceptance criteria

- [ ] A Playwright spec serves a temporary copy of the Rust fixture with a plan: the plan is first in the Tour tab and on `#/paths`; walking it shows the notes and a checkpoint; a source edit makes a read step stale; Export downloads a file; a second checkout imports it; with the file under `.cairn/team/` of the first, `#/progress?view=team` shows the member.
- [ ] The run uses no agent and no network, and `cairn plan check` exits 0 on the plan it uses.
- [ ] `git status` in the temporary repository after the run shows nothing under `.cairn/team/`.
- [ ] A plan pinned in a checkout with LF endings is checked in a copy with CRLF endings; the result is written into the design note's "Limits worth knowing", and an issue is opened against enrichment if the pins read as outdated.
- [ ] R1 to R5 are reviewed against the merged code, as in the earlier gates, and the review is in PLAN.md.
- [ ] `cargo test --workspace -- --include-ignored` and the UI checks pass.

#### Subtasks

- [ ] The end-to-end spec. — model: claude-opus-5-5, effort: high (cross-cutting, timing-sensitive)
- [ ] The line-ending check and its write-up. — model: claude-sonnet-5-5, effort: medium (one experiment)
- [ ] Fix the integration gaps found, in whichever task's paths they lie. — model: claude-opus-5-5, effort: high (cross-cutting fixes)
- [ ] The gate review in PLAN.md. — model: claude-fable-5-2, effort: high (review at a milestone gate)

#### Execution

- **Model:** claude-opus-5-5 · **Effort:** high — an end-to-end gate with fixes across tasks.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 14 · **Parallel with:** none; it runs after TM2 to TM6 and TM9 are merged and may touch their paths
- **Blocked by:** TM2, TM3, TM4, TM5, TM6, TM9
- **Owns:** `tests/e2e/` (team specs), `docs/plan/PLAN.md` (status and review only), `docs/design/teams.md` (the limits paragraph only), and fixes in the paths of TM1 to TM6 and TM9

#### Context

- docs/design/teams.md in full; the gate reviews in PLAN.md (the M1 gate and the UX gate, and T27 and T40 if they are done by then) for the form of the review.
- New e2e specs need `page.addInitScript(() => localStorage.setItem("cairn.welcome","seen"))`.
- `cairn` embeds `ui/dist` at compile time: build the UI, then the binary.

### TM8: `cairn bake --narrate-plans`

Labels: `area:cli`, `wave:15`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

A lead with an agent can fill the bundle with the lesson of every step of every
plan in one command, so a newcomer with no agent reads a complete plan.

#### Acceptance criteria

- [ ] `cairn bake --narrate-plans` with the fake agent asks for the narration of each plan step that has focus nodes and no current narration in the cache, one call at a time, then bakes; a second run makes no call.
- [ ] Without the flag `bake` makes exactly the calls it makes today.
- [ ] With no agent the flag prints that no agent is ready and bakes what the cache holds, exit 0.
- [ ] The command prints how many lessons it will ask for before the first call, and stops asking at the first limit error from the agent, baking what it has.
- [ ] A note-only step causes no call.
- [ ] Tests use `fake-agent`; no network and no real agent.

#### Subtasks

- [ ] The flag, the list of slots to fill and the loop over the narrator. — model: claude-sonnet-5-5, effort: medium (CLI plumbing over `cairn-narrate`)
- [ ] Tests with the fake agent, the limit error included. — model: claude-sonnet-5-5, effort: medium (replayed envelopes)
- [ ] One paragraph in the README's "Working as a team". — model: claude-haiku-5-5, effort: low (text)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — CLI work over finished crates.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 15 · **Parallel with:** none
- **Blocked by:** TM7
- **Owns:** `crates/cairn-cli/src/commands/bake.rs`, `crates/cairn-cli/src/main.rs` (the `Bake` arguments only), `crates/cairn-cli/tests/` (bake tests), `README.md` (one paragraph)

#### Context

- docs/design/teams.md, section 5.
- R3: every call goes through `cairn-agent`, in the empty working directory it owns. Calls count against the limits of the lead's agent subscription, which is why this is a flag.
- `bake` already asks the agent for a domain view when none is kept; follow how it reports that.

### TM9: UI: plans in the Tour tab

Labels: `area:ui`, `wave:12`, `model:sonnet`, `effort:medium`, `parallel-ok`

#### Outcome

The Tour tab of the side panel, where a newcomer first meets the paths, lists the
team's plans first and plays them with the lead's notes and the problem notices.

#### Acceptance criteria

- [ ] With a mock `listPaths` that holds a plan, the Tour tab lists it first, labelled as a plan, with its problems counted as on the Paths page; a plan with no steps shows its message and cannot be started.
- [ ] A step with a `note` shows it as text under "From your team"; a note with `<b>` in it shows the characters.
- [ ] A step's problem, and a problem whose `step` is `null`, show their messages as notices.
- [ ] A step whose `source` is `null` and whose `focus` is empty shows its note, moves the canvas nowhere, lists no components, asks for no narration and is marked read when shown.
- [ ] Playing a plan makes no neighbour request for hops and shows no hop label and no "weakest hop" mark (asserted on the fake API).
- [ ] A path that is not a plan plays exactly as before; the existing tests of `ui/src/features/tour/` pass.
- [ ] `npm run check && npm run lint && npm test` pass.

#### Subtasks

- [ ] Plans in the list: order, label, problems, the plan with no steps. — model: claude-sonnet-5-5, effort: medium (component work against mocks)
- [ ] The note, the notices and the note-only step in the tour player. — model: claude-sonnet-5-5, effort: medium (component work against mocks)

#### Execution

- **Model:** claude-sonnet-5-5 · **Effort:** medium — UI components against a written contract.
- **Advisor:** claude-fable-5-2, when and how much at the worker's discretion
- **Wave:** 12 · **Parallel with:** TM1, TM4, TM5, TM6
- **Blocked by:** TM0
- **Owns:** `ui/src/features/tour/`

#### Context

- docs/design/teams.md, section 2 "UI".
- `Tour.start` goes to step `min(at, steps.length - 1)`, which is -1 for a path with no steps; `#loadHops` returns early unless the path's kind is `follow_request`, which is what keeps a plan from asking for hops. Leave that as it is.
- Text from a plan is rendered as text only; use theme tokens.
- Open question 3 of the design note: build plain text.
- TM5 does the same for the full-screen player in `ui/src/features/paths/`. The two tasks share no file; agree the wording of the "From your team" block through the design note, not through each other's code.

### Not proposed

- **A step's hash that covers every line the step shows.** Today `step_hash`
  digests the focus nodes, so a symbol step, in a plan or in Core abstractions,
  does not notice an edit to a method that lies outside the symbol's own lines
  (see "Limits worth knowing"), and a deep-dive step can go stale when only the
  ranking of its file's symbols changed. Fixing it changes `cairn_paths::progress` for
  every path and turns every stored record stale once. It deserves an issue of
  its own, decided by the owner, outside this epic.
- **A command-line export, import or team table.** The UI covers the people who
  need them; they can follow if someone asks.
- **Saving a handed-back file through the browser.** It would be the first
  request that writes a file a person chose into `.cairn/`. Saving it by hand is
  one step.
- **A pushed event when a plan file changes.** A reload shows the change.
- **"Copy as plan step" on a node's page.** See open question 4.

## Facts checked

On 2026-12-11, against `main` at `591215d`:

- Path and step ids, and the generators' constants: `crates/cairn-paths/src/generators/mod.rs`, `follow_request.rs`, `deep_dive.rs`.
- `Curriculum` keeps its graph, hierarchy, areas, `node` and `file_lines` private, and `with_repo` counts the lines of every file a node names: `crates/cairn-paths/src/generators/mod.rs`.
- `step_hash`, `record_read`, `record_checkpoint`, `mark_stale`, `coverage`: `crates/cairn-paths/src/progress/mod.rs`.
- Area ids (`area:<largest member>`) and `Areas::area_of`: `crates/cairn-paths/src/areas/mod.rs`. Hierarchy ids (`file:`, `sym:`): `crates/cairn-paths/src/hierarchy/build.rs`.
- Node ids and labels of the Rust fixture, `NoteService<S>` and the `method` edges from it and from `MemoryStore` included: `fixtures/graphs/rust-notes/0.9.128/graph.json`.
- A Core abstractions step has one focus node and its source comes from the private `unit_source`; a deep dive's file step has the file node and up to three symbols picked by rank as focus; the generator modules are private to `generators`: `crates/cairn-paths/src/generators/core_abstractions.rs`, `deep_dive.rs`, `mod.rs`.
- `unstable_marker_is_consistent`: `crates/cairn-core/tests/contract/spec.rs`.
- `match_keys` is public and normalises graphify labels: `crates/cairn-enrich/src/lib.rs`. `cairn-paths` already depends on `cairn-enrich`.
- The progress table has no time column, and `Store::open` writes `.cairn/.gitignore` with `cairn.db*`: `crates/cairn-store/src/lib.rs`.
- The bundle's files, `looks_private` and what `bake` writes: `crates/cairn-store/src/bundle/mod.rs`, `crates/cairn-cli/src/commands/bake.rs`.
- The server attaches a checkpoint to every step without one and finds steps across all paths: `crates/cairn-server/src/routes/paths.rs`. `getProgress` runs `mark_stale`: `routes/progress.rs`.
- The watcher ignores `.cairn/`: `crates/cairn-server/src/watch/mod.rs`.
- `toml` 0.9 is a dependency of `cairn-cli`, and `Config::parse` refuses unknown keys and reports the line with the `toml` crate's message: `crates/cairn-cli/src/config.rs`.
- `content_hash` is BLAKE3 over the bytes of the span's lines: `crates/cairn-enrich/src/lib.rs`. No normalisation of line endings was found there; not tested.
- The player's URL, `pathHref`, and the `KIND` table: `ui/src/features/paths/`. The progress model: `ui/src/features/progress/model.ts`. The Tour tab lists `listPaths` and the default persona is `learn`: `ui/src/features/tour/`, `ui/src/features/persona/modes.ts`. Views are built from `routes` only: `ui/src/app/views.ts`.
- The forbidden field words: `crates/cairn-core/tests/contract/no_secrets.rs`.
- The M2 operations carry `x-unstable: true`: `api/openapi.yaml`.

Not checked: the licence and current version of `toml_edit` (TM3 checks before
adding it).
