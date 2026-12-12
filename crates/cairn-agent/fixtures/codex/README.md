# Codex CLI fixtures

Event streams that the adapter tests replay through a fake `codex` script, so
the tests need no agent, no account and no network.

| File | What it is | Source |
| --- | --- | --- |
| `call-success.jsonl` | `codex exec --json` that answered, exit 0 | Written from the documented event shapes (`thread.started`, `turn.started`, `item.completed`, `turn.completed`). |
| `call-limit-reached.jsonl` | A usage limit, exit 1 | Written from the documented `error` and `turn.failed` events; the text is a guess. |
| `call-not-signed-in.jsonl` | No login, exit 1 | Same; the text is a guess. |
| `call-schema-failure.jsonl` | The service refused the schema, exit 1 | Same; the text is a guess. |
| `call-malformed.txt` | Output that is not an event stream, exit 0 | Written by hand. |

No `codex` binary was available when these were written, so none is a
recording. Replace them with real streams when someone with a Codex login runs
`codex exec --json --ephemeral --skip-git-repo-check --output-schema schema.json -`.

Documentation used (read 2026-12-12):
[non-interactive mode](https://developers.openai.com/codex/noninteractive),
[command reference](https://learn.chatgpt.com/docs/developer-commands?surface=cli).
