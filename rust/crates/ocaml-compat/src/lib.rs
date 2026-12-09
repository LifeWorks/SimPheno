//! Bit-exact ports of the OCaml 4.14 runtime behaviour Kappa relies on.
//! See docs/rust-rewrite/PLAN.md §2 (determinism contract).

pub mod lockstep;
pub mod random;
