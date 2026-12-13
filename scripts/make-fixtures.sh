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
for v in $(compgen -e | grep -E 'API_KEY$|_TOKEN$|_SECRET$' || true); do unset "$v"; done
# Make graphify write to ./graphify-out in the working directory.
unset GRAPHIFY_OUT

# tree name -> extra extract flags
TREES=("rust-notes:--cargo" "py-inventory:" "ts-shapes:")

# system dir -> "short=member-dir" pairs (staged under the short names, so the
# merged graph's repository tags are core, cli, lib and app) and extract flags.
SYSTEMS=("system-notes:core=notes-core,cli=notes-cli:--cargo" "system-shapes:lib=shapes-lib,app=shapes-app:" "system-inventory:core=inventory-core,app=inventory-app:")

# name|kind|args...   (queries recorded for cairn-graph to cross-check). Every
# endpoint is a unique symbol name; each query must exit 0 or the script fails.
# `path` runs `graphify path A B --undirected`; `callers` runs
# `graphify explain X --all` and keeps its incoming `calls` connections. Both
# also write a check line that cairn-graph's query test reads (see checks.py).
QUERIES=(
  "rust-notes|path|main|check_title"
  "rust-notes|path|dispatch|check_title"
  "rust-notes|callers|check_title"
  "rust-notes|explain|NoteService"
  "rust-notes|affected|check_title"
  "py-inventory|path|build_demo|apply_tax"
  "py-inventory|callers|apply_tax"
  "py-inventory|explain|Warehouse"
  "py-inventory|affected|apply_tax"
  "ts-shapes|path|report|totalArea"
  "ts-shapes|callers|totalArea"
  "ts-shapes|explain|BaseShape"
  "ts-shapes|affected|totalArea"
  "notes-core|callers|check_title"
  "notes-cli|callers|check_args"
  "shapes-lib|callers|totalArea"
  "shapes-app|callers|report"
  "inventory-core|callers|restock"
  "inventory-app|callers|low_stock"
)

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home" "$work/out" "$work/logs"
# Keep the toolchains findable, then hide the user config and caches from graphify.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export HOME="$work/home"
real_work="$(cd "$work" && pwd -P)"   # macOS: /var/... resolves to /private/var/...

# Sort keys, drop volatile per-file fields (mtime, seen) and scrub the temp dir.
cat > "$work/norm.py" <<'PY'
import json, sys
src, work, real = sys.argv[1], sys.argv[2], sys.argv[3]
DROP = {"mtime", "seen"}
def clean(v):
    if isinstance(v, dict):
        return {clean(k): clean(x) for k, x in v.items() if k not in DROP}
    if isinstance(v, list):
        return [clean(x) for x in v]
    if isinstance(v, str):
        for w in (real, work):
            v = v.replace(w + "/", "").replace(w, "")
        return v
    return v
print(json.dumps(clean(json.load(open(src))), indent=1, sort_keys=True))
PY

# Turn one recorded graphify answer into a check line for cairn-graph:
#   path <from id> <to id> <hops|->      callers <id> <id,id,...|->
# graphify answers with labels; ids come from `graphify explain` (the node
# graphify itself picked), and a caller label is resolved by file and line.
cat > "$work/checks.py" <<'PY'
import json, re, sys
kind, graph, out = sys.argv[1], sys.argv[2], sys.argv[3]
explains = sys.argv[4:]
def explained(path):
    t = open(path).read()
    m = re.search(r"^\s*ID:\s+(\S+)\s*$", t, re.M)
    n = re.search(r"^\s*Node:\s+(.+?)\s*$", t, re.M)
    if not m or not n: sys.exit(f"no Node or ID line in {path}")
    return m.group(1), n.group(1)
def line_of(n):
    m = re.fullmatch(r"L(\d+)", n.get("source_location") or "")
    return int(m.group(1)) if m else None
text = open(out).read()
if kind == "path":
    (a, la), (b, lb) = (explained(p) for p in explains)
    m = re.search(r"Shortest path \((\d+) hops?\):?\s*\n\s*(.+?)\s*$", text, re.M)
    if m:
        hops, route = m.group(1), m.group(2)
        # `explain` must have picked the nodes `path` ran between.
        if not (route.startswith(la + " ") and route.endswith(" " + lb)):
            sys.exit(f"graphify path ran {route!r}, not from {la} to {lb}")
    elif re.match(r"No (\w+ )?path", text): hops = "-"
    else: sys.exit("unrecognised graphify path output:\n" + text)
    print(f"path {a} {b} {hops}")
elif kind == "callers":
    target = explained(out)[0]
    located = [(line_of(n), n) for n in json.load(open(graph))["nodes"]]
    ids = set()
    for row in text.splitlines():
        if not re.match(r"\s*<-- .* \[calls\] ", row): continue
        # Every incoming `calls` connection must be read; none is skipped.
        m = re.fullmatch(r"\s*<-- (.+?) \[calls\] \[[^\]]+\] (\S+):L(\d+)\s*", row)
        if not m: sys.exit(f"unreadable calls connection: {row.strip()}")
        lab, f, ln = m.groups()
        c = [(l, n["id"]) for l, n in located if n.get("label") == lab
             and n.get("source_file") == f and l is not None and l <= int(ln)]
        if not c: sys.exit(f"caller {lab} at {f}:L{ln} matches no node")
        best = max(l for l, _ in c)
        c = [i for l, i in c if l == best]
        if len(c) != 1: sys.exit(f"caller {lab} at {f}:L{ln} is ambiguous")
        ids.add(c[0])
    print(f"callers {target} {','.join(sorted(ids)) or '-'}")
else:
    sys.exit(f"no check for {kind}")
PY

# run <stdout file> <graphify args...>, in the tree copy $name. stdout only is
# recorded; stderr (machine-specific warnings) goes to a log outside the repo.
run() {
  local to="$1" rc=0; shift
  (cd "$work/$name" && "$GRAPHIFY" "$@" 2>>"$work/logs/$name.err") > "$to" || rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "graphify $* exited $rc in $name; stderr:" >&2
    cat "$work/logs/$name.err" >&2
    exit 1
  fi
}

# record_queries <out dir>: run the QUERIES of tree/member $name, write queries.txt.
record_queries() {
  local out="$1" q qn kind a b cmd g
  : > "$out/queries.txt"
  grep -q "^$name|" <<<"$(printf '%s\n' "${QUERIES[@]}")" || { echo "no QUERIES entry for $name" >&2; exit 1; }
  for q in "${QUERIES[@]}"; do
    IFS='|' read -r qn kind a b <<<"$q"
    [ "$qn" = "$name" ] || continue
    case "$kind" in
      path) cmd=(path "$a" "$b" --undirected) ;;
      callers) cmd=(explain "$a" --all) ;;
      *) cmd=("$kind" "$a" ${b:+"$b"}) ;;
    esac
    run "$work/q.out" "${cmd[@]}"
    # The raw answer is kept as `#` comments, so the query test skips it.
    { echo "# \$ graphify ${cmd[*]}"
      sed -e "s|$real_work/||g" -e "s|$work/||g" -e 's/^/# /' -e 's/ *$//' "$work/q.out"
    } >> "$out/queries.txt"
    g="$work/$name/graphify-out/graph.json"
    case "$kind" in
      path)
        run "$work/a.out" explain "$a"
        run "$work/b.out" explain "$b"
        python3 -I "$work/checks.py" path "$g" "$work/q.out" "$work/a.out" "$work/b.out" >> "$out/queries.txt" ;;
      callers)
        python3 -I "$work/checks.py" callers "$g" "$work/q.out" >> "$out/queries.txt" ;;
    esac
    echo >> "$out/queries.txt"
  done
}

for entry in "${TREES[@]}"; do
  name="${entry%%:*}"; flags="${entry#*:}"
  src="$ROOT/fixtures/repos/$name"
  out="$work/out/$name"
  # Extract from a copy so graphify-out never lands in the source tree and
  # absolute paths of the checkout do not leak into the committed graph.
  cp -R "$src" "$work/$name"
  rm -rf "$work/$name/target" "$work/$name/graphify-out" "$work/$name/.pytest_cache" "$work/$name/node_modules"
  find "$work/$name" -name __pycache__ -type d -prune -exec rm -rf {} +
  # shellcheck disable=SC2086
  (cd "$work/$name" && "$GRAPHIFY" extract . --code-only $flags >/dev/null)
  mkdir -p "$out"
  for f in graph.json manifest.json; do
    python3 -I "$work/norm.py" "$work/$name/graphify-out/$f" "$work" "$real_work" > "$out/$f"
  done
  record_queries "$out"
  # Checked after the queries, so a temp path in graphify's answers is caught too.
  if grep -rqF -e "$work" -e "$real_work" "$out"; then echo "temp path leaked into $name output" >&2; exit 1; fi
done

# Systems: extract each member on its own, stage the normalised graphs under the
# short names (graphify tags a merged node with the staging directory's name),
# merge in declared order and normalise the result.
for entry in "${SYSTEMS[@]}"; do
  sys="${entry%%:*}"; rest="${entry#*:}"; members="${rest%%:*}"; flags="${rest#*:}"
  out="$work/out/$sys"
  mkdir -p "$out" "$work/stage/$sys"
  inputs=()
  IFS=',' read -r -a pairs <<<"$members"
  for pair in "${pairs[@]}"; do
    short="${pair%%=*}"; dir="${pair#*=}"
    cp -R "$ROOT/fixtures/repos/$sys/$dir" "$work/$dir"
    rm -rf "$work/$dir/target" "$work/$dir/graphify-out" "$work/$dir/node_modules"
    # shellcheck disable=SC2086
    (cd "$work/$dir" && "$GRAPHIFY" extract . --code-only $flags >/dev/null)
    mkdir -p "$out/$short" "$work/stage/$sys/$short/graphify-out"
    for f in graph.json manifest.json; do
      python3 -I "$work/norm.py" "$work/$dir/graphify-out/$f" "$work" "$real_work" > "$out/$short/$f"
    done
    name="$dir"; record_queries "$out/$short"
    cp "$out/$short/graph.json" "$work/stage/$sys/$short/graphify-out/graph.json"
    inputs+=("$work/stage/$sys/$short/graphify-out/graph.json")
  done
  "$GRAPHIFY" merge-graphs "${inputs[@]}" --out "$work/merged.raw.json" >/dev/null 2>>"$work/logs/$sys.err" \
    || { cat "$work/logs/$sys.err" >&2; echo "merge-graphs failed in $sys" >&2; exit 1; }
  python3 -I "$work/norm.py" "$work/merged.raw.json" "$work" "$real_work" > "$out/merged-graph.json"
  if grep -rqF -e "$work" -e "$real_work" "$out"; then echo "temp path leaked into $sys output" >&2; exit 1; fi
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
for entry in "${SYSTEMS[@]}"; do
  sys="${entry%%:*}"
  dest="$ROOT/fixtures/graphs/$sys/$PINNED"
  rm -rf "$dest"
  mkdir -p "$dest"
  cp -R "$work/out/$sys/." "$dest/"
  echo "wrote $dest"
done
