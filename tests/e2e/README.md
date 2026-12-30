# End-to-end tests

The milestone 1, UX, milestone 2, milestone 3, teams, system and Learn gates: the real `cairn` binary with the embedded UI, graphify, a
browser and no agent (the M3 gate adds `fake-agent` in place of Claude Code). `global-setup.ts` copies `fixtures/repos/rust-notes` to a
temporary directory, starts `cairn serve <copy> --no-open --port 0`, and passes
the printed URL to the tests. `m1.spec.ts` walks Start here, search, the node
panel, the map and trace.

```bash
(cd ui && npm ci && npm run build)
cargo build -p cairn-cli --bin cairn -p cairn-agent --bin fake-agent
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

The stand-in knows only rust-notes, so the UX gate's run on Cairn's own
repository is skipped with it.

## UX gate

`ux-gate.spec.ts` walks the workspace on two repositories, each a scratch git
repository on a `feature` branch with one committed change: a copy of rust-notes
and `git archive HEAD` of this checkout. On each: drill area -> file -> symbol,
filter, the path tool, export, the three modes, diff mode, the guided tour
(Follow a request, a checkpoint answered) and the Domain switch with no agent.
`serve.ts` starts each `cairn serve` with the agent binary variables
(`CAIRN_CLAUDE_BIN` and the like) pointing at a path that does not exist, so no
agent is found even where one is installed; the spec checks `GET /api/agents`. Set `CAIRN_SELF_GRAPHIFY_OUT` to an existing `graphify-out` of
this repository to reuse it instead of extracting again.

## M2 gate

`m2-gate.spec.ts` starts its own `cairn serve` (as the UX gate does, with no agent)
on a scratch git copy of rust-notes and runs in order on it, since progress is
kept in the copy's `.cairn/`: (a) the first path the curriculum lists
(Orientation) completed with the keyboard alone, a wrong answer retried with `r`;
(b) `src/validate.rs` edited on disk, then the lesson stale on the card canvas
(Progress switch), the Overview graph overlay and the Progress page, whose link
opens the player at that step; (c) change prep's reading list opened in the
player. Paths, Progress and Change prep are opened from the toolbar's More menu.
It runs with the real graphify and with the stand-in.

## M3 gate

`m3-gate.spec.ts` proves "every generated sentence cites a file and line, through
a local agent CLI and with no API key" in two runs on scratch git copies of
rust-notes.

With an agent: `target/debug/fake-agent` (or `CAIRN_FAKE_AGENT`) is copied to a
scratch directory as `claude`, with `fake-agent.json` beside it selecting the
`cite` scenario, and the server gets `CAIRN_CLAUDE_BIN` pointing at it (never
`PATH`) plus canary values in key-like variables (`ANTHROPIC_API_KEY` and the
like). `cite` answers each narration and Ask prompt from the source blocks the
prompt shows, plus one sentence citing a line it was never shown. The spec walks
Settings (from the More menu), the first path's lessons in the player, the node
panel's Explain, Ask, change prep's reading list, and a stale lesson after an
edit on disk, written again. After each, `expectCited` checks every sentence on
screen: at least one `file:line` citation, the file in the repository, the line
inside it and inside a source block the agent was shown (read from fake-agent's
call record); the planted sentence never shows, and no generated text shows
outside a cited sentence. Every request is checked for key-like headers,
parameters and bodies, the served HTML, JS and CSS for API-key wording or a
password field, and each recorded agent call for `--bare`, key-like variables
and the canary values.

With no agent: every screen (Explore, Start here, Overview graph, Trace,
Progress, the path player, the node panel, Ask, Change prep, Settings, Domains)
opens with no error and shows its fallback, and no generated sentence appears.

## Teams gate

`team-gate.spec.ts` proves "a plan from commit to team view, end to end with no
agent" (#170, `docs/design/teams.md`). On a scratch git copy of rust-notes, the
lead's checkout, the example plan `fixtures/plans/onboarding.toml` is saved as
`.cairn/plans/onboarding.toml`; `cairn plan check` must exit 0, `cairn plan pin`
pins its notes, `cairn plan check --strict` must exit 0, and the plan is
committed. A second checkout is a `git clone` of that commit. Then, with no
agent and no request leaving `127.0.0.1`, in order: the plan is first in the
Tour tab and on `#/paths` ("From your team"); the player walks it with keys,
showing each lead's note and answering each checkpoint; an edit inside the
`Store` trait turns the read steps stale and the pinned note outdated; Export
downloads `cairn-progress-ana.json`; the second checkout, under a second
`cairn serve`, imports it (the stale records match the unedited code there, so
they are stored as read, and a second import changes nothing); with the file
under `.cairn/team/` of the first checkout, `#/progress?view=team` shows the
member, "changed since" for the edited steps, and the plan's steps against the
member; reading the stale step again shows the outdated note's notice; and
`git status` lists nothing under `.cairn/team/`.

## System gate

`system-gate.spec.ts` proves "a system of two repositories works end to end with
real graphify and no agent" (#152, `docs/design/multi-repo.md`). It copies
`fixtures/repos/system-notes` into a system directory: `notes-core` as `core` and
`notes-cli` as `cli`, each a scratch git repository, declared in the directory's
`.cairn/config.toml`. First, on a separate copy, `cairn serve` with no graphify
on `PATH` must exit 3, print the install command and write nothing under
`.cairn/system/` (R1). Then one server runs with no agent, a scratch `HOME`,
canary values in key-like variables (`ANTHROPIC_API_KEY`, `GRAPHIFY_API_KEY`,
`GRAPHIFY_BACKEND` and the like) and `CAIRN_GRAPHIFY_BIN` pointing at a wrapper
that logs every graphify call (arguments, working directory, environment; each
record appended in one write, since members run in parallel) and then runs the
real graphify. In order: the top of the canvas
shows both repositories and the crossing link between them; each repository
drills into its own areas; a file of each opens in the code view; a trace from
`cli`'s `main` to `core`'s `check_title` marks the one hop that crosses; a
function added to `core/src/validate.rs` shows on that file's canvas, after
`update` of `core` alone and one `merge-graphs`. Last, the log must hold only
`--version`, `extract`, `update` and `merge-graphs`, no key-like variable, no
`GRAPHIFY_*` but `GRAPHIFY_OUT`, no canary value, and nothing may exist under the
scratch `HOME`'s `.graphify/` (R2, R3). It is skipped with the stand-in graphify.
The time to first serve and from the save to the refreshed map go to
`test-results/system-timing.json` (CI adds it to the job summary).

`system-timing.mjs` takes the same two timings on any system directory, for the
gate's large system (five repositories, about 50,000 nodes):

```bash
node system-timing.mjs <system dir> <member>/<file> --runs 3 --bin ../../target/release/cairn
```

It serves the system with no agent, opens the browser on the file's canvas,
appends a function to the file, and times the save to `update_started`, to
`graph_updated` and to the new card on the map; then it takes the function out
again. Pick a Rust file with few symbols, so the new one gets its own card.

## Demo video

`demo/record.ts` records the captioned walkthrough (1440x900, dark) from the same
kind of run on rust-notes. It is not a test and runs with its own config:

```bash
CAIRN_CHROMIUM=/opt/pw-browsers/chromium npx playwright test -c demo.config.ts
```

The video, its MP4 (with `ffmpeg` on `PATH`, or `CAIRN_FFMPEG`) and six stills go
to `demo-out/` (or `CAIRN_DEMO_OUT`); `CAIRN_DEMO_COPY` copies the MP4 and stills
to another folder. Captions and the pointer are drawn by the script, not the
product. Before serving, the script runs `cairn bake` with `CAIRN_CLAUDE_BIN` set
to `demo/claude`, a scripted stand-in for Claude Code that answers the domain
prompt with `demo/domains.json`; Cairn validates that answer like any agent's,
and `cairn serve` then runs with no agent. Playwright needs its own ffmpeg build
to record; if the one it asks for is missing, point `PLAYWRIGHT_BROWSERS_PATH` at
a folder whose `ffmpeg-<revision>/ffmpeg-linux` links to a system ffmpeg.

## Variables

| Variable | Meaning |
| --- | --- |
| `CAIRN_BIN` | the binary to run (default `target/debug/cairn`) |
| `CAIRN_FAKE_AGENT` | the `fake-agent` the M3 gate copies as `claude` (default: `fake-agent` beside `CAIRN_BIN`) |
| `CAIRN_E2E_REPO` | serve this directory instead of a temporary copy (CI uses it to keep `graphify-out/`) |
| `CAIRN_GRAPHIFY_BIN` | the graphify to use (default: `graphify` on `PATH`) |
| `CAIRN_CHROMIUM` | a Chromium executable, instead of Playwright's download |
| `CAIRN_SELF_GRAPHIFY_OUT` | an existing `graphify-out` of this repository, reused by the UX gate for its copy of Cairn |

The server's output is in `test-results/server.log`.

`graph-summary.mjs <graph.json>` prints counts by relation, confidence and file
type; CI adds it, with `cairn build`'s counts, to the job summary.

## Learn gate

`learn-gate.spec.ts` proves "the app shows what the prototype shows, from the real
graph and with no agent" (#284, `docs/design/learn.md`) on two scratch copies.

- `git archive HEAD` of this checkout, whose chapters are in `.cairn/trail/`: no
  place they name is gone from the code; one chapter from start to end with every
  question answered; a question in the drawing, missed, waiting on the start page and
  put right; steps put in order; the filters against `GET /api/atlas`; a path between
  two files, walked; a flow and the other way it can go; the search; and the views at
  a phone's width. Skipped with the stand-in graphify.
- rust-notes, which has no trail file: every chapter that Cairn makes from the graph,
  from start to end, with questions answered on the map; its flow; and a file saved
  while the app is open.

What is right is read from `GET /api/trail`, so a changed lesson needs no changed
test. No request may leave `127.0.0.1`, and no page may throw.
