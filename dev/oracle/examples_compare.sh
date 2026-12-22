#!/bin/bash
# Output gate on the example models (docs/rust-rewrite/INTEGRATION.md):
# every examples/**/*.ka is simulated by the OCaml and by the Rust KaSim
# (the OCaml KaStor in both cases) with several seeds, plotting, a trace
# file and whatever the model itself asks for (snapshots, flux maps,
# $PRINT files, species, stories); stdout, stderr, exit status and every
# file of the output directory are compared.
#
#   dev/oracle/examples_compare.sh OCAMLBIN RUSTBIN OUTDIR [EVENTS] [SEEDS]
#
# OCAMLBIN: directory of the OCaml binaries (_build/install/default/bin).
# RUSTBIN: directory containing the Rust KaSim (rust/target/release).
# EVENTS: event limit (default 20000); the plot period is EVENTS/100 events.
# SEEDS: space-separated list (default "1 2 3").
# Env: JOBS (default: number of CPUs), TIMEOUT (seconds per OCaml run,
# default 600; the Rust run gets 4x that), MODELS (space-separated
# repository-relative paths instead of all of examples/).
#
# Command line, run in a fresh scratch directory:
#   KaSim MODEL -mode batch -seed S -u event -l EVENTS -p EVENTS/100
#         -trace trace.json -d out -syntax 4   (-syntax 3 if OCaml rejects 4)
# Masked before comparing (nondeterministic in OCaml too): uuid values
# (`"uuid" : "N"`, `uuid=N`, ...), the durations printed by KaSim
# (`took Xs`) and KaStor (`time: X`, `Dot generation time: X`), and
# KaStor's progress bar and progress lines on stdout (time dependent).
# Models OCaml fails on with both syntaxes, or that time out, are skipped.
#
# One line per (model, seed) in OUTDIR/summary.txt: identical / DIFFERS:
# <files> / skipped: <why>. Exit status 1 if any pair differs.
set -u
[ $# -ge 3 ] || { echo "usage: $0 OCAMLBIN RUSTBIN OUTDIR [EVENTS] [SEEDS]" >&2; exit 2; }
OCAMLBIN=$(cd "$1" && pwd)
RUSTBIN=$(cd "$2" && pwd)
mkdir -p "$3"
OUTDIR=$(cd "$3" && pwd)
EVENTS=${4:-20000}
SEEDS=${5:-"1 2 3"}
JOBS=${JOBS:-$(nproc 2>/dev/null || echo 4)}
TIMEOUT=${TIMEOUT:-600}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
# patched oracle (KNOWN_DIFFS_PATCHED_BIN holding a KaSim): OCaml KaSim/KaStor
# from there (docs/rust-rewrite/KNOWN_DIFFS.md)
OCAMLBIN=$("$ROOT/dev/oracle/known_diffs/patched_bin.sh" "$OCAMLBIN" "$OUTDIR/.bin-ocaml-patched") || exit 2
rm -rf "$OUTDIR/.bin-rust" "$OUTDIR/results" "$OUTDIR/runs"
mkdir -p "$OUTDIR/.bin-rust" "$OUTDIR/results" "$OUTDIR/runs"
for f in "$OCAMLBIN"/*; do ln -s "$f" "$OUTDIR/.bin-rust/"; done
# RUST_TOOLS: Rust binaries used on the "rust" side (default KaSim, plus
# KaStor when RUSTBIN has one; RUST_TOOLS=KaStor: OCaml KaSim + Rust KaStor)
if [ -z "${RUST_TOOLS:-}" ]; then
  RUST_TOOLS=KaSim
  [ -x "$RUSTBIN/KaStor" ] && RUST_TOOLS="KaSim KaStor"
fi
for t in $RUST_TOOLS; do
  rm -f "$OUTDIR/.bin-rust/$t"
  cp "$RUSTBIN/$t" "$OUTDIR/.bin-rust/$t"
done
echo "rust side: $RUST_TOOLS from $RUSTBIN" >&2
export OUTDIR OCAMLBIN EVENTS TIMEOUT ROOT

job() {
  model=$1; seed=$2
  key=$(printf '%s' "${model#examples/}" | tr '/' '_' | sed 's/\.ka$//')__s$seed
  w=$OUTDIR/runs/$key; rm -rf "$w"; mkdir -p "$w/ocaml" "$w/rust"
  res=$OUTDIR/results/$key
  period=$((EVENTS / 100)); [ $period -gt 0 ] || period=1
  # both sides run as $w/bin/KaSim (argv[0] is printed), bin a symlink
  run() { # side bin syntax timeout
    ln -sfn "$2" "$w/bin"
    ( cd "$w/$1" && rm -rf out && timeout "$4" "$w/bin/KaSim" "$ROOT/$model" -mode batch -seed "$seed" \
        -u event -l "$EVENTS" -p "$period" -trace trace.json -d out -syntax "$3" \
        > stdout 2> stderr < /dev/null; echo $? > status )
  }
  for syn in 4 3; do
    run ocaml "$OCAMLBIN" $syn "$TIMEOUT"
    st=$(cat "$w/ocaml/status")
    [ "$st" = 0 ] || [ "$st" = 124 ] && break
  done
  if [ "$st" = 124 ]; then echo "$key skipped: OCaml timeout" > "$res"; rm -rf "$w"; return; fi
  if [ "$st" != 0 ]; then echo "$key skipped: OCaml exit $st (syntax 4 and 3)" > "$res"; rm -rf "$w"; return; fi
  run rust "$OUTDIR/.bin-rust" $syn $((TIMEOUT * 4))
  mask() {
    sed -e 's/\(uuid[^0-9-]*\)-\{0,1\}[0-9][0-9]*/\1UUID/g' \
        -e 's/took [0-9.e+-]*s/took Ts/g' -e 's/time: *[0-9.e+-]*/time: T/g' "$1"
  }
  # KaStor's progress output on stdout depends on CPU time and time
  # budgets: two OCaml runs of the same model and seed differ there
  # (NTactivationTGF_20: progress-bar length, where it breaks lines, the
  # "\t- simplify the trace, N events" counts). On stdout, lines made only
  # of '#', '_' or blanks and the "\t- ..." progress lines are dropped
  # before comparing; the story files themselves are compared as is.
  mask_kastor() { sed -e '/^[#_ ]*$/d' -e '/^\t\{1,\}- /d' "$@"; }
  bad=""
  # file names may contain spaces (e.g. snapshots named after the time)
  while IFS= read -r f; do
    o=$w/ocaml/$f; r=$w/rust/$f
    case $(basename "$f") in profiling.txt|profiling.html|compression_status.txt) continue ;; esac
    if [ ! -f "$o" ] || [ ! -f "$r" ]; then bad="$bad '$f'(missing)"; continue; fi
    cmp -s "$o" "$r" && continue
    if [ "$f" = stdout ]; then
      cmp -s <(mask "$o" | mask_kastor) <(mask "$r" | mask_kastor) || bad="$bad '$f'"
    else
      cmp -s <(mask "$o") <(mask "$r") || bad="$bad '$f'"
    fi
  done < <(printf '%s\n' status stdout stderr; (cd "$w/ocaml" && find out -type f; cd "$w/rust" && find out -type f 2>/dev/null) | sort -u)
  if [ -z "$bad" ]; then
    echo "$key identical (syntax $syn)" > "$res"; rm -rf "$w"
  else
    echo "$key DIFFERS:$bad" > "$res"
  fi
}
export -f job

cd "$ROOT"
for m in ${MODELS:-$(find examples -name '*.ka' | sort)}; do
  for s in $SEEDS; do echo "$m $s"; done
done | xargs -P "$JOBS" -n 2 bash -c 'job "$0" "$1"'
cat "$OUTDIR"/results/* | sort > "$OUTDIR/summary.txt"
n_id=$(grep -c ' identical' "$OUTDIR/summary.txt"); n_d=$(grep -c ' DIFFERS' "$OUTDIR/summary.txt")
n_s=$(grep -c ' skipped' "$OUTDIR/summary.txt")
echo "identical: $n_id, differ: $n_d, skipped: $n_s (details: $OUTDIR/summary.txt)"
[ "$n_d" = 0 ]
