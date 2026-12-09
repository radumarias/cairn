# Cairn: instructions for coding agents

Cairn is a local-first web app that teaches a developer an unfamiliar codebase
through guided paths, an explorable map and graph-checked questions. It is built on
the local `graphify` CLI. It is not affiliated with Graphify Labs.

## Read first

1. `docs/plan/PLAN.md`: milestones, tasks, waves, dependencies.
2. `docs/plan/ARCHITECTURE.md`: design and the hard requirements R1 to R5.
3. `docs/plan/AGENT_WORKFLOW.md`: model and effort per tier, advisor, parallel-work rules.
4. The GitHub issue you were given. It names the paths you own.

## Rules

- Work only inside the paths your issue owns. `crates/cairn-core` and
  `api/openapi.yaml` are the shared contract and change only in a pull request
  labelled `contract`.
- The local `graphify` CLI is required at run. Never add a code path that works
  without it, and never call hosted Graphify.
- Never read, request or store an API key. LLM calls go through the developer's
  local agent CLI by way of `cairn-agent`.
- Take feature ideas from anywhere, but copy no code, assets or data format from
  Understand-Anything.
- Rust: stable toolchain, edition 2024, no `unsafe` without a comment that justifies
  it, errors with `thiserror` in libraries and `anyhow` only in the binary.
- The licence is Apache-2.0. Add a dependency only if its licence is compatible
  with it; GPL, AGPL and LGPL need the owner's agreement first.
- Tests come with the change. Use `fixtures/` and the `fake-agent` binary; tests
  must pass with no agent installed and no network.
- Run at the model and effort your issue names. Subtasks carry their own pair; how
  to run one that differs is in `docs/plan/AGENT_WORKFLOW.md`.
- The advisor is Claude Fable 5.2 for every task. Consult it before committing to an
  approach, when an error repeats, and before you declare the task done; beyond
  that, when and how much is your call.

## Checks

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd ui && npm run check && npm run lint && npm test
```

## Pull requests

One issue, one branch (`task/T<id>-<slug>`), one pull request that says
`Closes #<issue>` and shows how each acceptance criterion was checked.
