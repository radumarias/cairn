#!/usr/bin/env bash
# Regenerate fixtures/graphs/ from fixtures/repos/ with the pinned graphify.
# Deterministic and idempotent: running it twice leaves the same files.
# Needs the local `graphify` CLI (uv tool install graphifyy==0.9.128). No LLM, no key.
set -euo pipefail

PINNED="0.9.128"
ROOT="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
GRAPHIFY="${CAIRN_GRAPHIFY_BIN:-graphify}"

command -v python3 >/dev/null || { echo "python3 not found" >&2; exit 1; }
command -v "$GRAPHIFY" >/dev/null || { echo "graphify not found; run: uv tool install graphifyy==$PINNED" >&2; exit 1; }
got="$("$GRAPHIFY" --version | awk '{print $NF}')"
[ "$got" = "$PINNED" ] || { echo "need graphify $PINNED, found $got" >&2; exit 1; }

# Never let graphify's optional LLM passes start: drop every *API_KEY variable.
for v in $(compgen -e | grep 'API_KEY$' || true); do unset "$v"; done
# Make graphify write to ./graphify-out in the working directory.
unset GRAPHIFY_OUT

# tree name -> extra extract flags
TREES=("rust-notes:--cargo" "py-inventory:" "ts-shapes:")

# name|kind|args...   (queries recorded for T07 to cross-check). Every endpoint
# is a unique symbol name; each query must exit 0 or the script fails.
QUERIES=(
  "rust-notes|path|main|check_title"
  "rust-notes|path|dispatch|save"
  "rust-notes|explain|NoteService"
  "rust-notes|affected|check_title"
  "py-inventory|path|build_demo|apply_tax"
  "py-inventory|explain|Warehouse"
  "py-inventory|affected|apply_tax"
  "ts-shapes|path|report|totalArea"
  "ts-shapes|explain|BaseShape"
  "ts-shapes|affected|totalArea"
)

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home" "$work/out" "$work/logs"
export HOME="$work/home"   # no user config or cache can influence graphify

# Sort keys, drop volatile per-file fields (mtime, seen) and scrub the temp dir.
cat > "$work/norm.py" <<'PY'
import json, sys
src, work = sys.argv[1], sys.argv[2]
DROP = {"mtime", "seen"}
def clean(v):
    if isinstance(v, dict):
        return {k: clean(x) for k, x in v.items() if k not in DROP}
    if isinstance(v, list):
        return [clean(x) for x in v]
    if isinstance(v, str):
        return v.replace(work + "/", "").replace(work, "")
    return v
print(json.dumps(clean(json.load(open(src))), indent=1, sort_keys=True))
PY

for entry in "${TREES[@]}"; do
  name="${entry%%:*}"; flags="${entry#*:}"
  src="$ROOT/fixtures/repos/$name"
  out="$work/out/$name"
  # Extract from a copy so graphify-out never lands in the source tree and
  # absolute paths of the checkout do not leak into the committed graph.
  cp -R "$src" "$work/$name"
  rm -rf "$work/$name/target" "$work/$name/graphify-out"
  # shellcheck disable=SC2086
  (cd "$work/$name" && "$GRAPHIFY" extract . --code-only $flags >/dev/null)
  mkdir -p "$out"
  for f in graph.json manifest.json; do
    python3 -I "$work/norm.py" "$work/$name/graphify-out/$f" "$work" > "$out/$f"
  done
  : > "$out/queries.txt"
  for q in "${QUERIES[@]}"; do
    IFS='|' read -r qn kind a b <<<"$q"
    [ "$qn" = "$name" ] || continue
    echo "\$ graphify $kind $a${b:+ $b}" >> "$out/queries.txt"
    rc=0
    # stdout only is recorded; stderr (machine-specific warnings) goes to a log
    # outside the repo.
    # shellcheck disable=SC2086
    (cd "$work/$name" && "$GRAPHIFY" "$kind" $a ${b:-} 2>>"$work/logs/$name.err") > "$work/q.out" || rc=$?
    if [ "$rc" -ne 0 ]; then
      echo "graphify $kind $a ${b:-} exited $rc in $name; stderr:" >&2
      cat "$work/logs/$name.err" >&2
      exit 1
    fi
    sed "s|$work/||g" "$work/q.out" >> "$out/queries.txt"
    echo >> "$out/queries.txt"
  done
done

# Every tree succeeded: only now touch fixtures/graphs/.
for entry in "${TREES[@]}"; do
  name="${entry%%:*}"
  dest="$ROOT/fixtures/graphs/$name/$PINNED"
  rm -rf "$dest"
  mkdir -p "$dest"
  cp "$work/out/$name/"* "$dest/"
  echo "wrote $dest"
done
