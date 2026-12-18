#![allow(clippy::too_many_arguments, clippy::if_same_then_else, clippy::type_complexity)]
//! Port of core/KaSa_rep/abstract_domains/numerical_domains (library
//! `kappa_numerical_domains`): fractions, intervals, affine equalities and
//! intervals (`Mat_inter`), octagons, the non-relational domain and the
//! counters domain types, Phase 8c1. Conventions as kappa-kasa (error log
//! threaded by value; OCaml exceptions raised with
//! `kappa_params::exception::raise`, after the same partial updates).
//!
//! The OCaml domain values are records of mutable tables: the Rust values
//! are shared handles (`Rc<RefCell>`), so aliasing behaves as in OCaml.

pub mod counters_domain_type;
pub mod fraction;
pub mod integer;
pub mod intertab;
pub mod intervalles;
pub mod mat_inter;
pub mod matrices;
pub mod non_rel;
pub mod occu1;
pub mod octo;
pub mod stbl;
pub mod tools_aff;
pub mod working_list_imperative;
