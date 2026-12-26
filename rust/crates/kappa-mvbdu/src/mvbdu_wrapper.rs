//! Port of mvbdu_wrapper.ml.
//!
//! * [`make`] is `Make (Vd)`: every operation, threading the handler by
//!   value (`parameters handler error args -> error, handler, output`);
//!   only `init` / `is_init` / `reset` / `get_handler` depend on the
//!   functor instance (its `used` reference), so each instance is a
//!   module re-exporting [`make`] with its own slot: [`mvbdu`]
//!   (`Mvbdu_wrapper.Mvbdu`, also `Ckappa_sig.Views_bdu`),
//!   [`optimized_mvbdu`] (`Optimize (Make (Vd))`, which overrides the
//!   boolean connectives by `nand`).
//! * `Internalize (M)` is [`Internalize<K>`] (a global handler and
//!   parameters per instance `K`): [`IntMvbdu`], [`OptimizedIntMvbdu`],
//!   [`ViewsIntbdu`] (`Ckappa_sig.Views_intbdu = Internalize (Views_bdu)`,
//!   which shares `Mvbdu`'s `used` slot), and
//!   [`OptimizedIntMvbduBis`] (`Optimize_internalized (Internalize (Make (Vd)))`).
//! * As in OCaml, an internalised instance's parameters are those of the
//!   module initialisation (`get_parameters ~called_from:Internalised ()`
//!   on the default configuration) until its `init` is called.

use crate::boolean_mvbdu::{
    self as bm, AssociationList, BinaryMemo, Handler, RangeList, UnaryMemo, VariablesList,
    boolean_mvbdu_binary, boolean_mvbdu_unary,
};
use crate::list_algebra;
use crate::list_sig::List;
use crate::mvbdu_core::mvbdu_equal;
use crate::mvbdu_sig::{Cell, Mvbdu};
use kappa_ds::logical_formulae::Formula;
use kappa_params::exception::{warn, warn_with_exn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use std::cell::RefCell;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/abstract_domains/mvbdu/mvbdu_wrapper.ml";

pub type HconsedRangeList = RangeList;
pub type HconsedAssociationList = AssociationList;
pub type HconsedVariablesList = VariablesList;
pub type HconsedRenamingList = AssociationList;

fn lifted<T>(
    parameters: &Parameters,
    h: Handler,
    r: (Errors, Option<T>),
    line: i64,
    default: impl FnOnce() -> T,
) -> (Errors, Handler, T) {
    match r {
        (e, Some(x)) => (e, h, x),
        (e, None) => {
            let (e, x) = warn(parameters, e, (FILE, line), "", Exn::Exit, default());
            (e, h, x)
        }
    }
}

/// `lift0 pos f`
fn lift0(
    parameters: &Parameters,
    handler: Handler,
    error: Errors,
    line: i64,
    b: bool,
) -> (Errors, Handler, Mvbdu) {
    let mut h = handler;
    let r = if b {
        bm::boolean_mvbdu_true(parameters, &mut h, error)
    } else {
        bm::boolean_mvbdu_false(parameters, &mut h, error)
    };
    match r {
        (e, Some(x)) => (e, h, x),
        (e, None) => {
            let (e, x) = warn_with_exn(
                parameters,
                e,
                None,
                (FILE, line),
                "",
                None,
                Exn::Exit,
                || {
                    kappa_params::exception::raise(Exn::Failure(
                        "Cannot recover from bugs in constant initilization".into(),
                    ))
                },
            );
            (e, h, x)
        }
    }
}

/// `Make (Vd)`: the operations (instance-independent)
pub mod make {
    use super::*;

    /// `init parameter error` of the instance whose `used` reference is `used`
    pub fn init_used(
        used: &RefCell<Option<Handler>>,
        parameter: &Parameters,
        error: Errors,
    ) -> (Errors, Handler) {
        let current = used.borrow().clone();
        match current {
            Some(a) => warn(
                parameter,
                error,
                (FILE, 514),
                "MVBDU should be initialised once only",
                Exn::Exit,
                a,
            ),
            None => {
                let (error, handler) = bm::init_remanent(parameter, error);
                let (error, handler, _) = lift0(parameter, handler, error, 519, false);
                let (error, handler, _) = lift0(parameter, handler, error, 523, true);
                *used.borrow_mut() = Some(handler.clone());
                (error, handler)
            }
        }
    }

    /// `get_handler parameter error`
    pub fn get_handler_used(
        used: &RefCell<Option<Handler>>,
        parameter: &Parameters,
        error: Errors,
    ) -> (Errors, Handler) {
        let current = used.borrow().clone();
        match current {
            None => {
                let (error, handler) = init_used(used, parameter, error);
                warn(
                    parameter,
                    error,
                    (FILE, 534),
                    "Uninitialised handler",
                    Exn::Exit,
                    handler,
                )
            }
            Some(a) => (error, a),
        }
    }

    /// `reset parameter error`
    pub fn reset_used(
        used: &RefCell<Option<Handler>>,
        parameter: &Parameters,
        error: Errors,
    ) -> (Errors, Handler) {
        let is_none = used.borrow().is_none();
        if is_none {
            let (error, handler) = init_used(used, parameter, error);
            warn(
                parameter,
                error,
                (FILE, 542),
                "Uninitialised handler",
                Exn::Exit,
                handler,
            )
        } else {
            let (error, handler) = bm::init_remanent(parameter, error);
            *used.borrow_mut() = Some(handler.clone());
            (error, handler)
        }
    }

    /// `equal`
    pub fn equal(a: &Mvbdu, b: &Mvbdu) -> bool {
        mvbdu_equal(a, b)
    }

    /// `equal_with_logs`
    pub fn equal_with_logs(
        _p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, bool) {
        (e, h, equal(a, b))
    }

    /// `last_entry parameters handler error ()`
    pub fn last_entry(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
    ) -> (Errors, Handler, i64) {
        let (error, int) = bm::last_entry(parameters, &handler, error);
        (error, handler, int)
    }

    pub fn mvbdu_true(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
    ) -> (Errors, Handler, Mvbdu) {
        lift0(parameters, handler, error, 558, true)
    }

    pub fn mvbdu_false(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
    ) -> (Errors, Handler, Mvbdu) {
        lift0(parameters, handler, error, 559, false)
    }

    pub fn mvbdu_not(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = boolean_mvbdu_unary(parameters, &mut h, error, UnaryMemo::Not, a);
        lifted(parameters, h, r, 720, || a.clone())
    }

    pub fn mvbdu_id(
        _parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        (error, handler, a.clone())
    }

    pub fn mvbdu_unary_true(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        _a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        mvbdu_true(parameters, handler, error)
    }

    pub fn mvbdu_unary_false(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        _a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        mvbdu_false(parameters, handler, error)
    }

    macro_rules! lift2 {
        ($name:ident, $memo:ident, $line:expr) => {
            pub fn $name(
                parameters: &Parameters,
                handler: Handler,
                error: Errors,
                a: &Mvbdu,
                b: &Mvbdu,
            ) -> (Errors, Handler, Mvbdu) {
                let mut h = handler;
                let r = boolean_mvbdu_binary(parameters, &mut h, error, BinaryMemo::$memo, a, b);
                lifted(parameters, h, r, $line, || a.clone())
            }
        };
    }
    lift2!(mvbdu_and, And, 730);
    lift2!(mvbdu_or, Or, 731);
    lift2!(mvbdu_xor, Xor, 732);
    lift2!(mvbdu_nand, Nand, 733);
    lift2!(mvbdu_nor, Nor, 734);
    lift2!(mvbdu_imply, Imply, 735);
    lift2!(mvbdu_rev_imply, IsImplied, 736);
    lift2!(mvbdu_equiv, Equiv, 737);
    lift2!(mvbdu_nimply, Nimply, 738);
    lift2!(mvbdu_nrev_imply, NisImplied, 739);
    lift2!(mvbdu_bi_true, BiTrue, 740);
    lift2!(mvbdu_bi_false, BiFalse, 741);
    lift2!(mvbdu_nfst, Nfst, 744);
    lift2!(mvbdu_nsnd, Nsnd, 745);

    pub fn mvbdu_fst(
        _parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
        _b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        (error, handler, a.clone())
    }

    pub fn mvbdu_snd(
        _parameters: &Parameters,
        handler: Handler,
        error: Errors,
        _a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        (error, handler, b.clone())
    }

    pub fn mvbdu_redefine(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
        l: &HconsedAssociationList,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = crate::mvbdu_algebra::redefine(parameters, error, &mut h, a, l);
        lifted(parameters, h, r, 746, || a.clone())
    }

    pub fn mvbdu_redefine_range(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
        l: &HconsedRangeList,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = crate::mvbdu_algebra::redefine_range(parameters, error, &mut h, a, l);
        lifted(parameters, h, r, 747, || a.clone())
    }

    pub fn mvbdu_rename(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
        l: &HconsedRenamingList,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = crate::mvbdu_algebra::monotonicaly_rename(parameters, error, &mut h, a, l);
        lifted(parameters, h, r, 748, || a.clone())
    }

    pub fn mvbdu_project_keep_only(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
        l: &HconsedVariablesList,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = crate::mvbdu_algebra::project_keep_only(parameters, error, &mut h, a, l);
        lifted(parameters, h, r, 749, || a.clone())
    }

    pub fn mvbdu_project_keep_only_with_threshold(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        threshold: i64,
        a: &Mvbdu,
        l: &HconsedVariablesList,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = crate::mvbdu_algebra::project_keep_only_with_threshold(
            parameters, error, &mut h, threshold, a, l,
        );
        lifted(parameters, h, r, 753, || a.clone())
    }

    pub fn mvbdu_project_abstract_away(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
        l: &HconsedVariablesList,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = crate::mvbdu_algebra::project_abstract_away(parameters, error, &mut h, a, l);
        lifted(parameters, h, r, 758, || a.clone())
    }

    // ---- hash-consed lists

    pub fn build_association_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, HconsedAssociationList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_list(parameters, error, &mut h, a);
        (e, h, l)
    }

    pub fn build_sorted_association_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, HconsedAssociationList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_sorted_list(parameters, error, &mut h, a);
        (e, h, l)
    }

    pub fn build_reverse_sorted_association_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, HconsedAssociationList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_reversed_sorted_list(parameters, error, &mut h, a);
        (e, h, l)
    }

    pub fn empty_association_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
    ) -> (Errors, Handler, HconsedAssociationList) {
        build_association_list(parameters, handler, error, &[])
    }

    pub type Range = (Option<i64>, Option<i64>);

    pub fn build_range_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, Range)],
    ) -> (Errors, Handler, HconsedRangeList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_list(parameters, error, &mut h, a);
        (e, h, l)
    }

    pub fn build_sorted_range_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, Range)],
    ) -> (Errors, Handler, HconsedRangeList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_sorted_list(parameters, error, &mut h, a);
        (e, h, l)
    }

    pub fn build_reverse_sorted_range_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, Range)],
    ) -> (Errors, Handler, HconsedRangeList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_reversed_sorted_list(parameters, error, &mut h, a);
        (e, h, l)
    }

    pub fn empty_range_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
    ) -> (Errors, Handler, HconsedRangeList) {
        build_range_list(parameters, handler, error, &[])
    }

    pub fn mvbdu_subseteq(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        m1: &Mvbdu,
        m2: &Mvbdu,
    ) -> (Errors, Handler, bool) {
        let (error, handler, union) = mvbdu_or(parameter, handler, error, m1, m2);
        (error, handler, equal(m2, &union))
    }

    pub fn mvbdu_of_hconsed_asso(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        asso: &HconsedAssociationList,
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, t) = mvbdu_true(parameter, handler, error);
        mvbdu_redefine(parameter, handler, error, &t, asso)
    }

    pub fn mvbdu_of_hconsed_range(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        asso: &HconsedRangeList,
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, t) = mvbdu_true(parameter, handler, error);
        mvbdu_redefine_range(parameter, handler, error, &t, asso)
    }

    pub fn mvbdu_of_association_list(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, l) = build_association_list(parameter, handler, error, a);
        mvbdu_of_hconsed_asso(parameter, handler, error, &l)
    }

    pub fn mvbdu_of_sorted_association_list(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, l) = build_sorted_association_list(parameter, handler, error, a);
        mvbdu_of_hconsed_asso(parameter, handler, error, &l)
    }

    pub fn mvbdu_of_reverse_sorted_association_list(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, l) =
            build_reverse_sorted_association_list(parameter, handler, error, a);
        mvbdu_of_hconsed_asso(parameter, handler, error, &l)
    }

    pub fn mvbdu_of_range_list(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, Range)],
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, l) = build_range_list(parameter, handler, error, a);
        mvbdu_of_hconsed_range(parameter, handler, error, &l)
    }

    pub fn mvbdu_of_sorted_range_list(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, Range)],
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, l) = build_sorted_range_list(parameter, handler, error, a);
        mvbdu_of_hconsed_range(parameter, handler, error, &l)
    }

    pub fn mvbdu_of_reverse_sorted_range_list(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, Range)],
    ) -> (Errors, Handler, Mvbdu) {
        let (error, handler, l) = build_reverse_sorted_range_list(parameter, handler, error, a);
        mvbdu_of_hconsed_range(parameter, handler, error, &l)
    }

    pub fn build_renaming_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, HconsedRenamingList) {
        build_association_list(parameters, handler, error, a)
    }

    pub fn build_sorted_renaming_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, HconsedRenamingList) {
        build_sorted_association_list(parameters, handler, error, a)
    }

    /// `build_reverse_sorted_association_list` (UB-113; upstream the same
    /// as `build_sorted_renaming_list`)
    pub fn build_reverse_sorted_renaming_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[(i64, i64)],
    ) -> (Errors, Handler, HconsedRenamingList) {
        build_reverse_sorted_association_list(parameters, handler, error, a)
    }

    pub fn empty_renaming_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
    ) -> (Errors, Handler, HconsedRenamingList) {
        empty_association_list(parameters, handler, error)
    }

    fn units(a: &[i64]) -> Vec<(i64, ())> {
        // List.rev_map (fun x -> x, ()) a
        a.iter().rev().map(|x| (*x, ())).collect()
    }

    pub fn build_variables_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[i64],
    ) -> (Errors, Handler, HconsedVariablesList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_list(parameters, error, &mut h, &units(a));
        (e, h, l)
    }

    pub fn build_sorted_variables_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[i64],
    ) -> (Errors, Handler, HconsedVariablesList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_reversed_sorted_list(parameters, error, &mut h, &units(a));
        (e, h, l)
    }

    pub fn build_reverse_sorted_variables_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &[i64],
    ) -> (Errors, Handler, HconsedVariablesList) {
        let mut h = handler;
        let (e, l) = list_algebra::build_sorted_list(parameters, error, &mut h, &units(a));
        (e, h, l)
    }

    pub fn empty_variables_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
    ) -> (Errors, Handler, HconsedVariablesList) {
        build_variables_list(parameters, handler, error, &[])
    }

    pub fn variables_list_of_mvbdu(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, HconsedVariablesList) {
        let mut h = handler;
        match bm::variables_of_mvbdu(parameter, error, &mut h, a) {
            (e, Some(l)) => (e, h, l),
            (e, None) => {
                let (e, h, list) = build_sorted_variables_list(parameter, h, e, &[]);
                let (e, l) = warn(parameter, e, (FILE, 840), "", Exn::Exit, list);
                (e, h, l)
            }
        }
    }

    pub fn variables_list_of_mvbdu_with_threshold(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        threshold: i64,
        a: &Mvbdu,
    ) -> (Errors, Handler, HconsedVariablesList) {
        let mut h = handler;
        match bm::variables_of_mvbdu_with_threshold(parameter, error, &mut h, threshold, a) {
            (e, Some(l)) => (e, h, l),
            (e, None) => {
                let (e, h, list) = build_sorted_variables_list(parameter, h, e, &[]);
                let (e, l) = warn(parameter, e, (FILE, 845), "", Exn::Exit, list);
                (e, h, l)
            }
        }
    }

    pub fn extensional_of_association_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        l: &HconsedAssociationList,
    ) -> (Errors, Handler, Rc<Vec<(i64, i64)>>) {
        let mut h = handler;
        let r = bm::extensional_description_of_association_list(parameters, error, &mut h, l);
        lifted(parameters, h, r, 850, || Rc::new(Vec::new()))
    }

    pub fn extensional_of_range_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        l: &HconsedRangeList,
    ) -> (Errors, Handler, Rc<Vec<(i64, Range)>>) {
        let mut h = handler;
        let r = bm::extensional_description_of_range_list(parameters, error, &mut h, l);
        lifted(parameters, h, r, 854, || Rc::new(Vec::new()))
    }

    pub fn extensional_of_variables_list(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        l: &HconsedVariablesList,
    ) -> (Errors, Handler, Rc<Vec<i64>>) {
        let mut h = handler;
        let r = bm::extensional_description_of_variables_list(parameters, error, &mut h, l);
        lifted(parameters, h, r, 858, || Rc::new(Vec::new()))
    }

    pub fn extensional_of_mvbdu(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Rc<Vec<Vec<(i64, i64)>>>) {
        let mut h = handler;
        let (e, o) = bm::extensional_description_of_mvbdu(parameters, &mut h, error, a);
        (e, h, o)
    }

    pub fn parametric_conditions_of_mvbdu(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        threshold: i64,
        a: &Mvbdu,
    ) -> (Errors, Handler, Rc<Vec<(Vec<(i64, i64)>, Mvbdu)>>) {
        let mut h = handler;
        let (e, o) = bm::extensional_description_of_mvbdu_with_threshold(
            parameters, &mut h, error, threshold, a,
        );
        (e, h, o)
    }

    /// `print = Boolean_mvbdu.print_mvbdu`
    pub fn print(parameter: &Parameters, mvbdu: &Mvbdu) {
        crate::boolean_mvbdu::print_mvbdu(parameter, mvbdu)
    }

    pub fn print_association_list(parameter: &Parameters, l: &HconsedAssociationList) {
        list_algebra::print_association_list(parameter, l)
    }

    pub fn print_variables_list(parameter: &Parameters, l: &HconsedVariablesList) {
        list_algebra::print_variables_list(parameter, l)
    }

    pub fn mvbdu_clean_head(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = bm::clean_head(parameters, error, &mut h, a);
        lifted(parameters, h, r, 873, || a.clone())
    }

    pub fn mvbdu_keep_head_only(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = bm::keep_head_only(parameters, error, &mut h, a);
        lifted(parameters, h, r, 874, || a.clone())
    }

    pub fn mvbdu_height(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, i64) {
        let mut h = handler;
        let r = bm::height(parameters, error, &mut h, a);
        lifted(parameters, h, r, 875, || 0)
    }

    pub fn mvbdu_width(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, i64) {
        let mut h = handler;
        let r = bm::width(parameters, error, &mut h, a);
        lifted(parameters, h, r, 876, || 0)
    }

    pub fn mvbdu_keep_head_only_with_threshold(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        threshold: i64,
        a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let mut h = handler;
        let r = bm::keep_head_only_with_threshold(parameters, error, &mut h, threshold, a);
        lifted(parameters, h, r, 879, || a.clone())
    }

    pub fn mvbdu_cartesian_abstraction(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        bdu: &Mvbdu,
    ) -> (Errors, Handler, Vec<Mvbdu>) {
        let (error, handler, bdd_true) = mvbdu_true(parameters, handler, error);
        let (mut error, mut handler, bdd_false) = mvbdu_false(parameters, handler, error);
        let mut bdu = bdu.clone();
        let mut list = Vec::new();
        while !(equal(&bdu, &bdd_true) || equal(&bdu, &bdd_false)) {
            let (e, h, head) = mvbdu_keep_head_only(parameters, handler, error, &bdu);
            let (e, h, tail) = mvbdu_clean_head(parameters, h, e, &bdu);
            error = e;
            handler = h;
            list.push(head);
            bdu = tail;
        }
        (error, handler, list)
    }

    pub fn mvbdu_cartesian_abstraction_with_threshold(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        threshold: i64,
        bdu: &Mvbdu,
    ) -> (Errors, Handler, Vec<Mvbdu>) {
        let (error, handler, bdd_true) = mvbdu_true(parameters, handler, error);
        let (mut error, mut handler, bdd_false) = mvbdu_false(parameters, handler, error);
        let mut bdu = bdu.clone();
        let mut list = Vec::new();
        loop {
            if equal(&bdu, &bdd_true) || equal(&bdu, &bdd_false) {
                break;
            }
            match &bdu.value {
                Cell::Leaf(_) => break,
                Cell::Node(p) if p.variable > threshold => break,
                Cell::Node(_) => {
                    let (e, h, head) = mvbdu_keep_head_only_with_threshold(
                        parameters, handler, error, threshold, &bdu,
                    );
                    let (e, h, tail) = mvbdu_clean_head(parameters, h, e, &bdu);
                    error = e;
                    handler = h;
                    list.push(head);
                    bdu = tail;
                }
            }
        }
        (error, handler, list)
    }

    /// the functions `Boolean_mvbdu.mvbdu_cartesian_decomposition_depth`
    /// takes (`and` is the instance's `mvbdu_and`)
    pub(crate) type BinOp =
        fn(&Parameters, Handler, Errors, &Mvbdu, &Mvbdu) -> (Errors, Handler, Mvbdu);

    /// `Boolean_mvbdu.mvbdu_cartesian_decomposition_depth(_with_threshold)`
    pub(crate) fn cartesian_decomposition_depth_gen(
        and: BinOp,
        threshold: Option<i64>,
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        bdu: &Mvbdu,
        int: i64,
    ) -> (Errors, Handler, (Option<Mvbdu>, Vec<Mvbdu>)) {
        let mut handler = handler;
        let mut error = error;
        let mut bdu_to_decompose = bdu.clone();
        // list_of_decomposed_bdu, in the order of the final List.rev
        let mut list: Vec<Mvbdu> = Vec::new();
        let mut k = 1;
        loop {
            if k > int {
                return (error, handler, (Some(bdu_to_decompose), list));
            }
            let (e, h, l) = match threshold {
                None => variables_list_of_mvbdu(parameters, handler, error, &bdu_to_decompose),
                Some(t) => variables_list_of_mvbdu_with_threshold(
                    parameters,
                    handler,
                    error,
                    t,
                    &bdu_to_decompose,
                ),
            };
            let (e, h, list_var) = extensional_of_variables_list(parameters, h, e, &l);
            error = e;
            handler = h;
            let n_var0 = list_var.len() as i64;
            if k > n_var0 / 2 {
                return (error, handler, (Some(bdu_to_decompose), list));
            }
            let parts = kappa_toolset::tools_kasa::sorted_parts_of_list(k, &list_var);
            let mut n_var = n_var0;
            let mut decomposed_var: std::collections::BTreeSet<i64> =
                std::collections::BTreeSet::new();
            let mut parts_iter = parts.into_iter();
            let bdu_opt = loop {
                if k > n_var / 2 {
                    list.push(bdu_to_decompose.clone());
                    break None;
                }
                let Some(h) = parts_iter.next() else {
                    break Some(bdu_to_decompose.clone());
                };
                if h.iter().any(|x| decomposed_var.contains(x)) {
                    continue;
                }
                let (e, hd, vl) = build_sorted_variables_list(parameters, handler, error, &h);
                let (e, hd, restriction) = match threshold {
                    None => mvbdu_project_keep_only(parameters, hd, e, &bdu_to_decompose, &vl),
                    Some(t) => mvbdu_project_keep_only_with_threshold(
                        parameters,
                        hd,
                        e,
                        t,
                        &bdu_to_decompose,
                        &vl,
                    ),
                };
                let (e, hd, abstract_away) =
                    mvbdu_project_abstract_away(parameters, hd, e, &bdu_to_decompose, &vl);
                let (e, hd, cartesian_abstraction) =
                    and(parameters, hd, e, &restriction, &abstract_away);
                error = e;
                handler = hd;
                if equal(&cartesian_abstraction, &bdu_to_decompose) {
                    for a in &h {
                        decomposed_var.insert(*a);
                    }
                    n_var -= k;
                    bdu_to_decompose = abstract_away;
                    list.push(restriction);
                }
            };
            match bdu_opt {
                None => return (error, handler, (None, list)),
                Some(b) => {
                    bdu_to_decompose = b;
                    k += 1;
                }
            }
        }
    }

    pub fn mvbdu_cartesian_decomposition_depth(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        bdu: &Mvbdu,
        int: i64,
    ) -> (Errors, Handler, (Option<Mvbdu>, Vec<Mvbdu>)) {
        cartesian_decomposition_depth_gen(mvbdu_and, None, parameters, handler, error, bdu, int)
    }

    pub fn mvbdu_cartesian_decomposition_depth_with_threshold(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        threshold: i64,
        bdu: &Mvbdu,
        int: i64,
    ) -> (Errors, Handler, (Option<Mvbdu>, Vec<Mvbdu>)) {
        cartesian_decomposition_depth_gen(
            mvbdu_and,
            Some(threshold),
            parameters,
            handler,
            error,
            bdu,
            int,
        )
    }

    pub(crate) fn full_cartesian_decomposition_gen(
        and: BinOp,
        threshold: Option<i64>,
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        bdu: &Mvbdu,
    ) -> (Errors, Handler, Vec<Mvbdu>) {
        let (error, handler, l) = match threshold {
            None => variables_list_of_mvbdu(parameters, handler, error, bdu),
            Some(t) => variables_list_of_mvbdu_with_threshold(parameters, handler, error, t, bdu),
        };
        let (error, handler, list) = extensional_of_variables_list(parameters, handler, error, &l);
        let size = list.len() as i64;
        let (error, handler, (bdu_opt, list)) = cartesian_decomposition_depth_gen(
            and,
            threshold,
            parameters,
            handler,
            error,
            bdu,
            size / 2,
        );
        match bdu_opt {
            None => (error, handler, list),
            Some(b) => {
                let mut l = Vec::with_capacity(list.len() + 1);
                l.push(b);
                l.extend(list);
                (error, handler, l)
            }
        }
    }

    pub fn mvbdu_full_cartesian_decomposition(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        bdu: &Mvbdu,
    ) -> (Errors, Handler, Vec<Mvbdu>) {
        full_cartesian_decomposition_gen(mvbdu_and, None, parameters, handler, error, bdu)
    }

    pub fn mvbdu_full_cartesian_decomposition_with_threshold(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        threshold: i64,
        bdu: &Mvbdu,
    ) -> (Errors, Handler, Vec<Mvbdu>) {
        full_cartesian_decomposition_gen(
            mvbdu_and,
            Some(threshold),
            parameters,
            handler,
            error,
            bdu,
        )
    }

    fn to_formula1(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Formula<i64>) {
        let mut h = handler;
        let (e, f) = bm::to_formula(parameters, &mut h, error, a);
        (e, h, (*f).clone())
    }

    pub fn mvbdu_to_formula(
        cartesian_decomposition: bool,
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        mvbdu: &Mvbdu,
    ) -> (Errors, Handler, Formula<i64>) {
        if cartesian_decomposition {
            let (error, handler, list) =
                mvbdu_full_cartesian_decomposition(parameters, handler, error, mvbdu);
            list.iter().fold(
                (error, handler, Formula::True),
                |(error, handler, formula), m| {
                    let (error, handler, f) = to_formula1(parameters, handler, error, m);
                    (error, handler, Formula::And(Box::new(formula), Box::new(f)))
                },
            )
        } else {
            to_formula1(parameters, handler, error, mvbdu)
        }
    }

    pub fn merge_variables_lists(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        l1: &HconsedVariablesList,
        l2: &HconsedVariablesList,
    ) -> (Errors, Handler, HconsedVariablesList) {
        let mut h = handler;
        let r = bm::merge_variables_lists(parameters, error, &mut h, l1, l2);
        lifted(parameters, h, r, 1033, || l1.clone())
    }

    pub fn overwrite_association_lists(
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        l1: &HconsedAssociationList,
        l2: &HconsedAssociationList,
    ) -> (Errors, Handler, HconsedAssociationList) {
        let mut h = handler;
        let r = bm::overwrite_association_lists(parameters, error, &mut h, l1, l2);
        lifted(parameters, h, r, 1037, || l1.clone())
    }

    pub fn nbr_variables(
        parameter: &Parameters,
        handler: Handler,
        error: Errors,
        l: &HconsedVariablesList,
    ) -> (Errors, Handler, i64) {
        let mut h = handler;
        let (e, n) = bm::length(parameter, error, &mut h, l);
        (e, h, n)
    }

    /// `store_by_gen get_id get set default join parameters handler error object data storage`
    #[allow(clippy::too_many_arguments)]
    fn store_by_gen<D, M>(
        id: i64,
        get: &mut dyn FnMut(&Parameters, Errors, &D, i64, &M) -> (Errors, D),
        set: &mut dyn FnMut(&Parameters, Errors, i64, D, M) -> (Errors, M),
        default: &D,
        join: &mut dyn FnMut(&Parameters, Handler, Errors, &D, &D) -> (Errors, Handler, D),
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        data: &D,
        storage: M,
    ) -> (Errors, Handler, M) {
        let (error, old_data) = get(parameters, error, default, id, &storage);
        let (error, handler, data) = join(parameters, handler, error, &old_data, data);
        let (error, storage) = set(parameters, error, id, data, storage);
        (error, handler, storage)
    }

    /// `store_by_variables_list get set default join parameters handler error list data storage`
    #[allow(clippy::too_many_arguments)]
    pub fn store_by_variables_list<D, M>(
        get: &mut dyn FnMut(&Parameters, Errors, &D, i64, &M) -> (Errors, D),
        set: &mut dyn FnMut(&Parameters, Errors, i64, D, M) -> (Errors, M),
        default: &D,
        join: &mut dyn FnMut(&Parameters, Handler, Errors, &D, &D) -> (Errors, Handler, D),
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        list: &HconsedVariablesList,
        data: &D,
        storage: M,
    ) -> (Errors, Handler, M) {
        store_by_gen(
            list.id, get, set, default, join, parameters, handler, error, data, storage,
        )
    }

    /// `store_by_mvbdu get set default join parameters handler error mvbdu data storage`
    #[allow(clippy::too_many_arguments)]
    pub fn store_by_mvbdu<D, M>(
        get: &mut dyn FnMut(&Parameters, Errors, &D, i64, &M) -> (Errors, D),
        set: &mut dyn FnMut(&Parameters, Errors, i64, D, M) -> (Errors, M),
        default: &D,
        join: &mut dyn FnMut(&Parameters, Handler, Errors, &D, &D) -> (Errors, Handler, D),
        parameters: &Parameters,
        handler: Handler,
        error: Errors,
        mvbdu: &Mvbdu,
        data: &D,
        storage: M,
    ) -> (Errors, Handler, M) {
        store_by_gen(
            mvbdu.id, get, set, default, join, parameters, handler, error, data, storage,
        )
    }

    pub fn hash_of_association_list(x: &HconsedAssociationList) -> i64 {
        x.id
    }
    pub fn hash_of_variables_list(x: &HconsedVariablesList) -> i64 {
        x.id
    }
    pub fn hash_of_range_list(x: &HconsedRangeList) -> i64 {
        x.id
    }

    #[allow(dead_code)]
    fn _types(_: &List<()>) {}
}

thread_local! {
    /// the `used` reference of each `Make (Vd)` application: 0 `Mvbdu`
    /// (= `Views_bdu`), 1 in `IntMvbdu`, 2 `Optimized_Mvbdu`, 3 in
    /// `Optimized_IntMvbdu`, 4 in `Optimized_IntMvbdu_bis`
    pub(crate) static USED: [RefCell<Option<Handler>>; 5] = Default::default();
}

macro_rules! instance_init {
    ($slot:expr) => {
        /// `init parameter error`
        pub fn init(parameter: &Parameters, error: Errors) -> (Errors, Handler) {
            super::USED.with(|u| super::make::init_used(&u[$slot], parameter, error))
        }
        /// `is_init ()`
        pub fn is_init() -> bool {
            super::USED.with(|u| u[$slot].borrow().is_some())
        }
        /// `get_handler parameter error`
        pub fn get_handler(parameter: &Parameters, error: Errors) -> (Errors, Handler) {
            super::USED.with(|u| super::make::get_handler_used(&u[$slot], parameter, error))
        }
        /// `reset parameter error`
        pub fn reset(parameter: &Parameters, error: Errors) -> (Errors, Handler) {
            super::USED.with(|u| super::make::reset_used(&u[$slot], parameter, error))
        }
    };
}

/// `Mvbdu_wrapper.Mvbdu` (`Ckappa_sig.Views_bdu`)
pub mod mvbdu {
    pub use super::make::*;
    use super::*;
    instance_init!(0);
}

/// `Optimize (M)`: the overridden operations (`M`'s others are kept)
pub mod optimize {
    use super::make as m;
    use super::*;

    pub fn mvbdu_not(p: &Parameters, h: Handler, e: Errors, a: &Mvbdu) -> (Errors, Handler, Mvbdu) {
        m::mvbdu_nand(p, h, e, a, a)
    }
    pub fn mvbdu_unary_true(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, nota) = mvbdu_not(p, h, e, a);
        m::mvbdu_nand(p, h, e, a, &nota)
    }
    pub fn mvbdu_unary_false(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, t) = mvbdu_unary_true(p, h, e, a);
        mvbdu_not(p, h, e, &t)
    }
    pub fn mvbdu_and(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, ab) = m::mvbdu_nand(p, h, e, a, b);
        mvbdu_not(p, h, e, &ab)
    }
    pub fn mvbdu_or(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, na) = mvbdu_not(p, h, e, a);
        let (e, h, nb) = mvbdu_not(p, h, e, b);
        m::mvbdu_nand(p, h, e, &na, &nb)
    }
    pub fn mvbdu_imply(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, notb) = mvbdu_not(p, h, e, b);
        m::mvbdu_nand(p, h, e, a, &notb)
    }
    pub fn mvbdu_rev_imply(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, nota) = mvbdu_not(p, h, e, a);
        m::mvbdu_nand(p, h, e, &nota, b)
    }
    pub fn mvbdu_nor(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, o) = mvbdu_or(p, h, e, a, b);
        mvbdu_not(p, h, e, &o)
    }
    pub fn mvbdu_equiv(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, d) = mvbdu_imply(p, h, e, a, b);
        let (e, h, i) = mvbdu_imply(p, h, e, b, a);
        mvbdu_and(p, h, e, &d, &i)
    }
    pub fn mvbdu_xor(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, q) = mvbdu_equiv(p, h, e, a, b);
        mvbdu_not(p, h, e, &q)
    }
    pub fn mvbdu_nimply(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        let (e, h, i) = mvbdu_imply(p, h, e, a, b);
        mvbdu_not(p, h, e, &i)
    }
    pub fn mvbdu_nrev_imply(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        mvbdu_nimply(p, h, e, b, a)
    }
    pub fn mvbdu_bi_true(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        _b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        m::mvbdu_unary_true(p, h, e, a)
    }
    pub fn mvbdu_bi_false(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        _b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        m::mvbdu_unary_false(p, h, e, a)
    }
    pub fn mvbdu_nfst(
        p: &Parameters,
        h: Handler,
        e: Errors,
        a: &Mvbdu,
        _b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        mvbdu_not(p, h, e, a)
    }
    pub fn mvbdu_nsnd(
        p: &Parameters,
        h: Handler,
        e: Errors,
        _a: &Mvbdu,
        b: &Mvbdu,
    ) -> (Errors, Handler, Mvbdu) {
        mvbdu_not(p, h, e, b)
    }
    pub fn mvbdu_cartesian_decomposition_depth(
        p: &Parameters,
        h: Handler,
        e: Errors,
        bdu: &Mvbdu,
        int: i64,
    ) -> (Errors, Handler, (Option<Mvbdu>, Vec<Mvbdu>)) {
        m::cartesian_decomposition_depth_gen(mvbdu_and, None, p, h, e, bdu, int)
    }
    pub fn mvbdu_full_cartesian_decomposition(
        p: &Parameters,
        h: Handler,
        e: Errors,
        bdu: &Mvbdu,
    ) -> (Errors, Handler, Vec<Mvbdu>) {
        m::full_cartesian_decomposition_gen(mvbdu_and, None, p, h, e, bdu)
    }
}

/// `Mvbdu_wrapper.Optimized_Mvbdu = Optimize (Make (Vd))`
pub mod optimized_mvbdu {
    pub use super::make::*;
    pub use super::optimize::{
        mvbdu_and, mvbdu_bi_false, mvbdu_bi_true, mvbdu_cartesian_decomposition_depth, mvbdu_equiv,
        mvbdu_full_cartesian_decomposition, mvbdu_imply, mvbdu_nfst, mvbdu_nimply, mvbdu_nor,
        mvbdu_not, mvbdu_nrev_imply, mvbdu_nsnd, mvbdu_or, mvbdu_rev_imply, mvbdu_unary_false,
        mvbdu_unary_true, mvbdu_xor,
    };
    use super::*;
    instance_init!(2);
}

pub use crate::internalize::{
    IntMvbdu, Internalize, OptimizedIntMvbdu, OptimizedIntMvbduBis, OptimizedIntMvbduBisBase,
    ViewsIntbdu,
};
