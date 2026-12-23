#!/usr/bin/env bash
# Builds the proofs and checks that none is left open.
# Usage: verification/lean/check.sh   (needs elan; lake fetches the pinned toolchain)
set -euo pipefail
cd "$(dirname "$0")"

lake build

# No proof may be skipped, and the model may add no axiom of its own.
if grep -rnwE 'sorry|admit|axiom|native_decide' CairnVerify CairnVerify.lean; then
  echo "error: a proof is left open or an axiom is added" >&2
  exit 1
fi

# Only Lean's standard axioms (propext, Quot.sound, Classical.choice).
out=$(lake env lean Axioms.lean)
echo "$out"
if echo "$out" | grep -vE "^'[^']+' (does not depend on any axioms|depends on axioms: \[(propext|Quot\.sound|Classical\.choice)(, (propext|Quot\.sound|Classical\.choice))*\])$" | grep -q .; then
  echo "error: a theorem rests on an unexpected axiom" >&2
  exit 1
fi
echo "ok: every proof checked, no sorry, standard axioms only"
