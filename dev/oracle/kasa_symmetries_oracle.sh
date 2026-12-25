#!/bin/bash
# Phase 8d: the kappa-symmetries differential test (kappa-symmetries
# tests/oracle_symmetries.rs against dev/oracle/oracle_kasa_symmetries.ml),
# sharded over the cores of a PBS job.
#
#   dev/oracle/kasa_symmetries_oracle.sh OUT [SEED0 N [FUZZ_SEED0 NFUZZ]]
#
# models: the KaSa models of tests/integration/symmetries, the UB-135
# models of dev/oracle/kasa_cli_models (ub135.ka, ub135sym.ka), N random
# symmetric models (kasa_symmetries_models.py, seeds SEED0.., default 1
# and 500) and NFUZZ kafuzz models (default 0); each one runs with 4 rate
# conventions x trace on/off. $JOBS shards (default 8). Logs in
# OUT/shard-*.log; exit 1 when a shard fails. Build the oracle first
# (opam switch kappa-oracle): dune build dev/oracle/oracle_kasa_symmetries.exe
set -u
REPO=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$(mkdir -p "$1" && cd "$1" && pwd)
SEED0=${2:-1}
N=${3:-500}
FSEED0=${4:-9500000}
NFUZZ=${5:-0}
JOBS=${JOBS:-8}
M="$OUT/models"
rm -f "$M/models.txt"; mkdir -p "$M"
for f in sym1/sym1.ka sym1_init/sym_init1.ka sym2/sym2.ka sym2_init/sym_init2.ka sym3/sym3.ka sym3_init/sym_init3.ka sym_alg/sym_alg.ka sym_alg_wrong/sym_alg_wrong.ka sym_iso/sym_iso.ka; do
  printf '4\t%s\n' "$REPO/tests/integration/symmetries/$f" >> "$M/models.txt"
done
# UB-135: rates with a subtraction (x/y not symmetric; the symmetric control)
for f in ub135.ka ub135sym.ka; do printf '4\t%s\n' "$REPO/dev/oracle/kasa_cli_models/$f" >> "$M/models.txt"; done
python3 -I "$REPO/dev/oracle/kasa_symmetries_models.py" "$SEED0" "$N" "$M" || exit 2
[ "$NFUZZ" -gt 0 ] && { python3 -I "$REPO/dev/oracle/kasa_fuzz_models.py" "$FSEED0" "$NFUZZ" "$M" || exit 2; }
cd "$REPO/rust" || exit 2
cargo build --release --tests -p kappa-symmetries -j "$JOBS" 2>&1 | tail -3
pids=()
for i in $(seq 0 $((JOBS - 1))); do
  KAPPA_SYM_MODELS="$M/models.txt" KAPPA_SYM_SHARD="$i/$JOBS" KAPPA_SYM_OUT="$OUT/work-$i" \
    timeout ${TIMEOUT:-14400} cargo test --release -q -p kappa-symmetries --test oracle_symmetries -- --nocapture > "$OUT/shard-$i.log" 2>&1 &
  pids+=($!)
done
fail=0
for p in "${pids[@]}"; do wait "$p" || fail=1; done
grep -h 'symmetries_vs_oracle_kasa_symmetries:' "$OUT"/shard-*.log | awk '{r+=$2; f+=$4; k5+=$6; k6+=$8} END {printf "%d runs, %d failures, %d KNOWN(UB-135), %d KNOWN(UB-136)\n", r, f, k5, k6}'
grep -h -A14 '^FAIL' "$OUT"/shard-*.log | head -80
[ $fail = 0 ] && echo "RESULT: OK" || echo "RESULT: FAIL"
exit $fail
