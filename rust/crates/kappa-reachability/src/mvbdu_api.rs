//! The `Ckappa_sig.Views_bdu` (= `Mvbdu_wrapper.Mvbdu`) names the
//! reachability engine uses, re-exported from fork M's kappa-mvbdu /
//! kappa-kasa ckappa_sig (Phase 8c; switched from E's placeholders to the
//! real API by fork V; `get_bdu_guard` is fork M's `bdu_static_views` one).
#![allow(dead_code, clippy::needless_pass_by_value)]

pub use kappa_kasa::frontend::ckappa_sig::views_bdu::{mvbdu_false, mvbdu_of_range_list, mvbdu_true};
pub use kappa_kasa::frontend::ckappa_sig::{
    guard_to_bdu, guard_to_bdu_opt, mvbdu_and_for_guards, mvbdu_is_false_for_guards, mvbdu_is_true_for_guards,
    mvbdu_or_for_guards,
};
pub use kappa_kasa::frontend::handler::mvbdu_to_string_formula;
/// `Views_bdu.handler`
pub type MvbduHandler = kappa_mvbdu::boolean_mvbdu::Handler;
/// `Views_bdu.mvbdu`
pub type Mvbdu = kappa_mvbdu::mvbdu_sig::Mvbdu;

/// `Bdu_static_views.get_bdu_guard` (fork M)
pub use crate::bdu_static_views::get_bdu_guard;
