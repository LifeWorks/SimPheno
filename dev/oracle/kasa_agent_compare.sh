#!/bin/bash
# Differential test of the Rust KaSaAgent against OCaml's (Phase 8d).
#
# usage: dev/oracle/kasa_agent_compare.sh OCAML_BIN_DIR RUST_BIN_DIR OUTDIR [STREAMS [FUZZ_SEED0:N]]
#
# Builds dev/oracle/oracle_kasa_ast.exe (the AST JSON of INIT requests) and
# runs dev/oracle/agent/kasa_agent_diff.py over the integration and example
# models (and FUZZ_SEED0:N kafuzz models): STREAMS (default 3) random
# message streams per model, byte-identical stdout/stderr/exit required.
# env JOBS (default 8). With KNOWN_DIFFS_PATCHED_BIN holding a patched KaSa
# (its KASA_PATCHES lists a fix), the OCaml KaSaAgent is the patched one.
# patched oracle (KNOWN_DIFFS_PATCHED_BIN whose KASA_PATCHES lists a fix):
# the OCaml KaSaAgent comes from there (docs/rust-rewrite/KNOWN_DIFFS.md,
# "Patched KaSa oracle")
# Golden files (dev/oracle/golden.py, harness "kasa_agent"): with
# KAPPA_GOLDEN=SET nothing OCaml is built or run (OCAML_BIN_DIR is ignored):
# the ASTs and the OCaml answers come from the golden set
# (kasa_agent_diff.py); KAPPA_GOLDEN_RECORD=STAGE records them.
set -u
O=$1; R=$(cd "$2" && pwd); OUT=$3; STREAMS=${4:-3}; FUZZ=${5:-}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$OUT"
AST="$ROOT/_build/default/dev/oracle/oracle_kasa_ast.exe"
if [ "$(python3 -I "$ROOT/dev/oracle/golden.py" mode)" = replay ]; then
  O=/nonexistent-ocaml-golden-mode; AST=/nonexistent-ast-golden-mode
else
O=$(cd "$O" && pwd)
O=$("$ROOT/dev/oracle/known_diffs/patched_bin.sh" "$O" "$(cd "$OUT" && pwd)/.bin-ocaml-patched") || exit 2
( cd "$ROOT" && eval "$(opam env --switch=kappa-oracle)" && dune build dev/oracle/oracle_kasa_ast.exe ) || exit 2
fi
python3 -I "$ROOT/dev/oracle/agent/kasa_agent_diff.py" --ocaml "$O/KaSaAgent" --rust "$R/KaSaAgent" \
  --ast "$AST" --out "$OUT" --streams "$STREAMS" \
  --jobs "${JOBS:-8}" --sources "integration,examples${FUZZ:+,fuzz}" ${FUZZ:+--fuzz $FUZZ}
