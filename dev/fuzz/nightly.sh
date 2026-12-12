#!/bin/sh
# Nightly random-model differential fuzzing (docs/rust-rewrite/FUZZ.md).
#
#   dev/fuzz/nightly.sh [BUDGET_SECONDS] [OUTDIR]
#
# BUDGET_SECONDS: wall-clock budget for generating and running models
# (default 3600); divergences found are minimised after the budget.
# OUTDIR: default fuzz-runs/<date> under $TMPDIR (or /tmp).
# Env: JOBS (default: 2/3 of nproc or of the cgroup CPU quota), SEED0 (first case number; default: derived
# from the date so that successive nights cover new cases), OCAMLBIN,
# RUSTBIN (as for kafuzz.py), BUILD=0 to skip `cargo build --release`,
# WORK: per-case work dirs (default OUTDIR/work, or $TMPDIR/kafuzz-work in a
# PBS job: node-local). On a PBS cluster see FUZZ.md ("Batch jobs").
#
# Writes OUTDIR/summary.txt (runs, events, coverage, divergences),
# OUTDIR/results.jsonl (one line per model) and, for every divergence,
# OUTDIR/divergences/caseN/ (model, command, diff, minimised min.ka +
# min.cmd + min.diff). Exit status 1 if any run diverged.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
BUDGET=${1:-3600}
DATE=$(date +%Y%m%d)
OUTDIR=${2:-${TMPDIR:-/tmp}/fuzz-runs/$DATE}
# a different range of cases every day (cases are deterministic in their number)
SEED0=${SEED0:-$(( ($(date +%s) / 86400 % 100000) * 1000000 ))}
if [ "${BUILD:-1}" != 0 ]; then
  (cd "$ROOT/rust" && cargo build --release -p kasim -p trace-diff >&2)
fi
if [ -z "${OCAMLBIN:-}" ] && [ ! -x "$ROOT/_build/install/default/bin/KaSim" ]; then
  echo "no OCaml build (_build/install/default/bin); run dune build @install" >&2
  exit 2
fi
mkdir -p "$OUTDIR"
if [ -z "${WORK:-}" ] && [ -n "${PBS_JOBID:-}" ] && [ -n "${TMPDIR:-}" ]; then
  WORK=$TMPDIR/kafuzz-work
fi
echo "kafuzz: budget ${BUDGET}s, cases from $SEED0, output in $OUTDIR" >&2
set +e
python3 -I "$ROOT/dev/fuzz/kafuzz.py" run --out "$OUTDIR" --budget "$BUDGET" ${JOBS:+--jobs "$JOBS"} --seed0 "$SEED0" \
  ${WORK:+--work "$WORK"} \
  > "$OUTDIR/run.log" 2>&1
st=$?
set -e
sed -n '1,12p' "$OUTDIR/summary.txt" 2>/dev/null || tail -20 "$OUTDIR/run.log"
exit $st
