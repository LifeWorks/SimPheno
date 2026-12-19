//! Port of core/KaSa_rep (`KaSa`, the Kappa static analyser), Phase 8.
//! One module per OCaml module; see docs/rust-rewrite/PLAN.md (Phase 8)
//! for what is ported.
//!
//! Conventions (as kappa-toolset):
//! * the error log (`Errors`) is threaded by value as in OCaml; every
//!   `Exception.warn` passes the OCaml `__POS__` (file, line);
//! * an OCaml exception that escapes (or the safe-mode `Uncaught_exception`)
//!   unwinds the stack: [`kappa_params::exception::raise`]; a `try ... with`
//!   is [`kappa_params::exception::catch`]; the `R<T>` results of
//!   `kappa_toolset::int_storage` are turned into it with [`ok`];
//! * OCaml evaluates tuple and record components right to left and
//!   function arguments right to left: the ports keep that order wherever
//!   it is observable (logs, warnings, dictionary allocations).

#![allow(
    clippy::type_complexity,
    clippy::only_used_in_recursion,
    clippy::too_many_arguments
)]

pub mod backend;
pub mod counting_enumerating_species;
pub mod flow;
pub mod frontend;
pub mod influence_map;
pub mod polymer_detection;
pub mod public_data;
pub mod public_data_json;
pub mod reachability_analysis;
pub mod remanent_state;
pub mod remanent_state_json;
pub mod sanity_test;
pub mod site_graphs;

use kappa_params::exn::Exn;

/// An `R<T>` of kappa-toolset: its exception raised as in OCaml
pub fn ok<T>(r: Result<T, Exn>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => kappa_params::exception::raise(e),
    }
}
