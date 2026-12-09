# cairn

Cairn is a local-first web app that teaches a developer an unfamiliar codebase through guided paths, an explorable map and graph-checked questions.

## Status

Planning. No runnable code yet. The plan and its [GitHub issues](https://github.com/radumarias/cairn/issues) are the current output.

- [docs/plan/PLAN.md](docs/plan/PLAN.md): milestones, tasks, parallel waves
- [docs/plan/ARCHITECTURE.md](docs/plan/ARCHITECTURE.md): design and hard requirements
- [docs/plan/AGENT_WORKFLOW.md](docs/plan/AGENT_WORKFLOW.md): how coding agents carry out the tasks

## What it needs to run

- The local [graphify](https://github.com/Graphify-Labs/graphify) CLI, version 0.9.128 or newer in the 0.9 line: `uv tool install graphifyy`. It is required. Cairn does not use hosted Graphify.
- Optional, for explanations and questions in plain language: an agent CLI you are already signed in to, such as Claude Code. Cairn uses your existing login and never asks for an API key.

## Licence

Apache-2.0. See [LICENSE](LICENSE).

## Relationship to other projects

Cairn is built on graphify and is not affiliated with or endorsed by Graphify Labs. "graphify" is a mark of Graphify Labs. The idea of learning a codebase through a UI was inspired by Understand-Anything; Cairn shares no code with it.
