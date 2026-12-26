#!/bin/bash
# The OCaml binary directory a KaSim or KaSa gate must use (docs/rust-rewrite/
# KNOWN_DIFFS.md, "Patched KaSim oracle", "Patched KaSa oracle"):
#
#   dev/oracle/known_diffs/patched_bin.sh OCAMLBIN DIR
#
# When $KNOWN_DIFFS_PATCHED_BIN holds a patched KaSim (build_patched.sh), DIR
# is (re)made as symlinks to OCAMLBIN/* with the simulating tools
# (PATCHED_SIM_TOOLS: KaSim KaStor KaSimAgent KaMoHa KappaSwitchman) taken
# from $KNOWN_DIFFS_PATCHED_BIN instead, and DIR is printed. KaSa and
# KaSaAgent (PATCHED_KASA_TOOLS) are taken from there too only when its
# KASA_PATCHES file lists a UB (a fix whose registry entry says
# "patched_kasa": true); otherwise they stay unpatched (their fixes are
# explained by known-diff rules or argv substitutions). KaDE stays
# unpatched (its fixes are explained by known-diff rules and hooks), except
# in integration_compare.sh, which adds it to PATCHED_SIM_TOOLS (no hook
# rerun there: the KaDE fixes are compared strictly).
# Otherwise OCAMLBIN is printed unchanged. KNOWN_DIFFS=0 (strict mode)
# disables the substitution too. A note goes to stderr either way.
#
#   dev/oracle/known_diffs/patched_bin.sh --kasa NAME DEFAULT
#
# prints $KNOWN_DIFFS_PATCHED_BIN/NAME when the patched-KaSa path is active
# (KASA_PATCHES not empty, not KNOWN_DIFFS=0) and that file exists, else
# DEFAULT: for the KaSa stage oracles (e.g. oracle_kasa_reachability in
# kasa_reachability_oracle.sh).
set -eu
P=${KNOWN_DIFFS_PATCHED_BIN:-}
kasa_active() {
  [ "${KNOWN_DIFFS:-1}" != 0 ] && [ -n "$P" ] && grep -q '[^[:space:]]' "$P/KASA_PATCHES" 2>/dev/null
}
if [ "${1:-}" = --kasa ]; then
  NAME=${2:?usage: patched_bin.sh --kasa NAME DEFAULT}; DEFAULT=${3:?usage: patched_bin.sh --kasa NAME DEFAULT}
  if kasa_active && [ -x "$P/$NAME" ]; then
    echo "patched_bin: OCaml $NAME from $P (KASA_PATCHES: $(tr '\n' ' ' < "$P/KASA_PATCHES"))" >&2
    echo "$(cd "$P" && pwd)/$NAME"
  else
    echo "$DEFAULT"
  fi
  exit 0
fi
OCAMLBIN=$(cd "${1:?usage: patched_bin.sh OCAMLBIN DIR}" && pwd)
DIR=${2:?usage: patched_bin.sh OCAMLBIN DIR}
if [ "${KNOWN_DIFFS:-1}" = 0 ] || [ -z "$P" ] || [ ! -x "$P/KaSim" ]; then
  [ -n "$P" ] && [ "${KNOWN_DIFFS:-1}" != 0 ] && echo "patched_bin: no KaSim in $P: unpatched OCaml simulation tools" >&2
  echo "$OCAMLBIN"; exit 0
fi
TOOLS=${PATCHED_SIM_TOOLS:-KaSim KaStor KaSimAgent KaMoHa KappaSwitchman}
kasa_active && TOOLS="$TOOLS ${PATCHED_KASA_TOOLS:-KaSa KaSaAgent}"
P=$(cd "$P" && pwd)
rm -rf "$DIR"; mkdir -p "$DIR"; DIR=$(cd "$DIR" && pwd)
for f in "$OCAMLBIN"/*; do ln -s "$f" "$DIR/"; done
used=
for t in $TOOLS; do
  if [ -x "$P/$t" ]; then rm -f "$DIR/$t"; ln -s "$P/$t" "$DIR/$t"; used="$used $t"; fi
done
echo "patched_bin: OCaml$used from $P (PATCHES: $(tr '\n' ' ' < "$P/PATCHES" 2>/dev/null))" >&2
echo "$DIR"
