//! Port of the types and JSON of `Alg_expr` (core/term/alg_expr.ml):
//! `('mix, 'id) e` is [`AlgExpr<M, I>`], `('mix, 'id) bool` is [`BoolExpr<M, I>`].

use kappa_ds::json::Json;
use kappa_ds::json_read::{annoted_of_yojson, is_type_error, type_error, JResult};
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
        // OCaml evaluates the components of a constructor right to left
        Json::List(l) if l.len() == 3 && is(&l[0], "DIFF_MIXTURE") => {
            let m = f_mix(&l[2])?;
            Ok(AlgExpr::DiffKappaInstance(re(filenames, f_mix, f_id, &l[1])?, m))
        }
        Json::List(l) if l.len() == 3 && is(&l[0], "DIFF_TOKEN") => {
            let t = f_id(&l[2])?;
            Ok(AlgExpr::DiffToken(re(filenames, f_mix, f_id, &l[1])?, t))
        }
        Json::List(l) if l.len() == 3 => {
            let b = re(filenames, f_mix, f_id, &l[2])?;
            let a = re(filenames, f_mix, f_id, &l[1])?;
            Ok(AlgExpr::BinAlgOp(BinAlgOp::of_json(&l[0])?, a, b))
        }
        Json::List(l) if l.len() == 2 && is(&l[0], "VAR") => Ok(AlgExpr::AlgVar(f_id(&l[1])?)),
        Json::List(l) if l.len() == 2 && is(&l[0], "TOKEN") => Ok(AlgExpr::TokenId(f_id(&l[1])?)),
        Json::List(l) if l.len() == 2 && is(&l[0], "MIX") => Ok(AlgExpr::KappaInstance(f_mix(&l[1])?)),
        Json::List(l) if l.len() == 2 => {
            let a = re(filenames, f_mix, f_id, &l[1])?;
            Ok(AlgExpr::UnAlgOp(UnAlgOp::of_json(&l[0])?, a))
        }
        Json::List(l) if l.len() == 4 && is(&l[0], "IF") => {
            let no = re(filenames, f_mix, f_id, &l[3])?;
            let yes = re(filenames, f_mix, f_id, &l[2])?;
            Ok(AlgExpr::If(rb(filenames, f_mix, f_id, &l[1])?, yes, no))
        }
        x => match StateAlgOp::of_json(x) {
            Ok(op) => Ok(AlgExpr::StateAlgOp(op)),
            Err(e) if !is_type_error(&e) => Err(e),
            Err(_) => match Nbr::of_yojson(x) {
                Ok(n) => Ok(AlgExpr::Const(n)),
                Err(e) if !is_type_error(&e) => Err(e),
                Err(_) => Err(type_error("Invalid Alg_expr", x)),
            },
        },
    }
}

/// `Alg_expr.bool_of_yojson`: a 3-element list is a `BIN_BOOL_OP` if that
/// parses (a `Type_error` anywhere inside makes it a `COMPARE_OP`).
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
            let a = rb(filenames, f_mix, f_id, &l[1])?;
            Ok(BoolExpr::UnBoolOp(UnBoolOp::of_json(&l[0])?, a))
        }
        Json::List(l) if l.len() == 3 => {
            let bin = || -> JResult<BoolExpr<M, I>> {
                let b = rb(filenames, f_mix, f_id, &l[2])?;
                let a = rb(filenames, f_mix, f_id, &l[1])?;
                Ok(BoolExpr::BinBoolOp(BinBoolOp::of_json(&l[0])?, a, b))
            };
            let cmp = || -> JResult<BoolExpr<M, I>> {
                let b = re(filenames, f_mix, f_id, &l[2])?;
                let a = re(filenames, f_mix, f_id, &l[1])?;
                Ok(BoolExpr::CompareOp(CompareOp::of_json(&l[0])?, a, b))
            };
            match bin() {
                Err(e) if is_type_error(&e) => match cmp() {
                    Err(e) if is_type_error(&e) => Err(type_error("Incorrect bool expr", j)),
                    r => r,
                },
                r => r,
            }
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



/// A fallible `Format` printer of `'a` (OCaml printers that may raise).
pub type TPr<'a, T> = &'a dyn Fn(&mut ocaml_compat::format::Formatter, &T) -> kappa_ds::error::KResult<()>;

/// [`print`] with fallible leaf printers (the first exception stops, with
/// what was printed so far left in the formatter, as in OCaml).
pub fn try_print<M, I>(
    pr_mix: TPr<M>,
    pr_tok: TPr<I>,
    pr_var: TPr<I>,
    f: &mut ocaml_compat::format::Formatter,
    e: &AlgExpr<M, I>,
) -> kappa_ds::error::KResult<()> {
    let p = |f: &mut ocaml_compat::format::Formatter, x: &AlgExpr<M, I>| try_print(pr_mix, pr_tok, pr_var, f, x);
    match e {
        AlgExpr::Const(n) => f.print_string(n.to_ocaml_string()),
        AlgExpr::AlgVar(l) => pr_var(f, l)?,
        AlgExpr::KappaInstance(m) => pr_mix(f, m)?,
        AlgExpr::TokenId(t) => {
            f.print_string("|");
            pr_tok(f, t)?;
            f.print_string("|");
        }
        AlgExpr::StateAlgOp(op) => f.print_string(op.to_ocaml_string()),
        AlgExpr::BinAlgOp(op, a, b) => {
            if matches!(op, kappa_ds::operator::BinAlgOp::Max | kappa_ds::operator::BinAlgOp::Min) {
                f.print_string(op.to_ocaml_string());
                f.print_string(" (");
                p(f, &a.0)?;
                f.print_string(") (");
                p(f, &b.0)?;
                f.print_string(")");
            } else {
                f.print_string("(");
                p(f, &a.0)?;
                f.print_string(" ");
                f.print_string(op.to_ocaml_string());
                f.print_string(" ");
                p(f, &b.0)?;
                f.print_string(")");
            }
        }
        AlgExpr::UnAlgOp(op, a) => {
            f.print_string(op.to_ocaml_string());
            f.print_string("(");
            p(f, &a.0)?;
            f.print_string(")");
        }
        AlgExpr::If(c, y, n) => {
            try_print_bool(pr_mix, pr_tok, pr_var, f, &c.0)?;
            f.print_string(" [?] ");
            p(f, &y.0)?;
            f.print_string(" [:] ");
            p(f, &n.0)?;
        }
        AlgExpr::DiffToken(e, t) => {
            f.print_string("diff(");
            p(f, &e.0)?;
            f.print_string(",");
            pr_tok(f, t)?;
            f.print_string(")");
        }
        AlgExpr::DiffKappaInstance(e, m) => {
            f.print_string("diff(");
            p(f, &e.0)?;
            f.print_string(",");
            pr_mix(f, m)?;
            f.print_string(")");
        }
    }
    Ok(())
}

/// [`print_bool`] with fallible leaf printers.
pub fn try_print_bool<M, I>(
    pr_mix: TPr<M>,
    pr_tok: TPr<I>,
    pr_var: TPr<I>,
    f: &mut ocaml_compat::format::Formatter,
    b: &BoolExpr<M, I>,
) -> kappa_ds::error::KResult<()> {
    match b {
        BoolExpr::True => f.print_string("[true]"),
        BoolExpr::False => f.print_string("[false]"),
        BoolExpr::UnBoolOp(op, a) => {
            f.print_string(op.to_ocaml_string());
            f.print_string(" (");
            try_print_bool(pr_mix, pr_tok, pr_var, f, &a.0)?;
            f.print_string(")");
        }
        BoolExpr::BinBoolOp(op, a, b) => {
            f.print_string("(");
            try_print_bool(pr_mix, pr_tok, pr_var, f, &a.0)?;
            f.print_string(" ");
            f.print_string(op.to_ocaml_string());
            f.print_string(" ");
            try_print_bool(pr_mix, pr_tok, pr_var, f, &b.0)?;
            f.print_string(")");
        }
        BoolExpr::CompareOp(op, a, b) => {
            f.print_string("(");
            try_print(pr_mix, pr_tok, pr_var, f, &a.0)?;
            f.print_string(" ");
            f.print_string(op.to_ocaml_string());
            f.print_string(" ");
            try_print(pr_mix, pr_tok, pr_var, f, &b.0)?;
            f.print_string(")");
        }
    }
    Ok(())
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

// ---------------------------------------------------------------------------
// Dependencies, constant propagation (compile time)
// ---------------------------------------------------------------------------

use crate::pattern::DepSet;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::nbr::NbrError;
use kappa_ds::operator::RevDep;
use ocaml_compat::format::Formatter;

/// The `~warning` callback: a location and a `Format` printer.
pub type Warning<'a> = dyn FnMut(&Loc, &mut dyn FnMut(&mut Formatter)) + 'a;

/// An escaping `Nbr` exception as a [`KappaError`].
pub fn nbr_error(e: NbrError) -> KappaError {
    match e {
        NbrError::DivisionByZero => KappaError::Exn("Division_by_zero".into()),
        NbrError::InvalidArgument(s) => KappaError::InvalidArgument(s.into()),
        NbrError::Failure(s) => KappaError::Failure(s.into()),
    }
}

/// The dependency tuple `(in_t, in_e, toks_d, out)` of `Alg_expr.add_dep`.
/// OCaml's arrays `toks_d`/`out` are mutated in place and shared by every
/// tuple derived from one another; the sets are functional.
#[derive(Debug, Clone)]
pub struct AlgDeps {
    pub in_t: DepSet,
    pub in_e: DepSet,
    pub toks_d: Vec<DepSet>,
    pub out: Vec<DepSet>,
}

fn add_at(v: &mut [DepSet], i: usize, d: RevDep) -> KResult<()> {
    let s = v.get_mut(i).ok_or_else(KappaError::index_out_of_bounds)?;
    *s = s.add(d);
    Ok(())
}

/// `Alg_expr.add_dep x d e`.
pub fn add_dep<M>(x: &mut AlgDeps, d: RevDep, e: &Annoted<AlgExpr<M, usize>>) -> KResult<()> {
    match &e.0 {
        AlgExpr::BinAlgOp(_, a, b) => {
            add_dep(x, d, a)?;
            add_dep(x, d, b)
        }
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) | AlgExpr::DiffKappaInstance(a, _) => add_dep(x, d, a),
        AlgExpr::AlgVar(j) => add_at(&mut x.out, *j, d),
        AlgExpr::KappaInstance(_) | AlgExpr::Const(_) => Ok(()),
        AlgExpr::TokenId(i) => add_at(&mut x.toks_d, *i, d),
        AlgExpr::If(c, y, n) => {
            add_dep_bool(x, d, c)?;
            add_dep(x, d, y)?;
            add_dep(x, d, n)
        }
        AlgExpr::StateAlgOp(op) => {
            match op {
                StateAlgOp::EmaxVar | StateAlgOp::TmaxVar => {}
                StateAlgOp::TimeVar => x.in_t = x.in_t.add(d),
                StateAlgOp::CpuTime | StateAlgOp::EventVar | StateAlgOp::NullEventVar => x.in_e = x.in_e.add(d),
            }
            Ok(())
        }
    }
}

/// `Alg_expr.add_dep_bool x d e`.
pub fn add_dep_bool<M>(x: &mut AlgDeps, d: RevDep, e: &Annoted<BoolExpr<M, usize>>) -> KResult<()> {
    match &e.0 {
        BoolExpr::True | BoolExpr::False => Ok(()),
        BoolExpr::UnBoolOp(_, a) => add_dep_bool(x, d, a),
        BoolExpr::BinBoolOp(_, a, b) => {
            add_dep_bool(x, d, a)?;
            add_dep_bool(x, d, b)
        }
        BoolExpr::CompareOp(_, a, b) => {
            add_dep(x, d, a)?;
            add_dep(x, d, b)
        }
    }
}

/// `Alg_expr.setup_alg_vars_rev_dep toks vars` (`n_toks = NamedDecls.size toks`).
pub fn setup_alg_vars_rev_dep<M, N>(n_toks: usize, vars: &[(N, Annoted<AlgExpr<M, usize>>)]) -> KResult<AlgDeps> {
    let mut x = AlgDeps {
        in_t: DepSet::empty(),
        in_e: DepSet::empty(),
        toks_d: vec![DepSet::empty(); n_toks],
        out: vec![DepSet::empty(); vars.len()],
    };
    for (i, (_, y)) in vars.iter().enumerate() {
        add_dep(&mut x, RevDep::Alg(i as i64), y)?;
    }
    Ok(x)
}

/// A variable lookup for [`has_mix_vd`] (`Model.get_alg env`).
pub type VarDecls<'a, N> = &'a dyn Fn(usize) -> KResult<&'a AlgExpr<N, usize>>;

/// `Alg_expr.has_mix ~var_decls e`.
pub fn has_mix_vd<M, N>(vd: VarDecls<'_, N>, e: &AlgExpr<M, usize>) -> KResult<bool> {
    Ok(match e {
        AlgExpr::BinAlgOp(_, a, b) => has_mix_vd(vd, &a.0)? || has_mix_vd(vd, &b.0)?,
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) | AlgExpr::DiffKappaInstance(a, _) => has_mix_vd(vd, &a.0)?,
        AlgExpr::StateAlgOp(_) | AlgExpr::Const(_) => false,
        AlgExpr::TokenId(_) | AlgExpr::KappaInstance(_) => true,
        AlgExpr::If(c, y, n) => has_mix_vd(vd, &y.0)? || has_mix_vd(vd, &n.0)? || bool_has_mix_vd(vd, &c.0)?,
        AlgExpr::AlgVar(i) => has_mix_vd::<N, N>(vd, vd(*i)?)?,
    })
}

/// `Alg_expr.bool_has_mix ~var_decls b`.
pub fn bool_has_mix_vd<M, N>(vd: VarDecls<'_, N>, b: &BoolExpr<M, usize>) -> KResult<bool> {
    Ok(match b {
        BoolExpr::True | BoolExpr::False => false,
        BoolExpr::CompareOp(_, a, b) => has_mix_vd(vd, &a.0)? || has_mix_vd(vd, &b.0)?,
        BoolExpr::BinBoolOp(_, a, b) => bool_has_mix_vd(vd, &a.0)? || bool_has_mix_vd(vd, &b.0)?,
        BoolExpr::UnBoolOp(_, a) => bool_has_mix_vd(vd, &a.0)?,
    })
}

/// `Alg_expr.has_progress_dep ~only_time (in_t, _, _, deps) e`.
pub fn has_progress_dep<M>(only_time: bool, in_t: &DepSet, deps: &[DepSet], e: &Annoted<AlgExpr<M, usize>>) -> KResult<bool> {
    Ok(match &e.0 {
        AlgExpr::BinAlgOp(_, a, b) => {
            has_progress_dep(only_time, in_t, deps, a)? || has_progress_dep(only_time, in_t, deps, b)?
        }
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) | AlgExpr::DiffKappaInstance(a, _) => {
            has_progress_dep(only_time, in_t, deps, a)?
        }
        AlgExpr::KappaInstance(_) | AlgExpr::TokenId(_) | AlgExpr::Const(_) => false,
        AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => true,
        AlgExpr::StateAlgOp(StateAlgOp::EventVar) => !only_time,
        AlgExpr::StateAlgOp(_) => false,
        AlgExpr::AlgVar(i) => progress_aux(in_t, deps, *i as i64)?,
        AlgExpr::If(c, y, n) => {
            bool_has_progress_dep(only_time, in_t, deps, c)?
                || has_progress_dep(only_time, in_t, deps, y)?
                || has_progress_dep(only_time, in_t, deps, n)?
        }
    })
}

fn progress_aux(in_t: &DepSet, deps: &[DepSet], j: i64) -> KResult<bool> {
    if in_t.mem(&RevDep::Alg(j)) {
        return Ok(true);
    }
    let s = usize::try_from(j).ok().and_then(|j| deps.get(j)).ok_or_else(KappaError::index_out_of_bounds)?;
    // `DepSet.exists` scans in increasing order
    for d in s.elements() {
        if let RevDep::Alg(k) = d {
            if progress_aux(in_t, deps, k)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// `Alg_expr.bool_has_progress_dep ~only_time vars_deps b`.
pub fn bool_has_progress_dep<M>(
    only_time: bool,
    in_t: &DepSet,
    deps: &[DepSet],
    b: &Annoted<BoolExpr<M, usize>>,
) -> KResult<bool> {
    Ok(match &b.0 {
        BoolExpr::True | BoolExpr::False => false,
        BoolExpr::CompareOp(_, a, b) => {
            has_progress_dep(only_time, in_t, deps, a)? || has_progress_dep(only_time, in_t, deps, b)?
        }
        BoolExpr::BinBoolOp(_, a, b) => {
            bool_has_progress_dep(only_time, in_t, deps, a)? || bool_has_progress_dep(only_time, in_t, deps, b)?
        }
        BoolExpr::UnBoolOp(_, a) => bool_has_progress_dep(only_time, in_t, deps, a)?,
    })
}

/// The context of `Alg_expr.propagate_constant ~warning ?max_time
/// ?max_events ~updated_vars ~vars`.
///
/// Evaluation order (warnings are observable): the operands of
/// `BIN_ALG_OP` left to right (OCaml `match (a, b) with` binds the tuple
/// components in order), the branches of a non-constant `IF` **no then
/// yes** (constructor arguments are evaluated right to left).
pub struct Propagate<'a, 'w, M> {
    pub warning: &'a mut Warning<'w>,
    pub max_time: Option<f64>,
    pub max_events: Option<i64>,
    pub updated_vars: &'a [usize],
    /// `vars.(i)` is `(name, value)`; only the value is read
    pub vars: &'a Vars<M>,
}

/// `vars` of `propagate_constant`: `(name, value)` per variable.
pub type Vars<M> = [(Annoted<String>, Annoted<AlgExpr<M, usize>>)];

impl<M: Clone> Propagate<'_, '_, M> {
    /// `Alg_expr.propagate_constant`
    pub fn alg(&mut self, e: &Annoted<AlgExpr<M, usize>>) -> KResult<Annoted<AlgExpr<M, usize>>> {
        let pos = &e.1;
        Ok(match &e.0 {
            AlgExpr::BinAlgOp(op, a, b) => {
                let a2 = self.alg(a)?;
                let b2 = self.alg(b)?;
                match (&a2.0, &b2.0) {
                    (AlgExpr::Const(c1), AlgExpr::Const(c2)) => {
                        (AlgExpr::Const(Nbr::of_bin_alg_op(*op, *c1, *c2).map_err(nbr_error)?), pos.clone())
                    }
                    _ => (AlgExpr::BinAlgOp(*op, Box::new(a2), Box::new(b2)), pos.clone()),
                }
            }
            AlgExpr::UnAlgOp(op, a) => {
                let a2 = self.alg(a)?;
                match &a2.0 {
                    AlgExpr::Const(c) => (AlgExpr::Const(Nbr::of_un_alg_op(*op, *c).map_err(nbr_error)?), pos.clone()),
                    _ => (AlgExpr::UnAlgOp(*op, Box::new(a2)), pos.clone()),
                }
            }
            AlgExpr::DiffToken(a, t) => {
                let a2 = self.alg(a)?;
                match &a2.0 {
                    AlgExpr::Const(_) => (AlgExpr::Const(Nbr::I(0)), pos.clone()),
                    _ => (AlgExpr::DiffToken(Box::new(a2), *t), pos.clone()),
                }
            }
            AlgExpr::DiffKappaInstance(a, m) => {
                let a2 = self.alg(a)?;
                match &a2.0 {
                    AlgExpr::Const(_) => (AlgExpr::Const(Nbr::I(0)), pos.clone()),
                    _ => (AlgExpr::DiffKappaInstance(Box::new(a2), m.clone()), pos.clone()),
                }
            }
            AlgExpr::StateAlgOp(StateAlgOp::EmaxVar) => {
                let n = match self.max_events {
                    Some(n) => Nbr::I(n),
                    None => {
                        (self.warning)(pos, &mut |f: &mut Formatter| {
                            f.print_string("[Emax] constant is evaluated to infinity")
                        });
                        Nbr::F(f64::INFINITY)
                    }
                };
                (AlgExpr::Const(n), pos.clone())
            }
            AlgExpr::StateAlgOp(StateAlgOp::TmaxVar) => {
                let n = match self.max_time {
                    Some(t) => Nbr::F(t),
                    None => {
                        (self.warning)(pos, &mut |f: &mut Formatter| {
                            f.print_string("[Tmax] constant is evaluated to infinity")
                        });
                        Nbr::F(f64::INFINITY)
                    }
                };
                (AlgExpr::Const(n), pos.clone())
            }
            AlgExpr::StateAlgOp(_) => e.clone(),
            AlgExpr::AlgVar(i) => {
                if self.updated_vars.contains(i) {
                    e.clone()
                } else {
                    let (_, (y, _)) = self.vars.get(*i).ok_or_else(KappaError::index_out_of_bounds)?;
                    match y {
                        AlgExpr::Const(_) | AlgExpr::AlgVar(_) => (y.clone(), pos.clone()),
                        _ => e.clone(),
                    }
                }
            }
            AlgExpr::KappaInstance(_) | AlgExpr::TokenId(_) | AlgExpr::Const(_) => e.clone(),
            AlgExpr::If(c, y, n) => {
                let c2 = self.bool_(c)?;
                match c2.0 {
                    BoolExpr::True => self.alg(y)?,
                    BoolExpr::False => self.alg(n)?,
                    _ => {
                        let n2 = self.alg(n)?;
                        let y2 = self.alg(y)?;
                        (AlgExpr::If(Box::new(c2), Box::new(y2), Box::new(n2)), pos.clone())
                    }
                }
            }
        })
    }

    /// `Alg_expr.propagate_constant_bool`
    pub fn bool_(&mut self, e: &Annoted<BoolExpr<M, usize>>) -> KResult<Annoted<BoolExpr<M, usize>>> {
        let pos = &e.1;
        let is_const = |b: &BoolExpr<M, usize>| match b {
            BoolExpr::True => Some(true),
            BoolExpr::False => Some(false),
            _ => None,
        };
        Ok(match &e.0 {
            BoolExpr::True | BoolExpr::False => e.clone(),
            BoolExpr::UnBoolOp(op, a) => {
                let a2 = self.bool_(a)?;
                match is_const(&a2.0) {
                    Some(true) => (BoolExpr::False, pos.clone()),
                    Some(false) => (BoolExpr::True, pos.clone()),
                    None => (BoolExpr::UnBoolOp(*op, Box::new(a2)), pos.clone()),
                }
            }
            BoolExpr::BinBoolOp(op, a, b) => {
                let a2 = self.bool_(a)?;
                let or = *op == BinBoolOp::Or;
                match is_const(&a2.0) {
                    Some(true) if or => (BoolExpr::True, pos.clone()),
                    Some(false) if !or => (BoolExpr::False, pos.clone()),
                    Some(_) => self.bool_(b)?,
                    None => {
                        let b2 = self.bool_(b)?;
                        match is_const(&b2.0) {
                            Some(true) if or => (BoolExpr::True, pos.clone()),
                            Some(false) if !or => (BoolExpr::False, pos.clone()),
                            Some(_) => a2,
                            None => (BoolExpr::BinBoolOp(*op, Box::new(a2), Box::new(b2)), pos.clone()),
                        }
                    }
                }
            }
            BoolExpr::CompareOp(op, a, b) => {
                let a2 = self.alg(a)?;
                let b2 = self.alg(b)?;
                match (&a2.0, &b2.0) {
                    (AlgExpr::Const(n1), AlgExpr::Const(n2)) => {
                        if Nbr::of_compare_op(*op, *n1, *n2) {
                            (BoolExpr::True, pos.clone())
                        } else {
                            (BoolExpr::False, pos.clone())
                        }
                    }
                    _ => (BoolExpr::CompareOp(*op, Box::new(a2), Box::new(b2)), pos.clone()),
                }
            }
        })
    }
}
