# Claude Code fixtures

Envelopes that `fake-agent` replays in place of `claude`, so the tests need no
agent and no account. They are compiled into `fake-agent` with `include_str!`.

| File | What it is | Source |
| --- | --- | --- |
| `auth-status-signed-out.json` | `claude auth status`, exit 1 | Recorded from Claude Code 2.1.340 on 2026-12-09 with no login. Home directory paths replaced by `/home/dev`. |
| `call-not-signed-in.json` | `claude -p` with Cairn's flags and no login, exit 1 | Recorded from Claude Code 2.1.340 on 2026-12-09. |
| `auth-status-signed-in.json` | `claude auth status`, exit 0 | Written from the documented fields (`loggedIn`, `authMethod`, `apiProvider`). |
| `call-success.json` | A call that returned `structured_output`, exit 0 | Written from the documented `SDKResultMessage` success shape. |
| `call-schema-failure.json` | `error_max_structured_output_retries`, exit 1 | Written from the documented error shape. |
| `call-limit-reached.json` | A plan limit hit, exit 1 | Written in the shape of the recorded not-signed-in envelope, with `api_error_status` 429. |
| `call-malformed.txt` | Output that is not JSON, exit 0 | Written by hand. |

The written ones stand in until someone signed in with a subscription runs
`scripts/try-claude-code.sh`, which prints the real envelopes for a success and
a schema failure; paste them over these files.

Documentation used (read 2026-12-09):
[headless](https://code.claude.com/docs/en/headless),
[CLI reference](https://code.claude.com/docs/en/cli-reference),
[structured outputs](https://code.claude.com/docs/en/agent-sdk/structured-outputs),
[`SDKResultMessage`](https://code.claude.com/docs/en/agent-sdk/typescript#sdkresultmessage).
