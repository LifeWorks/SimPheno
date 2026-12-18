# Intentional behaviour differences (Rust vs OCaml KaSim)

Every difference between the Rust port and OCaml KaSim must be listed here
with its rationale and how it is tested (PLAN.md §4, "Deviations log"). An
unlisted difference is a bug. Upstream bugs reproduced on purpose are not
deviations; they are in `UPSTREAM_BUGS.md`.

| # | Area | Difference | Approved |
|---|---|---|---|
| DV-1 | `-make-sim` / `-load-sim` | Rust writes its own blob format instead of OCaml `Marshal` | user, 2026-12-09 |
| DV-2 | `--version` and version strings (KaSim, KaSimAgent; extended to every ported tool: KaSa, KaStor, KaDE, agents) | prints the Rust build's version string, not the OCaml build's | user, 2026-12-10; extended to all tools 2026-12-16 |
| DV-3 | mvbdu stack overflow depth (KaSa; UB-116) | Rust raises `Stack_overflow` at a fixed recursion depth of 100 000 (`MAX_DEPTH`, 1 GiB main stack), not at OCaml's stack limit | user, 2026-12-18 |

## DV-1: simulation blobs (`-make-sim` / `-load-sim`)

- **OCaml:** `KaSim -make-sim FILE` writes the compiled model with
  `Marshal.to_channel` (`core/main/KaSim.ml`); `-load-sim FILE` reads it back
  with `Marshal.from_channel` (`core/cli/cli_init.ml`).
- **Rust:** writes and reads its own format (`rust/crates/kasim/src/blob.rs`):
  a *source package* rather than the compiled model. It holds what the
  compilation is a deterministic function of: syntax version, sharing level,
  `-rescale`, `--debug`, the `-var` overwrites, the name and *contents* of
  every model file and of the `-mixture` file at `-make-sim` time. Magic line
  `KaSim-rs simulation package 1`, then `tag | u64 LE length | bytes`
  records. `-load-sim` recompiles the package silently (its warnings were
  printed when it was made), then applies, as OCaml does, the load-time
  `-var` (as the `alg_overwrite` of `Model.propagate_constant` or
  `Model.overwrite_vars`) and the
  load-time `-mixture` (`init_of_ast` + `compile_inits` on the loaded
  contact map). The model files may change or disappear after `-make-sim`.
- **Consequence:** blobs are not interchangeable: Rust cannot load a blob
  written by OCaml KaSim and vice versa. Nothing else changes.
- **Rationale:** reproducing OCaml's `Marshal` byte format (sharing, closures,
  custom blocks) is costly and only serves cross-loading, which is not needed.
- **Tests:** `simulation/marshal` (make-sim, then two load-sim runs with other
  seeds and `-var`): each Rust run must give the same lockstep trace and
  outputs as the corresponding OCaml run.

## DV-2: version string (`--version` of KaSim and KaSimAgent)

- **OCaml:** `KaSim --version` and `KaSimAgent --version` print
  `Kappa Simulator: V`, where `V` is `Version.version_string`, set when dune
  builds `core/version` by `git describe --always --dirty`
  (`dev/get-git-version.ml`; `unkown` if that fails). The same `V` is
  in KaSim's usage header (`KaSim V:`).
- **Rust:** prints the same text, but `V` is computed when cargo builds the
  `kasim` crate (`rust/crates/kasim/build.rs`, the same `git describe` and the
  same fallback). The `KAPPA_VERSION` environment variable at build time
  overrides it.
- **Consequence:** the two binaries print the same version only when they
  were built from the same tree state (dune caches its result, so an OCaml
  build can be older than the tree), or when the Rust build sets
  `KAPPA_VERSION` to the OCaml string. Nothing else depends on `V`.
- **KaSa (Phase 8):** the same holds for `Version.version_kasa_full_name`
  (`Kappa Static Analyzer (V)`: `KaSa --version`, its header line, the
  headers of its output files), computed by `rust/crates/kappa-params/build.rs`;
  `dev/oracle/kasa_cli_compare.sh` masks `V`, the integration Makefile filter
  drops those lines.
- **Rationale:** the version should identify the build that runs.
- **Tests:** none compare `V`: the differential tests do not run
  `--version`, and `rust/crates/kasim/tests/non_utf8.rs` masks `V` in the
  usage header.

## DV-3: mvbdu stack-overflow depth (KaSa, UB-116)

**What OCaml does.** Under UB-116 (stale mvbdu memo tables after a handler is dropped), an mvbdu algebra operation can recurse without end. OCaml stops when the native stack is exhausted and KaSa reports `Stack_overflow`. The exact depth depends on the OCaml runtime's stack limit and on each frame's size, so it cannot be reproduced call for call.

**What Rust does.** The recursive mvbdu operations in `rust/crates/kappa-mvbdu/src/mvbdu_algebra.rs` count their nesting depth and raise the same `Stack_overflow` error once it passes `MAX_DEPTH = 100_000`. `kasa` runs its main thread on a 1 GiB stack so this limit is reached before the real stack runs out.

**Where output can differ.** Only for an mvbdu whose recursion is finite but deeper than one implementation's limit and shallower than the other's: one side then reports `Stack_overflow` and the other finishes. Endless recursion (the UB-116 case) gives the same error on both sides. No real or fuzzed model has come close to this depth.

**Decision.** Accepted by the user on 2026-12-18 as an approximation. Revisit when UB-116 is fixed after the rewrite, since the fix removes the endless recursion.

