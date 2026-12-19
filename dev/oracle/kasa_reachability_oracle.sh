#!/bin/bash
# Phase 8c (fork E): the KaSa reachability analysis, OCaml vs Rust, on the
# integration tests, the examples and kafuzz models, under several option
# sets. Each set is one kasa_compare.py run of the two oracle binaries
# (dev/oracle/oracle_kasa_reachability.exe: KaSa + the dump of the
# reachability results stored in the state; its Rust counterpart
# kasa-reachability-oracle), so both KaSa's outputs and the stored results
# (dead rules / agents, conditionally dead ones, separating transitions,
# constraints lists) are compared.
#
#   dev/oracle/kasa_reachability_oracle.sh OUT [SHARD/NSHARDS] [FUZZ_SEED0:N]
#
# Sets are numbered from 0; a shard runs the sets i with i % NSHARDS ==
# SHARD (default 0/1: all). SOURCES (default integration,examples,fuzz),
# OPTION_SETS (kasa_compare --option-sets, default def,dbg), JOBS, and
# RUST_BIN / OCAML_BIN (default: rust/target/release/kasa-reachability-oracle
# and _build/default/dev/oracle/oracle_kasa_reachability.exe) can be set in
# the environment; EXTRA is appended to every set (e.g. to switch off the
# domains that are not ported yet). Exit 1 when a set fails. Sets 21 and
# 22 (Phase 8d) add --compute-symmetries.
set -u
R=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$1
SHARD=${2:-0/1}
FUZZ=${3:-}
S=${SHARD%/*}; N=${SHARD#*/}
SOURCES=${SOURCES:-integration,examples,fuzz}
OPTION_SETS=${OPTION_SETS:-def,dbg}
RUST_BIN=${RUST_BIN:-$R/rust/target/release/kasa-reachability-oracle}
OCAML_BIN=${OCAML_BIN:-$R/_build/default/dev/oracle/oracle_kasa_reachability.exe}
EXTRA=${EXTRA:-}
SETS=(
  ""
  "--verbosity-level-for-reachability-analysis Full"
  "--verbosity-level-for-reachability-analysis Low"
  "--debugging-mode"
  "--contact-map-domain static"
  "--contact-map-domain static --verbosity-level-for-reachability-analysis Full"
  "--output-mode-for-reachability-analysis raw --verbosity-level-for-reachability-analysis High"
  "--output-mode-for-reachability-analysis english"
  "--hide-one-d-relations-from-cartesian-decomposition --smash-relations"
  "--no-views-domain --no-double-bonds-domain --no-sites-across-bonds-domain --no-counters-domain"
  "--no-double-bonds-domain --no-sites-across-bonds-domain"
  "--counters-accuracy octagons"
  "--counters-accuracy octo"
  "--counters-accuracy non-relational"
  "--counters-accuracy mi"
  "--contact-map-accuracy-level High"
  "--influence-map-accuracy-level High"
  "--compute-potential-cycles"
  "--compute-potential-cycles --contact-map-accuracy-level High --polymer-detection-accuracy-level High"
  "--compute-separating-transitions"
  "--compute-local-traces"
  "--print-efficiency --backdoor-dump-nbr-dead-rules --backdoor-dump-nbr-rules --backdoor-dump-nbr-constraints --backdoor-dump-nbr-nr-constraints --backdoor-dump-nbr-non-weakly-reversible-transitions --backdoor-dump-nbr-of-rules-with-non-weakly-reversible-transitions --backdoor-dump-nbr-scc --backdoor-dump-average-scc"
  "--compute-symmetries"
  "--compute-symmetries --contact-map-accuracy-level High --verbosity-level-for-reachability-analysis Full"
)
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
# run from OUT: nothing (output/, profiling.html) lands in the tree
cd "$OUT" || exit 1
FUZZARG=()
[ -n "$FUZZ" ] && FUZZARG=(--fuzz "$FUZZ")
status=0
for i in "${!SETS[@]}"; do
  [ $((i % N)) -eq "$S" ] || continue
  flags="--no-compute-influence-map ${SETS[$i]} $EXTRA"
  case "${SETS[$i]}" in *influence-map-accuracy*) flags="${SETS[$i]} $EXTRA" ;; esac
  python3 -I "$R/dev/oracle/kasa_compare.py" --ocaml "$OCAML_BIN" --rust "$RUST_BIN" \
    --out "$OUT/set$i" --jobs "${JOBS:-8}" --sources "$SOURCES" --option-sets "$OPTION_SETS" \
    "${FUZZARG[@]}" --extra-flags="$flags" > "$OUT/set$i.log" 2>&1
  r=$?
  echo "set $i [${SETS[$i]}] exit $r: $(grep -E '^ +(integration|examples|fuzz)' "$OUT/set$i.log" | tr -s ' ' | tr '\n' ';')"
  [ $r -eq 0 ] || status=1
done
exit $status
