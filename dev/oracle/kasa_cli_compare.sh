#!/bin/bash
# Compare the OCaml and the Rust KaSa on a list of command lines (Phase 8a):
# help texts, option errors, --version, the analyses that are skipped, the
# compilation chain on small models. For each case: stdout, stderr, exit code
# and every file under output/ must be identical after masking what depends
# on the run (version string V, launch date and host, CPU times, profiling
# durations).
#
#   dev/oracle/kasa_cli_compare.sh OCAMLBIN RUSTBIN OUTDIR [CASEFILE]
#
# CASEFILE (default dev/oracle/kasa_cli_cases.txt): one case per line,
# "NAME|ARGS" (ARGS split by the shell, run in a directory holding the models
# of dev/oracle/kasa_cli_models/). A NAME starting with "refuse-" is a case
# the Rust KaSa must refuse (an analysis not ported yet): it must exit 3 with
# "KaSa (Rust): ... is not ported yet" on stderr. Both binaries run as
# "KaSa" found on $PATH (KaSa prints argv in its output files).
# Exit status 0 iff every case matches.
set -u
[ $# -ge 3 ] || { echo "usage: $0 OCAMLBIN RUSTBIN OUTDIR [CASEFILE]" >&2; exit 2; }
OCAMLBIN=$(cd "$1" && pwd)
RUSTBIN=$(cd "$2" && pwd)
mkdir -p "$3"
OUTDIR=$(cd "$3" && pwd)
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
CASES=${4:-$ROOT/dev/oracle/kasa_cli_cases.txt}
MODELS=$ROOT/dev/oracle/kasa_cli_models

mkdir -p "$OUTDIR/bin-ocaml" "$OUTDIR/bin-rust"
ln -sfn "$OCAMLBIN/KaSa" "$OUTDIR/bin-ocaml/KaSa"
ln -sfn "$RUSTBIN/KaSa" "$OUTDIR/bin-rust/KaSa"

mask() {
  sed -e 's/Kappa Static Analyzer ([^)]*)/Kappa Static Analyzer (V)/g' \
      -e 's/Analysis launched at .*/Analysis launched at DATE/' \
      -e 's/CPU time: [^ ]* s\./CPU time: T s./' \
      -e 's|<TD>[0-9.e+-][0-9.e+-]*</TD><tr>$|<TD>T</TD><tr>|' "$1"
}

ok=0; fail=0
: > "$OUTDIR/summary.txt"
while IFS= read -r line; do
  case $line in ''|'#'*) continue ;; esac
  name=${line%%|*}; args=${line#*|}
  for side in ocaml rust; do
    d="$OUTDIR/$side/$name"
    rm -rf "$d"; mkdir -p "$d"
    cp "$MODELS"/* "$d/"
    ( cd "$d" && eval "set -- $args" && PATH="$OUTDIR/bin-$side:$PATH" timeout 600 KaSa "$@" > ../$name.out 2> ../$name.err < /dev/null
      echo $? > ../$name.code )
  done
  res=""
  if [ "${name#refuse-}" != "$name" ]; then
    [ "$(cat "$OUTDIR/rust/$name.code")" = 3 ] && grep -q '^KaSa (Rust): .* is not ported yet$' "$OUTDIR/rust/$name.err" \
      || res="$res not-refused"
  else
    for x in out err code; do
      cmp -s <(mask "$OUTDIR/ocaml/$name.$x") <(mask "$OUTDIR/rust/$name.$x") || res="$res $x"
    done
    files=$( (cd "$OUTDIR/ocaml/$name" && find . -type f; cd "$OUTDIR/rust/$name" && find . -type f) | sort -u)
    for f in $files; do
      o="$OUTDIR/ocaml/$name/$f"; r="$OUTDIR/rust/$name/$f"
      if [ ! -f "$o" ] || [ ! -f "$r" ]; then res="$res missing:$f"; continue; fi
      cmp -s <(mask "$o") <(mask "$r") || res="$res $f"
    done
  fi
  if [ -z "$res" ]; then ok=$((ok+1)); echo "OK   $name" >> "$OUTDIR/summary.txt"
  else fail=$((fail+1)); echo "FAIL $name:$res" >> "$OUTDIR/summary.txt"; fi
done < "$CASES"
cat "$OUTDIR/summary.txt"
echo "cases OK: $ok, FAIL: $fail"
[ "$fail" = 0 ]
