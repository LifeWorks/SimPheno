#!/bin/bash
# The OCaml binary directory a KaSim gate must use (docs/rust-rewrite/
# KNOWN_DIFFS.md, "Patched KaSim oracle"):
#
#   dev/oracle/known_diffs/patched_bin.sh OCAMLBIN DIR
#
# When $KNOWN_DIFFS_PATCHED_BIN holds a patched KaSim (build_patched.sh), DIR
# is (re)made as symlinks to OCAMLBIN/* with the simulating tools
# (PATCHED_SIM_TOOLS: KaSim KaStor KaSimAgent KaMoHa KappaSwitchman) taken
# from $KNOWN_DIFFS_PATCHED_BIN instead, and DIR is printed; KaSa and KaDE
# stay unpatched (their fixes are explained by known-diff rules and hooks).
# Otherwise OCAMLBIN is printed unchanged. KNOWN_DIFFS=0 (strict mode)
# disables the substitution too. A note goes to stderr either way.
set -eu
OCAMLBIN=$(cd "${1:?usage: patched_bin.sh OCAMLBIN DIR}" && pwd)
DIR=${2:?usage: patched_bin.sh OCAMLBIN DIR}
P=${KNOWN_DIFFS_PATCHED_BIN:-}
if [ "${KNOWN_DIFFS:-1}" = 0 ] || [ -z "$P" ] || [ ! -x "$P/KaSim" ]; then
  [ -n "$P" ] && [ "${KNOWN_DIFFS:-1}" != 0 ] && echo "patched_bin: no KaSim in $P: unpatched OCaml simulation tools" >&2
  echo "$OCAMLBIN"; exit 0
fi
P=$(cd "$P" && pwd)
rm -rf "$DIR"; mkdir -p "$DIR"; DIR=$(cd "$DIR" && pwd)
for f in "$OCAMLBIN"/*; do ln -s "$f" "$DIR/"; done
used=
for t in ${PATCHED_SIM_TOOLS:-KaSim KaStor KaSimAgent KaMoHa KappaSwitchman}; do
  if [ -x "$P/$t" ]; then rm -f "$DIR/$t"; ln -s "$P/$t" "$DIR/$t"; used="$used $t"; fi
done
echo "patched_bin: OCaml$used from $P (PATCHES: $(tr '\n' ' ' < "$P/PATCHES" 2>/dev/null))" >&2
echo "$DIR"
