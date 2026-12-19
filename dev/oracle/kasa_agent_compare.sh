#!/bin/bash
# Differential test of the Rust KaSaAgent against OCaml's (Phase 8d).
#
# usage: dev/oracle/kasa_agent_compare.sh OCAML_BIN_DIR RUST_BIN_DIR OUTDIR [STREAMS [FUZZ_SEED0:N]]
#
# Builds dev/oracle/oracle_kasa_ast.exe (the AST JSON of INIT requests) and
# runs dev/oracle/agent/kasa_agent_diff.py over the integration and example
# models (and FUZZ_SEED0:N kafuzz models): STREAMS (default 3) random
# message streams per model, byte-identical stdout/stderr/exit required.
# env JOBS (default 8).
set -u
O=$(cd "$1" && pwd); R=$(cd "$2" && pwd); OUT=$3; STREAMS=${4:-3}; FUZZ=${5:-}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
( cd "$ROOT" && eval "$(opam env --switch=kappa-oracle)" && dune build dev/oracle/oracle_kasa_ast.exe ) || exit 2
python3 -I "$ROOT/dev/oracle/agent/kasa_agent_diff.py" --ocaml "$O/KaSaAgent" --rust "$R/KaSaAgent" \
  --ast "$ROOT/_build/default/dev/oracle/oracle_kasa_ast.exe" --out "$OUT" --streams "$STREAMS" \
  --jobs "${JOBS:-8}" --sources "integration,examples${FUZZ:+,fuzz}" ${FUZZ:+--fuzz $FUZZ}
