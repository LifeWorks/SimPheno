//! Port of `core/dataStructures`. Every structure that feeds a random choice
//! reproduces the OCaml algorithm exactly (docs/rust-rewrite/PLAN.md §2).

pub mod dyn_array;
pub mod error;
pub mod fxhash;
pub mod int_collection;
pub mod json;
pub mod json_read;
pub mod list_util;
pub mod loc;
pub mod logical_formulae;
pub mod map;
pub mod named_decls;
pub mod nbr;
pub mod operator;
pub mod operator_json;
pub mod random_tree;
pub mod renaming;
pub mod set;
pub mod src_rc;
pub mod val_map;
