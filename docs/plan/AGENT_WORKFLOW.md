# Agent workflow

How tasks in this repository are carried out by coding agents: which model, which
effort, how the advisor is set, and how several agents work at once without
colliding. Task order and dependencies are in [PLAN.md](PLAN.md).

## Model and effort tiers

Every issue names a model and an effort for the task as a whole, and every subtask
inside it carries its own pair, because a task often mixes mechanical and delicate
parts. The picks are a judgement about the kind of work, not a measurement. If a
task turns out harder than its tier, move up one tier and say so in the pull
request.

| Tier | Model | CLI alias | Effort | Use for |
| --- | --- | --- | --- | --- |
| T1 | `claude-haiku-5-5` | `haiku` | `low` | Mechanical work with a fully specified result: scaffolding, config, fixtures, doc formatting. |
| T2 | `claude-sonnet-5-5` | `sonnet` | `medium` | Implementation against a written contract with tests: adapters, endpoints, UI components, CLI plumbing. |
| T3 | `claude-opus-5-5` | `opus` | `high` | Work with design latitude or subtle correctness: enrichment, curriculum algorithms, map rendering, process and path security, cache invalidation. |
| T4 | `claude-fable-5-2` | `fable` | `high` | Contracts that everything depends on, cross-cutting design, and review at milestone gates. |

Effort defaults differ by model, so always pass effort explicitly. Raise effort by
one step before changing model when a task is the right kind of work but the result
is shallow. A few tasks deviate from their tier's default effort (for example
`sonnet` at `low` for CI); the issue is the authority.

## Advisor: Claude Fable 5.2 for every task

`.claude/settings.json` sets `"advisorModel": "claude-fable-5-2"`, so every Claude
Code session in this repository, and every subagent it starts, has Fable 5.2 as its
advisor, whatever the worker model. Checked against the
[advisor documentation](https://code.claude.com/docs/en/advisor) on 2026-12-09:

- Fable 5.2 is an accepted advisor for Haiku 5.5, Sonnet 5.5, Opus 5.5 and Fable 5.2
  main models, which covers all four tiers.
- When and how much to consult is the worker's call. Claude Code has no setting for
  how often the advisor is used and none for the advisor's effort, so nothing is
  fixed here. Ask for a consultation in the prompt when a task needs one at a
  specific point.
- The minimum expected of every worker: consult before committing to an approach,
  when the same error comes back twice, and before declaring a task done.
- On some plans a Fable advisor bills to usage credits and needs a one-time consent:
  run `/model fable` once and accept. Until then Claude Code silently runs without
  the advisor.
- The advisor needs Claude Code v2.1.321 or later for Fable 5.2 and does not work
  on Amazon Bedrock or Microsoft Foundry.
- To check: run `/advisor` in a session. To override for one session:
  `claude --advisor claude-fable-5-2`.

## Running one task

```bash
git fetch origin && git switch -c task/T07-graph-queries origin/main
claude --model sonnet --effort medium "Do issue #<n>. Read AGENTS.md first."
```

Or start it as the tier agent, which pins the tier's model and effort from its
definition:

```bash
claude --agent cairn-t2-builder "Do issue #<n>."
```

| Tier | Agent | Definition |
| --- | --- | --- |
| T1 | `cairn-t1-mechanic` | `.claude/agents/cairn-t1-mechanic.md` |
| T2 | `cairn-t2-builder` | `.claude/agents/cairn-t2-builder.md` |
| T3 | `cairn-t3-engineer` | `.claude/agents/cairn-t3-engineer.md` |
| T4 | `cairn-t4-architect` | `.claude/agents/cairn-t4-architect.md` |

### Subtasks tagged with a different model

The session runs at the task's model and effort. When a subtask is tagged higher or
lower than the task, do that subtask in its own session on the same branch with the
tagged pair, for example:

```bash
claude --model opus --effort high "Do subtask 3 of issue #<n>. Read AGENTS.md first."
```

An orchestrating session can instead hand the subtask to the matching tier agent as
a subagent and merge the worktree branch it reports. Subtasks tagged lower than the
task may simply be done in the main session; the lower tag is a saving, not a rule.

## Running a wave in parallel

A wave is a dependency level: every issue in wave N depends only on issues in
earlier waves. Issues in one wave own different paths, so they can run at the same
time. An issue does not have to wait for its whole wave: it can start as soon as
the issues under its "Blocked by" are closed.

1. List what is ready: open issues labelled `wave:<n>` whose "Blocked by" issues are
   closed. Issues labelled `serial` run alone; the issue says why.
2. Start one agent per issue. From an orchestrating session, ask Claude to spawn the
   tier agent for each issue as a subagent; the tier agents set
   `isolation: worktree`, so each works in its own git worktree on its own branch.
   From separate terminals, use one `git worktree` per issue instead.
3. Each agent opens one pull request that closes its issue.
4. Merge in any order. Rebase the others if `Cargo.lock` or `ui/package-lock.json`
   conflicts; those are the only expected conflicts.

Rules that keep parallel work safe:

- **Own your paths.** Each issue lists the paths it owns. Do not edit outside them.
- **The contract is frozen inside a wave.** `crates/cairn-core` and
  `api/openapi.yaml` change only through a dedicated pull request labelled
  `contract`, reviewed at tier T4. Need a new field? Open that pull request first.
- **Code to the contract, not to a sibling.** If the crate you depend on is not
  merged yet, use the types in `cairn-core` and the data in `fixtures/`.
- **One branch per issue**, named `task/T<id>-<slug>`.
- **No drive-by refactors.** Note them in the pull request instead.

## Definition of done

- Every acceptance criterion in the issue is met and shown by a test or a command
  in the pull request description.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` pass. For UI work, `npm run check`, `npm run lint` and
  `npm test` pass in `ui/`.
- No hard requirement in [ARCHITECTURE.md](ARCHITECTURE.md) is weakened.
- New behaviour that a later task relies on is written down where that task will
  look: the contract, or ARCHITECTURE.md.

## Writing a new task

Use the "Task" issue template. A task is ready when it states the outcome, checkable
acceptance criteria, subtasks with a model and effort each, the execution block
(model, effort, advisor, wave, blockers, owned paths) and enough context that an
agent with only the issue and the repository can do the work. Give it the labels
`wave:<n>`, `area:<name>`, `model:<alias>`, `effort:<level>` and either
`parallel-ok` or `serial`, then add a row to the task table in [PLAN.md](PLAN.md).
