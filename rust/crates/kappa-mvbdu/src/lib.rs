//! Port of core/KaSa_rep/abstract_domains/mvbdu (library `kappa_mvbdu`):
//! hash-consed lists and multi-valued binary decision diagrams with their
//! memoisation tables, and the `Mvbdu_wrapper` front ends, Phase 8c1.
//! One module per OCaml module; conventions as kappa-kasa (error log
//! threaded by value, OCaml right-to-left evaluation order kept where it
//! is observable).

#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod boolean_mvbdu;
pub mod internalize;
pub mod list_algebra;
pub mod list_core;
pub mod list_sig;
pub mod memo_sig;
pub mod mvbdu_algebra;
pub mod mvbdu_core;
pub mod mvbdu_sig;
pub mod mvbdu_wrapper;
pub mod print_memo;
