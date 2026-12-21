//! Port of the output side of KaDE (Phase 9): `core/odes/ode_loggers_sig`,
//! `ode_loggers`, `sbml_backend`, `lin_comb`, `network_handler`, the
//! `Ode_args.count` type, and `core/term/alg_expr_extra` (expression
//! simplification and differentiation, also used by the network side).
//!
//! Conventions: every OCaml function keeps its name and argument order;
//! labelled arguments are positional (mli order); `?opt` arguments are
//! `Option<T>`; OCaml exceptions are `KResult` errors.

pub mod alg_expr_extra;
pub mod lin_comb;
pub mod network_handler;
pub mod ode_loggers;
pub mod ode_loggers_sig;
pub mod sbml_backend;

use kappa_ds::loc::Annoted;
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};

/// `Ode_args.count`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Count {
    Embeddings,
    Occurrences,
}

/// `(ode_var_id, ode_var_id) Alg_expr.e Loc.annoted`
pub type Expr = Annoted<AlgExpr<i64, i64>>;
/// `(ode_var_id, ode_var_id) Alg_expr.bool Loc.annoted`
pub type BExpr = Annoted<BoolExpr<i64, i64>>;
