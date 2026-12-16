//! Port of the OCaml library `kappa_kasa_kastor_toolset`
//! (core/KaSa_rep/more_datastructures): one module per OCaml module.
//!
//! The KaSa error log (`Exception.exceptions_caught_and_uncaught`,
//! [`kappa_params::exception_without_parameter::Errors`]) is threaded by
//! value exactly as in OCaml.

// The OCaml signatures (monadic callbacks, tuples) are kept as they are;
// `parameters` is threaded through recursions as in OCaml.
#![allow(clippy::type_complexity, clippy::only_used_in_recursion)]

pub mod dictionary;
pub mod graphs;
pub mod hash;
pub mod int_storage;
pub mod map_wrapper;
pub mod misc_sa;
pub mod tools_kasa;
pub mod union_find;
pub mod working_list;
pub mod wrapped_modules;
