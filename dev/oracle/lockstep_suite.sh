#!/bin/sh
# Run the Tier-A integration tests with lockstep tracing enabled and collect
# one trace per test into OUTDIR (docs/rust-rewrite/LOCKSTEP.md).
#
#   dev/oracle/lockstep_suite.sh KAPPABIN OUTDIR [EVERY]
#
# KAPPABIN: directory containing KaSim (with trailing slash), e.g.
#           "$PWD/_build/install/default/bin/" for the OCaml oracle, or the
#           Rust build directory. If KAPPABIN_FALLBACK is set, the tools
#           missing from KAPPABIN (KaSa, ... for the Rust KaSim) are taken
#           from that directory. Tests run in a scratch copy, so the source
#           tree is untouched. Compare two OUTDIRs with dev/oracle/lockstep_compare.sh.
# Golden files (dev/oracle/golden.py, harness "lockstep"): with
# KAPPA_GOLDEN_RECORD=STAGE and LOCKSTEP_GOLDEN_RECORD=1 (a run of the OCaml
# KaSim: the reference), the traces are also written to the golden staging;
# with KAPPA_GOLDEN=SET (replay, no OCaml), KAPPABIN_FALLBACK is ignored and
# every tool comes from KAPPABIN (the Rust KaSa too). Compare against the
# recorded reference with `lockstep_compare.sh golden OUTDIR`.
set -eu
KAPPABIN=$1
OUTDIR=$2
EVERY=${3:-1}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
GOLDEN=$(python3 -I "$ROOT/dev/oracle/golden.py" mode)
if [ "$GOLDEN" = replay ] && [ -n "${KAPPABIN_FALLBACK:-}" ]; then
  echo "lockstep_suite: golden replay: KAPPABIN_FALLBACK ignored, every tool from $KAPPABIN" >&2
  KAPPABIN_FALLBACK=
fi
TIER_A="simulation compiler boolean_parameters"
mkdir -p "$OUTDIR"
OUTDIR=$(cd "$OUTDIR" && pwd)
WORK=$(mktemp -d "${TMPDIR:-/tmp}/lockstep-suite-XXXXXX")
trap 'rm -rf "$WORK"' EXIT
if [ -n "${KAPPABIN_FALLBACK:-}" ]; then
  mkdir "$WORK/.bin"
  for f in "$KAPPABIN_FALLBACK"/*; do ln -s "$f" "$WORK/.bin/"; done
  # the Rust KaSa is used only when asked (LOCKSTEP_RUST_KASA=1): until
  # Phase 8c it refuses the default analyses the READMEs run before KaSim
  for f in "$KAPPABIN"/*; do
    [ "$(basename "$f")" = KaSa ] && [ -z "${LOCKSTEP_RUST_KASA:-}" ] && continue
    [ -f "$f" ] && [ -x "$f" ] && ln -sf "$f" "$WORK/.bin/"
  done
  KAPPABIN="$WORK/.bin/"
fi
for kind in $TIER_A; do
  for t in "$ROOT/tests/integration/$kind"/*/; do
    name=$(basename "$t")
    [ -f "$t/README" ] || continue
    trace="$OUTDIR/${kind}__${name}.jsonl"
    rm -f "$trace"
    cp -R "$t" "$WORK/$name"
    mkdir -p "$WORK/$name/output"
    # same cleanup as tests/integration/Makefile: keep only expected outputs
    find "$WORK/$name/output" -mindepth 1 -not -name '*.ref' -delete
    rm -f "$WORK/$name/error"
    ( cd "$WORK/$name" && \
      KAPPABIN="$KAPPABIN" KAPPA_LOCKSTEP="$trace" KAPPA_LOCKSTEP_EVERY="$EVERY" \
      sh README > /dev/null 2>&1 ) || true
    [ -f "$trace" ] || : > "$trace"   # no simulation run: empty trace
    rm -rf "${WORK:?}/$name"
    printf '%-60s %8s lines\n' "${kind}/${name}" "$(wc -l < "$trace")"
  done
done
if [ "$GOLDEN" = record ] && [ -n "${LOCKSTEP_GOLDEN_RECORD:-}" ]; then
  G=$(python3 -I "$ROOT/dev/oracle/golden.py" dir lockstep)
  mkdir -p "$G/files"; cp "$OUTDIR"/*.jsonl "$G/files/"
  python3 -I "$ROOT/dev/oracle/golden.py" provenance "$G/provenance.json"
  echo "lockstep_suite: traces recorded in $G/files" >&2
fi
