//! Port of core/odes/ode_loggers.ml (the Octave / Matlab / Mathematica /
//! Maple printers, and the SBML / DOTNET parts that go through it).
//!
//! OCaml evaluates list literals and function arguments right to left:
//! where an element has a side effect (`Sbml_backend.meta_id_of_logger`),
//! the port evaluates in that order (see `print_ode_preamble`).

use crate::alg_expr_extra::{self, is_constant};
use crate::lin_comb;
use crate::network_handler::T as Handler;
use crate::ode_loggers_sig::{self as sig, Side, Variable as V};
use crate::sbml_backend;
use crate::{ofprintf, BExpr, Count, Expr};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, StateAlgOp, UnAlgOp};
use kappa_logging::loggers::{Encoding, Logger};
use kappa_params::remanent_parameters_sig::RateConvention;
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use ocaml_compat::printf::format_g;
use std::collections::BTreeSet;

/// `correct`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Correct {
    Div(i64),
    Mul(i64),
    Nil,
}

fn shall_i_do_it(format: Encoding, filter_in: Option<&[Encoding]>, filter_out: &[Encoding]) -> bool {
    let b1 = match filter_in {
        None => true,
        Some(l) => l.contains(&format),
    };
    b1 && !filter_out.contains(&format)
}

fn print_list<S: AsRef<str>>(logger: &sig::T, l: &[S]) {
    for s in l {
        sig::print_string(logger, s.as_ref());
        sig::print_newline(logger);
    }
}

fn rule_rate_text_octave(c: RateConvention) -> &'static str {
    match c {
        RateConvention::Common => {
            "rule rates are corrected by automorphisms of the lhs that induce an automorphism in the rhs as weel; and by the automorphisms of the rhs that induce an automorphism in the lhs as well "
        }
        RateConvention::Biochemist => "rule rates are corrected by the number of automorphisms that induce an automorphism in the rhs as well",
        RateConvention::DivideByNbrOfAutosInLhs => "rule rates are corrected by the number of automorphisms in the lhs of rules",
        RateConvention::NoCorrection => "no correcion is applied on rule rates",
    }
}

fn rule_rate_text_dotnet(c: RateConvention) -> &'static str {
    match c {
        RateConvention::Common => "rule rates are corrected by automorphisms common to the lhs and the rhs",
        _ => rule_rate_text_octave(c),
    }
}

fn reaction_rate_text(c: Option<RateConvention>) -> &'static str {
    match c {
        Some(RateConvention::Common) | Some(RateConvention::Biochemist) => {
            "reaction rates are corrected by the product, for each species, of the factorial of the min number of occurrence of this species in the lhs and in the rhs"
        }
        Some(RateConvention::DivideByNbrOfAutosInLhs) => {
            "reaction rates are corrected by the product, for each species, of the factorial of the number of occurrence of this species in the lhs"
        }
        None | Some(RateConvention::NoCorrection) => "no correcion is applied on reaction rates",
    }
}

/// `print_ode_preamble logger command_line ~may_be_not_time_homogeneous
/// ~count ~rule_rate_convention ?reaction_rate_convention ?filter_in
/// ?filter_out ()`
#[allow(clippy::too_many_arguments)]
pub fn print_ode_preamble(
    logger: &sig::T,
    command_line: &dyn Fn(&sig::T) -> KResult<()>,
    may_be_not_time_homogeneous: bool,
    count: Count,
    rule_rate_convention: RateConvention,
    reaction_rate_convention: Option<RateConvention>,
    filter_in: Option<&[Encoding]>,
    filter_out: &[Encoding],
) -> KResult<()> {
    let format = sig::get_encoding_format(logger);
    if !shall_i_do_it(format, filter_in, filter_out) {
        return Ok(());
    }
    let period = sig::string_of_array_name(V::PeriodTPoints);
    match format {
        Encoding::Matlab | Encoding::Octave => {
            command_line(logger)?;
            print_list(
                logger,
                &[
                    "%% THINGS THAT ARE KNOWN FROM KAPPA FILE AND KaSim OPTIONS:".to_string(),
                    "%% ".into(),
                    "%% init - the initial abundances of each species and token".into(),
                    "%% tinit - the initial simulation time (likely 0)".into(),
                    "%% tend - the final simulation time ".into(),
                    "%% initialstep - initial time step at the beginning of numerical integration".into(),
                    "%% maxstep - maximal time step for numerical integration".into(),
                    "%% reltol - relative error tolerance;".into(),
                    "%% abstol - absolute error tolerance;".into(),
                    format!("%% {period} - the time period between points to return"),
                    "%%".into(),
                    format!(
                        "%% {}",
                        match count {
                            Count::Embeddings => "variables (init(i),y(i)) denote numbers of embeddings ",
                            Count::Occurrences => "variables (init(i),y(i)) denote numbers occurrences",
                        }
                    ),
                    format!("%% {}", rule_rate_text_octave(rule_rate_convention)),
                ],
            );
            sig::print_newline(logger);
        }
        Encoding::Dotnet => {
            command_line(logger)?;
            print_list(
                logger,
                &[
                    "# THINGS THAT ARE KNOWN FROM KAPPA FILE AND KaSim OPTIONS:".to_string(),
                    "# ".into(),
                    "# init - the initial abundances of each species and token".into(),
                    "# tinit - the initial simulation time (likely 0)".into(),
                    "# tend - the final simulation time ".into(),
                    "# initialstep - initial time step at the beginning of numerical integration".into(),
                    "# maxstep - maximal time step for numerical integration".into(),
                    "# reltol - relative error tolerance;".into(),
                    "# abstol - absolute error tolerance;".into(),
                    format!("# {period} - the time period between points to return"),
                    "#".into(),
                    format!(
                        "# {}",
                        match count {
                            Count::Embeddings => "variables (init(i),y(i)) denote numbers of embeddings ",
                            Count::Occurrences => "variables (init(i),y(i)) denote numbers occurrences",
                        }
                    ),
                    format!("# {}", rule_rate_text_dotnet(rule_rate_convention)),
                    format!("# {}", reaction_rate_text(reaction_rate_convention)),
                ],
            );
        }
        Encoding::Sbml => {
            print_list(logger, &["<?xml version=\"1.0\" encoding=\"UTF-8\"?>"]);
            command_line(logger)?;
            // right-to-left evaluation of `l1 @ l2 @ l3`: the meta ids of
            // the time units (l2) are drawn first, each list from its end
            let l2 = if may_be_not_time_homogeneous {
                let m_mole = sbml_backend::meta_id_of_logger(logger);
                let m_second2 = sbml_backend::meta_id_of_logger(logger);
                let m_second1 = sbml_backend::meta_id_of_logger(logger);
                vec![
                    "<unitDefinition metaid=\"time\" id=\"time\" name=\"time\">".to_string(),
                    "<listOfUnits>".into(),
                    format!("<unit metaid=\"{m_second1}\" kind=\"second\"/>"),
                    "</listOfUnits>".into(),
                    "</unitDefinition>".into(),
                    "<unitDefinition metaid=\"time_per_substance\" id=\"time_per_substance\" name=\"time_per_substance\">".into(),
                    "<listOfUnits>".into(),
                    format!("<unit metaid=\"{m_second2}\" kind=\"second\"/>"),
                    format!("<unit metaid=\"{m_mole}\" kind=\"mole\" exponent=\"-1\"/>"),
                    "</listOfUnits>".into(),
                    "</unitDefinition>".into(),
                ]
            } else {
                vec![]
            };
            let m_litre = sbml_backend::meta_id_of_logger(logger);
            let m_mole = sbml_backend::meta_id_of_logger(logger);
            let mut l: Vec<String> = vec![
                "<sbml xmlns=\"http://www.sbml.org/sbml/level2/version4\" xmlns:celldesigner=\"http://www.sbml.org/2001/ns/celldesigner\" level=\"2\" version=\"4\">".to_string(),
                "<model name=\"KaDe output:\">".into(),
                "<!--".into(),
                "THINGS THAT ARE KNOWN FROM KAPPA FILE AND KaSim OPTIONS:".into(),
                "".into(),
                "init - the initial abundances of each species and token".into(),
                "tinit - the initial simulation time (likely 0)".into(),
                "tend - the final simulation time ".into(),
                "initialstep - initial time step at the beginning of numerical integration".into(),
                "maxstep - maximal time step for numerical integration".into(),
                "reltol - relative error tolerance;".into(),
                "abstol - absolute error tolerance;".into(),
                format!("{period} - the time period between points to return"),
                "".into(),
                match count {
                    Count::Embeddings => "variables denote number of embeddings ",
                    Count::Occurrences => "variables denote numbers occurrences",
                }
                .into(),
                rule_rate_text_dotnet(rule_rate_convention).into(),
                reaction_rate_text(reaction_rate_convention).into(),
                "-->".into(),
                "<listOfUnitDefinitions>".into(),
                "<unitDefinition metaid=\"substance\" id=\"substance\" name=\"substance\">".into(),
                "<listOfUnits>".into(),
                format!("<unit metaid=\"{m_mole}\"  kind=\"mole\"/>"),
                "</listOfUnits>".into(),
                "</unitDefinition>".into(),
                "<unitDefinition metaid=\"volume\" id=\"volume\" name=\"volume\">".into(),
                "<listOfUnits>".into(),
                format!("<unit metaid=\"{m_litre}\" kind=\"litre\"/>"),
                "</listOfUnits>".into(),
                "</unitDefinition>".into(),
            ];
            l.extend(l2);
            l.extend(
                [
                    "</listOfUnitDefinitions>",
                    "<listOfCompartments>",
                    "<compartment metaid=\"default\" id=\"default\" size=\"1\" units=\"volume\"/>",
                    "</listOfCompartments>",
                ]
                .iter()
                .map(|s| s.to_string()),
            );
            print_list(logger, &l);
        }
        Encoding::Maple => {
            command_line(logger)?;
            print_list(
                logger,
                &[
                    "## THINGS THAT ARE KNOWN FROM KAPPA FILE AND KaSim OPTIONS:".to_string(),
                    "## ".into(),
                    "## init - the initial abundances of each species and token".into(),
                    "## tinit - the initial simulation time (likely 0)".into(),
                    "## tend - the final simulation time ".into(),
                    "## initialstep - initial time step at the beginning of numerical integration".into(),
                    "## maxstep - maximal time step for numerical integration".into(),
                    "## reltol - relative error tolerance;".into(),
                    "## abstol - absolute error tolerance;".into(),
                    format!("## {period} - the time period between points to return"),
                    "##".into(),
                    format!(
                        "## {}",
                        match count {
                            Count::Embeddings => "variables (initi(t),yi(t)) denote numbers of embeddings ",
                            Count::Occurrences => "variables (initi(t)),yi(t)) denote numbers occurrences",
                        }
                    ),
                    format!("## {}", rule_rate_text_octave(rule_rate_convention)),
                ],
            );
            sig::print_newline(logger);
        }
        Encoding::Mathematica => {
            command_line(logger)?;
            let rr = match rule_rate_convention {
                RateConvention::Common => "rule rates are corrected by automorphisms of the lhs that induce an automorphism in the rhs as weel; and by the automorphisms of the rhs that induce an automorphism in the lhs as well *)",
                RateConvention::Biochemist => "rule rates are corrected by the number of automorphisms that induce an automorphism in the rhs as well *)",
                RateConvention::DivideByNbrOfAutosInLhs => "rule rates are corrected by the number of automorphisms in the lhs of rules *)",
                RateConvention::NoCorrection => "no correcion is applied on rule rates*)",
            };
            print_list(
                logger,
                &[
                    "(* THINGS THAT ARE KNOWN FROM KAPPA FILE AND KaSim OPTIONS: *)".to_string(),
                    "(* *) ".into(),
                    "(* init - the initial abundances of each species and token *)".into(),
                    "(* tinit - the initial simulation time (likely 0) *)".into(),
                    "(* tend - the final simulation time *)".into(),
                    "(* initialstep - initial time step at the beginning of numerical integration *)".into(),
                    "(* maxstep - maximal time step for numerical integration *)".into(),
                    "(* reltol - relative error tolerance *)".into(),
                    "(* abstol - absolute error tolerance *)".into(),
                    format!("(* {period} - the time period between points to return *)"),
                    "(* *)".into(),
                    format!(
                        "(* {}",
                        match count {
                            Count::Embeddings => "variables (initi[t],yi[t]) denote numbers of embeddings *)",
                            Count::Occurrences => "variables (initi[t]),yi[t]) denote numbers occurrences *)",
                        }
                    ),
                    format!("(* {rr}"),
                ],
            );
            sig::print_newline(logger);
        }
        _ => {}
    }
    Ok(())
}

/// `declare_global logger variable`
pub fn declare_global(logger: &sig::T, variable: V) {
    let s = sig::string_of_array_name(variable);
    if let Encoding::Matlab | Encoding::Octave = sig::get_encoding_format(logger) {
        ofprintf!(logger, "global %s", s);
        sig::print_newline(logger);
    }
}

fn affect_symbol(logger: &sig::T) -> &'static str {
    match sig::get_encoding_format(logger) {
        Encoding::Matlab | Encoding::Octave | Encoding::Mathematica => "=",
        Encoding::Maple => ":=",
        _ => "",
    }
}

fn repeat(mut f: impl FnMut(bool, i64), last: i64) {
    let mut k = 1;
    while k <= last {
        f(k != 1, k);
        k += 1;
    }
}

fn of_t(side: Side, logger: &sig::T, s: &str) -> String {
    let ext = match side {
        Side::Lhs => "_",
        Side::Rhs => "",
    };
    match sig::get_encoding_format(logger) {
        Encoding::Maple => format!("({s})"),
        Encoding::Mathematica => format!("[{s}{ext}]"),
        _ => String::new(),
    }
}

fn instruction_sep(logger: &sig::T) -> &'static str {
    match sig::get_encoding_format(logger) {
        Encoding::Maple => ":",
        Encoding::Mathematica | Encoding::Matlab | Encoding::Octave => ";",
        _ => "",
    }
}

fn csv_sep(logger: &sig::T) -> String {
    sig::csv_sep(logger).to_string()
}

/// `initialize ~nodevar logger variable`
pub fn initialize(nodevar: i64, logger: &sig::T, variable: V) {
    match sig::get_encoding_format(logger) {
        Encoding::Matlab | Encoding::Octave => {
            let name = sig::string_of_array_name(variable);
            let sep = instruction_sep(logger);
            let pat = match variable {
                V::Rate(_) | V::Rated(_) | V::Rateun(_) | V::Rateund(_) => Some("%s=zeros(nrules,1)%s"),
                V::StochiometricCoef(..) => Some("%s=zeros(nrules,max_stoc_coef)%s"),
                V::JacobianStochiometricCoef(..) => Some("%s=zeros(nrules,max_stoc_coef,nodevar)%s"),
                V::JacobianRate(..) | V::JacobianRateun(..) | V::JacobianRated(..) | V::JacobianRateund(..) => {
                    Some("%s=zeros(nrules,nodevar)%s")
                }
                V::Expr(_) => Some("%s=zeros(nvar,1)%s"),
                V::Init(_) => Some("%s=sparse(nodevar,1)%s"),
                V::Initbis(_) | V::Concentration(_) | V::Deriv(_) => Some("%s=zeros(nodevar,1)%s"),
                V::Jacobian(..) => Some("%s=sparse(nodevar,nodevar)%s"),
                V::JacobianVar(..) => Some("%s=sparse(nvar,nodevar)%s"),
                V::Obs(_) => Some("%s=zeros(nobs,1)%s"),
                V::Tmp => Some("%s = zeros(nodevar,1)%s"),
                _ => None,
            };
            if let Some(p) = pat {
                ofprintf!(logger, p, name, sep);
                sig::print_newline(logger);
            }
        }
        Encoding::Json | Encoding::Maple | Encoding::Mathematica => match variable {
            V::Init(_) => repeat(
                |_, k| {
                    ofprintf!(
                        logger,
                        "%s%i%s0%s",
                        sig::string_of_array_name(variable),
                        k,
                        affect_symbol(logger),
                        instruction_sep(logger)
                    );
                    sig::print_newline(logger);
                },
                nodevar - 1,
            ),
            V::Deriv(_) => repeat(
                |_, k| {
                    ofprintf!(
                        logger,
                        "%s%i%s%s0%s",
                        sig::string_of_array_name(variable),
                        k,
                        of_t(Side::Lhs, logger, "t"),
                        affect_symbol(logger),
                        instruction_sep(logger)
                    );
                    sig::print_newline(logger);
                },
                nodevar - 1,
            ),
            _ => {}
        },
        _ => {}
    }
}

/// `print_newline logger` (only for the Octave/Matlab/Mathematica/Maple
/// backends)
pub fn print_newline(logger: &sig::T) {
    if let Encoding::Matlab | Encoding::Octave | Encoding::Mathematica | Encoding::Maple = sig::get_encoding_format(logger) {
        sig::print_newline(logger)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinOpPos {
    Prefix,
    Infix,
}

fn bin_op_pos(op: BinAlgOp) -> BinOpPos {
    match op {
        BinAlgOp::Mult | BinAlgOp::Pow | BinAlgOp::Minus | BinAlgOp::Sum | BinAlgOp::Div => BinOpPos::Infix,
        BinAlgOp::Min | BinAlgOp::Modulo | BinAlgOp::Max => BinOpPos::Prefix,
    }
}

fn string_of_bin_op(logger: &sig::T, op: BinAlgOp) -> &'static str {
    match op {
        BinAlgOp::Mult => "*",
        BinAlgOp::Pow => {
            if sig::get_encoding_format(logger) == Encoding::Matlab {
                "^"
            } else {
                "**"
            }
        }
        BinAlgOp::Minus => "-",
        BinAlgOp::Sum => "+",
        BinAlgOp::Div => "/",
        BinAlgOp::Min => "min",
        BinAlgOp::Modulo => "mod",
        BinAlgOp::Max => "max",
    }
}

fn is_fun(op: UnAlgOp) -> bool {
    !matches!(op, UnAlgOp::UMinus)
}

/// `parenthesis_mode`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParenthesisMode {
    Always,
    Never,
    InSum,
    InProduct,
    InPower,
}
use ParenthesisMode as PM;

fn parenthesis_needed(pm: Option<PM>) -> bool {
    !matches!(pm, Some(PM::Never))
}

fn parenthesis_needed_in_sum(pm: Option<PM>) -> bool {
    !matches!(pm, Some(PM::Never | PM::InSum))
}

fn parenthesis_needed_in_product(pm: Option<PM>) -> bool {
    !matches!(pm, Some(PM::Never | PM::InProduct | PM::InSum))
}

fn parenthesis_needed_in_power(pm: Option<PM>) -> bool {
    !matches!(pm, Some(PM::Never | PM::InProduct | PM::InSum | PM::InPower))
}

fn keep_none<A, B>(a: Option<A>, b: Option<B>) -> Option<B> {
    match a {
        None => None,
        Some(_) => b,
    }
}

fn parenthesis_needed_in_bin_op(pm: Option<PM>, op: BinAlgOp) -> (bool, Option<PM>, Option<PM>) {
    let kn = |a: PM| keep_none(pm, Some(a));
    match op {
        BinAlgOp::Mult => (parenthesis_needed_in_product(pm), kn(PM::InProduct), kn(PM::InProduct)),
        BinAlgOp::Pow => (parenthesis_needed_in_power(pm), kn(PM::InPower), kn(PM::InPower)),
        BinAlgOp::Minus => (parenthesis_needed_in_sum(pm), kn(PM::InSum), kn(PM::Always)),
        BinAlgOp::Sum => (parenthesis_needed_in_sum(pm), kn(PM::InSum), kn(PM::InSum)),
        BinAlgOp::Div => (parenthesis_needed_in_product(pm), kn(PM::InProduct), kn(PM::Always)),
        BinAlgOp::Min | BinAlgOp::Max => (parenthesis_needed(pm), kn(PM::Never), kn(PM::Never)),
        BinAlgOp::Modulo => (true, kn(PM::Never), kn(PM::Never)),
    }
}

fn parenthesis_needed_in_un_op(pm: Option<PM>, op: UnAlgOp) -> (bool, bool, Option<PM>) {
    if is_fun(op) {
        (false, true, keep_none(pm, Some(PM::Never)))
    } else {
        (true, false, keep_none(pm, Some(PM::Always)))
    }
}

fn parenthesis_needed_in_bin_bool_op(pm: Option<PM>) -> (bool, Option<PM>) {
    match pm {
        None => (true, None),
        Some(PM::Never) => (false, Some(PM::Always)),
        Some(_) => (true, Some(PM::Always)),
    }
}

fn octave_matlab(f: Encoding) -> bool {
    matches!(f, Encoding::Matlab | Encoding::Octave)
}
fn dotnet_format(f: Encoding) -> bool {
    f == Encoding::Dotnet
}
fn mathematica(f: Encoding) -> bool {
    f == Encoding::Mathematica
}
fn mathematica_maple(f: Encoding) -> bool {
    matches!(f, Encoding::Mathematica | Encoding::Maple)
}

/// `show_time_advance logger`
pub fn show_time_advance(logger: &sig::T) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        sig::print_string(logger, "t");
        sig::print_newline(logger)
    }
}

/// `associate_nonnegative logger bool`
pub fn associate_nonnegative(logger: &sig::T, b: bool) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        ofprintf!(
            logger,
            "%s%s%s%s",
            sig::string_of_variable(Side::Lhs, logger, V::NonNegative),
            affect_symbol(logger),
            if b { "true" } else { "false" },
            instruction_sep(logger)
        );
        sig::print_newline(logger)
    }
}

fn replace_exp(s: &str) -> String {
    let l: Vec<&str> = s.split('e').collect();
    match l.as_slice() {
        [a, b] => format!("{a}*^{b}"),
        _ => s.to_string(),
    }
}

fn internal_error(msg: &str, loc: &kappa_ds::loc::Loc) -> KappaError {
    KappaError::InternalError(msg.as_bytes().to_vec(), loc.clone())
}

/// `print_alg_expr ?init_mode ?parenthesis_mode string_of_var_id logger
/// logger_err alg_expr network_handler`
#[allow(clippy::too_many_arguments)]
pub fn print_alg_expr(
    init_mode: Option<bool>,
    parenthesis_mode: Option<ParenthesisMode>,
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_err: &Logger,
    alg_expr: &Expr,
    nh: &Handler,
) -> KResult<()> {
    let var = if init_mode == Some(true) { "init" } else { "y" };
    let format = sig::get_encoding_format(logger);
    let loc = &alg_expr.1;
    match format {
        Encoding::Matlab | Encoding::Octave | Encoding::Mathematica | Encoding::Maple | Encoding::Dotnet => match &alg_expr.0 {
            AlgExpr::Const(Nbr::I(n)) => ofprintf!(logger, "%i", *n),
            AlgExpr::Const(Nbr::I64(n)) => ofprintf!(logger, "%i", ocaml_compat::int63::of_int64(*n)),
            AlgExpr::Const(Nbr::F(f)) => {
                let i = ocaml_compat::int63::int_of_float(*f);
                if (i as f64) == *f {
                    ofprintf!(logger, "%i", i)
                } else if mathematica(format) {
                    let s = replace_exp(&format_g(*f, 6, false));
                    sig::print_string(logger, &s)
                } else {
                    ofprintf!(logger, "%g", *f)
                }
            }
            AlgExpr::AlgVar(x) => {
                if octave_matlab(format) {
                    ofprintf!(logger, "var(%i)", (nh.int_of_obs)(*x))
                } else if mathematica_maple(format) {
                    let ext = match init_mode {
                        Some(true) => of_t(Side::Rhs, logger, "0"),
                        _ => of_t(Side::Rhs, logger, "t"),
                    };
                    ofprintf!(logger, "var%i%s", (nh.int_of_obs)(*x), ext)
                } else if dotnet_format(format) {
                    sig::print_string(logger, &string_of_var_id((nh.int_of_obs)(*x)))
                }
            }
            AlgExpr::DiffToken(e, id) if matches!(e.0, AlgExpr::AlgVar(_)) => {
                let x = match e.0 {
                    AlgExpr::AlgVar(x) => x,
                    _ => 0,
                };
                if octave_matlab(format) {
                    ofprintf!(logger, "jacvar(%i,%i)", (nh.int_of_obs)(x), *id)
                } else if dotnet_format(format) {
                    return Err(internal_error("Differentiated expressions are not allowed in DOTNET backend!!!", loc));
                }
            }
            AlgExpr::DiffKappaInstance(e, id) if matches!(e.0, AlgExpr::AlgVar(_)) => {
                let x = match e.0 {
                    AlgExpr::AlgVar(x) => x,
                    _ => 0,
                };
                if octave_matlab(format) {
                    ofprintf!(logger, "jacvar(%i,%i)", (nh.int_of_obs)(x), (nh.int_of_kappa_instance)(*id))
                } else if dotnet_format(format) {
                    return Err(internal_error("Differentiated expressions are not allowed in DOTNET backend!!!", loc));
                }
            }
            AlgExpr::DiffToken(..) | AlgExpr::DiffKappaInstance(..) => {
                return Err(internal_error("Differentiation should be pushed to the leaves of the expression!!!", loc))
            }
            AlgExpr::KappaInstance(x) => {
                if octave_matlab(format) {
                    ofprintf!(logger, "%s(%i)", var, (nh.int_of_kappa_instance)(*x))
                } else if mathematica_maple(format) {
                    let ext = match init_mode {
                        Some(true) => String::new(),
                        _ => of_t(Side::Rhs, logger, "t"),
                    };
                    ofprintf!(logger, "%s%i%s", var, (nh.int_of_kappa_instance)(*x), ext)
                } else if dotnet_format(format) {
                    sbml_backend::warn_expr(
                        None,
                        loc,
                        "DOTNET backend does not support kappa expression in rates for rules: cowardly replacing it with 0",
                        logger,
                        logger_err,
                    );
                    sig::print_string(logger, "0")
                }
            }
            AlgExpr::TokenId(x) => {
                if octave_matlab(format) {
                    ofprintf!(logger, "%s(%i)", var, (nh.int_of_token_id)(*x))
                } else if mathematica_maple(format) {
                    let ext = match init_mode {
                        Some(true) => String::new(),
                        _ => of_t(Side::Rhs, logger, "t"),
                    };
                    // sic: int_of_kappa_instance
                    ofprintf!(logger, "%s%i%s", var, (nh.int_of_kappa_instance)(*x), ext)
                } else if dotnet_format(format) {
                    sbml_backend::warn_expr(
                        None,
                        loc,
                        "DOTNET backend does not support token values in rates for rules: cowardly replacing it with 0",
                        logger,
                        logger_err,
                    );
                    sig::print_string(logger, "0")
                }
            }
            AlgExpr::StateAlgOp(StateAlgOp::TmaxVar) => sig::print_string(logger, "tend"),
            AlgExpr::StateAlgOp(StateAlgOp::CpuTime) => sig::print_string(logger, "0"),
            AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => {
                if dotnet_format(format) {
                    sbml_backend::warn_expr(
                        None,
                        loc,
                        "DOTNET backend does not support time-dependent expressions in rates for rules: cowardly replacing it with 0",
                        logger,
                        logger_err,
                    );
                    sig::print_string(logger, "0")
                } else {
                    sig::print_string(logger, "t")
                }
            }
            AlgExpr::StateAlgOp(StateAlgOp::EventVar) => sig::print_string(logger, "0"),
            AlgExpr::StateAlgOp(StateAlgOp::EmaxVar) => sig::print_string(logger, "event_max"),
            AlgExpr::StateAlgOp(StateAlgOp::NullEventVar) => sig::print_string(logger, "0"),
            AlgExpr::BinAlgOp(op, a, b) => {
                let (pn, mode1, mode2) = parenthesis_needed_in_bin_op(parenthesis_mode, *op);
                let string_op = string_of_bin_op(logger, *op);
                match bin_op_pos(*op) {
                    BinOpPos::Infix => {
                        if pn {
                            sig::print_string(logger, "(");
                        }
                        print_alg_expr(init_mode, mode1, string_of_var_id, logger, logger_err, a, nh)?;
                        sig::print_string(logger, string_op);
                        print_alg_expr(init_mode, mode2, string_of_var_id, logger, logger_err, b, nh)?;
                        if pn {
                            sig::print_string(logger, ")");
                        }
                    }
                    BinOpPos::Prefix => {
                        sig::print_string(logger, string_op);
                        sig::print_string(logger, "(");
                        print_alg_expr(init_mode, mode1, string_of_var_id, logger, logger_err, a, nh)?;
                        sig::print_string(logger, ",");
                        print_alg_expr(init_mode, mode2, string_of_var_id, logger, logger_err, b, nh)?;
                        sig::print_string(logger, ")");
                    }
                }
            }
            AlgExpr::UnAlgOp(op, a) => {
                let (outside, inside, mode) = parenthesis_needed_in_un_op(parenthesis_mode, *op);
                if outside {
                    sig::print_string(logger, "(");
                }
                sig::print_string(logger, sig::string_of_un_op(logger, *op));
                if inside {
                    sig::print_string(logger, "(");
                }
                print_alg_expr(init_mode, mode, string_of_var_id, logger, logger_err, a, nh)?;
                if inside {
                    sig::print_string(logger, ")");
                }
                if outside {
                    sig::print_string(logger, ")");
                }
            }
            AlgExpr::If(cond, yes, no) => {
                let mode = keep_none(parenthesis_mode, Some(PM::Never));
                sig::print_string(logger, "merge(");
                print_bool_expr(mode, init_mode, string_of_var_id, logger, logger_err, cond, nh)?;
                sig::print_string(logger, ",");
                print_alg_expr(init_mode, mode, string_of_var_id, logger, logger_err, yes, nh)?;
                sig::print_string(logger, ",");
                print_alg_expr(init_mode, mode, string_of_var_id, logger, logger_err, no, nh)?;
                sig::print_string(logger, ")");
            }
        },
        Encoding::Sbml => {
            sig::print_string(logger, "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">");
            sbml_backend::print_alg_expr_in_sbml(string_of_var_id, logger, logger_err, alg_expr, nh)?;
            sig::print_string(logger, "</math>");
        }
        _ => {}
    }
    Ok(())
}

/// `print_bool_expr ?parenthesis_mode ?init_mode string_of_var_id logger
/// logger_err expr network_handler`
#[allow(clippy::too_many_arguments)]
pub fn print_bool_expr(
    parenthesis_mode: Option<ParenthesisMode>,
    init_mode: Option<bool>,
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_err: &Logger,
    expr: &BExpr,
    nh: &Handler,
) -> KResult<()> {
    match sig::get_encoding_format(logger) {
        Encoding::Matlab | Encoding::Octave | Encoding::Mathematica | Encoding::Maple => match &expr.0 {
            BoolExpr::True => sig::print_string(logger, "true"),
            BoolExpr::False => sig::print_string(logger, "false"),
            BoolExpr::CompareOp(op, a, b) => {
                let mode = keep_none(parenthesis_mode, Some(PM::Never));
                print_alg_expr(init_mode, mode, string_of_var_id, logger, logger_err, a, nh)?;
                sig::print_string(logger, sig::string_of_compare_op(logger, *op));
                print_alg_expr(init_mode, mode, string_of_var_id, logger, logger_err, b, nh)?;
                sig::print_string(logger, ")");
            }
            BoolExpr::BinBoolOp(op, a, b) => {
                let (do_paren, mode) = parenthesis_needed_in_bin_bool_op(parenthesis_mode);
                if do_paren {
                    sig::print_string(logger, "(");
                }
                print_bool_expr(mode, init_mode, string_of_var_id, logger, logger_err, a, nh)?;
                sig::print_string(logger, sig::string_of_bin_bool_op(logger, *op));
                print_bool_expr(None, init_mode, string_of_var_id, logger, logger_err, b, nh)?;
                if do_paren {
                    sig::print_string(logger, ")");
                }
            }
            BoolExpr::UnBoolOp(op, a) => {
                sig::print_string(logger, sig::string_of_un_bool_op(logger, *op));
                print_bool_expr(Some(PM::Always), init_mode, string_of_var_id, logger, logger_err, a, nh)?;
            }
        },
        Encoding::Sbml => {
            sig::print_string(logger, "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">");
            sbml_backend::print_bool_expr_in_sbml(string_of_var_id, logger, logger_err, expr, nh)?;
            sig::print_string(logger, "</math>");
        }
        _ => {}
    }
    Ok(())
}

/// `print_alg_expr_few_parenthesis ?init_mode string_of_var_id logger
/// logger_err alg_expr network_handler`
pub fn print_alg_expr_few_parenthesis(
    init_mode: Option<bool>,
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_err: &Logger,
    alg_expr: &Expr,
    nh: &Handler,
) -> KResult<()> {
    let e = alg_expr_extra::simplify_ref(alg_expr)?;
    print_alg_expr(init_mode, Some(PM::Never), string_of_var_id, logger, logger_err, e.as_ref().unwrap_or(alg_expr), nh)
}

fn string_of_variable_sbml(string_of_var_id: &dyn Fn(i64) -> String, variable: V) -> String {
    match variable {
        V::Expr(i) => string_of_var_id(i),
        V::Concentration(i) => format!("s{i}"),
        V::Obs(_)
        | V::Init(_)
        | V::Initbis(_)
        | V::Deriv(_)
        | V::Jacobian(..)
        | V::JacobianVar(..)
        | V::NonNegative
        | V::Tinit
        | V::Tend
        | V::MaxStep
        | V::InitialStep
        | V::AbsTol
        | V::RelTol
        | V::PeriodTPoints
        | V::NRules
        | V::NOdeVar
        | V::NVar
        | V::NObs
        | V::NRows
        | V::NMaxStocCoef
        | V::Tmp => sig::string_of_array_name(variable).to_string(),
        V::TimeScaleFactor => "t_correct_dimmension".into(),
        V::CurrentTime => "t".into(),
        V::Rate(i) => format!("k{i}"),
        V::Rated(i) => format!("kd{i}"),
        V::Rateun(i) => format!("kun{i}"),
        V::Rateund(i) => format!("kdun{i}"),
        V::JacobianRate(..)
        | V::JacobianRateun(..)
        | V::JacobianRated(..)
        | V::JacobianRateund(..)
        | V::StochiometricCoef(..)
        | V::JacobianStochiometricCoef(..) => String::new(),
    }
}

fn unit_of_variable_sbml(variable: V) -> Option<&'static str> {
    match variable {
        V::CurrentTime | V::PeriodTPoints | V::MaxStep | V::InitialStep | V::Tinit | V::Tend => Some("time"),
        V::TimeScaleFactor => Some("time-per-substance"),
        V::Obs(_) | V::Init(_) | V::Concentration(_) | V::StochiometricCoef(..) | V::AbsTol | V::RelTol | V::Initbis(_) => Some("substance"),
        _ => None,
    }
}

fn print_sbml_parameters(
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    variable: V,
    expr: Nbr,
) {
    let unit_string = match unit_of_variable_sbml(variable) {
        None => String::new(),
        Some(x) => format!(" units=\"{x}\""),
    };
    let id = string_of_variable_sbml(string_of_var_id, variable);
    sig::set_id_of_global_parameter(logger, variable, &id);
    if sbml_backend::is_sbml(logger) {
        let opt = || {
            format!(
                "metaid=\"{}\" id=\"{}\" value=\"{}\"{}",
                sbml_backend::meta_id_of_logger(logger),
                id,
                expr.to_ocaml_string(),
                unit_string
            )
        };
        sbml_backend::single_box(Some(&opt), logger_buffer, logger_err, "parameter");
    }
    if sbml_backend::is_dotnet(logger) {
        let opt = || format!("{} {} {}", sbml_backend::dotnet_id_of_logger(logger), id, expr.to_ocaml_string());
        sbml_backend::single_box(Some(&opt), logger_buffer, logger_err, "");
    }
}

/// `print_comment ?breakline logger ?filter_in ?filter_out string`
pub fn print_comment(breakline: Option<bool>, logger: &sig::T, filter_in: Option<&[Encoding]>, filter_out: &[Encoding], string: &str) {
    let breakline = breakline.unwrap_or(false);
    if string.is_empty() {
        return;
    }
    let format = sig::get_encoding_format(logger);
    if !shall_i_do_it(format, filter_in, filter_out) {
        return;
    }
    match format {
        Encoding::Matlab | Encoding::Octave => {
            ofprintf!(logger, "%% %s", string);
            if breakline {
                sig::print_newline(logger)
            }
        }
        Encoding::Maple => {
            ofprintf!(logger, "# %s", string);
            if breakline {
                sig::print_newline(logger)
            }
        }
        Encoding::Mathematica => {
            ofprintf!(logger, "(* %s *)", string);
            if breakline {
                sig::print_newline(logger)
            }
        }
        Encoding::Sbml => {
            ofprintf!(logger, "<!-- %s -->", sbml_backend::string_in_comment(string).unwrap_or_default());
            if breakline {
                sig::print_newline(logger)
            } else {
                sig::print_breakable_hint(logger)
            }
        }
        Encoding::Dotnet => {
            ofprintf!(logger, "# %s", sbml_backend::string_in_comment(string).unwrap_or_default());
            if breakline {
                sig::print_newline(logger)
            } else {
                sig::print_breakable_hint(logger)
            }
        }
        _ => {}
    }
}

/// `is_time expr`
pub fn is_time(expr: &Expr) -> bool {
    matches!(expr.0, AlgExpr::StateAlgOp(StateAlgOp::TimeVar))
}

fn print_comment_simple(logger: &sig::T, comment: &str) {
    print_comment(None, logger, None, &[], comment)
}

fn tail_comment(logger: &sig::T, comment: &str) {
    sig::print_string(logger, instruction_sep(logger));
    if !comment.is_empty() {
        sig::print_string(logger, " ");
    }
    print_comment_simple(logger, comment);
    sig::print_newline(logger);
}

/// `associate ~propagate_constants ?init_mode ?comment string_of_var_id
/// logger logger_buffer logger_err variable alg_expr network_handler`
#[allow(clippy::too_many_arguments)]
pub fn associate(
    propagate_constants: bool,
    init_mode: Option<bool>,
    comment: Option<&str>,
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    variable: V,
    alg_expr: &Expr,
    nh: &Handler,
) -> KResult<()> {
    let init_mode = init_mode.unwrap_or(false);
    let comment = comment.unwrap_or("");
    sig::set_expr(logger, variable, alg_expr.clone());
    match sig::get_encoding_format(logger) {
        Encoding::Matlab | Encoding::Octave | Encoding::Mathematica => {
            ofprintf!(logger, "%s=", sig::string_of_variable(Side::Lhs, logger, variable));
            print_alg_expr_few_parenthesis(Some(init_mode), string_of_var_id, logger, logger_err, alg_expr, nh)?;
            tail_comment(logger, comment);
        }
        Encoding::Maple => {
            let name = sig::string_of_array_name(variable);
            match variable {
                V::Expr(i) | V::Concentration(i) | V::Obs(i) | V::Deriv(i) | V::Rate(i) | V::Rated(i) | V::Rateun(i) | V::Rateund(i) => {
                    ofprintf!(logger, "%s%i:=(t -> ", name, i);
                    print_alg_expr_few_parenthesis(Some(init_mode), string_of_var_id, logger, logger_err, alg_expr, nh)?;
                    ofprintf!(logger, ")%s", instruction_sep(logger));
                    if !comment.is_empty() {
                        sig::print_string(logger, " ");
                    }
                    print_comment_simple(logger, comment);
                    sig::print_newline(logger);
                }
                V::StochiometricCoef(a, b) => {
                    ofprintf!(logger, "%s%i_%i:=(t -> ", name, a, b);
                    print_alg_expr_few_parenthesis(Some(init_mode), string_of_var_id, logger, logger_err, alg_expr, nh)?;
                    ofprintf!(logger, ")%s", instruction_sep(logger));
                    if !comment.is_empty() {
                        sig::print_string(logger, " ");
                    }
                    print_comment_simple(logger, comment);
                    sig::print_newline(logger);
                }
                V::Init(i) | V::Initbis(i) => {
                    ofprintf!(logger, "%s%i:=", name, i);
                    print_alg_expr_few_parenthesis(Some(init_mode), string_of_var_id, logger, logger_err, alg_expr, nh)?;
                    tail_comment(logger, comment);
                }
                V::Jacobian(..)
                | V::JacobianVar(..)
                | V::JacobianRate(..)
                | V::JacobianRated(..)
                | V::JacobianRateun(..)
                | V::JacobianRateund(..)
                | V::JacobianStochiometricCoef(..) => {}
                _ => {
                    ofprintf!(logger, "%s:=", name);
                    print_alg_expr_few_parenthesis(Some(init_mode), string_of_var_id, logger, logger_err, alg_expr, nh)?;
                    tail_comment(logger, comment);
                }
            }
        }
        Encoding::Dotnet => {
            if propagate_constants {
                return Ok(());
            }
            let doit = |must_be_fresh: bool, suffix: &str| -> KResult<()> {
                let id_init = string_of_variable_sbml(string_of_var_id, variable);
                let id = if must_be_fresh { sig::allocate_fresh_name(logger, &id_init, suffix) } else { id_init };
                sig::flag_dangerous(logger, variable, &id);
                if !sig::is_dangerous_ode_variable(logger, variable) {
                    ofprintf!(logger_buffer, "%s %s ", sbml_backend::dotnet_id_of_logger(logger), id);
                    let alg_expr = sbml_backend::propagate_dangerous_var_names_in_alg_expr(logger, nh, alg_expr)?;
                    print_alg_expr_few_parenthesis(Some(init_mode), string_of_var_id, logger_buffer, logger_err, &alg_expr, nh)?;
                    sig::print_newline(logger_buffer);
                }
                Ok(())
            };
            let doit_const = |must_be_fresh: bool, suffix: &str, cst: Nbr| {
                let id_init = string_of_variable_sbml(string_of_var_id, variable);
                let id = if must_be_fresh { sig::allocate_fresh_name(logger, &id_init, suffix) } else { id_init.clone() };
                sig::allocate(logger, &id_init);
                sig::flag_dangerous(logger, variable, &id);
                if !sig::is_dangerous_ode_variable(logger, variable) {
                    ofprintf!(logger_buffer, "%s %s %s", sbml_backend::dotnet_id_of_logger(logger), id, cst.to_ocaml_string());
                    sig::print_newline(logger_buffer);
                }
            };
            let doit_obs = || -> KResult<()> {
                let id = comment;
                let expr = alg_expr_extra::simplify_ref(alg_expr)?;
                let expr = expr.as_ref().unwrap_or(alg_expr);
                if is_time(expr) {
                    return Ok(());
                }
                let lin = lin_comb::of_expr(&|i| sig::get_expr(logger, V::Expr((nh.int_of_obs)(i))), expr)?;
                match lin {
                    Some(lin) => {
                        ofprintf!(logger_buffer, "%i %s ", sig::get_fresh_obs_id(logger), id);
                        lin_comb::print(
                            ",",
                            "*",
                            &|logger, i| ofprintf!(logger, "%i", i),
                            &|logger, i| ofprintf!(logger, "%i", i),
                            logger,
                            &lin,
                        );
                    }
                    None => print_comment_simple(logger, &format!("Obs {id} is ignored: it is not linear")),
                }
                sig::print_newline(logger_buffer);
                Ok(())
            };
            match (variable, init_mode) {
                (V::Tinit | V::Tend | V::PeriodTPoints, _) => doit(false, "")?,
                (V::Expr(_), true) => {
                    if let Some(cst) = sbml_backend::eval_const_alg_expr(logger, nh, alg_expr)? {
                        doit_const(false, "", cst)
                    }
                }
                (V::Rate(_) | V::Rated(_) | V::Rateun(_) | V::Rateund(_), _) => {
                    if is_constant(alg_expr) || (!propagate_constants && !matches!(alg_expr.0, AlgExpr::AlgVar(_))) {
                        doit(true, "_")?
                    }
                }
                (V::Obs(_), _) => doit_obs()?,
                _ => {}
            }
        }
        Encoding::Sbml => match (variable, init_mode) {
            (V::Expr(_), true) => {
                if is_constant(alg_expr) {
                    let v = sbml_backend::eval_init_alg_expr(logger, nh, alg_expr)?;
                    print_sbml_parameters(string_of_var_id, logger, logger_buffer, logger_err, variable, v)
                }
            }
            (V::Tinit | V::Tend | V::PeriodTPoints, _) => {
                let v = sbml_backend::eval_init_alg_expr(logger, nh, alg_expr)?;
                print_sbml_parameters(string_of_var_id, logger, logger_buffer, logger_err, variable, v)
            }
            (V::Rate(_) | V::Rated(_) | V::Rateun(_) | V::Rateund(_), _) if is_constant(alg_expr) => {
                let v = sbml_backend::eval_init_alg_expr(logger, nh, alg_expr)?;
                print_sbml_parameters(string_of_var_id, logger, logger_buffer, logger_err, variable, v)
            }
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

/// `associate_nrows logger`
pub fn associate_nrows(logger: &sig::T) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        print_list(logger, &[format!("nrows = length(vt){}", instruction_sep(logger))]);
        sig::print_newline(logger)
    }
}

/// `associate_t logger n`
pub fn associate_t(logger: &sig::T, n: i64) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        ofprintf!(logger, "t = y(%i)%s", n, instruction_sep(logger));
        sig::print_newline(logger)
    }
}

/// `init_time logger n`
pub fn init_time(logger: &sig::T, n: i64) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        ofprintf!(logger, "y(%i) = t%s", n, instruction_sep(logger));
        sig::print_newline(logger)
    }
}

fn inc_symbol(logger: &sig::T, string: &str, varrhs: &str) -> String {
    match sig::get_encoding_format(logger) {
        Encoding::Matlab | Encoding::Octave | Encoding::Maple | Encoding::Mathematica => {
            format!("{}{}{}", affect_symbol(logger), varrhs, string)
        }
        _ => String::new(),
    }
}

/// `increment ?init_mode ?comment string_of_var_id logger logger_err
/// variable alg_expr network`
#[allow(clippy::too_many_arguments)]
pub fn increment(
    init_mode: Option<bool>,
    comment: Option<&str>,
    string_of_var_id: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_err: &Logger,
    variable: V,
    alg_expr: &Expr,
    network: &Handler,
) -> KResult<()> {
    let init_mode = init_mode.unwrap_or(false);
    let comment = comment.unwrap_or("");
    if let Encoding::Matlab | Encoding::Octave | Encoding::Maple | Encoding::Mathematica = sig::get_encoding_format(logger) {
        let varlhs = sig::string_of_variable(Side::Lhs, logger, variable);
        let varrhs = sig::string_of_variable(Side::Rhs, logger, variable);
        ofprintf!(logger, "%s%s", varlhs, inc_symbol(logger, "+", &varrhs));
        print_alg_expr(Some(init_mode), Some(PM::InSum), string_of_var_id, logger, logger_err, alg_expr, network)?;
        tail_comment(logger, comment);
    }
    Ok(())
}

fn apply_correct(string_of_var: &dyn Fn(V) -> String, correct: Correct, var: V) -> String {
    let s = string_of_var(var);
    match correct {
        Correct::Nil | Correct::Div(1) | Correct::Mul(1) => s,
        Correct::Div(i) => format!("{s}/{i}"),
        Correct::Mul(i) => format!("{i}*{s}"),
    }
}

fn apply_empty(correct: Correct) -> String {
    match correct {
        Correct::Nil | Correct::Div(1) | Correct::Mul(1) => String::new(),
        Correct::Div(i) => format!("/{i}"),
        Correct::Mul(i) => format!("*{i}"),
    }
}

fn correct_rates(logger: &sig::T, nauto_in_lhs: i64, nocc: i64, b: bool) -> bool {
    if nauto_in_lhs == nocc {
        b
    } else if nocc == 1 {
        if b {
            ofprintf!(logger, "/%i", nauto_in_lhs)
        } else {
            ofprintf!(logger, "1/%i", nauto_in_lhs)
        }
        true
    } else if nauto_in_lhs == 1 {
        if b {
            ofprintf!(logger, "*%i", nocc)
        } else {
            ofprintf!(logger, "%i", nocc)
        }
        true
    } else {
        if b {
            ofprintf!(logger, "*%i/%i", nocc, nauto_in_lhs)
        } else {
            ofprintf!(logger, "%i/%i", nocc, nauto_in_lhs)
        }
        true
    }
}

fn rhs(logger: &sig::T) -> impl Fn(V) -> String + '_ {
    move |v| sig::string_of_variable(Side::Rhs, logger, v)
}

fn print_nauto_rate(logger: &sig::T, nauto_in_species: i64, nauto_in_lhs: i64, nocc: i64) {
    let b = if nauto_in_species == 1 {
        false
    } else {
        ofprintf!(logger, "%i", nauto_in_species);
        true
    };
    let b = correct_rates(logger, nauto_in_lhs, nocc, b);
    if b {
        sig::print_string(logger, "*");
    }
}

#[allow(clippy::too_many_arguments)]
fn gen(
    string: &str,
    logger: &sig::T,
    var_species: V,
    nauto_in_species: i64,
    nauto_in_lhs: i64,
    nocc: i64,
    var_rate: V,
    var_list: &[(V, Correct)],
) {
    if let Encoding::Matlab | Encoding::Octave | Encoding::Maple | Encoding::Mathematica = sig::get_encoding_format(logger) {
        let varlhs = sig::string_of_variable(Side::Lhs, logger, var_species);
        let varrhs = sig::string_of_variable(Side::Rhs, logger, var_species);
        ofprintf!(logger, "%s%s", varlhs, inc_symbol(logger, string, &varrhs));
        print_nauto_rate(logger, nauto_in_species, nauto_in_lhs, nocc);
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, var_rate));
        for (var, correct) in var_list {
            ofprintf!(logger, "*%s", apply_correct(&rhs(logger), *correct, *var));
        }
        sig::print_string(logger, instruction_sep(logger));
        sig::print_newline(logger);
    }
}

/// `consume logger var_species ~nauto_in_species ~nauto_in_lhs ~nocc
/// var_rate var_list`
#[allow(clippy::too_many_arguments)]
pub fn consume(logger: &sig::T, var_species: V, nauto_in_species: i64, nauto_in_lhs: i64, nocc: i64, var_rate: V, var_list: &[(V, Correct)]) {
    gen("-", logger, var_species, nauto_in_species, nauto_in_lhs, nocc, var_rate, var_list)
}

/// `produce`
#[allow(clippy::too_many_arguments)]
pub fn produce(logger: &sig::T, var_species: V, nauto_in_species: i64, nauto_in_lhs: i64, nocc: i64, var_rate: V, var_list: &[(V, Correct)]) {
    gen("+", logger, var_species, nauto_in_species, nauto_in_lhs, nocc, var_rate, var_list)
}

fn print_conc_list<'a>(logger: &sig::T, l: impl Iterator<Item = &'a (i64, Correct)>) {
    for (var, correct) in l {
        ofprintf!(logger, "*%s", apply_correct(&rhs(logger), *correct, V::Concentration(*var)));
    }
}

#[allow(clippy::too_many_arguments)]
fn gen_deriv(
    string: &str,
    logger: &sig::T,
    var_species: V,
    nauto_in_species: i64,
    nauto_in_lhs: i64,
    nocc: i64,
    var_rate: V,
    var_list: &[(i64, Correct)],
    dep: &BTreeSet<i64>,
) -> KResult<()> {
    if !octave_matlab(sig::get_encoding_format(logger)) {
        return Ok(());
    }
    for &dt in dep {
        let dv = sig::variable_of_derived_variable(var_species, dt)?;
        let var_dt_lhs = sig::string_of_variable(Side::Lhs, logger, dv);
        let var_dt_rhs = sig::string_of_variable(Side::Rhs, logger, dv);
        ofprintf!(logger, "%s%s%s%s", var_dt_lhs, affect_symbol(logger), var_dt_rhs, string);
        print_nauto_rate(logger, nauto_in_species, nauto_in_lhs, nocc);
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, sig::variable_of_derived_variable(var_rate, dt)?));
        print_conc_list(logger, var_list.iter());
        sig::print_string(logger, instruction_sep(logger));
        sig::print_newline(logger);
    }
    for (pos, (h, correct)) in var_list.iter().enumerate() {
        let dv = sig::variable_of_derived_variable(var_species, *h)?;
        let var_dt_lhs = sig::string_of_variable(Side::Lhs, logger, dv);
        let var_dt_rhs = sig::string_of_variable(Side::Rhs, logger, dv);
        ofprintf!(logger, "%s=%s%s", var_dt_lhs, var_dt_rhs, string);
        print_nauto_rate(logger, nauto_in_species, nauto_in_lhs, nocc);
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, var_rate));
        // List.rev suffix: the elements before h, in order
        print_conc_list(logger, var_list[..pos].iter());
        sig::print_string(logger, &apply_empty(*correct));
        // List.rev t: the elements after h, reversed
        print_conc_list(logger, var_list[pos + 1..].iter().rev());
        sig::print_string(logger, instruction_sep(logger));
        sig::print_newline(logger);
    }
    Ok(())
}

/// `consume_jac logger var_species ~nauto_in_species ~nauto_in_lhs ~nocc
/// var_rate var_list dep`
#[allow(clippy::too_many_arguments)]
pub fn consume_jac(
    logger: &sig::T,
    var_species: V,
    nauto_in_species: i64,
    nauto_in_lhs: i64,
    nocc: i64,
    var_rate: V,
    var_list: &[(i64, Correct)],
    dep: &BTreeSet<i64>,
) -> KResult<()> {
    gen_deriv("-", logger, var_species, nauto_in_species, nauto_in_lhs, nocc, var_rate, var_list, dep)
}

/// `produce_jac`
#[allow(clippy::too_many_arguments)]
pub fn produce_jac(
    logger: &sig::T,
    var_species: V,
    nauto_in_species: i64,
    nauto_in_lhs: i64,
    nocc: i64,
    var_rate: V,
    var_list: &[(i64, Correct)],
    dep: &BTreeSet<i64>,
) -> KResult<()> {
    gen_deriv("+", logger, var_species, nauto_in_species, nauto_in_lhs, nocc, var_rate, var_list, dep)
}

/// `update_token logger var_token ~nauto_in_lhs ~nocc var_rate stoc_coef
/// var_list`
#[allow(clippy::too_many_arguments)]
pub fn update_token(logger: &sig::T, var_token: V, nauto_in_lhs: i64, nocc: i64, var_rate: V, stoc_coef: V, var_list: &[(V, Correct)]) {
    if !octave_matlab(sig::get_encoding_format(logger)) {
        return;
    }
    let var_lhs = sig::string_of_variable(Side::Lhs, logger, var_token);
    let var_rhs = sig::string_of_variable(Side::Rhs, logger, var_token);
    ofprintf!(logger, "%s%s%s+", var_lhs, affect_symbol(logger), var_rhs);
    if correct_rates(logger, nauto_in_lhs, nocc, false) {
        sig::print_string(logger, "*");
    }
    sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, var_rate));
    for (var, correct) in var_list {
        ofprintf!(logger, "*%s", apply_correct(&rhs(logger), *correct, *var));
    }
    sig::print_string(logger, "*");
    sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, stoc_coef));
    sig::print_string(logger, instruction_sep(logger));
    sig::print_newline(logger);
}

/// `update_token_jac logger var_token ~nauto_in_lhs ~nocc var_rate var_stoc
/// var_list dep_rate ~dep_mixture ~dep_token`
#[allow(clippy::too_many_arguments)]
pub fn update_token_jac(
    logger: &sig::T,
    var_token: V,
    nauto_in_lhs: i64,
    nocc: i64,
    var_rate: V,
    var_stoc: V,
    var_list: &[(i64, Correct)],
    dep_rate: &BTreeSet<i64>,
    dep_mixture: &BTreeSet<i64>,
    dep_token: &BTreeSet<i64>,
) -> KResult<()> {
    if !octave_matlab(sig::get_encoding_format(logger)) {
        return Ok(());
    }
    for &dt in dep_rate {
        let dv = sig::variable_of_derived_variable(var_token, dt)?;
        let var_dt_lhs = sig::string_of_variable(Side::Lhs, logger, dv);
        let var_dt_rhs = sig::string_of_variable(Side::Lhs, logger, dv);
        ofprintf!(logger, "%s%s%s+", var_dt_lhs, affect_symbol(logger), var_dt_rhs);
        if correct_rates(logger, nauto_in_lhs, nocc, false) {
            sig::print_string(logger, "*");
        }
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, sig::variable_of_derived_variable(var_rate, dt)?));
        print_conc_list(logger, var_list.iter());
        sig::print_string(logger, "*");
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, var_stoc));
        sig::print_string(logger, instruction_sep(logger));
        sig::print_newline(logger);
    }
    let aux_deriv = |dt: i64| -> KResult<()> {
        let dv = sig::variable_of_derived_variable(var_token, dt)?;
        let var_dt_lhs = sig::string_of_variable(Side::Lhs, logger, dv);
        let var_dt_rhs = sig::string_of_variable(Side::Rhs, logger, dv);
        ofprintf!(logger, "%s%s%s+", var_dt_lhs, affect_symbol(logger), var_dt_rhs);
        if correct_rates(logger, nauto_in_lhs, nocc, false) {
            sig::print_string(logger, "*");
        }
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, var_rate));
        print_conc_list(logger, var_list.iter());
        sig::print_string(logger, "*");
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, sig::variable_of_derived_variable(var_stoc, dt)?));
        sig::print_string(logger, instruction_sep(logger));
        sig::print_newline(logger);
        Ok(())
    };
    for &dt in dep_mixture {
        aux_deriv(dt)?;
    }
    for &dt in dep_token {
        aux_deriv(dt)?;
    }
    for (pos, (h, _correct)) in var_list.iter().enumerate() {
        let dv = sig::variable_of_derived_variable(var_token, *h)?;
        let var_dt_lhs = sig::string_of_variable(Side::Lhs, logger, dv);
        let var_dt_rhs = sig::string_of_variable(Side::Rhs, logger, dv);
        ofprintf!(logger, "%s=%s+", var_dt_lhs, var_dt_rhs);
        if correct_rates(logger, nauto_in_lhs, nocc, false) {
            sig::print_string(logger, "*");
        }
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, var_rate));
        // List.rev suffix, then List.rev tail (sic: tail still holds h)
        print_conc_list(logger, var_list[..pos].iter());
        print_conc_list(logger, var_list[pos..].iter().rev());
        sig::print_string(logger, "*");
        sig::print_string(logger, &sig::string_of_variable(Side::Rhs, logger, var_stoc));
        sig::print_string(logger, instruction_sep(logger));
        sig::print_newline(logger);
    }
    Ok(())
}

/// `Tools.get_interval_list p i j`
fn get_interval_list(p: &dyn Fn(i64) -> bool, i: i64, j: i64) -> Vec<(i64, i64)> {
    let mut output = Vec::new();
    let mut current: Option<(i64, i64)> = None;
    let mut k = j;
    loop {
        if k < i {
            if let Some(c) = current {
                output.push(c);
            }
            break;
        } else if p(k) {
            current = Some(match current {
                None => (k, k),
                Some((_, j2)) => (k, j2),
            });
        } else {
            if let Some(c) = current.take() {
                output.push(c);
            }
        }
        k -= 1;
    }
    output.reverse();
    output
}

/// `print_options ~compute_jacobian ~pos ~nodevar logger`
pub fn print_options(compute_jacobian: bool, pos: &dyn Fn(i64) -> bool, nodevar: i64, logger: &sig::T) {
    if !octave_matlab(sig::get_encoding_format(logger)) {
        return;
    }
    let sep = instruction_sep(logger);
    let get_range = || {
        sig::print_string(logger, "                   'NonNegative', [");
        let mut b = false;
        for (a, c) in get_interval_list(pos, 1, nodevar) {
            if b {
                sig::print_string(logger, ",");
            }
            ofprintf!(logger, "%i:1:%i", a, c);
            b = true;
        }
        sig::print_string(logger, "]");
    };
    let head = [
        "if nonnegative ",
        "   options = odeset('RelTol', reltol, ...",
        "                    'AbsTol', abstol, ...",
        "                    'InitialStep', initialstep, ...",
        "                    'MaxStep', maxstep, ...",
    ];
    if compute_jacobian {
        let mut l: Vec<String> = head.iter().map(|s| s.to_string()).collect();
        l.push("                    'Jacobian', @ode_jacobian, ...".into());
        print_list(logger, &l);
        get_range();
        ofprintf!(logger, ")%s", sep);
        sig::print_newline(logger);
        print_list(
            logger,
            &[
                "else".to_string(),
                "   options = odeset('RelTol', reltol, ...".into(),
                "                    'AbsTol', abstol, ...".into(),
                "                    'InitialStep', initialstep, ...".into(),
                "                    'MaxStep', maxstep, ...".into(),
                format!("                    'Jacobian', @ode_jacobian){sep}"),
                "end".into(),
            ],
        );
    } else {
        print_list(logger, &head);
        get_range();
        ofprintf!(logger, ")%s", sep);
        sig::print_newline(logger);
        print_list(
            logger,
            &[
                "else".to_string(),
                "   options = odeset('RelTol', reltol, ...".into(),
                "                    'AbsTol', abstol, ...".into(),
                "                    'InitialStep', initialstep, ...".into(),
                format!("                    'MaxStep', maxstep){sep}"),
                "end".into(),
            ],
        );
    }
    sig::print_newline(logger);
}

/// `start_time logger float`
pub fn start_time(logger: &sig::T, float: f64) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        ofprintf!(logger, "t = %f%s", float, instruction_sep(logger));
        sig::print_newline(logger)
    }
}

/// `declare_init ?comment logger i`
pub fn declare_init(comment: Option<&str>, logger: &sig::T, i: i64) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        ofprintf!(logger, "Init(%i) = init(%i); ", i, i);
        print_comment_simple(logger, comment.unwrap_or(""));
        sig::print_newline(logger)
    }
}

/// `print_license_check logger`
pub fn print_license_check(logger: &sig::T) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        let s = instruction_sep(logger);
        print_list(
            logger,
            &[
                format!("uiIsOctave = false{s}"),
                format!("uiIsMatlab = false{s}"),
                format!("LIC = license('inuse'){s}"),
                "for elem = 1:numel(LIC)".into(),
                "    envStr = LIC(elem).feature".into(),
                "    if strcmpi(envStr,'octave')".into(),
                format!("       LICname=envStr{s}"),
                format!("       uiIsOctave = true{s}"),
                "       break".into(),
                "    end".into(),
                "    if strcmpi(envStr,'matlab')".into(),
                "       LICname=envStr".into(),
                format!("       uiIsMatlab = true{s}"),
                "       break".into(),
                "    end".into(),
                "end".into(),
            ],
        );
        sig::print_newline(logger)
    }
}

/// `print_integrate ~nobs ~nodevar logger`
pub fn print_integrate(nobs: i64, nodevar: i64, logger: &sig::T) {
    let s = instruction_sep(logger);
    match sig::get_encoding_format(logger) {
        Encoding::Matlab | Encoding::Octave => {
            print_list(
                logger,
                &[
                    "if nonnegative".to_string(),
                    "   if uiIsMatlab".into(),
                    format!("      soln =  ode15s(@ode_aux,[tinit tend],ode_init(),options){s}"),
                    format!("      soln.y=soln.y'{s}"),
                    format!("      vt = soln.x{s}"),
                    format!("      vy = soln.y{s}"),
                    "   elseif uiIsOctave".into(),
                    format!("      [vt,vy] = ode45(@ode_aux,[tinit tend],ode_init(),options){s}"),
                    "   end".into(),
                    "else".into(),
                    "   if uiIsMatlab".into(),
                    format!("      soln =  ode15s(@ode_aux,[tinit tend],ode_init(),options){s}"),
                    format!("      soln.y=soln.y'{s}"),
                    format!("      vt = soln.x{s}"),
                    format!("      vy = soln.y{s}"),
                    "   elseif uiIsOctave".into(),
                    format!("      soln = ode45(@ode_aux,[tinit tend],ode_init(),options){s}"),
                    format!("      vt = soln.x{s}"),
                    format!("      vy = soln.y{s}"),
                    "   end".into(),
                    format!("end{s}"),
                ],
            );
            sig::print_newline(logger);
        }
        Encoding::Maple => {
            let line = |t: &str| {
                sig::print_string(logger, t);
                sig::print_newline(logger);
            };
            line("sol :=");
            line("   dsolve(");
            line("      {");
            repeat(
                |second_time, k| {
                    sig::print_string(logger, if second_time { ", " } else { "" });
                    sig::print_newline(logger);
                    ofprintf!(logger, "         diff(y%i(t),t) = dydt%i(t),", k, k);
                    sig::print_newline(logger);
                    ofprintf!(logger, "         y%i(0) = init%i", k, k);
                },
                nodevar - 1,
            );
            sig::print_newline(logger);
            line("      },");
            sig::print_string(logger, "      {");
            repeat(
                |second_time, k| {
                    sig::print_string(logger, if second_time { ", " } else { "" });
                    sig::print_newline(logger);
                    ofprintf!(logger, "         y%i(t)", k);
                },
                nodevar - 1,
            );
            sig::print_newline(logger);
            line("      },");
            sig::print_string(logger, "      numeric, range=tinit..tend):");
        }
        Encoding::Mathematica => {
            let line = |t: &str| {
                sig::print_string(logger, t);
                sig::print_newline(logger);
            };
            line("sol =");
            line("   NDSolve[");
            line("      {");
            repeat(
                |second_time, k| {
                    sig::print_string(logger, if second_time { ", " } else { "" });
                    sig::print_newline(logger);
                    ofprintf!(logger, "         y%i'[t] == dydt%i[t],", k, k);
                    sig::print_newline(logger);
                    ofprintf!(logger, "         y%i[0] == init%i", k, k);
                },
                nodevar - 1,
            );
            repeat(
                |second_time, k| {
                    sig::print_string(logger, if nodevar > 1 || second_time { ", " } else { "" });
                    sig::print_newline(logger);
                    ofprintf!(logger, "         o%i[t] == obs%i[t]", k, k);
                },
                nobs,
            );
            sig::print_newline(logger);
            line("      },");
            sig::print_string(logger, "      {");
            repeat(
                |second_time, k| {
                    sig::print_string(logger, if second_time { ", " } else { "" });
                    sig::print_newline(logger);
                    ofprintf!(logger, "         y%i", k);
                },
                nodevar - 1,
            );
            repeat(
                |second_time, k| {
                    sig::print_string(logger, if nodevar > 1 || second_time { ", " } else { "" });
                    sig::print_newline(logger);
                    ofprintf!(logger, "         o%i", k);
                },
                nobs,
            );
            sig::print_newline(logger);
            line("      },");
            line("      {t,tinit,tend}];");
        }
        _ => {}
    }
}

/// `print_interpolate logger`
pub fn print_interpolate(logger: &sig::T) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        let s = instruction_sep(logger);
        let period = sig::string_of_array_name(V::PeriodTPoints);
        print_list(
            logger,
            &[
                format!("n_points = floor ((tend-tinit)/{period})+1{s}"),
                format!("t = linspace(tinit, tend, n_points){s}"),
                format!("obs = zeros(nrows,nobs){s}"),
                "".into(),
                "for j=1:nrows".into(),
                "    for i=1:nodevar".into(),
                format!("        z(i)=vy(i,j){s}"),
                "    end".into(),
                format!("    h=ode_obs(z){s}"),
                "    for i=1:nobs".into(),
                format!("        obs(j,i)=h(i){s}"),
                "    end".into(),
                "end".into(),
                "if nobs==1".into(),
                format!("   y = interp1(vt, obs, t, 'pchip')'{s}"),
                "else".into(),
                format!("   y = interp1(vt, obs, t, 'pchip'){s}"),
                "end".into(),
            ],
        );
        sig::print_newline(logger)
    }
}

/// `print_dump_plots ~nobs ~data_file ~command_line ~titles logger`
pub fn print_dump_plots(nobs: i64, data_file: &str, command_line: &str, titles: &[String], logger: &sig::T) {
    let s = instruction_sep(logger);
    let csv = csv_sep(logger);
    match sig::get_encoding_format(logger) {
        Encoding::Matlab | Encoding::Octave => {
            print_list(
                logger,
                &[
                    format!("filename = '{data_file}'{s}"),
                    format!("fid = fopen (filename,'w'){s}"),
                    format!("fprintf(fid,'# {command_line}\\n')"),
                    "fprintf(fid,'# ')".into(),
                ],
            );
            let l: Vec<String> = titles.iter().map(|x| format!("fprintf(fid,'{x}{csv}')")).collect();
            print_list(logger, &l);
            print_list(
                logger,
                &[
                    "fprintf(fid,'\\n')".to_string(),
                    "for j=1:n_points".into(),
                    "    for i=1:nobs".into(),
                    format!("        fprintf(fid,'%f{csv}',y(j,i)){s}"),
                    "    end".into(),
                    format!("    fprintf(fid,'\\n'){s}"),
                    "end".into(),
                    format!("fclose(fid){s}"),
                ],
            );
            sig::print_newline(logger)
        }
        Encoding::Maple => {
            print_list(
                logger,
                &[
                    format!("fid := fopen (\"{data_file}\",WRITE){s}"),
                    format!("fprintf(fid,\"# {command_line}\\n\"){s}"),
                    format!("fprintf(fid,\"# \"){s}"),
                ],
            );
            let l: Vec<String> = titles.iter().map(|x| format!("fprintf(fid,\"{x}{csv}\"){s}")).collect();
            print_list(logger, &l);
            print_list(
                logger,
                &[
                    format!("fprintf(fid,\"\\n\"){s}"),
                    format!("for j from tinit to tend by {}  do", sig::string_of_array_name(V::PeriodTPoints)),
                ],
            );
            repeat(
                |_, k| {
                    ofprintf!(logger, "        fprintf(fid,\"%%f%s\",eval(obs%i(t),sol(j)))%s", csv.as_str(), k, s);
                    sig::print_newline(logger)
                },
                nobs,
            );
            print_list(logger, &[format!("    fprintf(fid,\"\\n\"){s}"), format!("end{s}"), format!("fclose(fid){s}")]);
            sig::print_newline(logger)
        }
        Encoding::Mathematica => {
            print_list(
                logger,
                &[
                    format!("fid = OpenWrite[NotebookDirectory[]<>\"{data_file}\"]{s}"),
                    format!("WriteString[fid, \"# {command_line}\\n\"]{s}"),
                    format!("WriteString[fid, \"# \"]{s}"),
                ],
            );
            let l: Vec<String> = titles.iter().map(|x| format!("WriteString[fid, \"{x}{csv}\"]{s}")).collect();
            print_list(logger, &l);
            print_list(logger, &[format!("WriteString[fid, \"\\n\"]{s}")]);
            sig::print_string(logger, "For[j=tinit,j<tend,j=j+period,(");
            sig::print_newline(logger);
            repeat(
                |_, k| {
                    ofprintf!(logger, "    WriteString[fid, (o%i /. First[sol])[j], \" \"]%s", k, s);
                    sig::print_newline(logger)
                },
                nobs,
            );
            ofprintf!(logger, "    WriteString[fid, \"\\n\"]%s", s);
            sig::print_string(logger, ")];");
            sig::print_newline(logger);
            print_list(logger, &[format!("Close[fid]{s}")]);
            sig::print_newline(logger)
        }
        _ => {}
    }
}

/// `open_procedure logger name name' arg`
pub fn open_procedure(logger: &sig::T, name: &str, name2: &str, arg: &[&str]) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        ofprintf!(logger, "function %s=%s(", name, name2);
        let mut b = false;
        for s in arg {
            ofprintf!(logger, "%s%s", if b { "," } else { "" }, *s);
            b = true;
        }
        sig::print_string(logger, ")");
        sig::print_newline(logger)
    }
}

/// `return logger s` (does nothing)
pub fn return_(_logger: &sig::T, _s: &str) {}

/// `close_procedure logger`
pub fn close_procedure(logger: &sig::T) {
    if octave_matlab(sig::get_encoding_format(logger)) {
        sig::print_string(logger, "end");
        sig::print_newline(logger)
    }
}

/// `launch_main logger`
pub fn launch_main(logger: &sig::T) {
    match sig::get_encoding_format(logger) {
        Encoding::Octave => {
            ofprintf!(logger, "main()%s", instruction_sep(logger));
            sig::print_newline(logger)
        }
        Encoding::Sbml => {
            sig::print_string(logger, "</model>");
            sig::print_newline(logger);
            sig::print_string(logger, "</sbml>");
            sig::print_newline(logger);
        }
        _ => {}
    }
}

/// `smash_reactions mode _parameters`
pub fn smash_reactions<P: ?Sized>(mode: Encoding, _parameters: &P) -> bool {
    mode == Encoding::Dotnet
}
