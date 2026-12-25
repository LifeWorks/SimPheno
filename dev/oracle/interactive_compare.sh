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
set -u
O=$(cd "$1" && pwd); R=$(cd "$2" && pwd); OUT=$3; PAT=${4:-.}
H=$(cd "$(dirname "$0")/interactive" && pwd)
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
O=$("$(dirname "$0")/known_diffs/patched_bin.sh" "$O" "$OUT/obin")
mkdir -p "$OUT/rbin"; cp "$R/KaSim" "$OUT/rbin/KaSim"; ln -sfn "$O/KaStor" "$OUT/rbin/KaStor"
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
  for t in $(seq 1 "${TRIES:-25}"); do
    # shellcheck disable=SC2086
    run_side ocaml "$O" "$pre" "$inp" $args
    if diff -r "$OUT/runs/$name/ocaml" "$OUT/runs/$name/rust" > "$OUT/runs/$name/diff.txt"; then res="OK"; break; fi
  done
  echo "$name $res"
  if [ $res = OK ]; then ok=$((ok+1)); else bad=$((bad+1)); fi
done < "$H/sessions.txt"
echo "interactive sessions: $ok OK, $bad DIFF"
[ $bad = 0 ]
