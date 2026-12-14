#!/bin/bash
# Speed and memory benchmark: OCaml KaSim vs Rust KaSim (Phase 6c).
#
#   dev/bench/bench.sh OUTDIR [REPS] [CASES_FILE]
#
# Binaries: env OCAML (default _build/install/default/bin/KaSim), RUST
# (default rust/target/release/KaSim) and, optionally, BASE (another Rust
# build, e.g. before an optimisation) -- each is a path to a KaSim.
# CASES_FILE (default dev/bench/cases.txt): one case per line,
#   NAME | DIR (repository-relative or absolute) | KaSim arguments
# (relative to DIR; -seed 1 is added unless given; no -d)
# Every case runs REPS times (default 3) per binary, binaries interleaved,
# serially, with -seed 1 -d out in a scratch directory; wall time and peak
# RSS come from /usr/bin/time. data.csv (if any) and stdout are compared
# between the binaries as a sanity check (the real gates are elsewhere).
# Output: OUTDIR/raw.txt (one line per run) and OUTDIR/table.txt (median
# time, max of the peak RSS). Run it on a compute node with nothing else
# running (dev/hpc/qrun.sh -n 48 ...).
set -u
[ $# -ge 1 ] || { echo "usage: $0 OUTDIR [REPS] [CASES_FILE]" >&2; exit 2; }
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$1"; OUT=$(cd "$1" && pwd)
REPS=${2:-3}
CASES=${3:-$ROOT/dev/bench/cases.txt}
OCAML=${OCAML:-$ROOT/_build/install/default/bin/KaSim}
RUST=${RUST:-$ROOT/rust/target/release/KaSim}
BASE=${BASE:-}
SIDES="OCAML RUST"; [ -n "$BASE" ] && SIDES="OCAML BASE RUST"
W=${TMPDIR:-/tmp}/kbench.$$; mkdir -p "$W"; trap 'rm -rf "$W"' EXIT
: > "$OUT/raw.txt"
echo "# $(hostname) $(date)  OCAML=$OCAML RUST=$RUST BASE=$BASE" >> "$OUT/raw.txt"
while IFS='|' read -r name dir args; do
  name=$(echo $name); dir=$(echo $dir)
  case $name in ''|\#*) continue ;; esac
  for k in $(seq "$REPS"); do
    for s in $SIDES; do
      bin=${!s}; d=$W/run; rm -rf "$d"; mkdir -p "$d"   # same -d for all sides
      seed="-seed 1"; case " $args " in *" -seed "*) seed= ;; esac
      case $dir in /*) wd=$dir ;; *) wd=$ROOT/$dir ;; esac
      ( cd "$wd" && eval "/usr/bin/time -f '%e %M' -o '$d/time' '$bin' $args $seed -d '$d/out'" \
          > "$d/stdout" 2> "$d/stderr" < /dev/null ); st=$?
      sum=$( (grep -v uuid "$d/out/data.csv" 2>/dev/null; grep -v -e took -e '[0-9.]* s' "$d/stdout") | md5sum | cut -c1-8)
      echo "$name $s $k $(tail -1 "$d/time") st=$st sum=$sum" | tee -a "$OUT/raw.txt"
      rm -rf "$d"
    done
  done
done < "$CASES"
# table: median time, max RSS (MB), ratio to OCaml
awk -v sides="$SIDES" '
  /^#/ {next}
  { key=$1 SUBSEP $2; t[key]=t[key] " " $4; if ($5>m[key]) m[key]=$5; if (!(($1) in seen)) {seen[$1]=1; order[++n]=$1}
    s[key]=s[key] " " $7 }
  function med(str,  a, k, i, j, x) { k=split(str, a, " "); for(i=1;i<=k;i++) for(j=i+1;j<=k;j++) if (a[j]+0<a[i]+0) {x=a[i];a[i]=a[j];a[j]=x}; return a[int((k+1)/2)] }
  END { ns=split(sides, S, " "); printf "%-22s", "case"; for(i=1;i<=ns;i++) printf " %10s %9s", S[i]"_s", S[i]"_MB"; printf " %7s %7s\n", "t_ratio", "m_ratio";
    for(c=1;c<=n;c++){ nm=order[c]; printf "%-22s", nm; for(i=1;i<=ns;i++){k=nm SUBSEP S[i]; tt[i]=med(t[k]); printf " %10.2f %9.0f", tt[i], m[k]/1024}
      ko=nm SUBSEP "OCAML"; kr=nm SUBSEP "RUST"; printf " %7.2f %7.2f\n", med(t[kr])/med(t[ko]), m[kr]/m[ko] } }' "$OUT/raw.txt" | tee "$OUT/table.txt"
