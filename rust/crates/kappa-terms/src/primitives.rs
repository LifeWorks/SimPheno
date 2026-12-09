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
