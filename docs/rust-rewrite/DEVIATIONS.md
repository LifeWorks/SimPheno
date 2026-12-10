# Intentional behaviour differences (Rust vs OCaml KaSim)

Every difference between the Rust port and OCaml KaSim must be listed here
with its rationale and how it is tested (PLAN.md §4, "Deviations log"). An
unlisted difference is a bug. Upstream bugs reproduced on purpose are not
deviations; they are in `UPSTREAM_BUGS.md`.

| # | Area | Difference | Approved |
|---|---|---|---|
| DV-1 | `-make-sim` / `-load-sim` | Rust writes its own blob format instead of OCaml `Marshal` | user, 2026-12-09 |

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
