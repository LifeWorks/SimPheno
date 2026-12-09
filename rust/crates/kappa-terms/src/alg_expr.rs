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
