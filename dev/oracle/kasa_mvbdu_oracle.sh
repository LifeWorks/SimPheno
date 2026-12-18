#!/bin/bash
# Phase 8c: the kappa-mvbdu differential test (kappa-mvbdu
# tests/oracle_mvbdu.rs against dev/oracle/oracle_kasa_mvbdu.ml), sharded
# over the cores of a PBS job.
#
#   dev/oracle/kasa_mvbdu_oracle.sh OUT [SEED0 N]
#
# runs $JOBS shards (default 8) of N/$JOBS random sequences each (default
# SEED0=1, N=4000), every sequence in the three modes (plain, opt, int).
# Logs in OUT/*.log; exit 1 when a shard fails. Build the oracle first
# (opam switch kappa-oracle): dune build dev/oracle/oracle_kasa_mvbdu.exe
set -u
REPO=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$(mkdir -p "$1" && cd "$1" && pwd)
SEED0=${2:-1}
N=${3:-4000}
JOBS=${JOBS:-8}
cd "$REPO/rust" || exit 2
cargo build --release --tests -p kappa-mvbdu -j "$JOBS" 2>&1 | tail -3
per=$(( (N + JOBS - 1) / JOBS ))
pids=()
for i in $(seq 0 $((JOBS - 1))); do
  KAPPA_MVBDU_SEED=$((SEED0 + i * per)) KAPPA_MVBDU_N=$per KAPPA_MVBDU_OUT="$OUT/work-$i" \
    cargo test --release -q -p kappa-mvbdu --test oracle_mvbdu -- --nocapture > "$OUT/shard-$i.log" 2>&1 &
  pids+=($!)
done
fail=0
for p in "${pids[@]}"; do wait "$p" || fail=1; done
grep -h 'mvbdu_vs_oracle_kasa_mvbdu:' "$OUT"/shard-*.log | awk '{r+=$2; f+=$4} END {printf "%d runs, %d failures\n", r, f}'
grep -h -A12 '^FAIL' "$OUT"/shard-*.log | head -60
[ $fail = 0 ] && echo "RESULT: OK" || echo "RESULT: FAIL"
exit $fail
