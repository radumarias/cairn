#!/usr/bin/env bash
# Regenerate fixtures/graphs/ from fixtures/repos/ with the pinned graphify.
# Deterministic and idempotent: running it twice leaves the same files.
# Needs the local `graphify` CLI (uv tool install graphifyy==0.9.128). No LLM, no key.
set -euo pipefail

PINNED="0.9.128"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GRAPHIFY="${CAIRN_GRAPHIFY_BIN:-graphify}"

command -v "$GRAPHIFY" >/dev/null || { echo "graphify not found; run: uv tool install graphifyy==$PINNED" >&2; exit 1; }
got="$("$GRAPHIFY" --version | awk '{print $NF}')"
[ "$got" = "$PINNED" ] || { echo "need graphify $PINNED, found $got" >&2; exit 1; }

# Never let graphify's optional LLM passes start.
for v in $(env | sed -n 's/^\([A-Za-z0-9_]*API_KEY\)=.*/\1/p'); do unset "$v"; done

# tree name -> extra extract flags
TREES=("rust-notes:--cargo" "py-inventory:" "ts-shapes:")

# name|kind|args...   (queries recorded for T07 to cross-check)
QUERIES=(
  "rust-notes|path|main|check_title"
  "rust-notes|path|dispatch|insert"
  "rust-notes|explain|NoteService"
  "rust-notes|affected|check_title"
  "py-inventory|path|build_demo|apply_tax"
  "py-inventory|explain|Warehouse"
  "py-inventory|affected|apply_tax"
  "ts-shapes|path|report|area"
  "ts-shapes|explain|BaseShape"
  "ts-shapes|affected|totalArea"
)

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

for entry in "${TREES[@]}"; do
  name="${entry%%:*}"; flags="${entry#*:}"
  src="$ROOT/fixtures/repos/$name"
  out="$ROOT/fixtures/graphs/$name/$PINNED"
  # Extract from a copy so graphify-out never lands in the source tree and
  # absolute paths of the checkout do not leak into the committed graph.
  cp -R "$src" "$work/$name"
  rm -rf "$work/$name/target" "$work/$name/graphify-out"
  (cd "$work/$name" && "$GRAPHIFY" extract . --code-only $flags >/dev/null)
  mkdir -p "$out"
  # Sort keys and pretty-print so the committed JSON is stable and diffable.
  for f in graph.json manifest.json; do
    python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(json.dumps(d,indent=1,sort_keys=True))' \
      "$work/$name/graphify-out/$f" > "$out/$f"
  done
  : > "$out/queries.txt"
  for q in "${QUERIES[@]}"; do
    IFS='|' read -r qn kind a b <<<"$q"
    [ "$qn" = "$name" ] || continue
    echo "\$ graphify $kind $a ${b:-}" >> "$out/queries.txt"
    # Strip the temp dir so the recorded text is identical across runs.
    (cd "$work/$name" && "$GRAPHIFY" "$kind" $a ${b:-} 2>&1 || true) | sed "s|$work/||g" >> "$out/queries.txt"
    echo >> "$out/queries.txt"
  done
  echo "wrote $out"
done
