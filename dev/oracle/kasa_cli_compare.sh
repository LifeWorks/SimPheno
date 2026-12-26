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
# A difference that dev/oracle/known_diffs.py attributes to a fixed upstream
# bug (docs/rust-rewrite/KNOWN_DIFFS.md; artifacts stdout, stderr, exit and
# the file paths) makes the case "KNOWN(UB-n)" instead of FAIL when it is
# the only kind of difference (env KNOWN_DIFFS=0: strict).
# With KNOWN_DIFFS_PATCHED_BIN holding a patched KaSa (its KASA_PATCHES
# lists a fix), the OCaml KaSa is the patched one (patched_bin.sh).
# Exit status 0 iff every case matches.
# Golden files (dev/oracle/golden.py, harness "kasa_cli"): with
# KAPPA_GOLDEN=SET the OCaml side of each case (stdout, stderr, exit code,
# the files its run added or changed in the case directory) comes from the
# golden set and OCAMLBIN is ignored; with KAPPA_GOLDEN_RECORD=STAGE it is
# also recorded. A case without a record fails (NOGOLDEN).
set -u
[ $# -ge 3 ] || { echo "usage: $0 OCAMLBIN RUSTBIN OUTDIR [CASEFILE]" >&2; exit 2; }
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
GOLDEN=$(python3 -I "$ROOT/dev/oracle/golden.py" mode) || exit 2
RUSTBIN=$(cd "$2" && pwd)
mkdir -p "$3"
OUTDIR=$(cd "$3" && pwd)
if [ "$GOLDEN" = replay ]; then
  OCAMLBIN=/nonexistent-ocaml-golden-mode
else
  OCAMLBIN=$(cd "$1" && pwd)
  # patched oracle (KNOWN_DIFFS_PATCHED_BIN whose KASA_PATCHES lists a fix):
  # the OCaml KaSa comes from there (docs/rust-rewrite/KNOWN_DIFFS.md,
  # "Patched KaSa oracle"); otherwise the given OCAMLBIN's KaSa
  OCAMLBIN=$("$ROOT/dev/oracle/known_diffs/patched_bin.sh" "$OCAMLBIN" "$OUTDIR/.bin-ocaml-patched") || exit 2
fi
GDIR=
[ "$GOLDEN" = live ] || { GDIR=$(python3 -I "$ROOT/dev/oracle/golden.py" dir kasa_cli) || exit 2; echo "golden $GOLDEN: $GDIR" >&2; }
CASES=${4:-$ROOT/dev/oracle/kasa_cli_cases.txt}
MODELS=$ROOT/dev/oracle/kasa_cli_models

mkdir -p "$OUTDIR/bin-ocaml" "$OUTDIR/bin-rust"
ln -sfn "$OCAMLBIN/KaSa" "$OUTDIR/bin-ocaml/KaSa"
ln -sfn "$RUSTBIN/KaSa" "$OUTDIR/bin-rust/KaSa"
# golden: a case's OCaml run is kept as NAME.{out,err,code}, NAME.files
# (every file of the case directory after the run) and NAME/ (the files
# that are not an unchanged copy of a model)
golden_save() { # name
  local n=$1 g="$GDIR/files"
  mkdir -p "$g"; rm -rf "${g:?}/$n"; mkdir -p "$g/$n"
  for x in out err code; do cp "$OUTDIR/ocaml/$n.$x" "$g/$n.$x"; done
  (cd "$OUTDIR/ocaml/$n" && find . -type f | sort) > "$g/$n.files"
  (cd "$OUTDIR/ocaml/$n" && find . -type f) | while read -r f; do
    if [ ! -f "$MODELS/$f" ] || ! cmp -s "$MODELS/$f" "$OUTDIR/ocaml/$n/$f"; then
      mkdir -p "$g/$n/$(dirname "$f")"; cp "$OUTDIR/ocaml/$n/$f" "$g/$n/$f"
    fi
  done
}
golden_restore() { # name
  local n=$1 g="$GDIR/files" d="$OUTDIR/ocaml/$1"
  if [ ! -f "$g/$n.code" ]; then
    echo "golden: no recorded OCaml run of $n" >&2
    echo NOGOLDEN > "$OUTDIR/ocaml/$n.code"; : > "$OUTDIR/ocaml/$n.out"; : > "$OUTDIR/ocaml/$n.err"; return
  fi
  for x in out err code; do cp "$g/$n.$x" "$OUTDIR/ocaml/$n.$x"; done
  (cd "$d" && find . -type f) | while read -r f; do grep -qxF "$f" "$g/$n.files" || rm -f "$d/$f"; done
  (cd "$g/$n" && find . -type f) | while read -r f; do mkdir -p "$d/$(dirname "$f")"; cp "$g/$n/$f" "$d/$f"; done
}

mask() {
  sed -e 's/Kappa Static Analyzer ([^)]*)/Kappa Static Analyzer (V)/g' \
      -e 's/Analysis launched at .*/Analysis launched at DATE/' \
      -e 's/CPU time: [^ ]* s\./CPU time: T s./' \
      -e 's|<TD>[0-9.e+-][0-9.e+-]*</TD><tr>$|<TD>T</TD><tr>|' "$1"
}

KD="$ROOT/dev/oracle/known_diffs.py"
KD_ACTIVE=; python3 -I "$KD" active && KD_ACTIVE=1
# known CASE ARTIFACT OCAMLFILE RUSTFILE (masked): prints UB-n iff explained
known() {
  [ -n "$KD_ACTIVE" ] || return 1
  local mo=@missing mr=@missing rc
  [ "$3" = @missing ] || { mo=$(mktemp); mask "$3" > "$mo"; }
  [ "$4" = @missing ] || { mr=$(mktemp); mask "$4" > "$mr"; }
  python3 -I "$KD" check kasa_cli_compare "$1" "$2" "$mo" "$mr"; rc=$?
  rm -f "${mo#@missing}" "${mr#@missing}"
  return $rc
}

ok=0; fail=0; kn=0
: > "$OUTDIR/summary.txt"
while IFS= read -r line; do
  case $line in ''|'#'*) continue ;; esac
  name=${line%%|*}; args=${line#*|}
  for side in ocaml rust; do
    d="$OUTDIR/$side/$name"
    rm -rf "$d"; mkdir -p "$d"
    cp "$MODELS"/* "$d/"
    if [ "$side" = ocaml ] && [ "$GOLDEN" = replay ]; then golden_restore "$name"; continue; fi
    ( cd "$d" && eval "set -- $args" && PATH="$OUTDIR/bin-$side:$PATH" timeout 600 KaSa "$@" > ../$name.out 2> ../$name.err < /dev/null
      echo $? > ../$name.code )
    [ "$side" = ocaml ] && [ "$GOLDEN" = record ] && golden_save "$name"
  done
  res=""; kres=""
  if [ "${name#refuse-}" != "$name" ]; then
    [ "$(cat "$OUTDIR/rust/$name.code")" = 3 ] && grep -q '^KaSa (Rust): .* is not ported yet$' "$OUTDIR/rust/$name.err" \
      || res="$res not-refused"
  else
    for x in out err code; do
      if ! cmp -s <(mask "$OUTDIR/ocaml/$name.$x") <(mask "$OUTDIR/rust/$name.$x"); then
        case $x in out) art=stdout ;; err) art=stderr ;; code) art=exit ;; esac
        if ub=$(known "$name" $art "$OUTDIR/ocaml/$name.$x" "$OUTDIR/rust/$name.$x"); then kres="$kres $ub:$x"
        else res="$res $x"; fi
      fi
    done
    files=$( (cd "$OUTDIR/ocaml/$name" && find . -type f; cd "$OUTDIR/rust/$name" && find . -type f) | sort -u)
    for f in $files; do
      o="$OUTDIR/ocaml/$name/$f"; r="$OUTDIR/rust/$name/$f"
      if [ ! -f "$o" ] || [ ! -f "$r" ]; then
        if ub=$(known "$name" "${f#./}" "$([ -f "$o" ] && echo "$o" || echo @missing)" "$([ -f "$r" ] && echo "$r" || echo @missing)"); then
          kres="$kres $ub:missing:$f"
        else res="$res missing:$f"; fi
        continue
      fi
      if ! cmp -s <(mask "$o") <(mask "$r"); then
        if ub=$(known "$name" "${f#./}" "$o" "$r"); then kres="$kres $ub:$f"
        else res="$res $f"; fi
      fi
    done
  fi
  if [ -z "$res" ] && [ -n "$kres" ]; then
    kn=$((kn+1)); echo "KNOWN($(echo $kres | tr ' ' '\n' | cut -d: -f1 | sort -u -t- -k2n | paste -sd,)) $name:$kres" >> "$OUTDIR/summary.txt"
  elif [ -z "$res" ]; then ok=$((ok+1)); echo "OK   $name" >> "$OUTDIR/summary.txt"
  else fail=$((fail+1)); echo "FAIL $name:$res" >> "$OUTDIR/summary.txt"; fi
done < "$CASES"
[ "$GOLDEN" = record ] && python3 -I "$ROOT/dev/oracle/golden.py" provenance "$GDIR/provenance.json"
cat "$OUTDIR/summary.txt"
if [ "$kn" = 0 ]; then echo "cases OK: $ok, FAIL: $fail"; else echo "cases OK: $ok, FAIL: $fail, KNOWN: $kn"; fi
[ "$fail" = 0 ]
