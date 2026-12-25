#!/bin/bash
# DV-4 / UB-140 regression probe for KaDE: OCaml vs Rust KaDE on big_1-shaped
# DNA ladders (dev/oracle/dv4_ladder.py) on both sides of OCaml's former
# smart_map depth limit, with and without --with-symmetries Forward.
# Compares exit code, stdout, stderr and the output files. Run it in PBS
# (each case takes about 1 min).
#
#   dev/oracle/kade_dv4_probe.sh OCAMLBIN RUSTBIN OUTDIR [CASES...]
#
# CASES are "A:NB:MODE" (MODE def | fwd); default: 2001:0, 9973:6, 9973:7,
# 9975:0 in both modes. Since UB-140 is fixed (2026-12-25) the Rust KaDE has
# no depth limit (DV-4 is no longer emulated): with an OCaml KaDE holding
# UB-140.patch (KNOWN_DIFFS_PATCHED_BIN, runs/11/patched-ub140/bin) every
# case must be SAME; with the unpatched OCaml the ladders above the limit end
# in "Stack overflow" in OCaml only, which is reported as KNOWN(DV-4)
# (DEVIATIONS.md, DV-4), not DIFF. Any other difference is DIFF.
set -u
[ $# -ge 3 ] || { echo "usage: $0 OCAMLBIN RUSTBIN OUTDIR [A:NB:MODE ...]" >&2; exit 2; }
OB=$(cd "$1" && pwd); RB=$(cd "$2" && pwd); mkdir -p "$3"; OUT=$(cd "$3" && pwd); shift 3
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
[ $# -gt 0 ] || set -- 2001:0:def 2001:0:fwd 9973:6:def 9973:7:def 9975:0:def 9973:6:fwd 9973:7:fwd 9975:0:fwd
one() {
  IFS=: read -r A NB MODE <<< "$1"
  d="$OUT/$A-$NB-$MODE"; rm -rf "$d"; mkdir -p "$d"
  python3 -I "$ROOT/dev/oracle/dv4_ladder.py" "$A" "$NB" > "$d/m.ka"
  F=""; [ "$MODE" = fwd ] && F="--with-symmetries Forward"
  for side in ocaml rust; do
    bin="$OB/KaDE"; [ $side = rust ] && bin="$RB/KaDE"
    mkdir -p "$d/$side"
    ( cd "$d/$side" && ulimit -s 8192 && timeout 3600 "$bin" ../m.ka -syntax 3 $F -d o > stdout 2> stderr; echo $? > rc )
  done
  if diff -r -q "$d/ocaml" "$d/rust" > /dev/null; then echo "SAME $1 rc=$(cat "$d/ocaml/rc")"
  elif [ "$(cat "$d/ocaml/rc")" = 2 ] && grep -q "exception Stack.overflow" "$d/ocaml/stderr" && ! grep -q "Stack.overflow" "$d/rust/stderr"; then
    echo "KNOWN(DV-4) $1 ocaml rc=2 (Stack overflow) rust rc=$(cat "$d/rust/rc")"
  else echo "DIFF $1 ocaml rc=$(cat "$d/ocaml/rc") rust rc=$(cat "$d/rust/rc")"; fi
}
export -f one; export OB RB OUT ROOT
printf '%s\n' "$@" | xargs -P "${JOBS:-8}" -I{} bash -c 'one {}' | sort | tee "$OUT/summary.txt"
! grep -q '^DIFF' "$OUT/summary.txt"
