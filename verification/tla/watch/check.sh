#!/bin/sh
# Model-checks Watch.tla with TLC. Needs Java and the TLA+ tools jar, nothing
# else: set TLA2TOOLS_JAR, or put tla2tools.jar beside this script or in
# ~/tools. Exits non-zero when a property is violated.
#
#   ./check.sh          the configurations that must hold (about 10 minutes)
#   ./check.sh --bugs   replay the counterexamples of the open bugs; exits
#                       non-zero if one of them no longer fails (then the bug
#                       is fixed in the model or the model changed: update
#                       the README)
#   ./check.sh X.cfg    one configuration
#
# WORKERS sets TLC's worker threads (default 2).
set -eu

here=$(cd "$(dirname "$0")" && pwd)
jar=${TLA2TOOLS_JAR:-}
if [ -z "$jar" ]; then
  for c in "$here/tla2tools.jar" "$HOME/tools/tla2tools.jar"; do
    if [ -f "$c" ]; then jar=$c; break; fi
  done
fi
if [ -z "$jar" ] || [ ! -f "$jar" ]; then
  echo "tla2tools.jar not found: set TLA2TOOLS_JAR (https://github.com/tlaplus/tlaplus/releases)" >&2
  exit 2
fi
command -v java >/dev/null || { echo "java not found" >&2; exit 2; }

work=$(mktemp -d "${TMPDIR:-/tmp}/cairn-watch-tlc.XXXXXX")
trap 'rm -rf "$work"' EXIT
cp "$here/Watch.tla" "$here"/*.cfg "$work/"

# tlc CFG: runs TLC, prints its verdict, returns 0 when no error was found.
tlc() {
  log="$work/$1.log"
  start=$(date +%s)
  set +e
  (cd "$work" && java -XX:+UseParallelGC -cp "$jar" tlc2.TLC \
      -workers "${WORKERS:-2}" -metadir "$work/states-$1" -noGenerateSpecTE \
      -config "$1" Watch.tla) >"$log" 2>&1
  code=$?
  set -e
  secs=$(( $(date +%s) - start ))
  states=$(grep -E 'distinct states found' "$log" | tail -1 | sed 's/.* \([0-9,]*\) distinct.*/\1/')
  if [ "$code" -eq 0 ] && grep -q 'No error has been found' "$log"; then
    echo "ok        $1  (${states:-?} distinct states, ${secs}s)"
    return 0
  fi
  echo "VIOLATED  $1  (exit $code, ${secs}s):"
  grep -E '^Error|violated' "$log" | head -5 | sed 's/^/          /'
  grep -E '^State [0-9]+:|Stuttering|Back to state' "$log" | sed 's/ line [0-9].*//; s/^/          /'
  return 1
}

holds="Watch.cfg WatchLive.cfg WatchSingle.cfg WatchFixed.cfg"
bugs="WatchBug256.cfg WatchBug258.cfg"

status=0
case "${1:-}" in
  --bugs)
    for c in $bugs; do
      if tlc "$c" >"$work/out" 2>&1; then
        cat "$work/out"
        echo "          expected a violation: is the bug fixed? update the README" >&2
        status=1
      elif ! grep -q 'property .* was violated' "$work/out"; then
        # A parse or configuration error is no reproduction.
        cat "$work/out" "$work/$c.log"
        status=1
      else
        echo "expected  $c violates its property:"
        sed -n '2,$p' "$work/out"
      fi
    done
    ;;
  "")
    for c in $holds; do tlc "$c" || status=1; done
    ;;
  *)
    tlc "$(basename "$1")" || status=1
    ;;
esac
exit $status
