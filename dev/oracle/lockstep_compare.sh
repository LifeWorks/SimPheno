#!/bin/sh
# Compare two directories of lockstep traces produced by lockstep_suite.sh.
#   dev/oracle/lockstep_compare.sh REF_DIR CANDIDATE_DIR
# Exit status 0 iff every trace is identical.
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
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
