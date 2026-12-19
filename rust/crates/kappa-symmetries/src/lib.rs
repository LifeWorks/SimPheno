//! Port of core/symmetries (Phase 8d): the symmetric sites of a model
//! (`KaSa --compute-symmetries`), shared with KaDE (`--with-symmetries`,
//! Phase 9).
//!
//! One module per OCaml module, plus the helpers OCaml takes from
//! core/dataStructures (`Fractions`, `Hashed_list`, `Mods.DynArray`) and
//! core/term (`Alg_expr_extra.fold_over_mixtures_in_alg_exprs`).
//!
//! Conventions:
//! * OCaml exceptions are `Err(KappaError)` (`assert false` is
//!   [`kappa_ds::error::ocaml_assert_failure`] with the OCaml position);
//! * the caches (`LKappa_auto.cache`, `Hashed_list` caches) are threaded
//!   linearly by every OCaml caller, so they are plain mutable structs
//!   here (OCaml mutates their `cons` tables in place anyway);
//! * the group actions mutate the rules in place and undo the mutation,
//!   as OCaml does; the rules of the model are copied first (OCaml mutates
//!   the model's own arrays and restores them before anything reads
//!   them);
//! * OCaml's polymorphic `compare` is emulated where it decides an
//!   observable order ([`ocaml_cmp`]).

#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod affine_combinations;
pub mod dyn_array;
pub mod fractions;
pub mod hashed_list;
pub mod kade_backend;
pub mod lkappa_auto;
pub mod lkappa_group_action;
pub mod ocaml_cmp;
pub mod pattern_group_action;
pub mod patterns_extra;
pub mod rule_modes;
pub mod symmetries;
pub mod symmetries_sig;
pub mod symmetry_interface;
pub mod trace;

/// `assert false` at `file:line`, column `col` (OCaml 5 reports the
/// `assert` keyword)
pub(crate) fn assert_false(file: &str, line: u32, col: u32) -> kappa_ds::error::KappaError {
    kappa_ds::error::ocaml_assert_failure(&format!("core/symmetries/{file}"), line, col, col + 6)
}
