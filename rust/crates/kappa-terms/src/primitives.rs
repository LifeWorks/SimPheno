//! The parts of `Primitives` (core/term/primitives.ml) the AST needs:
//! `print_expr`, `din_kind` and their JSON.

use crate::alg_expr::{annoted_e_of_yojson, annoted_e_to_yojson, AlgExpr, OfJson, ToJson};
use kappa_ds::json::Json;
use kappa_ds::json_read::{string_annoted_of_json, type_error, JResult};
use kappa_ds::loc::{string_annoted_to_json, Annoted};
use std::rc::Rc;

/// `'alg_expr Primitives.print_expr`.
#[derive(Debug, Clone, PartialEq)]
pub enum PrintExpr<A> {
    StrPexpr(Annoted<String>),
    AlgPexpr(Annoted<A>),
}

/// `Primitives.din_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DinKind {
    Absolute,
    Relative,
    Probability,
}

impl DinKind {
    /// `Primitives.din_kind_to_yojson`.
    pub fn to_yojson(self) -> Json {
        Json::str(match self {
            DinKind::Absolute => "ABSOLUTE",
            DinKind::Relative => "RELATIVE",
            DinKind::Probability => "PROBABILITY",
        })
    }

    /// `Primitives.din_kind_of_yojson`.
    pub fn of_yojson(j: &Json) -> JResult<DinKind> {
        match j {
            Json::String(s) if s == "ABSOLUTE" => Ok(DinKind::Absolute),
            Json::String(s) if s == "RELATIVE" => Ok(DinKind::Relative),
            Json::String(s) if s == "PROBABILITY" => Ok(DinKind::Probability),
            x => Err(type_error("Incorrect din_kind", x)),
        }
    }
}

/// `Primitives.print_expr_to_yojson ~filenames f_mix f_var`.
pub fn print_expr_to_yojson<M, I>(
    files: &[String],
    f_mix: ToJson<M>,
    f_var: ToJson<I>,
    p: &PrintExpr<AlgExpr<M, I>>,
) -> Json {
    match p {
        PrintExpr::StrPexpr(s) => string_annoted_to_json(files, s),
        PrintExpr::AlgPexpr(a) => Json::assoc(vec![("A", annoted_e_to_yojson(files, f_mix, f_var, a))]),
    }
}

/// `Primitives.print_expr_of_yojson ~filenames f_mix f_var`.
pub fn print_expr_of_yojson<M, I>(
    filenames: &[Rc<str>],
    f_mix: OfJson<M>,
    f_var: OfJson<I>,
    j: &Json,
) -> JResult<PrintExpr<AlgExpr<M, I>>> {
    match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == "A" => annoted_e_of_yojson(filenames, f_mix, f_var, &l[0].1)
            .map(PrintExpr::AlgPexpr)
            .map_err(|_| type_error("Incorrect print expr", &l[0].1)),
        x => string_annoted_of_json(filenames, x)
            .map(PrintExpr::StrPexpr)
            .map_err(|_| type_error("Incorrect print expr", x)),
    }
}

/// `Primitives.Transformation` (types, `to_yojson`, `rename`).
pub mod transformation {
    use crate::instantiation::Site;
    use crate::matching::Place;
    use kappa_ds::error::KResult;
    use kappa_ds::json::Json;
    use kappa_ds::renaming::Renaming;

    /// `'a Transformation.t`
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum Transformation<A> {
        Agent(A),
        Freed(Site<A>),
        Linked(Site<A>, Site<A>),
        NegativeWhatEver(Site<A>),
        PositiveInternalized(A, usize, usize),
        NegativeInternalized(Site<A>),
    }

    impl Transformation<Place> {
        /// `Transformation.to_yojson`
        pub fn to_yojson(&self) -> Json {
            let i = |n: usize| Json::Int(n as i64);
            let (k, v) = match self {
                Transformation::Agent(a) => return Json::assoc(vec![("Agent", a.to_yojson())]),
                Transformation::Freed((a, s)) => ("Freed", vec![a.to_yojson(), i(*s)]),
                Transformation::Linked((a, s), (b, t)) => ("Linked", vec![a.to_yojson(), i(*s), b.to_yojson(), i(*t)]),
                Transformation::NegativeWhatEver((a, s)) => ("NegativeWhatEver", vec![a.to_yojson(), i(*s)]),
                Transformation::PositiveInternalized(a, s, v) => {
                    ("PositiveInternalized", vec![a.to_yojson(), i(*s), i(*v)])
                }
                Transformation::NegativeInternalized((a, s)) => ("NegativeInternalized", vec![a.to_yojson(), i(*s)]),
            };
            Json::assoc(vec![(k, Json::List(v))])
        }

        /// `Transformation.rename ~debug_mode id inj`
        pub fn rename(&self, debug_mode: bool, id: usize, inj: &Renaming) -> KResult<Self> {
            let r = |p: &Place| p.rename(debug_mode, id, inj);
            Ok(match self {
                Transformation::Freed((p, s)) => Transformation::Freed((r(p)?, *s)),
                Transformation::NegativeWhatEver((p, s)) => Transformation::NegativeWhatEver((r(p)?, *s)),
                Transformation::Linked((p1, s1), (p2, s2)) => {
                    let p1 = r(p1)?;
                    Transformation::Linked((p1, *s1), (r(p2)?, *s2))
                }
                Transformation::PositiveInternalized(p, s, i) => Transformation::PositiveInternalized(r(p)?, *s, *i),
                Transformation::NegativeInternalized((p, s)) => Transformation::NegativeInternalized((r(p)?, *s)),
                Transformation::Agent(p) => Transformation::Agent(r(p)?),
            })
        }
    }
}
