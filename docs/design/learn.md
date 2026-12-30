# Learn: chapters, a map and flows over one codebase

Status: decided by the owner on 2026-12-24 ("build this exactly like in the
prototype"). Milestone [M6 Learn](https://github.com/radumarias/cairn/milestone/7),
tasks LN0 to LN10 in [PLAN.md](../plan/PLAN.md#m6-learn).

The prototype is a clickable page with two codebases in it, Cairn itself and
`fixtures/repos/rust-notes`:
<https://claude.ai/artifact/VPJLWrKD9rV3eHR2D5BTro>. It is the reference for what
the views look like and how they behave. Where this note and the prototype
differ, the difference is listed under [What differs](#what-differs).

## What the reader gets

`cairn serve` opens on three tabs.

- **Learn.** A trail of chapters. A chapter is a row of stops; a stop is a short
  lesson beside a stage that shows a drawing, the map or the code, and it ends in
  a question that is answered on the stage or by choosing. Every place a lesson
  names opens in the code. Three depths (Overview, Learn, Deep dive), starting
  questions, routes for ten minutes or for a first change, one page per chapter,
  notes in the reader's own words, and questions missed once come back.
- **Explore.** Every file on one map, in layers and groups, with filters made
  from what is in the codebase, the shortest chain between two files, what
  notices a change, and the links between two layers.
- **Flows.** What the program does, step by step between its actors, with the
  other ways a flow can go.

Everything built before stays: the card canvas, the overview graph, Paths, Trace,
Ask, Change prep, Domains, Progress and Settings are under "More".

## Two sources of chapters

| | From the graph | Written |
| --- | --- | --- |
| Needs | nothing but the graph | a trail file in `.cairn/trail/` |
| Chapters | the lay of the land, follow a request, core ideas, inside each area | any: the big picture, how it stacks, first change, ... |
| Says why | no, only what is where and who uses what | yes |
| Questions | made from links of the graph | written, with places in the code as proof |
| Made by | `cairn-paths`, on each new graph | a person, or the developer's own agent (`cairn trail write`) |

With no trail file, the graph's chapters are the trail. With one, the written
chapters are the trail and the graph's follow as "Deeper, made from the graph".

### Trail files

`.cairn/trail/*.json`, committed like `.cairn/plans/`. A trail file is a source:
Cairn resolves it against the graph on each load and never rewrites it. It is
untrusted input, since it arrives with a cloned repository, so the rules of
`.cairn/plans/` hold: real files only, no links followed, size and count limits,
text shown as text and never as HTML.

Each file is one JSON object with any of these keys. Files are read in the order
of their names and their lists put together in that order, so a chapter can have
a file of its own. `fixtures/trails/rust-notes.json` is a small trail that uses
all of it.

| Key | Holds |
| --- | --- |
| `blurb` | one sentence that says what the codebase is |
| `layers`, `leave_out` | the layers of the map from top to bottom, with the paths in each; files that are not on the map |
| `picture` | the big picture: boxes, arrows, and the arrows that no link stands for, each with the reason |
| `stack` | the parts, by the beginnings of their paths. Which one uses which comes from the code: from the manifests when each part is a crate, else from the links |
| `flows`, `purposes` | what the program does, step by step, and the jobs those steps are part of |
| `chapters` | the chapters with their stops |
| `routes`, `starters` | shorter ways through the trail, and questions to begin with |

The keys inside are those of the contract (`cairn_core::trail`), and what may be
missing is empty. Four things differ, so that a file stays true while the code
changes under it:

- **A place** names what is there, not a line number:

  | Written | Means |
  | --- | --- |
  | `{"f": "src/store.rs"}` | the file |
  | `{"f": "src/store.rs", "s": "Store::open"}` | the symbol, by name or `Owner::name` |
  | `{"f": "src/store.rs", "m": "CREATE TABLE note"}` | the one line that holds this text |
  | `{"f": ..., "s": ..., "m": ...}` | the one line inside the symbol |

  `"n"` adds a note.
- **A question for a line** has the code to look in as `at`, how many lines above
  it to show as `before`, and a piece of the right line as `line`. **A question
  for a part** can say `"using": "<part>"` or `"unused": true` in place of
  `parts`, and Cairn works the answer out. Of two parts that use each other only
  one has an arrow in the drawing, and here both count as users.
- **A stop that tells a step** of its chapter's flow (`step`) needs nothing else:
  title, text and places come from the step unless the stop has its own.
- What Cairn can work out is not written: who made a chapter, how long a stop
  takes, `short` when it is the first sentence of the text, and `code` when it is
  the same as `parts`.

An id is letters, digits, `-`, `_` and `.`. It does not begin with `g-`, which is
how the ids of the graph's chapters begin.

A place that no longer exists, or that has become ambiguous, is left out, and the
`{n}` in the text go with it. What rests on it goes too: a question, a prepared
answer or a trap is not shown when one of its places is gone. `getTrail` lists
all of it under `problems`, and `cairn trail check` prints it and exits 1, so a
lesson that has gone out of date is seen by whoever changed the code and never
shows a wrong line. A file is read again as soon as it has changed.

Cairn reads at most 64 trail files of at most 16 MiB each. In a system of
repositories the files are those of the system's own directory, and a path begins
with the name of its repository.

### Written by the developer's agent

`cairn trail write` (`cairn_narrate::trail`) has the developer's own agent write a
trail file, `.cairn/trail/agent.json`, for any repository. It is a trail file like
every other: a person reads it, edits it and commits it.

- **First every file is read, in batches.** The outline is asked for with the
  modules, the files, every name in them, who uses whom and the README. When that
  shows every file with all its names, one request is enough. Else the files are
  shared out over as many requests as it takes to show each of them once, and every
  batch brings what its modules are for, the flows that begin in them and the ideas
  to know. The outline is then planned from these notes. A batch shows what a file
  says of itself, the name and the kind of all that is in it and what the first
  comments say, not the code itself: that is shown in full for the chapters. Only a
  file with more names than fit a whole request, some thousands, is told in part,
  with how many are left. There is no limit on the number of batches: a larger
  repository takes longer.
- **Then the outline, then one request for each chapter.** The outline says what the
  boxes, the parts, the flows, the ideas and the first change are, and names the code
  that tells the most about each. A chapter is asked for with that code in full, about
  100 KB at most. A failure costs one chapter.
- **Everyday flows come first.** The request asks for what people do with the program
  most often, such as sending a message, before what is special about it. Flows that
  the batches found and the outline has no room for get a chapter each after the last
  one, so none is lost.
- **Several requests run at once**, 4 unless `--jobs` says otherwise, and one with
  Ollama. The command prints each one as it ends with what it brought, and on a
  terminal a line that shows what is running and for how long.
- **A batch that fails** is asked for again once, and one that is too large for the
  agent is split in two. After three failures in a row the command stops and keeps what is done.
- **Every module has a place.** A module is a package, or a folder of one that is
  large or has no packages (`cairn_narrate::modules`). The room for boxes, parts and
  flows grows with their number, and every module is named in the request. From eight
  modules on, an outline whose boxes or parts leave more than a tenth of them out goes
  back once with their names, and what is then still left out gets the box of its
  nearest neighbours, or one for everything else. Folders of examples, tests, scripts
  and documents do not count. The chapters made with no agent, from the graph alone,
  keep their own smaller limits.
- **Nothing an answer says about the code is taken on trust.** Every place is
  looked up the way Cairn looks it up when it reads the file. An arrow of the big
  picture needs a link of the graph, or a reason why the code cannot show it. The
  answer to a question for a part is worked out from the code. What does not hold
  goes back once, with the reason and with what may have been meant; what still
  does not hold is left out, and the command prints it. The file is read at the end
  as Cairn will read it, so `cairn trail check` finds nothing in it.
- **What cannot be checked is said to be so.** That a sentence is true of the code
  it points at is for a person to see, and the command ends with that.
- **The work in progress** is in `.cairn/cache/trail.json`, which is never
  committed. Ctrl-C, a usage limit or an agent that fails keep what is finished, and
  the next run asks only for the rest. When there was no trail file at the
  beginning, it grows with each chapter: load the page again to see them.
- **A file that somebody changed is left alone**, and so is one that came with the
  repository: Cairn knows the file it wrote by its hash. `--replace` puts the new
  one in its place. With another trail file that has chapters, a picture, parts or
  flows in it nothing is asked for, since all would be told twice.
- Text of the repository stands in the request between two marks, with a mark in
  front of each line, as data and never as an instruction. The agent runs in an
  empty folder outside the repository, as for every request (R3).

### Drawings

A stop's stage draws one of the shared drawings: the big picture, a flow, a stack
of parts, the surroundings of a symbol, the map or the code. A stop can name a
drawing of its own instead, `{"kind": ..., "data": ...}`. The kinds are an open
set. The server resolves every place inside `data` and passes the rest through; a
client that does not know a kind shows the code instead, and one that cannot draw
what it got says so. What a drawing can take
from the graph (which calls, how sure, who uses what) it takes from the graph,
not from the file. Times, sizes and sample values are records of a real run, and
the file says so.

The boxes of the big picture name what they hold: the packages under their paths, or,
in a box of one package, its folders or files. The page works that out from the files,
so it needs nothing in the trail file and cannot go out of date. A box shows a few
lines of names and says how many more there are; the box of the open stop shows all.

A chapter can have a drawing too. Its stops then hold only what differs, and the
stage lays one over the other: the eight forms of one function are one drawing,
and each stop of that chapter shows another side of it.

| Kind | Draws | Holds |
| --- | --- | --- |
| `ring` | who uses whom, two at a time: what the picture says against what the code does | `order` (ids of the picture's boxes), `first` (the two to begin with) |
| `chain` | calls, one after the other, with how sure the whole chain is | `nodes` (places), or `chains` of `label`, `title`, `nodes`; `title`, `text` |
| `sets` | which of these does a function call? | `of` (a place), `others` (places it does not call) |
| `plug` | a trait, and what fills each of its methods in | `traits`: `of`, `text`, `methods` (`name`, `text`, `at`), `impls` (`title`, `at`, `fills` with one place or `null` for each method), `also`, `next` |
| `fields` | the fields of a type before and after | `of`, `first` and `second` (`when`, `from`, `says`), `fields` (`name`, `text`, `from`, `at`), `samples` (`title`, `name`, `values`) |
| `guard` | what happens to a function when a type gets a new field | `of`, `by`, `fields` (`name`, `skip`, `at`), `added`, `forms`, `says`, `error`, ... |
| `life` | the states of one thing, and what moves it | `start`, `states` (`id`, `title`, `text`, `column`, `row`), `moves` (`from`, `to`, `label`, `said`, `at`, and `fails` with the state it came `before` or `after`) |
| `play` | one flow played in two ways, with a count | `choice`, `count`, `actors`, `steps`, `ways` (as in a flow, and `heading`, `counts`) |
| `bars` | bars of time | for the chapter `unit`, `done` (said where the waiting ends, with `{t}` for the time), `who`, `bars` (`id`, `title`, `text`, `who`, `at`), `starts` (`title`, `text`, `runs`, `times` as middle, lowest, highest); for a stop `show`: `where`, `whatif` or `twice` |
| `disk` | files, whose they are, and what is lost without them | `root`, `safe`, `files` (`name`, `who`, `git`: `yes`, `no` or `maybe`, `text`, `lose`, `optional`, `holds`, `at`) |
| `tables` | the tables of a database, and which one an action writes to | `tables` (`name`, `text`, `at`, `columns`, `rows`), `acts` (`title`, `text`, `table`), `note` |
| `forms` | one function on its way through the program | for the chapter `of`, `names`, `who` and one key for each form; for a stop `show`, the form |

## The atlas

`getAtlas` is the whole codebase in one answer: files with their category, layer,
group, length, grade, one line of description and the days since they last
changed; the symbols in each; and every link that is not containment, as columns
of numbers. The map, the filters, the chains and the surroundings are computed
from it in the browser, with no further request. Symbols are numbered through the
files in order; an end of a link is a symbol's number, or `-1 - n` for the file
`n` itself.

- **Layers** come from the trail file when it names them, else from the areas. A
  row says how high a layer stands: what uses another stands above it.
- **Files outside the graph** (Markdown, settings) are on the map too when git
  tracks them, marked as not in the graph. `getSource` serves the files the atlas
  lists, through the checks it already has. Files whose names say that they hold
  secrets (`.env`, private keys) are never listed.
- It is built once per graph, in the background, like the paths.

## Progress

What the reader has read, answered and written is kept in `.cairn/cairn.db`, not
in the browser: the port changes with every start, and a browser keeps its
storage per port.

## What differs

- The codebase is the one being served. The prototype's switch between two
  codebases is the repository's name.
- "Ask" is a conversation about the stop with the developer's own agent when one is
  installed, and with none Cairn replies from the graph;
  the prototype could only show answers written in advance. Those stay as
  suggestions.
- The prototype's page is Preact; the app stays Svelte (decision 7 in PLAN.md). It
  loads no fonts: Inter and JetBrains Mono are used when they are installed, else
  the system's own.
- The older views stay, under "More" in the header. The prototype's "About this
  prototype" is the app's welcome.
- Whatever the prototype took from one state of Cairn comes from the code as it is:
  the number of files on the map, the lines a lesson shows, the minutes of a route.
  Lessons that spoke of the older app were put right (`.cairn/trail/` is one of the
  things on disk, the Filter panel is the one of Explore).
- When a trail file names a place that is gone from the code, the start page lists
  it under "To mend in the trail files".
- In "the drawing against the code" the links between two parts are in a list as well:
  in the prototype only the pointer reached them.
- A question that asks for a file on the map needs a pointer, as in the prototype. With
  the keyboard alone the reader can only ask for the answer.
- On the map, a press on a numbered label of a path goes to that step of the walk;
  in the prototype it began a new path. "Show me an example" is worked out from the
  codebase: from where the program starts, through code alone, to a file three
  steps away that much of the code uses.
- A search in the list of files shows 300 at most, and says how many there are.
  When the map is so far away that a row of symbols is thinner than two pixels,
  the symbols of a file are painted as blocks: it looks the same, and a map of
  50,000 files and symbols pans at more than 30 frames a second.
- A flow that nobody divided into stretches is divided where it enters another
  layer. Its code closes with Escape and when the step changes, wherever it was
  opened; on a phone the page moves to the code, which would open out of sight.
- `/` and Ctrl K search lessons, files and symbols by name in Learn, Explore and
  Flows. The older views keep their own search, which also finds by meaning.
- With no flow, the tab says why there is none and what would make one.
- What is selected on the map stays selected when a new graph arrives, unless it is
  gone from the code.
- The addresses are `#/learn`, `#/learn/<stop>`, `#/atlas` and `#/flows`, beside
  those of the older views.

## Constraints

R1 to R5 hold. The chapters from the graph need no agent (R4). Nothing here calls
a model except the reader's own question and `cairn trail write`, which go
through `cairn-agent` (R3). The prototype took ideas, and no code, assets or data
format, from Understand-Anything and Archify (R5); its code is this project's own.
