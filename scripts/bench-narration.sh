#!/usr/bin/env bash
# Times "explain with agent" against a real Claude Code, per model and effort.
#
# Run it as a person signed in to Claude Code (`claude auth status` shows
# "loggedIn": true), from anywhere in the repo, optionally naming the
# repository to take symbols from (default: this one):
#
#   scripts/bench-narration.sh [repo]
#
# Needs graphify on PATH. It never passes --bare, never reads or prints a key,
# and runs claude exactly as `cairn serve` does. It spends about seventeen
# requests of your plan. Paste its output into the pull request.
set -euo pipefail
# A repository named relative to where the script is run, resolved before the
# cd below.
repo="$(CDPATH='' cd -- "${1:-$(dirname "$0")/..}" && pwd)"
cd "$(dirname "$0")/.."
# `cargo run` finds the binary wherever the target directory is
# (`CARGO_TARGET_DIR`, `build.target-dir`).
exec cargo run --quiet --release -p cairn-cli --example bench_narration -- "$repo"
