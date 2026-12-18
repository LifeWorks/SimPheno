//! Port of numerical_domains/intervalles.ml: intervals of extended
//! fractions, the widening threshold `wide_max` (a global reference in
//! OCaml) and `Intervalle_vide`.
//!
//! Not ported (unreachable from KaSa): `trans_convexe`, `sub_convexe`,
//! the array operations (`union_convexe`, `wide_union_convexe`,
//! `wide_en_place`, `inter_convexe`), `combinaison_lineaire_convexe`,
//! `contient_zero`.

use crate::fraction::{cell_int, ffinf, ffmax, ffmin, ffplus, floor_int, Fraction, FFraction, ZERO};
use kappa_params::exception::{raise, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use std::cell::Cell;

const FILE: &str = "core/KaSa_rep/abstract_domains/numerical_domains/intervalles.ml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Intervalle {
    pub inf: FFraction,
    pub sup: FFraction,
}

/// `Printexc.to_string Intervalle_vide`
pub const INTERVALLE_VIDE: &str = "Kappa_numerical_domains.Intervalles.Intervalle_vide";

pub fn intervalle_vide() -> Exn {
    Exn::Other(INTERVALLE_VIDE.to_string())
}

pub fn is_intervalle_vide(e: &Exn) -> bool {
    matches!(e, Exn::Other(s) if s == INTERVALLE_VIDE)
}

thread_local! {
    static WIDE_MAX: Cell<Fraction> = const { Cell::new(Fraction { num: 2, den: 1 }) };
}

pub fn get_wide_max() -> Fraction {
    WIDE_MAX.with(|w| w.get())
}

pub fn set_wide_max(f: Fraction) {
    WIDE_MAX.with(|w| w.set(f))
}

pub const ZERO_I: Intervalle = Intervalle { inf: FFraction::Frac(ZERO), sup: FFraction::Frac(ZERO) };

pub fn union(i1: Intervalle, i2: Intervalle) -> Intervalle {
    // record fields are evaluated right to left (both may raise Exit)
    let sup = ffmax(i1.sup, i2.sup);
    let inf = ffmin(i1.inf, i2.inf);
    Intervalle { inf, sup }
}

pub fn cap_inter(i1: Intervalle, i2: Intervalle) -> Intervalle {
    let sup = ffmin(i1.sup, i2.sup);
    let inf = ffmax(i1.inf, i2.inf);
    let is = Intervalle { inf, sup };
    if ffinf(is.sup, is.inf) {
        raise(intervalle_vide())
    } else {
        is
    }
}

pub fn iiplus(i1: Intervalle, alpha: Fraction, i2: Intervalle) -> Intervalle {
    if alpha.num == 0 {
        i1
    } else if alpha.num < 0 {
        let sup = ffplus(i1.sup, alpha, i2.inf);
        let inf = ffplus(i1.inf, alpha, i2.sup);
        Intervalle { inf, sup }
    } else {
        let sup = ffplus(i1.sup, alpha, i2.sup);
        let inf = ffplus(i1.inf, alpha, i2.inf);
        Intervalle { inf, sup }
    }
}

pub fn string_of_intervalle(parameters: &Parameters, error: Errors, i: &Intervalle) -> (Errors, String) {
    let s = kappa_params::remanent_parameters::get_symbols(parameters);
    let (error, inf_string) = match i.inf {
        FFraction::Infinity | FFraction::Unknown => {
            warn(parameters, error, (FILE, 200), "", Exn::Exit, "BUG".to_string())
        }
        FFraction::Frac(_) => (error, format!("{}{}", s.open_int_interval_inclusive, cell_int(i.inf))),
        FFraction::Minfinity => (error, format!("{}{}", s.open_int_interval_infinity, s.minus_infinity)),
    };
    let (error, sup_string) = match i.sup {
        FFraction::Minfinity | FFraction::Unknown => {
            warn(parameters, error, (FILE, 212), "", Exn::Exit, "BUG".to_string())
        }
        FFraction::Frac(_) => (error, format!("{}{}", floor_int(i.sup), s.close_int_interval_inclusive)),
        FFraction::Infinity => (error, format!("{}{}", s.plus_infinity, s.close_int_interval_infinity)),
    };
    (error, format!("{}{}{}", inf_string, s.int_interval_separator, sup_string))
}
