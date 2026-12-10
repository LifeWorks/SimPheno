# The OCaml oracle: setup and usage

The OCaml implementation at this commit is the reference for the Rust port
(see PLAN.md). This page explains how to build it and use its three test hooks.

## 1. Toolchain (once)

```sh
opam init --bare --disable-sandboxing -y --no-setup
opam switch create kappa-oracle ocaml-base-compiler.4.14.2   # OCaml 5 changes Random: do not use
eval $(opam env --switch=kappa-oracle)
opam install . --deps-only -y
```

## 2. Build

```sh
eval $(opam env --switch=kappa-oracle)
dune build @install dev/oracle/kappa_oracle.exe
make check            # baseline: must print "No difference has been found"
```

Baseline status (2026-12-08, OCaml 4.14.2): **full `make check` passes**
(unit tests + all integration tests). This holds both with tracing off and with
`KAPPA_LOCKSTEP` set for every run.

## 3. Hooks

### a. Module oracle: `_build/default/dev/oracle/kappa_oracle.exe` (Layer 2)
JSON lines on stdin → JSON lines on stdout. Commands: `random`, `random_tree`,
`intset`, `printf` (see `dev/oracle/kappa_oracle.ml`; it grows with each
porting phase). Floats travel as 16 hex digits of their IEEE bits, and int64
values as decimal strings. Strings are OCaml byte strings: Yojson writes
names (labels, file names, ...) raw, so an answer line need not be UTF-8;
`oracle-client` reads it as bytes and decodes it one char per byte, the
port's representation of OCaml strings (`ocaml_compat::ostr`). Messages
are additionally `esc_bytes`-escaped (`\xHH` for bytes >= 0x80 and `\`),
compared with `kappa_ds::json::esc_bytes` of the Rust bytes. Rust tests
reach it through the `oracle-client` crate. They **fail** when the oracle is missing, unless `KAPPA_SKIP_ORACLE=1`.

```sh
echo '{"cmd":"random","seed":[42],"ops":[["bits"],["float","3ff0000000000000"]]}' \
  | _build/default/dev/oracle/kappa_oracle.exe
```

Phase 4a commands: `sitegraph` takes `{"sig": <Signature JSON text>}` or
`{"syntax": 4, "files": [...]}` (a compiled model), plus `"ccs"`, `"seed"`
and `"ops"`, and runs Edges, Matching, Instances, Counter and Expr ops on one
state. Each op answers `[[result] | exn, lockstep_hash]`, where `exn` is
`["Invalid_argument", s]`, `["Failure", s]`, `["Assert_failure"]` (no
position), `["Not_found"]` and so on. `counter` and `intset2` cover `Counter`
and `SetMap.Set`. The Rust replay is `rust/crates/kappa-sim/tests/common/mod.rs`.

### b. Lockstep event traces (Layer 4)
`KAPPA_LOCKSTEP=file.jsonl [KAPPA_LOCKSTEP_EVERY=N] KaSim ...`. Format and hash
definitions are in LOCKSTEP.md.

```sh
dev/oracle/lockstep_suite.sh "$PWD/_build/install/default/bin/" golden/ocaml
dev/oracle/lockstep_suite.sh "$PWD/rust/target/release/"        golden/rust
dev/oracle/lockstep_compare.sh golden/ocaml golden/rust
```

### c. Integration suite with another KaSim (Layer 5)
```sh
make -C tests/integration KAPPABIN=/path/to/bin/ all
```

## 4. Instrumentation changes to the OCaml sources

These are all debug-only and inert unless `KAPPA_LOCKSTEP` is set:
- `core/dataStructures/lockstep.ml{,i}`: new module (FNV-1a hashing, RNG fingerprint, trace writer)
- `core/dataStructures/random_tree.ml{,i}`: `lockstep_hash` (side-effect free)
- `core/siteGraphs/edges.ml{,i}`: `lockstep_hash`
- `core/simulation/generic_rule_interpreter.ml{,i}`, `rule_interpreter.mli`:
  `lockstep_fingerprints`, plus recording of the pick and the outcome
- `core/simulation/state_interpreter.ml`: begin and end of each `a_loop` iteration
- `dev/oracle/`: oracle executable and suite scripts
