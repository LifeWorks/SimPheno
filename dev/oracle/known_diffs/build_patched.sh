#!/bin/bash
# Build the patched OCaml oracle binaries of the fixed upstream bugs whose
# registry entry has an "oracle_patch" (docs/rust-rewrite/KNOWN_DIFFS.md,
# "Patched oracle"):
#   OUT/bin/{KaSim,KaStor,KaDE,KaSa,KaSimAgent,KaSaAgent,KaMoHa,KappaSwitchman}
#                             oracle sources + the patch of every UB given
#                             (combined; a complete OCAMLBIN-like directory)
#   OUT/bin/PATCHES           those UB ids, one per line
#   OUT/bin/kappa_oracle      the Layer-2 data-structure oracle
#                             (dev/oracle/kappa_oracle.ml) on the patched
#                             sources, for the differential tests of fixed
#                             data structures (e.g. ValMap, UB-1/UB-9)
#   OUT/bin/oracle_causal     the Layer-2 causal/Dag oracle on the patched
#                             sources (kappa-cflow/tests/oracle_causal.rs;
#                             story table, UB-61/UB-62)
#   OUT/bin/{oracle_trace,oracle_kastor,oracle_blackboard,oracle_heuristics,
#            oracle_cflow1}   the Layer-2 oracles that read traces
#                             (Model.of_yojson: kappa-trace oracle_trace.rs,
#                             kappa-cflow oracle_kastor/oracle_blackboard/
#                             oracle_heuristics/oracle_cflow.rs; unary-rate
#                             radius, UB-14)
#   OUT/bin/oracle_toolset    the Layer-2 KaSa/KaStor toolset oracle
#                             (Int_storage, Map_wrapper/SetMap, Dictionary,
#                             Misc_sa: kappa-toolset oracle_storage.rs,
#                             oracle_setmap.rs, oracle_misc.rs; batch b5,
#                             UB-41..UB-51)
#   OUT/bin/oracle_infra      the Layer-2 Loggers/Exception/StoryProfiling/
#                             Graph_json oracle (kappa-params oracle_params.rs,
#                             kappa-logging oracle_graph.rs; UB-34, UB-38,
#                             UB-39)
#   OUT/bin/{oracle_kasa_frontend,oracle_kasa_influence,oracle_kasa_numerical,
#            oracle_kasa_mvbdu,oracle_kasa_reachability,oracle_kasa_symmetries}
#                             the KaSa stage oracles on the patched sources
#                             (oracle_kasa_reachability is a copy of KaSa's
#                             main: kasa_reachability_oracle.sh, kasa crate
#                             oracle_reachability.rs; the others: the Rust
#                             oracle tests of kappa-kasa, kappa-numerical,
#                             kappa-mvbdu, kappa-symmetries)
#   OUT/bin/KASA_PATCHES      the UBs given whose registry entry has
#                             "patched_kasa": true, one per line (may be
#                             empty): when it is not empty, the KaSa gates run
#                             the patched KaSa, KaSaAgent and KaSa stage
#                             oracles of OUT/bin (patched_bin.sh,
#                             known_diffs.patched_kasa_bin, oracle-client
#                             kasa_oracle_path; KNOWN_DIFFS.md "Patched KaSa
#                             oracle"); when it is empty or missing, they keep
#                             the unpatched KaSa
#   OUT/bin/only/UB-n/KaDE    sources + UB-n.patch alone, for the KaDE hooks'
#                             attribution (patched_kade.py), when more than
#                             one UB is given and UB-n has a KaDE hook
# in a copy of the oracle sources (OUT/src; the repository's own sources
# are never modified). The copy prints the version string of the
# repository's OCaml KaSim (PATCHED_VERSION overrides it), so that the
# outputs that quote it stay byte-identical.
# Gates: export KNOWN_DIFFS_PATCHED_BIN=OUT/bin.
# Usage: build_patched.sh OUT [UB-n ...]
#   default UBs: every fixed registry entry with an "oracle_patch"
set -eu -o pipefail  # pipefail: a failing dune build must stop the script (it is piped into tail)
R=$(cd "$(dirname "$0")/../../.." && pwd)
KD=$R/dev/oracle/known_diffs
OUT=${1:?usage: build_patched.sh OUT [UB-n ...]}; shift
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
if [ $# -eq 0 ]; then
  set -- $(python3 -I - "$KD" <<'PY'
import json, os, re, sys
d = sys.argv[1]
fs = sorted((f for f in os.listdir(d) if re.match(r"^UB-\d+\.json$", f)), key=lambda f: int(f[3:-5]))
for f in fs:
    e = json.load(open(os.path.join(d, f)))
    if e.get("status", "fixed") == "fixed" and e.get("oracle_patch"):
        print(e["ub"])
PY
)
fi
[ $# -gt 0 ] || { echo "no UB with an oracle_patch" >&2; exit 1; }
W=$OUT/src; BIN=$OUT/bin
mkdir -p "$W" "$BIN"
if [ -z "${PATCHED_VERSION:-}" ]; then
  v=$("$R/_build/install/default/bin/KaSim" --version 2>/dev/null || true)
  PATCHED_VERSION=${v#Kappa Simulator: }
fi
echo "== version string: ${PATCHED_VERSION:-unkown}"
TOOLS="KaSim KaStor KaDE KaSa KaSimAgent KaSaAgent KaMoHa KappaSwitchman"
# Layer-2 oracles of fixed code (kappa_oracle: ValMap UB-1/UB-9, compiler;
# oracle_causal: Dag story table UB-61/UB-62; the trace readers: UB-14;
# the KaSa stage oracles: the patched-KaSa path, KASA_PATCHES below;
# oracle_infra: profiling, exception and graph texts, UB-34/UB-38/UB-39;
# oracle_toolset: Int_storage, SetMap, Dictionary, Misc_sa, UB-41..UB-51)
ORACLES="kappa_oracle oracle_causal oracle_trace oracle_kastor oracle_blackboard oracle_heuristics oracle_cflow1 oracle_infra oracle_toolset
  oracle_kasa_frontend oracle_kasa_influence oracle_kasa_numerical oracle_kasa_mvbdu oracle_kasa_reachability oracle_kasa_symmetries"
target() {
  case $1 in
    KaSim) echo core/main/KaSim.exe ;;
    KaDE) echo core/odes/KaDE.exe ;;
    KaSa) echo core/KaSa_rep/main/KaSa.exe ;;
    *) echo core/agents/$1.exe ;;
  esac
}

reset_src() {
  rsync -a --delete "$R/core" "$R/dune-project" "$R"/*.opam "$R"/*.template "$W/"
  mkdir -p "$W/dev" "$W/gui"
  cp "$R/dev/load_files_into_ocaml_string_vars.sh" "$W/dev/"
  # fixed version string (the copy is not a git checkout); rewritten only
  # when it changes, so that dune keeps its incremental build
  printf 'let () = print_string "let t = \\"%s\\"\\n"\n' "${PATCHED_VERSION:-unkown}" > "$W/dev/get-git-version.ml.new"
  cmp -s "$W/dev/get-git-version.ml.new" "$W/dev/get-git-version.ml" 2>/dev/null \
    && rm "$W/dev/get-git-version.ml.new" || mv "$W/dev/get-git-version.ml.new" "$W/dev/get-git-version.ml"
  rsync -a --delete "$R/gui/js_lib" "$W/gui/"
  # the Layer-2 oracles of $ORACLES alone (dev/oracle/dune holds many
  # executables): their sources and dune stanzas
  mkdir -p "$W/dev/oracle"
  for o in $ORACLES; do
    cp "$R/dev/oracle/$o.ml" "$W/dev/oracle/"
    [ ! -f "$R/dev/oracle/$o.mli" ] || cp "$R/dev/oracle/$o.mli" "$W/dev/oracle/"
  done
  awk -v want=" $(echo $ORACLES) " '/^\(executable/{keep=0; s=1; buf=$0; next}
    s==1 && /^ \(name /{n=$2; sub(/\)$/,"",n); keep=index(want," " n " ")>0; s=0; if(keep) print buf}
    keep{print}' "$R/dev/oracle/dune" > "$W/dev/oracle/dune.new"
  cmp -s "$W/dev/oracle/dune.new" "$W/dev/oracle/dune" 2>/dev/null \
    && rm "$W/dev/oracle/dune.new" || mv "$W/dev/oracle/dune.new" "$W/dev/oracle/dune"
}

build() { # build() DEST "TOOLS" UB...
  local dest=$1 tools=$2; shift 2
  reset_src
  for ub in "$@"; do
    echo "== apply $ub.patch"
    (cd "$W" && patch -p1 --forward --no-backup-if-mismatch < "$KD/$ub.patch")
  done
  local ts= t
  for t in $tools; do ts="$ts $(target "$t")"; done
  (cd "$W" && dune build $ts 2>&1 | tail -30)
  mkdir -p "$dest"
  for t in $tools; do cp -f "$W/_build/default/$(target "$t")" "$dest/$t"; done
  echo "== built $tools in $dest ($*)"
}

has_kade_hook() {
  python3 -I - "$KD/$1.json" <<'PY'
import json, sys
e = json.load(open(sys.argv[1]))
sys.exit(0 if any("kade_compare" in r.get("gates", []) and "hook" in r.get("expect", {}) for r in e.get("rules", [])) else 1)
PY
}

if [ $# -gt 1 ]; then
  for ub in "$@"; do
    has_kade_hook "$ub" && build "$BIN/only/$ub" KaDE "$ub"
  done
fi
build "$BIN" "$TOOLS" "$@"
for o in $ORACLES; do
  (cd "$W" && dune build dev/oracle/$o.exe 2>&1 | tail -30)
  cp -f "$W/_build/default/dev/oracle/$o.exe" "$BIN/$o"
done
printf '%s\n' "$@" > "$BIN/PATCHES"
python3 -I - "$KD" "$@" > "$BIN/KASA_PATCHES" <<'PY'
import json, os, sys
for ub in sys.argv[2:]:
    if json.load(open(os.path.join(sys.argv[1], ub + ".json"))).get("patched_kasa"):
        print(ub)
PY
reset_src  # leave the copy unpatched
ls -la "$BIN"; cat "$BIN/PATCHES"; echo "== KASA_PATCHES: $(tr '\n' ' ' < "$BIN/KASA_PATCHES")"
