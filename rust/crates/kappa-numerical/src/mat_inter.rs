//! Port of numerical_domains/mat_inter.ml: the signature of the counters
//! numerical domains ([`MatInter`]) and `Mat_int` = affine equalities
//! (`Matrices.Matrice`) x intervals (`Intertab.Tabinter`).
//!
//! Fixed upstream bugs (UPSTREAM_BUGS.md): UB-117 (`Matrice::merge`,
//! matrices.rs) and UB-119 (the first phase of `solve_inf` scans the rows
//! of `posm` and puts a negative row in the negative list only).
//!
//! Faithfulness points (all reproduced):
//! * `solve_inf` mutates the intervals of its argument in place, and `push`,
//!   `merge`, `widen`, `union_incr` share / update the tables of their first
//!   argument, as the OCaml records of mutable tables do;
//! * the first phase of `solve_inf` swallows every exception of a line
//!   (`try ... with _ -> ()` in `vide`) and resets the error log before
//!   each line (its row scan: UB-119, above);
//! * `reduit` searches its pivot from `deb` and pivots the copy `m`
//!   while swapping lines of `nm`; `reduce_pivot` drops every coefficient
//!   (`p x Affine_cst > 0` never holds) but still reads the interval of
//!   the pivot (which records it);
//! * the `nb_inf` / `nb_minf` counters are never incremented (same test).

use crate::counters_domain_type::ComparisonOp;
use crate::fraction::{fdiv, ffdiv, ffois, ffplus, fmoins, frac, FFraction, Fraction};
use crate::intertab::Tab;
use crate::intervalles::{cap_inter, iiplus, is_intervalle_vide, string_of_intervalle, Intervalle};
use crate::matrices::{MatInner, Matrice};
use crate::occu1::{p, Trans};
use crate::stbl::STbl;
use crate::working_list_imperative::WorkingList;
use kappa_params::exception::{catch, raise, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::get_empty_hashtbl_size;
use kappa_params::remanent_parameters_sig::Parameters;
use ocaml_compat::int63;
use std::cmp::Ordering;

const FILE: &str = "core/KaSa_rep/abstract_domains/numerical_domains/mat_inter.ml";

/// `Mat_inter.Mat_inter` (with `type var = Occu1.trans`)
pub trait MatInter {
    type Prod: Clone;
    const ADDZERO: bool;
    fn list_var(parameters: &Parameters, prod: &Self::Prod) -> Vec<Trans>;
    fn solve_inf(parameters: &Parameters, error: Errors, prod: &Self::Prod, l: &[Trans]) -> (Errors, Option<Self::Prod>);
    fn create(parameters: &Parameters, n: i64) -> Self::Prod;
    fn plonge(parameters: &Parameters, error: Errors, prod: &Self::Prod, l: &[Trans]) -> (Errors, Self::Prod);
    fn copy(parameters: &Parameters, error: Errors, prod: &Self::Prod) -> (Errors, Self::Prod);
    fn guard(
        parameters: &Parameters,
        error: Errors,
        prod: &Self::Prod,
        l: &[(Trans, ComparisonOp, i64)],
    ) -> (Errors, Option<Self::Prod>);
    fn solve_all(parameters: &Parameters, error: Errors, prod: &Self::Prod) -> (Errors, Option<Self::Prod>);
    fn compt_of_var_list(parameters: &Parameters, error: Errors, l: &[Trans]) -> (Errors, Self::Prod);
    fn affiche_mat(parameters: &Parameters, error: Errors, prod: &Self::Prod) -> Errors;
    fn merge(parameters: &Parameters, error: Errors, p: &Self::Prod, q: &Self::Prod) -> (Errors, Option<Self::Prod>);
    fn is_vide(prod: &Self::Prod, x: Trans) -> bool;
    fn string_of_pro(parameters: &Parameters, error: Errors, prod: &Self::Prod, x: Trans) -> (Errors, String);
    fn interval_of_pro(
        parameters: &Parameters,
        error: Errors,
        prod: &Self::Prod,
        x: Trans,
    ) -> (Errors, Option<(FFraction, FFraction)>);
    fn is_infinite(prod: &Self::Prod, x: Trans) -> bool;
    fn union(parameters: &Parameters, error: Errors, p: &Self::Prod, q: &Self::Prod) -> (Errors, Self::Prod);
    fn widen(parameters: &Parameters, error: Errors, p: &Self::Prod, q: &Self::Prod) -> (Errors, (Self::Prod, bool));
    fn union_incr(parameters: &Parameters, error: Errors, p: &Self::Prod, q: &Self::Prod) -> (Errors, (Self::Prod, bool));
    fn push(parameters: &Parameters, error: Errors, prod: &Self::Prod, x: Trans, f: Fraction) -> (Errors, Self::Prod);
    fn abstract_away(parameters: &Parameters, error: Errors, prod: &Self::Prod, l: &[Trans]) -> (Errors, Self::Prod);
}

/// the interval of a counter test (`guard`)
pub fn guard_interval(cmp: ComparisonOp, i: i64) -> Intervalle {
    use FFraction::*;
    match cmp {
        ComparisonOp::Eq => Intervalle { inf: Frac(frac(i, 1)), sup: Frac(frac(i, 1)) },
        ComparisonOp::Gt => Intervalle { inf: Frac(frac(int63::add(i, 1), 1)), sup: Infinity },
        ComparisonOp::Gteq => Intervalle { inf: Frac(frac(i, 1)), sup: Infinity },
        ComparisonOp::Lt => Intervalle { inf: Minfinity, sup: Frac(frac(int63::sub(i, 1), 1)) },
        ComparisonOp::Lteq => Intervalle { sup: Frac(frac(i, 1)), inf: Minfinity },
    }
}

/// `Mat_int.prod`
#[derive(Debug, Clone)]
pub struct MatProd {
    pub mat: Matrice,
    pub i: Tab,
}

/// `Mat_inter.Mat_int`
pub struct MatInt;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Upper,
    Lower,
}

fn ocmp(a: i64) -> i64 {
    match a.cmp(&0) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

fn neg_frac(f: Fraction) -> Fraction {
    frac(int63::neg(f.num), f.den)
}

const F_ZERO: Fraction = Fraction { num: 0, den: 1 };
const F_ONE: Fraction = Fraction { num: 1, den: 1 };
const I_ZERO: Intervalle = Intervalle { inf: FFraction::Frac(F_ZERO), sup: FFraction::Frac(F_ZERO) };

fn is_infinite(prod: &MatProd, x: Trans) -> bool {
    prod.i.read(x).sup == FFraction::Infinity
}

fn is_minfinite(prod: &MatProd, x: Trans) -> bool {
    prod.i.read(x).inf == FFraction::Minfinity
}

fn is_both_infinite(prod: &MatProd, x: Trans) -> bool {
    is_infinite(prod, x) && is_minfinite(prod, x)
}

fn is_either_infinite(prod: &MatProd, x: Trans) -> bool {
    is_infinite(prod, x) || is_minfinite(prod, x)
}

fn reduce_lower(inter: &Tab, t: Trans, b: FFraction) {
    let v = cap_inter(inter.read(t), Intervalle { inf: b, sup: FFraction::Infinity });
    inter.set(t, v)
}

fn reduce_upper(inter: &Tab, t: Trans, b: FFraction) {
    let v = cap_inter(inter.read(t), Intervalle { inf: FFraction::Minfinity, sup: b });
    inter.set(t, v)
}

/// the per-line propagation of the first phase of `solve_inf` (a line `k`
/// of `posm`); raises as OCaml (the caller catches everything)
fn propagate_line(parameters: &Parameters, error: Errors, posm: &MatInner, inter: &Tab, k: i64) -> Errors {
    use FFraction::*;
    let (list, _) = posm.get_line(k);
    // check_double_infinity
    let (error, (blocked_minus_infinity, blocked_plus_infinity)) = {
        let mut error = error;
        let (mut hs_minus, mut hs_plus, mut hsu_plus, mut hsu_minus) = (false, false, false, false);
        let mut result = None;
        for t in &list {
            if *t == Trans::AffineCst {
                continue;
            }
            let delta = posm.read_val(k, t);
            match ocmp(delta.num) {
                0 => continue,
                -1 => {
                    let (e, new_plus) = match inter.read(*t).inf {
                        Minfinity => (error, true),
                        Frac(_) => (error, false),
                        Infinity | Unknown => warn(parameters, error, (FILE, 386), "", Exn::Exit, false),
                    };
                    error = e;
                    let (e, new_minus) = match inter.read(*t).sup {
                        Infinity => (error, true),
                        Frac(_) => (error, false),
                        Minfinity | Unknown => warn(parameters, error, (FILE, 393), "", Exn::Exit, false),
                    };
                    error = e;
                    hsu_plus = hsu_plus || (new_plus && hs_minus);
                    hsu_minus = hsu_minus || (new_minus && hs_plus);
                    hs_plus = hs_plus || new_plus;
                    hs_minus = hs_minus || new_minus;
                }
                _ => {
                    let (e, new_minus) = match inter.read(*t).inf {
                        Minfinity => (error, true),
                        Frac(_) => (error, false),
                        Infinity | Unknown => warn(parameters, error, (FILE, 425), "", Exn::Exit, false),
                    };
                    error = e;
                    let (e, new_plus) = match inter.read(*t).sup {
                        Infinity => (error, true),
                        Frac(_) => (error, false),
                        Minfinity | Unknown => warn(parameters, error, (FILE, 432), "", Exn::Exit, false),
                    };
                    error = e;
                    hsu_plus = hsu_plus || (new_plus && hs_minus);
                    hsu_minus = hsu_minus || (new_minus && hs_plus);
                    hs_plus = hs_plus || new_plus;
                    hs_minus = hs_minus || new_minus;
                }
            }
            if hsu_minus && hsu_plus {
                result = Some((true, true));
                break;
            }
        }
        (error, result.unwrap_or((hsu_minus, hsu_plus)))
    };
    // vide / vide2 / vide_waiting
    fn vide2(
        posm: &MatInner,
        inter: &Tab,
        k: i64,
        side: Side,
        t: (Trans, Side),
        t_delta: Fraction,
        q: &[Trans],
        mut somme: FFraction,
    ) {
        for head in q {
            let delta = posm.read_val(k, head);
            match (ocmp(delta.num), side) {
                (0, _) => {}
                (-1, Side::Lower) | (1, Side::Upper) => {
                    somme = ffplus(somme, neg_frac(delta), inter.read(*head).inf);
                }
                (1, Side::Lower) | (-1, Side::Upper) => {
                    somme = ffplus(somme, neg_frac(delta), inter.read(*head).sup);
                }
                _ => return,
            }
        }
        let (t, side_t) = t;
        let new_bound = ffdiv(somme, Frac(t_delta));
        match side_t {
            Side::Lower => reduce_lower(inter, t, new_bound),
            Side::Upper => reduce_upper(inter, t, new_bound),
        }
    }
    let vide = |side: Side, list: &[Trans]| {
        let mut somme = Frac(F_ZERO);
        let mut waiting: Vec<(Fraction, FFraction, Trans, Side)> = Vec::new();
        let mut idx = 0;
        while idx < list.len() {
            let t = list[idx];
            let q = &list[idx + 1..];
            idx += 1;
            if t == Trans::AffineCst {
                somme = ffplus(somme, frac(-1, 1), Frac(posm.read_val(k, &Trans::AffineCst)));
                continue;
            }
            let delta = posm.read_val(k, &t);
            match (ocmp(delta.num), side) {
                (0, _) => continue,
                (-1, Side::Lower) | (1, Side::Upper) => match inter.read(t).inf {
                    Minfinity => {
                        vide2(posm, inter, k, side, (t, Side::Upper), delta, q, somme);
                        match inter.read(t).inf {
                            Frac(f) => {
                                somme = ffplus(somme, neg_frac(delta), Frac(f));
                            }
                            _ => return,
                        }
                    }
                    Frac(f) => {
                        somme = ffplus(somme, neg_frac(delta), Frac(f));
                        waiting.insert(0, (delta, Frac(f), t, Side::Upper));
                    }
                    Infinity | Unknown => return,
                },
                (1, Side::Lower) | (-1, Side::Upper) => match inter.read(t).sup {
                    Infinity => {
                        vide2(posm, inter, k, side, (t, Side::Lower), delta, q, somme);
                        match inter.read(t).sup {
                            Frac(f) => {
                                somme = ffplus(somme, neg_frac(delta), Frac(f));
                            }
                            _ => return,
                        }
                    }
                    Frac(f) => {
                        somme = ffplus(somme, neg_frac(delta), Frac(f));
                        waiting.insert(0, (delta, Frac(f), t, Side::Lower));
                    }
                    Minfinity | Unknown => return,
                },
                _ => return,
            }
        }
        // vide_waiting
        for (delta, f, t, side) in waiting {
            let s = ffplus(somme, delta, f);
            let s = ffdiv(s, Frac(delta));
            match side {
                Side::Lower => reduce_lower(inter, t, s),
                Side::Upper => reduce_upper(inter, t, s),
            }
        }
    };
    if !blocked_minus_infinity {
        vide(Side::Lower, &list);
    }
    if !blocked_plus_infinity {
        vide(Side::Upper, &list);
    }
    error
}

/// `solve_inf` (the inner one, before the fixpoint iteration of the
/// wrapper): raises `Intervalle_vide` (and whatever OCaml lets escape)
fn solve_inf_inner(parameters: &Parameters, error: Errors, prod: &MatProd, l: &[Trans]) -> Errors {
    let n = get_empty_hashtbl_size(parameters);
    let inter = &prod.i;
    let mut m = prod.mat.0.borrow().copy(parameters);
    let mut li: Vec<Trans> = l.iter().copied().filter(|x| is_either_infinite(prod, *x)).collect();
    let mut nli = 1usize;
    let mut error_ref = error;
    while nli != 0 {
        let l = li.clone();
        let mut posm = m.copy(parameters);
        let error = error_ref.clone();
        // aux_174
        for &j in &l {
            if !is_either_infinite(prod, j) {
                continue;
            }
            if is_both_infinite(prod, j) {
                continue;
            }
            let (mut lneg, mut lpos) = (Vec::new(), Vec::new());
            // UB-119: the rows of `posm` (OCaml bounded the scan by
            // `M.n_ligne m`), each negative row in `lneg` only (OCaml also
            // pushed it onto `lpos`, so the pivot row could be a negative
            // one and be eliminated against itself)
            let mut i = 1;
            while i <= posm.n_ligne() {
                let s = posm.read_val(i, &j).num;
                if s > 0 {
                    lpos.insert(0, i);
                } else if s < 0 {
                    lneg.insert(0, i);
                }
                i += 1;
            }
            let aux3 = |posm: &mut MatInner, i: i64, l: &[i64]| {
                for &t in l {
                    let kk = fmoins(F_ZERO, fdiv(posm.read_val(t, &j), posm.read_val(i, &j)));
                    posm.addligne(t, kk, i);
                }
            };
            if is_infinite(prod, j) {
                if let Some(&posref) = lpos.first() {
                    aux3(&mut posm, posref, &lneg);
                }
            } else if let Some(&posref) = lneg.first() {
                aux3(&mut posm, posref, &lpos);
            }
        }
        // lprob
        let lprob: Vec<Trans> = l
            .iter()
            .copied()
            .filter(|&j| {
                let mut q = posm.n_ligne();
                loop {
                    if posm.read_val(q, &j).num < 0 && is_infinite(prod, j) {
                        return true;
                    } else if posm.read_val(q, &j).num > 0 && is_minfinite(prod, j) {
                        return true;
                    } else if q <= 2 {
                        return false;
                    }
                    q -= 1;
                }
            })
            .collect();
        for &j in &lprob {
            let size = posm.n_ligne();
            'exit: for i1 in 1..=size {
                for i2 in i1 + 1..=size {
                    let a = posm.read_val(i1, &j);
                    let b = posm.read_val(i2, &j);
                    if a == F_ZERO || b == F_ZERO {
                        continue;
                    }
                    let f = |x: Fraction, y: Fraction| fmoins(x, ffois(a, fdiv(y, b)));
                    if l.iter().all(|x| f(posm.read_val(i1, x), posm.read_val(i2, x)).num >= 0) {
                        posm.new_empty_ligne();
                        let size = posm.n_ligne();
                        posm.addligne(size, F_ONE, i1);
                        posm.addligne(size, ffois(frac(-1, 1), fdiv(a, b)), i2);
                        break 'exit;
                    } else {
                        let g = |x: Fraction, y: Fraction| fmoins(x, ffois(b, fdiv(y, a)));
                        if l.iter().all(|x| g(posm.read_val(i2, x), posm.read_val(i1, x)).num >= 0) {
                            posm.new_empty_ligne();
                            let size = posm.n_ligne();
                            posm.addligne(size, F_ONE, i2);
                            posm.addligne(size, ffois(frac(-1, 1), fdiv(a, b)), i1);
                            break 'exit;
                        }
                    }
                }
            }
        }
        let mut good_line: WorkingList<i64> = WorkingList::make(n);
        let mut visited_line: WorkingList<i64> = WorkingList::make(n);
        let nlines = posm.n_ligne();
        for i in 1..=nlines {
            // `let error, line = M.get_line parameters error posm i in
            //  error_ref := error`: the log is reset to the one of the
            //  start of the round
            error_ref = error.clone();
            // the coefficients are scanned for `p j Affine_cst > 0`, which
            // never holds: the line is always queued
            if !visited_line.member(&i) {
                visited_line.push(i);
                good_line.push(i);
            }
            // vide ()
            while let Some(k) = good_line.pop() {
                let e = error_ref.clone();
                match catch(|| propagate_line(parameters, e, &posm, inter, k)) {
                    Ok(e) => error_ref = e,
                    Err(_) => break,
                }
            }
        }
        let before = li.len();
        li = l.iter().copied().filter(|x| is_infinite(prod, *x)).collect();
        nli = before - li.len();
    }
    // second phase
    let transcribe_constraint = |k: i64| -> (Vec<Trans>, STbl<Trans, Fraction>, Intervalle) {
        let (k, c) = m.get_line(k);
        let mut start = 0;
        while start < k.len() && k[start] == Trans::AffineCst {
            start += 1;
        }
        let k = k[start..].to_vec();
        let mut nl = STbl::create();
        for x in &k {
            nl.add(*x, c.find(x).copied().unwrap_or(F_ZERO));
        }
        let a = match c.find(&Trans::AffineCst) {
            Some(a) => FFraction::Frac(neg_frac(*a)),
            None => FFraction::Frac(F_ZERO),
        };
        (k, nl, Intervalle { inf: a, sup: a })
    };
    let mut nm = MatInner::make(parameters);
    let mut aff: STbl<i64, Intervalle> = STbl::create();
    for l in 1..=m.n_ligne() {
        let (k, c, b) = transcribe_constraint(l);
        nm.new_copy_ligne(k, &c);
        let nn = nm.n_ligne();
        aff.remove(&nn);
        aff.add(nn, b);
    }
    let simplify_pivot = |nm: &MatInner, aff: &STbl<i64, Intervalle>, ligne: i64| {
        let b = aff.find(&ligne).copied().unwrap_or(I_ZERO);
        let (k, c) = nm.get_line(ligne);
        if let Some((t, q)) = k.split_first() {
            let mut sol = b;
            for t in q {
                let delta = c.find(t).copied().unwrap_or(F_ZERO);
                let sup = ffplus(
                    sol.sup,
                    neg_frac(delta),
                    if delta.num < 0 { inter.read(*t).sup } else { inter.read(*t).inf },
                );
                let inf = ffplus(
                    sol.inf,
                    neg_frac(delta),
                    if delta.num < 0 { inter.read(*t).inf } else { inter.read(*t).sup },
                );
                sol = Intervalle { inf, sup };
            }
            let rep = sol;
            let i = Intervalle {
                inf: match rep.inf {
                    FFraction::Frac(a) => FFraction::Frac(a),
                    _ => FFraction::Minfinity,
                },
                sup: match rep.sup {
                    FFraction::Frac(a) => FFraction::Frac(a),
                    _ => FFraction::Infinity,
                },
            };
            let delta = c.find(t).copied().unwrap_or(F_ZERO);
            if delta.num > 0 {
                let bound = Intervalle {
                    inf: ffdiv(i.inf, FFraction::Frac(delta)),
                    sup: ffdiv(i.sup, FFraction::Frac(delta)),
                };
                let new_i = cap_inter(inter.read(*t), bound);
                inter.set(*t, new_i);
            } else if delta.num < 0 {
                let bound = Intervalle {
                    inf: ffdiv(i.sup, FFraction::Frac(delta)),
                    sup: ffdiv(i.inf, FFraction::Frac(delta)),
                };
                let new_i = cap_inter(inter.read(*t), bound);
                inter.set(*t, new_i);
            }
        }
    };
    let warn_zero = |error_ref: &mut Errors, line: i64| -> Intervalle {
        let (e, a) = warn(parameters, error_ref.clone(), (FILE, line), "", Exn::Exit, I_ZERO);
        *error_ref = e;
        a
    };
    let reduit = |m: &mut MatInner, nm: &mut MatInner, aff: &mut STbl<i64, Intervalle>, error_ref: &mut Errors, deb: i64, fin: i64| {
        let mut k = deb;
        loop {
            if k > fin {
                nm.del_last_ligne();
                return;
            }
            let (mut new_ligne, mut wei) = (-1, Trans::AffineCst);
            for l in deb..=fin {
                if let Ok(cur) = m.pivot_r(l) {
                    if p(&cur, &wei) < 0 || wei == Trans::AffineCst {
                        new_ligne = l;
                        wei = cur;
                    }
                }
            }
            if wei == Trans::AffineCst {
                nm.del_last_ligne();
                return;
            }
            let col = m.pivot(new_ligne);
            nm.swap(k, new_ligne);
            let tmp = match aff.find(&k).copied() {
                Some(a) => a,
                None => warn_zero(error_ref, 930),
            };
            aff.remove(&k);
            let v = match aff.find(&new_ligne).copied() {
                Some(a) => a,
                None => warn_zero(error_ref, 946),
            };
            aff.add(k, v);
            aff.remove(&new_ligne);
            aff.add(new_ligne, tmp);
            let v = m.read_val(k, &col);
            nm.mulligne(k, fdiv(F_ONE, v));
            {
                let tmp = match aff.find(&k).copied() {
                    Some(a) => a,
                    None => warn_zero(error_ref, 966),
                };
                aff.remove(&k);
                let alpha = fdiv(F_ONE, nm.read_val(k, &col));
                aff.add(k, iiplus(I_ZERO, alpha, tmp));
            }
            for i in deb..=fin {
                if i != k {
                    let alpha = ffois(frac(-1, 1), m.read_val(i, &col));
                    m.addligne(i, alpha, k);
                    let tmp = match aff.find(&i).copied() {
                        Some(a) => a,
                        None => raise(Exn::NotFound),
                    };
                    aff.remove(&i);
                    let ak = match aff.find(&k).copied() {
                        Some(a) => a,
                        None => warn_zero(error_ref, 1001),
                    };
                    aff.add(i, iiplus(tmp, alpha, ak));
                }
            }
            k += 1;
        }
    };
    let reduce_pivot = |nm: &mut MatInner, aff: &mut STbl<i64, Intervalle>, error_ref: &mut Errors, ligne: i64| {
        let b = match aff.find(&ligne).copied() {
            Some(a) => a,
            None => warn_zero(error_ref, 1023),
        };
        let (k, _c) = nm.get_line(ligne);
        if let Some((t, q)) = k.split_first() {
            // cop_line keeps the coefficients of `p x Affine_cst > 0`: none
            let c: STbl<Trans, Fraction> = STbl::create();
            let delta = F_ZERO;
            let read = inter.read(*t);
            let i = iiplus(b, neg_frac(delta), read);
            let nn = nm.n_ligne() + 1;
            aff.add(nn, i);
            nm.new_copy_ligne(q.to_vec(), &c);
        }
    };
    let mut deb = 1;
    let mut fin = nm.n_ligne();
    while deb < fin + 1 {
        for i in deb..=fin {
            simplify_pivot(&nm, &aff, i);
            reduce_pivot(&mut nm, &mut aff, &mut error_ref, i);
        }
        let n_l = nm.n_ligne();
        reduit(&mut m, &mut nm, &mut aff, &mut error_ref, fin + 1, n_l);
        deb = fin + 1;
        fin = nm.n_ligne();
    }
    let n_l = nm.n_ligne();
    for k in 1..=n_l {
        simplify_pivot(&nm, &aff, nm.n_ligne() + 1 - k);
    }
    error_ref
}

impl MatInter for MatInt {
    type Prod = MatProd;
    const ADDZERO: bool = true;

    fn list_var(parameters: &Parameters, prod: &MatProd) -> Vec<Trans> {
        let mut rep = WorkingList::make(get_empty_hashtbl_size(parameters));
        for x in prod.mat.get_all_key() {
            rep.push(x);
        }
        for x in prod.i.clef() {
            rep.push(x);
        }
        rep.list().into_iter().filter(|x| *x != Trans::AffineCst).collect()
    }

    fn solve_inf(parameters: &Parameters, error: Errors, mi: &MatProd, c: &[Trans]) -> (Errors, Option<MatProd>) {
        let error0 = error.clone();
        let r = catch(|| {
            let mut error = error;
            let mut k = 0;
            loop {
                if k > 5 {
                    return error;
                }
                let (e, tmp) = mi.i.copy(parameters, error);
                error = solve_inf_inner(parameters, e, mi, c);
                if tmp.equal(&mi.i) {
                    return error;
                }
                k += 1;
            }
        });
        match r {
            Ok(error) => (error, Some(mi.clone())),
            Err(e) if is_intervalle_vide(&e) => (error0, None),
            Err(e) => raise(e),
        }
    }

    fn create(parameters: &Parameters, n: i64) -> MatProd {
        MatProd { mat: Matrice::make(parameters), i: Tab::make(n) }
    }

    fn plonge(parameters: &Parameters, error: Errors, m: &MatProd, l: &[Trans]) -> (Errors, MatProd) {
        let mat = Matrice::new(m.mat.0.borrow().plonge(parameters, l));
        (error, MatProd { mat, i: m.i.clone() })
    }

    fn copy(parameters: &Parameters, error: Errors, m: &MatProd) -> (Errors, MatProd) {
        let mat = m.mat.copy(parameters);
        let (error, i) = m.i.copy(parameters, error);
        (error, MatProd { mat, i })
    }

    fn guard(
        parameters: &Parameters,
        error: Errors,
        p: &MatProd,
        l: &[(Trans, ComparisonOp, i64)],
    ) -> (Errors, Option<MatProd>) {
        let classe = p.mat.get_all_key();
        let m2 = p.mat.copy(parameters);
        let (error, i2) = p.i.copy(parameters, error);
        let r = catch(|| {
            for (j, cmp, i) in l {
                let b = guard_interval(*cmp, *i);
                let v = cap_inter(i2.read(*j), b);
                i2.set(*j, v);
            }
        });
        match r {
            Ok(()) => Self::solve_inf(parameters, error, &MatProd { mat: m2, i: i2 }, &classe),
            Err(e) if is_intervalle_vide(&e) => (error, None),
            Err(e) => raise(e),
        }
    }

    fn solve_all(parameters: &Parameters, error: Errors, m: &MatProd) -> (Errors, Option<MatProd>) {
        let l = Self::list_var(parameters, m);
        Self::solve_inf(parameters, error, m, &l)
    }

    fn compt_of_var_list(parameters: &Parameters, error: Errors, l: &[Trans]) -> (Errors, MatProd) {
        let mat = Matrice::new(MatInner::mat_of_var_list(parameters, l));
        let (error, i) = Tab::int_of_var_list(parameters, error, l);
        (error, MatProd { mat, i })
    }

    fn affiche_mat(parameters: &Parameters, error: Errors, x: &MatProd) -> Errors {
        let error = x.i.affiche(parameters, error);
        x.mat.0.borrow().affiche(parameters);
        error
    }

    fn merge(parameters: &Parameters, error: Errors, p: &MatProd, q: &MatProd) -> (Errors, Option<MatProd>) {
        let mat = Matrice::new(MatInner::merge(parameters, &p.mat.0.borrow(), &q.mat.0.borrow()));
        let (error, i) = p.i.merge(parameters, error, &q.i);
        (error, Some(MatProd { mat, i }))
    }

    fn is_vide(prod: &MatProd, x: Trans) -> bool {
        prod.i.read(x) == I_ZERO
    }

    fn string_of_pro(parameters: &Parameters, error: Errors, m: &MatProd, x: Trans) -> (Errors, String) {
        let interv = m.i.read(x);
        string_of_intervalle(parameters, error, &interv)
    }

    fn interval_of_pro(
        _parameters: &Parameters,
        error: Errors,
        m: &MatProd,
        x: Trans,
    ) -> (Errors, Option<(FFraction, FFraction)>) {
        let interv = m.i.read(x);
        (error, Some((interv.inf, interv.sup)))
    }

    fn is_infinite(m: &MatProd, x: Trans) -> bool {
        is_infinite(m, x)
    }

    fn union(parameters: &Parameters, error: Errors, p: &MatProd, q: &MatProd) -> (Errors, MatProd) {
        let mat = Matrice::new(MatInner::union(parameters, &p.mat.0.borrow(), &q.mat.0.borrow()));
        let (error, i) = p.i.union(parameters, error, &q.i);
        (error, MatProd { mat, i })
    }

    fn widen(parameters: &Parameters, error: Errors, p: &MatProd, q: &MatProd) -> (Errors, (MatProd, bool)) {
        let n = p.mat.n_ligne();
        let newm = Matrice::new(MatInner::union(parameters, &p.mat.0.borrow(), &q.mat.0.borrow()));
        let (error, i) = p.i.wide_place(parameters, error, &q.i);
        let changed = !(n == newm.n_ligne() && i.is_empty());
        (error, (MatProd { mat: newm, i: p.i.clone() }, changed))
    }

    fn union_incr(parameters: &Parameters, error: Errors, p: &MatProd, q: &MatProd) -> (Errors, (MatProd, bool)) {
        let n = p.mat.n_ligne();
        let newm = Matrice::new(MatInner::union(parameters, &p.mat.0.borrow(), &q.mat.0.borrow()));
        let (error, i) = p.i.union_place(parameters, error, &q.i);
        let changed = !(n == newm.n_ligne() && i.is_empty());
        (error, (MatProd { mat: newm, i: p.i.clone() }, changed))
    }

    fn push(parameters: &Parameters, error: Errors, m: &MatProd, x: Trans, f: Fraction) -> (Errors, MatProd) {
        let _ = m.i.push(x, f);
        m.mat.0.borrow_mut().push(parameters, x, f);
        (error, m.clone())
    }

    fn abstract_away(parameters: &Parameters, error: Errors, m: &MatProd, l: &[Trans]) -> (Errors, MatProd) {
        let mat = m.mat.abstract_away(parameters, l);
        let (error, i) = m.i.abstract_away(parameters, error, l);
        (error, MatProd { mat, i })
    }
}
