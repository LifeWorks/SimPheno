#!/bin/sh
# Lockstep gate on the example models (docs/rust-rewrite/LOCKSTEP.md):
# every examples/**/*.ka that the OCaml KaSim simulates successfully, with
# several seeds, up to EVENTS events, traced by both implementations and
# compared.
#
#   dev/oracle/lockstep_examples.sh OCAMLBIN RUSTBIN OUTDIR [EVENTS] [SEEDS] [JOBS]
#
# OCAMLBIN, RUSTBIN: directories containing KaSim (trailing slash optional).
# EVENTS: event limit (default 100000). SEEDS: space-separated list (default
# "1 2 3 4 5"). JOBS: parallel runs (default: number of CPUs).
# Environment: EVERY (KAPPA_LOCKSTEP_EVERY, default 100), TIMEOUT (seconds
# per OCaml run, default 900; the Rust run gets 4x that), MODELS (a
# space-separated list of repository-relative model paths instead of all of
# examples/; earlier results of other models in OUTDIR are kept).
# Models are run with -syntax 4, or -syntax 3 if OCaml rejects them.
#
# OUTDIR gets ocaml/ and rust/ traces, one line per (model, seed) in
# summary.txt (identical / DIVERGES / skipped: <why>) and the first
# divergence of each failing pair in diffs/. Exit status: 1 if any pair
# diverges.
set -eu
OCAMLBIN=$(cd "$1" && pwd)
RUSTBIN=$(cd "$2" && pwd)
mkdir -p "$3"
OUTDIR=$(cd "$3" && pwd)
EVENTS=${4:-100000}
SEEDS=${5:-"1 2 3 4 5"}
JOBS=${6:-$(nproc 2>/dev/null || echo 4)}
EVERY=${EVERY:-100}
TIMEOUT=${TIMEOUT:-900}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
# patched oracle (KNOWN_DIFFS_PATCHED_BIN holding a KaSim): OCaml KaSim/KaStor
# from there (docs/rust-rewrite/KNOWN_DIFFS.md)
OCAMLBIN=$("$ROOT/dev/oracle/known_diffs/patched_bin.sh" "$OCAMLBIN" "$OUTDIR/.bin-ocaml-patched") || exit 2
TRACE_DIFF=${TRACE_DIFF:-"$ROOT/rust/target/release/trace-diff"}
[ -x "$TRACE_DIFF" ] || { echo "build trace-diff first (cargo build --release -p trace-diff)" >&2; exit 2; }
mkdir -p "$OUTDIR/ocaml" "$OUTDIR/rust" "$OUTDIR/diffs" "$OUTDIR/results"
WORK=$(mktemp -d "${TMPDIR:-/tmp}/lockstep-examples-XXXXXX")
trap 'rm -rf "$WORK"' EXIT

# one (model, seed) pair: prints its summary line into results/
cat > "$WORK/job.sh" <<'EOF'
#!/bin/sh
set -u
model=$1; seed=$2
key=$(printf '%s' "${model#examples/}" | tr '/' '_' | sed 's/\.ka$//')__s$seed
w=$WORK/$key; mkdir -p "$w/o" "$w/r"
o=$OUTDIR/ocaml/$key.jsonl; r=$OUTDIR/rust/$key.jsonl; rm -f "$o" "$r"
res=$OUTDIR/results/$key
# syntax 4 first; models that OCaml rejects are retried in syntax 3
for syn in 4 3; do
  rm -f "$o"; rm -rf "$w/o/out"
  ( cd "$w/o" && KAPPA_LOCKSTEP="$o" KAPPA_LOCKSTEP_EVERY="$EVERY" \
    timeout "$TIMEOUT" "$OCAMLBIN/KaSim" "$ROOT/$model" -seed "$seed" -u event -l "$EVENTS" -d out -syntax $syn \
    > ../ocaml.log 2>&1 )
  st=$?
  [ $st -eq 0 ] || [ $st -eq 124 ] && break
done
if [ $st -eq 124 ]; then echo "$key skipped: OCaml timeout" > "$res"; rm -rf "$w"; exit 0; fi
if [ $st -ne 0 ]; then echo "$key skipped: OCaml exit $st (syntax 4 and 3)" > "$res"; rm -rf "$w"; exit 0; fi
( cd "$w/r" && KAPPA_LOCKSTEP="$r" KAPPA_LOCKSTEP_EVERY="$EVERY" \
  timeout $((TIMEOUT * 4)) "$RUSTBIN/KaSim" "$ROOT/$model" -seed "$seed" -u event -l "$EVENTS" -d out -syntax $syn \
  > ../rust.log 2>&1 )
rst=$?
d=$("$TRACE_DIFF" "$o" "$r" 2>&1)
case "$d" in
  identical*) echo "$key identical ($(wc -l < "$o") lines)" > "$res" ;;
  *) printf '%s\n' "$d" > "$OUTDIR/diffs/$key.txt"
     tail -5 "$w/rust.log" >> "$OUTDIR/diffs/$key.txt"
     echo "$key DIVERGES (rust exit $rst): $(printf '%s' "$d" | head -1)" > "$res" ;;
esac
rm -rf "$w"
EOF
chmod +x "$WORK/job.sh"
export WORK OUTDIR OCAMLBIN RUSTBIN EVENTS EVERY TIMEOUT ROOT TRACE_DIFF
cd "$ROOT"
[ -n "${MODELS:-}" ] || rm -f "$OUTDIR"/results/*
for m in ${MODELS:-$(find examples -name '*.ka' | sort)}; do
  for s in $SEEDS; do echo "$m $s"; done
done | xargs -P "$JOBS" -n 2 "$WORK/job.sh"
cat "$OUTDIR"/results/* | sort > "$OUTDIR/summary.txt"
n_id=$(grep -c ' identical' "$OUTDIR/summary.txt" || true)
n_div=$(grep -c ' DIVERGES' "$OUTDIR/summary.txt" || true)
n_skip=$(grep -c ' skipped' "$OUTDIR/summary.txt" || true)
echo "identical: $n_id  diverging: $n_div  skipped (OCaml failed or timed out): $n_skip"
[ "$n_div" -eq 0 ]
