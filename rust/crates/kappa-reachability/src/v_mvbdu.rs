//! Fork V's view of the mvbdu API (`Ckappa_sig.Views_bdu`, the
//! `*_for_guards` helpers of ckappa_sig.ml, the `Handler` mvbdu printers,
//! `Bdu_static_views.get_bdu_guard`) used by `views_domain` and
//! `parallel_bonds*`: OCaml names, OCaml argument order (`parameters
//! handler error ...` for `Views_bdu`), the handler threaded by value (a
//! clone of the handler is OCaml's "older copy").

pub use crate::mvbdu_api::get_bdu_guard;
pub use crate::mvbdu_api::{Mvbdu, MvbduHandler};
pub use kappa_kasa::frontend::ckappa_sig::views_bdu::{
    build_association_list, build_renaming_list, build_variables_list, equal, extensional_of_mvbdu,
    extensional_of_variables_list, hash_of_variables_list, mvbdu_cartesian_abstraction,
    mvbdu_cartesian_abstraction_with_threshold, mvbdu_false, mvbdu_full_cartesian_decomposition,
    mvbdu_full_cartesian_decomposition_with_threshold, mvbdu_of_association_list, mvbdu_of_range_list,
    mvbdu_of_reverse_sorted_association_list, mvbdu_of_reverse_sorted_range_list, mvbdu_project_abstract_away,
    mvbdu_project_keep_only, mvbdu_redefine, mvbdu_rename, mvbdu_true, mvbdu_xor, parametric_conditions_of_mvbdu,
    print, store_by_variables_list, variables_list_of_mvbdu,
};
pub use kappa_kasa::frontend::ckappa_sig::{
    guard_to_bdu_opt, mvbdu_and_for_guards, mvbdu_is_false_for_guards, mvbdu_is_true_for_guards, mvbdu_or_for_guards,
};
pub use kappa_kasa::frontend::handler::{mvbdu_to_string_formula, print_guard_mvbdu};
pub use kappa_mvbdu::mvbdu_wrapper::{HconsedAssociationList, HconsedRenamingList, HconsedVariablesList};

pub type Formula = kappa_ds::logical_formulae::Formula<String>;
