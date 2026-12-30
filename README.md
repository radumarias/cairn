# cairn

Cairn is a local-first web app that teaches a developer an unfamiliar codebase through guided paths, an explorable map and graph-checked questions.

It is built on the local [graphify](https://github.com/Graphify-Labs/graphify) CLI, which turns a repository into a knowledge graph. Cairn is not affiliated with or endorsed by Graphify Labs.

## Status

Built: a trail of lessons to walk through a codebase, with drawings, code and questions on every stop; a map of every file with filters, paths and what a change would touch; the program's flows step by step; and the older views, from cards of areas down to symbols to plans for a team. All of it works with no agent. With a local agent CLI you are signed in to, Cairn adds explanations, answers to your own questions, a domain view and semantic search.

- [docs/plan/PLAN.md](docs/plan/PLAN.md): milestones, tasks, parallel waves
- [docs/plan/ARCHITECTURE.md](docs/plan/ARCHITECTURE.md): design and hard requirements
- [docs/plan/AGENT_WORKFLOW.md](docs/plan/AGENT_WORKFLOW.md): how coding agents carry out the tasks

## Quickstart

Full steps, graphify setup, the macOS note and uninstalling are in [docs/install.md](docs/install.md).

1. Install the local graphify CLI, which is required (package `graphifyy`, command `graphify`, Python 3.11.5 to 3.14; needs [uv](https://docs.astral.sh/uv/)). Cairn never uses hosted Graphify.

   ```bash
   uv tool install "graphifyy>=0.9.128,<0.10"
   ```

2. Install `cairn`. No release is tagged yet, so for now build from source (Rust 1.88 or newer, Node.js 22 or newer, a C compiler; how to install them on Linux, macOS and Windows is in [docs/install.md](docs/install.md#build-from-source)). These commands work in bash, zsh and PowerShell (in PowerShell, Windows' default execution policy refuses `npm`: type `npm.cmd`, or allow scripts as docs/install.md shows):

   ```bash
   git clone https://github.com/radumarias/cairn.git
   cd cairn
   npm --prefix ui ci
   npm --prefix ui run build
   cargo install --locked --path crates/cairn-cli
   ```

   The last command installs `cairn`. The UI is embedded at compile time, so build it first; if `cargo` runs first, it warns that `ui/dist` is missing and the binary serves a page that says the UI is not built: build the UI and run `cargo` again. From the first release, a shell installer will also be available; see [docs/install.md](docs/install.md).

No API key, account or agent CLI is needed. To use a graphify that is not on `PATH`, set `CAIRN_GRAPHIFY_BIN` to its path.

### Run

```bash
cairn doctor                # checks graphify, uv and the agents (and `.` when it is a repository Cairn has seen)
cairn doctor path/to/repo   # also checks that repository's config and the graph's freshness
cairn serve path/to/repo    # builds the graph if needed and opens the browser
```

`cairn serve` runs graphify on the repository the first time (it writes `graphify-out/` inside the repository), then serves the UI on `127.0.0.1` and opens it. The printed address carries an access token; open it as printed. Options: `--port <port>`, `--no-open`. While it runs, Cairn refreshes the graph when files change. Stop it with Ctrl-C.

`cairn build path/to/repo` builds the graph without serving and prints the node, edge, enrichment and area counts.

In the browser (dark theme by default) there are three tabs:

![A stop of the Learn view: the crates as a drawing, the lesson and its question beside it](docs/images/learn.webp)

- **Learn** is a trail of chapters. Each stop is a short lesson beside a stage that shows a drawing, the map or the code. A question is answered by choosing, or by clicking the line, the file or the part of the drawing it asks for, and a missed one comes back. **Overview**, **Learn** and **Deep dive** set how much a stop says. Your place, answers and notes are kept in the repository's `.cairn/cairn.db`.
  - With no agent and nothing prepared, the chapters come from the graph alone: the lay of the land, follow a request, core ideas and one chapter for each large area.
  - Chapters that also say *why* are written in `.cairn/trail/*.json` and committed. Cairn checks every place they name against the code; `cairn trail check` prints what no longer fits and exits 1, so a team can run it in CI. This repository has eight: `cairn serve .` shows them. [docs/design/learn.md](docs/design/learn.md) describes the files.
  - `cairn trail write`, run in the repository, has your own agent write them: the big picture with the packages in each box, the everyday flows (sending a message, opening a file) before the clever ones, how it stacks, core ideas, find your way and a first change. It works for a repository of any size: when the code does not fit one request, your agent first reads what is in every file (each function and type by name, with what the comments say, and who uses whom) in batches, and then gets one request to plan the chapters and one for each chapter, with the code it tells of. Requests run side by side, 4 at a time unless you say `--jobs N`, and each prints what it brought as it ends. The command says first how many requests it will make, looks up every place an answer names, and leaves out what is not in the code. The result is `.cairn/trail/agent.json`: read it, edit it, commit it. Ctrl-C keeps what is finished and the next run goes on from there. A file that somebody has changed stays as it is unless you add `--replace`.
- **Explore** ([picture](docs/images/explore.webp)) is one map of every file, in layers. The filters are made from what the repository holds (types of file, layers, kinds of symbol, complexity, links, how sure a link is, age). Select a file to see what it uses and what uses it, **What would a change touch?**, the shortest **Path** between two files walked with its code, or the links between two layers. `f` opens the filter, `s` shows the symbols.
- **Flows** ([picture](docs/images/flows.webp)) tells what the program does step by step between its actors, with Play, the arrow keys and the other ways a flow can go.

`/` or **Ctrl+K** (Cmd+K on Mac) searches lessons, files and symbols. `?` lists all keys.

The older views are under **More**:

- **Cards** is the repository as cards, from areas (code that belongs together by its calls and imports) to directories, files and symbols. Click to drill down, Esc to go back up; the side panel's **Info** tab shows the selected symbol's code and relationships, each with graphify's confidence. **Filter** narrows it, and the URL keeps the filter.
- The **Tour** tab beside the cards walks a path step by step; each step moves the canvas, and checkpoints are graded against the graph.
- **Path** draws the route between two symbols and marks its weakest hop. **Diff** marks what the current branch changed and lists what depends on it and the tests to run. **Export** saves the filtered graph as JSON or the canvas as PNG or SVG.
- **Ask** is a conversation with your agent about the code: it replies in sentences, with links to the lines they rest on, knows which symbol you have open, and takes follow-up questions. A sentence without a link is the agent's own word, and the page says so. With no agent Cairn replies from the graph.
- **Start here**, **Paths**, **Trace**, **Change prep**, **Progress** and the **Overview graph** are there too.
- The **Domain** lens shows the product's domains and flows. A local agent builds it ahead of time with `cairn bake path/to/repo`, which writes `.cairn/bundle/` to commit; anyone who serves the repository afterwards sees it with no agent. A large repository is asked about part by part, in as many requests as it takes to show all its code, 4 at a time (`--jobs N`), and then once for the flows that cross the parts. `bake` prints each part as it is done, and at the end how many domains, flows and steps it kept and how many claims it dropped. Ctrl-C, a usage limit or a part that fails keep the parts that are finished, and the next run asks for the rest only. Every domain and step must cite code in the graph, or it is dropped.

A captioned walkthrough of the cards is recorded by `tests/e2e/demo/record.ts`.

Every command except `doctor`, `--help` and `--version` exits with code 3 and the install hint when graphify is missing or too old.

## Working as a team

A lead can give newcomers an onboarding plan as files in the repository. There is no server and no account.

1. The lead runs `cairn plan new onboarding`, edits `.cairn/plans/onboarding.toml`, runs `cairn plan check` and commits the file. `cairn plan pin onboarding` records the code each note was written for, so `check` can warn when the code has moved on. With an agent installed the lead may also walk the plan once and run `cairn bake`, so the lessons come along.
2. A newcomer clones the repository and runs `cairn serve`. The plan is first on the Paths page. Their progress stays in their own `.cairn/cairn.db`.
3. When asked, the newcomer opens Progress, chooses Export, reads what the file holds, saves it and sends it to the lead.
4. The lead saves the files under `.cairn/team/` and opens the team view from the Progress page.

`cairn plan check` prints `<file>:<line>: <message>` for each problem and exits 1 when a plan is unreadable or points at code that is not there, so a team can run it in CI. An outdated note is a warning; `--strict` makes it fail too. `cairn bake` and `cairn serve` report problems in plans and carry on.

Checkouts with LF and with CRLF line endings (Git for Windows' `core.autocrlf=true`) see the same code: a pin, an exported record and a baked lesson made in one stay current in the other. Earlier versions hashed code with CRLF differently. **Upgrading from such a version, where source files have CRLF endings** (a CRLF checkout, or CRLF committed to the repository): pins written there read as outdated once (`cairn plan check` warns; run `cairn plan pin <plan> <step id>...` to confirm them again), progress stored there shows its steps with code as changed once, until each is read again, and a lesson baked there for code whose doc comment or signature spans lines reads as stale once. Files with LF endings only are not affected.

**Upgrading changes the key lessons are cached under, once.** The lesson an earlier version wrote or baked last for a slot is still shown, marked stale ("The code changed after this was written") although its code may be the same. With an agent ready, "Write it again" writes it anew, `cairn bake --narrate-plans` asks again for the lessons of the plan steps, and `cairn bake` then puts what was written in the bundle. An earlier version does not see lessons written by this one: it shows them as stale, or shows its own older copy if its cache or the bundle still holds one, so update a team together.

If the repository's `.gitignore` has the line `.cairn/`, change it to `.cairn/*` and add `!.cairn/plans/` and `!.cairn/bundle/` below it: git cannot re-include a file under an ignored directory. `.cairn/team/` is kept out of git once `cairn serve` has run.

A lead with an agent can fill the bundle with the lesson of every plan step in one go: `cairn bake --narrate-plans` first asks the agent, one call at a time, for each step that has code and no current lesson in the cache, prints how many it will ask for, and stops at the first usage limit the agent reports, baking what it has. Those calls count against your agent subscription, which is why it is a flag; a second run asks only for the lessons still missing. With no agent ready it says so and bakes what the cache holds.

## Development

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd ui && npm run check && npm run lint && npm test
```

The end-to-end tests run the real binary in a browser, on the fixtures and on a copy of this repository; see [tests/e2e/README.md](tests/e2e/README.md).

## Local agents

Optional, for explanations, questions in plain language, the domain view and semantic search: an agent CLI you are already signed in to, such as Claude Code. Cairn uses your existing login and never asks for an API key. Without one, everything else works, and each place that would use it says why it is off.

Explanations are short and a reader waits for them, so Cairn asks Claude Code for Sonnet at low effort for them, and Codex and Gemini for low effort, whatever model your agent is set to. Ask and the domain view keep your agent's own model. To choose, add a section per agent to `.cairn/config.toml`:

```toml
[agent.claude-code]       # also [agent.codex], [agent.gemini], [agent.ollama]
model = "sonnet"          # Ask and the domain view; unset: your agent's own model
effort = "medium"
explain_model = "sonnet"  # explanations and lessons (the default)
explain_effort = "low"    # the default
```

`cairn bake` gives the agent 15 minutes for each request of the domain view, since its answers are large; `[agent] domain_timeout_secs` changes that. If your Claude Code goes through Bedrock, Vertex or a gateway that does not serve the `sonnet` alias, set `explain_model` to a model it does serve. `scripts/bench-narration.sh` times an explanation per model and effort with your own login.

## Licence

Apache-2.0. See [LICENSE](LICENSE).

## Relationship to other projects

Cairn is built on graphify and is not affiliated with or endorsed by Graphify Labs. "graphify" is a mark of Graphify Labs. The idea of learning a codebase through a UI was inspired by Understand-Anything; Cairn shares no code with it.
