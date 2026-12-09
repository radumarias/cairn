#!/usr/bin/env bash
# Manual check of Cairn's Claude Code adapter against a real Claude Code.
#
# Run it as a person signed in to Claude Code with a subscription
# (`claude auth status` shows "loggedIn": true), from anywhere in the repo:
#
#   scripts/try-claude-code.sh
#
# It never passes --bare, never reads or prints a key, and runs claude in an
# empty scratch directory with Cairn's scrubbed environment. It spends about
# six requests of your plan. Paste its output into the pull request; the two
# envelopes it prints can replace the written fixtures in
# crates/cairn-agent/fixtures/claude-code/.
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v "${CAIRN_CLAUDE_BIN:-claude}" >/dev/null 2>&1; then
  echo "claude is not on PATH (or set CAIRN_CLAUDE_BIN)" >&2
  exit 1
fi
echo "== claude --version"
"${CAIRN_CLAUDE_BIN:-claude}" --version
echo
cargo run --quiet -p cairn-agent --example try_claude_code
