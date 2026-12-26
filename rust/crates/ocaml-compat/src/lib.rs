//! Bit-exact ports of the OCaml 4.14 runtime behaviour Kappa relies on.
//! See docs/rust-rewrite/PLAN.md §2 (determinism contract).

pub mod format;
pub mod hashtbl;
pub mod int63;
pub mod lockstep;
pub mod ostr;
pub mod parse;
pub mod printf;
pub mod random;
pub mod stdio;
pub mod sys;

/// OCaml 4.14 `Stdlib.nan` is `float_of_bits 0x7FF0_0000_0000_0001L` (a
/// signalling-NaN pattern), not Rust's `f64::NAN` (`0x7FF8...`). The payload
/// is observable in traces and in `Int64.bits_of_float`.
pub const NAN: f64 = f64::from_bits(0x7FF0_0000_0000_0001);
