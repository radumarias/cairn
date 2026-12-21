#!/usr/bin/env bash
# Checks the narration single-flight model with TLC. See README.md.
#
# Every run below must end as expected: the model as the code is must hold
# every property; each mutant (a deliberately broken FlightGuard::drop) and
# each witness (a property that only says "this case never happens") must be
# violated, which shows the properties can fail and the interesting cases are
# reached.
#
# Needs Java and tla2tools.jar: set TLA2TOOLS, or it is looked for at
# /root/tools/tla2tools.jar and ~/tools/tla2tools.jar.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
jar="${TLA2TOOLS:-}"
if [[ -z "$jar" ]]; then
  for c in /root/tools/tla2tools.jar "$HOME/tools/tla2tools.jar"; do
    [[ -f "$c" ]] && jar="$c" && break
  done
fi
[[ -f "$jar" ]] || { echo "tla2tools.jar not found; set TLA2TOOLS" >&2; exit 2; }
workers="${TLC_WORKERS:-2}"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp "$here/Narration.tla" "$here/MCNarration.tla" "$here/Narration.cfg" "$work/"

# variant NAME SED-SCRIPT: Narration.cfg edited by SED-SCRIPT.
variant() { sed -e "$2" "$here/Narration.cfg" > "$work/$1.cfg"; }

# Only the named invariant or property, nothing else.
only_inv() { printf '$a INVARIANTS %s\n/^INVARIANTS/,$d' "$1"; }
only_prop() { printf '$a PROPERTIES %s\n/^INVARIANTS/,$d' "$1"; }

failed=0
# run NAME EXPECT: EXPECT is "ok" or the text of the expected TLC error.
run() {
  local name="$1" expect="$2" log="$work/$1.log" start end
  start=$(date +%s)
  (cd "$work" && java -XX:+UseParallelGC -cp "$jar" tlc2.TLC -workers "$workers" \
    -deadlock -cleanup -metadir "$work/states-$name" -config "$work/$name.cfg" \
    MCNarration.tla > "$log" 2>&1) || true
  end=$(date +%s)
  local states
  states=$(grep -Eo '[0-9,]+ distinct states found' "$log" | tail -1 || true)
  if [[ "$expect" == ok ]]; then
    if grep -q "Model checking completed. No error has been found." "$log"; then
      echo "PASS  $name: all properties hold ($states, $((end - start))s)"
      return
    fi
  elif grep -q "$expect" "$log"; then
    echo "PASS  $name: $expect, as expected ($states, $((end - start))s)"
    return
  fi
  echo "FAIL  $name: expected '$expect'; TLC said:"
  grep -E "Error|violated|No error" "$log" | head -5 | sed 's/^/      /'
  echo "      full log: $log (kept)"
  trap - EXIT
  failed=1
}

# 1. The model as the code is. Three requests for one key.
cp "$work/Narration.cfg" "$work/Main.cfg"
run Main ok

# 2. Two requests for h1, one for h2 of the same slot: own key, "written last".
variant TwoKeys 's/KeyOf <- ManyKeyOf/KeyOf <- TwoKeyOf/'
run TwoKeys ok

# 3. Four requests for one key, safety only, with symmetry (sound for safety).
variant FourReqs 's/MCReqs/MCReqs4/; s/ManyKeyOf/ManyKeyOf4/; /EveryRequestEnds/d; /FinishedFlightLeaves/d; s/^SPECIFICATION Spec/SPECIFICATION Spec\nSYMMETRY Sym4/'
run FourReqs ok

# 4. Mutants of FlightGuard::drop.
#    no_count: remove our entry whenever we leave, ignoring other holders.
variant MutantNoCount "s/Mutant = \"none\"/Mutant = \"no_count\"/; $(only_inv SingleCall)"
run MutantNoCount "Invariant SingleCall is violated"
#    no_ptr_eq: remove the key's entry even if it is a newer flight.
variant MutantNoPtrEq "s/Mutant = \"none\"/Mutant = \"no_ptr_eq\"/; $(only_prop InUseNeverRemoved)"
run MutantNoPtrEq "Action property InUseNeverRemoved is violated"
variant MutantNoPtrEq4 "s/MCReqs/MCReqs4/; s/ManyKeyOf/ManyKeyOf4/; s/Mutant = \"none\"/Mutant = \"no_ptr_eq\"/; $(only_inv SingleCall)"
run MutantNoPtrEq4 "Invariant SingleCall is violated"

# 5. Witnesses: the interesting cases are reached.
for w in NoTakeover NoOrphanPutDuringCall NoThreeOnOneFlight; do
  variant "Witness$w" "$(only_inv "$w")"
  run "Witness$w" "Invariant $w is violated"
done

exit "$failed"
