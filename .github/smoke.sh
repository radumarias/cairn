#!/usr/bin/env bash
# Smoke test of one built cairn binary. Used by .github/workflows/smoke.yml.
#   smoke.sh nograph <cairn> <version> <fixture-repo>   graphify must NOT be on PATH
#   smoke.sh full    <cairn> <version> <fixture-repo>   graphify must be on PATH
set -euo pipefail
mode=$1 cairn=$2 version=$3 fixture=$4

test "$("$cairn" --version)" = "cairn $version"
echo "ok: --version prints $version"

work=$(mktemp -d)
cp -R "$fixture" "$work/repo"
repo=$work/repo
serve_pid=
cleanup() { [ -z "$serve_pid" ] || kill "$serve_pid" 2>/dev/null || true; rm -rf "$work"; }
trap cleanup EXIT

case $mode in
nograph)
  if command -v graphify >/dev/null; then echo "graphify is on PATH"; exit 1; fi
  # No `timeout` command: it is not on the macOS runners.
  "$cairn" serve "$repo" --no-open --port 0 >"$work/out" 2>"$work/err" &
  serve_pid=$!
  for _ in $(seq 1 60); do kill -0 "$serve_pid" 2>/dev/null || break; sleep 1; done
  if kill -0 "$serve_pid" 2>/dev/null; then echo "cairn serve did not exit"; exit 1; fi
  set +e
  wait "$serve_pid"
  code=$?
  set -e
  serve_pid=
  cat "$work/out" "$work/err"
  test "$code" -eq 3 || { echo "expected exit 3, got $code"; exit 1; }
  grep -F 'uv tool install' "$work/err"
  echo "ok: exit 3 without graphify, install hint printed"
  ;;
full)
  command -v graphify >/dev/null
  "$cairn" build "$repo"
  echo "ok: cairn build"
  "$cairn" serve "$repo" --no-open --port 0 >"$work/out" 2>&1 &
  serve_pid=$!
  url=
  for _ in $(seq 1 60); do
    url=$(grep -Eo 'http://127\.0\.0\.1:[0-9]+/[^[:space:]]+' "$work/out" | head -1 || true)
    [ -n "$url" ] && break
    kill -0 "$serve_pid" 2>/dev/null || { cat "$work/out"; echo "cairn serve exited"; exit 1; }
    sleep 1
  done
  [ -n "$url" ] || { cat "$work/out"; echo "no URL printed"; exit 1; }
  # The URL carries the access token as its first path segment.
  curl -fsS "$url" -o "$work/page.html"
  if grep -q 'The Cairn UI is not built' "$work/page.html"; then echo "placeholder page served"; exit 1; fi
  grep -qi '<script' "$work/page.html" || { echo "page has no script: not the UI"; exit 1; }
  echo "ok: tokened URL serves the real UI"
  ;;
*) echo "unknown mode $mode"; exit 2 ;;
esac
