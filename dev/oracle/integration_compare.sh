#!/bin/bash
# Run integration tests twice, once with the OCaml tools and once with the
# Rust KaSim (OCaml for every other tool), and compare every output file
# (docs/rust-rewrite/INTEGRATION.md).
#
#   dev/oracle/integration_compare.sh OCAMLBIN RUSTBIN OUTDIR [KIND|KIND/TEST ...]
#
# OCAMLBIN: directory of the OCaml binaries (_build/install/default/bin);
#           with KNOWN_DIFFS_PATCHED_BIN set to a patched oracle holding a
#           KaSim, the OCaml KaSim, KaStor and agents come from there
#           (dev/oracle/known_diffs/patched_bin.sh), on both sides, and so
#           does KaDE (the combined patched KaDE: the KaDE fixes are then
#           compared strictly here, as the KaDE hooks' ctx["rerun"], which
#           needs a rerun of a whole README, is not available in this
#           script; INTEGRATION_KADE_PATCHED=0 keeps the unpatched KaDE).
# RUSTBIN:  directory containing the Rust KaSim (rust/target/release).
# KINDS default to the Tier-A ones: simulation compiler boolean_parameters.
# Env: JOBS (parallel tests, default 8), TIMEOUT (seconds per README run,
# default 1800), RUST_TOOLS and KASA_KINDS (see below).
#
# Each README runs as tests/integration/Makefile runs it (cwd = a scratch copy
# of the test directory, stdout > output/LOG, stderr > output/error.log),
# under OUTDIR/{ocaml,rust}/KIND/TEST. Then, for every file of either
# output/ directory (except *.ref):
#   - the two files, after the Makefile's sed filter
#     ('/uuid/d;/generation time/d;/Kappa Static Analyzer/d;/Analysis launched at/d'),
#     must be byte-identical (DIFF otherwise);
#   - the same comparison without the filter, uuid values and KaSa's
#     launch date and KaSa version (DV-2) masked (`uuid_mask` below) is
#     reported as RAWDIFF;
# and, for every *.ref, if the OCaml output matches it as `make` checks it,
# the Rust one must match too (REFFAIL otherwise).
# A STATUS/MISSING/DIFF/RAWDIFF that dev/oracle/known_diffs.py attributes to
# a fixed upstream bug is reported as "KNOWN(UB-n) ..." instead (and its
# REFFAIL check is skipped); a test whose only differences are known is
# "KNOWN" (docs/rust-rewrite/KNOWN_DIFFS.md; env KNOWN_DIFFS=0: strict).
# Summary in OUTDIR/summary.txt; exit status 0 iff no DIFF/RAWDIFF/REFFAIL.
#
# Golden files (dev/oracle/golden.py; docs/rust-rewrite/TESTING.md):
# KAPPA_GOLDEN=SET (replay): the OCaml side is not run; its output/
# directories and exit statuses come from the golden set (harness
# "integration", flavour KAPPA_GOLDEN_FLAVOUR), OCAMLBIN is ignored (it may
# not exist), and the rust side runs every tool from RUSTBIN (RUST_TOOLS and
# KASA_KINDS are ignored: there is no OCaml tool to mix in). RUSTBIN
# "golden": both sides come from the golden set (the .ref check of a
# recorded flavour). KAPPA_GOLDEN_RECORD=STAGE (record): as live, and the
# OCaml side's output/ directories and statuses are also written to STAGE.
set -u
[ $# -ge 3 ] || { echo "usage: $0 OCAMLBIN RUSTBIN OUTDIR [KIND|KIND/TEST ...]" >&2; exit 2; }
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
GOLDEN=$(python3 -I "$ROOT/dev/oracle/golden.py" mode) || exit 2
GOLDEN_RUST=
if [ "$GOLDEN" = replay ]; then
  OCAMLBIN=/nonexistent-ocaml-golden-mode
  if [ "$2" = golden ]; then GOLDEN_RUST=1; RUSTBIN=/nonexistent-rust-golden-mode; else RUSTBIN=$(cd "$2" && pwd); fi
  GDIR=$(python3 -I "$ROOT/dev/oracle/golden.py" dir integration) || exit 2
  echo "golden replay: OCaml side from $GDIR ($(python3 -I "$ROOT/dev/oracle/golden.py" flavour))" >&2
else
  OCAMLBIN=$(cd "$1" && pwd)
  RUSTBIN=$(cd "$2" && pwd)
fi
mkdir -p "$3"
OUTDIR=$(cd "$3" && pwd)
shift 3
# patched oracle (KNOWN_DIFFS_PATCHED_BIN holding a KaSim): the OCaml
# simulation tools come from there (docs/rust-rewrite/KNOWN_DIFFS.md)
PST=${PATCHED_SIM_TOOLS:-KaSim KaStor KaSimAgent KaMoHa KappaSwitchman}
[ "${INTEGRATION_KADE_PATCHED:-1}" = 0 ] || PST="$PST KaDE"
if [ "$GOLDEN" != replay ]; then
  OCAMLBIN=$(PATCHED_SIM_TOOLS="$PST" "$ROOT/dev/oracle/known_diffs/patched_bin.sh" "$OCAMLBIN" "$OUTDIR/.bin-ocaml-patched") || exit 2
fi
if [ "$GOLDEN" = record ]; then
  GDIR=$(python3 -I "$ROOT/dev/oracle/golden.py" dir integration) || exit 2
  echo "golden record: OCaml side ($OCAMLBIN) also written to $GDIR" >&2
fi
JOBS=${JOBS:-8}
TIMEOUT=${TIMEOUT:-1800}
[ $# -gt 0 ] || set -- simulation compiler boolean_parameters
export OUTDIR ROOT TIMEOUT
KD="$ROOT/dev/oracle/known_diffs.py"
KD_ACTIVE=; python3 -I "$KD" active && KD_ACTIVE=1
export KD KD_ACTIVE

# Binary directories. The Rust KaSim is *copied* next to symlinks to the
# OCaml tools: KaSim starts KaStor from the directory of its own executable.
# Both sides run with the same KAPPABIN string ($OUTDIR/.bin/, a symlink
# switched between the two runs): Arg prints argv[0] in its messages.
rm -rf "$OUTDIR/.bin-rust" "$OUTDIR/.bin-ocaml" "$OUTDIR/.bin" "$OUTDIR/ocaml" "$OUTDIR/rust" "$OUTDIR/results"
mkdir -p "$OUTDIR/.bin-rust" "$OUTDIR/.bin-ocaml" "$OUTDIR/results"
if [ "$GOLDEN" = replay ]; then
  # no OCaml tool: the rust side runs every tool of RUSTBIN
  if [ -z "$GOLDEN_RUST" ]; then
    for t in KaSim KaStor KaSa KaDE KaSimAgent KaSaAgent KaMoHa KappaSwitchman; do
      cp "$RUSTBIN/$t" "$OUTDIR/.bin-rust/$t" || { echo "no Rust $t in $RUSTBIN" >&2; exit 2; }
    done
    echo "rust side (golden replay): every tool from $RUSTBIN" >&2
  fi
  RUST_TOOLS=golden; KASA_KINDS=
else
for f in "$OCAMLBIN"/*; do ln -s "$f" "$OUTDIR/.bin-rust/"; ln -s "$f" "$OUTDIR/.bin-ocaml/"; done
# RUST_TOOLS (default: KaSim, plus KaStor when RUSTBIN has one) are the Rust
# binaries copied into the "rust" side; e.g. RUST_TOOLS=KaStor compares
# OCaml KaSim + Rust KaStor (stories from OCaml-written traces) with OCaml.
# RUST_TOOLS may list KaDE (Phase 9): the Rust KaDE then runs every KaDE
# command on the rust side (the kade and symmetries kinds), in both passes
# below (.bin-rust-nokasa is a copy of .bin-rust with only KaSa switched).
if [ -z "${RUST_TOOLS:-}" ]; then
  RUST_TOOLS=KaSim
  [ -x "$RUSTBIN/KaStor" ] && RUST_TOOLS="KaSim KaStor"
fi
for t in $RUST_TOOLS; do
  rm -f "$OUTDIR/.bin-rust/$t"
  cp "$RUSTBIN/$t" "$OUTDIR/.bin-rust/$t" || { echo "no Rust $t in $RUSTBIN" >&2; exit 2; }
done
echo "rust side: $RUST_TOOLS from $RUSTBIN" >&2
fi
# RUST_TOOLS may list KaSa (Phase 8). The Rust KaSa refuses the analyses it
# does not have yet, so it is used only for the test kinds listed in
# KASA_KINDS (default: none); every other kind runs, on the rust side, with
# .bin-rust-nokasa (the same tools but the OCaml KaSa), in a second pass.
KASA_KINDS=${KASA_KINDS:-}
rm -rf "$OUTDIR/.bin-rust-nokasa"
[ "$GOLDEN" = replay ] || case " $RUST_TOOLS " in
  *" KaSa "*)
    mkdir -p "$OUTDIR/.bin-rust-nokasa"
    for f in "$OUTDIR/.bin-rust"/*; do cp -P "$f" "$OUTDIR/.bin-rust-nokasa/"; done
    rm -f "$OUTDIR/.bin-rust-nokasa/KaSa"
    ln -s "$OCAMLBIN/KaSa" "$OUTDIR/.bin-rust-nokasa/KaSa"
    echo "rust KaSa for the kinds: ${KASA_KINDS:-(none)}" >&2 ;;
esac
export BIN="$OUTDIR/.bin/"
for side in ocaml rust; do mkdir -p "$OUTDIR/$side" && cp -R "$ROOT/tests/integration/." "$OUTDIR/$side/"; done

tests=""
for k in "$@"; do
  case $k in
    */*) tests="$tests $k" ;;
    *) for t in "$ROOT/tests/integration/$k"/*/; do
         [ -f "$t/README" ] && tests="$tests $k/$(basename "$t")"
       done ;;
  esac
done

run_side() {
  kt=$1; side=$2
  kind=${kt%%/*}
  d="$OUTDIR/$side/$kt"
  mkdir -p "$OUTDIR/$side/$kind"
  # files next to the test directories (READMEs may refer to ../x.ka)
  for f in "$ROOT/tests/integration/$kind"/*; do
    [ -f "$f" ] && [ ! -e "$OUTDIR/$side/$kind/$(basename "$f")" ] && cp "$f" "$OUTDIR/$side/$kind/" 2>/dev/null
  done
  # the whole tree is copied once per side before the runs (READMEs may
  # read ../../KIND/TEST/x.ka: recopying a test directory here would race
  # with the tests running in parallel that read it)
  [ -d "$d" ] || cp -R "$ROOT/tests/integration/$kt" "$d"
  mkdir -p "$d/output"
  find "$d/output" -mindepth 1 -not -name '*.ref' -delete
  rm -f "$d/error"
  ( cd "$d" && KAPPABIN="$BIN" timeout "$TIMEOUT" sh README > output/LOG 2> output/error.log < /dev/null
    echo $? > "$OUTDIR/$side/$kt.status" )
}

compare_one() {
  kt=$1
  filt() { sed '/uuid/d;/generation time/d;/Kappa Static Analyzer/d;/Analysis launched at/d' "$1"; }
  uuid_mask() { sed -e 's/\(uuid[^0-9-]*\)-\{0,1\}[0-9][0-9]*/\1UUID/g' -e 's/Analysis launched at .*/Analysis launched at DATE/' -e 's/Kappa Static Analyzer ([^)]*)/Kappa Static Analyzer (VERSION)/g' -e 's/generation time: *[0-9.e+-]*/generation time: T/' "$1"; }
  # known ARTIFACT OCAMLFILE RUSTFILE: prints UB-n iff known_diffs.py
  # explains the difference (never with an empty registry)
  known() { [ -n "$KD_ACTIVE" ] && python3 -I "$KD" check integration_compare "$kt" "$@"; }
  kfiles=" "
  res="$OUTDIR/results/$(echo "$kt" | tr / _)"
  : > "$res"
  st_o=$(cat "$OUTDIR/ocaml/$kt.status"); st_r=$(cat "$OUTDIR/rust/$kt.status")
  if [ "$st_o" != "$st_r" ]; then
    if ub=$(known exit <(printf %s "$st_o") <(printf %s "$st_r")); then
      echo "KNOWN($ub) STATUS $kt ocaml=$st_o rust=$st_r" >> "$res"
    else
      echo "STATUS $kt ocaml=$st_o rust=$st_r" >> "$res"
    fi
  fi
  [ "$st_o" = 124 ] && echo "TIMEOUT $kt (ocaml)" >> "$res"
  files=$( (cd "$OUTDIR/ocaml/$kt/output" && find . -type f -not -name '*.ref';
            cd "$OUTDIR/rust/$kt/output" && find . -type f -not -name '*.ref') | sort -u)
  for f in $files; do
    # not compared by tests/integration/Makefile either (timings)
    case $(basename "$f") in profiling.txt|profiling.html|compression_status.txt) continue ;; esac
    o="$OUTDIR/ocaml/$kt/output/$f"; r="$OUTDIR/rust/$kt/output/$f"
    if [ ! -f "$o" ] || [ ! -f "$r" ]; then
      if ub=$(known "output/${f#./}" "$([ -f "$o" ] && echo "$o" || echo @missing)" "$([ -f "$r" ] && echo "$r" || echo @missing)"); then
        echo "KNOWN($ub) MISSING $kt/output/$f ocaml=$([ -f "$o" ] && echo y || echo n) rust=$([ -f "$r" ] && echo y || echo n)" >> "$res"
        kfiles="$kfiles${f#./} "
      else
        echo "MISSING $kt/output/$f ocaml=$([ -f "$o" ] && echo y || echo n) rust=$([ -f "$r" ] && echo y || echo n)" >> "$res"
      fi
      continue
    fi
    if ! cmp -s "$o" "$r"; then
      a=$(mktemp); b=$(mktemp)
      filt "$o" > "$a"; filt "$r" > "$b"
      if cmp -s "$a" "$b"; then
        uuid_mask "$o" > "$a"; uuid_mask "$r" > "$b"
        if ! cmp -s "$a" "$b"; then
          if ub=$(known "output/${f#./}" "$a" "$b"); then
            echo "KNOWN($ub) RAWDIFF $kt/output/$f" >> "$res"; kfiles="$kfiles${f#./} "
          else
            echo "RAWDIFF $kt/output/$f" >> "$res"
          fi
        fi
      elif ub=$(known "output/${f#./}" "$a" "$b"); then
        echo "KNOWN($ub) DIFF $kt/output/$f" >> "$res"; kfiles="$kfiles${f#./} "
      else
        echo "DIFF $kt/output/$f" >> "$res"
      fi
      rm -f "$a" "$b"
    fi
  done
  for ref in $(cd "$ROOT/tests/integration/$kt/output" 2>/dev/null && ls *.ref 2>/dev/null); do
    base=${ref%.ref}
    refp="$ROOT/tests/integration/$kt/output/$ref"
    ok() { [ -f "$1" ] && filt "$1" | cmp -s "$refp" - || { [ ! -f "$1" ] && [ ! -s "$refp" ]; }; }
    if ok "$OUTDIR/ocaml/$kt/output/$base"; then
      case $kfiles in *" $base "*) continue ;; esac  # a known difference
      ok "$OUTDIR/rust/$kt/output/$base" || echo "REFFAIL $kt/output/$base" >> "$res"
    else
      echo "REF-OCAML-FAILS $kt/output/$base" >> "$res"
    fi
  done
  if grep -q -v '^REF-OCAML-FAILS\|^TIMEOUT\|^KNOWN(' "$res"; then
    echo "FAIL     $kt"
  elif grep -q '^KNOWN(' "$res"; then
    echo "KNOWN    $kt"
  else
    echo "OK       $kt"
  fi
}
export -f run_side compare_one

rust_kasa="" rust_nokasa=""
for kt in $tests; do
  if [ -d "$OUTDIR/.bin-rust-nokasa" ]; then
    case " $KASA_KINDS " in
      *" ${kt%%/*} "*) rust_kasa="$rust_kasa $kt" ;;
      *) rust_nokasa="$rust_nokasa $kt" ;;
    esac
  else
    rust_kasa="$rust_kasa $kt"
  fi
done
run_pass() {
  ln -sfn "$1" "$OUTDIR/.bin"
  [ -n "$2" ] && echo $2 | tr ' ' '\n' | xargs -P "$JOBS" -I{} bash -c "run_side {} $3"
}
# golden: the output/ directory and exit status of KIND/TEST, side ocaml|rust
golden_restore() { # kt side
  local kt=$1 side=$2 d="$OUTDIR/$2/$1"
  [ -d "$d" ] || cp -R "$ROOT/tests/integration/$kt" "$d"
  mkdir -p "$d/output"
  find "$d/output" -mindepth 1 -not -name '*.ref' -delete
  if [ -f "$GDIR/files/$kt.status" ]; then
    cp "$GDIR/files/$kt.status" "$OUTDIR/$side/$kt.status"
    (cd "$GDIR/files/$kt/output" && find . -type f | while read -r f; do mkdir -p "$d/output/$(dirname "$f")"; cp "$f" "$d/output/$f"; done)
  else
    echo "golden: no recorded OCaml run of $kt" >&2
    echo NOGOLDEN > "$OUTDIR/$side/$kt.status"
  fi
}
golden_save() { # kt
  local kt=$1 g="$GDIR/files/$1"
  rm -rf "$g"; mkdir -p "$g/output"
  cp "$OUTDIR/ocaml/$kt.status" "$GDIR/files/$kt.status"
  (cd "$OUTDIR/ocaml/$kt/output" && find . -type f -not -name '*.ref' | while read -r f; do mkdir -p "$g/output/$(dirname "$f")"; cp "$f" "$g/output/$f"; done)
}
export -f golden_restore golden_save
export GDIR="${GDIR:-}"
if [ "$GOLDEN" = replay ]; then
  for kt in $tests; do golden_restore "$kt" ocaml; done
  if [ -n "$GOLDEN_RUST" ]; then
    for kt in $tests; do golden_restore "$kt" rust; done
  else
    run_pass .bin-rust "$tests" rust
  fi
else
  run_pass .bin-ocaml "$tests" ocaml
  if [ "$GOLDEN" = record ]; then
    for kt in $tests; do golden_save "$kt"; done
    mkdir -p "$GDIR/files"; python3 -I "$ROOT/dev/oracle/golden.py" provenance "$GDIR/provenance.json"
  fi
  run_pass .bin-rust "$rust_kasa" rust
  run_pass .bin-rust-nokasa "$rust_nokasa" rust
fi
rm -f "$OUTDIR/.bin"
echo $tests | tr ' ' '\n' | xargs -P "$JOBS" -I{} bash -c 'compare_one {}' | sort > "$OUTDIR/summary.txt"
cat "$OUTDIR"/results/* >> "$OUTDIR/summary.txt" 2>/dev/null
cat "$OUTDIR/summary.txt"
n=$(grep -c '^OK' "$OUTDIR/summary.txt"); f=$(grep -c '^FAIL' "$OUTDIR/summary.txt")
k=$(grep -c '^KNOWN ' "$OUTDIR/summary.txt")
if [ "$k" = 0 ]; then echo "tests OK: $n, FAIL: $f"; else echo "tests OK: $n, FAIL: $f, KNOWN: $k"; fi
[ "$f" = 0 ]
