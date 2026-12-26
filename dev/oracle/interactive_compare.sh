#!/bin/bash
# Compare OCaml and Rust KaSim on scripted non-batch sessions (stdin fed
# from a file): stdout, stderr, exit status and every file written.
#
# usage: dev/oracle/interactive_compare.sh OCAML_BIN_DIR RUST_BIN_DIR OUTDIR [NAME_REGEXP]
#
# Sessions are listed in dev/oracle/interactive/sessions.txt. OCaml's
# stdout order between Lwt_io (the toplevel's prompts) and Format output
# is racy (see docs/rust-rewrite/AGENT.md): OCaml is run up to TRIES
# (default 25) times and the session is OK if one OCaml run is identical.
# Rust KaSim runs next to OCaml's KaStor (stories). The OCaml directory goes
# through dev/oracle/known_diffs/patched_bin.sh: with $KNOWN_DIFFS_PATCHED_BIN
# set, its KaSim and KaStor are the patched ones (KaStor fixes of batch b2).
#
# Golden files (dev/oracle/golden.py, harness "interactive"): with
# KAPPA_GOLDEN_RECORD=STAGE every distinct OCaml outcome seen for a session
# (the runs stop at the first one identical to Rust's, as live) is recorded
# (files/NAME/K/: stdout, stderr, status and the files the run added or
# changed); with KAPPA_GOLDEN=SET OCAML_BIN_DIR is ignored, the Rust KaSim
# runs next to the Rust KaStor, and a session is OK if one recorded outcome is
# identical.
set -u
R=$(cd "$2" && pwd); OUT=$3; PAT=${4:-.}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
H=$(cd "$(dirname "$0")/interactive" && pwd)
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
GOLDEN=$(python3 -I "$ROOT/dev/oracle/golden.py" mode) || exit 2
mkdir -p "$OUT/rbin"; cp "$R/KaSim" "$OUT/rbin/KaSim"
if [ "$GOLDEN" = replay ]; then
  O=/nonexistent-ocaml-golden-mode; cp "$R/KaStor" "$OUT/rbin/KaStor"
else
  O=$(cd "$1" && pwd)
  O=$("$(dirname "$0")/known_diffs/patched_bin.sh" "$O" "$OUT/obin")
  ln -sfn "$O/KaStor" "$OUT/rbin/KaStor"
fi
GF=
[ "$GOLDEN" = live ] || { GF=$(python3 -I "$ROOT/dev/oracle/golden.py" files interactive) || exit 2; }
# golden: an outcome = the side directory minus the unchanged model copies
golden_save() { # name k
  local g="$GF/$1/$2" D=$OUT/runs/$1/ocaml
  rm -rf "$g"; mkdir -p "$g"
  (cd "$D" && find . -type f) | while read -r f; do
    m=${f#./w/}
    if [ "$m" = "$f" ] || [ ! -f "$H/models/$m" ] || ! cmp -s "$H/models/$m" "$D/$f"; then
      mkdir -p "$g/$(dirname "$f")"; cp "$D/$f" "$g/$f"
    fi
  done
  (cd "$D" && find . -type f | sort) > "$g.files"
  (cd "$D" && find . -mindepth 1 -type d | sort) > "$g.dirs"
}
golden_restore() { # name k [dir]
  local g="$GF/$1/$2" D=${3:-$OUT/runs/$1/ocaml}
  rm -rf "$D"; mkdir -p "$D/w"; cp "$H"/models/* "$D/w/"
  (cd "$D" && find . -type f) | while read -r f; do grep -qxF "$f" "$g.files" || rm -f "$D/$f"; done
  (cd "$g" && find . -type f) | while read -r f; do mkdir -p "$D/$(dirname "$f")"; cp "$g/$f" "$D/$f"; done
  while read -r f; do mkdir -p "$D/$f"; done < "$g.dirs"
  (cd "$D" && find . -mindepth 1 -depth -type d) | while read -r f; do grep -qxF "$f" "$g.dirs" || rmdir "$D/$f" 2>/dev/null; done
}
run_side() { # side bindir pre input args...
  local side=$1 B=$2 pre=$3 inp=$4; shift 4
  local D=$OUT/runs/$name/$side
  rm -rf "$D"; mkdir -p "$D/w"; cp "$H"/models/* "$D/w/"
  [ -n "$pre" ] && (cd "$D/w" && eval "$pre")
  (cd "$D/w" && timeout 120 "$B/KaSim" "$@" < "$inp" > ../stdout 2> ../stderr; echo $? > ../status)
  find "$D" -type f | while read -r f; do sed -i -E 's/"uuid" ?: ?"?[0-9]+"?/UUID/g' "$f"; done
  find "$D/w" \( -name profiling.html -o -name profiling.txt -o -name compression_status.txt \) -delete
  sed -i "s#$B#BIN#g" "$D/stdout" "$D/stderr"
}
ok=0; bad=0
while IFS='|' read -r name inp pre args; do
  case "$name" in ''|'#'*) continue;; esac
  echo "$name" | grep -qE "$PAT" || continue
  [ "$inp" = /dev/null ] || inp=$H/inputs/$inp
  # shellcheck disable=SC2086
  run_side rust "$OUT/rbin" "$pre" "$inp" $args
  res=DIFF
  if [ "$GOLDEN" = replay ]; then
    [ -d "$GF/$name" ] || { echo "golden: no recorded outcome of $name" >&2; }
    for k in $(ls "$GF/$name" 2>/dev/null | grep -v '\.files$\|\.dirs$'); do
      golden_restore "$name" "$k"
      # the Rust side's bin dir path is masked as BIN, as the recorded OCaml one
      if diff -r "$OUT/runs/$name/ocaml" "$OUT/runs/$name/rust" > "$OUT/runs/$name/diff.txt"; then res="OK"; break; fi
    done
  else
  [ "$GOLDEN" = record ] && rm -rf "${GF:?}/$name"
  nk=0
  for t in $(seq 1 "${TRIES:-25}"); do
    # shellcheck disable=SC2086
    run_side ocaml "$O" "$pre" "$inp" $args
    if [ "$GOLDEN" = record ]; then
      new=1
      for k in $(ls "$GF/$name" 2>/dev/null | grep -v '\.files$\|\.dirs$'); do
        golden_restore "$name" "$k" "$OUT/runs/$name/cmp"
        diff -r "$OUT/runs/$name/cmp" "$OUT/runs/$name/ocaml" > /dev/null && { new=; break; }
      done
      rm -rf "$OUT/runs/$name/cmp"
      [ -n "$new" ] && { golden_save "$name" "$nk"; nk=$((nk+1)); }
    fi
    if diff -r "$OUT/runs/$name/ocaml" "$OUT/runs/$name/rust" > "$OUT/runs/$name/diff.txt"; then res="OK"; break; fi
  done
  fi
  echo "$name $res"
  if [ $res = OK ]; then ok=$((ok+1)); else bad=$((bad+1)); fi
done < "$H/sessions.txt"
echo "interactive sessions: $ok OK, $bad DIFF"
[ $bad = 0 ]
