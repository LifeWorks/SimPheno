//! Port of numerical_domains/non_rel.ml: the non-relational counters
//! domain (`Non_rel = NR (Intertab.Tabinter)`): a table of intervals.

use crate::counters_domain_type::ComparisonOp;
use crate::fraction::{FFraction, Fraction};
use crate::intertab::Tab;
use crate::intervalles::{cap_inter, is_intervalle_vide, string_of_intervalle, Intervalle, ZERO_I};
use crate::mat_inter::{guard_interval, MatInter};
use crate::occu1::Trans;
use kappa_params::exception::{catch, raise};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;

/// `Non_rel.Non_rel`
pub struct NonRel;

fn bin_incr(error: Errors, p: &Tab, i: Vec<Trans>) -> (Errors, (Tab, bool)) {
    (error, (p.clone(), !i.is_empty()))
}

impl MatInter for NonRel {
    type Prod = Tab;
    const ADDZERO: bool = true;

    fn list_var(_parameters: &Parameters, p: &Tab) -> Vec<Trans> {
        p.clef()
    }

    fn solve_inf(_parameters: &Parameters, error: Errors, m: &Tab, _l: &[Trans]) -> (Errors, Option<Tab>) {
        (error, Some(m.clone()))
    }

    fn create(_parameters: &Parameters, n: i64) -> Tab {
        Tab::make(n)
    }

    fn plonge(_parameters: &Parameters, error: Errors, m: &Tab, _l: &[Trans]) -> (Errors, Tab) {
        (error, m.clone())
    }

    fn copy(parameters: &Parameters, error: Errors, m: &Tab) -> (Errors, Tab) {
        m.copy(parameters, error)
    }

    fn guard(
        parameters: &Parameters,
        error: Errors,
        p: &Tab,
        l: &[(Trans, ComparisonOp, i64)],
    ) -> (Errors, Option<Tab>) {
        let (error, i2) = p.copy(parameters, error);
        let r = catch(|| {
            for (j, cmp, i) in l {
                let b = guard_interval(*cmp, *i);
                let v = cap_inter(i2.read(*j), b);
                i2.set(*j, v);
            }
        });
        match r {
            Ok(()) => (error, Some(i2)),
            Err(e) if is_intervalle_vide(&e) => (error, None),
            Err(e) => raise(e),
        }
    }

    fn solve_all(_parameters: &Parameters, error: Errors, m: &Tab) -> (Errors, Option<Tab>) {
        (error, Some(m.clone()))
    }

    fn compt_of_var_list(parameters: &Parameters, error: Errors, l: &[Trans]) -> (Errors, Tab) {
        Tab::int_of_var_list(parameters, error, l)
    }

    fn affiche_mat(parameters: &Parameters, error: Errors, x: &Tab) -> Errors {
        x.affiche(parameters, error)
    }

    fn merge(parameters: &Parameters, error: Errors, p: &Tab, q: &Tab) -> (Errors, Option<Tab>) {
        let (error, a) = p.merge(parameters, error, q);
        (error, Some(a))
    }

    fn is_vide(prod: &Tab, x: Trans) -> bool {
        prod.read(x) == ZERO_I
    }

    fn string_of_pro(parameters: &Parameters, error: Errors, m: &Tab, x: Trans) -> (Errors, String) {
        let interv: Intervalle = m.read(x);
        string_of_intervalle(parameters, error, &interv)
    }

    fn interval_of_pro(
        _parameters: &Parameters,
        error: Errors,
        m: &Tab,
        x: Trans,
    ) -> (Errors, Option<(FFraction, FFraction)>) {
        let interv = m.read(x);
        (error, Some((interv.inf, interv.sup)))
    }

    fn is_infinite(m: &Tab, x: Trans) -> bool {
        m.read(x).sup == FFraction::Infinity
    }

    fn union(parameters: &Parameters, error: Errors, p: &Tab, q: &Tab) -> (Errors, Tab) {
        p.union(parameters, error, q)
    }

    fn widen(parameters: &Parameters, error: Errors, p: &Tab, q: &Tab) -> (Errors, (Tab, bool)) {
        let (error, i) = p.wide_place(parameters, error, q);
        bin_incr(error, p, i)
    }

    fn union_incr(parameters: &Parameters, error: Errors, p: &Tab, q: &Tab) -> (Errors, (Tab, bool)) {
        let (error, i) = p.union_place(parameters, error, q);
        bin_incr(error, p, i)
    }

    fn push(_parameters: &Parameters, error: Errors, m: &Tab, x: Trans, f: Fraction) -> (Errors, Tab) {
        let _ = m.push(x, f);
        (error, m.clone())
    }

    fn abstract_away(parameters: &Parameters, error: Errors, m: &Tab, l: &[Trans]) -> (Errors, Tab) {
        m.abstract_away(parameters, error, l)
    }
}
