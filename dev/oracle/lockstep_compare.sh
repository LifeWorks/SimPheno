#!/bin/sh
# Compare two directories of lockstep traces produced by lockstep_suite.sh.
#   dev/oracle/lockstep_compare.sh REF_DIR CANDIDATE_DIR
# Exit status 0 iff every trace is identical.
# REF_DIR "golden" (with KAPPA_GOLDEN=SET): the reference recorded in the
# golden set (harness "lockstep", flavour KAPPA_GOLDEN_FLAVOUR).
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ "$1" = golden ]; then
  G=$(python3 -I "$ROOT/dev/oracle/golden.py" dir lockstep) || exit 2
  set -- "$G/files" "$2"
fi
TD="$ROOT/rust/target/release/trace-diff"
[ -x "$TD" ] || (cd "$ROOT/rust" && cargo build -q --release -p trace-diff) || exit 2
fail=0
for ref in "$1"/*.jsonl; do
  name=$(basename "$ref")
  cand="$2/$name"
  if [ ! -f "$cand" ]; then echo "MISSING  $name"; fail=1; continue; fi
  if out=$("$TD" "$ref" "$cand"); then
    echo "OK       $name"
  else
    echo "DIVERGED $name"; echo "$out" | sed 's/^/         /'; fail=1
  fi
done
exit $fail
