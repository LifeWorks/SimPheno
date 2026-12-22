//! Port of core/odes/lin_comb.ml (`Lin_comb.Lin`: linear combinations of
//! species and tokens, at `mix = id = int`).

use crate::alg_expr_extra;
use crate::ode_loggers_sig::{self as sig};
use crate::Expr;
use kappa_ds::error::KResult;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, UnAlgOp};
use kappa_terms::alg_expr::{nbr_error, AlgExpr};
use std::collections::BTreeMap;

/// `('mix, 'id) var` (the derived order is OCaml's `compare`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Var {
    Token(i64),
    Instances(i64),
}

/// `Lin.t`
pub type T = BTreeMap<Var, Nbr>;

fn ne(r: Result<Nbr, kappa_ds::nbr::NbrError>) -> KResult<Nbr> {
    r.map_err(nbr_error)
}

fn add(t1: T, t2: T) -> KResult<T> {
    let mut out = T::new();
    let keys: std::collections::BTreeSet<Var> = t1.keys().chain(t2.keys()).copied().collect();
    for k in keys {
        match (t1.get(&k), t2.get(&k)) {
            (Some(x), Some(y)) => {
                let z = ne(x.add(*y))?;
                if !z.is_zero() {
                    out.insert(k, z);
                }
            }
            (Some(x), None) | (None, Some(x)) => {
                out.insert(k, *x);
            }
            (None, None) => {}
        }
    }
    Ok(out)
}

fn scale(alpha: Nbr, t: T) -> KResult<T> {
    if alpha.is_zero() {
        Ok(T::new())
    } else if alpha.is_equal(Nbr::I(1)) {
        Ok(t)
    } else {
        t.into_iter().map(|(k, v)| Ok((k, ne(alpha.mult(v))?))).collect()
    }
}

fn add2(a: Option<T>, b: Option<T>) -> KResult<Option<T>> {
    match (a, b) {
        (Some(a), Some(b)) => Ok(Some(add(a, b)?)),
        _ => Ok(None),
    }
}

fn scale1(alpha: Nbr, a: Option<T>) -> KResult<Option<T>> {
    match a {
        None => Ok(None),
        Some(a) => Ok(Some(scale(alpha, a)?)),
    }
}

fn singleton(v: Var) -> Option<T> {
    let mut m = T::new();
    m.insert(v, Nbr::I(1));
    Some(m)
}

/// `Lin.of_expr env expr`
pub fn of_expr(env: &dyn Fn(i64) -> Option<Expr>, expr: &Expr) -> KResult<Option<T>> {
    let minus_one = Nbr::I(-1);
    match &expr.0 {
        AlgExpr::BinAlgOp(op, a, b) => match op {
            BinAlgOp::Sum => {
                // OCaml evaluates the arguments right to left
                let rb = of_expr(env, b)?;
                let ra = of_expr(env, a)?;
                add2(ra, rb)
            }
            BinAlgOp::Minus => {
                let rb = scale1(minus_one, of_expr(env, b)?)?;
                let ra = of_expr(env, a)?;
                add2(ra, rb)
            }
            BinAlgOp::Mult => match (&a.0, &b.0) {
                (AlgExpr::Const(x), _) => scale1(*x, of_expr(env, b)?),
                (_, AlgExpr::Const(x)) => scale1(*x, of_expr(env, a)?),
                _ => Ok(None),
            },
            BinAlgOp::Div => match &b.0 {
                AlgExpr::Const(y) if y.is_zero() => Ok(None),
                AlgExpr::Const(y) => {
                    // UB-148: OCaml scales by `Nbr.internal_div 1 y`, the
                    // integer reciprocal (0 for an integer |y| >= 2), so
                    // `|A()| / 2` gave an empty combination; divide each
                    // coefficient instead (`Nbr.of_bin_alg_op DIV`: integer
                    // when exact, float otherwise)
                    let y = *y;
                    match of_expr(env, a)? {
                        None => Ok(None),
                        Some(t) => Ok(Some(
                            t.into_iter()
                                .map(|(k, v)| Ok((k, ne(Nbr::of_bin_alg_op(BinAlgOp::Div, v, y))?)))
                                .collect::<KResult<T>>()?,
                        )),
                    }
                }
                _ => Ok(None),
            },
            BinAlgOp::Pow | BinAlgOp::Modulo | BinAlgOp::Min | BinAlgOp::Max => Ok(None),
        },
        AlgExpr::UnAlgOp(op, a) => match op {
            UnAlgOp::UMinus => scale1(minus_one, of_expr(env, a)?),
            _ => Ok(None),
        },
        AlgExpr::Const(a) if a.is_zero() => Ok(Some(T::new())),
        AlgExpr::AlgVar(x) => match env(*x) {
            None => Ok(None),
            Some(a) => of_expr(env, &alg_expr_extra::simplify(a)?),
        },
        AlgExpr::KappaInstance(mix) => Ok(singleton(Var::Instances(*mix))),
        AlgExpr::TokenId(id) => Ok(singleton(Var::Token(*id))),
        AlgExpr::DiffKappaInstance(..) | AlgExpr::DiffToken(..) | AlgExpr::StateAlgOp(_) | AlgExpr::Const(_) | AlgExpr::If(..) => {
            Ok(None)
        }
    }
}

/// `Lin.print ~sep ~product pr_mix pr_token logger t`
pub fn print(sep: &str, product: &str, pr_mix: &dyn Fn(&sig::T, i64), pr_token: &dyn Fn(&sig::T, i64), logger: &sig::T, t: &T) {
    let mut first = true;
    for (var, coef) in t.iter() {
        if coef.is_zero() {
            continue;
        }
        if !first {
            sig::print_string(logger, sep);
        }
        if !Nbr::I(1).is_equal(*coef) {
            crate::ofprintf!(logger, "%s%s", coef.to_ocaml_string(), product);
        }
        match var {
            Var::Token(id) => pr_token(logger, *id),
            Var::Instances(mix) => pr_mix(logger, *mix),
        }
        first = false;
    }
}
