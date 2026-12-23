#!/usr/bin/env bash
# Runs the formal verification checks of verification/README.md, locally or in
# .github/workflows/verify.yml.
#
#   scripts/verify.sh [--require] [PART...]
#
# Parts (default: tla lean kani):
#   tla            = tla-watch tla-narration tla-runner
#   tla-watch      live refresh model, then the replay of its open bugs
#   tla-narration  narration single-flight model
#   tla-runner     agent runner model
#   lean           the Lean proofs
#   kani           = kani-cairn-server kani-cairn-narrate
#   bugs           the tests that reproduce open bugs (not in the default: it
#                  fails as soon as one of them no longer reproduces)
#
# A part whose tool is not installed is skipped with a message; with --require
# (CI) that is a failure.
#
# Environment: TLA2TOOLS (path of tla2tools.jar, a 1.8 build), TLC_WORKERS
# (default 2), KANI_SHARD=i/n (run only the i-th of n slices of a crate's
# harnesses, i from 1).
set -uo pipefail
if [[ -n "${TLA2TOOLS:-}" ]]; then
  [[ -f "$TLA2TOOLS" ]] || { echo "TLA2TOOLS is not a file: $TLA2TOOLS" >&2; exit 2; }
  # Absolute, against the caller's directory: the scripts change directory.
  TLA2TOOLS="$(cd "$(dirname "$TLA2TOOLS")" && pwd)/$(basename "$TLA2TOOLS")"
fi
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)" || exit 2
cd "$root" || exit 2

require=0
failed=()
skipped=()

skip() { # part reason
  if [[ $require -eq 1 ]]; then
    echo "error: $1 cannot run: $2" >&2
    failed+=("$1")
  else
    echo "SKIP  $1: $2"
    skipped+=("$1")
  fi
}

# --- TLA+ -------------------------------------------------------------------

find_jar() {
  local c
  for c in "${TLA2TOOLS:-}" "${TLA2TOOLS_JAR:-}" /root/tools/tla2tools.jar \
    "$HOME/tools/tla2tools.jar"; do
    if [[ -n "$c" && -f "$c" ]]; then
      # Absolute: the check scripts change directory.
      echo "$(cd "$(dirname "$c")" && pwd)/$(basename "$c")"
      return 0
    fi
  done
  return 1
}

tla() { # watch|narration|runner
  local part="tla-$1" jar
  command -v java >/dev/null || { skip "$part" "java not found (Java 11 or later)"; return; }
  jar="$(find_jar)" || {
    skip "$part" "tla2tools.jar not found; set TLA2TOOLS (see verification/README.md)"
    return
  }
  echo "==> $part"
  # The three check.sh scripts read different variable names.
  export TLA2TOOLS="$jar" TLA2TOOLS_JAR="$jar"
  export TLC_WORKERS="${TLC_WORKERS:-2}"
  export WORKERS="$TLC_WORKERS"
  "verification/tla/$1/check.sh" || failed+=("$part")
  if [[ $1 == watch ]]; then
    verification/tla/watch/check.sh --bugs || failed+=("$part --bugs")
  fi
}

# --- Lean -------------------------------------------------------------------

lean() {
  [[ -x "$HOME/.elan/bin/lake" ]] && PATH="$HOME/.elan/bin:$PATH"
  command -v lake >/dev/null || {
    skip lean "lake not found; install elan (https://github.com/leanprover/elan)"
    return
  }
  echo "==> lean"
  verification/lean/check.sh || failed+=(lean)
}

# --- Kani -------------------------------------------------------------------

kani() { # crate
  local crate="$1" part="kani-$1"
  command -v cargo-kani >/dev/null || {
    skip "$part" "cargo-kani not found; cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup"
    return
  }
  echo "==> $part ${KANI_SHARD:-}"
  local args=(-p "$crate" -Z stubbing)
  if [[ -n "${KANI_SHARD:-}" ]]; then
    local i="${KANI_SHARD%/*}" n="${KANI_SHARD#*/}" tmp list h
    if ! [[ "$KANI_SHARD" =~ ^[1-9][0-9]*/[1-9][0-9]*$ ]] || ((i > n)); then
      echo "error: KANI_SHARD must be i/n with 1 <= i <= n, not $KANI_SHARD" >&2
      exit 2
    fi
    # `kani list` takes no -p: it lists the crate it runs in, and writes
    # kani-list.json there.
    (cd "crates/$crate" && cargo kani list -Z stubbing --format json) ||
      { failed+=("$part"); return; }
    tmp="$(mktemp)"
    mv "crates/$crate/kani-list.json" "$tmp" || { failed+=("$part"); return; }
    # Every n-th harness of the sorted list, so a new harness is never left out.
    list="$(python3 -I -c '
import json, sys
found = json.load(open(sys.argv[1]))
names = sorted(h for kind in ("standard-harnesses", "contract-harnesses")
               for hs in found[kind].values() for h in hs)
print("\n".join(names[int(sys.argv[2]) - 1 :: int(sys.argv[3])]))
' "$tmp" "$i" "$n")" || list=""
    rm -f "$tmp"
    if [[ -z "$list" ]]; then
      echo "error: no harness in shard $KANI_SHARD of $crate" >&2
      failed+=("$part")
      return
    fi
    args+=(--exact)
    while IFS= read -r h; do args+=(--harness "$h"); done <<<"$list"
  fi
  cargo kani "${args[@]}" || failed+=("$part")
}

# --- Tests that reproduce open bugs -----------------------------------------

# Each gated test returns early unless CAIRN_FV_BUGS=1 is set. This runs every
# one of them with it set and expects a failure: a pass means the bug is fixed,
# and the test's gate has to be removed so the test runs in CI from then on.
bugs() {
  command -v cargo >/dev/null || { skip bugs "cargo not found"; return; }
  echo "==> bugs"
  local file crate stem names name out ran=0 bad=0
  if grep -rl 'var_os("CAIRN_FV_BUGS")' crates/*/src; then
    echo "error: a gated test under src/ is not run by this script" >&2
    bad=1
  fi
  while IFS= read -r file; do
    crate="${file#crates/}"
    crate="${crate%%/*}"
    stem="$(basename "$file" .rs)"
    # The name of each function that reads the gate.
    names="$(awk '
      match($0, /fn [A-Za-z0-9_]+/) { name = substr($0, RSTART + 3, RLENGTH - 3) }
      /var_os\("CAIRN_FV_BUGS"\)/ { print name }
    ' "$file")"
    [[ -n "$names" ]] || { echo "error: $file: no gated test found" >&2; bad=1; continue; }
    # A build error must not pass for "the bug still reproduces".
    cargo test -p "$crate" --test "$stem" --no-run || { bad=1; continue; }
    for name in $names; do
      ran=$((ran + 1))
      out="$(CAIRN_FV_BUGS=1 cargo test -p "$crate" --test "$stem" -- --exact "$name" 2>&1)"
      if grep -q "^test $name \.\.\. .*FAILED" <<<"$out"; then
        echo "open      $crate $stem::$name still fails (bug not fixed)"
        # Why it failed, so a failure for another reason can be seen.
        grep -A3 "panicked at" <<<"$out" | head -4 | sed 's/^/          /'
      elif grep -q "^test $name \.\.\. .*ok$" <<<"$out"; then
        echo "FIXED?    $crate $stem::$name passes: remove its CAIRN_FV_BUGS gate (verification/README.md)"
        bad=1
      elif [[ "$(uname)" != Linux ]] && grep -q "^running 0 tests" <<<"$out"; then
        echo "SKIP      $crate $stem::$name is not built on this platform"
      else
        echo "error: $crate $stem::$name neither passed nor failed:" >&2
        tail -20 <<<"$out" >&2
        bad=1
      fi
    done
  done < <(grep -l 'var_os("CAIRN_FV_BUGS")' crates/*/tests/*.rs 2>/dev/null)
  echo "bugs: $ran gated test(s) run"
  [[ $bad -eq 0 ]] || failed+=(bugs)
}

# --- main -------------------------------------------------------------------

parts=()
for a in "$@"; do
  case "$a" in
    --require) require=1 ;;
    tla | lean | kani | bugs | tla-watch | tla-narration | tla-runner | kani-cairn-server | kani-cairn-narrate)
      parts+=("$a") ;;
    -h | --help) sed -n '2,/^set /{/^set /!s/^# \{0,1\}//p;}' "$0"; exit 0 ;;
    *) echo "unknown part: $a (see --help)" >&2; exit 2 ;;
  esac
done
[[ ${#parts[@]} -gt 0 ]] || parts=(tla lean kani)

for p in "${parts[@]}"; do
  case "$p" in
    tla) tla watch; tla narration; tla runner ;;
    tla-*) tla "${p#tla-}" ;;
    lean) lean ;;
    kani) kani cairn-server; kani cairn-narrate ;;
    kani-*) kani "${p#kani-}" ;;
    bugs) bugs ;;
  esac
done

[[ ${#skipped[@]} -eq 0 ]] || echo "skipped: ${skipped[*]}"
if [[ ${#failed[@]} -gt 0 ]]; then
  echo "FAILED: ${failed[*]}" >&2
  exit 1
fi
echo "ok"
