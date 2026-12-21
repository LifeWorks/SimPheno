//! Port of core/odes/sbml_backend.ml (the SBML and DOTNET printers).
//!
//! `logger` is an [`sig::T`], `logger_err` a `Loggers.t`. Continuations
//! (`cont`, `f`) return `KResult<()>` so that the OCaml exceptions they
//! raise propagate. OCaml evaluates function arguments right to left; the
//! port follows that order where an argument has a side effect (fresh
//! meta ids) or may raise.

use crate::alg_expr_extra::is_constant;
use crate::network_handler::T as Handler;
use crate::ode_loggers_sig::{self as sig, Variable as V};
use crate::{ofprintf, BExpr, Expr};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, BinBoolOp, StateAlgOp, UnAlgOp};
use kappa_logging::loggers::{self, Encoding, Logger};
use kappa_terms::alg_expr::{nbr_error, AlgExpr, BoolExpr};
use std::collections::{BTreeMap, BTreeSet};

/// A continuation `fun logger logger_err -> ...`
pub type Cont<'a> = &'a dyn Fn(&sig::T, &Logger) -> KResult<()>;

/// OCaml's `__POS__`: (file, line, first column, last column)
pub type Pos = (&'static str, i64, i64, i64);

const FILE: &str = "core/odes/sbml_backend.ml";

fn ne(r: Result<Nbr, kappa_ds::nbr::NbrError>) -> KResult<Nbr> {
    r.map_err(nbr_error)
}

/// `print_comment logger_fmt logger_buf s`
pub fn print_comment(logger_fmt: &sig::T, logger_buf: &Logger, s: &str) {
    match sig::get_encoding_format(logger_fmt) {
        Encoding::Dotnet => {
            kappa_logging::lfprintf!(logger_buf, "# %s", s);
            loggers::print_newline(logger_buf);
        }
        Encoding::Sbml => {
            kappa_logging::lfprintf!(logger_buf, "<!-- %s -->", s);
            loggers::print_newline(logger_buf);
        }
        _ => {}
    }
}

fn warn_with_pos(pos: Pos, loc: &str, m: &str, logger: &sig::T, logger_err: &Logger) {
    let (a, b, c, d) = pos;
    let s = format!("{loc}{m} {a} {b} {c} {d}");
    ocaml_compat::stdio::print_out(format!("{s}\n"));
    print_comment(logger, logger_err, &s)
}

fn warn_without_pos(loc: &str, m: &str, logger: &sig::T, logger_err: &Logger) {
    let s = format!("{loc}{m}");
    ocaml_compat::stdio::print_out(format!("{s}\n"));
    print_comment(logger, logger_err, &s)
}

/// `warn ?pos loc m logger logger_err`
pub fn warn(pos: Option<Pos>, loc: &str, m: &str, logger: &sig::T, logger_err: &Logger) {
    match pos {
        None => warn_without_pos(loc, m, logger, logger_err),
        Some(pos) => warn_with_pos(pos, loc, m, logger, logger_err),
    }
}

/// `warn_expr ?pos expr m logger logger_err` (`expr_loc` = `snd expr`)
pub fn warn_expr(pos: Option<Pos>, expr_loc: &Loc, m: &str, logger: &sig::T, logger_err: &Logger) {
    let loc = expr_loc.to_ocaml_string();
    warn(pos, &loc, m, logger, logger_err)
}

/// `is_dotnet`
pub fn is_dotnet(logger: &sig::T) -> bool {
    sig::get_encoding_format(logger) == Encoding::Dotnet
}

/// `is_sbml`
pub fn is_sbml(logger: &sig::T) -> bool {
    sig::get_encoding_format(logger) == Encoding::Sbml
}

/// `is_dotnet_or_sbml`
pub fn is_dotnet_or_sbml(logger: &sig::T) -> bool {
    matches!(sig::get_encoding_format(logger), Encoding::Dotnet | Encoding::Sbml)
}

/// `do_sbml logger logger_err f`
pub fn do_sbml(logger: &sig::T, logger_err: &Logger, f: Cont) -> KResult<()> {
    if is_sbml(logger) {
        f(logger, logger_err)
    } else {
        Ok(())
    }
}

/// `do_dotnet logger logger_err f`
pub fn do_dotnet(logger: &sig::T, logger_err: &Logger, f: Cont) -> KResult<()> {
    if is_dotnet(logger) {
        f(logger, logger_err)
    } else {
        Ok(())
    }
}

/// `do_dotnet_or_sbml`
pub fn do_dotnet_or_sbml(logger: &sig::T, logger_err: &Logger, f: Cont) -> KResult<()> {
    if is_dotnet_or_sbml(logger) {
        f(logger, logger_err)
    } else {
        Ok(())
    }
}

/// `do_not_sbml`
pub fn do_not_sbml(logger: &sig::T, logger_err: &Logger, f: Cont) -> KResult<()> {
    if !is_sbml(logger) {
        f(logger, logger_err)
    } else {
        Ok(())
    }
}

/// `do_not_dotnet`
pub fn do_not_dotnet(logger: &sig::T, logger_err: &Logger, f: Cont) -> KResult<()> {
    if !is_dotnet(logger) {
        f(logger, logger_err)
    } else {
        Ok(())
    }
}

/// `do_neither_dotnet_nor_sbml`
pub fn do_neither_dotnet_nor_sbml(logger: &sig::T, logger_err: &Logger, f: Cont) -> KResult<()> {
    if !is_dotnet_or_sbml(logger) {
        f(logger, logger_err)
    } else {
        Ok(())
    }
}

/// `print_sbml logger logger_err s`
pub fn print_sbml(logger: &sig::T, _logger_err: &Logger, s: &str) {
    if is_sbml(logger) {
        sig::print_string(logger, s)
    }
}

/// `print_dotnet logger logger_err s`
pub fn print_dotnet(logger: &sig::T, _logger_err: &Logger, s: &str) {
    if is_dotnet(logger) {
        sig::print_string(logger, s)
    }
}

/// `break_dotnet_or_sbml`
pub fn break_dotnet_or_sbml(logger: &sig::T, _logger_err: &Logger) {
    if is_dotnet_or_sbml(logger) {
        sig::print_breakable_hint(logger)
    }
}

/// `line_dotnet_or_sbml`
pub fn line_dotnet_or_sbml(logger: &sig::T, _logger_err: &Logger) {
    if is_dotnet_or_sbml(logger) {
        sig::print_newline(logger)
    }
}

/// `line_dotnet`
pub fn line_dotnet(logger: &sig::T, _logger_err: &Logger) {
    if is_dotnet(logger) {
        sig::print_newline(logger)
    }
}

/// `line_sbml`
pub fn line_sbml(logger: &sig::T, _logger_err: &Logger) {
    if is_sbml(logger) {
        sig::print_newline(logger)
    }
}

fn extend(s: String) -> String {
    if s.is_empty() || s.starts_with(' ') {
        s
    } else {
        format!(" {s}")
    }
}

/// An `?options` thunk
pub type Options<'a> = Option<&'a dyn Fn() -> String>;

fn run(o: Options) -> String {
    o.map(|f| f()).unwrap_or_default()
}

/// `open_box ?options logger logger_err label` (`options ()` is always
/// evaluated, even when nothing is printed)
pub fn open_box(options: Options, logger: &sig::T, logger_err: &Logger, label: &str) {
    let s = format!("<{label}{}>", extend(run(options)));
    print_sbml(logger, logger_err, &s);
    break_dotnet_or_sbml(logger, logger_err)
}

/// `open_box_dotnet ?options_dotnet logger logger_err label`
pub fn open_box_dotnet(options_dotnet: Options, logger: &sig::T, logger_err: &Logger, label: &str) {
    let s = format!("{label}{}", extend(run(options_dotnet)));
    print_dotnet(logger, logger_err, &s);
    break_dotnet_or_sbml(logger, logger_err)
}

/// `close_box logger logger_err label`
pub fn close_box(logger: &sig::T, logger_err: &Logger, label: &str) {
    print_sbml(logger, logger_err, &format!("</{label}>"));
    line_sbml(logger, logger_err)
}

/// `close_box_dotnet logger logger_err label`
pub fn close_box_dotnet(logger: &sig::T, logger_err: &Logger, label: &str) {
    print_dotnet(logger, logger_err, label);
    line_dotnet(logger, logger_err)
}

/// `single_box ?options logger logger_err label`
pub fn single_box(options: Options, logger: &sig::T, logger_err: &Logger, label: &str) {
    if is_sbml(logger) {
        let s = format!("<{label}{}/>", extend(run(options)));
        print_sbml(logger, logger_err, &s);
        line_dotnet_or_sbml(logger, logger_err);
    }
    if is_dotnet(logger) {
        let s = format!("{label}{}", extend(run(options)));
        print_dotnet(logger, logger_err, &s);
        line_dotnet_or_sbml(logger, logger_err);
    }
}

fn potential_break(brk: bool, logger: &sig::T, logger_err: &Logger) {
    if brk {
        line_dotnet_or_sbml(logger, logger_err)
    } else {
        break_dotnet_or_sbml(logger, logger_err)
    }
}

/// `add_box ?break ?options ?options_dotnet logger logger_err label_sbml
/// label_dotnet cont`
#[allow(clippy::too_many_arguments)]
pub fn add_box(
    brk: bool,
    options: Options,
    options_dotnet: Options,
    logger: &sig::T,
    logger_err: &Logger,
    label_sbml: &str,
    label_dotnet: &str,
    cont: Cont,
) -> KResult<()> {
    if is_sbml(logger) {
        open_box(options, logger, logger_err, label_sbml);
        potential_break(brk, logger, logger_err);
        do_sbml(logger, logger_err, cont)?;
        close_box(logger, logger_err, label_sbml);
    }
    if is_dotnet(logger) {
        open_box_dotnet(options_dotnet, logger, logger_err, label_dotnet);
        do_dotnet(logger, logger_err, cont)?;
        close_box_dotnet(logger, logger_err, label_dotnet);
    }
    Ok(())
}

/// `add_box_in_sbml_only ?break ?options logger logger_err label cont`
pub fn add_box_in_sbml_only(brk: bool, options: Options, logger: &sig::T, logger_err: &Logger, label: &str, cont: Cont) -> KResult<()> {
    if is_sbml(logger) {
        add_box(brk, options, None, logger, logger_err, label, "", cont)?;
    }
    do_dotnet(logger, logger_err, cont)
}

/// `clean_variable_id`
pub fn clean_variable_id(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '(' => '_',
            ')' => ' ',
            x => x,
        })
        .collect()
}

/// `string_in_comment s` (OCaml reads `s.[0]` of an empty string:
/// `Invalid_argument "index out of bounds"`)
pub fn string_in_comment(s: &str) -> KResult<String> {
    // OCaml strings are held one char per byte (ocaml_compat::ostr)
    let mut b: Vec<char> = s.chars().map(|x| if x == '\'' { ' ' } else { x }).collect();
    let size = b.len();
    if size == 0 {
        return Err(KappaError::index_out_of_bounds());
    }
    let mut k = 0;
    while k + 1 != size {
        if b[k] == '-' && b[k + 1] == '-' {
            b[k] = ' ';
        }
        k += 1;
    }
    Ok(b.into_iter().collect())
}

/// `string_of_variable logger string_of_var_id variable`
pub fn string_of_variable(logger: &sig::T, string_of_var_id: &dyn Fn(&sig::T, i64) -> String, variable: V) -> KResult<String> {
    let fresh = |s: String| if is_dotnet(logger) { sig::allocate_fresh_name(logger, &s, "_") } else { s };
    Ok(match variable {
        V::Expr(i) => string_of_var_id(logger, i),
        V::Concentration(i) => format!("s{i}"),
        V::Init(_)
        | V::Initbis(_)
        | V::Deriv(_)
        | V::Obs(_)
        | V::Jacobian(..)
        | V::JacobianVar(..)
        | V::Tinit
        | V::Tend
        | V::PeriodTPoints
        | V::NRules
        | V::NOdeVar
        | V::NVar
        | V::NObs
        | V::NRows
        | V::NMaxStocCoef
        | V::InitialStep
        | V::NonNegative
        | V::MaxStep
        | V::RelTol
        | V::AbsTol
        | V::Tmp => sig::string_of_array_name(variable).to_string(),
        V::CurrentTime => "t".to_string(),
        V::TimeScaleFactor => "t_scale_factor".to_string(),
        V::Rate(i) => fresh(format!("k{i}")),
        V::Rated(i) => fresh(format!("kd{i}")),
        V::Rateun(i) => fresh(format!("kun{i}")),
        V::Rateund(i) => fresh(format!("kdun{i}")),
        V::StochiometricCoef(a, b) => format!("stoc{a}.{b}"),
        V::JacobianStochiometricCoef(..) | V::JacobianRate(..) | V::JacobianRated(..) | V::JacobianRateun(..) | V::JacobianRateund(..) => {
            return Err(KappaError::InternalError(b"SBML does not support differentiation".to_vec(), Loc::dummy()))
        }
    })
}

/// `unit_of_variable`
pub fn unit_of_variable(variable: V) -> Option<&'static str> {
    match variable {
        V::PeriodTPoints | V::Tinit | V::InitialStep | V::MaxStep | V::Tend => Some("time"),
        V::CurrentTime | V::RelTol | V::AbsTol | V::Obs(_) | V::Init(_) | V::Concentration(_) | V::StochiometricCoef(..) | V::Initbis(_) => {
            Some("substance")
        }
        V::TimeScaleFactor => Some("time_per_substance"),
        _ => None,
    }
}

/// `meta_id_of_logger`
pub fn meta_id_of_logger(logger: &sig::T) -> String {
    format!("CMD{}", sig::get_fresh_meta_id(logger))
}

/// `dotnet_id_of_logger`
pub fn dotnet_id_of_logger(logger: &sig::T) -> String {
    sig::get_fresh_meta_id(logger).to_string()
}

/// `print_parameters string_of_var_id logger logger_buffer logger_err
/// variable expr`
pub fn print_parameters(
    string_of_var_id: &dyn Fn(&sig::T, i64) -> String,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    variable: V,
    expr: Nbr,
) -> KResult<()> {
    let unit_string = match unit_of_variable(variable) {
        None => String::new(),
        Some(x) => format!(" units=\"{x}\""),
    };
    let id = string_of_variable(logger, string_of_var_id, variable)?;
    sig::set_id_of_global_parameter(logger, variable, &id);
    if is_sbml(logger) {
        let opt = || format!("metaid=\"{}\" id=\"{}\" value=\"{}\"{}", meta_id_of_logger(logger), id, expr.to_ocaml_string(), unit_string);
        single_box(Some(&opt), logger_buffer, logger_err, "parameter");
    }
    if is_dotnet(logger) {
        let opt = || format!("{} {} {}", dotnet_id_of_logger(logger), id, expr.to_ocaml_string());
        single_box(Some(&opt), logger_buffer, logger_err, "");
    }
    Ok(())
}

fn unsome(expr_opt: Option<Expr>) -> Expr {
    expr_opt.unwrap_or_else(|| (AlgExpr::Const(Nbr::I(0)), Loc::dummy()))
}

fn diff_error(loc: &Loc) -> KappaError {
    KappaError::InternalError(b"SBML does not support differentiation".to_vec(), loc.clone())
}

/// `eval_init_alg_expr logger network_handler alg_expr`
pub fn eval_init_alg_expr(logger: &sig::T, nh: &Handler, alg_expr: &Expr) -> KResult<Nbr> {
    match &alg_expr.0 {
        AlgExpr::Const(x) => Ok(*x),
        AlgExpr::AlgVar(x) => {
            let id = (nh.int_of_obs)(*x);
            eval_init_alg_expr(logger, nh, &unsome(sig::get_expr(logger, V::Expr(id))))
        }
        AlgExpr::KappaInstance(x) => {
            let id = (nh.int_of_kappa_instance)(*x);
            eval_init_alg_expr(logger, nh, &unsome(sig::get_expr(logger, V::Init(id))))
        }
        AlgExpr::TokenId(x) => {
            let id = (nh.int_of_token_id)(*x);
            eval_init_alg_expr(logger, nh, &unsome(sig::get_expr(logger, V::Init(id))))
        }
        AlgExpr::StateAlgOp(StateAlgOp::TmaxVar) => eval_init_alg_expr(logger, nh, &unsome(sig::get_expr(logger, V::Tend))),
        AlgExpr::StateAlgOp(_) => Ok(Nbr::I(0)),
        AlgExpr::BinAlgOp(op, a, b) => {
            let y = eval_init_alg_expr(logger, nh, b)?;
            let x = eval_init_alg_expr(logger, nh, a)?;
            ne(Nbr::of_bin_alg_op(*op, x, y))
        }
        AlgExpr::UnAlgOp(op, a) => ne(Nbr::of_un_alg_op(*op, eval_init_alg_expr(logger, nh, a)?)),
        AlgExpr::If(cond, yes, no) => {
            if eval_init_bool_expr(logger, nh, cond)? {
                eval_init_alg_expr(logger, nh, yes)
            } else {
                eval_init_alg_expr(logger, nh, no)
            }
        }
        AlgExpr::DiffKappaInstance(..) | AlgExpr::DiffToken(..) => Err(diff_error(&alg_expr.1)),
    }
}

/// `eval_init_bool_expr`
pub fn eval_init_bool_expr(logger: &sig::T, nh: &Handler, expr: &BExpr) -> KResult<bool> {
    match &expr.0 {
        BoolExpr::True => Ok(true),
        BoolExpr::False => Ok(false),
        BoolExpr::CompareOp(op, a, b) => {
            let y = eval_init_alg_expr(logger, nh, b)?;
            let x = eval_init_alg_expr(logger, nh, a)?;
            Ok(Nbr::of_compare_op(*op, x, y))
        }
        BoolExpr::UnBoolOp(_, a) => Ok(!eval_init_bool_expr(logger, nh, a)?),
        BoolExpr::BinBoolOp(op, a, b) => {
            // `of_bool_op op` is `(&&)`/`(||)` as a function: both evaluated
            let y = eval_init_bool_expr(logger, nh, b)?;
            let x = eval_init_bool_expr(logger, nh, a)?;
            Ok(match op {
                BinBoolOp::And => x && y,
                BinBoolOp::Or => x || y,
            })
        }
    }
}

type Pred<'a> = &'a dyn Fn(&sig::T, i64, i64, &Expr) -> bool;

fn propagate_def_in_alg_expr_p(p: Pred, logger: &sig::T, nh: &Handler, alg_expr: &Expr) -> KResult<Expr> {
    let loc = alg_expr.1.clone();
    Ok(match &alg_expr.0 {
        AlgExpr::Const(_) | AlgExpr::TokenId(_) | AlgExpr::KappaInstance(_) => alg_expr.clone(),
        AlgExpr::AlgVar(x) => {
            let id = (nh.int_of_obs)(*x);
            let expr = unsome(sig::get_expr(logger, V::Expr(id)));
            if p(logger, id, *x, &expr) {
                (propagate_def_in_alg_expr_p(p, logger, nh, &expr)?.0, loc)
            } else {
                alg_expr.clone()
            }
        }
        AlgExpr::StateAlgOp(StateAlgOp::TmaxVar) => {
            let e = unsome(sig::get_expr(logger, V::Tend));
            (propagate_def_in_alg_expr_p(p, logger, nh, &e)?.0, loc)
        }
        AlgExpr::StateAlgOp(_) => (AlgExpr::Const(Nbr::I(0)), loc),
        AlgExpr::BinAlgOp(op, a, b) => {
            let b = propagate_def_in_alg_expr_p(p, logger, nh, b)?;
            let a = propagate_def_in_alg_expr_p(p, logger, nh, a)?;
            (AlgExpr::BinAlgOp(*op, Box::new(a), Box::new(b)), loc)
        }
        AlgExpr::UnAlgOp(op, a) => (AlgExpr::UnAlgOp(*op, Box::new(propagate_def_in_alg_expr_p(p, logger, nh, a)?)), loc),
        AlgExpr::If(cond, yes, no) => {
            let no = propagate_def_in_alg_expr_p(p, logger, nh, no)?;
            let yes = propagate_def_in_alg_expr_p(p, logger, nh, yes)?;
            let cond = propagate_def_in_bool_expr_p(p, logger, nh, cond)?;
            (AlgExpr::If(Box::new(cond), Box::new(yes), Box::new(no)), loc)
        }
        AlgExpr::DiffKappaInstance(..) | AlgExpr::DiffToken(..) => return Err(diff_error(&loc)),
    })
}

fn propagate_def_in_bool_expr_p(p: Pred, logger: &sig::T, nh: &Handler, expr: &BExpr) -> KResult<BExpr> {
    let loc = expr.1.clone();
    Ok(match &expr.0 {
        BoolExpr::True | BoolExpr::False => expr.clone(),
        BoolExpr::CompareOp(op, a, b) => {
            let b = propagate_def_in_alg_expr_p(p, logger, nh, b)?;
            let a = propagate_def_in_alg_expr_p(p, logger, nh, a)?;
            (BoolExpr::CompareOp(*op, Box::new(a), Box::new(b)), loc)
        }
        BoolExpr::BinBoolOp(op, a, b) => {
            let b = propagate_def_in_bool_expr_p(p, logger, nh, b)?;
            let a = propagate_def_in_bool_expr_p(p, logger, nh, a)?;
            (BoolExpr::BinBoolOp(*op, Box::new(a), Box::new(b)), loc)
        }
        BoolExpr::UnBoolOp(op, a) => (BoolExpr::UnBoolOp(*op, Box::new(propagate_def_in_bool_expr_p(p, logger, nh, a)?)), loc),
    })
}

/// `propagate_dep_in_alg_expr`
pub fn propagate_dep_in_alg_expr(logger: &sig::T, nh: &Handler, expr: &Expr) -> KResult<Expr> {
    propagate_def_in_alg_expr_p(&|_, _, _, _| true, logger, nh, expr)
}

/// `propagate_dangerous_var_names_in_alg_expr logger network_handler expr`
pub fn propagate_dangerous_var_names_in_alg_expr(logger: &sig::T, nh: &Handler, expr: &Expr) -> KResult<Expr> {
    if is_dotnet(logger) {
        propagate_def_in_alg_expr_p(&|logger, id, _, _| sig::is_dangerous_ode_variable(logger, V::Expr(id)), logger, nh, expr)
    } else {
        Ok(expr.clone())
    }
}

/// `eval_const_alg_expr logger network_handler alg_expr`
pub fn eval_const_alg_expr(logger: &sig::T, nh: &Handler, alg_expr: &Expr) -> KResult<Option<Nbr>> {
    match &alg_expr.0 {
        AlgExpr::Const(x) => Ok(Some(*x)),
        AlgExpr::TokenId(_) | AlgExpr::KappaInstance(_) => Ok(None),
        AlgExpr::AlgVar(x) => {
            let id = (nh.int_of_obs)(*x);
            eval_const_alg_expr(logger, nh, &unsome(sig::get_expr(logger, V::Expr(id))))
        }
        AlgExpr::StateAlgOp(StateAlgOp::TmaxVar) => eval_const_alg_expr(logger, nh, &unsome(sig::get_expr(logger, V::Tend))),
        AlgExpr::StateAlgOp(_) => Ok(Some(Nbr::I(0))),
        AlgExpr::BinAlgOp(op, a, b) => {
            let ca = eval_const_alg_expr(logger, nh, a)?;
            let cb = eval_const_alg_expr(logger, nh, b)?;
            match (ca, cb) {
                (Some(x), Some(y)) => Ok(Some(ne(Nbr::of_bin_alg_op(*op, x, y))?)),
                _ => Ok(None),
            }
        }
        AlgExpr::UnAlgOp(op, a) => match eval_const_alg_expr(logger, nh, a)? {
            None => Ok(None),
            Some(x) => Ok(Some(ne(Nbr::of_un_alg_op(*op, x))?)),
        },
        AlgExpr::If(cond, yes, no) => match eval_const_bool_expr(logger, nh, cond)? {
            None => Ok(None),
            Some(true) => eval_const_alg_expr(logger, nh, yes),
            Some(false) => eval_const_alg_expr(logger, nh, no),
        },
        AlgExpr::DiffKappaInstance(..) | AlgExpr::DiffToken(..) => Err(diff_error(&alg_expr.1)),
    }
}

/// `eval_const_bool_expr`
pub fn eval_const_bool_expr(logger: &sig::T, nh: &Handler, expr: &BExpr) -> KResult<Option<bool>> {
    match &expr.0 {
        BoolExpr::True => Ok(Some(true)),
        BoolExpr::False => Ok(Some(false)),
        BoolExpr::CompareOp(op, a, b) => {
            let ca = eval_const_alg_expr(logger, nh, a)?;
            let cb = eval_const_alg_expr(logger, nh, b)?;
            Ok(match (ca, cb) {
                (Some(x), Some(y)) => Some(Nbr::of_compare_op(*op, x, y)),
                _ => None,
            })
        }
        BoolExpr::UnBoolOp(_, a) => Ok(eval_const_bool_expr(logger, nh, a)?.map(|b| !b)),
        BoolExpr::BinBoolOp(op, a, b) => {
            let ca = eval_const_bool_expr(logger, nh, a)?;
            let cb = eval_const_bool_expr(logger, nh, b)?;
            Ok(match (ca, cb) {
                (Some(x), Some(y)) => Some(match op {
                    BinBoolOp::And => x && y,
                    BinBoolOp::Or => x || y,
                }),
                _ => None,
            })
        }
    }
}

/// `get_last_alias logger network_handler x`
pub fn get_last_alias(logger: &sig::T, nh: &Handler, x: i64) -> i64 {
    let mut x = x;
    loop {
        let id = (nh.int_of_obs)(x);
        let next = sig::with_expr(logger, V::Expr(id), |e| match e.map(|e| &e.0) {
            Some(AlgExpr::AlgVar(x2)) if x != *x2 && !sig::is_dangerous_ode_variable(logger, V::Expr((nh.int_of_obs)(*x2))) => Some(*x2),
            _ => None,
        });
        match next {
            Some(x2) => x = x2,
            None => return x,
        }
    }
}

/// `print_int logger logger_err n`
pub fn print_int(logger: &sig::T, _logger_err: &Logger, n: i64) {
    if is_sbml(logger) {
        ofprintf!(logger, "<cn type=\"integer\"> %i </cn>", n);
    }
    if is_dotnet(logger) {
        ofprintf!(logger, "%i", n);
    }
}

/// `print_nbr logger logger_err nbr`
pub fn print_nbr(logger: &sig::T, logger_err: &Logger, nbr: Nbr) {
    match nbr {
        Nbr::I(n) => print_int(logger, logger_err, n),
        Nbr::I64(n) => print_int(logger, logger_err, ocaml_compat::int63::of_int64(n)),
        Nbr::F(f) => {
            if is_sbml(logger) {
                ofprintf!(logger, "<cn type=\"real\"> %g </cn>", f);
            }
            if is_dotnet(logger) {
                ofprintf!(logger, "%g", f);
            }
        }
    }
}

/// `print_ci logger logger_err ci`
pub fn print_ci(logger: &sig::T, _logger_err: &Logger, ci: &str) {
    if is_sbml(logger) {
        ofprintf!(logger, "<ci>%s</ci>", ci);
    }
    if is_dotnet(logger) {
        sig::print_string(logger, ci);
    }
}

/// `print_ci_with_id logger logger_err ci id`
pub fn print_ci_with_id(logger: &sig::T, _logger_err: &Logger, ci: &str, id: i64) {
    if is_sbml(logger) {
        ofprintf!(logger, "<ci>%s%i</ci>", ci, id);
    }
    if is_dotnet(logger) {
        ofprintf!(logger, "%i", id);
    }
}

/// `print_alg_expr_in_sbml string_of_var_id logger logger_err alg_expr
/// network`
pub fn print_alg_expr_in_sbml(
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_err: &Logger,
    alg_expr: &Expr,
    network: &Handler,
) -> KResult<()> {
    let rec_ = |e: &Expr| print_alg_expr_in_sbml(string_of_var_id, logger, logger_err, e, network);
    match &alg_expr.0 {
        AlgExpr::Const(nbr) => print_nbr(logger, logger_err, *nbr),
        AlgExpr::AlgVar(x) => {
            if is_constant(alg_expr) {
                // dead code in OCaml too (ALG_VAR is never constant)
                print_ci(logger, logger_err, &sig::get_id_of_global_parameter(logger, V::Expr((network.int_of_obs)(*x))));
                if is_dotnet(logger) {
                    warn_expr(Some((FILE, 596, 25, 32)), &alg_expr.1, "not handled yet, todo", logger, logger_err);
                }
            } else {
                let id = (network.int_of_obs)(*x);
                match sig::get_expr(logger, V::Expr(id)) {
                    Some(expr) => {
                        if is_constant(&expr) {
                            if is_sbml(logger) {
                                ofprintf!(logger, "<ci> %s </ci>", string_of_var_id(id));
                            }
                            if is_dotnet(logger) {
                                sig::print_string(logger, &string_of_var_id(id));
                            }
                        } else {
                            rec_(&expr)?
                        }
                    }
                    None => {
                        ofprintf!(logger, "<ci>TODO:v%i</ci>", id);
                    }
                }
            }
        }
        AlgExpr::KappaInstance(x) => {
            if is_sbml(logger) {
                ofprintf!(logger, "<ci>s%i</ci>", (network.int_of_kappa_instance)(*x));
            }
            if is_dotnet(logger) {
                warn_expr(
                    None,
                    &alg_expr.1,
                    "DOTNET backend does not support kappa expression in rates for rules: cowardly replacing it with 0",
                    logger,
                    logger_err,
                );
                print_nbr(logger, logger_err, Nbr::I(0));
            }
        }
        AlgExpr::TokenId(x) => {
            if is_sbml(logger) {
                print_ci_with_id(logger, logger_err, "t", (network.int_of_token_id)(*x));
            }
            if is_dotnet(logger) {
                warn_expr(
                    None,
                    &alg_expr.1,
                    "DOTNET backend does not support token values in rates for rules: cowardly replacing it with 0",
                    logger,
                    logger_err,
                );
                print_nbr(logger, logger_err, Nbr::I(0));
            }
        }
        AlgExpr::StateAlgOp(StateAlgOp::TmaxVar) => print_ci(logger, logger_err, "tend"),
        AlgExpr::StateAlgOp(StateAlgOp::CpuTime) => print_nbr(logger, logger_err, Nbr::I(0)),
        AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => {
            if is_sbml(logger) {
                ofprintf!(
                    logger,
                    "<apply>%s<ci>time</ci><ci>t_scale_factor</ci></apply>",
                    sig::string_of_bin_op(logger, BinAlgOp::Mult)
                );
            }
            if is_dotnet(logger) {
                warn_expr(Some((FILE, 676, 25, 32)), &alg_expr.1, "Internal error", logger, logger_err);
            }
        }
        AlgExpr::StateAlgOp(StateAlgOp::EventVar) => print_nbr(logger, logger_err, Nbr::I(0)),
        AlgExpr::StateAlgOp(StateAlgOp::EmaxVar) => print_ci(logger, logger_err, "event_max"),
        AlgExpr::StateAlgOp(StateAlgOp::NullEventVar) => print_nbr(logger, logger_err, Nbr::I(0)),
        AlgExpr::BinAlgOp(op, a, b) => {
            let string_op = sig::string_of_bin_op(logger, *op);
            if is_sbml(logger) {
                sig::print_string(logger, "<apply>");
                sig::print_string(logger, string_op);
                rec_(a)?;
                rec_(b)?;
                sig::print_string(logger, "</apply>");
            }
            if is_dotnet(logger) {
                rec_(a)?;
                sig::print_string(logger, string_op);
                rec_(b)?;
            }
        }
        AlgExpr::UnAlgOp(op, a) => {
            let string_op = sig::string_of_un_op(logger, *op);
            if is_sbml(logger) {
                sig::print_string(logger, "<apply>");
                sig::print_string(logger, string_op);
                rec_(a)?;
                sig::print_string(logger, "</apply>");
            }
            if is_dotnet(logger) {
                sig::print_string(logger, string_op);
                rec_(a)?;
            }
        }
        AlgExpr::If(cond, yes, no) => {
            if is_sbml(logger) {
                sig::print_string(logger, "<apply>");
                sig::print_string(logger, "<if-then-else>");
                print_bool_expr_in_sbml(string_of_var_id, logger, logger_err, cond, network)?;
                rec_(yes)?;
                rec_(no)?;
                sig::print_string(logger, "</apply>");
            }
            if is_dotnet(logger) {
                warn_expr(Some((FILE, 754, 23, 30)), &alg_expr.1, "Conditionals are not allowed in DOTNET backend", logger, logger_err);
            }
        }
        AlgExpr::DiffKappaInstance(..) | AlgExpr::DiffToken(..) => return Err(diff_error(&alg_expr.1)),
    }
    Ok(())
}

/// `print_bool_expr_in_sbml string_of_var_id logger logger_err cond network`
pub fn print_bool_expr_in_sbml(
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_err: &Logger,
    cond: &BExpr,
    network: &Handler,
) -> KResult<()> {
    if is_sbml(logger) {
        match &cond.0 {
            BoolExpr::True => sig::print_string(logger, "<true/>"),
            BoolExpr::False => sig::print_string(logger, "<false/>"),
            BoolExpr::CompareOp(op, a, b) => {
                sig::print_string(logger, "<apply>");
                sig::print_string(logger, sig::string_of_compare_op(logger, *op));
                print_alg_expr_in_sbml(string_of_var_id, logger, logger_err, a, network)?;
                print_alg_expr_in_sbml(string_of_var_id, logger, logger_err, b, network)?;
                sig::print_string(logger, "</apply>");
            }
            BoolExpr::BinBoolOp(op, a, b) => {
                sig::print_string(logger, "<apply>");
                sig::print_string(logger, sig::string_of_bin_bool_op(logger, *op));
                print_bool_expr_in_sbml(string_of_var_id, logger, logger_err, a, network)?;
                print_bool_expr_in_sbml(string_of_var_id, logger, logger_err, b, network)?;
                sig::print_string(logger, "</apply>");
            }
            BoolExpr::UnBoolOp(op, a) => {
                sig::print_string(logger, "<apply>");
                sig::print_string(logger, sig::string_of_un_bool_op(logger, *op));
                print_bool_expr_in_sbml(string_of_var_id, logger, logger_err, a, network)?;
                sig::print_string(logger, "</apply>");
            }
        }
    }
    if is_dotnet(logger) {
        warn_expr(Some((FILE, 809, 21, 28)), &cond.1, "Boolean expressions are not allowed in DOTNET backend", logger, logger_err);
    }
    Ok(())
}

/// `substance_expr_in_sbml logger alg_expr network` (a `StringSet`)
pub fn substance_expr_in_sbml(logger: &sig::T, alg_expr: &Expr, network: &Handler) -> KResult<BTreeSet<String>> {
    let one = |s: String| -> BTreeSet<String> { std::iter::once(s).collect() };
    Ok(match &alg_expr.0 {
        AlgExpr::Const(_)
        | AlgExpr::StateAlgOp(StateAlgOp::CpuTime)
        | AlgExpr::StateAlgOp(StateAlgOp::EventVar)
        | AlgExpr::StateAlgOp(StateAlgOp::NullEventVar) => BTreeSet::new(),
        AlgExpr::AlgVar(x) => {
            if is_constant(alg_expr) {
                one(sig::get_id_of_global_parameter(logger, V::Expr((network.int_of_obs)(*x))))
            } else {
                let id = (network.int_of_obs)(*x);
                match sig::get_expr(logger, V::Expr(id)) {
                    Some(expr) => substance_expr_in_sbml(logger, &expr, network)?,
                    None => BTreeSet::new(),
                }
            }
        }
        AlgExpr::KappaInstance(x) => one(format!("s{}", (network.int_of_kappa_instance)(*x))),
        AlgExpr::TokenId(x) => one(format!("t{}", (network.int_of_token_id)(*x))),
        AlgExpr::StateAlgOp(StateAlgOp::TmaxVar) => one("tend".into()),
        AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => one("time".into()),
        AlgExpr::StateAlgOp(StateAlgOp::EmaxVar) => one("event_max".into()),
        AlgExpr::BinAlgOp(_, a, b) => {
            let sb = substance_expr_in_sbml(logger, b, network)?;
            let mut sa = substance_expr_in_sbml(logger, a, network)?;
            sa.extend(sb);
            sa
        }
        AlgExpr::UnAlgOp(_, a) => substance_expr_in_sbml(logger, a, network)?,
        AlgExpr::If(cond, yes, no) => {
            let sno = substance_expr_in_sbml(logger, no, network)?;
            let mut syes = substance_expr_in_sbml(logger, yes, network)?;
            syes.extend(sno);
            let mut sc = substance_bool_expr_in_sbml(logger, cond, network)?;
            sc.extend(syes);
            sc
        }
        AlgExpr::DiffKappaInstance(..) | AlgExpr::DiffToken(..) => return Err(diff_error(&alg_expr.1)),
    })
}

/// `substance_bool_expr_in_sbml`
pub fn substance_bool_expr_in_sbml(logger: &sig::T, cond: &BExpr, network: &Handler) -> KResult<BTreeSet<String>> {
    Ok(match &cond.0 {
        BoolExpr::True | BoolExpr::False => BTreeSet::new(),
        BoolExpr::CompareOp(_, a, b) => {
            let sb = substance_expr_in_sbml(logger, b, network)?;
            let mut sa = substance_expr_in_sbml(logger, a, network)?;
            sa.extend(sb);
            sa
        }
        BoolExpr::BinBoolOp(_, a, b) => {
            let sb = substance_bool_expr_in_sbml(logger, b, network)?;
            let mut sa = substance_bool_expr_in_sbml(logger, a, network)?;
            sa.extend(sb);
            sa
        }
        BoolExpr::UnBoolOp(_, a) => substance_bool_expr_in_sbml(logger, a, network)?,
    })
}

/// `maybe_time_dependent_alg_expr_in_sbml`
pub fn maybe_time_dependent_alg_expr_in_sbml(logger: &sig::T, alg_expr: &Expr, network: &Handler) -> bool {
    match &alg_expr.0 {
        AlgExpr::Const(_) | AlgExpr::AlgVar(_) | AlgExpr::KappaInstance(_) | AlgExpr::TokenId(_) => false,
        AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => true,
        AlgExpr::StateAlgOp(_) => false,
        AlgExpr::BinAlgOp(_, a, b) => {
            maybe_time_dependent_alg_expr_in_sbml(logger, a, network) || maybe_time_dependent_alg_expr_in_sbml(logger, b, network)
        }
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffKappaInstance(a, _) | AlgExpr::DiffToken(a, _) => {
            maybe_time_dependent_alg_expr_in_sbml(logger, a, network)
        }
        AlgExpr::If(cond, yes, no) => {
            maybe_time_dependent_bool_expr_in_sbml(logger, cond, network)
                || maybe_time_dependent_alg_expr_in_sbml(logger, yes, network)
                || maybe_time_dependent_alg_expr_in_sbml(logger, no, network)
        }
    }
}

/// `maybe_time_dependent_bool_expr_in_sbml`
pub fn maybe_time_dependent_bool_expr_in_sbml(logger: &sig::T, cond: &BExpr, network: &Handler) -> bool {
    match &cond.0 {
        BoolExpr::True | BoolExpr::False => false,
        BoolExpr::CompareOp(_, a, b) => {
            maybe_time_dependent_alg_expr_in_sbml(logger, a, network) || maybe_time_dependent_alg_expr_in_sbml(logger, b, network)
        }
        BoolExpr::BinBoolOp(_, a, b) => {
            maybe_time_dependent_bool_expr_in_sbml(logger, a, network) || maybe_time_dependent_bool_expr_in_sbml(logger, b, network)
        }
        BoolExpr::UnBoolOp(_, a) => maybe_time_dependent_bool_expr_in_sbml(logger, a, network),
    }
}

const BREAK: bool = true;

/// `replace_space_with_underscore`
pub fn replace_space_with_underscore(s: &str) -> String {
    s.chars().map(|c| if c == ' ' { '_' } else { c }).collect()
}

/// `dump_initial_species ?units loggers logger_err network_handler k name
/// species`
#[allow(clippy::too_many_arguments)]
pub fn dump_initial_species(
    units: Option<&str>,
    loggers: &sig::T,
    logger_err: &Logger,
    network_handler: &Handler,
    k: i64,
    name: &str,
    species: &str,
) -> KResult<()> {
    let expr = unsome(sig::get_expr(loggers, V::Init(k)));
    let units = units.unwrap_or("substance");
    let concentration = eval_init_alg_expr(loggers, network_handler, &expr)?;
    let s = format!(
        "metaid=\"{}\" id=\"{}\" name=\"{}\" compartment=\"default\" initialAmount=\"{}\" substanceUnits=\"{}\"",
        meta_id_of_logger(loggers),
        species,
        name,
        concentration.to_ocaml_string(),
        units
    );
    let s_dotnet = format!("{} {} {}", species, name, concentration.to_ocaml_string());
    if is_sbml(loggers) {
        single_box(Some(&|| s.clone()), loggers, logger_err, "species");
    }
    if is_dotnet(loggers) {
        single_box(Some(&|| s_dotnet.clone()), loggers, logger_err, "");
    }
    Ok(())
}

/// `dump_species_reference ?dotnet_sep loggers logger_err species i`
pub fn dump_species_reference(dotnet_sep: &str, loggers: &sig::T, logger_err: &Logger, species: i64, i: i64) {
    let s = format!(
        "metaid=\"{}\" species=\"s{}\"{}",
        meta_id_of_logger(loggers),
        species,
        if i == 1 { String::new() } else { format!(" stoichiometry=\"{i}\"") }
    );
    if is_sbml(loggers) {
        single_box(Some(&|| s.clone()), loggers, logger_err, "speciesReference");
    }
    if is_dotnet(loggers) {
        let mut k = 1;
        loop {
            ofprintf!(loggers, "%i", species);
            if k >= i {
                break;
            }
            sig::print_string(loggers, dotnet_sep);
            k += 1;
        }
    }
}

/// `dump_list_of_species_reference loggers logger_err ?dotnet_sep list`
/// (`list`: `(species, coefficient)` pairs)
pub fn dump_list_of_species_reference(loggers: &sig::T, logger_err: &Logger, dotnet_sep: &str, list: &[(i64, i64)]) {
    let mut map: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    for &(id, sym) in list {
        let old = map.get(&id).map(|x| x.0).unwrap_or(0);
        map.insert(id, (old + 1, sym));
    }
    let mut first = true;
    for (s, (i, j)) in map {
        if !first && is_dotnet(loggers) {
            sig::print_string(loggers, dotnet_sep);
        }
        dump_species_reference(dotnet_sep, loggers, logger_err, s, i * j);
        first = false;
    }
}

/// `dump_pair logger logger_err (t, i)`
pub fn dump_pair(logger: &sig::T, logger_err: &Logger, t: i64, i: i64) -> KResult<()> {
    if i == 1 {
        ofprintf!(logger, "<ci> s%i </ci>", t);
        Ok(())
    } else {
        add_box(BREAK, None, None, logger, logger_err, "apply", "", &|logger, _| {
            sig::print_string(logger, "<divide/>");
            ofprintf!(logger, "<ci> s%i </ci><cn type=\"integer\"> %i </cn>", t, i);
            Ok(())
        })
    }
}

/// `maybe_time_dependent logger network var_rule`
pub fn maybe_time_dependent(logger: &sig::T, network: &Handler, var_rule: V) -> bool {
    match sig::get_encoding_format(logger) {
        Encoding::Sbml => {
            let expr = unsome(sig::get_expr(logger, var_rule));
            maybe_time_dependent_alg_expr_in_sbml(logger, &expr, network)
        }
        _ => false,
    }
}

/// `can_be_cast f`
pub fn can_be_cast(f: f64) -> bool {
    Nbr::F(f).to_ocaml_string().ends_with('.')
}

/// `promote nbr`
pub fn promote(nbr: Nbr) -> Nbr {
    match nbr {
        Nbr::F(f) if can_be_cast(f) => Nbr::I(ocaml_compat::int63::int_of_float(f)),
        _ => nbr,
    }
}

fn ocaml_float_of_int(i: i64) -> f64 {
    i as f64
}

/// `dump_kinetic_law ~propagate_constants string_of_var_id logger
/// logger_err network reactants var_rule correct nocc`
#[allow(clippy::too_many_arguments)]
pub fn dump_kinetic_law(
    propagate_constants: bool,
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_err: &Logger,
    network: &Handler,
    reactants: &[(i64, i64)],
    var_rule: V,
    correct: i64,
    nocc: i64,
) -> KResult<()> {
    let sov = |logger: &sig::T| -> KResult<String> {
        string_of_variable(logger, &|_, var| (network.int_of_kappa_instance)(var).to_string(), var_rule)
    };
    if is_dotnet(logger) {
        let expr = unsome(sig::get_expr(logger, var_rule));
        enum Dump {
            Str(String),
            Var,
        }
        let dump_constant = match eval_const_alg_expr(logger, network, &expr)? {
            None => {
                let msg = format!("DOTNET backend does not support non-constant rates for rules: cowardly replacing it with {}", sov(logger)?);
                warn_expr(None, &expr.1, &msg, logger, logger_err);
                Dump::Var
            }
            Some(cst) => {
                let cst = promote(cst);
                if propagate_constants {
                    Dump::Str(cst.to_ocaml_string())
                } else {
                    match &expr.0 {
                        AlgExpr::AlgVar(var_id) => {
                            let var_id = get_last_alias(logger, network, *var_id);
                            let s = string_of_var_id((network.int_of_obs)(var_id));
                            if sig::has_forbidden_char(logger, &s) {
                                Dump::Var
                            } else {
                                Dump::Str(string_of_var_id((network.int_of_obs)(var_id)))
                            }
                        }
                        _ => Dump::Var,
                    }
                }
            }
        };
        let dump = |logger: &sig::T| -> KResult<()> {
            match &dump_constant {
                Dump::Str(s) => sig::print_string(logger, s),
                Dump::Var => sig::print_string(logger, &sov(logger)?),
            }
            Ok(())
        };
        if correct == nocc {
            dump(logger)?;
        } else if correct == 1 {
            ofprintf!(logger, "%i*", nocc);
            dump(logger)?;
            sig::print_newline(logger);
        } else if nocc == 1 {
            ofprintf!(logger, "%g*", 1. / ocaml_float_of_int(correct));
            dump(logger)?;
            sig::print_newline(logger);
        } else {
            ofprintf!(logger, "%g*", ocaml_float_of_int(nocc) / ocaml_float_of_int(correct));
            dump(logger)?;
            sig::print_newline(logger);
        }
    }
    if is_sbml(logger) {
        let expr = unsome(sig::get_expr(logger, var_rule));
        let f = |logger: &sig::T| -> KResult<()> {
            if is_constant(&expr) {
                if correct == nocc {
                    ofprintf!(logger, "<ci> %s </ci>", sov(logger)?);
                    Ok(())
                } else if nocc == 1 {
                    add_box(BREAK, None, None, logger, logger_err, "apply", "", &|logger, _| {
                        sig::print_string(logger, "<divide/>");
                        ofprintf!(logger, "<ci> %s </ci><cn type=\"integer\"> %i </cn>", sov(logger)?, correct);
                        sig::print_newline(logger);
                        Ok(())
                    })
                } else if correct == 1 {
                    add_box(BREAK, None, None, logger, logger_err, "apply", "", &|logger, _| {
                        sig::print_string(logger, "<times/>");
                        ofprintf!(logger, "<cn type=\"integer\"> %i </cn><ci> %s </ci>", nocc, sov(logger)?);
                        sig::print_newline(logger);
                        Ok(())
                    })
                } else {
                    add_box(BREAK, None, None, logger, logger_err, "apply", "", &|logger, _| {
                        sig::print_string(logger, "<times/>");
                        ofprintf!(
                            logger,
                            "<cn type=\"integer\"> %i </cn><divide/><ci> %s </ci><cn type=\"integer\"> %i </cn>",
                            nocc,
                            sov(logger)?,
                            correct
                        );
                        sig::print_newline(logger);
                        Ok(())
                    })
                }
            } else {
                let e = if correct == nocc {
                    expr.clone()
                } else if nocc == 1 {
                    crate::alg_expr_extra::div(expr.clone(), crate::alg_expr_extra::int(correct))
                } else if correct == 1 {
                    crate::alg_expr_extra::mult(crate::alg_expr_extra::int(nocc), expr.clone())
                } else {
                    crate::alg_expr_extra::div(
                        crate::alg_expr_extra::mult(crate::alg_expr_extra::int(nocc), expr.clone()),
                        crate::alg_expr_extra::int(correct),
                    )
                };
                print_alg_expr_in_sbml(string_of_var_id, logger, logger_err, &e, network)
            }
        };
        match reactants {
            [] => f(logger)?,
            _ => add_box(BREAK, None, None, logger, logger_err, "apply", "", &|logger, logger_err| {
                sig::print_string(logger, "<times/>");
                f(logger)?;
                fn aux(logger: &sig::T, logger_err: &Logger, list: &[(i64, i64)]) -> KResult<()> {
                    match list {
                        [] => Ok(()),
                        [(t, i)] => dump_pair(logger, logger_err, *t, *i),
                        [(t, i), q @ ..] => add_box(BREAK, None, None, logger, logger_err, "apply", "", &|logger, logger_err| {
                            sig::print_string(logger, "<times/>");
                            dump_pair(logger, logger_err, *t, *i)?;
                            aux(logger, logger_err, q)
                        }),
                    }
                }
                aux(logger, logger_err, reactants)
            })?,
        }
    }
    Ok(())
}

fn negative_part(expr: Expr) -> Expr {
    (
        AlgExpr::UnAlgOp(
            UnAlgOp::UMinus,
            Box::new((
                AlgExpr::BinAlgOp(BinAlgOp::Min, Box::new((AlgExpr::Const(Nbr::I(0)), Loc::dummy())), Box::new(expr)),
                Loc::dummy(),
            )),
        ),
        Loc::dummy(),
    )
}

fn positive_part(expr: Expr) -> Expr {
    (AlgExpr::BinAlgOp(BinAlgOp::Max, Box::new((AlgExpr::Const(Nbr::I(0)), Loc::dummy())), Box::new(expr)), Loc::dummy())
}

/// `dump_token_vector convert logger logger_err network_handler rule_id
/// token_vector` (`token_vector`: the token ids)
pub fn dump_token_vector(
    convert: &dyn Fn(Expr) -> Expr,
    logger: &sig::T,
    logger_err: &Logger,
    network_handler: &Handler,
    rule_id: i64,
    token_vector: &[i64],
) -> KResult<()> {
    if is_sbml(logger) {
        for (n, &id) in (1..).zip(token_vector.iter()) {
            let expr = unsome(sig::get_expr(logger, V::StochiometricCoef(rule_id, n)));
            match eval_const_alg_expr(logger, network_handler, &convert(expr.clone()))? {
                None => warn_expr(
                    None,
                    &expr.1,
                    "Expressions for token consumption/production should be constants: cowardly replace it with 0\n",
                    logger,
                    logger_err,
                ),
                Some(x) if x.is_zero() => {}
                Some(x) => {
                    let s = format!(
                        "metaid=\"{}\" species=\"t{}\"{}",
                        meta_id_of_logger(logger),
                        id,
                        if x.is_equal(Nbr::I(1)) { String::new() } else { format!(" stoichiometry=\"{}\"", x.to_ocaml_string()) }
                    );
                    single_box(Some(&|| s.clone()), logger, logger_err, "speciesReference");
                }
            }
        }
    }
    if is_dotnet(logger) && !token_vector.is_empty() {
        let expr = unsome(sig::get_expr(logger, V::StochiometricCoef(rule_id, 1)));
        warn_expr(None, &expr.1, "Rules with tokens are not allowed in DOTNET output: cowardly ignoring them", logger, logger_err);
    }
    Ok(())
}

fn has_good_token_token_vector(
    convert: &dyn Fn(Expr) -> Expr,
    logger: &sig::T,
    network_handler: &Handler,
    rule_id: i64,
    token_vector: &[i64],
) -> KResult<bool> {
    for n in 1..=token_vector.len() as i64 {
        let e = unsome(sig::get_expr(logger, V::StochiometricCoef(rule_id, n)));
        match eval_const_alg_expr(logger, network_handler, &convert(e))? {
            None => {}
            Some(x) if x.is_zero() => {}
            Some(_) => return Ok(true),
        }
    }
    Ok(false)
}

/// `has_reactants_in_token_vector`
pub fn has_reactants_in_token_vector(logger: &sig::T, nh: &Handler, rule_id: i64, token_vector: &[i64]) -> KResult<bool> {
    has_good_token_token_vector(&negative_part, logger, nh, rule_id, token_vector)
}

/// `has_products_in_token_vector`
pub fn has_products_in_token_vector(logger: &sig::T, nh: &Handler, rule_id: i64, token_vector: &[i64]) -> KResult<bool> {
    has_good_token_token_vector(&positive_part, logger, nh, rule_id, token_vector)
}

/// `dump_products_of_token_vector`
pub fn dump_products_of_token_vector(logger: &sig::T, logger_err: &Logger, nh: &Handler, rule_id: i64, token_vector: &[i64]) -> KResult<()> {
    if is_dotnet_or_sbml(logger) {
        dump_token_vector(&positive_part, logger, logger_err, nh, rule_id, token_vector)?;
    }
    Ok(())
}

/// `dump_reactants_of_token_vector`
pub fn dump_reactants_of_token_vector(logger: &sig::T, logger_err: &Logger, nh: &Handler, rule_id: i64, token_vector: &[i64]) -> KResult<()> {
    if is_dotnet_or_sbml(logger) {
        dump_token_vector(&negative_part, logger, logger_err, nh, rule_id, token_vector)?;
    }
    Ok(())
}

/// `dump_sbml_reaction ~propagate_constants _print_expr string_of_var_id
/// get_rule get_rule_id print_rule_name compil logger logger_err network
/// reactants products token_vector enriched_rule var_rule correct nocc
/// fictitious`, with the rule-dependent arguments already applied:
/// `rule_id` = `get_rule_id enriched_rule`, `rule_name ()` =
/// `Format.asprintf "%a" (print_rule_name ?compil) (get_rule enriched_rule)`
/// (called only for SBML, when the reaction is opened),
/// `reactants`/`products`: `(species, coefficient)`, `token_vector`: the
/// token ids.
#[allow(clippy::too_many_arguments)]
pub fn dump_sbml_reaction(
    propagate_constants: bool,
    string_of_var_id: &dyn Fn(i64) -> String,
    rule_id: i64,
    rule_name: &dyn Fn() -> String,
    logger: &sig::T,
    logger_err: &Logger,
    network: &Handler,
    reactants: &[(i64, i64)],
    products: &[(i64, i64)],
    token_vector: &[i64],
    var_rule: V,
    correct: i64,
    nocc: i64,
    fictitious: Option<i64>,
) -> KResult<()> {
    let dotnet_sep = ",";
    let reaction_id = sig::get_fresh_reaction_id(logger);
    #[allow(clippy::type_complexity)]
    let (reactants, products): (Vec<(i64, i64)>, Vec<(i64, i64)>) = if reactants.is_empty() && is_dotnet(logger) {
        match fictitious {
            None => return Err(KappaError::Failure("Internal error".into())),
            Some(id) => {
                let mut p = products.to_vec();
                p.push((id, 1));
                (vec![(id, 1)], p)
            }
        }
    } else {
        (reactants.to_vec(), products.to_vec())
    };
    let token_vector: &[i64] = if is_dotnet(logger) && !token_vector.is_empty() {
        let expr = unsome(sig::get_expr(logger, V::StochiometricCoef(rule_id, 1)));
        warn_expr(None, &expr.1, "Rules with tokens are not allowed in DOTNET output: cowardl ignoring them", logger, logger_err);
        &[]
    } else {
        token_vector
    };
    let options = || format!("id=\"re{}\" name=\"{}\" reversible=\"false\" fast=\"false\"", reaction_id, rule_name());
    add_box_in_sbml_only(BREAK, Some(&options), logger, logger_err, "reaction", &|logger, logger_err| {
        if is_dotnet(logger) {
            ofprintf!(logger, "%i ", reaction_id);
        }
        if !(reactants.is_empty() && !has_reactants_in_token_vector(logger, network, rule_id, token_vector)?) {
            add_box_in_sbml_only(BREAK, None, logger, logger_err, "listOfReactants", &|logger, logger_err| {
                dump_list_of_species_reference(logger, logger_err, dotnet_sep, &reactants);
                dump_reactants_of_token_vector(logger, logger_err, network, rule_id, token_vector)
            })?;
            if is_dotnet(logger) {
                sig::print_string(logger, " ");
            }
        }
        if !(products.is_empty() && !has_products_in_token_vector(logger, network, rule_id, token_vector)?) {
            add_box_in_sbml_only(BREAK, None, logger, logger_err, "listOfProducts", &|logger, logger_err| {
                dump_list_of_species_reference(logger, logger_err, dotnet_sep, &products);
                dump_products_of_token_vector(logger, logger_err, network, rule_id, token_vector)
            })?;
            if is_dotnet(logger) {
                sig::print_string(logger, " ");
            }
        }
        let expr = unsome(sig::get_expr(logger, var_rule));
        let mut modifiers = substance_expr_in_sbml(logger, &expr, network)?;
        for (a, _) in reactants.iter() {
            modifiers.remove(&format!("s{a}"));
        }
        if !modifiers.is_empty() {
            add_box_in_sbml_only(BREAK, None, logger, logger_err, "listOfModifiers", &|logger, logger_err| {
                for string in modifiers.iter() {
                    if is_sbml(logger) {
                        let s = format!("metaid=\"{}\" species=\"{}\"", meta_id_of_logger(logger), string);
                        single_box(Some(&|| s.clone()), logger, logger_err, "modifierSpeciesReference");
                    }
                }
                Ok(())
            })?;
        }
        add_box_in_sbml_only(BREAK, None, logger, logger_err, "kineticLaw", &|logger, logger_err| {
            add_box(
                BREAK,
                Some(&|| " xmlns=\"http://www.w3.org/1998/Math/MathML\"".to_string()),
                None,
                logger,
                logger_err,
                "math",
                "",
                &|logger, logger_err| {
                    dump_kinetic_law(propagate_constants, string_of_var_id, logger, logger_err, network, &reactants, var_rule, correct, nocc)
                },
            )
        })
    })
}

/// `time_advance logger logger_err`
pub fn time_advance(logger: &sig::T, logger_err: &Logger) -> KResult<()> {
    let reaction_id = sig::get_fresh_reaction_id(logger);
    let options = || format!("id=\"re{reaction_id}\" name=\"time advance\" reversible=\"false\" fast=\"false\"");
    add_box(BREAK, Some(&options), None, logger, logger_err, "reaction", "", &|logger, logger_err| {
        add_box(BREAK, None, None, logger, logger_err, "listOfProducts", "", &|logger, logger_err| {
            if is_sbml(logger) {
                let s = format!("metaid=\"{}\" species=\"time\"", meta_id_of_logger(logger));
                single_box(Some(&|| s.clone()), logger, logger_err, "speciesReference");
            }
            Ok(())
        })?;
        add_box(BREAK, None, None, logger, logger_err, "kineticLaw", "", &|logger, logger_err| {
            add_box(
                BREAK,
                Some(&|| " xmlns=\"http://www.w3.org/1998/Math/MathML\"".to_string()),
                None,
                logger,
                logger_err,
                "math",
                "",
                &|logger, logger_err| {
                    print_sbml(logger, logger_err, "<cn type=\"integer\"> 1 </cn>");
                    Ok(())
                },
            )
        })
    })
}
