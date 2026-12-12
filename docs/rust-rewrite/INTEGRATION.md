# Output and message gates (Phase 5)

The lockstep traces (LOCKSTEP.md) check the simulation itself. The scripts
here check everything KaSim *writes*: stdout, stderr, exit status and every
output file (plots, `inputs.ka`, snapshots, flux maps, `$PRINT` files,
species, `-trace` files and the stories OCaml KaStor computes from them,
`--compile`/`--debug` dumps). The reference is always the OCaml build
(`dune build @install` → `_build/install/default/bin`); the Rust KaSim is
compared with it **byte for byte**. Only values that differ between two
OCaml runs of the same command are masked, as listed for each script.

All scripts run in scratch copies; the source tree is not modified.

## Integration tests: `dev/oracle/integration_compare.sh`

```sh
dev/oracle/integration_compare.sh _build/install/default/bin rust/target/release OUTDIR [KIND|KIND/TEST ...]
```

Default kinds: `simulation compiler boolean_parameters` (Tier A). Other
kinds whose README calls KaSim: `cflows trace_analysis kade
kasa_preprocessing`. Env: `JOBS` (default 8), `TIMEOUT` (per README,
default 1800 s).

Each README is run as `tests/integration/Makefile` runs it (cwd = a copy of
the test directory, `stdout > output/LOG`, `stderr > output/error.log`,
`stdin` from `/dev/null`), once with the OCaml binaries and once with the
Rust KaSim copied next to symlinks to the OCaml tools (KaSim starts KaStor
from the directory of its own executable, so stories are always computed
by the OCaml KaStor from the trace the Rust KaSim wrote). Both runs use the
same `KAPPABIN` string (a symlink switched between the two runs), since
`Arg` and `inputs.ka` print `argv[0]`.

Then, for every file of either `output/` directory:

| result | meaning |
|---|---|
| `DIFF` | different after the Makefile filter `sed '/uuid/d;/generation time/d;/Kappa Static Analyzer/d;/Analysis launched at/d'` |
| `RAWDIFF` | identical after the filter, but different without it once uuid values are masked |
| `MISSING` | produced by one side only |
| `STATUS` | the README exit status differs |
| `REFFAIL` | the OCaml output matches the `.ref` file (as `make` checks it) but the Rust one does not |
| `REF-OCAML-FAILS` | informational: OCaml itself does not match the `.ref` |

Not compared (as in the Makefile): `profiling.txt`, `profiling.html`,
`compression_status.txt` (timings). The uuid (`Random.State.make_self_init`)
and KaSa's launch time and KaStor's `Dot generation time` differ between
two OCaml runs too; everything else must be identical.

Summary in `OUTDIR/summary.txt`, test directories in `OUTDIR/{ocaml,rust}/KIND/TEST`.

## Example models: `dev/oracle/examples_compare.sh`

```sh
dev/oracle/examples_compare.sh _build/install/default/bin rust/target/release OUTDIR [EVENTS] [SEEDS]
```

Every `examples/**/*.ka`, seeds `1 2 3` by default, run as

```
KaSim MODEL -mode batch -seed S -u event -l EVENTS -p EVENTS/100 -trace trace.json -d out -syntax 4
```

(`-syntax 3` when OCaml rejects syntax 4; models OCaml fails on or times out
with are skipped and listed). The models' own outputs (snapshots, `$DIN`,
`$PRINT`, species, stories) land in `out/`. Compared: exit status, stdout,
stderr and every file in `out/`, with uuid values and durations (`took Xs`,
`time: X`) masked. `EVENTS` defaults to 20000; env `JOBS`, `TIMEOUT`,
`MODELS`.

## Messages: `rust/crates/kasim/tests/messages_fuzz.rs`

Every `.ka` file of the repository plus `KAPPA_FUZZ_CASES` (default 2000)
mutants (the Phase 3 compile-fuzz generator,
`kappa-grammar/tests/common`) are run through both KaSims as
`KaSim case.ka -mode batch -l 0 -d out -seed 1` (half the mutants with
`-syntax 3`); stdout, stderr and the exit status must be identical
(`took Xs` masked). Mutants need not be valid UTF-8 (OCaml strings are
bytes, see `ocaml_compat::ostr`); cases OCaml needs more than 20 s for are
skipped.

```sh
cd rust && cargo test --release -p kasim --test messages_fuzz -- --nocapture
```

## Non-UTF-8 names: `rust/crates/kasim/tests/non_utf8.rs`

Hand-written models and command lines whose labels, variable/observable/
token names, `$PRINT`/`$PRINTF` texts, output file names (`$SNAPSHOT`,
`$DIN`, `$PRINTF`, `$SPECIES_OF`, `$STOP`, `-o`, `-d`, `-trace`,
`-mixture`, the model file itself) and `-var` names contain bytes
0x80–0xFF, invalid sequences and valid multi-byte UTF-8, plus compile and
lexer errors quoting them (both syntaxes). Both KaSims run as in the
message gate; stdout, stderr, exit status and every file left in the
working directory (names and contents; stories by OCaml KaStor) must be
identical, uuid values and durations masked.

## Fast cargo test: `rust/crates/kasim/tests/integration_tier_a.rs`

A subset of the integration comparison (a few seconds) run by
`cargo test`; skipped without the OCaml build or with `KAPPA_SKIP_ORACLE`.

## Interactive sessions and `KaSimAgent` (Phase 6a)

`dev/oracle/interactive_compare.sh` (scripted `-mode interactive` and
default-mode sessions) and `dev/oracle/agent_compare.sh` (the Rust
`KaSimAgent` against OCaml's, directly, through `KappaSwitchman`, and
`tests/kappy`) are described in [AGENT.md](AGENT.md), with what depends on
timing in OCaml itself and what is not identical.
