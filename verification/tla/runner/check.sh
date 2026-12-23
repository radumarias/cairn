#!/usr/bin/env bash
# Model-checks Runner.tla with TLC, one config at a time, and compares each
# result with what README.md says it should be: "pass" (no error) or the name
# of the invariant whose violation is expected (a known bug or hazard).
#
#   TLA2TOOLS=/path/to/tla2tools.jar ./check.sh [config ...]
#
# Needs Java 11+ and tla2tools.jar (MIT). No agent, no network.
set -euo pipefail
cd "$(dirname "$0")"

jar="${TLA2TOOLS:-/root/tools/tla2tools.jar}"
[ -f "$jar" ] || { echo "tla2tools.jar not found; set TLA2TOOLS" >&2; exit 2; }
workers="${TLC_WORKERS:-2}"   # TLC_JAVA_OPTS, such as -Xmx2g, go to java

# config -> expected outcome (no associative array: macOS ships bash 3.2)
expect() {
  case "$1" in
    Runner|Serve|Live|Bake|Update|Vanish) echo pass ;;
    UpdateCanonical) echo OneCallPerBinary ;;
    Escape|BakeRace|Crash) echo NoOrphan ;;
    BakeExit) echo ScratchRemoved ;;
    KillReuse) echo KillOnlyLiveGroups ;;
    *) echo "unknown config $1" >&2; exit 2 ;;
  esac
}
order=(Runner Serve Live Update UpdateCanonical Vanish Escape Bake BakeExit BakeRace Crash KillReuse)
[ $# -gt 0 ] && order=("$@")

out="$(mktemp -d "${TMPDIR:-/tmp}/tlc-runner.XXXXXX")"
trap 'rm -rf "$out"' EXIT
failed=0
for cfg in "${order[@]}"; do
  want="$(expect "$cfg")"
  log="$out/$cfg.log"
  # shellcheck disable=SC2086 # TLC_JAVA_OPTS is a list of options
  java -XX:+UseParallelGC ${TLC_JAVA_OPTS:-} -cp "$jar" tlc2.TLC -workers "$workers" -noGenerateSpecTE \
    -metadir "$out/$cfg.meta" -config "$cfg.cfg" Runner.tla >"$log" 2>&1 || true
  if grep -q "Model checking completed. No error has been found." "$log"; then
    got=pass
  elif v=$(grep -oE "Invariant [A-Za-z]+ is violated" "$log"); then
    got=$(echo "$v" | awk '{print $2}')
  elif grep -q "Temporal properties were violated" "$log"; then
    got=liveness
  elif grep -q "Deadlock reached" "$log"; then
    got=deadlock
  else
    got=error
  fi
  states=$(grep -oE "[0-9,]+ distinct states found" "$log" | tail -1 || true)
  if [ "$got" = "$want" ]; then
    echo "ok   $cfg: $got ($states)"
  else
    echo "FAIL $cfg: expected $want, got $got"
    { sed -n '/Error:/,$p' "$log" | grep -v "^Picked up" | head -80; } || true
    failed=1
  fi
done
exit "$failed"
