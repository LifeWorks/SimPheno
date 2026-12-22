#!/bin/bash
# Build the patched OCaml KaDE oracles of the known-diff hooks (patched_kade.py):
#   OUT/bin/KaDE              oracle + the patch of every UB given (combined)
#   OUT/bin/PATCHES           those UB ids, one per line
#   OUT/bin/only/UB-n/KaDE    oracle + UB-n.patch alone (attribution), when
#                             more than one UB is given
# in a copy of the oracle sources (OUT/src; the repository's own sources
# are never modified). Gates: export KNOWN_DIFFS_PATCHED_BIN=OUT/bin.
# Usage: build_patched_kade.sh OUT [UB-n ...]
#   default UBs: every fixed registry entry with an "oracle_patch"
set -eu
R=$(cd "$(dirname "$0")/../../.." && pwd)
KD=$R/dev/oracle/known_diffs
OUT=${1:?usage: build_patched_kade.sh OUT [UB-n ...]}; shift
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

reset_src() {
  rsync -a --delete "$R/core" "$R/dune-project" "$R"/*.opam "$R"/*.template "$W/"
  mkdir -p "$W/dev" "$W/gui"
  cp "$R/dev/get-git-version.ml" "$R/dev/load_files_into_ocaml_string_vars.sh" "$W/dev/"
  rsync -a --delete "$R/gui/js_lib" "$W/gui/"
}

build() { # build() DEST UB...
  local dest=$1; shift
  reset_src
  for ub in "$@"; do
    echo "== apply $ub.patch"
    (cd "$W" && patch -p1 --forward --no-backup-if-mismatch < "$KD/$ub.patch")
  done
  (cd "$W" && dune build core/odes/KaDE.exe 2>&1 | tail -30)
  mkdir -p "$dest"
  cp -f "$W/_build/default/core/odes/KaDE.exe" "$dest/KaDE"
  echo "== built $dest/KaDE ($*)"
}

if [ $# -gt 1 ]; then
  for ub in "$@"; do build "$BIN/only/$ub" "$ub"; done
fi
build "$BIN" "$@"
printf '%s\n' "$@" > "$BIN/PATCHES"
reset_src  # leave the copy unpatched
ls -la "$BIN"; cat "$BIN/PATCHES"
