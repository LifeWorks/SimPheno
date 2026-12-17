#!/bin/bash
# Phase 8b: the kappa-kasa influence map and flow differential test
# (tests/oracle_influence.rs against dev/oracle/oracle_kasa_influence.ml),
# sharded over the cores of a PBS job.
#
#   dev/oracle/kasa_influence_oracle.sh OUT [FUZZ_SEED0 FUZZ_N]
#
# runs the test on the integration and example model sets and, with
# FUZZ_SEED0/FUZZ_N, on FUZZ_N kafuzz models (generated into OUT/fuzz-models),
# in $JOBS shards each (default 8). Logs in OUT/*.log; exit 1 when a shard
# fails. Build the oracle first (opam switch kappa-oracle):
#   dune build dev/oracle/oracle_kasa_influence.exe
set -u
REPO=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$(mkdir -p "$1" && cd "$1" && pwd)
JOBS=${JOBS:-8}
cd "$REPO/rust" || exit 2
cargo build --release --tests -p kappa-kasa -j "$JOBS" 2>&1 | tail -3
python3 -I "$REPO/dev/oracle/kasa_models.py" integration > "$OUT/models-integration.txt"
python3 -I "$REPO/dev/oracle/kasa_models.py" examples > "$OUT/models-examples.txt"
cat "$OUT/models-integration.txt" "$OUT/models-examples.txt" > "$OUT/models-corpus.txt"
LISTS="corpus"
if [ $# -ge 3 ]; then
  rm -rf "$OUT/fuzz-models"
  python3 -I "$REPO/dev/oracle/kasa_fuzz_models.py" "$2" "$3" "$OUT/fuzz-models" || exit 2
  cp "$OUT/fuzz-models/models.txt" "$OUT/models-fuzz.txt"
  LISTS="corpus fuzz"
fi
WORK=${TMPDIR:-$OUT}/kasa-influence-work
fail=0
for l in $LISTS; do
  pids=()
  for i in $(seq 0 $((JOBS - 1))); do
    KAPPA_KASA_MODELS="$OUT/models-$l.txt" KAPPA_KASA_SHARD="$i/$JOBS" KAPPA_KASA_OUT="$WORK/$l-$i" \
      cargo test --release -q -p kappa-kasa --test oracle_influence -- --nocapture > "$OUT/$l-$i.log" 2>&1 &
    pids+=($!)
  done
  for p in "${pids[@]}"; do wait "$p" || fail=1; done
  grep -h 'influence_vs_oracle_kasa_influence:' "$OUT/$l"-*.log | awk -v l="$l" \
    '{r+=$2; s+=$4; f+=$(NF-1)} END {printf "%s: %d runs, %d model sets skipped, %d failures\n", l, r, s, f}'
done
grep -h '^FAIL' "$OUT"/*.log | head -20
[ $fail = 0 ] && echo "RESULT: OK" || echo "RESULT: FAIL"
exit $fail
