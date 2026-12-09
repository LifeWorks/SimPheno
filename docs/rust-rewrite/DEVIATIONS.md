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
- **Rust:** writes and reads its own format.
- **Consequence:** blobs are not interchangeable: Rust cannot load a blob
  written by OCaml KaSim and vice versa. Nothing else changes.
- **Rationale:** reproducing OCaml's `Marshal` byte format (sharing, closures,
  custom blocks) is costly and only serves cross-loading, which is not needed.
- **Tests:** `simulation/marshal` (make-sim, then two load-sim runs with other
  seeds and `-var`): each Rust run must give the same lockstep trace and
  outputs as the corresponding OCaml run.
