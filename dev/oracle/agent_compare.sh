#!/bin/bash
# Differential test of the Rust KaSimAgent against OCaml's.
#
# usage: dev/oracle/agent_compare.sh OCAML_BIN_DIR RUST_BIN_DIR OUTDIR [NFUZZ]
#
# env PYTHON: a Python with kappy's dependencies (future, nose), e.g. a
# venv; default python3.
#
# 1. corpus: the integration/examples models are loaded through kappy +
#    OCaml KappaSwitchman/KaMoHa; the SimulationLoad requests are recorded;
# 2. direct: per model a scripted request sequence (every request kind,
#    errors, plots, snapshots, flux maps, file lines, interventions,
#    pause/continue/stop/delete, trace, outputs zip) plus NFUZZ (default
#    300) random sequences are sent to both agents (diff.py);
# 3. switchman: kappy scenarios are recorded at KappaSwitchman's stdin and
#    replayed through a KappaSwitchman next to each agent (diff_sw.py);
# 4. tests/kappy with the Rust KaSimAgent;
# 5. malformed requests (Yojson/atdgen errors) sent to both agents
#    (malformed.py, with 400 random mutants);
# 6. structural mutants of the corpus ASTs (astfuzz.py: 2000 random,
#    2000 with two broken siblings; env JOBS: parallel runs, default 8).
# env RUST_KASA_AGENT=1 puts the Rust KaSaAgent next to every
# KappaSwitchman (kappy's static analyses then run on it).
# env RUST_SWITCHMAN=1 / RUST_KAMOHA=1 (Phase 10) put the Rust
# KappaSwitchman / KaMoHa in the Rust bin dir only (kbin-rust: with
# RUST_KASA_AGENT=1 too, the all-Rust stack of step 3 and tests/kappy;
# kbin-ocaml stays the OCaml stack, except for RUST_KASA_AGENT).
#
# Golden files (dev/oracle/golden.py; docs/rust-rewrite/TESTING.md): with
# KAPPA_GOLDEN_RECORD=STAGE (record) the run is the live one, with a pure
# OCaml stack on the OCaml side (RUST_KASA_AGENT applies to the Rust stack
# only), and the inputs made with the OCaml stack (corpus/, scen/, swrec/:
# harness "agent", files/) and every OCaml output (harnesses agent_direct,
# agent_sw, agent_malformed, agent_astfuzz) are recorded. With KAPPA_GOLDEN=SET
# (replay) OCAML_BIN_DIR is ignored, the inputs are the frozen ones, the OCaml
# outputs come from the golden set and the Rust stack is all Rust (every
# agent from RUST_BIN_DIR, whatever RUST_* says).
set -u
R=$(cd "$2" && pwd); OUT=$3; NFUZZ=${4:-300}
PY=${PYTHON:-python3}
ROOT=$(cd "$(dirname "$0")/../.." && pwd); A=$ROOT/dev/oracle/agent
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
GOLDEN=$(python3 -I "$ROOT/dev/oracle/golden.py" mode) || exit 2
if [ "$GOLDEN" = replay ]; then
  O=/nonexistent-ocaml-golden-mode; OEXE=$O/KaSimAgent
  GF=$(python3 -I "$ROOT/dev/oracle/golden.py" files agent) || exit 2
  echo "golden replay: inputs from $GF, OCaml outputs from the golden set" >&2
  RUST_SWITCHMAN=1 RUST_KAMOHA=1 RUST_KASA_AGENT=1
else
O=$(cd "$1" && pwd)
# patched oracle (KNOWN_DIFFS_PATCHED_BIN holding a KaSim): the OCaml
# KaSimAgent, KappaSwitchman, KaMoHa and KaStor come from there
# (docs/rust-rewrite/KNOWN_DIFFS.md)
O=$("$ROOT/dev/oracle/known_diffs/patched_bin.sh" "$O" "$OUT/.bin-ocaml-patched") || exit 2
OEXE=$(readlink -f "$O/KaSimAgent")
fi
# bin dirs: KappaSwitchman finds its agents next to its own executable
mk_bin() { # dir agent [rust]
  mkdir -p "$1"
  if [ "$GOLDEN" = replay ]; then
    [ -n "${3:-}" ] || return 0   # no OCaml stack
    cp -f "$(readlink -f "$R/KappaSwitchman")" "$1/KappaSwitchman"
    for x in KaMoHa KaSaAgent KaStor; do ln -sfn "$(readlink -f "$R/$x")" "$1/$x"; done
    ln -sfn "$2" "$1/KaSimAgent"; return 0
  fi
  cp -f "$(readlink -f "$O/KappaSwitchman")" "$1/KappaSwitchman"
  for x in KaMoHa KaSaAgent KaStor; do ln -sfn "$(readlink -f "$O/$x")" "$1/$x"; done
  # env RUST_KASA_AGENT=1: the Rust KaSaAgent in every bin dir (Phase 8d);
  # recording the golden files: in the Rust bin dir only (a pure OCaml stack)
  if [ -n "${RUST_KASA_AGENT:-}" ] && { [ "$GOLDEN" != record ] || [ -n "${3:-}" ]; }; then ln -sfn "$(readlink -f "$R/KaSaAgent")" "$1/KaSaAgent"; fi
  # Phase 10: the Rust switchman / KaMoHa in the Rust bin dir
  if [ -n "${3:-}" ] && [ -n "${RUST_SWITCHMAN:-}" ]; then cp -f "$(readlink -f "$R/KappaSwitchman")" "$1/KappaSwitchman"; fi
  if [ -n "${3:-}" ] && [ -n "${RUST_KAMOHA:-}" ]; then ln -sfn "$(readlink -f "$R/KaMoHa")" "$1/KaMoHa"; fi
  if [ -n "${3:-}" ] && [ -n "${RUST_SWITCHMAN:-}${RUST_KAMOHA:-}" ]; then ln -sfn "$(readlink -f "$R/KaStor")" "$1/KaStor"; fi
  ln -sfn "$2" "$1/KaSimAgent"
}
mk_bin "$OUT/kbin-ocaml/bin" "$OEXE"
mk_bin "$OUT/kbin-rust/bin" "$(readlink -f "$R/KaSimAgent")" rust
mk_bin "$OUT/kbin-rec/bin" "$OUT/kasimagent-rec"
cat > "$OUT/kasimagent-rec" <<EOS
#!/bin/bash
D=\${KASIMAGENT_REC:-$OUT/junk}; mkdir -p "\$D"; n=\$(date +%s%N)
tee "\$D/\$n.req" | "$OEXE" "\$@" | tee "\$D/\$n.resp"
EOS
mkdir -p "$OUT/kbin-swrec/bin"
cat > "$OUT/kbin-swrec/bin/KappaSwitchman" <<EOS
#!/bin/bash
D=\${SWITCHMAN_REC:-$OUT/junk}; mkdir -p "\$D"; n=\$(date +%s%N)
tee "\$D/\$n.req" | "$OUT/kbin-ocaml/bin/KappaSwitchman" "\$@" | tee "\$D/\$n.resp"
EOS
chmod +x "$OUT/kasimagent-rec" "$OUT/kbin-swrec/bin/KappaSwitchman"
cd "$ROOT"
MODELS=$(ls tests/integration/{simulation,compiler,cflows,boolean_parameters,trace_analysis,kade,error}/*/*.ka examples/*.ka dev/oracle/agent/models/*.ka 2>/dev/null)
# golden: the frozen inputs (replay) / record them (record)
golden_inputs() { # dir: corpus | scen | swrec
  if [ "$GOLDEN" = replay ]; then
    rm -rf "${OUT:?}/$1"; cp -R "$GF/$1" "$OUT/$1"
  elif [ "$GOLDEN" = record ]; then
    local G; G=$(python3 -I "$ROOT/dev/oracle/golden.py" files agent)
    mkdir -p "$G"; rm -rf "${G:?}/$1"; cp -R "$OUT/$1" "$G/$1"
  fi
}
# 1 (models already in OUT/corpus are not loaded again)
if [ "$GOLDEN" = replay ]; then golden_inputs corpus; else
for m in $MODELS; do
  [ -d "$OUT/corpus/$(echo "$m" | sed 's#/#__#g')" ] && continue
  timeout 60 "$PY" "$A/collect.py" "$OUT/kbin-rec/bin" "$OUT/corpus" "$m" > /dev/null 2>&1
done
golden_inputs corpus
fi
# 2
rm -rf "$OUT/scen" "$OUT/direct"; mkdir -p "$OUT/direct"
if [ "$GOLDEN" = replay ]; then golden_inputs scen; else
python3 "$A/gen.py" "$OUT/corpus" "$OUT/scen" "$NFUZZ"
golden_inputs scen
fi
for f in "$OUT"/scen/*.req; do
  n=$(basename "$f" .req)
  # 1800 s: since UB-25 (plot range) the sessions with a bad plot request go
  # on; the OCaml agent needs ~15 min for some of them (e.g. fuzz099); a
  # timeout is reported, not dropped
  timeout 1800 python3 "$A/diff.py" "$OEXE" "$R/KaSimAgent" "$f" "$OUT/direct/$n" > "$OUT/direct/$n.log" 2>&1
  [ $? = 124 ] && echo "TIMEOUT $f (1800 s)" >> "$OUT/direct/$n.log"
  tail -1 "$OUT/direct/$n.log"
done > "$OUT/direct.txt"
echo "direct: $(grep -c '^OK' "$OUT/direct.txt") OK / $(wc -l < "$OUT/direct.txt")"
# 3
rm -rf "$OUT/swrec" "$OUT/sw"; mkdir -p "$OUT/sw"
if [ "$GOLDEN" = replay ]; then golden_inputs swrec; else
for m in $(echo "$MODELS" | awk 'NR%4==0'); do
  SWITCHMAN_REC=$OUT/swrec KASIMAGENT_REC=$OUT/junk timeout 120 "$PY" "$A/sw_scen.py" "$OUT/kbin-swrec/bin" "$m" > /dev/null 2>&1
done
golden_inputs swrec
fi
for f in "$OUT"/swrec/*.req; do
  KASIMAGENT_REC=$OUT/junk timeout 600 python3 "$A/diff_sw.py" "$OUT/kbin-ocaml/bin/KappaSwitchman" "$OUT/kbin-rust/bin/KappaSwitchman" "$f" "$OUT/sw/$(basename "$f" .req)" 2>&1 | tail -1
done > "$OUT/switchman.txt"
echo "switchman: $(grep -c '^OK' "$OUT/switchman.txt") OK / $(wc -l < "$OUT/switchman.txt")"
# 4
(cd tests/kappy && KAPPY_DIR=$OUT/kbin-rust KASIM_DIR=$ROOT PYTHONPATH=$ROOT "$PY" test_std.py > "$OUT/kappy.txt" 2>&1)
echo "tests/kappy (Rust KaSimAgent${RUST_SWITCHMAN:+, KappaSwitchman}${RUST_KAMOHA:+, KaMoHa}${RUST_KASA_AGENT:+, KaSaAgent}): $(grep -E '^(OK|FAILED)' "$OUT/kappy.txt")"
# 5
L=$(ls "$OUT"/corpus/examples__abc.ka/*.req | head -1)
python3 "$A/malformed.py" "$OEXE" "$R/KaSimAgent" "$L" "$OUT/malformed" > "$OUT/malformed.txt" 2>&1
tail -1 "$OUT/malformed.txt"
# 6
python3 "$A/astfuzz.py" "$OEXE" "$R/KaSimAgent" "$OUT/corpus" 2000 1 "${JOBS:-8}" "$OUT/astfuzz" > "$OUT/astfuzz.txt" 2>&1
SIBLINGS=1 python3 "$A/astfuzz.py" "$OEXE" "$R/KaSimAgent" "$OUT/corpus" 2000 7 "${JOBS:-8}" "$OUT/astfuzz" > "$OUT/astfuzz_siblings.txt" 2>&1
echo "ast mutants: $(tail -1 "$OUT/astfuzz.txt"); siblings: $(tail -1 "$OUT/astfuzz_siblings.txt")"
if [ "$GOLDEN" = record ]; then
  for h in agent agent_direct agent_sw agent_malformed agent_astfuzz; do
    G=$(python3 -I "$ROOT/dev/oracle/golden.py" dir $h) && python3 -I "$ROOT/dev/oracle/golden.py" provenance "$G/provenance.json"
  done
fi
[ "$GOLDEN" = live ] || echo "golden $GOLDEN ($(python3 -I "$ROOT/dev/oracle/golden.py" flavour))"
