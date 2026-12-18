#!/bin/bash
# Phase 8c1: the kappa-numerical counters domains differential test
# (tests/oracle_numerical.rs against dev/oracle/oracle_kasa_numerical.ml),
# sharded over the cores of a PBS job.
#
#   dev/oracle/kasa_numerical_oracle.sh OUT [SEED0 [N_PER_SHARD [LEN]]]
#
# runs $JOBS shards (default 8), shard i with KAPPA_NUM_SEED=SEED0+i and
# N_PER_SHARD random sequences (default 300) of LEN operations (default 25)
# per domain (Mat_int, Octo, Non_rel). Logs in OUT/*.log; exit 1 when a
# shard fails (SHARD_TIMEOUT, default 6h, bounds a shard). Build the oracle first (opam switch kappa-oracle):
#   dune build dev/oracle/oracle_kasa_numerical.exe
set -u
REPO=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$(mkdir -p "$1" && cd "$1" && pwd)
SEED0=${2:-1}; N=${3:-300}; LEN=${4:-25}
JOBS=${JOBS:-8}
cd "$REPO/rust" || exit 2
cargo build --release --tests -p kappa-numerical -j "$JOBS" 2>&1 | tail -3
fail=0
pids=()
for i in $(seq 0 $((JOBS - 1))); do
  KAPPA_NUM_OUT="$OUT/work-$i" KAPPA_NUM_SEED=$((SEED0 + i)) KAPPA_NUM_N=$N KAPPA_NUM_LEN=$LEN \
    timeout "${SHARD_TIMEOUT:-6h}" cargo test --release -q -p kappa-numerical --test oracle_numerical -- --nocapture > "$OUT/shard-$i.log" 2>&1 &
  pids+=($!)
done
for p in "${pids[@]}"; do wait "$p" || fail=1; done
grep -h 'numerical_vs_oracle_kasa_numerical:' "$OUT"/shard-*.log | awk \
  '{r+=$2; f+=$4} END {printf "numerical: %d runs, %d failures\n", r, f}'
grep -h -A4 '^FAIL' "$OUT"/*.log | head -40
[ $fail = 0 ] && echo "RESULT: OK" || echo "RESULT: FAIL"
exit $fail
