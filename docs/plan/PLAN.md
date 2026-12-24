# Cairn implementation plan

Status: M1 (read-only explorer) is built and passed its gate on 2026-12-09, with notes: see [M1 gate review](#m1-gate-review). [#71](https://github.com/radumarias/cairn/issues/71) is decided: checkpoints may use `INFERRED` calls above a score threshold, and [#69](https://github.com/radumarias/cairn/issues/69) (Cairn's own call resolution) now blocks T21. The UX explorer workspace (UX0 to UX11, [milestone 5](https://github.com/radumarias/cairn/milestone/5)) is built and passed its gate on 2026-12-09, with notes: see [UX gate review](#ux-gate-review). M2 (paths and progress) passed its gate on 2026-12-11, with notes: see [M2 gate review](#m2-gate-review). M3 (narration and Ask via local agents) passed its gate on 2026-12-11, with notes; the manual run with a real Claude Code login is pending ([#137](https://github.com/radumarias/cairn/issues/137)): see [M3 gate review](#m3-gate-review). The team features of M4 (TM0 to TM7 and TM9, epic [#45](https://github.com/radumarias/cairn/issues/45)) passed their gate on 2026-12-11, with notes: see [Teams gate review](#teams-gate-review). Several repositories in one map (MR0 to MR12, epic [#43](https://github.com/radumarias/cairn/issues/43)) passed its gate on 2026-12-12, with notes: a save takes 19 to 26 s to reach the map at the agreed size ([#226](https://github.com/radumarias/cairn/issues/226)); see [System gate review](#system-gate-review). The Learn view (LN0 to LN9, epic [#286](https://github.com/radumarias/cairn/issues/286)) is built as in the prototype the owner approved and passed its gate on 2026-12-24, with notes: see [Learn gate review](#learn-gate-review). Written on 2026-12-09, M2, M3 and teams status on 2026-12-11, systems on 2026-12-12, Learn on 2026-12-24.
Tasks live as GitHub issues; this file is the map of how they fit together.

Companion files: [ARCHITECTURE.md](ARCHITECTURE.md) (design and hard requirements),
[AGENT_WORKFLOW.md](AGENT_WORKFLOW.md) (how coding agents carry out the tasks) and
[AGENTS.md](../../AGENTS.md) (the short rules every agent reads first).

## Goal

Cairn teaches a developer an unfamiliar codebase through a local web UI: a "Start
here" page, an explorable map with semantic zoom, guided learning paths with
checkpoints graded by the graph, tracing between two symbols, explanations in plain
language where every sentence cites a file and line, questions answered from the
graph, and preparation for a first change. The local `graphify` CLI extracts the
code graph; Cairn adds the learning layer on top of it.

## Non-goals

- Running without graphify, or re-implementing graphify's extraction.
- Calling hosted Graphify or any model API directly. No accounts and no keys.
- Editing code. Cairn only reads the repository and writes inside its own `.cairn/`
  directory.
- A hosted service, an IDE plugin or a multi-user server in M1 to M3. Team features
  are an M4 epic that needs product decisions from the owner first.
- Reusing code, assets or data formats from Understand-Anything. It is inspiration
  for feature ideas only.

## Constraints

Set by the project owner on 2026-12-09. They are the hard requirements R1 to R5 in
[ARCHITECTURE.md](ARCHITECTURE.md), and each one is checked by a task in this plan.

| Id | Constraint | Checked by |
| --- | --- | --- |
| R1 | The local `graphify` CLI is a mandatory dependency at run. Cairn refuses to run without a compatible version and prints how to install it. | T05, T13, gate T19 |
| R2 | Hosted Graphify is never used: no hosted API, no Graphify account, no hosted MCP server. | T05 |
| R3 | Model work goes through an agent CLI the developer has already installed and signed in to, Claude Code first, using its own login and configuration. No API key is asked for, read or stored. | T28, T36, T37, gate T40 |
| R4 | Everything except generated prose works with no agent at all. | Gates T19, T27, T40 |
| R5 | Understand-Anything is inspiration only. Nothing from that repository enters this one. | `AGENTS.md`, every gate review |

Also from the owner: this repository is the home of the product, Rust is preferred
where it fits, the UI is Svelte and TypeScript, the licence is Apache-2.0, the work
must be split so it can run in parallel, every task and subtask names a model and
an effort, and Claude Fable 5.2 advises every task.

## Architecture decisions

The reasoning and the details are in [ARCHITECTURE.md](ARCHITECTURE.md).

1. **One Rust binary, local first.** `cairn serve` starts an axum server on
   `127.0.0.1` with the web UI embedded in the binary. Nothing leaves the machine
   except what the developer's own agent CLI sends.
2. **graphify stays an external program.** Cairn finds it on `PATH`, checks the
   version against a supported range (starting at `>=0.9.128, <0.10`), runs
   `graphify extract --code-only` and `graphify update` as child processes, and
   reads `graphify-out/graph.json` (schema version 1). Structure extraction needs
   no model.
3. **Enrichment with tree-sitter.** graphify's nodes carry no symbol kind, end
   line, signature or doc comment, so Cairn adds them per language, Rust first.
4. **The learning layer is deterministic.** Hierarchy, named areas, learning order,
   paths and checkpoint grading are computed from the graph with no model, so they
   are reproducible and free to run.
5. **A model writes prose only, through local agent CLIs.** Narration and Ask call
   the developer's own `claude` (then Codex, Gemini, Ollama) in an empty working
   directory with tools switched off and a JSON schema for the answer. Sentences
   without a valid citation are dropped. Results are cached by content hash.
6. **Contract first.** `crates/cairn-core` and `api/openapi.yaml` are written
   before anything else and change only through pull requests labelled `contract`.
   The UI is built against mock responses, so it does not wait for the server.
7. **UI in Svelte and TypeScript** with Sigma.js for the map and CodeMirror 6 for
   code. Decided by the owner on 2026-12-09.
8. **State in SQLite** at `<repo>/.cairn/cairn.db`. `cairn bake` exports generated
   explanations to `.cairn/bundle/` so a team can commit and share them.
9. **Licence: Apache-2.0**, the same as graphify. Decided by the owner on
   2026-12-09. `LICENSE` is at the repository root, and a new dependency must
   carry a licence compatible with it.

## Open decisions

None of these blocks M1 to M3. The UI stack and the licence were open when this
plan was written and were settled by the owner on 2026-12-09; they are now
decisions 7 and 9 above.

| Decision | Default in this plan | Needed before |
| --- | --- | --- |
| Product name | "Cairn" is a working name and has not been checked for trademark conflicts. | First release |
| Windows support | After M1. CI covers Linux and macOS. | T44 |
| Team features | Hosted or self-hosted, accounts, what is shared. | T45 |

## Model, effort and advisor

Each task names the cheapest model and effort expected to do it well, and each
subtask carries its own pair because tasks mix mechanical and delicate parts. The
picks are a judgement about the kind of work, not a measurement; move up a tier
when a task proves harder, and say so in the pull request.

| Tier | Model | Effort | Use for | Tasks |
| --- | --- | --- | --- | --- |
| T1 | `claude-haiku-5-5` | low | Mechanical work with a fully specified result. | T01 |
| T2 | `claude-sonnet-5-5` | low to medium | Implementation against a written contract with tests. | T02, T04, T05, T06, T07, T10, T11, T12, T13, T15, T16, T17, T18, T22, T23, T24, T25, T26, T29, T30, T31, T33, T35, T36, T37, T38, T39, T41, T42, T44, MR1, MR3, MR10, MR11, MR13, P1, P2, P4, P5, P6, P7, TM2, TM3, TM4, TM5, TM6, TM8, TM9 |
| T3 | `claude-opus-5-5` | high | Design latitude or subtle correctness. | T08, T09, T14, T19, T20, T21, T27, T28, T32, T34, T40, #69, MR2, MR4, MR5, MR6, MR7, MR8, MR9, MR12, MR14, P3, TM1, TM7 |
| T4 | `claude-fable-5-2` | high | Contracts, cross-cutting design, gate reviews. | T03, T43, T45, MR0, TM0 |

**Advisor.** Every task, whatever its worker model, uses Claude Fable 5.2
(`claude-fable-5-2`) as advisor. It is set once for the repository in
`.claude/settings.json` (`advisorModel`). The worker consults it for design
questions, when stuck, and for a review before opening the pull request. Neither
the frequency nor the depth of consultation is fixed: the worker decides, as it
sees fit. Details and the caveats checked on 2026-12-09 are in
[AGENT_WORKFLOW.md](AGENT_WORKFLOW.md).

## Milestones

Each milestone ends in something that runs and has a gate task that proves it.

| Milestone | Ends with | Tasks | Gate |
| --- | --- | --- | --- |
| [M1 Read-only explorer](https://github.com/radumarias/cairn/milestone/1) | Any symbol can be found and traced with no model configured, and Cairn refuses to run without the local graphify CLI. | T01 to T19 (19) | [T19](https://github.com/radumarias/cairn/issues/19) |
| [M2 Paths and progress](https://github.com/radumarias/cairn/milestone/2) | A full learning path runs end to end with no agent configured. | T20 to T27, and #69 (9) | [T27](https://github.com/radumarias/cairn/issues/27) |
| [M3 Narration and Ask via local agents](https://github.com/radumarias/cairn/milestone/3) | Every generated sentence cites a file and line, through a local agent CLI and with no API key. | T28 to T40 (13) | [T40](https://github.com/radumarias/cairn/issues/40) |
| [M4 Reach](https://github.com/radumarias/cairn/milestone/4) | More languages, several repositories, packaging, teams. | T41 to T45 (5), MR0 to MR14 (15), P1 to P7 (7), TM0 to TM9 (10) | [MR12](https://github.com/radumarias/cairn/issues/152), [TM7](https://github.com/radumarias/cairn/issues/170) (the gate of each epic) |
| [M5 Verification](https://github.com/radumarias/cairn/milestone/6) | The live refresh, narration single-flight and the agent runner are checked by TLA+ models, the incremental rebuild by Lean proofs, and tests hold the real code to them; every bug found is filed. | FV1 to FV8 (8), epic [#245](https://github.com/radumarias/cairn/issues/245) | [FV8](https://github.com/radumarias/cairn/issues/253) |
| [M6 Learn](https://github.com/radumarias/cairn/milestone/7) | Cairn opens on a trail of lessons with drawings from the real graph, a map of every file and the program's flows, as in the prototype the owner approved. | LN0 to LN10 (11), epic [#286](https://github.com/radumarias/cairn/issues/286) | [LN9](https://github.com/radumarias/cairn/issues/284) |

## Waves

A wave is a dependency level. Every task in a wave depends only on tasks in earlier waves, and tasks in one wave own different paths, so a whole wave can run at the same time. A task does not have to wait for its wave: it can start as soon as its own blockers are merged. For example T28 (local agents) needs only T03, so M3 work starts in wave 3 beside M1 work.

| Wave | Tasks | Agents at once | Starts when |
| --- | --- | --- | --- |
| 1 | [T01](https://github.com/radumarias/cairn/issues/1) | 1 | The plan pull request is merged |
| 2 | [T02](https://github.com/radumarias/cairn/issues/2), [T03](https://github.com/radumarias/cairn/issues/3), [T04](https://github.com/radumarias/cairn/issues/4) | 3 | Its blockers are merged (T01) |
| 3 | [T05](https://github.com/radumarias/cairn/issues/5), [T06](https://github.com/radumarias/cairn/issues/6), [T08](https://github.com/radumarias/cairn/issues/8), [T10](https://github.com/radumarias/cairn/issues/10), [T11](https://github.com/radumarias/cairn/issues/11), [T28](https://github.com/radumarias/cairn/issues/28) | 6 | Its blockers are merged (T03, T04) |
| 4 | [T07](https://github.com/radumarias/cairn/issues/7), [T09](https://github.com/radumarias/cairn/issues/9), [T14](https://github.com/radumarias/cairn/issues/14), [T15](https://github.com/radumarias/cairn/issues/15), [T16](https://github.com/radumarias/cairn/issues/16), [T17](https://github.com/radumarias/cairn/issues/17), [T29](https://github.com/radumarias/cairn/issues/29), [T30](https://github.com/radumarias/cairn/issues/30), [T31](https://github.com/radumarias/cairn/issues/31), [T32](https://github.com/radumarias/cairn/issues/32), [T33](https://github.com/radumarias/cairn/issues/33), [T41](https://github.com/radumarias/cairn/issues/41), [T42](https://github.com/radumarias/cairn/issues/42) | 13 | Its blockers are merged (T06, T08, T10, T11, T28) |
| 5 | [T12](https://github.com/radumarias/cairn/issues/12), [T20](https://github.com/radumarias/cairn/issues/20), [#69](https://github.com/radumarias/cairn/issues/69), [T22](https://github.com/radumarias/cairn/issues/22), [T23](https://github.com/radumarias/cairn/issues/23), [T25](https://github.com/radumarias/cairn/issues/25), [T26](https://github.com/radumarias/cairn/issues/26), [T34](https://github.com/radumarias/cairn/issues/34), [T38](https://github.com/radumarias/cairn/issues/38) | 9 | Its blockers are merged (T07, T08, T09, T10, T11, T14, T15, T28, T32) |
| 6 | [T13](https://github.com/radumarias/cairn/issues/13), [T18](https://github.com/radumarias/cairn/issues/18), [T21](https://github.com/radumarias/cairn/issues/21), [T35](https://github.com/radumarias/cairn/issues/35), [T37](https://github.com/radumarias/cairn/issues/37) | 5 | Its blockers are merged (T05, T07, T08, T11, T12, T15, T20, T25, #69) |
| 7 | [T19](https://github.com/radumarias/cairn/issues/19), [T24](https://github.com/radumarias/cairn/issues/24), [T36](https://github.com/radumarias/cairn/issues/36), [T39](https://github.com/radumarias/cairn/issues/39) | 4 | Its blockers are merged (T02, T12, T13, T14, T15, T16, T17, T18, T20, T21, T22, T23, T32, T33, T34, T35) |
| 8 | [T27](https://github.com/radumarias/cairn/issues/27), [T43](https://github.com/radumarias/cairn/issues/43), [T44](https://github.com/radumarias/cairn/issues/44) | 3 | Its blockers are merged (T19, T24, T25, T26) |
| 9 | [T40](https://github.com/radumarias/cairn/issues/40), [MR0](https://github.com/radumarias/cairn/issues/140), [MR1](https://github.com/radumarias/cairn/issues/141), [P1](https://github.com/radumarias/cairn/issues/155), [P4](https://github.com/radumarias/cairn/issues/158) | 5 | Its blockers are merged (T27, T36, T37, T38, T39, T43, T44) |
| 10 | [T45](https://github.com/radumarias/cairn/issues/45), [MR2](https://github.com/radumarias/cairn/issues/142), [MR3](https://github.com/radumarias/cairn/issues/143), [MR10](https://github.com/radumarias/cairn/issues/150), [P2](https://github.com/radumarias/cairn/issues/156), [P5](https://github.com/radumarias/cairn/issues/159) | 6 | Its blockers are merged (T40, MR1, MR0, P1, P4) |
| 11 | [MR4](https://github.com/radumarias/cairn/issues/144), [MR5](https://github.com/radumarias/cairn/issues/145), [MR11](https://github.com/radumarias/cairn/issues/151), [P3](https://github.com/radumarias/cairn/issues/157), [P6](https://github.com/radumarias/cairn/issues/160), [TM0](https://github.com/radumarias/cairn/issues/162) | 6 | Its blockers are merged (MR3, MR0, MR10, P1, P2, P4, T45) |
| 12 | [MR6](https://github.com/radumarias/cairn/issues/146), [P7](https://github.com/radumarias/cairn/issues/161), [TM1](https://github.com/radumarias/cairn/issues/163), [TM4](https://github.com/radumarias/cairn/issues/166), [TM5](https://github.com/radumarias/cairn/issues/167), [TM6](https://github.com/radumarias/cairn/issues/168), [TM9](https://github.com/radumarias/cairn/issues/169) | 7 | Its blockers are merged (MR3, MR4, P3, P4, P5, P6, TM0) |
| 13 | [MR7](https://github.com/radumarias/cairn/issues/147), [MR9](https://github.com/radumarias/cairn/issues/149), [TM2](https://github.com/radumarias/cairn/issues/164), [TM3](https://github.com/radumarias/cairn/issues/165) | 4 | Its blockers are merged (MR2, MR5, MR6, TM1) |
| 14 | [MR8](https://github.com/radumarias/cairn/issues/148), [TM7](https://github.com/radumarias/cairn/issues/170) | 2 | Its blockers are merged (MR7, TM2, TM3, TM4, TM5, TM6, TM9) |
| 15 | [MR12](https://github.com/radumarias/cairn/issues/152), [TM8](https://github.com/radumarias/cairn/issues/171) | 2 | Its blockers are merged (MR8, MR9, MR10, MR11, TM7) |
| 16 | [MR13](https://github.com/radumarias/cairn/issues/153), [MR14](https://github.com/radumarias/cairn/issues/154) | 2 | Its blockers are merged (MR12) |
| 17 | [FV1](https://github.com/radumarias/cairn/issues/246), [FV2](https://github.com/radumarias/cairn/issues/247), [FV3](https://github.com/radumarias/cairn/issues/248), [FV4](https://github.com/radumarias/cairn/issues/249), [FV5](https://github.com/radumarias/cairn/issues/250) | 5 | Any time: no blockers |
| 18 | [FV6](https://github.com/radumarias/cairn/issues/251), [FV7](https://github.com/radumarias/cairn/issues/252) | 2 | Its blockers are merged (FV1, FV2, FV3, FV4, FV5) |
| 19 | [FV8](https://github.com/radumarias/cairn/issues/253) | 1 | Its blockers are merged (FV6, FV7) |
| 20 | [LN0](https://github.com/radumarias/cairn/issues/275) | 1 | Any time: no blockers |
| 21 | [LN1](https://github.com/radumarias/cairn/issues/276), [LN2](https://github.com/radumarias/cairn/issues/277), [LN3](https://github.com/radumarias/cairn/issues/278), [LN5](https://github.com/radumarias/cairn/issues/280) | 4 | Its blockers are merged (LN0) |
| 22 | [LN4](https://github.com/radumarias/cairn/issues/279), [LN6](https://github.com/radumarias/cairn/issues/281), [LN7](https://github.com/radumarias/cairn/issues/282), [LN8](https://github.com/radumarias/cairn/issues/283) | 4 | Its blockers are merged (LN3, LN5) |
| 23 | [LN9](https://github.com/radumarias/cairn/issues/284) | 1 | Its blockers are merged (LN1, LN2, LN3, LN4, LN5, LN6, LN7, LN8) |
| 24 | [LN10](https://github.com/radumarias/cairn/issues/285) | 1 | Its blockers are merged (LN9) |

The same list with checkboxes is in the tracking issue [#46](https://github.com/radumarias/cairn/issues/46).

Serial tasks, which run alone:

- T01: every other task builds on the workspace it creates, so it merges alone and first.
- T19: it runs after every other M1 task is merged and fixes integration gaps across their paths, so no other M1 task should be in flight.
- T27: it runs after every other M2 task is merged and fixes integration gaps across their paths, so no other M2 task should be in flight.
- T40: it runs after every other M3 task is merged and fixes integration gaps across their paths, so no other M3 task should be in flight.
- MR12: it runs after every other task of the several-repositories epic ([MR8](https://github.com/radumarias/cairn/issues/148), [MR9](https://github.com/radumarias/cairn/issues/149), [MR10](https://github.com/radumarias/cairn/issues/150), [MR11](https://github.com/radumarias/cairn/issues/151)) is merged and fixes integration gaps across their paths.
- TM0: the contract for the teams epic; nothing else in the epic runs before it and its pull request contains nothing else.
- TM7: it runs after every other task of the teams epic ([TM2](https://github.com/radumarias/cairn/issues/164) to [TM6](https://github.com/radumarias/cairn/issues/168), [TM9](https://github.com/radumarias/cairn/issues/169)) is merged and fixes integration gaps across their paths.
- FV8: it runs after every other task of the verification epic ([FV1](https://github.com/radumarias/cairn/issues/246) to [FV7](https://github.com/radumarias/cairn/issues/252)) is merged and reviews the specs against the code.
- LN0: the contract for the Learn milestone; nothing else in it runs before, and its pull request contains nothing else.
- LN9: it runs after LN1 to LN8 are merged and fixes integration gaps across their paths.

Serial steps inside otherwise parallel tasks: T24 and T36 each begin with a small pull request labelled `contract` that promotes their endpoints in `api/openapi.yaml`. That pull request merges before the rest of the task and before UI work that needs the final shapes. T24's contract pull request does not wait for T21: it can open once T12, T20, T22 and T23 are merged.

## Dependency graph

An arrow points from a task to a task it blocks. Colour is the recommended model: green haiku, blue sonnet, light purple opus, dark purple fable.

```mermaid
flowchart LR
  subgraph W1["Wave 1"]
    T01["T01 scaffold"]:::haiku
  end
  subgraph W2["Wave 2"]
    T02["T02 CI"]:::sonnet
    T03["T03 core contract"]:::fable
    T04["T04 fixtures"]:::sonnet
  end
  subgraph W3["Wave 3"]
    T05["T05 graphify runner"]:::sonnet
    T06["T06 graph adapter"]:::sonnet
    T08["T08 enrichment, Rust"]:::opus
    T10["T10 store"]:::sonnet
    T11["T11 UI scaffold"]:::sonnet
    T28["T28 agent core, Claude Code"]:::opus
  end
  subgraph W4["Wave 4"]
    T07["T07 queries, search"]:::sonnet
    T09["T09 hierarchy, areas"]:::opus
    T14["T14 UI map"]:::opus
    T15["T15 UI node, code"]:::sonnet
    T16["T16 UI start, search"]:::sonnet
    T17["T17 UI trace"]:::sonnet
    T29["T29 Codex adapter"]:::sonnet
    T30["T30 Gemini adapter"]:::sonnet
    T31["T31 Ollama adapter"]:::sonnet
    T32["T32 narration"]:::opus
    T33["T33 Rust concepts"]:::sonnet
    T41["T41 Python enrichment"]:::sonnet
    T42["T42 TS and JS enrichment"]:::sonnet
  end
  subgraph W5["Wave 5"]
    T12["T12 server"]:::sonnet
    T20["T20 curriculum"]:::opus
    I69["#69 call resolution"]:::opus
    T22["T22 checkpoints"]:::sonnet
    T23["T23 progress"]:::sonnet
    T25["T25 UI path player"]:::sonnet
    T26["T26 UI progress"]:::sonnet
    T34["T34 Ask"]:::opus
    T38["T38 UI change prep"]:::sonnet
  end
  subgraph W6["Wave 6"]
    T13["T13 CLI"]:::sonnet
    T18["T18 live refresh"]:::sonnet
    T21["T21 follow a request"]:::opus
    T35["T35 change prep"]:::sonnet
    T37["T37 UI narration, Ask"]:::sonnet
  end
  subgraph W7["Wave 7"]
    T19["T19 M1 gate"]:::opus
    T24["T24 paths API"]:::sonnet
    T36["T36 M3 API"]:::sonnet
    T39["T39 cairn bake"]:::sonnet
  end
  subgraph W8["Wave 8"]
    T27["T27 M2 gate"]:::opus
    T43["T43 multi-repo epic"]:::fable
    T44["T44 packaging epic"]:::sonnet
  end
  subgraph W9["Wave 9"]
    T40["T40 M3 gate"]:::opus
  end
  subgraph W10["Wave 10"]
    T45["T45 teams epic"]:::fable
  end
  T01 --> T02
  T01 --> T03
  T01 --> T04
  T03 --> T05
  T04 --> T05
  T03 --> T06
  T04 --> T06
  T06 --> T07
  T03 --> T08
  T04 --> T08
  T06 --> T09
  T03 --> T10
  T03 --> T11
  T07 --> T12
  T08 --> T12
  T09 --> T12
  T10 --> T12
  T11 --> T12
  T05 --> T13
  T12 --> T13
  T11 --> T14
  T11 --> T15
  T11 --> T16
  T11 --> T17
  T05 --> T18
  T11 --> T18
  T12 --> T18
  T02 --> T19
  T13 --> T19
  T14 --> T19
  T15 --> T19
  T16 --> T19
  T17 --> T19
  T18 --> T19
  T08 --> T20
  T09 --> T20
  T07 --> I69
  T08 --> I69
  T07 --> T21
  T08 --> T21
  I69 --> T21
  T07 --> T22
  T09 --> T22
  T08 --> T23
  T09 --> T23
  T10 --> T23
  T12 --> T24
  T20 --> T24
  T21 --> T24
  T22 --> T24
  T23 --> T24
  T15 --> T25
  T14 --> T26
  T19 --> T27
  T24 --> T27
  T25 --> T27
  T26 --> T27
  T03 --> T28
  T28 --> T29
  T28 --> T30
  T28 --> T31
  T08 --> T32
  T10 --> T32
  T28 --> T32
  T08 --> T33
  T07 --> T34
  T28 --> T34
  T32 --> T34
  T07 --> T35
  T08 --> T35
  T20 --> T35
  T12 --> T36
  T13 --> T36
  T32 --> T36
  T33 --> T36
  T34 --> T36
  T35 --> T36
  T15 --> T37
  T25 --> T37
  T14 --> T38
  T13 --> T39
  T32 --> T39
  T27 --> T40
  T36 --> T40
  T37 --> T40
  T38 --> T40
  T39 --> T40
  T08 --> T41
  T08 --> T42
  T19 --> T43
  T19 --> T44
  T40 --> T45
  classDef haiku fill:#d4f4dd,stroke:#2da44e,color:#000
  classDef sonnet fill:#cfe8ff,stroke:#0969da,color:#000
  classDef opus fill:#e3d5ff,stroke:#8250df,color:#000
  classDef fable fill:#5319e7,stroke:#2b0d80,color:#fff
```

Critical path: T01, T03, T06, T07, T12, T13, T19, T27, T40. These nine tasks sit one per wave from wave 1 to wave 9, so finishing them promptly sets the pace of the whole plan. Since #69 blocks T21, a second chain is just as long: T01, T03, T06, T07, #69, T21, T24, T27, T40.

## Tasks

Model and effort are for the task as a whole; every subtask inside the issue carries its own pair. Every task uses `claude-fable-5-2` as advisor.

### M1 Read-only explorer

| Task | Issue | Wave | Blocked by | Model | Effort | Mode | Owns |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T01 Workspace scaffold | [#1](https://github.com/radumarias/cairn/issues/1) | 1 | none | `claude-haiku-5-5` | low | serial | `Cargo.toml`; `rust-toolchain.toml`; `rustfmt.toml`; `.gitignore`; `crates/*/Cargo.toml`; `crates/*/src/lib.rs` (stubs only); `crates/cairn-cli/src/main.rs` |
| T02 Continuous integration | [#2](https://github.com/radumarias/cairn/issues/2) | 2 | T01 | `claude-sonnet-5-5` | low | parallel-ok | `.github/workflows/` |
| T03 Core contract: shared types and HTTP API | [#3](https://github.com/radumarias/cairn/issues/3) | 2 | T01 | `claude-fable-5-2` | high | parallel-ok | `crates/cairn-core/`; `api/openapi.yaml`; `fixtures/api/`; `docs/plan/ARCHITECTURE.md` (Core model section only) |
| T04 Fixtures: small source trees and their graphs | [#4](https://github.com/radumarias/cairn/issues/4) | 2 | T01 | `claude-sonnet-5-5` | low | parallel-ok | `fixtures/repos/`; `fixtures/graphs/`; `fixtures/README.md`; `scripts/make-fixtures.sh` |
| T05 graphify requirement and runner | [#5](https://github.com/radumarias/cairn/issues/5) | 3 | T03, T04 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-graph/src/engine/` |
| T06 graph.json adapter | [#6](https://github.com/radumarias/cairn/issues/6) | 3 | T03, T04 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-graph/src/load/` |
| T07 Graph queries and search index | [#7](https://github.com/radumarias/cairn/issues/7) | 4 | T06 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-graph/src/query/` |
| T08 Enrichment framework and Rust support | [#8](https://github.com/radumarias/cairn/issues/8) | 3 | T03, T04 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-enrich/` (except `src/concepts/` and `src/lang/python.rs`, `src/lang/typescript.rs`) |
| T09 Hierarchy and named areas | [#9](https://github.com/radumarias/cairn/issues/9) | 4 | T06 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-paths/src/hierarchy/`; `crates/cairn-paths/src/areas/` |
| T10 Store | [#10](https://github.com/radumarias/cairn/issues/10) | 3 | T03 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-store/` (except `src/bundle/`) |
| T11 UI scaffold | [#11](https://github.com/radumarias/cairn/issues/11) | 3 | T03 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/` (except `ui/src/features/*`, which later UI tasks own) |
| T12 Server: graph API, source slices, embedded UI | [#12](https://github.com/radumarias/cairn/issues/12) | 5 | T07, T08, T09, T10, T11 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-server/` (except `src/watch/` and the route files owned by T24 and T36) |
| T13 Command line: serve, build, doctor | [#13](https://github.com/radumarias/cairn/issues/13) | 6 | T05, T12 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-cli/` (except `src/commands/bake.rs`) |
| T14 UI: map with semantic zoom | [#14](https://github.com/radumarias/cairn/issues/14) | 4 | T11 | `claude-opus-5-5` | high | parallel-ok | `ui/src/features/map/` |
| T15 UI: node panel and code view | [#15](https://github.com/radumarias/cairn/issues/15) | 4 | T11 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/node/`; `ui/src/lib/code-view/` |
| T16 UI: Start here and search | [#16](https://github.com/radumarias/cairn/issues/16) | 4 | T11 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/start/`; `ui/src/features/search/` |
| T17 UI: trace | [#17](https://github.com/radumarias/cairn/issues/17) | 4 | T11 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/trace/` |
| T18 Live refresh | [#18](https://github.com/radumarias/cairn/issues/18) | 6 | T05, T11, T12 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-server/src/watch/`; `ui/src/lib/live/` |
| T19 M1 gate: end-to-end test and quickstart | [#19](https://github.com/radumarias/cairn/issues/19) | 7 | T02, T13, T14, T15, T16, T17, T18 | `claude-opus-5-5` | high | serial | `tests/e2e/`; `README.md`; `docs/plan/PLAN.md` (status only) |

### M2 Paths and progress

| Task | Issue | Wave | Blocked by | Model | Effort | Mode | Owns |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T20 Curriculum: learning order and the first paths | [#20](https://github.com/radumarias/cairn/issues/20) | 5 | T08, T09 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-paths/src/order/`; `crates/cairn-paths/src/generators/` (except `follow_request.rs`) |
| #69 Resolve Rust method calls graphify misses, merge crate-name import stubs | [#69](https://github.com/radumarias/cairn/issues/69) | 5 | T07, T08 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-enrich/src/lang/rust.rs` (call sites); `crates/cairn-graph/src/load/` (adding inferred edges) |
| T21 Path: follow a request | [#21](https://github.com/radumarias/cairn/issues/21) | 6 | T07, T08, #69 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-paths/src/entry/`; `crates/cairn-paths/src/generators/follow_request.rs` |
| T22 Checkpoints graded by the graph | [#22](https://github.com/radumarias/cairn/issues/22) | 5 | T07, T09 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-paths/src/checkpoints/` |
| T23 Progress and stale lessons | [#23](https://github.com/radumarias/cairn/issues/23) | 5 | T08, T09, T10 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-paths/src/progress/` |
| T24 Paths and progress API | [#24](https://github.com/radumarias/cairn/issues/24) | 7 | T12, T20, T21, T22, T23 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-server/src/routes/paths.rs`; `crates/cairn-server/src/routes/progress.rs` |
| T25 UI: path player | [#25](https://github.com/radumarias/cairn/issues/25) | 5 | T15 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/paths/` |
| T26 UI: progress page and map overlay | [#26](https://github.com/radumarias/cairn/issues/26) | 5 | T14 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/progress/`; `ui/src/features/map/overlays/progress.ts` |
| T27 M2 gate: a path with no agent | [#27](https://github.com/radumarias/cairn/issues/27) | 8 | T19, T24, T25, T26 | `claude-opus-5-5` | high | serial | `tests/e2e/` (M2 specs); `docs/plan/PLAN.md` (status only) |

### M3 Narration and Ask via local agents

| Task | Issue | Wave | Blocked by | Model | Effort | Mode | Owns |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T28 Local agents: provider core and Claude Code adapter | [#28](https://github.com/radumarias/cairn/issues/28) | 3 | T03 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-agent/` (except `src/providers/codex.rs`, `gemini.rs`, `ollama.rs`); `scripts/try-claude-code.sh` |
| T29 Local agents: Codex CLI adapter | [#29](https://github.com/radumarias/cairn/issues/29) | 4 | T28 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-agent/src/providers/codex.rs` |
| T30 Local agents: Gemini CLI adapter | [#30](https://github.com/radumarias/cairn/issues/30) | 4 | T28 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-agent/src/providers/gemini.rs` |
| T31 Local agents: Ollama adapter for local models | [#31](https://github.com/radumarias/cairn/issues/31) | 4 | T28 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-agent/src/providers/ollama.rs` |
| T32 Narration engine with enforced citations | [#32](https://github.com/radumarias/cairn/issues/32) | 4 | T08, T10, T28 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-narrate/` (except `src/ask/`) |
| T33 Language concept callouts for Rust | [#33](https://github.com/radumarias/cairn/issues/33) | 4 | T08 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-enrich/src/concepts/` |
| T34 Ask: questions answered from the graph | [#34](https://github.com/radumarias/cairn/issues/34) | 5 | T07, T28, T32 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-narrate/src/ask/` |
| T35 Change prep: blast radius, tests, reading list | [#35](https://github.com/radumarias/cairn/issues/35) | 6 | T07, T08, T20 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-paths/src/change/` |
| T36 API for narration, Ask, change prep and agent settings | [#36](https://github.com/radumarias/cairn/issues/36) | 7 | T12, T13, T32, T33, T34, T35 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-server/src/routes/narration.rs`; `crates/cairn-server/src/routes/ask.rs`; `crates/cairn-server/src/routes/change.rs`; `crates/cairn-server/src/routes/agents.rs`; `crates/cairn-cli/src/commands/doctor.rs` (agent section only) |
| T37 UI: narration, Ask panel, agent settings | [#37](https://github.com/radumarias/cairn/issues/37) | 6 | T15, T25 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/lib/narration/`; `ui/src/features/ask/`; `ui/src/features/settings/` |
| T38 UI: change prep | [#38](https://github.com/radumarias/cairn/issues/38) | 5 | T14 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/change/` |
| T39 Share bundle: cairn bake | [#39](https://github.com/radumarias/cairn/issues/39) | 7 | T13, T32 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-store/src/bundle/`; `crates/cairn-cli/src/commands/bake.rs` |
| T40 M3 gate: cited prose through a local agent | [#40](https://github.com/radumarias/cairn/issues/40) | 9 | T27, T36, T37, T38, T39 | `claude-opus-5-5` | high | serial | `tests/e2e/` (M3 specs); `docs/plan/PLAN.md` (status only) |

### M4 Reach

| Task | Issue | Wave | Blocked by | Model | Effort | Mode | Owns |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T41 Python enrichment | [#41](https://github.com/radumarias/cairn/issues/41) | 4 | T08 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-enrich/src/lang/python.rs` |
| T42 TypeScript and JavaScript enrichment | [#42](https://github.com/radumarias/cairn/issues/42) | 4 | T08 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-enrich/src/lang/typescript.rs` |
| T43 Epic: several repositories in one map | [#43](https://github.com/radumarias/cairn/issues/43) | 8 | T19 | `claude-fable-5-2` | high | parallel-ok | `docs/design/multi-repo.md` |
| T44 Epic: packaging and desktop build | [#44](https://github.com/radumarias/cairn/issues/44) | 8 | T19 | `claude-sonnet-5-5` | medium | parallel-ok | `docs/design/packaging.md` |
| T45 Epic: team features | [#45](https://github.com/radumarias/cairn/issues/45) | 10 | T40 | `claude-fable-5-2` | high | parallel-ok | `docs/design/teams.md` |
| MR0 Contract: the system level and the repositories of a system | [MR0](https://github.com/radumarias/cairn/issues/140) | 9 | T43; owner answers to questions 3 and 4 of the design note | `claude-fable-5-2` | high | parallel-ok, contract | `crates/cairn-core/`, `api/openapi.yaml`, `fixtures/api/`, `docs/plan/ARCHITECTURE.md`, and the lines elsewhere that rule 4 of "Changing the contract" allows |
| MR1 Fixtures: two pairs of repositories and their graphs | [MR1](https://github.com/radumarias/cairn/issues/141) | 9 | T43 | `claude-sonnet-5-5` | medium | parallel-ok | `fixtures/repos/system-notes/`, `fixtures/repos/system-shapes/`, `fixtures/graphs/system-notes/`, `fixtures/graphs/system-shapes/`, `scripts/make-fixtures.sh`, `fixtures/README.md`, one new test file under `crates/cairn-graph/tests/` |
| MR2 Declare a system and merge its graphs | [MR2](https://github.com/radumarias/cairn/issues/142) | 10 | MR1 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-cli/src/config.rs`, `crates/cairn-graph/src/engine/merge.rs`, `crates/cairn-graph/src/engine/mod.rs` (the module line and re-exports only), `crates/cairn-graph/src/engine/run.rs` (making `out_dir` usable from `merge.rs`, nothing else) |
| MR3 Load a merged graph | [MR3](https://github.com/radumarias/cairn/issues/143) | 10 | MR0, MR1 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-graph/src/load/` except `augment.rs` |
| MR4 Readers take source roots | [MR4](https://github.com/radumarias/cairn/issues/144) | 11 | MR3 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-enrich/Cargo.toml` (the one dependency line), `crates/cairn-enrich/src/` (signatures and `read_inside`), `crates/cairn-enrich/tests/`, `crates/cairn-enrich/examples/`, `crates/cairn-graph/src/query/neighbours.rs` (the `is_test` rule only), `crates/cairn-narrate/src/narration/input.rs` (`RepoFiles`), `crates/cairn-narrate/tests/`, `crates/cairn-agent/src/runner.rs` (the scratch guard only) with its callers in `crates/cairn-agent/src/provider.rs` and `providers/`, and the call sites in `crates/cairn-server/src/state.rs`, `crates/cairn-server/src/routes/` (where `RepoFiles` and the agent request are built), `crates/cairn-cli/src/commands/build.rs`, `crates/cairn-narrate/src/` and `crates/cairn-paths/src/{change,entry,generators,progress}/` |
| MR5 Hierarchy and areas with a repository level | [MR5](https://github.com/radumarias/cairn/issues/145) | 11 | MR0, MR3 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-paths/src/hierarchy/`, `crates/cairn-paths/src/areas/` |
| MR6 Edges between repositories that graphify leaves as stubs (Rust) | [MR6](https://github.com/radumarias/cairn/issues/146) | 12 | MR3, MR4 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-graph/src/load/augment.rs`, `crates/cairn-enrich/src/calls.rs`, `crates/cairn-enrich/src/lang/rust.rs`, `crates/cairn-graph/src/query/trace.rs` and `crates/cairn-narrate/src/ask/` (the walk through external nodes only), and the lines that call `resolve_crate_imports` and `calls::infer` anywhere in the workspace, tests included (`crates/cairn-server/src/state.rs`, `crates/cairn-cli/src/commands/build.rs`, `crates/cairn-paths/src/generators/follow_request.rs`, the test files of `cairn-graph`, `cairn-enrich` and `cairn-server`) |
| MR7 Serve a system | [MR7](https://github.com/radumarias/cairn/issues/147) | 13 | MR2, MR5, MR6 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-server/src/state.rs`, `crates/cairn-server/src/source.rs`, `crates/cairn-server/src/routes/` except `diff.rs`, `crates/cairn-server/src/watch/mod.rs` (the lines that build a snapshot, so it compiles; nothing else), `crates/cairn-server/tests/`, `crates/cairn-cli/src/commands/`, `crates/cairn-cli/src/main.rs` (help text only), `crates/cairn-cli/tests/` |
| MR8 Live refresh and diff, per repository | [MR8](https://github.com/radumarias/cairn/issues/148) | 14 | MR7 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-server/src/watch/`, `crates/cairn-server/src/routes/diff.rs`, `crates/cairn-cli/src/commands/serve.rs` (where the watcher is started), `crates/cairn-server/tests/` (watch and diff tests) |
| MR9 Paths across repositories | [MR9](https://github.com/radumarias/cairn/issues/149) | 13 | MR5, MR6 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-paths/src/generators/`, `crates/cairn-paths/src/order/`, `crates/cairn-paths/src/checkpoints/`, `crates/cairn-paths/src/entry/` |
| MR10 UI: the system level on the breadcrumb, the canvas and Start here | [MR10](https://github.com/radumarias/cairn/issues/150) | 10 | MR0 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/lib/workspace/`, `ui/src/features/canvas/`, `ui/src/features/start/`, `ui/src/app/Breadcrumb.svelte`, `ui/src/app/ScopeInfo.svelte`, `ui/src/app/FilesTab.svelte` |
| MR11 UI: the system level on the Overview graph, the filters, the diff and the trace | [MR11](https://github.com/radumarias/cairn/issues/151) | 11 | MR10 | `claude-sonnet-5-5` | high | parallel-ok | `ui/src/features/map/`, `ui/src/features/filters/categories/`, `ui/src/features/diff/`, `ui/src/features/trace/`, `ui/src/app/views.ts` |
| MR12 Gate: a system end to end | [MR12](https://github.com/radumarias/cairn/issues/152) | 15 | MR8, MR9, MR10, MR11; owner answer to question 5 of the design note | `claude-opus-5-5` | high | serial, gate | `tests/e2e/` (system specs), `.github/workflows/ci.yml` (the e2e job only), `docs/plan/PLAN.md` (status and gate results only) |
| MR13 Python and TypeScript imports across repositories | [MR13](https://github.com/radumarias/cairn/issues/153) | 16 | MR12 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-graph/src/load/augment.rs`, `fixtures/repos/system-inventory/`, `fixtures/graphs/system-inventory/`, `scripts/make-fixtures.sh` |
| MR14 Lessons from member bundles | [MR14](https://github.com/radumarias/cairn/issues/154) | 16 | MR12 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-store/src/bundle/`, `crates/cairn-narrate/src/narration/input.rs` (the hash only), `crates/cairn-cli/src/commands/serve.rs` (the import call only) |
| P1 Contract: the graphify install and upgrade hints name the supported range | [P1](https://github.com/radumarias/cairn/issues/155) | 9 | T44 | `claude-sonnet-5-5` | medium | parallel-ok, contract | `crates/cairn-core/src/error.rs`, `crates/cairn-core/tests/contract/types.rs` (the graphify command assertions only), `fixtures/api/error.engine_missing.json` and `fixtures/api/error.engine_too_old.json`, `crates/cairn-cli/tests/cli.rs` (the hint assertions only), `crates/cairn-graph/src/engine/mod.rs` (tests only), `.github/workflows/ci.yml` (the R1 step only), `docs/plan/ARCHITECTURE.md` (the two graphify rows), `README.md` (the graphify prerequisite only) |
| P2 `cairn doctor` checks the machine right after install | [P2](https://github.com/radumarias/cairn/issues/156) | 10 | P1 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-cli/src/commands/doctor.rs`, `crates/cairn-cli/src/main.rs` (the `Doctor` arguments only), `crates/cairn-cli/tests/`, `README.md` (the `cairn doctor` lines only) |
| P3 Windows in CI | [P3](https://github.com/radumarias/cairn/issues/157) | 11 | P1, P2; owner decision on Windows (question 2 of the design note) | `claude-opus-5-5` | high | parallel-ok | `.github/workflows/ci.yml`; `.gitattributes`; Windows fixes in the source of any crate except `cairn-core`, either behind `cfg(windows)` or as a change that leaves behaviour on Linux and macOS as it is (for example `crates/cairn-graph/src/engine/`, `crates/cairn-agent/src/runner.rs`, the redirect file and shutdown in `crates/cairn-cli/src/commands/serve.rs`, path handling); the `cfg(unix)` gates and their Windows counterparts in tests in any crate (today: `cairn-agent`, `cairn-cli`, `cairn-enrich`, `cairn-graph`, `cairn-narrate`, `cairn-paths`, `cairn-server`). A fix that would change behaviour on Linux or macOS, or the contract, is a separate issue. |
| P4 Release workflow with `dist` | [P4](https://github.com/radumarias/cairn/issues/158) | 9 | T44 | `claude-sonnet-5-5` | medium | parallel-ok | `dist-workspace.toml`, `.github/workflows/release.yml`, `.github/build-setup.yml`, `crates/cairn-server/build.rs`, `Cargo.toml` (`[profile.dist]` only), `RELEASING.md` |
| P5 Homebrew tap | [P5](https://github.com/radumarias/cairn/issues/159) | 10 | P4; owner creates the tap repository and the `HOMEBREW_TAP_TOKEN` secret (question 4 of the design note) | `claude-sonnet-5-5` | low | parallel-ok | `dist-workspace.toml`, `.github/workflows/release.yml` (regenerated), `.github/workflows/brew-check.yml` |
| P6 Install documentation | [P6](https://github.com/radumarias/cairn/issues/160) | 11 | P1, P2, P4 | `claude-sonnet-5-5` | low | parallel-ok | `docs/install.md`, `README.md` (the Quickstart section) |
| P7 Windows release | [P7](https://github.com/radumarias/cairn/issues/161) | 12 | P3, P4, P5, P6 | `claude-sonnet-5-5` | medium | parallel-ok | `dist-workspace.toml`, `.github/workflows/release.yml` (regenerated), `docs/install.md` (the Windows section) |
| TM0 Contract: plans, progress export, team view | [TM0](https://github.com/radumarias/cairn/issues/162) | 11 | T45 | `claude-fable-5-2` | high | serial, contract | `crates/cairn-core/`, `api/openapi.yaml`, `fixtures/api/`, `ui/src/api/schema.d.ts`, `docs/plan/ARCHITECTURE.md`, and in every other crate and in `ui/` only the lines that set the new fields to their empty values |
| TM1 Plans: read, resolve and compose | [TM1](https://github.com/radumarias/cairn/issues/163) | 12 | TM0 | `claude-opus-5-5` | high | parallel-ok | `crates/cairn-paths/src/plans/`, `crates/cairn-paths/src/lib.rs` (the `pub mod plans;` line), `crates/cairn-paths/Cargo.toml` (the `serde` and `toml` lines), `crates/cairn-paths/src/generators/core_abstractions.rs` (the visibility of `unit_source` only) and `crates/cairn-paths/src/generators/mod.rs` (crate-visible access to what `plans` reads from a `Curriculum`: `unit_source`, `file_lines`, `node`, the hierarchy and the areas; no change of behaviour), `crates/cairn-paths/src/hierarchy/mod.rs` (one read-only lookup), `fixtures/plans/` |
| TM2 Server: serve plans as paths | [TM2](https://github.com/radumarias/cairn/issues/164) | 13 | TM1 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-server/src/routes/paths.rs`, `crates/cairn-server/src/routes/narration.rs` (the guard only), `crates/cairn-server/tests/` (plan tests) |
| TM3 CLI: `cairn plan` | [TM3](https://github.com/radumarias/cairn/issues/165) | 13 | TM1 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-cli/src/commands/plan.rs`, `crates/cairn-cli/src/commands/mod.rs` (one line), `crates/cairn-cli/src/main.rs` (the `Plan` subcommand only), `crates/cairn-cli/src/commands/bake.rs` and `crates/cairn-cli/src/commands/serve.rs` (the plans line only), `crates/cairn-cli/Cargo.toml` (the `toml_edit` line), `crates/cairn-cli/tests/` (plan tests), `README.md` (the "Working as a team" section only) |
| TM4 Progress export, import and the team view over HTTP | [TM4](https://github.com/radumarias/cairn/issues/166) | 12 | TM0 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-paths/src/progress/`, `crates/cairn-server/src/routes/progress.rs`, `crates/cairn-server/src/routes/team.rs`, `crates/cairn-server/src/routes/mod.rs` (the `team` module and its router, two lines), `crates/cairn-server/tests/` (export, import and team tests), `crates/cairn-server/src/serve.rs` (the one call that makes `.cairn/team/.gitignore` at start), `fixtures/team/` |
| TM5 UI: plans in the path list and the player | [TM5](https://github.com/radumarias/cairn/issues/167) | 12 | TM0 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/paths/`, `ui/src/features/start/` (the plan line only) |
| TM6 UI: export, import and the team view | [TM6](https://github.com/radumarias/cairn/issues/168) | 12 | TM0 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/progress/` |
| TM7 Gate: a plan from commit to team view | [TM7](https://github.com/radumarias/cairn/issues/170) | 14 | TM2, TM3, TM4, TM5, TM6, TM9 | `claude-opus-5-5` | high | serial, gate | `tests/e2e/` (team specs), `docs/plan/PLAN.md` (status and review only), `docs/design/teams.md` (the limits paragraph only), and fixes in the paths of TM1 to TM6 and TM9 |
| TM8 `cairn bake --narrate-plans` | [TM8](https://github.com/radumarias/cairn/issues/171) | 15 | TM7 | `claude-sonnet-5-5` | medium | parallel-ok | `crates/cairn-cli/src/commands/bake.rs`, `crates/cairn-cli/src/main.rs` (the `Bake` arguments only), `crates/cairn-cli/tests/` (bake tests), `README.md` (one paragraph) |
| TM9 UI: plans in the Tour tab | [TM9](https://github.com/radumarias/cairn/issues/169) | 12 | TM0 | `claude-sonnet-5-5` | medium | parallel-ok | `ui/src/features/tour/` |

### M5 Verification

Design note: [docs/design/formal-verification.md](../design/formal-verification.md).

| Task | Issue | Wave | Blocked by | Model | Effort | Mode | Owns |
| --- | --- | --- | --- | --- | --- | --- | --- |
| FV1 Model the live refresh loop in TLA+ and check it | [FV1](https://github.com/radumarias/cairn/issues/246) | 17 | none | `claude-opus-5-5` | high | parallel-ok | `verification/tla/watch/`, and `crates/cairn-server/tests/fv_FV1_*.rs` (new: the failing tests that reproduce its counterexamples) |
| FV2 Model narration single-flight and the cache in TLA+ and check it | [FV2](https://github.com/radumarias/cairn/issues/247) | 17 | none | `claude-opus-5-5` | high | parallel-ok | `verification/tla/narration/`, and `crates/cairn-narrate/tests/fv_FV2_*.rs` (new: the failing tests that reproduce its counterexamples) |
| FV3 Model the agent runner's call lock and process lifecycle in TLA+ | [FV3](https://github.com/radumarias/cairn/issues/248) | 17 | none | `claude-opus-5-5` | high | parallel-ok | `verification/tla/runner/`, and `crates/cairn-agent/tests/fv_FV3_*.rs` (new: the failing tests that reproduce its counterexamples) |
| FV4 Prove in Lean that the incremental rebuild equals a full build | [FV4](https://github.com/radumarias/cairn/issues/249) | 17 | none | `claude-opus-5-5` | high | parallel-ok | `verification/lean/`, and `crates/cairn-server/tests/fv_FV4_*.rs` (new: the failing tests that reproduce a gap the proofs find) |
| FV5 Prove pure functions of the watcher and the cache key with Kani | [FV5](https://github.com/radumarias/cairn/issues/250) | 17 | none | `claude-sonnet-5-5` | high | parallel-ok | crates/cairn-server/src/watch/proofs.rs (new) and its one `#[cfg(kani)] mod proofs;` line in `watch/mod.rs`, the pure helpers split out of `Filter::relative` and `names_entry` in `watch/mod.rs`, crates/cairn-narrate/src/narration/proofs.rs (new) and its one `#[cfg(kani)] mod proofs;` line in `narration/mod.rs`, and the `unexpected_cfgs` check-cfg line for `cfg(kani)` under `[workspace.lints.rust]` in the root `Cargo.toml` |
| FV6 Test the real concurrent code under every interleaving (loom, shuttle) | [FV6](https://github.com/radumarias/cairn/issues/251) | 18 | FV1, FV2, FV3, FV5 | `claude-opus-5-5` | high | parallel-ok | crates/cairn-narrate/src/narration/sync.rs (new: the `cfg(cairn_loom)`/`cfg(shuttle)` shim for `Mutex` and `Arc`), the `use` lines that switch `narration/mod.rs` to it, and the `in_flight` join and leave logic of `narration/mod.rs` moved into a function that needs no tokio runtime (public only under those two cfgs), the seam in `watch/mod.rs` through which a test feeds the loop its events and a scripted refresh, `crates/cairn-narrate/tests/single_flight_interleavings.rs`, crates/cairn-server/src/watch/interleavings.rs (new) and its one `#[cfg(test)] mod interleavings;` line in `watch/mod.rs`, `crates/cairn-agent/tests/runner_interleavings.rs`, dev-dependencies in the `Cargo.toml` of those three crates, a `[target.'cfg(cairn_loom)'.dependencies]` entry for loom and a `[target.'cfg(shuttle)'.dependencies]` entry for shuttle in `crates/cairn-narrate/Cargo.toml`, `cfg(cairn_loom)` and `cfg(shuttle)` added to the check-cfg line that FV5 adds to the root `Cargo.toml`, and `Cargo.lock` |
| FV7 Run the specs, proofs and interleaving tests in CI | [FV7](https://github.com/radumarias/cairn/issues/252) | 18 | FV1, FV2, FV3, FV4, FV5 | `claude-sonnet-5-5` | low | parallel-ok | `.github/workflows/verify.yml`, `verification/README.md`, `scripts/verify.sh` |
| FV8 Gate: review the specs against the code and close the epic | [FV8](https://github.com/radumarias/cairn/issues/253) | 19 | FV6, FV7 | `claude-fable-5-2` | high | serial, gate | `verification/`, docs/plan/PLAN.md (the gate result only), the fix for any gap found, in its own pull request |

### M6 Learn

Design note: [docs/design/learn.md](../design/learn.md). The pull requests of this
milestone collect on the branch `claude/project-thread-u672nc`, so `main` keeps the
views it has until the whole of LN0 to LN9 is ready; one pull request then brings
it to `main` for the owner to merge.

```mermaid
flowchart LR
  LN0[LN0 contract] --> LN1[LN1 atlas] & LN2[LN2 chapters from the graph] & LN3[LN3 trail files] & LN5[LN5 Learn view]
  LN3 --> LN4[LN4 Cairn's own chapters]
  LN5 --> LN6[LN6 drawings] & LN7[LN7 Explore] & LN8[LN8 Flows, search]
  LN1 & LN2 & LN4 & LN6 & LN7 & LN8 --> LN9[LN9 gate]
  LN9 --> LN10[LN10 your agent writes chapters]
```

| Task | Issue | Wave | Blocked by | Model | Effort | Mode | Owns |
| --- | --- | --- | --- | --- | --- | --- | --- |
| LN0 Contract: the atlas, the trail and the reader's place in it | [LN0](https://github.com/radumarias/cairn/issues/275) | 20 | none | `claude-fable-5-2` | high | contract, serial | `crates/cairn-core/`; `api/openapi.yaml`; `fixtures/api/`; `ui/src/api/schema.d.ts`; `docs/plan/ARCHITECTURE.md` |
| LN1 Server: the whole codebase in one answer (atlas) | [LN1](https://github.com/radumarias/cairn/issues/276) | 21 | LN0 | `claude-opus-5-6` | high | parallel-ok | `crates/cairn-paths/src/atlas/`; `crates/cairn-server/src/routes/atlas.rs`; `crates/cairn-server/src/source.rs` and `state.rs` (the list of files that may be served) |
| LN2 Chapters from the graph, with no agent | [LN2](https://github.com/radumarias/cairn/issues/277) | 21 | LN0 | `claude-opus-5-6` | high | parallel-ok | `crates/cairn-paths/src/trail/` except `files/`; `crates/cairn-server/src/routes/trail.rs` |
| LN3 Trail files: read, resolve and check `.cairn/trail/` | [LN3](https://github.com/radumarias/cairn/issues/278) | 21 | LN0 | `claude-opus-5-6` | medium | parallel-ok | `crates/cairn-paths/src/trail/files/`; `crates/cairn-cli/src/commands/trail.rs` and its lines in `main.rs` and `commands/mod.rs`; `.gitignore` (the trail line); `fixtures/trails/` |
| LN4 Cairn's own eight chapters as trail files | [LN4](https://github.com/radumarias/cairn/issues/279) | 22 | LN3 | `claude-sonnet-5-6` | medium | parallel-ok | `.cairn/trail/`; `.github/workflows/ci.yml` (one step) |
| LN5 UI: the Learn view | [LN5](https://github.com/radumarias/cairn/issues/280) | 21 | LN0 | `claude-opus-5-6` | high | parallel-ok | `ui/src/features/learn/`; `ui/src/lib/atlas/`; `ui/src/app/` |
| LN6 UI: the drawings of single stops | [LN6](https://github.com/radumarias/cairn/issues/281) | 22 | LN5 | `claude-sonnet-5-6` | high | parallel-ok | `ui/src/features/learn/drawings/` |
| LN7 UI: the Explore view | [LN7](https://github.com/radumarias/cairn/issues/282) | 22 | LN5 | `claude-opus-5-6` | high | parallel-ok | `ui/src/features/atlas/` |
| LN8 UI: the Flows view and search | [LN8](https://github.com/radumarias/cairn/issues/283) | 22 | LN5 | `claude-sonnet-5-6` | medium | parallel-ok | `ui/src/features/flows/`; `ui/src/features/learn/search/` |
| LN9 Gate: the app beside the prototype | [LN9](https://github.com/radumarias/cairn/issues/284) | 23 | LN1, LN2, LN3, LN4, LN5, LN6, LN7, LN8 | `claude-opus-5-6` | high | gate, serial | `tests/e2e/` (learn specs); `README.md`; `docs/plan/PLAN.md` (status and review only); fixes in the paths of LN1 to LN8 |
| LN10 Your agent writes the chapters for any repository | [LN10](https://github.com/radumarias/cairn/issues/285) | 24 | LN9 | `claude-opus-5-6` | high | parallel-ok | `crates/cairn-narrate/src/trail/`; `crates/cairn-cli/src/commands/trail.rs` |

## What can start now

- **Wave 1:** T01 alone, as soon as the pull request that adds this plan is merged.
- **Wave 2:** T02, T03 and T04 together. T03 is the one to protect: six tasks
  (T05, T06, T08, T10, T11, T28) are blocked on it, three of them also on T04.
- **Waves 3 to 6:** five to thirteen tasks are open at once, across the Rust
  crates, the UI (against mocks) and the local-agent work.

## Gate results

Gate tasks record their outcome here.

| Milestone | Gate task | Result | Date |
| --- | --- | --- | --- |
| M1 Read-only explorer | T19 | pass with notes ([#68](https://github.com/radumarias/cairn/pull/68), [review](#m1-gate-review)) | 2026-12-09 |
| M2 Paths and progress | T27 | pass with notes ([#130](https://github.com/radumarias/cairn/pull/130), [review](#m2-gate-review)) | 2026-12-11 |
| M3 Narration and Ask via local agents | T40 | pass with notes; manual run with Claude Code pending ([#136](https://github.com/radumarias/cairn/pull/136), [review](#m3-gate-review)) | 2026-12-11 |
| M4 Reach: team features ([#45](https://github.com/radumarias/cairn/issues/45)) | [TM7](https://github.com/radumarias/cairn/issues/170) | pass with notes ([#186](https://github.com/radumarias/cairn/pull/186), [review](#teams-gate-review)) | 2026-12-11 |
| M4 Reach: several repositories ([#43](https://github.com/radumarias/cairn/issues/43)) | [MR12](https://github.com/radumarias/cairn/issues/152) | pass with notes ([#230](https://github.com/radumarias/cairn/pull/230), [review](#system-gate-review)) | 2026-12-12 |
| UX explorer workspace | [#86](https://github.com/radumarias/cairn/issues/86) (UX11) | pass with notes ([#111](https://github.com/radumarias/cairn/pull/111), [review](#ux-gate-review)) | 2026-12-09 |
| M6 Learn ([#286](https://github.com/radumarias/cairn/issues/286)) | [LN9](https://github.com/radumarias/cairn/issues/284) | pass with notes ([#297](https://github.com/radumarias/cairn/pull/297), [review](#learn-gate-review)) | 2026-12-24 |

### M1 gate review

Reviewed on 2026-12-09 at tier T4 (`claude-fable-5-2`, effort high) on the head of
[#68](https://github.com/radumarias/cairn/pull/68), against R1 to R5 and the gate
statement. Result: **pass with notes**. No hard requirement is violated. One gap
against architecture decision 1 was closed in the review, and three follow-ups are
open.

**Gate statement.** "Any symbol can be found and traced with no model configured,
and Cairn refuses to run without the local graphify CLI."

| Part | Holds | Evidence |
| --- | --- | --- |
| Any symbol can be found | yes | `tests/e2e/m1.spec.ts`, "every symbol in the hierarchy is found by its name and opens": each of the 37 symbols of rust-notes is returned by a search for its label and opens (`getNode`, `getNeighbours`). |
| Any symbol can be traced | yes | "every symbol can be traced from the entry point", added in the review: `getTrace` from `main` answers for every symbol, and each of the 35 other symbols in a source file gets a chain when edges may be walked both ways. A probe of all 1,332 ordered pairs of symbols in both modes, on the recorded graphify output, gave no error. Following edge direction, a pair with no path gets an explicit "no path". |
| With no model configured | yes | The CI job `e2e (graphify, no agent)` fails if `claude`, `codex`, `gemini` or `ollama` is on `PATH`. The `cairn` binary does not link `cairn-agent` or `cairn-narrate`, which are still empty. |
| Refuses to run without graphify | yes | See R1. |

"Traced" means that a trace between two symbols works. It does not mean that every
call chain in the source is in the graph:
[#69](https://github.com/radumarias/cairn/issues/69) (graphify writes no `calls`
edge for a method called on a value) limits which directed traces exist. It does
not block M1, because Cairn shows the edges graphify extracted and says so when
there is no path.

**Hard requirements.**

| Id | Result | Evidence |
| --- | --- | --- |
| R1 | pass | `main.rs` calls `require_engine` before every command but `doctor`. CI step "R1: cairn serve refuses to start without graphify": exit code 3, the hint `uv tool install graphifyy` on stderr, no `graphify-out/` written. Checked by hand: `serve`, `build` and `bake` also exit 3 when a `graphify-out/graph.json` already exists; graphify 0.9.100 gives the upgrade hint and 1.x is refused, both with exit 3. |
| R2 | pass | The hosted address appears in one tracked file, ARCHITECTURE.md, as the thing never to call (test `no_hosted_graphify_url_in_sources`). Cairn runs only `graphify --version`, `extract --code-only [--cargo]` and `update`, with an environment cut down to an allowlist (test `scrubbed_env_drops_keys_and_graphify_vars`). The binary links no TLS stack, so it cannot reach an HTTPS service. |
| R3 | pass | No code reads a key: Cairn's own code reads `CAIRN_GRAPHIFY_BIN`, `PATH` and `GRAPHIFY_OUT` (and `PATHEXT` on Windows) and passes graphify an allowlist with no key in it. `.cairn/config.toml` refuses unknown fields, `api_key` included, and the contract test `no_secrets` fails on a credential field. No agent code is linked in M1, so T40 checks R3 again when it is. |
| R4 | pass for M1 | Start here, search, node, map and trace run in CI with no agent installed. Paths, checkpoints and progress are M2; gate T27 checks them. |
| R5 | pass | The name appears only in `AGENTS.md`, `README.md` and the two plan files. No dependency, asset or file format comes from it: the input format is graphify's `graph.json` and the API is Cairn's own contract. The fixtures are original (`fixtures/README.md`). This is a search of the repository, not a comparison against that project's code. |

**Server checks** (`crates/cairn-server`), by test and by probe of a running server:

- It listens on `127.0.0.1` only.
- A missing or wrong token, a token prefix, and a `Host` that is not `127.0.0.1` or
  `localhost` with the server's port (a rebinding name included) all get `401`.
- No CORS header is sent, and the response carries `Referrer-Policy: no-referrer`.
- `getSource` serves only files the graph or manifest names, after normalisation
  and with links resolved inside the repository root. `..`, absolute paths,
  encoded dots, links that leave the root and unnamed files all get `404`.
  Enrichment confines its reads to the repository root in the same way.

**Closed in the review.** `cairn serve --dev <url>` accepted any host, so the
development proxy could send requests to another machine. It now accepts only
`localhost`, `127.0.0.1` and `[::1]` (`validate_dev`, with tests); the decision is
recorded in ARCHITECTURE.md under "Server and UI".

**Follow-ups.** None blocks M1.

- [#71](https://github.com/radumarias/cairn/issues/71) (decided 2026-12-09, "both"):
  checkpoints may use `INFERRED` `calls` edges with score at least 0.8, shown with
  their confidence; and #69 is done before T21.
- [#69](https://github.com/radumarias/cairn/issues/69): calls through a method on
  a value, and import stubs. Now a wave 5 task that blocks T21.
- [#73](https://github.com/radumarias/cairn/issues/73): findings from running
  Cairn on its own repository (unbalanced areas, raw README on Start here, noisy
  entry points, file nodes left `unknown`).
- [#70](https://github.com/radumarias/cairn/issues/70) (done): `fixtures/graphs/`
  now holds real graphify 0.9.128 output, which the loader, query and enrichment
  tests read. It also added `NodeKind::Variant`, so enum variants are enriched
  and nest under their enum.
- Smaller, no issue yet: the Cargo package node is listed at symbol level though
  graphify gives it no edge.
- Dependency licences are compatible with Apache-2.0. `lightningcss` (MPL-2.0)
  is a build tool of the UI and is not shipped.

### UX gate review

Reviewed on 2026-12-09 at `claude-opus-5-5`, effort high, on
[#111](https://github.com/radumarias/cairn/pull/111). Result: **pass with notes**.

**Gate statement.** "The workspace passes an end-to-end run on the fixtures and on
Cairn's own repository with real graphify and no agent, and a captioned demo video
shows it."

| Part | Holds | Evidence |
| --- | --- | --- |
| End to end on a fixture | yes | `tests/e2e/ux-gate.spec.ts` on a git copy of rust-notes: drill area -> file -> symbol, filter by kind (live count, URL), path tool (6 hops, weakest hop 4, Cairn-inferred 0.80), JSON export of the filtered graph, the three modes, diff mode with blast radius, Follow a request with a graded checkpoint, and the Domain switch's no-agent state. |
| End to end on Cairn itself | yes, with one known issue | The same walk on `git archive HEAD` of this repository (about 4,850 nodes; graphify extracts it in about 6 s). The canvas does not ring a tour step there ([#112](https://github.com/radumarias/cairn/issues/112)); the spec records it and skips that one assertion. |
| Real graphify, no agent | yes | The agent binary variables (`CAIRN_CLAUDE_BIN` and the like) point at a path that does not exist, so no agent is found even where one is on `PATH` (CI also fails if one is); the spec asserts `GET /api/agents` lists the providers and none installed, and no request leaves `127.0.0.1`. |
| Captioned demo video | yes | `tests/e2e/demo/record.ts`: 1440x900, dark, about 2 min 14 s, H.264. The Domain view in it was built ahead of time by `cairn bake` with a scripted stand-in for the agent; the caption says so. |

**Findings filed.** None blocks the milestone; the first two matter on real workspaces.

- [#112](https://github.com/radumarias/cairn/issues/112): nested files get an extra
  path-labelled symbol level, because graphify labels deep file nodes with a path
  suffix and the hierarchy matches the bare name. Hides tour steps and diff marks.
- [#114](https://github.com/radumarias/cairn/issues/114): on Cairn, Follow a request
  walks the rust-notes fixture, and one area tour has 172 steps.
- [#113](https://github.com/radumarias/cairn/issues/113): calls through a module
  path (`commands::serve::run()`) get no `calls` edge.
- [#115](https://github.com/radumarias/cairn/issues/115): polish (raw tour kind
  labels, the Domain view's stale breadcrumb, duplicate search results, canvas
  handles in the accessibility tree, list-like area names).
- From M1: [#73](https://github.com/radumarias/cairn/issues/73)
  (one area holds most of Cairn's crates), closed since.

### M2 gate review

Reviewed on 2026-12-11 at `claude-opus-5-5`, effort high, on
[#130](https://github.com/radumarias/cairn/pull/130), against R1 to R5 and the gate
statement. Result: **pass with notes**. No hard requirement is violated. Three
integration gaps between the M2 tasks were closed in the gate, and three follow-ups
are open.

**Gate statement.** "A full learning path runs end to end with no agent configured."

| Part | Holds | Evidence |
| --- | --- | --- |
| A full learning path | yes | `tests/e2e/m2-gate.spec.ts` (a) on a scratch git copy of rust-notes: Paths is opened from the toolbar, the first path the curriculum lists (Orientation, 5 steps, a checkpoint on each) is walked with keys only: `n` to move, one wrong answer and `r`, then each right answer by its number and `Enter`. Every verdict cites the graph's edge; the server records every step `passed`; the path list reads "5 of 5 read". |
| Progress, and lessons going stale | yes | (b): with the canvas's Progress switch on, `check_title` is edited on disk; after the live refresh the canvas shows a `stale` card without a reload, `GET /api/progress` marks the steps that show it and nothing the learner had not read, the Overview graph's progress overlay loads, and the Progress page lists the lesson; its link (and Continue) opens the player at that step, and reading it clears the mark. |
| Change prep into the player | yes | (c): Change prep from the toolbar, a symbol picked, "Read first" opens its reading list in the player and `n` moves through it. |
| With no agent configured | yes | The server runs with every agent binary variable pointing at a path that does not exist (`serve.ts`); the spec asserts `GET /api/agents` lists the providers and none installed, and that no request leaves `127.0.0.1`. The lesson is the graph's own words (signature, doc comment or graph summary) and the code. CI also fails if an agent is on `PATH`. |

The spec passes with the real graphify 0.9.128 and with the stand-in
(`fake-graphify`); three repeated runs gave the same result.

**Hard requirements.**

| Id | Result | Evidence |
| --- | --- | --- |
| R1 | pass | Unchanged since M1: `main.rs` calls `require_engine` before every command but `doctor`, and the CI step for R1 still runs. Paths, checkpoints and progress are built from the snapshot the local graphify produced; there is no other source. |
| R2 | pass | No new process or address: M2 adds routes over the served snapshot and the store (`.cairn/cairn.db`). `no_hosted_graphify_url_in_sources` still passes; the e2e spec routes every request off `127.0.0.1` to a failure list that must stay empty. |
| R3 | pass for M2 | Paths, checkpoints and progress read no environment variable. `cairn-agent` and `cairn-narrate` are now linked (T36): agent CLIs get an environment cut to an allowlist (`runner::scrub_env`) and no code reads a key, but the gate for that code is T40, which checks R3 again. |
| R4 | pass | Paths, checkpoints, progress and stale lessons run end to end with no agent (above). A step names a narration slot and the player shows the graph's words when there is none; checkpoints are graded by graph edges (`POST /api/checkpoint` returns the edges). |
| R5 | pass | The name still appears only in `AGENTS.md`, `README.md` and the two plan files. The path, step, checkpoint and progress types are Cairn's own contract. A search of the repository, not a comparison against that project's code. |

**Closed in the gate** (small edits outside `tests/e2e/`, allowed to this serial task):

- T26 left `progressCanvasOverlay` unwired, so the default view showed no progress.
  The toolbar now has a Progress switch on Explore
  (`ui/src/features/progress/ProgressToggle.svelte`, `canvas-mode.svelte.ts`). It
  reloads after any accepted `POST /api/progress` or `POST /api/checkpoint` (a
  generic `onPosted` hook in `ui/src/api/client.ts`, so the path player and the
  tour both refresh it; the curriculum is read again only when the graph changes),
  after a live refresh and on coming back to Explore. Canvas overlays may now be a
  background layer (`layer: "under"`): a tour, a diff or change prep keeps its
  badges over the progress marks, and the cards they mark are not faded.
- The path player's keys were missing from the shortcut list. They are listed now,
  and the player uses `viewKeyBlocked` from `features/shortcuts`: no key while
  focus is in a field or a dialog, and none while a modal dialog (search palette,
  shortcut list, welcome) is open wherever focus is. The global keys (`/`, `?`,
  Esc) also wait while a modal is open, and the palette closes on Esc when focus
  has left it (before, Esc there went up a breadcrumb level behind the palette).
- Paths, Progress and Change prep are reachable from the toolbar's More menu; the
  spec reaches them that way.

**Follow-ups.** None blocks M2.

- [#131](https://github.com/radumarias/cairn/issues/131): change prep's reading
  list has the id `change/<node>`, not the `task:` the player expects, so the
  player asks the server first (404), and its steps record no progress (each
  `POST /api/progress` gets 404).
- [#132](https://github.com/radumarias/cairn/issues/132): Paths, Progress and
  Change prep are only under More; Start here has no way into the first path; the
  side-panel Tour and the full-screen player do not link to each other.
- [#133](https://github.com/radumarias/cairn/issues/133): polish: area ids on the
  Progress page, bare area names as Orientation step titles, fixed colours in the
  map's progress overlay, spacing not from tokens.
- The follow-ups of the earlier gates ([#73](https://github.com/radumarias/cairn/issues/73),
  [#112](https://github.com/radumarias/cairn/issues/112) to
  [#115](https://github.com/radumarias/cairn/issues/115)) are closed.

### M3 gate review

Reviewed on 2026-12-11 at `claude-opus-5-5`, effort high, on
[#136](https://github.com/radumarias/cairn/pull/136), against R1 to R5 and the gate
statement. Result: **pass with notes**. No hard requirement is violated. Four
integration gaps between the M3 tasks were closed in the gate. The manual run with
a real Claude Code subscription login could not be done where the gate ran
(`claude` is not signed in there) and is pending:
[#137](https://github.com/radumarias/cairn/issues/137).

**Gate statement.** "Every generated sentence cites a file and line, through a
local agent CLI and with no API key."

| Part | Holds | Evidence |
| --- | --- | --- |
| Every generated sentence cites a file and line | yes | `tests/e2e/m3-gate.spec.ts` on a scratch git copy of rust-notes, with `fake-agent` as Claude Code in its `cite` scenario: it answers each narration and Ask prompt from the prompt's own source blocks and adds one sentence citing a line of that file it was never shown. After each screen, `expectCited` checks every sentence on the page: at least one `file:line` button, the file in the repository, the line inside it and inside source shown to the agent; the planted sentence never shows, and no generated text shows outside a cited sentence. Screens: every lesson of the first path in the player (5 steps, each also cached under the step's slot), the node panel's Explain, Ask (a citation opens the code at that line), change prep's reading list in the player, and a lesson gone stale after an edit on disk, written again. |
| Through a local agent CLI | yes | The server finds the agent through `CAIRN_CLAUDE_BIN` (`GET /api/agents`: `claude-code` installed, signed in, selected; the others not installed) and calls it as a child process; fake-agent records each call (`-p`, the JSON schema, the prompt on stdin). CI still fails if any agent CLI is on `PATH`. |
| With no API key | yes | See R3. |
| Manual run with Claude Code | pending | [#137](https://github.com/radumarias/cairn/issues/137): `scripts/try-claude-code.sh` and the same walk with a subscription login, by the owner. The Claude Code envelopes `fake-agent` replays are still partly written from the documentation (`crates/cairn-agent/fixtures/claude-code/README.md`). |
| Usable with no agent (R4) | yes | A second server with every agent binary variable pointing at nothing: Explore, Start here, the Overview graph, Trace, Progress, every lesson of the first path (the graph's own words, a note that no agent wrote it, and the code), the node panel (code and relationships; Explain says no agent is ready), Ask (the matching part of the graph), change prep and its reading list, Settings ("No agent is ready. Everything else works") and Domains (needs an agent) open with no error, and no generated sentence appears. The M1, UX and M2 gates still pass. |

The spec passes with the real graphify 0.9.128 and with the stand-in
(`fake-graphify`); three repeated runs gave the same result.

**Hard requirements.**

| Id | Result | Evidence |
| --- | --- | --- |
| R1 | pass | Unchanged: `main.rs` calls `require_engine` before every command but `doctor`, and the CI step for R1 still runs. Narration and Ask read the snapshot the local graphify produced and the repository's own files. |
| R2 | pass | No new address: the agent is a local child process, and the e2e spec routes every request off `127.0.0.1` to a failure list that must stay empty. `no_hosted_graphify_url_in_sources` still passes. The binary still links no TLS stack (`ureq` is a dev-dependency of `cairn-cli`'s tests only). |
| R3 | pass, checked again now that `cairn-agent` and `cairn-narrate` are linked | The Claude Code adapter runs `claude -p --output-format=json --json-schema=...` with tools, MCP and slash commands off, and never `--bare` (which would ignore the subscription login): unit test `args_are_the_documented_call_and_never_bare`, `fake-agent` exits 2 on `--bare`, and the gate checks every recorded call. The child's environment is cleared and refilled from `runner::ENV_ALLOWLIST` (home, config and temp directories, `PATH`, locale, proxies and CA files) plus two `CLAUDE_CODE_DISABLE_*` flags; the gate sets `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `OPENAI_API_KEY`, `GEMINI_API_KEY` and `GOOGLE_API_KEY` to a canary in the server's environment, and none of them, nor the canary value, reached the agent. No code reads a key: `crates/cairn-agent/tests/no_api_key.rs` scans every Rust, TypeScript, Svelte and shell source; Cairn's own variable reads are the `CAIRN_*_BIN` overrides, `PATH`, `PATHEXT`, `GRAPHIFY_OUT` and `XDG_RUNTIME_DIR`. Nothing stores a key: the only agent setting is `agent.provider`, a provider id checked against the known ones; the store refuses setting names and values that look like credentials, and `.cairn/config.toml` refuses unknown fields. Nothing asks for one: the gate searches the served HTML, JS and CSS for API-key wording and password fields, the text of every screen in both runs, and every request's headers, URL and body (no `Authorization` header, no key-like field, no canary). Settings and `cairn doctor` point to the agent's own sign-in (`claude auth login`). Only the Claude Code adapter exists; Codex, Gemini and Ollama (T29 to T31) are placeholders reported as not implemented, and each must meet the same checks when it lands. |
| R4 | pass | Above. A lesson, a node and an area are complete with no agent; the slot shows the code's own words at once, also while an agent writes. |
| R5 | pass | The name still appears only in `AGENTS.md`, `README.md` and the two plan files. Narration, citations, prompts and the slot are Cairn's own contract and code. A search of the repository, not a comparison against that project's code. |

**Closed in the gate** (small edits outside `tests/e2e/`, allowed to this serial task):

- Narration was shown nowhere: `NarrationSlot` (T37) had no host. The path
  player's `LessonSlot.svelte` now shows the narration of the step's own slot
  (`step.slot`, so two steps about one node share it, and change prep's reading
  steps, which name node slots, get one too), generated on open, with the old
  per-node signature and doc comment as its fallback (a new `fallbackView`
  snippet). The node panel shows a cached explanation and an "Explain with the
  agent" button: it never starts the agent by itself, since every click on the
  canvas selects a node.
- Settings was reachable only from Ask's gear. It is a route now (`#/settings`),
  in the toolbar's More menu.
- A stale narration showed a badge but could not be written again. The contract
  already allowed it (`POST /api/narration` calls the agent unless the cached
  narration is fresh), so the badge now has "Write it again"; with no agent the
  old narration stays and the slot says so. No contract change.
- `fake-agent` could not stand in for narration or Ask: it always answered
  `{"answer": "hi"}`, which every narration drops. Its new `cite` scenario
  answers from the prompt's source blocks (other schemas get the old answer).
  CI builds it beside `cairn` for the e2e job.
- Also: a race in the UX gate's no-agent Domain check (a `count()` that did not
  wait for the list) that failed now and then.

**Follow-ups.** None blocks M3.

- [#137](https://github.com/radumarias/cairn/issues/137): the manual run with a
  real Claude Code subscription login (pending sub-item of the gate).
- [#138](https://github.com/radumarias/cairn/issues/138): the domain view's
  generated steps cite node ids (each in a file) shown as chips without their
  `file:line`, and the gate does not cover the domain view with an agent.
- [#139](https://github.com/radumarias/cairn/issues/139): slot polish: Explain
  shows with no agent (the UI has no cheap "is an agent ready"), a lesson
  citation opens a second code view, lesson headings with a narration.
- T29 to T31 (Codex, Gemini, Ollama adapters) are open; R3 is checked for them
  when they land.

### Teams gate review

Reviewed on 2026-12-11 at `claude-opus-5-5`, effort high, on
[#186](https://github.com/radumarias/cairn/pull/186), against R1 to R5 and the
outcome of [TM7](https://github.com/radumarias/cairn/issues/170). Result: **pass
with notes**. No hard requirement is violated. Three integration gaps were closed
in the gate; one limit the design note foresaw holds and has an issue
([#187](https://github.com/radumarias/cairn/issues/187)), and one polish
follow-up is open.

**Gate statement.** "One end-to-end run proves the whole of
[the design note](../design/teams.md) with no agent installed."

| Part | Holds | Evidence |
| --- | --- | --- |
| A plan from commit | yes | `tests/e2e/team-gate.spec.ts`, before any server starts: the design note's example plan (`fixtures/plans/onboarding.toml`: a note alone, Orientation and Follow a request included, three steps of the lead's own, a deep dive) is saved as `.cairn/plans/onboarding.toml` in a scratch git copy of rust-notes; `cairn plan check` exits 0 ("plans: 1, 0 problems, 0 warnings"), `cairn plan pin onboarding` pins `store-trait` and `errors`, `cairn plan check --strict` exits 0, and the commit holds the plan file and nothing else. A second checkout is a `git clone` of that commit. |
| First in the Tour tab and on `#/paths` | yes | `listPaths` returns the plan first, with no problem. The Tour tab lists it first, labelled Plan, and opens on its note; `#/paths` lists it first under "From your team", with "Plan · 22 steps"; Start here links it. |
| Walking it shows the notes and a checkpoint | yes | The player walks all 22 steps with keys: the note-only step is drawn without a number and shows its note with no code and no lesson; each of the three notes shows in its "From your team" block; every checkpoint (19, on included steps and on the lead's own) is answered right and its verdict cites the graph. The server records every step `passed` or `read`; the list reads "22 of 22 read". |
| A source edit makes a read step stale | yes | One line inside the `Store` trait is changed in place. After the live refresh `getProgress` marks exactly the steps whose focus holds the trait or the file node `stale` (the plan's `store-trait` and Orientation's store area; `save`, in the same file, stays read); the plan gains exactly one `note_outdated` problem, on that step; the Progress page lists it, linked to the player at that step, where the notice shows above the lead's note; reading it again clears the mark. |
| Export downloads a file | yes | The Progress page's Export, with a name typed, shows the JSON and "This is everything in the file."; Save gives the download `cairn-progress-ana.json`, nothing is written into the repository, and the file holds `schema_version`, `learner`, `exported_on` (a date, no time) and one record per step walked, each with `learner` `local`, and no absolute path. |
| A second checkout imports it | yes | A second `cairn serve` on the clone: the dialog shows the name, the date and "cannot be undone" before anything is merged; the answer is "Added 22, updated 0, kept 0, unknown 0". The records that arrived `stale` match the unedited code there and are stored `read`, the rest as they came, hashes kept; a second import adds nothing and keeps 22. |
| The team view shows the member | yes | With the file copied to `.cairn/team/` of the first checkout, the Progress page's "Team view" link opens `#/progress?view=team`: one row, "Ana", with the file name and date; the plan is the first column, with "1 problem", and reads "20 of 22, 2 changed since" (judged against the edited code); choosing it shows its steps against the member, the edited step "changed since" and none unread, and the problem listed. The lead's own progress is unchanged. |
| Nothing under `.cairn/team/` in `git status` | yes | `git status --porcelain --untracked-files=all` lists nothing there, and `git check-ignore -v` names `.cairn/team/.gitignore` (written by `cairn serve` at start, `*`) as the reason. |
| No agent and no network | yes | Both servers run with every agent binary variable pointing at nothing (`serve.ts`); `GET /api/agents` lists none installed and none selected; every request off `127.0.0.1` is aborted and must stay unlisted; no generated sentence shows on any screen. CI also fails if an agent CLI is on `PATH`. |
| LF pins read in a CRLF checkout | no: holds as the design note feared | A plan pinned and committed in an LF checkout passes `plan check --strict`; in a `git clone -c core.autocrlf=true` of that commit both pins read as outdated and `--strict` exits 1, because `cairn-enrich` hashes the bytes of a span's lines. Written into "Limits worth knowing"; [#187](https://github.com/radumarias/cairn/issues/187) is open against enrichment. Not a hard requirement, and a team can avoid it with `.gitattributes`. |

The spec passes with the real graphify 0.9.128 and with the stand-in
(`fake-graphify`); the M1, UX, M2 and M3 gates and the tour spec still pass.

**Hard requirements.**

| Id | Result | Evidence |
| --- | --- | --- |
| R1 | pass | `cairn plan new`, `check` and `pin` call `require_engine` like every command but `doctor` (`every_plan_subcommand_needs_graphify`), and a plan is only ever resolved against the graph the local graphify wrote: names in the file are matched against that graph's nodes, never read from a file a teammate sent. The team view and Import judge records against the served snapshot only. |
| R2 | pass | Nothing new opens a connection: plans, exports and team files are files on disk, moved by people. The export is made by the server and handed to the browser as a download; Import posts to the local server. `no_hosted_graphify_url_in_sources` still passes; the gate aborts every request off `127.0.0.1` and none was made. |
| R3 | pass | The new code (`cairn_paths::plans`, `progress/team.rs`, `routes/team.rs`, `commands/plan.rs`) reads no environment variable. The export's fields are the step, the state, the hash and a name typed by the person; `no_secrets` checks every schema field, the new ones included. No key is asked for anywhere on the new screens. |
| R4 | pass | The whole flow above ran with no agent: plans, notes, checkpoints on plan steps, staleness, pins, export, import and the team view. A note-only step is never sent to an agent (`a_note_only_step_is_narrated_with_no_agent_call`). |
| R5 | pass | The plan format, the export file and the team view were designed in `docs/design/teams.md` from the issue and this repository. The name still appears only in `AGENTS.md`, `README.md`, `ARCHITECTURE.md`, `PLAN.md` and the two design notes that state it is not used. A search of the repository, not a comparison against that project's code. |

**Closed in the gate** (small edits in the paths of TM3 and TM9, allowed to this serial task):

- `cairn plan pin` wrote the hand-written plan file with a plain `fs::write`, so a
  crash or a full disk could leave it truncated. It now writes a new file beside
  it (`create_new` under a hidden name that changes from run to run and is not
  `*.toml`, so it never writes through an existing file or link, and a leftover
  is neither read as a plan nor blocks a later pin), flushes it, gives it the old
  file's mode (and owner, where allowed), renames it over the plan and flushes the
  directory; a link at the plan's path is replaced, not written through, and
  leftovers of an interrupted pin (older than ten minutes) are removed first. A plan its user cannot
  write, or marked read-only, is refused, as `fs::write` refused it before. Tests: `replace_file_renames_a_new_file_into_place`,
  `replace_file_leaves_the_target_alone_and_cleans_up_when_it_cannot`,
  `pin_refuses_a_read_only_plan`.
- Found by the line-ending experiment: pinning a plan with CRLF endings gave it
  mixed endings (`toml_edit` writes the lines it formats with `\n`). A file whose
  every line ends in CRLF keeps CRLF now (`write_hashes_keeps_crlf_line_endings`).
- The Tour tab's plan row read "20 read· 1 problem": Svelte dropped the space at
  the start of the `{#if}` block. Fixed, and the component test checks the text.

**Follow-ups.** None blocks the gate.

- [#187](https://github.com/radumarias/cairn/issues/187): `content_hash` differs
  between LF and CRLF checkouts, so pins, imported progress, the team view and
  baked lessons do not travel between them. Normalising changes every stored
  hash once, so the owner decides.
- [#188](https://github.com/radumarias/cairn/issues/188): a stale step looks
  unread in the full-screen player, which has no "changed since" notice; Start
  here links the plan's title rather than a Start or Continue link; the team view
  numbers a note-only step.
- [TM8](https://github.com/radumarias/cairn/issues/171) (`cairn bake
  --narrate-plans`) is open; the gate does not depend on it, since R4 holds
  without lessons.

### System gate review

Reviewed on 2026-12-12 at `claude-opus-5-5`, effort high, on
[#230](https://github.com/radumarias/cairn/pull/230), against R1 to R5 and the
outcome of [MR12](https://github.com/radumarias/cairn/issues/152). Result: **pass
with notes**. No hard requirement is violated, and the two-repository system works
end to end with the real graphify and no agent. At the size the owner agreed
(question 5 of [the design note](../design/multi-repo.md): five repositories and
50,000 nodes) the system serves and draws quickly, but a saved file takes 19 to
26 s to reach the map, ten times the two-second line the gate set. As the issue
asks, [#226](https://github.com/radumarias/cairn/issues/226) is filed for
rebuilding only the changed repository's part of the snapshot. Three more findings
are filed; nothing was fixed in the gate.

**Gate statement.** "A system of two repositories works end to end with real
graphify and no agent, the hard requirements hold, and the cost at the agreed
size is measured."

| Part | Holds | Evidence |
| --- | --- | --- |
| The top shows two repositories and the link between them | yes | `tests/e2e/system-gate.spec.ts` on a scratch system directory holding copies of `fixtures/repos/system-notes` (`notes-core` as `core`, `notes-cli` as `cli`, each a git repository), declared in its `.cairn/config.toml`. The canvas reads "notes 2 repositories", with one container each for `repo:cli` and `repo:core`; the one edge between them is marked crossing, and its label ("across repositories", `calls 3`) matches `getHierarchy` of the root (`calls`, `imports_from` and `crate_depends_on` from cli to core, nothing back). |
| Drilling into each shows its areas | yes | Each container's Open goes to `#/explore?in=repo:<name>`, which reads "<name> N areas" and holds exactly that repository's `RepoEntry.areas` (cli 3, core 4) and none of the other's. |
| A file of each opens in the code view | yes | Down from the area that holds the file, card by card, to `cli/src/main.rs` and `core/src/store.rs`: the node panel names the prefixed path and its CodeMirror view shows the file's code (`fn run_app(args: &[String])`, `pub trait Store`); the breadcrumb reads notes, then the repository, and on down. |
| A trace crosses from `cli` to `core` | yes | Trace with `main` (cli/src/main.rs) to `check_title` (core/src/validate.rs): main, run_app, create_note, check_title. Exactly one hop, run_app to create_note (`calls`, INFERRED 0.80, Cairn's own), is marked "Crosses repositories". |
| A saved change in one repository refreshes the map | yes | With the canvas on `core/src/validate.rs`, a new `check_body` function is appended on disk; its card appears by itself after the live refresh, and the notice reads "Graph updated, N nodes changed.". graphify ran exactly `update` of `core` and one `merge-graphs`, and nothing for `cli`. |
| CI runs it in `e2e (graphify, no agent)` | yes | The job runs every spec with graphify 0.9.128 and fails if an agent CLI is on `PATH`; the new step "Summarise the system gate's timings" adds `test-results/system-timing.json` to the job summary. |
| R1 to R4 on the system | yes | See below. |
| Measured at the fixture and at the agreed size | yes, above two seconds at the agreed size | See below; [#226](https://github.com/radumarias/cairn/issues/226). |
| The single-repository suite passes unchanged | yes | No existing spec was edited. The whole suite (81 tests, the M1, UX, M2, M3, teams, tour and tools specs plus the 7 new ones) passes with the real graphify: 80 passed, 1 skipped as before (a rust-notes-only check in the UX gate's Cairn run). The new spec passed five runs in a row, three with the release build. |

**Hard requirements.**

| Id | Result | Evidence |
| --- | --- | --- |
| R1 | pass | `cairn serve <system dir>` with every `PATH` entry that holds a `graphify` removed and `CAIRN_GRAPHIFY_BIN` unset exits 3, prints `uv tool install "graphifyy>=0.9.128,<0.10"`, and leaves no `.cairn/system/` and no member `graphify-out/` (the spec's first test, on its own copy). The merged graph is always `merge-graphs` output: the spec finds `.cairn/system/merged-graph.json` and the wrapper's record of each merge. |
| R2 | pass | `CAIRN_GRAPHIFY_BIN` points at a wrapper that logs each call (arguments, working directory, environment; each record appended in one write, since members run in parallel) and then runs the real graphify. The whole run, start and live refresh, called only `--version`, `extract` (each member, in its own directory), `update` and `merge-graphs` (in `.cairn/system/`): no `global`, `clone`, MCP or other command. The spec aborts every request off `127.0.0.1` and none was made. |
| R3 | pass | The server ran with `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `GRAPHIFY_API_KEY` and `GRAPHIFY_BACKEND` set to canaries and with a scratch `HOME`. No graphify call saw a variable whose name looks like a key or token, any `GRAPHIFY_*` but `GRAPHIFY_OUT`, or a canary value in its environment or arguments; every call saw the scratch `HOME`, and nothing exists under its `.graphify/` afterwards. |
| R4 | pass | Every server in the spec runs with every agent binary variable pointing at nothing and Ollama at a closed port; `GET /api/agents` lists none installed. Everything above, and the large system, ran with no agent. |
| R5 | pass | The spec, the wrapper and the timing script are Cairn's own. The name still appears only in `AGENTS.md`, `README.md`, `ARCHITECTURE.md`, `PLAN.md` and the two design notes that state it is not used; a search of the repository, not a comparison against that project's code. |

**Measurements.** On the 4-core, 15 GB cloud container the gate ran in, which
stands in for a developer laptop; graphify 0.9.128, no agent. "First serve" is
from starting `cairn serve` to its printed address; "save to map" is from writing
the file to the new function's card on that file's canvas in Chromium
(`tests/e2e/system-timing.mjs` for the large system, the spec for the fixture).

| System | Build | First serve | Save to map |
| --- | --- | --- | --- |
| `system-notes`: 2 repositories, 26 nodes, 48 edges, 7 between repositories | debug (as in CI) | 0.75 s, cold (both extracted, merged) | 1.33 s |
| the same | release | 0.70 s, cold | 1.32 s |
| 5 repositories, 52,055 nodes, 179,055 edges, 740 between repositories | release | 35.5 s cold; 19 to 25 s warm | 19.4 s (edit in `tracing`), 22.1 s (`tokio`), 25.4 s (`cargo`), medians of 3 |

The large system: `tokio` (12,614 nodes), `tonic` (13,787), `axum` (4,220),
`tracing` (4,762) and `cargo` (15,280), cloned shallow from their public
repositories on 2026-12-12 and deleted after measuring; the first four depend on
each other in code, so the links are real (`tonic` to `tokio`: 138 calls, 130
imports). `merged-graph.json` is 62 MB, `.cairn/` 112 MB, the members'
`graphify-out/` 157 MB. Once served it is quick: `getRepo` 8 ms, `getHierarchy` 6
ms, and the top of the canvas (five containers of their areas) drawn about 1 s
after the page opens; the Overview graph shows the five repositories and their
links. The exception is the first `getPaths` (10.3 s, [#227](https://github.com/radumarias/cairn/issues/227)).
The server holds 590 MB after start and levels off at about 1.5 GB after a few
refreshes (peak 1.54 GB over six). One save in `tracing` broke down as 0.5 s debounce, 1.9 s
`graphify update tracing`, 3.6 s `merge-graphs` of all five, and about 13 s for
Cairn to load the merged graph and rebuild the whole snapshot; for `cargo`, 7.9 s
of update, 3.4 s of merge and about 14 s of snapshot. A warm start pays an update
of each member (0.4 to 4 s each), one merge (every start re-merges, because
`update` rewrites the member graphs, as MR7 found) and a full snapshot. An earlier
set of runs on the same system gave 12 s for `tracing`, so the times vary between
runs, but never came near two seconds.

**Closed in the gate.** Nothing outside `tests/e2e/`, the CI job and this file:
no integration gap between MR0 and MR11 showed on the fixture system.

**Follow-ups.** None blocks the epic; the first is the owner's call on the target.

- [#226](https://github.com/radumarias/cairn/issues/226): a save takes 19 to 26 s
  to reach the map at 52,055 nodes. Rebuild only the changed repository's part of
  the snapshot (enrichment, inferred calls, hierarchy, areas and the edges that
  cross into it). graphify's own share, `update` of the member plus a
  `merge-graphs` of all, was 5.5 to 11.3 s here and Cairn may not merge by
  itself (R1), so two seconds at this size also needs a graphify-side answer or a
  longer target for systems.
- [#227](https://github.com/radumarias/cairn/issues/227): the first
  `GET /api/paths` after start takes 10.3 s at that size (later calls 8 to 15
  ms), so the Tour tab says "Loading tours..." that long.
- [#228](https://github.com/radumarias/cairn/issues/228): `graph_updated.changed`
  counts nodes whose only difference is graphify's community number, so one added
  function reports 812 to 20,295 nodes changed and the open view reloads. Not
  specific to systems.
- [#229](https://github.com/radumarias/cairn/issues/229): a member whose graph has
  no nodes is merged and served as an empty repository; `build` exits 0. Seen
  when graphify 0.9.128 `update` emptied `cargo`'s graph after a manual graphify
  call from the system directory; Cairn's own calls did not cause it.
- The getDiff `repo` wording fix in `api/openapi.yaml` is being done by the owner
  separately; the gate did not touch the contract.

### Learn gate review

Reviewed on 2026-12-24 at `claude-opus-5-6`, effort high, on
[#297](https://github.com/radumarias/cairn/pull/297), against R1 to R5 and the
outcome of [LN9](https://github.com/radumarias/cairn/issues/284). Result: **pass with
notes**. The review is the author's own: the same agent built LN1 to LN9.

**Gate statement.** "The real binary shows on Cairn and on rust-notes what the
prototype shows, and end to end tests keep it so."

| Part | Holds | Evidence |
| --- | --- | --- |
| Learn is like the prototype | yes | Both opened in Chromium at the same 76 addresses (the start page, 59 stops, the end and the one-page form of each chapter), at 1440x900 dark and light and at 390x844, and the pictures compared. What differs is what the code of the day changes (the prototype holds an older Cairn), and what is under "What differs" in [the design note](../design/learn.md#what-differs). |
| So are Explore, Flows and the search | yes | The same 47 clicks, keys and texts in Explore and 29 in Flows and the search, in the same three sizes. |
| A chapter from start to end, a question of each kind, filters, a path, a flow | yes | `tests/e2e/learn-gate.spec.ts`: 13 tests on a copy of Cairn and a copy of rust-notes. Choose, line, order and part are answered on Cairn, file on rust-notes' map. |
| It works for a codebase nobody wrote about | yes | rust-notes has no trail file: all of its chapters from the graph are walked to the end. A system of two repositories opens with a trail through both (`system-gate.spec.ts`). |
| The older gates pass | yes | 80 passed, 1 skipped as before. The older views moved under "More", so four specs open them by their address; what they check is the same. |

| Id | Result | Evidence |
| --- | --- | --- |
| R1, R2 | pass | The new views read `GET /api/atlas`, `/api/trail` and `/api/ideas`, all made from the graph that the local graphify wrote. The spec aborts every request off `127.0.0.1` and none was made. |
| R3 | pass | Nothing new starts an agent but the reader's own question under "Ask about this stop", which goes through the Ask that M3 checked. |
| R4 | pass | Both servers of the spec run with no agent, and `GET /api/agents` lists none installed. |
| R5 | pass | The views are a port of this project's own prototype. |

**Notes.**

- A question that asks for a file on the map needs a pointer. The rest works with
  the keyboard alone.
- Written lessons age with the code. `cairn trail check` runs in CI and says which
  place is gone, but not when a sentence is no longer true.
- `GET /api/atlas` is 2.7 MB for Cairn (838 files). It is sent once per graph, on
  the same machine.

## Keeping this plan current

- Issues are the source of truth for the status of a task. This file is the source
  of truth for order, ownership and constraints.
- A new task uses the Task issue template and the labels `wave:<n>`,
  `area:<name>`, `model:<alias>`, `effort:<level>` and `parallel-ok` or `serial`,
  and gets a row in the task table here. If it changes dependencies, update the
  graph too.
- A change to a constraint or an architecture decision is a pull request on this
  file and on ARCHITECTURE.md, reviewed at tier T4.
- M4 tasks T43 to T45 are epics: each starts with a design note and is then split
  into tasks with their own waves, models and efforts.
