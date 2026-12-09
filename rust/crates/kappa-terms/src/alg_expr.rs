//! Port of the types and JSON of `Alg_expr` (core/term/alg_expr.ml):
//! `('mix, 'id) e` is [`AlgExpr<M, I>`], `('mix, 'id) bool` is [`BoolExpr<M, I>`].

use kappa_ds::json::Json;
use kappa_ds::json_read::{annoted_of_yojson, type_error, JResult};
use kappa_ds::loc::{yojson_of_annoted, Annoted, Loc};
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, BinBoolOp, CompareOp, StateAlgOp, UnAlgOp};
use kappa_ds::operator_json::UnBoolOp;
use std::rc::Rc;

pub type AnnotE<M, I> = Box<Annoted<AlgExpr<M, I>>>;
pub type AnnotB<M, I> = Box<Annoted<BoolExpr<M, I>>>;

/// `Alg_expr.e`.
#[derive(Debug, Clone, PartialEq)]
pub enum AlgExpr<M, I> {
    BinAlgOp(BinAlgOp, AnnotE<M, I>, AnnotE<M, I>),
    UnAlgOp(UnAlgOp, AnnotE<M, I>),
    StateAlgOp(StateAlgOp),
    AlgVar(I),
    KappaInstance(M),
    TokenId(I),
    Const(Nbr),
    If(AnnotB<M, I>, AnnotE<M, I>, AnnotE<M, I>),
    DiffToken(AnnotE<M, I>, I),
    DiffKappaInstance(AnnotE<M, I>, M),
}

/// `Alg_expr.bool`.
#[derive(Debug, Clone, PartialEq)]
pub enum BoolExpr<M, I> {
    True,
    False,
    BinBoolOp(BinBoolOp, AnnotB<M, I>, AnnotB<M, I>),
    UnBoolOp(UnBoolOp, AnnotB<M, I>),
    CompareOp(CompareOp, AnnotE<M, I>, AnnotE<M, I>),
}

/// `Alg_expr.const`: `CONST n` annotated with `Loc.dummy`.
pub fn const_<M, I>(n: Nbr) -> Annoted<AlgExpr<M, I>> {
    (AlgExpr::Const(n), Loc::dummy())
}

/// `Alg_expr.int`.
pub fn int<M, I>(i: i64) -> Annoted<AlgExpr<M, I>> {
    const_(Nbr::I(i))
}

/// `Alg_expr.float`.
pub fn float<M, I>(f: f64) -> Annoted<AlgExpr<M, I>> {
    const_(Nbr::F(f))
}

pub type ToJson<'a, T> = &'a dyn Fn(&T) -> Json;
pub type OfJson<'a, T> = &'a dyn Fn(&Json) -> JResult<T>;

fn ae<M, I>(files: &[String], f_mix: ToJson<M>, f_id: ToJson<I>, x: &Annoted<AlgExpr<M, I>>) -> Json {
    yojson_of_annoted(files, x, |e| e_to_yojson(files, f_mix, f_id, e))
}

fn ab<M, I>(files: &[String], f_mix: ToJson<M>, f_id: ToJson<I>, x: &Annoted<BoolExpr<M, I>>) -> Json {
    yojson_of_annoted(files, x, |e| bool_to_yojson(files, f_mix, f_id, e))
}

/// `Loc.yojson_of_annoted (Alg_expr.e_to_yojson ...)`.
pub fn annoted_e_to_yojson<M, I>(
    files: &[String],
    f_mix: ToJson<M>,
    f_id: ToJson<I>,
    x: &Annoted<AlgExpr<M, I>>,
) -> Json {
    ae(files, f_mix, f_id, x)
}

/// `Loc.yojson_of_annoted (Alg_expr.bool_to_yojson ...)`.
pub fn annoted_bool_to_yojson<M, I>(
    files: &[String],
    f_mix: ToJson<M>,
    f_id: ToJson<I>,
    x: &Annoted<BoolExpr<M, I>>,
) -> Json {
    ab(files, f_mix, f_id, x)
}

/// `Alg_expr.e_to_yojson ~filenames f_mix f_id`. `files` is the
/// file-name index (see `Loc::to_compact_yojson`).
pub fn e_to_yojson<M, I>(files: &[String], f_mix: ToJson<M>, f_id: ToJson<I>, e: &AlgExpr<M, I>) -> Json {
    match e {
        AlgExpr::BinAlgOp(op, a, b) => {
            Json::List(vec![op.to_json(), ae(files, f_mix, f_id, a), ae(files, f_mix, f_id, b)])
        }
        AlgExpr::UnAlgOp(op, a) => Json::List(vec![op.to_json(), ae(files, f_mix, f_id, a)]),
        AlgExpr::StateAlgOp(op) => op.to_json(),
        AlgExpr::AlgVar(i) => Json::List(vec![Json::str("VAR"), f_id(i)]),
        AlgExpr::KappaInstance(cc) => Json::List(vec![Json::str("MIX"), f_mix(cc)]),
        AlgExpr::TokenId(i) => Json::List(vec![Json::str("TOKEN"), f_id(i)]),
        AlgExpr::Const(n) => n.to_yojson(),
        AlgExpr::If(c, y, n) => Json::List(vec![
            Json::str("IF"),
            ab(files, f_mix, f_id, c),
            ae(files, f_mix, f_id, y),
            ae(files, f_mix, f_id, n),
        ]),
        AlgExpr::DiffToken(e, t) => Json::List(vec![Json::str("DIFF_TOKEN"), ae(files, f_mix, f_id, e), f_id(t)]),
        AlgExpr::DiffKappaInstance(e, m) => {
            Json::List(vec![Json::str("DIFF_MIXTURE"), ae(files, f_mix, f_id, e), f_mix(m)])
        }
    }
}

/// `Alg_expr.bool_to_yojson ~filenames f_mix f_id`.
pub fn bool_to_yojson<M, I>(files: &[String], f_mix: ToJson<M>, f_id: ToJson<I>, b: &BoolExpr<M, I>) -> Json {
    match b {
        BoolExpr::True => Json::Bool(true),
        BoolExpr::False => Json::Bool(false),
        BoolExpr::UnBoolOp(op, a) => Json::List(vec![op.to_json(), ab(files, f_mix, f_id, a)]),
        BoolExpr::BinBoolOp(op, a, b) => {
            Json::List(vec![op.to_json(), ab(files, f_mix, f_id, a), ab(files, f_mix, f_id, b)])
        }
        BoolExpr::CompareOp(op, a, b) => {
            Json::List(vec![op.to_json(), ae(files, f_mix, f_id, a), ae(files, f_mix, f_id, b)])
        }
    }
}

fn re<M, I>(filenames: &[Rc<str>], f_mix: OfJson<M>, f_id: OfJson<I>, j: &Json) -> JResult<AnnotE<M, I>> {
    annoted_of_yojson(filenames, j, |x| e_of_yojson(filenames, f_mix, f_id, x)).map(Box::new)
}

fn rb<M, I>(filenames: &[Rc<str>], f_mix: OfJson<M>, f_id: OfJson<I>, j: &Json) -> JResult<AnnotB<M, I>> {
    annoted_of_yojson(filenames, j, |x| bool_of_yojson(filenames, f_mix, f_id, x)).map(Box::new)
}

/// `Loc.annoted_of_yojson (Alg_expr.e_of_yojson ...)`.
pub fn annoted_e_of_yojson<M, I>(
    filenames: &[Rc<str>],
    f_mix: OfJson<M>,
    f_id: OfJson<I>,
    j: &Json,
) -> JResult<Annoted<AlgExpr<M, I>>> {
    annoted_of_yojson(filenames, j, |x| e_of_yojson(filenames, f_mix, f_id, x))
}

/// `Loc.annoted_of_yojson (Alg_expr.bool_of_yojson ...)`.
pub fn annoted_bool_of_yojson<M, I>(
    filenames: &[Rc<str>],
    f_mix: OfJson<M>,
    f_id: OfJson<I>,
    j: &Json,
) -> JResult<Annoted<BoolExpr<M, I>>> {
    annoted_of_yojson(filenames, j, |x| bool_of_yojson(filenames, f_mix, f_id, x))
}

/// `Alg_expr.e_of_yojson`, with OCaml's pattern order: any 3-element list
/// that is not `DIFF_MIXTURE`/`DIFF_TOKEN` is a `BIN_ALG_OP`, any 2-element
/// list that is not `VAR`/`TOKEN`/`MIX` is a `UN_ALG_OP`; everything else is
/// tried as a state operator, then as an `Nbr`.
pub fn e_of_yojson<M, I>(
    filenames: &[Rc<str>],
    f_mix: OfJson<M>,
    f_id: OfJson<I>,
    j: &Json,
) -> JResult<AlgExpr<M, I>> {
    let is = |x: &Json, s: &str| matches!(x, Json::String(t) if t == s);
    match j {
        Json::List(l) if l.len() == 3 && is(&l[0], "DIFF_MIXTURE") => {
            Ok(AlgExpr::DiffKappaInstance(re(filenames, f_mix, f_id, &l[1])?, f_mix(&l[2])?))
        }
        Json::List(l) if l.len() == 3 && is(&l[0], "DIFF_TOKEN") => {
            Ok(AlgExpr::DiffToken(re(filenames, f_mix, f_id, &l[1])?, f_id(&l[2])?))
        }
        Json::List(l) if l.len() == 3 => Ok(AlgExpr::BinAlgOp(
            BinAlgOp::of_json(&l[0])?,
            re(filenames, f_mix, f_id, &l[1])?,
            re(filenames, f_mix, f_id, &l[2])?,
        )),
        Json::List(l) if l.len() == 2 && is(&l[0], "VAR") => Ok(AlgExpr::AlgVar(f_id(&l[1])?)),
        Json::List(l) if l.len() == 2 && is(&l[0], "TOKEN") => Ok(AlgExpr::TokenId(f_id(&l[1])?)),
        Json::List(l) if l.len() == 2 && is(&l[0], "MIX") => Ok(AlgExpr::KappaInstance(f_mix(&l[1])?)),
        Json::List(l) if l.len() == 2 => {
            Ok(AlgExpr::UnAlgOp(UnAlgOp::of_json(&l[0])?, re(filenames, f_mix, f_id, &l[1])?))
        }
        Json::List(l) if l.len() == 4 && is(&l[0], "IF") => Ok(AlgExpr::If(
            rb(filenames, f_mix, f_id, &l[1])?,
            re(filenames, f_mix, f_id, &l[2])?,
            re(filenames, f_mix, f_id, &l[3])?,
        )),
        x => match StateAlgOp::of_json(x) {
            Ok(op) => Ok(AlgExpr::StateAlgOp(op)),
            Err(_) => match Nbr::of_yojson(x) {
                Ok(n) => Ok(AlgExpr::Const(n)),
                Err(_) => Err(type_error("Invalid Alg_expr", x)),
            },
        },
    }
}

/// `Alg_expr.bool_of_yojson`: a 3-element list is a `BIN_BOOL_OP` if that
/// parses, else a `COMPARE_OP`.
pub fn bool_of_yojson<M, I>(
    filenames: &[Rc<str>],
    f_mix: OfJson<M>,
    f_id: OfJson<I>,
    j: &Json,
) -> JResult<BoolExpr<M, I>> {
    match j {
        Json::Bool(true) => Ok(BoolExpr::True),
        Json::Bool(false) => Ok(BoolExpr::False),
        Json::List(l) if l.len() == 2 => {
            Ok(BoolExpr::UnBoolOp(UnBoolOp::of_json(&l[0])?, rb(filenames, f_mix, f_id, &l[1])?))
        }
        Json::List(l) if l.len() == 3 => {
            let bin = || -> JResult<BoolExpr<M, I>> {
                Ok(BoolExpr::BinBoolOp(
                    BinBoolOp::of_json(&l[0])?,
                    rb(filenames, f_mix, f_id, &l[1])?,
                    rb(filenames, f_mix, f_id, &l[2])?,
                ))
            };
            let cmp = || -> JResult<BoolExpr<M, I>> {
                Ok(BoolExpr::CompareOp(
                    CompareOp::of_json(&l[0])?,
                    re(filenames, f_mix, f_id, &l[1])?,
                    re(filenames, f_mix, f_id, &l[2])?,
                ))
            };
            bin().or_else(|_| cmp()).map_err(|_| type_error("Incorrect bool expr", j))
        }
        x => Err(type_error("Incorrect bool_expr", x)),
    }
}

// ---------------------------------------------------------------------------
// Helpers and printers
// ---------------------------------------------------------------------------

/// `Alg_expr.has_mix` without `?var_decls` (variables have no mixture).
pub fn has_mix<M, I>(e: &AlgExpr<M, I>) -> bool {
    match e {
        AlgExpr::BinAlgOp(_, a, b) => has_mix(&a.0) || has_mix(&b.0),
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) | AlgExpr::DiffKappaInstance(a, _) => has_mix(&a.0),
        AlgExpr::StateAlgOp(_) | AlgExpr::Const(_) | AlgExpr::AlgVar(_) => false,
        AlgExpr::TokenId(_) | AlgExpr::KappaInstance(_) => true,
        AlgExpr::If(c, y, n) => has_mix(&y.0) || has_mix(&n.0) || bool_has_mix(&c.0),
    }
}

/// `Alg_expr.bool_has_mix` without `?var_decls`.
pub fn bool_has_mix<M, I>(b: &BoolExpr<M, I>) -> bool {
    match b {
        BoolExpr::True | BoolExpr::False => false,
        BoolExpr::CompareOp(_, a, b) => has_mix(&a.0) || has_mix(&b.0),
        BoolExpr::BinBoolOp(_, a, b) => bool_has_mix(&a.0) || bool_has_mix(&b.0),
        BoolExpr::UnBoolOp(_, a) => bool_has_mix(&a.0),
    }
}

/// The message of the `Failure` raised by `Alg_expr.map_on_mixture` on a
/// `DIFF_KAPPA_INSTANCE`.
pub const MAP_ON_MIXTURE_DIFF_FAILURE: &str =
    "Alg_expr.map_on_mixture doesn't know what to do of DIFF_KAPPA_INSTANCE";

/// `Alg_expr.map_on_mixture f`; `Err` is OCaml's `Failure` on a
/// `DIFF_KAPPA_INSTANCE` (the only failure, so evaluation order is moot).
pub fn map_on_mixture<M, I: Clone>(
    f: &mut dyn FnMut(&M) -> AlgExpr<M, I>,
    e: &Annoted<AlgExpr<M, I>>,
) -> Result<Annoted<AlgExpr<M, I>>, String> {
    let p = e.1.clone();
    let b = |x: Annoted<AlgExpr<M, I>>| Box::new(x);
    Ok((
        match &e.0 {
            AlgExpr::KappaInstance(i) => f(i),
            AlgExpr::DiffKappaInstance(..) => return Err(MAP_ON_MIXTURE_DIFF_FAILURE.to_string()),
            AlgExpr::Const(n) => AlgExpr::Const(*n),
            AlgExpr::AlgVar(v) => AlgExpr::AlgVar(v.clone()),
            AlgExpr::TokenId(v) => AlgExpr::TokenId(v.clone()),
            AlgExpr::DiffToken(a, i) => AlgExpr::DiffToken(b(map_on_mixture(f, a)?), i.clone()),
            AlgExpr::StateAlgOp(o) => AlgExpr::StateAlgOp(*o),
            AlgExpr::BinAlgOp(o, x, y) => {
                let y = map_on_mixture(f, y)?;
                AlgExpr::BinAlgOp(*o, b(map_on_mixture(f, x)?), b(y))
            }
            AlgExpr::UnAlgOp(o, x) => AlgExpr::UnAlgOp(*o, b(map_on_mixture(f, x)?)),
            AlgExpr::If(c, x, y) => {
                let y = map_on_mixture(f, y)?;
                let x = map_on_mixture(f, x)?;
                AlgExpr::If(Box::new(map_bool_on_mixture(f, c)?), b(x), b(y))
            }
        },
        p,
    ))
}

/// `Alg_expr.map_bool_on_mixture f`.
pub fn map_bool_on_mixture<M, I: Clone>(
    f: &mut dyn FnMut(&M) -> AlgExpr<M, I>,
    e: &Annoted<BoolExpr<M, I>>,
) -> Result<Annoted<BoolExpr<M, I>>, String> {
    let p = e.1.clone();
    Ok((
        match &e.0 {
            BoolExpr::True => BoolExpr::True,
            BoolExpr::False => BoolExpr::False,
            BoolExpr::BinBoolOp(o, x, y) => {
                let y = map_bool_on_mixture(f, y)?;
                BoolExpr::BinBoolOp(*o, Box::new(map_bool_on_mixture(f, x)?), Box::new(y))
            }
            BoolExpr::UnBoolOp(o, x) => BoolExpr::UnBoolOp(*o, Box::new(map_bool_on_mixture(f, x)?)),
            BoolExpr::CompareOp(o, x, y) => {
                let y = map_on_mixture(f, y)?;
                BoolExpr::CompareOp(*o, Box::new(map_on_mixture(f, x)?), Box::new(y))
            }
        },
        p,
    ))
}

/// A `Format` printer of `'a`.
pub type Pr<'a, T> = &'a dyn Fn(&mut ocaml_compat::format::Formatter, &T);

/// `Alg_expr.print pr_mix pr_tok pr_var` (no boxes nor break hints: the
/// literals are printed as strings, which `Format` lays out identically).
pub fn print<M, I>(pr_mix: Pr<M>, pr_tok: Pr<I>, pr_var: Pr<I>, f: &mut ocaml_compat::format::Formatter, e: &AlgExpr<M, I>) {
    match e {
        AlgExpr::Const(n) => f.print_string(n.to_ocaml_string()),
        AlgExpr::AlgVar(l) => pr_var(f, l),
        AlgExpr::KappaInstance(m) => pr_mix(f, m),
        AlgExpr::TokenId(t) => {
            f.print_string("|");
            pr_tok(f, t);
            f.print_string("|");
        }
        AlgExpr::StateAlgOp(op) => f.print_string(op.to_ocaml_string()),
        AlgExpr::BinAlgOp(op, a, b) => {
            // Operator.print_bin_alg_op
            if matches!(op, kappa_ds::operator::BinAlgOp::Max | kappa_ds::operator::BinAlgOp::Min) {
                f.print_string(op.to_ocaml_string());
                f.print_string(" (");
                print(pr_mix, pr_tok, pr_var, f, &a.0);
                f.print_string(") (");
                print(pr_mix, pr_tok, pr_var, f, &b.0);
                f.print_string(")");
            } else {
                f.print_string("(");
                print(pr_mix, pr_tok, pr_var, f, &a.0);
                f.print_string(" ");
                f.print_string(op.to_ocaml_string());
                f.print_string(" ");
                print(pr_mix, pr_tok, pr_var, f, &b.0);
                f.print_string(")");
            }
        }
        AlgExpr::UnAlgOp(op, a) => {
            f.print_string(op.to_ocaml_string());
            f.print_string("(");
            print(pr_mix, pr_tok, pr_var, f, &a.0);
            f.print_string(")");
        }
        AlgExpr::If(c, y, n) => {
            print_bool(pr_mix, pr_tok, pr_var, f, &c.0);
            f.print_string(" [?] ");
            print(pr_mix, pr_tok, pr_var, f, &y.0);
            f.print_string(" [:] ");
            print(pr_mix, pr_tok, pr_var, f, &n.0);
        }
        AlgExpr::DiffToken(e, t) => {
            f.print_string("diff(");
            print(pr_mix, pr_tok, pr_var, f, &e.0);
            f.print_string(",");
            pr_tok(f, t);
            f.print_string(")");
        }
        AlgExpr::DiffKappaInstance(e, m) => {
            f.print_string("diff(");
            print(pr_mix, pr_tok, pr_var, f, &e.0);
            f.print_string(",");
            pr_mix(f, m);
            f.print_string(")");
        }
    }
}

/// `Alg_expr.print_bool pr_mix pr_tok pr_var`.
pub fn print_bool<M, I>(
    pr_mix: Pr<M>,
    pr_tok: Pr<I>,
    pr_var: Pr<I>,
    f: &mut ocaml_compat::format::Formatter,
    b: &BoolExpr<M, I>,
) {
    match b {
        BoolExpr::True => f.print_string("[true]"),
        BoolExpr::False => f.print_string("[false]"),
        BoolExpr::UnBoolOp(op, a) => {
            f.print_string(op.to_ocaml_string());
            f.print_string(" (");
            print_bool(pr_mix, pr_tok, pr_var, f, &a.0);
            f.print_string(")");
        }
        BoolExpr::BinBoolOp(op, a, b) => {
            f.print_string("(");
            print_bool(pr_mix, pr_tok, pr_var, f, &a.0);
            f.print_string(" ");
            f.print_string(op.to_ocaml_string());
            f.print_string(" ");
            print_bool(pr_mix, pr_tok, pr_var, f, &b.0);
            f.print_string(")");
        }
        BoolExpr::CompareOp(op, a, b) => {
            f.print_string("(");
            print(pr_mix, pr_tok, pr_var, f, &a.0);
            f.print_string(" ");
            f.print_string(op.to_ocaml_string());
            f.print_string(" ");
            print(pr_mix, pr_tok, pr_var, f, &b.0);
            f.print_string(")");
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use kappa_ds::json_read::{to_int, to_string};

    type E = AlgExpr<i64, String>;

    fn roundtrip(e: &Annoted<E>) {
        let files: Vec<String> = vec![String::new(), "f.ka".into()];
        let rc: Vec<Rc<str>> = files.iter().map(|s| Rc::from(s.as_str())).collect();
        let fm = |m: &i64| Json::Int(*m);
        let fi = |s: &String| Json::str(s.as_str());
        let j = annoted_e_to_yojson(&files, &fm, &fi, e);
        let back = annoted_e_of_yojson(&rc, &to_int, &to_string, &j).unwrap();
        assert_eq!(&back, e);
    }

    #[test]
    fn json_roundtrip() {
        let v = |s: &str| Box::new((E::AlgVar(s.into()), Loc::dummy()));
        let cond = BoolExpr::BinBoolOp(
            BinBoolOp::Or,
            Box::new((BoolExpr::CompareOp(CompareOp::Greater, v("a"), Box::new(int(3))), Loc::dummy())),
            Box::new((BoolExpr::UnBoolOp(UnBoolOp::Not, Box::new((BoolExpr::True, Loc::dummy()))), Loc::dummy())),
        );
        let e = E::If(
            Box::new((cond, Loc::dummy())),
            Box::new((E::BinAlgOp(BinAlgOp::Sum, v("x"), Box::new(float(2.5))), Loc::dummy())),
            Box::new((
                E::UnAlgOp(UnAlgOp::UMinus, Box::new((E::DiffToken(v("y"), "t".into()), Loc::dummy()))),
                Loc::dummy(),
            )),
        );
        roundtrip(&(e, Loc::dummy()));
        roundtrip(&(E::StateAlgOp(StateAlgOp::TimeVar), Loc::dummy()));
        roundtrip(&(E::Const(Nbr::I64(5)), Loc::dummy()));
        roundtrip(&(E::Const(Nbr::F(f64::INFINITY)), Loc::dummy()));
        roundtrip(&(E::KappaInstance(4), Loc::dummy()));
        roundtrip(&(E::DiffKappaInstance(v("z"), 7), Loc::dummy()));
    }
}
