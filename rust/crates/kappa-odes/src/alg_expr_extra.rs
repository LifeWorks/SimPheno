//! Port of core/term/alg_expr_extra.ml (simplification and
//! differentiation of algebraic expressions, used by KaDE) and of the
//! small `Alg_expr` helpers it needs (`is_constant`, the dummy-annotated
//! constructors).
//!
//! Upstream bug fixed in `simplify` (UPSTREAM_BUGS.md, UB-142; a known
//! difference with the OCaml oracle, dev/oracle/known_diffs/UB-142.json):
//! OCaml rewrites `(a*b)/c` with `c | a` to `(c/a)*b` (and raises
//! `Division_by_zero` for `c = 0`), `a/(b/c)` to `a/(b*c)`, `x mod 1` to `x`,
//! and `sin 1`, `tan 1` to `0`. Here: `(a/c)*b` (only for `c <> 0`),
//! `(a*c)/b` (only for `c <> 0`), no rewrite of `mod`, and `sin 0`, `tan 0`
//! to `0`.

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, BinBoolOp, CompareOp, StateAlgOp, UnAlgOp};
use kappa_terms::alg_expr::{nbr_error, AlgExpr, BoolExpr};

type E<M, I> = Annoted<AlgExpr<M, I>>;
type B<M, I> = Annoted<BoolExpr<M, I>>;

fn ne(r: Result<Nbr, kappa_ds::nbr::NbrError>) -> KResult<Nbr> {
    r.map_err(nbr_error)
}

/// `Alg_expr.is_constant`
pub fn is_constant<M, I>(e: &E<M, I>) -> bool {
    match &e.0 {
        AlgExpr::Const(_) => true,
        AlgExpr::If(a, b, c) => bool_is_constant(a) && is_constant(b) && is_constant(c),
        AlgExpr::BinAlgOp(_, a, b) => is_constant(a) && is_constant(b),
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffKappaInstance(a, _) | AlgExpr::DiffToken(a, _) => is_constant(a),
        AlgExpr::AlgVar(_) | AlgExpr::StateAlgOp(_) | AlgExpr::TokenId(_) | AlgExpr::KappaInstance(_) => false,
    }
}

/// `Alg_expr.bool_is_constant`
pub fn bool_is_constant<M, I>(e: &B<M, I>) -> bool {
    match &e.0 {
        BoolExpr::True | BoolExpr::False => true,
        BoolExpr::CompareOp(_, a, b) => is_constant(a) && is_constant(b),
        BoolExpr::BinBoolOp(_, a, b) => bool_is_constant(a) && bool_is_constant(b),
        BoolExpr::UnBoolOp(_, a) => bool_is_constant(a),
    }
}

fn dummy<T>(x: T) -> Annoted<T> {
    (x, Loc::dummy())
}

/// `Alg_expr.const`
pub fn const_<M, I>(n: Nbr) -> E<M, I> {
    dummy(AlgExpr::Const(n))
}
/// `Alg_expr.int`
pub fn int<M, I>(i: i64) -> E<M, I> {
    const_(Nbr::I(i))
}
fn bin<M, I>(op: BinAlgOp, a: E<M, I>, b: E<M, I>) -> E<M, I> {
    dummy(AlgExpr::BinAlgOp(op, Box::new(a), Box::new(b)))
}
fn un<M, I>(op: UnAlgOp, a: E<M, I>) -> E<M, I> {
    dummy(AlgExpr::UnAlgOp(op, Box::new(a)))
}
/// `Alg_expr.add`
pub fn add<M, I>(a: E<M, I>, b: E<M, I>) -> E<M, I> {
    bin(BinAlgOp::Sum, a, b)
}
/// `Alg_expr.minus`
pub fn minus<M, I>(a: E<M, I>, b: E<M, I>) -> E<M, I> {
    bin(BinAlgOp::Minus, a, b)
}
/// `Alg_expr.mult`
pub fn mult<M, I>(a: E<M, I>, b: E<M, I>) -> E<M, I> {
    bin(BinAlgOp::Mult, a, b)
}
/// `Alg_expr.div`
pub fn div<M, I>(a: E<M, I>, b: E<M, I>) -> E<M, I> {
    bin(BinAlgOp::Div, a, b)
}
/// `Alg_expr.pow`
pub fn pow<M, I>(a: E<M, I>, b: E<M, I>) -> E<M, I> {
    bin(BinAlgOp::Pow, a, b)
}
/// `Alg_expr.log`
pub fn log<M, I>(a: E<M, I>) -> E<M, I> {
    un(UnAlgOp::Log, a)
}
/// `Alg_expr.ln` (`log e / log 10`)
pub fn ln<M, I>(a: E<M, I>) -> E<M, I> {
    div(log(a), log(int(10)))
}
/// `Alg_expr.sin`
pub fn sin<M, I>(a: E<M, I>) -> E<M, I> {
    un(UnAlgOp::Sinus, a)
}
/// `Alg_expr.cos`
pub fn cos<M, I>(a: E<M, I>) -> E<M, I> {
    un(UnAlgOp::Cosinus, a)
}
/// `Alg_expr.uminus`
pub fn uminus<M, I>(a: E<M, I>) -> E<M, I> {
    un(UnAlgOp::UMinus, a)
}
/// `Alg_expr.sqrt`
pub fn sqrt<M, I>(a: E<M, I>) -> E<M, I> {
    un(UnAlgOp::Sqrt, a)
}

/// `divide_expr_by_int e i`
pub fn divide_expr_by_int<M, I>(e: E<M, I>, i: i64) -> E<M, I> {
    div(e, int(i))
}

fn cst<M, I>(e: &E<M, I>) -> Option<Nbr> {
    match &e.0 {
        AlgExpr::Const(n) => Some(*n),
        _ => None,
    }
}

fn bx<M, I>(e: E<M, I>) -> Box<E<M, I>> {
    Box::new(e)
}

/// `simplify ?root_only expr`
fn simplify_gen<M: Clone, I: Clone>(root_only: bool, expr: E<M, I>) -> KResult<E<M, I>> {
    let (e, loc) = expr;
    match e {
        AlgExpr::BinAlgOp(op, mut a, mut b) => {
            // the children are simplified in their own boxes (no reallocation)
            if !root_only {
                *a = simplify(std::mem::replace(&mut *a, placeholder()))?;
                *b = simplify(std::mem::replace(&mut *b, placeholder()))?;
            }
            let root_only = true;
            let ca = cst(&a);
            let cb = cst(&b);
            match op {
                BinAlgOp::Sum => {
                    if let (Some(x), Some(y)) = (ca, cb) {
                        return Ok((AlgExpr::Const(ne(x.add(y))?), loc));
                    }
                    if ca.is_some_and(|x| x.is_zero()) {
                        return Ok(*b);
                    }
                    if cb.is_some_and(|y| y.is_zero()) {
                        return Ok(*a);
                    }
                    Ok((AlgExpr::BinAlgOp(op, a, b), loc))
                }
                BinAlgOp::Minus => {
                    if let (Some(x), Some(y)) = (ca, cb) {
                        return Ok((AlgExpr::Const(ne(x.sub(y))?), loc));
                    }
                    if cb.is_some_and(|y| y.is_zero()) {
                        return Ok(*a);
                    }
                    Ok((AlgExpr::BinAlgOp(op, a, b), loc))
                }
                BinAlgOp::Mult => simplify_mult(root_only, loc, a, b),
                BinAlgOp::Div => simplify_div(root_only, loc, a, b),
                BinAlgOp::Pow => {
                    if cb.is_some_and(|y| y.is_equal(Nbr::I(1))) {
                        return Ok(*a);
                    }
                    if let (Some(x), Some(y)) = (ca, cb) {
                        if x.is_smaller(Nbr::I(11)) && y.is_greater(Nbr::I(0)) && y.is_smaller(Nbr::I(11)) {
                            return Ok((AlgExpr::Const(ne(x.pow(y))?), loc));
                        }
                    }
                    Ok((AlgExpr::BinAlgOp(op, a, b), loc))
                }
                // UB-142: OCaml rewrites `x mod 1` to `x` (wrong: 0 on
                // integers, the fractional part on floats); no rewrite
                BinAlgOp::Modulo | BinAlgOp::Min | BinAlgOp::Max => Ok((AlgExpr::BinAlgOp(op, a, b), loc)),
            }
        }
        AlgExpr::UnAlgOp(op, mut a) => {
            *a = simplify(std::mem::replace(&mut *a, placeholder()))?;
            unary_root(op, a, loc)
        }
        AlgExpr::DiffKappaInstance(mut e, mix) => {
            *e = simplify(std::mem::replace(&mut *e, placeholder()))?;
            diff_root(e, loc, |e| AlgExpr::DiffKappaInstance(e, mix))
        }
        AlgExpr::DiffToken(mut e, tok) => {
            *e = simplify(std::mem::replace(&mut *e, placeholder()))?;
            diff_root(e, loc, |e| AlgExpr::DiffToken(e, tok))
        }
        e @ (AlgExpr::StateAlgOp(_) | AlgExpr::AlgVar(_) | AlgExpr::KappaInstance(_) | AlgExpr::TokenId(_) | AlgExpr::Const(_)) => {
            Ok((e, loc))
        }
        AlgExpr::If(cond, yes, no) => {
            let cond = simplify_bool(*cond)?;
            let yes = simplify(*yes)?;
            let no = simplify(*no)?;
            match cond.0 {
                BoolExpr::True => Ok(yes),
                BoolExpr::False => Ok(no),
                _ => Ok((AlgExpr::If(Box::new(cond), bx(yes), bx(no)), loc)),
            }
        }
    }
}

/// The root rules of `simplify_gen` on `UN_ALG_OP (op, a)`, `a` simplified
fn unary_root<M: Clone, I: Clone>(op: UnAlgOp, a: Box<E<M, I>>, loc: Loc) -> KResult<E<M, I>> {
    let ca = cst(&a);
    match op {
        UnAlgOp::UMinus => match ca {
            Some(x) => Ok((AlgExpr::Const(ne(x.neg())?), loc)),
            None => Ok((AlgExpr::UnAlgOp(op, a), loc)),
        },
        UnAlgOp::Cosinus | UnAlgOp::Exp => match ca {
            Some(x) if x.is_zero() => Ok((AlgExpr::Const(Nbr::I(1)), loc)),
            _ => Ok((AlgExpr::UnAlgOp(op, a), loc)),
        },
        // UB-142: `sin 0 = tan 0 = 0` (OCaml tests `= 1`)
        UnAlgOp::Sinus | UnAlgOp::Tan => match ca {
            Some(x) if x.is_zero() => Ok((AlgExpr::Const(Nbr::I(0)), loc)),
            _ => Ok((AlgExpr::UnAlgOp(op, a), loc)),
        },
        UnAlgOp::Sqrt | UnAlgOp::Log | UnAlgOp::Int => Ok((AlgExpr::UnAlgOp(op, a), loc)),
    }
}

/// The root rule of `simplify_gen` on `DIFF_KAPPA_INSTANCE` / `DIFF_TOKEN`
/// (`e` simplified)
fn diff_root<M: Clone, I: Clone>(e: Box<E<M, I>>, loc: Loc, mk: impl FnOnce(Box<E<M, I>>) -> AlgExpr<M, I>) -> KResult<E<M, I>> {
    match e.0 {
        AlgExpr::Const(_) => Ok((AlgExpr::Const(Nbr::I(0)), loc)),
        _ => Ok((mk(e), loc)),
    }
}

/// A cheap value to move a child out of its box
fn placeholder<M, I>() -> E<M, I> {
    (AlgExpr::Const(Nbr::I(0)), Loc::dummy())
}

/// `x` of a `BIN_ALG_OP (op, x, y)` / `(op, y, x)` with the constant
/// `x`, as `(const, other, loc of the const)`
fn split_bin_const<M: Clone, I: Clone>(e: &E<M, I>, want: BinAlgOp) -> Option<(Nbr, E<M, I>)> {
    if let AlgExpr::BinAlgOp(op, l, r) = &e.0 {
        if *op == want {
            if let Some(b) = cst(l) {
                return Some((b, (**r).clone()));
            }
            if let Some(b) = cst(r) {
                return Some((b, (**l).clone()));
            }
        }
    }
    None
}

fn simplify_mult<M: Clone, I: Clone>(root_only: bool, loc: Loc, a: Box<E<M, I>>, b: Box<E<M, I>>) -> KResult<E<M, I>> {
    let ca = cst(&a);
    let cb = cst(&b);
    if let (Some(x), Some(y)) = (ca, cb) {
        return Ok((AlgExpr::Const(ne(x.mult(y))?), loc));
    }
    if ca.is_some_and(|x| x.is_equal(Nbr::I(0))) {
        return Ok(*a);
    }
    if cb.is_some_and(|y| y.is_equal(Nbr::I(0))) {
        return Ok(*b);
    }
    if ca.is_some_and(|x| x.is_equal(Nbr::I(1))) {
        return Ok(*b);
    }
    if cb.is_some_and(|y| y.is_equal(Nbr::I(1))) {
        return Ok(*a);
    }
    // a*(b*c) -> (a*b)*c (the constant on either side, either side of the product)
    let case6 = if let Some(x) = ca {
        split_bin_const(&b, BinAlgOp::Mult).map(|(y, c)| (x, a.1.clone(), y, c))
    } else if let Some(x) = cb {
        split_bin_const(&a, BinAlgOp::Mult).map(|(y, c)| (x, b.1.clone(), y, c))
    } else {
        None
    };
    if let Some((x, loc_cst, y, c)) = case6 {
        return simplify_gen(
            root_only,
            (AlgExpr::BinAlgOp(BinAlgOp::Mult, bx((AlgExpr::Const(ne(x.mult(y))?), loc_cst)), bx(c)), loc),
        );
    }
    // a*(b/c) -> (a*b)/c with a, b constant
    let div_num_const = |e: &E<M, I>| -> Option<(Nbr, E<M, I>)> {
        if let AlgExpr::BinAlgOp(BinAlgOp::Div, l, r) = &e.0 {
            if let Some(y) = cst(l) {
                return Some((y, (**r).clone()));
            }
        }
        None
    };
    let case7 = if let Some(x) = ca {
        div_num_const(&b).map(|(y, c)| (x, a.1.clone(), y, c))
    } else if let Some(x) = cb {
        div_num_const(&a).map(|(y, c)| (x, b.1.clone(), y, c))
    } else {
        None
    };
    if let Some((x, loc_cst, y, c)) = case7 {
        return simplify_gen(
            root_only,
            (AlgExpr::BinAlgOp(BinAlgOp::Div, bx((AlgExpr::Const(ne(x.mult(y))?), loc_cst)), bx(c)), loc),
        );
    }
    // a*(b/c) -> (a/c)*b with a, c constant and c | a
    let div_den_const = |e: &E<M, I>| -> Option<(E<M, I>, Nbr)> {
        if let AlgExpr::BinAlgOp(BinAlgOp::Div, l, r) = &e.0 {
            if let Some(z) = cst(r) {
                return Some(((**l).clone(), z));
            }
        }
        None
    };
    // first alternative: (DIV (b, CONST c), CONST a); second: (CONST a, DIV (b, CONST c))
    let case8 = if let (Some((bb, z)), Some(x)) = (div_den_const(&a), cb) {
        Some((x, b.1.clone(), bb, z))
    } else if let (Some(x), Some((bb, z))) = (ca, div_den_const(&b)) {
        Some((x, a.1.clone(), bb, z))
    } else {
        None
    };
    if let Some((x, loc_cst, bb, z)) = case8 {
        if !z.is_zero() && ne(x.rem(z))?.is_zero() {
            return simplify_gen(
                root_only,
                (AlgExpr::BinAlgOp(BinAlgOp::Mult, bx((AlgExpr::Const(ne(x.internal_div(z))?), loc_cst)), bx(bb)), loc),
            );
        }
    }
    Ok((AlgExpr::BinAlgOp(BinAlgOp::Mult, a, b), loc))
}

fn simplify_div<M: Clone, I: Clone>(root_only: bool, loc: Loc, a: Box<E<M, I>>, b: Box<E<M, I>>) -> KResult<E<M, I>> {
    let ca = cst(&a);
    let cb = cst(&b);
    if cb.is_some_and(|y| y.is_equal(Nbr::I(1))) {
        return Ok(*a);
    }
    if let (Some(x), Some(y)) = (ca, cb) {
        if !y.is_zero() && ne(x.rem(y))?.is_zero() {
            return Ok((AlgExpr::Const(ne(x.internal_div(y))?), loc));
        }
    }
    if let (AlgExpr::BinAlgOp(BinAlgOp::Mult, l, r), Some(c)) = (&a.0, cb) {
        let loc_bin = a.1.clone();
        // UB-142: OCaml rewrites to (c/a)*b, and evaluates `a rem c` for
        // c = 0 (Division_by_zero)
        // (a*b)/c & c<>0 & c|a -> (a/c)*b
        if let Some(x) = cst(l) {
            if !c.is_zero() && ne(x.rem(c))?.is_zero() {
                return simplify_gen(
                    root_only,
                    (AlgExpr::BinAlgOp(BinAlgOp::Mult, bx((AlgExpr::Const(ne(x.internal_div(c))?), loc_bin)), r.clone()), loc),
                );
            }
        }
        // (b*a)/c & c<>0 & c|a -> (a/c)*b
        if let Some(x) = cst(r) {
            if !c.is_zero() && ne(x.rem(c))?.is_zero() {
                return simplify_gen(
                    root_only,
                    (AlgExpr::BinAlgOp(BinAlgOp::Mult, bx((AlgExpr::Const(ne(x.internal_div(c))?), loc_bin)), l.clone()), loc),
                );
            }
        }
    }
    // a/(b/c) & c<>0 -> (a*c)/b, the product simplified at its root
    // (UB-142: OCaml rewrites to a/(b*c))
    if let AlgExpr::BinAlgOp(BinAlgOp::Div, l, r) = &b.0 {
        if let (Some(y), Some(z)) = (cst(l), cst(r)) {
            if !z.is_zero() {
                let locdiv = b.1.clone();
                let num = simplify_gen(true, (AlgExpr::BinAlgOp(BinAlgOp::Mult, a, bx((AlgExpr::Const(z), r.1.clone()))), locdiv))?;
                return simplify_gen(root_only, (AlgExpr::BinAlgOp(BinAlgOp::Div, bx(num), bx((AlgExpr::Const(y), l.1.clone()))), loc));
            }
        }
    }
    Ok((AlgExpr::BinAlgOp(BinAlgOp::Div, a, b), loc))
}

/// `simplify_bool`
#[allow(clippy::if_same_then_else)]
pub fn simplify_bool<M: Clone, I: Clone>(e: B<M, I>) -> KResult<B<M, I>> {
    let (b, loc) = e;
    match b {
        BoolExpr::True | BoolExpr::False => Ok((b, loc)),
        BoolExpr::UnBoolOp(op, a) => {
            let a = simplify_bool(*a)?;
            match a.0 {
                BoolExpr::True => Ok((BoolExpr::False, loc)),
                BoolExpr::False => Ok((BoolExpr::True, loc)),
                _ => Ok((BoolExpr::UnBoolOp(op, Box::new(a)), loc)),
            }
        }
        BoolExpr::BinBoolOp(op, a, b) => {
            let a = simplify_bool(*a)?;
            let b = simplify_bool(*b)?;
            let ta = matches!(a.0, BoolExpr::True);
            let fa = matches!(a.0, BoolExpr::False);
            let tb = matches!(b.0, BoolExpr::True);
            let fb = matches!(b.0, BoolExpr::False);
            match op {
                BinBoolOp::And => {
                    if ta {
                        Ok(b)
                    } else if fa {
                        Ok(a)
                    } else if tb {
                        Ok(a)
                    } else if fb {
                        Ok(b)
                    } else {
                        Ok((BoolExpr::BinBoolOp(op, Box::new(a), Box::new(b)), loc))
                    }
                }
                BinBoolOp::Or => {
                    if ta {
                        Ok(a)
                    } else if fa {
                        Ok(b)
                    } else if tb {
                        Ok(b)
                    } else if fb {
                        Ok(a)
                    } else {
                        Ok((BoolExpr::BinBoolOp(op, Box::new(a), Box::new(b)), loc))
                    }
                }
            }
        }
        BoolExpr::CompareOp(op, a, b) => {
            let a = simplify(*a)?;
            let b = simplify(*b)?;
            match (cst(&a), cst(&b)) {
                (Some(x), Some(y)) => {
                    let r = match op {
                        CompareOp::Greater => x.is_greater(y),
                        CompareOp::Smaller => x.is_smaller(y),
                        CompareOp::Equal => x.is_equal(y),
                        CompareOp::Diff => !x.is_equal(y),
                    };
                    Ok((if r { BoolExpr::True } else { BoolExpr::False }, loc))
                }
                _ => Ok((BoolExpr::CompareOp(op, bx(a), bx(b)), loc)),
            }
        }
    }
}

/// `simplify expr`
pub fn simplify<M: Clone, I: Clone>(expr: E<M, I>) -> KResult<E<M, I>> {
    simplify_gen(false, expr)
}

/// `simplify expr` on a borrowed expression: `None` when the result is
/// `expr` itself (structurally), which is then neither copied nor rebuilt.
/// Same result and same errors (in the same order) as [`simplify`]: a node
/// whose simplified children are unchanged keeps its shape unless one of
/// the root rules of `simplify_gen` can fire, and every such rule needs a
/// constant child (or, for `a/(b/c)`, a divisor `CONST/CONST`); those
/// cases, and the nodes with changed children, go through `simplify_gen`.
pub fn simplify_ref<M: Clone, I: Clone>(expr: &E<M, I>) -> KResult<Option<E<M, I>>> {
    let loc = &expr.1;
    match &expr.0 {
        AlgExpr::BinAlgOp(op, a, b) => {
            let sa = simplify_ref(a)?;
            let sb = simplify_ref(b)?;
            if sa.is_none() && sb.is_none() {
                let ca = cst(a).is_some();
                let cb = cst(b).is_some();
                let can_fire = ca
                    || cb
                    || (*op == BinAlgOp::Div
                        && matches!(&b.0, AlgExpr::BinAlgOp(BinAlgOp::Div, l, r) if cst(l).is_some() && cst(r).is_some()));
                if !can_fire {
                    return Ok(None);
                }
            }
            let a = sa.unwrap_or_else(|| (**a).clone());
            let b = sb.unwrap_or_else(|| (**b).clone());
            Ok(Some(simplify_gen(true, (AlgExpr::BinAlgOp(*op, bx(a), bx(b)), loc.clone()))?))
        }
        AlgExpr::UnAlgOp(op, a) => match simplify_ref(a)? {
            None if cst(a).is_none() => Ok(None),
            sa => Ok(Some(unary_root(*op, bx(sa.unwrap_or_else(|| (**a).clone())), loc.clone())?)),
        },
        AlgExpr::DiffKappaInstance(a, mix) => match simplify_ref(a)? {
            None if cst(a).is_none() => Ok(None),
            sa => Ok(Some(diff_root(bx(sa.unwrap_or_else(|| (**a).clone())), loc.clone(), |e| AlgExpr::DiffKappaInstance(e, mix.clone()))?)),
        },
        AlgExpr::DiffToken(a, tok) => match simplify_ref(a)? {
            None if cst(a).is_none() => Ok(None),
            sa => Ok(Some(diff_root(bx(sa.unwrap_or_else(|| (**a).clone())), loc.clone(), |e| AlgExpr::DiffToken(e, tok.clone()))?)),
        },
        AlgExpr::StateAlgOp(_) | AlgExpr::AlgVar(_) | AlgExpr::KappaInstance(_) | AlgExpr::TokenId(_) | AlgExpr::Const(_) => Ok(None),
        AlgExpr::If(..) => Ok(Some(simplify(expr.clone())?)),
    }
}

/// `dep empty add_mixture add_token union dep_env ?time_var expr`
pub fn dep<M: Clone, I: Clone, S>(
    empty: S,
    add_mixture: &dyn Fn(&M, S) -> S,
    add_token: &dyn Fn(&I, S) -> S,
    union: &dyn Fn(S, S) -> S,
    dep_env: &dyn Fn(&I) -> S,
    time_var: Option<&M>,
    expr: &E<M, I>,
) -> KResult<S> {
    #[allow(clippy::type_complexity)]
    fn aux<M: Clone, I: Clone, S>(
        add_mixture: &dyn Fn(&M, S) -> S,
        add_token: &dyn Fn(&I, S) -> S,
        union: &dyn Fn(S, S) -> S,
        dep_env: &dyn Fn(&I) -> S,
        time_var: Option<&M>,
        expr: &E<M, I>,
        accu: S,
    ) -> KResult<S> {
        match &expr.0 {
            AlgExpr::BinAlgOp(_, e1, e2) | AlgExpr::If(_, e1, e2) => {
                let accu = aux(add_mixture, add_token, union, dep_env, time_var, e2, accu)?;
                aux(add_mixture, add_token, union, dep_env, time_var, e1, accu)
            }
            AlgExpr::UnAlgOp(_, e) | AlgExpr::DiffToken(e, _) | AlgExpr::DiffKappaInstance(e, _) => {
                aux(add_mixture, add_token, union, dep_env, time_var, e, accu)
            }
            AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => match time_var {
                Some(id) => Ok(add_mixture(id, accu)),
                None => Err(KappaError::InternalError(
                    b"A variable for time shall be provided to analyse the dependences in a time-dependent expression".to_vec(),
                    expr.1.clone(),
                )),
            },
            AlgExpr::StateAlgOp(_) => Ok(accu),
            AlgExpr::AlgVar(id) => Ok(union(dep_env(id), accu)),
            AlgExpr::KappaInstance(mix) => Ok(add_mixture(mix, accu)),
            AlgExpr::TokenId(id) => Ok(add_token(id, accu)),
            AlgExpr::Const(_) => Ok(accu),
        }
    }
    aux(add_mixture, add_token, union, dep_env, time_var, expr, empty)
}

/// How `diff_gen` builds its result: the plain builder makes the tree
/// `Alg_expr_extra.diff_*` returns; [`Simp`] makes `simplify` of it
/// directly (each node gets the root rules of `simplify_gen` on simplified
/// children, and each copied subtree of the differentiated expression is
/// simplified once and memoised), which is the same tree.
trait Build<M, I> {
    /// a copy of a subtree of the differentiated expression
    fn leaf(&self, e: &E<M, I>) -> KResult<E<M, I>>;
    fn bin(&self, op: BinAlgOp, a: E<M, I>, b: E<M, I>) -> KResult<E<M, I>>;
    fn un(&self, op: UnAlgOp, a: E<M, I>) -> KResult<E<M, I>>;
    /// `f_symb`: `mk (copy of e)` at a dummy location
    fn symb(&self, e: &E<M, I>, mk: &dyn Fn(Box<E<M, I>>) -> AlgExpr<M, I>) -> KResult<E<M, I>>;
    fn if_(&self, b: &B<M, I>, d1: E<M, I>, d2: E<M, I>) -> KResult<E<M, I>>;
    /// `mult (copy of leaf) d`
    fn mult_leaf_d(&self, leaf: &E<M, I>, d: E<M, I>) -> KResult<E<M, I>> {
        let a = self.leaf(leaf)?;
        self.bin(BinAlgOp::Mult, a, d)
    }
    /// `mult d (copy of leaf)`
    fn mult_d_leaf(&self, d: E<M, I>, leaf: &E<M, I>) -> KResult<E<M, I>> {
        let b = self.leaf(leaf)?;
        self.bin(BinAlgOp::Mult, d, b)
    }
}

struct Plain;

impl<M: Clone, I: Clone> Build<M, I> for Plain {
    fn leaf(&self, e: &E<M, I>) -> KResult<E<M, I>> {
        Ok(e.clone())
    }
    fn bin(&self, op: BinAlgOp, a: E<M, I>, b: E<M, I>) -> KResult<E<M, I>> {
        Ok(bin(op, a, b))
    }
    fn un(&self, op: UnAlgOp, a: E<M, I>) -> KResult<E<M, I>> {
        Ok(un(op, a))
    }
    fn symb(&self, e: &E<M, I>, mk: &dyn Fn(Box<E<M, I>>) -> AlgExpr<M, I>) -> KResult<E<M, I>> {
        Ok(dummy(mk(bx(e.clone()))))
    }
    fn if_(&self, b: &B<M, I>, d1: E<M, I>, d2: E<M, I>) -> KResult<E<M, I>> {
        Ok(dummy(AlgExpr::If(Box::new(b.clone()), bx(d1), bx(d2))))
    }
}

/// A hasher for addresses (the keys of [`DiffMemo`])
#[derive(Default)]
struct AddrHasher(u64);

impl std::hash::Hasher for AddrHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(8) ^ u64::from(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
    fn write_usize(&mut self, i: usize) {
        self.0 = (i as u64 >> 3).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

/// `simplify` of the subtrees of one differentiated expression, by address
/// (valid while that expression is borrowed and unchanged: one memo per
/// expression, shared by its derivatives with respect to every variable)
pub struct DiffMemo<M, I> {
    map: std::cell::RefCell<std::collections::HashMap<usize, E<M, I>, std::hash::BuildHasherDefault<AddrHasher>>>,
}

impl<M, I> Default for DiffMemo<M, I> {
    fn default() -> Self {
        DiffMemo { map: Default::default() }
    }
}

/// The simplifying builder
struct Simp<'a, M, I> {
    memo: &'a DiffMemo<M, I>,
}

impl<M: Clone, I: Clone> Simp<'_, M, I> {
    /// whether `simplify leaf` is a constant (computed and memoised)
    fn leaf_is_const(&self, e: &E<M, I>) -> KResult<bool> {
        let key = e as *const E<M, I> as usize;
        if let Some(s) = self.memo.map.borrow().get(&key) {
            return Ok(cst(s).is_some());
        }
        let s = simplify_ref(e)?.unwrap_or_else(|| e.clone());
        let c = cst(&s).is_some();
        self.memo.map.borrow_mut().insert(key, s);
        Ok(c)
    }
}

fn is_zero_const<M, I>(e: &E<M, I>) -> bool {
    cst(e).is_some_and(|x| x.is_equal(Nbr::I(0)))
}

impl<M: Clone, I: Clone> Build<M, I> for Simp<'_, M, I> {
    fn leaf(&self, e: &E<M, I>) -> KResult<E<M, I>> {
        let key = e as *const E<M, I> as usize;
        if let Some(s) = self.memo.map.borrow().get(&key) {
            return Ok(s.clone());
        }
        let s = simplify_ref(e)?.unwrap_or_else(|| e.clone());
        self.memo.map.borrow_mut().insert(key, s.clone());
        Ok(s)
    }
    fn bin(&self, op: BinAlgOp, a: E<M, I>, b: E<M, I>) -> KResult<E<M, I>> {
        simplify_gen(true, bin(op, a, b))
    }
    fn un(&self, op: UnAlgOp, a: E<M, I>) -> KResult<E<M, I>> {
        unary_root(op, bx(a), Loc::dummy())
    }
    fn symb(&self, e: &E<M, I>, mk: &dyn Fn(Box<E<M, I>>) -> AlgExpr<M, I>) -> KResult<E<M, I>> {
        diff_root(bx(self.leaf(e)?), Loc::dummy(), mk)
    }
    fn if_(&self, b: &B<M, I>, d1: E<M, I>, d2: E<M, I>) -> KResult<E<M, I>> {
        let cond = simplify_bool(b.clone())?;
        match cond.0 {
            BoolExpr::True => Ok(d1),
            BoolExpr::False => Ok(d2),
            _ => Ok(dummy(AlgExpr::If(Box::new(cond), bx(d1), bx(d2)))),
        }
    }
    // `simplify_mult` with a non-constant `a` and `b = 0` returns `b`; with
    // `a = 0` and a non-constant `b`, `a`: the copy of the leaf is not made
    fn mult_leaf_d(&self, leaf: &E<M, I>, d: E<M, I>) -> KResult<E<M, I>> {
        if is_zero_const(&d) && !self.leaf_is_const(leaf)? {
            return Ok(d);
        }
        let a = self.leaf(leaf)?;
        self.bin(BinAlgOp::Mult, a, d)
    }
    fn mult_d_leaf(&self, d: E<M, I>, leaf: &E<M, I>) -> KResult<E<M, I>> {
        if is_zero_const(&d) && !self.leaf_is_const(leaf)? {
            return Ok(d);
        }
        let b = self.leaf(leaf)?;
        self.bin(BinAlgOp::Mult, d, b)
    }
}

#[allow(clippy::type_complexity)]
fn diff_gen<M: Clone, I: Clone, Bl: Build<M, I>>(
    bl: &Bl,
    f_mix: &dyn Fn(&M) -> E<M, I>,
    f_token: &dyn Fn(&I) -> E<M, I>,
    f_symb: &dyn Fn(Box<E<M, I>>) -> AlgExpr<M, I>,
    f_time: &dyn Fn() -> KResult<E<M, I>>,
    expr: &E<M, I>,
) -> KResult<E<M, I>> {
    let d = |e: &E<M, I>| diff_gen(bl, f_mix, f_token, f_symb, f_time, e);
    let l = |e: &E<M, I>| bl.leaf(e);
    let mult = |a, b| bl.bin(BinAlgOp::Mult, a, b);
    let add = |a, b| bl.bin(BinAlgOp::Sum, a, b);
    let minus = |a, b| bl.bin(BinAlgOp::Minus, a, b);
    let div = |a, b| bl.bin(BinAlgOp::Div, a, b);
    let pow = |a, b| bl.bin(BinAlgOp::Pow, a, b);
    let un = |op, a| bl.un(op, a);
    Ok(match &expr.0 {
        AlgExpr::If(b, e1, e2) => {
            // OCaml evaluates the tuple right to left
            let d2 = d(e2)?;
            let d1 = d(e1)?;
            bl.if_(b, d1, d2)?
        }
        AlgExpr::BinAlgOp(op, e1, e2) => {
            let (e1, e2) = (&**e1, &**e2);
            match op {
                BinAlgOp::Sum => {
                    let d2 = d(e2)?;
                    let d1 = d(e1)?;
                    add(d1, d2)?
                }
                BinAlgOp::Mult => {
                    let r = bl.mult_leaf_d(e2, d(e1)?)?;
                    let l = bl.mult_leaf_d(e1, d(e2)?)?;
                    add(l, r)?
                }
                BinAlgOp::Minus => {
                    let d2 = d(e2)?;
                    let d1 = d(e1)?;
                    minus(d1, d2)?
                }
                BinAlgOp::Min | BinAlgOp::Max => int(0),
                BinAlgOp::Modulo => d(e1)?,
                BinAlgOp::Div => {
                    let den = pow(l(e2)?, int(2))?;
                    let r = bl.mult_d_leaf(d(e2)?, e1)?;
                    let lft = bl.mult_d_leaf(d(e1)?, e2)?;
                    div(minus(lft, r)?, den)?
                }
                BinAlgOp::Pow => {
                    let r = div(mult(l(e2)?, d(e1)?)?, l(e1)?)?;
                    // `ln e1` = `log e1 / log 10`
                    let ln = div(un(UnAlgOp::Log, l(e1)?)?, un(UnAlgOp::Log, int(10))?)?;
                    let lft = mult(d(e2)?, ln)?;
                    mult(pow(l(e1)?, l(e2)?)?, add(lft, r)?)?
                }
            }
        }
        AlgExpr::UnAlgOp(op, e) => {
            let e = &**e;
            match op {
                UnAlgOp::UMinus => un(UnAlgOp::UMinus, d(e)?)?,
                UnAlgOp::Cosinus => mult(d(e)?, un(UnAlgOp::UMinus, un(UnAlgOp::Sinus, l(e)?)?)?)?,
                UnAlgOp::Sinus => mult(d(e)?, un(UnAlgOp::Cosinus, l(e)?)?)?,
                UnAlgOp::Log => mult(d(e)?, div(int(1), l(e)?)?)?,
                UnAlgOp::Sqrt => mult(d(e)?, div(int(-1), un(UnAlgOp::Sqrt, l(e)?)?)?)?,
                UnAlgOp::Exp => bl.mult_d_leaf(d(e)?, e)?,
                UnAlgOp::Tan => mult(d(e)?, add(int(1), pow(l(e)?, int(2))?)?)?,
                UnAlgOp::Int => int(0),
            }
        }
        AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => f_time()?,
        AlgExpr::StateAlgOp(_) => int(0),
        AlgExpr::KappaInstance(mix) => f_mix(mix),
        AlgExpr::TokenId(id) => f_token(id),
        AlgExpr::Const(_) => int(0),
        AlgExpr::AlgVar(_) | AlgExpr::DiffToken(..) | AlgExpr::DiffKappaInstance(..) => bl.symb(expr, f_symb)?,
    })
}

fn time_error<M, I>() -> KResult<E<M, I>> {
    Err(KappaError::InternalError(
        b"A time-dependent expression cannot be differentiated without specifying a variable for time progress".to_vec(),
        Loc::dummy(),
    ))
}

fn diff_token_with<M: Clone, I: Clone + PartialEq, Bl: Build<M, I>>(bl: &Bl, expr: &E<M, I>, token: &I) -> KResult<E<M, I>> {
    diff_gen(
        bl,
        &|_| int(0),
        &|a| if a == token { int(1) } else { int(0) },
        &|e| AlgExpr::DiffToken(e, token.clone()),
        &|| Ok(int(0)),
        expr,
    )
}

fn diff_mixture_with<M: Clone + PartialEq, I: Clone, Bl: Build<M, I>>(
    bl: &Bl,
    time_var: Option<&M>,
    expr: &E<M, I>,
    mixture: &M,
) -> KResult<E<M, I>> {
    diff_gen(
        bl,
        &|a| if a == mixture { int(1) } else { int(0) },
        &|_| int(0),
        &|e| AlgExpr::DiffKappaInstance(e, mixture.clone()),
        &|| match time_var {
            Some(b) if mixture == b => Ok(int(1)),
            Some(_) => Ok(int(0)),
            None => time_error(),
        },
        expr,
    )
}

/// `diff_token expr token`
pub fn diff_token<M: Clone, I: Clone + PartialEq>(expr: &E<M, I>, token: &I) -> KResult<E<M, I>> {
    diff_token_with(&Plain, expr, token)
}

/// `diff_mixture ?time_var expr mixture`
pub fn diff_mixture<M: Clone + PartialEq, I: Clone>(time_var: Option<&M>, expr: &E<M, I>, mixture: &M) -> KResult<E<M, I>> {
    diff_mixture_with(&Plain, time_var, expr, mixture)
}

/// `simplify (diff_token expr token)`, built simplified (see [`Build`];
/// `memo`: one per `expr`); on any error, the two steps are redone as such
/// so that the error is the one OCaml raises first
pub fn simplify_diff_token<M: Clone, I: Clone + PartialEq>(memo: &DiffMemo<M, I>, expr: &E<M, I>, token: &I) -> KResult<E<M, I>> {
    match diff_token_with(&Simp { memo }, expr, token) {
        Ok(e) => Ok(e),
        Err(_) => simplify(diff_token(expr, token)?),
    }
}

/// `simplify (diff_mixture ?time_var expr mixture)`, built simplified (see
/// [`simplify_diff_token`])
pub fn simplify_diff_mixture<M: Clone + PartialEq, I: Clone>(
    memo: &DiffMemo<M, I>,
    time_var: Option<&M>,
    expr: &E<M, I>,
    mixture: &M,
) -> KResult<E<M, I>> {
    match diff_mixture_with(&Simp { memo }, time_var, expr, mixture) {
        Ok(e) => Ok(e),
        Err(_) => simplify(diff_mixture(time_var, expr, mixture)?),
    }
}
