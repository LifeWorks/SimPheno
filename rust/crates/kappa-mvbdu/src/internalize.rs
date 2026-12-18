//! `Mvbdu_wrapper.Internalize (M)` and `Optimize_internalized (M)`: the
//! handler and the parameters are global (one pair per instance).

use crate::boolean_mvbdu::Handler;
use crate::mvbdu_sig::Mvbdu;
use crate::mvbdu_wrapper::{
    HconsedAssociationList, HconsedRangeList, HconsedRenamingList, HconsedVariablesList, make,
    optimize,
};
use kappa_ds::logical_formulae::Formula;
use kappa_params::exception::{self, warn};
use kappa_params::exception_without_parameter::{
    Errors, empty_exceptions_caught_and_uncaught,
};
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use std::cell::RefCell;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/abstract_domains/mvbdu/mvbdu_wrapper.ml";

type Range = (Option<i64>, Option<i64>);

#[derive(Default)]
struct State {
    handler: Option<Handler>,
    parameter: Option<Parameters>,
}

thread_local! {
    /// 0 `IntMvbdu`, 1 `Optimized_IntMvbdu`, 2 the `Internalize` in
    /// `Optimized_IntMvbdu_bis`, 3 `Ckappa_sig.Views_intbdu`
    static STATE: [RefCell<State>; 4] = Default::default();
}

/// `Remanent_parameters.get_parameters ~called_from:Internalised ()` at
/// module initialisation (the default configuration)
fn initial_parameters() -> Parameters {
    let saved = kappa_params::config::get();
    kappa_params::config::reset();
    let p = kappa_params::remanent_parameters::get_parameters(None, CalledFrom::Internalised);
    kappa_params::config::update(|c| *c = saved);
    match p {
        Ok(p) => p,
        Err(e) => exception::raise(e),
    }
}

/// `Internalize (M)`; `K` selects the instance (see [`IntMvbdu`],
/// [`OptimizedIntMvbdu`], [`ViewsIntbdu`])
pub struct Internalize<const K: usize>;

/// `Mvbdu_wrapper.IntMvbdu = Internalize (Make (Vd))`
pub type IntMvbdu = Internalize<0>;
/// `Mvbdu_wrapper.Optimized_IntMvbdu = Internalize (Optimize (Make (Vd)))`
pub type OptimizedIntMvbdu = Internalize<1>;
/// `Ckappa_sig.Views_intbdu = Internalize (Views_bdu)` (`Views_bdu` is
/// `Mvbdu_wrapper.Mvbdu`: same `used` slot)
pub type ViewsIntbdu = Internalize<3>;

macro_rules! via_m {
    ($opt:expr, $name:ident ( $($arg:expr),* )) => {
        if $opt { optimize::$name($($arg),*) } else { make::$name($($arg),*) }
    };
}

impl<const K: usize> Internalize<K> {
    /// the `used` slot of `M` and whether `M` is `Optimize (...)`
    const SLOT: usize = [1, 3, 4, 0][K];
    const OPT: bool = K == 1;

    fn parameter() -> Parameters {
        STATE.with(|s| {
            let mut st = s[K].borrow_mut();
            if st.parameter.is_none() {
                st.parameter = Some(initial_parameters());
            }
            st.parameter.clone().unwrap_or_else(initial_parameters)
        })
    }

    fn set_handler(h: Handler) {
        STATE.with(|s| s[K].borrow_mut().handler = Some(h));
    }

    fn handler() -> Option<Handler> {
        STATE.with(|s| s[K].borrow().handler.clone())
    }

    /// `import_handler h`
    pub fn import_handler(h: Handler) {
        Self::set_handler(h)
    }

    /// `export_handler error`
    pub fn export_handler(error: Errors) -> (Errors, Option<Handler>) {
        match Self::handler() {
            None => warn(&Self::parameter(), error, (FILE, 1085), "", Exn::Exit, None),
            Some(h) => (error, Some(h)),
        }
    }

    /// `check pos error error' handler'` (`error` is the empty log)
    fn check(line: i64, error: Errors, error2: &Errors, handler: Handler) {
        Self::set_handler(handler);
        if !error2.ptr_eq(&error) {
            let p = Self::parameter();
            let (e, ()) = warn(&p, error, (FILE, line), "", Exn::Exit, ());
            exception::print(&p, &e)
        }
    }

    /// `init parameters`
    pub fn init(parameters: &Parameters) {
        let error = empty_exceptions_caught_and_uncaught();
        let (error2, output) = crate::mvbdu_wrapper::USED
            .with(|u| make::init_used(&u[Self::SLOT], parameters, error.clone()));
        STATE.with(|s| s[K].borrow_mut().parameter = Some(parameters.clone()));
        Self::check(1101, error, &error2, output)
    }

    /// `is_init ()`
    pub fn is_init() -> bool {
        Self::handler().is_some()
    }

    pub fn equal(a: &Mvbdu, b: &Mvbdu) -> bool {
        make::equal(a, b)
    }

    /// `get_handler pos error`
    fn get_handler(line: i64, error: Errors) -> (Errors, Handler) {
        match Self::handler() {
            None => {
                Self::init(&Self::parameter());
                let (error2, ()) = warn(
                    &Self::parameter(),
                    error,
                    (FILE, line),
                    " uninitialised mvbdu",
                    Exn::Exit,
                    (),
                );
                match Self::handler() {
                    None => exception::raise(Exn::Failure(
                        "unrecoverable errors in bdu get_handler".into(),
                    )),
                    Some(h) => (error2, h),
                }
            }
            Some(h) => (error, h),
        }
    }

    /// `lift_const` / `lift_unary` / `lift_binary`
    fn lift<T>(
        line: i64,
        f: impl FnOnce(&Parameters, Handler, Errors) -> (Errors, Handler, T),
    ) -> T {
        let error = empty_exceptions_caught_and_uncaught();
        let (error2, handler) = Self::get_handler(line, error.clone());
        let (error2, handler, out) = f(&Self::parameter(), handler, error2);
        Self::check(line, error, &error2, handler);
        out
    }

    pub fn mvbdu_true() -> Mvbdu {
        Self::lift(1126, make::mvbdu_true)
    }
    pub fn mvbdu_false() -> Mvbdu {
        Self::lift(1127, make::mvbdu_false)
    }
    pub fn mvbdu_id(x: &Mvbdu) -> Mvbdu {
        Self::lift(1136, |p, h, e| make::mvbdu_id(p, h, e, x))
    }
    pub fn mvbdu_not(x: &Mvbdu) -> Mvbdu {
        Self::lift(1137, |p, h, e| via_m!(Self::OPT, mvbdu_not(p, h, e, x)))
    }
    pub fn mvbdu_height(x: &Mvbdu) -> i64 {
        Self::lift(1138, |p, h, e| make::mvbdu_height(p, h, e, x))
    }
    pub fn mvbdu_width(x: &Mvbdu) -> i64 {
        Self::lift(1139, |p, h, e| make::mvbdu_width(p, h, e, x))
    }
    pub fn mvbdu_unary_true(_x: &Mvbdu) -> Mvbdu {
        Self::mvbdu_true()
    }
    pub fn mvbdu_unary_false(_x: &Mvbdu) -> Mvbdu {
        Self::mvbdu_false()
    }
    pub fn mvbdu_bi_true(_x: &Mvbdu, _y: &Mvbdu) -> Mvbdu {
        Self::mvbdu_true()
    }
    pub fn mvbdu_bi_false(_x: &Mvbdu, _y: &Mvbdu) -> Mvbdu {
        Self::mvbdu_false()
    }
    pub fn mvbdu_and(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1166, |p, h, e| via_m!(Self::OPT, mvbdu_and(p, h, e, x, y)))
    }
    pub fn mvbdu_or(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1167, |p, h, e| via_m!(Self::OPT, mvbdu_or(p, h, e, x, y)))
    }
    pub fn mvbdu_nand(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1168, |p, h, e| make::mvbdu_nand(p, h, e, x, y))
    }
    pub fn mvbdu_snd(_x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        y.clone()
    }
    pub fn mvbdu_nsnd(_x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::mvbdu_not(y)
    }
    pub fn mvbdu_fst(x: &Mvbdu, _y: &Mvbdu) -> Mvbdu {
        x.clone()
    }
    pub fn mvbdu_nfst(x: &Mvbdu, _y: &Mvbdu) -> Mvbdu {
        Self::mvbdu_not(x)
    }
    pub fn mvbdu_xor(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1173, |p, h, e| via_m!(Self::OPT, mvbdu_xor(p, h, e, x, y)))
    }
    pub fn mvbdu_nor(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1174, |p, h, e| via_m!(Self::OPT, mvbdu_nor(p, h, e, x, y)))
    }
    pub fn mvbdu_imply(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1175, |p, h, e| {
            via_m!(Self::OPT, mvbdu_imply(p, h, e, x, y))
        })
    }
    pub fn mvbdu_nimply(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1176, |p, h, e| {
            via_m!(Self::OPT, mvbdu_nimply(p, h, e, x, y))
        })
    }
    pub fn mvbdu_rev_imply(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1177, |p, h, e| {
            via_m!(Self::OPT, mvbdu_rev_imply(p, h, e, x, y))
        })
    }
    pub fn mvbdu_nrev_imply(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1178, |p, h, e| {
            via_m!(Self::OPT, mvbdu_nrev_imply(p, h, e, x, y))
        })
    }
    pub fn mvbdu_equiv(x: &Mvbdu, y: &Mvbdu) -> Mvbdu {
        Self::lift(1179, |p, h, e| {
            via_m!(Self::OPT, mvbdu_equiv(p, h, e, x, y))
        })
    }
    pub fn mvbdu_redefine(x: &Mvbdu, l: &HconsedAssociationList) -> Mvbdu {
        Self::lift(1180, |p, h, e| make::mvbdu_redefine(p, h, e, x, l))
    }
    pub fn mvbdu_redefine_range(x: &Mvbdu, l: &HconsedRangeList) -> Mvbdu {
        Self::lift(1181, |p, h, e| make::mvbdu_redefine_range(p, h, e, x, l))
    }
    pub fn mvbdu_rename(x: &Mvbdu, l: &HconsedRenamingList) -> Mvbdu {
        Self::lift(1182, |p, h, e| make::mvbdu_rename(p, h, e, x, l))
    }
    pub fn mvbdu_project_keep_only(x: &Mvbdu, l: &HconsedVariablesList) -> Mvbdu {
        Self::lift(1183, |p, h, e| make::mvbdu_project_keep_only(p, h, e, x, l))
    }
    pub fn mvbdu_project_abstract_away(x: &Mvbdu, l: &HconsedVariablesList) -> Mvbdu {
        Self::lift(1186, |p, h, e| {
            make::mvbdu_project_abstract_away(p, h, e, x, l)
        })
    }
    pub fn build_association_list(l: &[(i64, i64)]) -> HconsedAssociationList {
        Self::lift(1188, |p, h, e| make::build_association_list(p, h, e, l))
    }
    pub fn build_sorted_association_list(l: &[(i64, i64)]) -> HconsedAssociationList {
        Self::lift(1191, |p, h, e| {
            make::build_sorted_association_list(p, h, e, l)
        })
    }
    pub fn build_reverse_sorted_association_list(l: &[(i64, i64)]) -> HconsedAssociationList {
        Self::lift(1194, |p, h, e| {
            make::build_reverse_sorted_association_list(p, h, e, l)
        })
    }
    pub fn empty_association_list() -> HconsedAssociationList {
        Self::build_association_list(&[])
    }
    pub fn build_renaming_list(l: &[(i64, i64)]) -> HconsedRenamingList {
        Self::lift(1197, |p, h, e| make::build_renaming_list(p, h, e, l))
    }
    pub fn build_sorted_renaming_list(l: &[(i64, i64)]) -> HconsedRenamingList {
        Self::lift(1200, |p, h, e| make::build_sorted_renaming_list(p, h, e, l))
    }
    pub fn build_reverse_sorted_renaming_list(l: &[(i64, i64)]) -> HconsedRenamingList {
        Self::lift(1203, |p, h, e| {
            make::build_reverse_sorted_renaming_list(p, h, e, l)
        })
    }
    pub fn mvbdu_to_formula(cartesian_decomposition: bool, x: &Mvbdu) -> Formula<i64> {
        Self::lift(1206, |p, h, e| {
            make::mvbdu_to_formula(cartesian_decomposition, p, h, e, x)
        })
    }
    pub fn empty_renaming_list() -> HconsedRenamingList {
        Self::build_renaming_list(&[])
    }
    pub fn build_range_list(l: &[(i64, Range)]) -> HconsedRangeList {
        Self::lift(1209, |p, h, e| make::build_range_list(p, h, e, l))
    }
    pub fn build_sorted_range_list(l: &[(i64, Range)]) -> HconsedRangeList {
        Self::lift(1210, |p, h, e| make::build_sorted_range_list(p, h, e, l))
    }
    pub fn build_reverse_sorted_range_list(l: &[(i64, Range)]) -> HconsedRangeList {
        Self::lift(1213, |p, h, e| {
            make::build_reverse_sorted_range_list(p, h, e, l)
        })
    }
    pub fn empty_range_list() -> HconsedRangeList {
        Self::build_range_list(&[])
    }
    pub fn mvbdu_subseteq(m1: &Mvbdu, m2: &Mvbdu) -> bool {
        let o = Self::mvbdu_or(m1, m2);
        make::equal(&o, m2)
    }
    pub fn mvbdu_of_hconsed_asso(l: &HconsedAssociationList) -> Mvbdu {
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine(&t, l)
    }
    pub fn mvbdu_of_association_list(l: &[(i64, i64)]) -> Mvbdu {
        // mvbdu_redefine (mvbdu_true ()) (f asso): the argument is
        // evaluated first (right to left)
        let l = Self::build_association_list(l);
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine(&t, &l)
    }
    pub fn mvbdu_of_sorted_association_list(l: &[(i64, i64)]) -> Mvbdu {
        let l = Self::build_sorted_association_list(l);
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine(&t, &l)
    }
    pub fn mvbdu_of_reverse_sorted_association_list(l: &[(i64, i64)]) -> Mvbdu {
        let l = Self::build_reverse_sorted_association_list(l);
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine(&t, &l)
    }
    pub fn mvbdu_of_hconsed_range(l: &HconsedRangeList) -> Mvbdu {
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine_range(&t, l)
    }
    pub fn mvbdu_of_range_list(l: &[(i64, Range)]) -> Mvbdu {
        let l = Self::build_range_list(l);
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine_range(&t, &l)
    }
    pub fn mvbdu_of_sorted_range_list(l: &[(i64, Range)]) -> Mvbdu {
        let l = Self::build_sorted_range_list(l);
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine_range(&t, &l)
    }
    pub fn mvbdu_of_reverse_sorted_range_list(l: &[(i64, Range)]) -> Mvbdu {
        let l = Self::build_reverse_sorted_range_list(l);
        let t = Self::mvbdu_true();
        Self::mvbdu_redefine_range(&t, &l)
    }
    pub fn build_variables_list(l: &[i64]) -> HconsedVariablesList {
        Self::lift(1235, |p, h, e| make::build_variables_list(p, h, e, l))
    }
    pub fn build_sorted_variables_list(l: &[i64]) -> HconsedVariablesList {
        Self::lift(1238, |p, h, e| {
            make::build_sorted_variables_list(p, h, e, l)
        })
    }
    pub fn build_reverse_sorted_variables_list(l: &[i64]) -> HconsedVariablesList {
        Self::lift(1241, |p, h, e| {
            make::build_reverse_sorted_variables_list(p, h, e, l)
        })
    }
    pub fn empty_variables_list() -> HconsedVariablesList {
        Self::build_variables_list(&[])
    }
    pub fn merge_variables_lists(
        l1: &HconsedVariablesList,
        l2: &HconsedVariablesList,
    ) -> HconsedVariablesList {
        Self::lift(1246, |p, h, e| make::merge_variables_lists(p, h, e, l1, l2))
    }
    pub fn nbr_variables(l: &HconsedVariablesList) -> i64 {
        Self::lift(1248, |p, h, e| make::nbr_variables(p, h, e, l))
    }
    pub fn overwrite_association_lists(
        l1: &HconsedAssociationList,
        l2: &HconsedAssociationList,
    ) -> HconsedAssociationList {
        Self::lift(1251, |p, h, e| {
            make::overwrite_association_lists(p, h, e, l1, l2)
        })
    }
    pub fn variables_list_of_mvbdu(x: &Mvbdu) -> HconsedVariablesList {
        Self::lift(1253, |p, h, e| make::variables_list_of_mvbdu(p, h, e, x))
    }
    pub fn mvbdu_cartesian_abstraction(x: &Mvbdu) -> Vec<Mvbdu> {
        Self::lift(1256, |p, h, e| {
            make::mvbdu_cartesian_abstraction(p, h, e, x)
        })
    }
    pub fn extensional_of_association_list(l: &HconsedAssociationList) -> Rc<Vec<(i64, i64)>> {
        Self::lift(1259, |p, h, e| {
            make::extensional_of_association_list(p, h, e, l)
        })
    }
    pub fn extensional_of_variables_list(l: &HconsedVariablesList) -> Rc<Vec<i64>> {
        Self::lift(1262, |p, h, e| {
            make::extensional_of_variables_list(p, h, e, l)
        })
    }
    pub fn extensional_of_mvbdu(x: &Mvbdu) -> Rc<Vec<Vec<(i64, i64)>>> {
        Self::lift(1265, |p, h, e| make::extensional_of_mvbdu(p, h, e, x))
    }
    pub fn mvbdu_full_cartesian_decomposition(x: &Mvbdu) -> Vec<Mvbdu> {
        Self::lift(1268, |p, h, e| {
            via_m!(Self::OPT, mvbdu_full_cartesian_decomposition(p, h, e, x))
        })
    }
    pub fn mvbdu_cartesian_decomposition_depth(x: &Mvbdu, int: i64) -> (Option<Mvbdu>, Vec<Mvbdu>) {
        Self::lift(1271, |p, h, e| {
            via_m!(
                Self::OPT,
                mvbdu_cartesian_decomposition_depth(p, h, e, x, int)
            )
        })
    }
    pub fn print(parameter: &Parameters, x: &Mvbdu) {
        make::print(parameter, x)
    }
    pub fn print_association_list(parameter: &Parameters, l: &HconsedAssociationList) {
        make::print_association_list(parameter, l)
    }
    pub fn print_variables_list(parameter: &Parameters, l: &HconsedVariablesList) {
        make::print_variables_list(parameter, l)
    }
    pub fn hash_of_association_list(l: &HconsedAssociationList) -> i64 {
        l.id
    }
    pub fn hash_of_variables_list(l: &HconsedVariablesList) -> i64 {
        l.id
    }
}

/// `Mvbdu_wrapper.Optimized_IntMvbdu_bis = Optimize_internalized
/// (Internalize (Make (Vd)))`: the connectives through `nand`, the rest
/// from the internalised instance
pub struct OptimizedIntMvbduBis;

type In2 = Internalize<2>;

impl OptimizedIntMvbduBis {
    pub fn import_handler(h: Handler) {
        In2::import_handler(h)
    }
    pub fn export_handler(error: Errors) -> (Errors, Option<Handler>) {
        In2::export_handler(error)
    }
    pub fn init(parameters: &Parameters) {
        In2::init(parameters)
    }
    pub fn is_init() -> bool {
        In2::is_init()
    }
    pub fn equal(a: &Mvbdu, b: &Mvbdu) -> bool {
        In2::equal(a, b)
    }
    pub fn mvbdu_width(a: &Mvbdu) -> i64 {
        In2::mvbdu_width(a)
    }
    pub fn mvbdu_height(a: &Mvbdu) -> i64 {
        In2::mvbdu_height(a)
    }
    pub fn mvbdu_nand(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        In2::mvbdu_nand(a, b)
    }
    pub fn mvbdu_not(a: &Mvbdu) -> Mvbdu {
        Self::mvbdu_nand(a, a)
    }
    pub fn mvbdu_id(a: &Mvbdu) -> Mvbdu {
        In2::mvbdu_id(a)
    }
    pub fn mvbdu_true() -> Mvbdu {
        In2::mvbdu_true()
    }
    pub fn mvbdu_false() -> Mvbdu {
        In2::mvbdu_false()
    }
    /// `mvbdu_nand a (mvbdu_not a)`: the argument first
    pub fn mvbdu_unary_true(a: &Mvbdu) -> Mvbdu {
        let n = Self::mvbdu_not(a);
        Self::mvbdu_nand(a, &n)
    }
    pub fn mvbdu_unary_false(a: &Mvbdu) -> Mvbdu {
        let t = Self::mvbdu_unary_true(a);
        Self::mvbdu_not(&t)
    }
    pub fn mvbdu_and(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        let n = Self::mvbdu_nand(a, b);
        Self::mvbdu_not(&n)
    }
    /// `mvbdu_nand (mvbdu_not a) (mvbdu_not b)`: arguments right to left
    pub fn mvbdu_or(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        let nb = Self::mvbdu_not(b);
        let na = Self::mvbdu_not(a);
        Self::mvbdu_nand(&na, &nb)
    }
    pub fn mvbdu_imply(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        let nb = Self::mvbdu_not(b);
        Self::mvbdu_nand(a, &nb)
    }
    pub fn mvbdu_rev_imply(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        Self::mvbdu_imply(b, a)
    }
    pub fn mvbdu_nor(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        let o = Self::mvbdu_or(a, b);
        Self::mvbdu_not(&o)
    }
    /// `mvbdu_and (mvbdu_imply a b) (mvbdu_imply b a)`: right to left
    pub fn mvbdu_equiv(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        let i = Self::mvbdu_imply(b, a);
        let d = Self::mvbdu_imply(a, b);
        Self::mvbdu_and(&d, &i)
    }
    pub fn mvbdu_xor(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        let q = Self::mvbdu_equiv(a, b);
        Self::mvbdu_not(&q)
    }
    pub fn mvbdu_nimply(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        let i = Self::mvbdu_imply(a, b);
        Self::mvbdu_not(&i)
    }
    pub fn mvbdu_nrev_imply(a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        Self::mvbdu_nimply(b, a)
    }
    pub fn mvbdu_bi_true(_a: &Mvbdu, _b: &Mvbdu) -> Mvbdu {
        In2::mvbdu_true()
    }
    pub fn mvbdu_bi_false(_a: &Mvbdu, _b: &Mvbdu) -> Mvbdu {
        In2::mvbdu_false()
    }
    pub fn mvbdu_fst(a: &Mvbdu, _b: &Mvbdu) -> Mvbdu {
        a.clone()
    }
    pub fn mvbdu_snd(_a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        b.clone()
    }
    pub fn mvbdu_nfst(a: &Mvbdu, _b: &Mvbdu) -> Mvbdu {
        Self::mvbdu_not(a)
    }
    pub fn mvbdu_nsnd(_a: &Mvbdu, b: &Mvbdu) -> Mvbdu {
        Self::mvbdu_not(b)
    }
}

/// the `Internalize (Make (Vd))` under [`OptimizedIntMvbduBis`] (its
/// other operations)
pub type OptimizedIntMvbduBisBase = Internalize<2>;
