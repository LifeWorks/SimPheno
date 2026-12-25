//! Port of core/symmetries/affine_combinations.ml: rates as affine
//! combinations (with rational coefficients) of anonymised algebraic
//! expressions.
//!
//! The keys of `AnonamisedExprMap` are compared with OCaml's `compare`;
//! the map is only ever compared for equality and merged key by key, so
//! any total order consistent with structural equality gives the same
//! results: the keys are stored with a canonical byte encoding.

use crate::fractions::Fraction;
use kappa_ds::error::KResult;
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, UnAlgOp};
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::pattern::Id;
use std::collections::BTreeMap;

/// `(Pattern.id array list, int) Alg_expr.e`
pub type Expr = AlgExpr<Vec<Vec<Id>>, usize>;
type BExpr = BoolExpr<Vec<Vec<Id>>, usize>;

/// An anonymised expression (every location is `Loc.dummy`), ordered by
/// a canonical encoding.
#[derive(Debug, Clone)]
pub struct AnonExpr {
    key: std::rc::Rc<[u8]>,
    pub expr: std::rc::Rc<Annoted<Expr>>,
}

impl PartialEq for AnonExpr {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for AnonExpr {}
impl PartialOrd for AnonExpr {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for AnonExpr {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key.cmp(&other.key)
    }
}

fn enc_nbr(o: &mut Vec<u8>, n: &Nbr) {
    match n {
        Nbr::I(i) => {
            o.push(b'I');
            o.extend_from_slice(&i.to_le_bytes());
        }
        Nbr::I64(i) => {
            o.push(b'L');
            o.extend_from_slice(&i.to_le_bytes());
        }
        Nbr::F(f) => {
            // `compare`: nan = nan, 0. = -0.
            o.push(b'F');
            let x = if f.is_nan() {
                f64::NAN.to_bits()
            } else if *f == 0.0 {
                0
            } else {
                f.to_bits()
            };
            o.extend_from_slice(&x.to_le_bytes());
        }
    }
}

fn enc_usize(o: &mut Vec<u8>, i: usize) {
    o.extend_from_slice(&(i as u64).to_le_bytes());
}

fn enc_mix(o: &mut Vec<u8>, m: &[Vec<Id>]) {
    enc_usize(o, m.len());
    for a in m {
        enc_usize(o, a.len());
        for x in a {
            enc_usize(o, *x);
        }
    }
}

fn enc(o: &mut Vec<u8>, e: &Expr) {
    match e {
        AlgExpr::BinAlgOp(op, a, b) => {
            o.push(0);
            o.push(*op as u8);
            enc(o, &a.0);
            enc(o, &b.0);
        }
        AlgExpr::UnAlgOp(op, a) => {
            o.push(1);
            o.push(*op as u8);
            enc(o, &a.0);
        }
        AlgExpr::StateAlgOp(op) => {
            o.push(2);
            o.push(*op as u8);
        }
        AlgExpr::AlgVar(i) => {
            o.push(3);
            enc_usize(o, *i);
        }
        AlgExpr::KappaInstance(m) => {
            o.push(4);
            enc_mix(o, m);
        }
        AlgExpr::TokenId(i) => {
            o.push(5);
            enc_usize(o, *i);
        }
        AlgExpr::Const(n) => {
            o.push(6);
            enc_nbr(o, n);
        }
        AlgExpr::If(c, a, b) => {
            o.push(7);
            enc_bool(o, &c.0);
            enc(o, &a.0);
            enc(o, &b.0);
        }
        AlgExpr::DiffToken(a, i) => {
            o.push(8);
            enc(o, &a.0);
            enc_usize(o, *i);
        }
        AlgExpr::DiffKappaInstance(a, m) => {
            o.push(9);
            enc(o, &a.0);
            enc_mix(o, m);
        }
    }
}

fn enc_bool(o: &mut Vec<u8>, b: &BExpr) {
    match b {
        BoolExpr::True => o.push(0),
        BoolExpr::False => o.push(1),
        BoolExpr::BinBoolOp(op, a, c) => {
            o.push(2);
            o.push(*op as u8);
            enc_bool(o, &a.0);
            enc_bool(o, &c.0);
        }
        BoolExpr::UnBoolOp(_, a) => {
            o.push(3);
            enc_bool(o, &a.0);
        }
        BoolExpr::CompareOp(op, a, c) => {
            o.push(4);
            o.push(*op as u8);
            enc(o, &a.0);
            enc(o, &c.0);
        }
    }
}

fn dummy<T>(x: T) -> Annoted<T> {
    (x, Loc::dummy())
}

/// `anonamise expr`
pub fn anonamise(expr: &Annoted<Expr>) -> Annoted<Expr> {
    dummy(match &expr.0 {
        AlgExpr::BinAlgOp(op, e1, e2) => AlgExpr::BinAlgOp(*op, Box::new(anonamise(e1)), Box::new(anonamise(e2))),
        AlgExpr::UnAlgOp(op, e) => AlgExpr::UnAlgOp(*op, Box::new(anonamise(e))),
        e @ (AlgExpr::StateAlgOp(_)
        | AlgExpr::AlgVar(_)
        | AlgExpr::KappaInstance(_)
        | AlgExpr::TokenId(_)
        | AlgExpr::Const(_)) => e.clone(),
        AlgExpr::If(b, e1, e2) => {
            AlgExpr::If(Box::new(anonamise_bool(b)), Box::new(anonamise(e1)), Box::new(anonamise(e2)))
        }
        AlgExpr::DiffToken(e, id) => AlgExpr::DiffToken(Box::new(anonamise(e)), *id),
        AlgExpr::DiffKappaInstance(e, id) => AlgExpr::DiffKappaInstance(Box::new(anonamise(e)), id.clone()),
    })
}

/// `anonamise_bool`
pub fn anonamise_bool(b: &Annoted<BExpr>) -> Annoted<BExpr> {
    dummy(match &b.0 {
        e @ (BoolExpr::True | BoolExpr::False) => e.clone(),
        BoolExpr::BinBoolOp(op, b1, b2) => {
            BoolExpr::BinBoolOp(*op, Box::new(anonamise_bool(b1)), Box::new(anonamise_bool(b2)))
        }
        BoolExpr::UnBoolOp(op, b1) => BoolExpr::UnBoolOp(*op, Box::new(anonamise_bool(b1))),
        BoolExpr::CompareOp(op, e1, e2) => BoolExpr::CompareOp(*op, Box::new(anonamise(e1)), Box::new(anonamise(e2))),
    })
}

fn key_of(expr: &Annoted<Expr>) -> AnonExpr {
    let mut key = Vec::new();
    enc(&mut key, &expr.0);
    AnonExpr { key: key.into(), expr: std::rc::Rc::new(expr.clone()) }
}

/// `AnonamisedExprMap`
pub type AnonamisedExprMap<T> = BTreeMap<AnonExpr, T>;

/// `aff_combination`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffCombination {
    pub linear: AnonamisedExprMap<Fraction>,
    pub affine: Fraction,
}

/// `of_int i`
pub fn of_int(i: i64) -> KResult<AffCombination> {
    Ok(AffCombination { linear: BTreeMap::new(), affine: Fraction::of_int(i)? })
}

fn apply_1(op: &dyn Fn(Fraction) -> KResult<Fraction>, aff1: &AffCombination) -> KResult<AffCombination> {
    let affine = op(aff1.affine)?;
    let mut linear = BTreeMap::new();
    for (k, a) in &aff1.linear {
        let result = op(*a)?;
        if !result.is_zero() {
            linear.insert(k.clone(), op(*a)?);
        }
    }
    Ok(AffCombination { linear, affine })
}

/// `apply_2 op aff1 aff2`. A key that only `aff2` has gets `op 0 a`
/// (dropped when zero), as a key in both gets `op a b`. UB-135 (fixed):
/// OCaml kept `aff2`'s coefficient as is, so `minus` added what it should
/// subtract.
fn apply_2(
    op: &dyn Fn(Fraction, Fraction) -> KResult<Fraction>,
    aff1: &AffCombination,
    aff2: &AffCombination,
) -> KResult<AffCombination> {
    let affine = op(aff1.affine, aff2.affine)?;
    // monadic_fold2 over the union of the keys, in increasing order
    let mut linear = aff1.linear.clone();
    let mut keys: Vec<&AnonExpr> = aff1.linear.keys().chain(aff2.linear.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        match (aff1.linear.get(k), aff2.linear.get(k)) {
            (Some(a), Some(b)) => {
                let rep = op(*a, *b)?;
                if rep.is_zero() {
                    linear.remove(k);
                } else {
                    linear.insert(k.clone(), rep);
                }
            }
            (Some(_), None) => {}
            (None, Some(a)) => {
                let rep = op(Fraction::ZERO, *a)?;
                if !rep.is_zero() {
                    linear.insert(k.clone(), rep);
                }
            }
            (None, None) => {}
        }
    }
    Ok(AffCombination { linear, affine })
}

/// `sum`
pub fn sum(aff1: &AffCombination, aff2: &AffCombination) -> KResult<AffCombination> {
    apply_2(&|a, b| a.add(b), aff1, aff2)
}

/// `minus` (UB-135: fixed in `apply_2`)
pub fn minus(aff1: &AffCombination, aff2: &AffCombination) -> KResult<AffCombination> {
    apply_2(&|a, b| a.sub(b), aff1, aff2)
}

/// `mul_scal i aff`
pub fn mul_scal(i: i64, aff: &AffCombination) -> KResult<AffCombination> {
    let f = Fraction::of_int(i)?;
    apply_1(&|x| f.mult(x), aff)
}

/// `div_scal aff i`
pub fn div_scal(aff: &AffCombination, i: i64) -> KResult<Option<AffCombination>> {
    let f = Fraction::of_int(i)?;
    match f.inv() {
        None => Ok(None),
        Some(f_inv) => apply_1(&|x| f_inv.mult(x), aff).map(Some),
    }
}

/// `necessarily_equal (div_scal a ka) (div_scal b kb)` (both `Some`),
/// computed without building the two combinations
pub fn scaled_equal(a: &AffCombination, ka: i64, b: &AffCombination, kb: i64) -> KResult<bool> {
    let (Some(ia), Some(ib)) = (Fraction::of_int(ka)?.inv(), Fraction::of_int(kb)?.inv()) else { return Ok(false) };
    if !ia.mult(a.affine)?.is_equal(ib.mult(b.affine)?) {
        return Ok(false);
    }
    fn scale(inv: Fraction, m: &AnonamisedExprMap<Fraction>) -> KResult<Vec<(&AnonExpr, Fraction)>> {
        let mut v = Vec::with_capacity(m.len());
        for (k, c) in m {
            let r = inv.mult(*c)?;
            if !r.is_zero() {
                v.push((k, r));
            }
        }
        Ok(v)
    }
    if a.linear.len() == b.linear.len() && a.linear.keys().zip(b.linear.keys()).all(|(x, y)| x == y) {
        // the common case: same terms
        for ((_, ca), (_, cb)) in a.linear.iter().zip(b.linear.iter()) {
            let ra = ia.mult(*ca)?;
            let rb = ib.mult(*cb)?;
            if ra.is_zero() != rb.is_zero() || (!ra.is_zero() && !ra.is_equal(rb)) {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    Ok(scale(ia, &a.linear)? == scale(ib, &b.linear)?)
}

/// `necessarily_equal`
pub fn necessarily_equal(aff1: &AffCombination, aff2: &AffCombination) -> bool {
    aff1.affine.is_equal(aff2.affine) && aff1.linear == aff2.linear
}

/// `is_int nbr`
pub fn is_int(nbr: &Nbr) -> bool {
    match nbr {
        Nbr::I(_) => true,
        Nbr::F(f) => (nbr.to_int() as f64) == *f,
        Nbr::I64(i) => nbr.to_int() == *i,
    }
}

/// `atom expr`
fn atom(expr: &Annoted<Expr>) -> AffCombination {
    let mut linear = BTreeMap::new();
    linear.insert(key_of(expr), Fraction::one());
    AffCombination { linear, affine: Fraction::ZERO }
}

/// `linearise expr`
pub fn linearise(expr: &Annoted<Expr>) -> KResult<AffCombination> {
    fn int_const(e: &Annoted<Expr>) -> Option<i64> {
        match &e.0 {
            AlgExpr::Const(n) if is_int(n) => Some(n.to_int()),
            _ => None,
        }
    }
    fn aux(expr: &Annoted<Expr>) -> KResult<AffCombination> {
        match &expr.0 {
            AlgExpr::BinAlgOp(BinAlgOp::Sum, e1, e2) => {
                // OCaml evaluates the arguments of `sum (aux e1) (aux e2)`
                // right to left
                let b = aux(e2)?;
                let a = aux(e1)?;
                sum(&a, &b)
            }
            AlgExpr::BinAlgOp(BinAlgOp::Minus, e1, e2) => {
                let b = aux(e2)?;
                let a = aux(e1)?;
                minus(&a, &b)
            }
            AlgExpr::BinAlgOp(BinAlgOp::Mult, e1, e2) if int_const(e1).is_some() => {
                let n = int_const(e1).unwrap_or(0);
                mul_scal(n, &aux(e2)?)
            }
            AlgExpr::BinAlgOp(BinAlgOp::Mult, e1, e2) if int_const(e2).is_some() => {
                let n = int_const(e2).unwrap_or(0);
                mul_scal(n, &aux(e1)?)
            }
            AlgExpr::BinAlgOp(BinAlgOp::Div, e1, e2) if int_const(e2).is_some() => {
                let n = int_const(e2).unwrap_or(0);
                Ok(match div_scal(&aux(e1)?, n)? {
                    None => atom(expr),
                    Some(a) => a,
                })
            }
            AlgExpr::UnAlgOp(UnAlgOp::UMinus, e) => mul_scal(-1, &aux(e)?),
            AlgExpr::Const(n) if is_int(n) => {
                Ok(AffCombination { affine: Fraction::of_int(n.to_int())?, linear: BTreeMap::new() })
            }
            _ => Ok(atom(expr)),
        }
    }
    aux(&anonamise(expr))
}
