//! Port of core/odes/ode_loggers_sig.ml (and of
//! core/logging/loggers_string_of_op.ml, which it lifts).
//!
//! [`T`] is OCaml's record of `ref`s: a cheap handle (`Rc`), so a clone
//! shares the state exactly as the OCaml record is shared (KaDE passes the
//! same record as `logger` and `logger_buffer` except for SBML).

use crate::Expr;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::operator::{BinAlgOp, BinBoolOp, CompareOp, UnAlgOp};
use kappa_ds::operator_json::UnBoolOp;
use kappa_logging::channel::Fmt;
use kappa_logging::loggers::{self, Encoding, Logger};
use ocaml_compat::format::Arg;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// `ode_var_id`
pub type OdeVarId = i64;

/// `int_of_ode_var_id`
pub fn int_of_ode_var_id(i: OdeVarId) -> i64 {
    i
}

/// `Ode_loggers_sig.variable`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Variable {
    Expr(i64),
    Init(i64),
    Initbis(i64),
    Concentration(i64),
    Deriv(i64),
    Obs(i64),
    Jacobian(i64, i64),
    JacobianVar(i64, i64),
    Tinit,
    Tend,
    InitialStep,
    MaxStep,
    RelTol,
    AbsTol,
    PeriodTPoints,
    Rate(i64),
    Rated(i64),
    Rateun(i64),
    Rateund(i64),
    StochiometricCoef(i64, i64),
    JacobianStochiometricCoef(i64, i64, i64),
    JacobianRate(i64, i64),
    JacobianRated(i64, i64),
    JacobianRateun(i64, i64),
    JacobianRateund(i64, i64),
    NMaxStocCoef,
    NRules,
    NOdeVar,
    NVar,
    NObs,
    NRows,
    Tmp,
    CurrentTime,
    TimeScaleFactor,
    NonNegative,
}

use Variable as V;

/// `string_of_array_name`
pub fn string_of_array_name(var: Variable) -> &'static str {
    match var {
        V::NonNegative => "nonnegative",
        V::Rate(_) => "k",
        V::Rated(_) => "kd",
        V::Rateun(_) => "kun",
        V::Rateund(_) => "kdun",
        V::StochiometricCoef(..) => "stoc",
        V::Expr(_) => "var",
        V::Obs(_) => "obs",
        V::Init(_) => "init",
        V::Initbis(_) => "Init",
        V::Concentration(_) => "y",
        V::Deriv(_) => "dydt",
        V::Jacobian(..) => "jac",
        V::JacobianVar(..) => "jacvar",
        V::JacobianRate(..) => "jack",
        V::JacobianRated(..) => "jackd",
        V::JacobianRateun(..) => "jackun",
        V::JacobianRateund(..) => "jackund",
        V::JacobianStochiometricCoef(..) => "jacstoc",
        V::Tinit => "tinit",
        V::Tend => "tend",
        V::InitialStep => "initialstep",
        V::MaxStep => "maxstep",
        V::RelTol => "reltol",
        V::AbsTol => "abstol",
        V::PeriodTPoints => "period",
        V::NOdeVar => "nodevar",
        V::NVar => "nvar",
        V::NObs => "nobs",
        V::NRows => "nrows",
        V::NRules => "nrules",
        V::NMaxStocCoef => "max_stoc_coef",
        V::Tmp => "tmp",
        V::CurrentTime => "t",
        V::TimeScaleFactor => "t_correct_dimmension",
    }
}

#[derive(Debug)]
struct Inner {
    logger: Logger,
    env: RefCell<HashMap<Variable, Expr>>,
    fresh_meta_id: Cell<i64>,
    fresh_reaction_id: Cell<i64>,
    fresh_obs_id: Cell<i64>,
    const_: RefCell<HashSet<Variable>>,
    id_of_parameters: RefCell<HashMap<Variable, String>>,
    dangerous_parameters: RefCell<HashSet<Variable>>,
    idset: RefCell<HashSet<String>>,
    csv_sep: String,
    /// keep the expressions of the Jacobian variables in `env` (see
    /// [`drop_jacobian_exprs`])
    keep_jacobian_exprs: Cell<bool>,
}

/// `Ode_loggers_sig.t`
#[derive(Debug, Clone)]
pub struct T(Rc<Inner>);

impl T {
    /// Physical equality
    pub fn ptr_eq(&self, other: &T) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// `extend_logger ~csv_sep logger`
pub fn extend_logger(csv_sep: &str, logger: Logger) -> T {
    T(Rc::new(Inner {
        logger,
        env: RefCell::new(HashMap::new()),
        fresh_meta_id: Cell::new(1),
        fresh_reaction_id: Cell::new(1),
        fresh_obs_id: Cell::new(1),
        const_: RefCell::new(HashSet::new()),
        id_of_parameters: RefCell::new(HashMap::new()),
        dangerous_parameters: RefCell::new(HashSet::new()),
        idset: RefCell::new(HashSet::new()),
        csv_sep: csv_sep.to_string(),
        keep_jacobian_exprs: Cell::new(true),
    }))
}

/// Do not store the expressions of the Jacobian variables (`Jacobian*`)
/// any more. Nothing in KaDE reads them back (`get_expr` is only asked for
/// `Expr`, `Init`, `Tend`, rates and stoichiometric coefficients), so the
/// output is unchanged; OCaml shares their subtrees, the Rust copies would
/// cost tens of MB on big networks (Phase 9 perf gate, minikai_counters).
/// `is_const` is still kept up to date.
pub fn drop_jacobian_exprs(t: &T) {
    t.0.keep_jacobian_exprs.set(false);
}

fn is_jacobian_variable(v: Variable) -> bool {
    matches!(
        v,
        Variable::Jacobian(..)
            | Variable::JacobianVar(..)
            | Variable::JacobianStochiometricCoef(..)
            | Variable::JacobianRate(..)
            | Variable::JacobianRated(..)
            | Variable::JacobianRateun(..)
            | Variable::JacobianRateund(..)
    )
}

/// `lift t` (the underlying `Loggers.t`)
pub fn lift(t: &T) -> &Logger {
    &t.0.logger
}

/// `get_encoding_format`
pub fn get_encoding_format(t: &T) -> Encoding {
    loggers::get_encoding_format(&t.0.logger)
}

/// `fprintf t fmt args` (= `Loggers.fprintf`)
pub fn fprintf(t: &T, fmt: &str, args: &mut [Arg<'_>]) {
    loggers::fprintf(&t.0.logger, fmt, args)
}

/// `fprintf t "%s" s`
pub fn print_string(t: &T, s: &str) {
    loggers::print_string(&t.0.logger, s)
}

/// `Ode_loggers_sig.fprintf t "fmt" a b ...`: `ofprintf!(&t, "%s%i", s, i)`
/// (arguments as for [`kappa_logging::lfprintf!`]).
#[macro_export]
macro_rules! ofprintf {
    ($t:expr, $fmt:expr $(, $arg:expr)* $(,)?) => {
        $crate::ode_loggers_sig::fprintf($t, $fmt, &mut [$(kappa_logging::loggers::IntoArg::into_arg($arg)),*])
    };
}

/// `print_newline`
pub fn print_newline(t: &T) {
    loggers::print_newline(&t.0.logger)
}

/// `print_breakable_hint`
pub fn print_breakable_hint(t: &T) {
    loggers::print_breakable_hint(&t.0.logger)
}

/// `flush_buffer t fmt`
pub fn flush_buffer(t: &T, fmt: &Fmt) {
    loggers::flush_buffer(&t.0.logger, fmt)
}

/// `flush_logger`
pub fn flush_logger(t: &T) {
    loggers::flush_logger(&t.0.logger)
}

/// `formatter_of_logger`
pub fn formatter_of_logger(t: &T) -> Option<Fmt> {
    loggers::formatter_of_logger(&t.0.logger)
}

fn is_ode_backend(e: Encoding) -> bool {
    matches!(e, Encoding::Dotnet | Encoding::Octave | Encoding::Matlab | Encoding::Maple | Encoding::Mathematica)
}

/// `Loggers_string_of_op.string_of_un_op`
pub fn string_of_un_op_enc(e: Encoding, op: UnAlgOp) -> &'static str {
    if e == Encoding::Sbml {
        return match op {
            UnAlgOp::UMinus => "<minus/>",
            UnAlgOp::Log => "<log/>",
            UnAlgOp::Sqrt => "<root/>",
            UnAlgOp::Exp => "<exp/>",
            UnAlgOp::Sinus => "<sin/>",
            UnAlgOp::Cosinus => "<cos/>",
            UnAlgOp::Tan => "<tan/>",
            UnAlgOp::Int => "<floor/>",
        };
    }
    if !is_ode_backend(e) {
        return "";
    }
    match op {
        UnAlgOp::UMinus => "-",
        UnAlgOp::Log => "log",
        UnAlgOp::Sqrt => "sqrt",
        UnAlgOp::Exp => "exp",
        UnAlgOp::Sinus => "sin",
        UnAlgOp::Cosinus => "cos",
        UnAlgOp::Tan => "tan",
        UnAlgOp::Int => "floor",
    }
}

/// `Loggers_string_of_op.string_of_compare_op`
pub fn string_of_compare_op_enc(e: Encoding, op: CompareOp) -> &'static str {
    if e == Encoding::Sbml {
        return match op {
            CompareOp::Equal => "<eq/>",
            CompareOp::Diff => "<neq/>",
            CompareOp::Smaller => "<lt/>",
            CompareOp::Greater => "<gt/>",
        };
    }
    if !is_ode_backend(e) {
        return "";
    }
    match op {
        CompareOp::Equal => {
            if matches!(e, Encoding::Octave | Encoding::Matlab) {
                "=="
            } else {
                "="
            }
        }
        CompareOp::Diff => "!=",
        CompareOp::Smaller => "<",
        CompareOp::Greater => ">",
    }
}

/// `Loggers_string_of_op.string_of_bin_op`
pub fn string_of_bin_op_enc(e: Encoding, op: BinAlgOp) -> &'static str {
    if e == Encoding::Sbml {
        return match op {
            BinAlgOp::Modulo => "<rem/>",
            BinAlgOp::Max => "<max/>",
            BinAlgOp::Min => "<min/>",
            BinAlgOp::Div => "<divide/>",
            BinAlgOp::Sum => "<plus/>",
            BinAlgOp::Minus => "<minus/>",
            BinAlgOp::Mult => "<times/>",
            BinAlgOp::Pow => "<power/>",
        };
    }
    if !is_ode_backend(e) {
        return "";
    }
    match op {
        BinAlgOp::Modulo => "mod",
        BinAlgOp::Max => "max",
        BinAlgOp::Min => "min",
        BinAlgOp::Div => "/",
        BinAlgOp::Sum => "+",
        BinAlgOp::Minus => "-",
        BinAlgOp::Mult => "*",
        BinAlgOp::Pow => "**",
    }
}

/// `Loggers_string_of_op.string_of_bin_bool_op`
pub fn string_of_bin_bool_op_enc(e: Encoding, op: BinBoolOp) -> &'static str {
    if e == Encoding::Sbml {
        return match op {
            BinBoolOp::And => "<and/>",
            BinBoolOp::Or => "<or/>",
        };
    }
    if !is_ode_backend(e) {
        return "";
    }
    match op {
        BinBoolOp::And => "&",
        BinBoolOp::Or => "|",
    }
}

/// `Loggers_string_of_op.string_of_un_bool_op`
pub fn string_of_un_bool_op_enc(e: Encoding, op: UnBoolOp) -> &'static str {
    match op {
        UnBoolOp::Not => {
            if e == Encoding::Sbml {
                "<not/>"
            } else if is_ode_backend(e) {
                "!"
            } else {
                ""
            }
        }
    }
}

/// `string_of_un_op`
pub fn string_of_un_op(t: &T, op: UnAlgOp) -> &'static str {
    string_of_un_op_enc(get_encoding_format(t), op)
}

/// `string_of_bin_op`
pub fn string_of_bin_op(t: &T, op: BinAlgOp) -> &'static str {
    string_of_bin_op_enc(get_encoding_format(t), op)
}

/// `string_of_compare_op`
pub fn string_of_compare_op(t: &T, op: CompareOp) -> &'static str {
    string_of_compare_op_enc(get_encoding_format(t), op)
}

/// `string_of_un_bool_op`
pub fn string_of_un_bool_op(t: &T, op: UnBoolOp) -> &'static str {
    string_of_un_bool_op_enc(get_encoding_format(t), op)
}

/// `string_of_bin_bool_op`
pub fn string_of_bin_bool_op(t: &T, op: BinBoolOp) -> &'static str {
    string_of_bin_bool_op_enc(get_encoding_format(t), op)
}

thread_local! {
    /// `odeFileName`: the six backends with a default file name. OCaml's
    /// `get_odeFileName` on another encoding adds a fresh ref to a map it
    /// then drops: `set_ode` on it is lost and `get_ode` gives "".
    static ODE_FILE_NAME: RefCell<BTreeMap<Encoding, String>> = RefCell::new(
        [
            (Encoding::Octave, "ode.m"),
            (Encoding::Matlab, "ode.m"),
            (Encoding::Dotnet, "network.net"),
            (Encoding::Sbml, "network.xml"),
            (Encoding::Maple, "ode.mws"),
            (Encoding::Mathematica, "ode.nb"),
        ]
        .into_iter()
        .map(|(e, s)| (e, s.to_string()))
        .collect(),
    );
}

/// `set_ode ~mode f`
pub fn set_ode(mode: Encoding, f: &str) {
    ODE_FILE_NAME.with(|m| {
        if let Some(r) = m.borrow_mut().get_mut(&mode) {
            *r = f.to_string();
        }
    })
}

/// `get_ode ~mode`
pub fn get_ode(mode: Encoding) -> String {
    ODE_FILE_NAME.with(|m| m.borrow().get(&mode).cloned().unwrap_or_default())
}

fn string_of_variable_octave(var: Variable) -> String {
    let n = string_of_array_name(var);
    match var {
        V::Rate(i)
        | V::Rated(i)
        | V::Rateun(i)
        | V::Rateund(i)
        | V::Expr(i)
        | V::Obs(i)
        | V::Init(i)
        | V::Initbis(i)
        | V::Concentration(i)
        | V::Deriv(i) => format!("{n}({i})"),
        V::JacobianRate(a, b)
        | V::JacobianRated(a, b)
        | V::JacobianRateun(a, b)
        | V::JacobianRateund(a, b)
        | V::Jacobian(a, b)
        | V::JacobianVar(a, b)
        | V::StochiometricCoef(a, b) => format!("{n}({a},{b})"),
        V::JacobianStochiometricCoef(a, b, c) => format!("{n}({a},{b},{c})"),
        _ => n.to_string(),
    }
}

/// `side`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Lhs,
    Rhs,
}

fn rem_underscore(s: &str) -> String {
    s.chars().filter(|&c| c != '_').collect()
}

fn string_of_variable_mathematica(side: Side, var: Variable) -> String {
    let side_ext = match side {
        Side::Lhs => "_",
        Side::Rhs => "",
    };
    let n = string_of_array_name(var);
    match var {
        V::Rate(i) | V::Rated(i) | V::Rateun(i) | V::Rateund(i) | V::Obs(i) | V::Concentration(i) | V::Deriv(i) | V::Expr(i) => {
            format!("{n}{i}[t{side_ext}]")
        }
        V::StochiometricCoef(a, b) => format!("{n}{a}_{b}[t{side_ext}]"),
        V::Init(i) | V::Initbis(i) => format!("{n}{i}"),
        V::JacobianRate(..)
        | V::JacobianRated(..)
        | V::JacobianRateun(..)
        | V::JacobianRateund(..)
        | V::Jacobian(..)
        | V::JacobianVar(..)
        | V::JacobianStochiometricCoef(..) => String::new(),
        _ => rem_underscore(n),
    }
}

fn string_of_variable_maple(var: Variable) -> String {
    let n = string_of_array_name(var);
    match var {
        V::Rate(i) | V::Rated(i) | V::Rateun(i) | V::Rateund(i) | V::Obs(i) | V::Concentration(i) | V::Deriv(i) | V::Expr(i) => {
            format!("{n}{i}(t)")
        }
        V::Init(i) | V::Initbis(i) => format!("{n}{i}"),
        V::StochiometricCoef(a, b) => format!("{n}{a}_{b}"),
        V::JacobianRate(..)
        | V::JacobianRated(..)
        | V::JacobianRateun(..)
        | V::JacobianRateund(..)
        | V::Jacobian(..)
        | V::JacobianVar(..)
        | V::JacobianStochiometricCoef(..) => String::new(),
        _ => n.to_string(),
    }
}

/// `string_of_variable ~side loggers variable`
pub fn string_of_variable(side: Side, t: &T, variable: Variable) -> String {
    match get_encoding_format(t) {
        Encoding::Matlab | Encoding::Octave => string_of_variable_octave(variable),
        Encoding::Mathematica => string_of_variable_mathematica(side, variable),
        Encoding::Maple => string_of_variable_maple(variable),
        _ => String::new(),
    }
}

/// `variable_of_derived_variable var id` (`assert false` on the other
/// variables)
pub fn variable_of_derived_variable(var: Variable, id: OdeVarId) -> KResult<Variable> {
    Ok(match var {
        V::Rate(i) => V::JacobianRate(i, id),
        V::Rated(i) => V::JacobianRated(i, id),
        V::Rateun(i) => V::JacobianRateun(i, id),
        V::Rateund(i) => V::JacobianRateund(i, id),
        V::Expr(i) => V::JacobianVar(i, id),
        V::Concentration(i) => V::Jacobian(i, id),
        V::StochiometricCoef(a, b) => V::JacobianStochiometricCoef(a, b, id),
        V::NonNegative => return Err(assert_false("ode_loggers_sig.ml", 271, 19)),
        V::Obs(_) => return Err(assert_false("ode_loggers_sig.ml", 272, 13)),
        V::Init(_) => return Err(assert_false("ode_loggers_sig.ml", 273, 14)),
        V::Initbis(_) => return Err(assert_false("ode_loggers_sig.ml", 274, 17)),
        V::Deriv(_) => return Err(assert_false("ode_loggers_sig.ml", 275, 15)),
        V::JacobianRate(..) => return Err(assert_false("ode_loggers_sig.ml", 276, 23)),
        V::JacobianRated(..) => return Err(assert_false("ode_loggers_sig.ml", 277, 24)),
        V::JacobianRateun(..) => return Err(assert_false("ode_loggers_sig.ml", 278, 25)),
        V::JacobianRateund(..) => return Err(assert_false("ode_loggers_sig.ml", 279, 26)),
        V::JacobianStochiometricCoef(..) => return Err(assert_false("ode_loggers_sig.ml", 280, 37)),
        V::Jacobian(..) => return Err(assert_false("ode_loggers_sig.ml", 281, 18)),
        V::JacobianVar(..) => return Err(assert_false("ode_loggers_sig.ml", 282, 22)),
        V::Tinit => return Err(assert_false("ode_loggers_sig.ml", 283, 13)),
        V::Tend => return Err(assert_false("ode_loggers_sig.ml", 284, 12)),
        V::MaxStep => return Err(assert_false("ode_loggers_sig.ml", 285, 15)),
        V::InitialStep => return Err(assert_false("ode_loggers_sig.ml", 286, 19)),
        V::AbsTol => return Err(assert_false("ode_loggers_sig.ml", 287, 14)),
        V::RelTol => return Err(assert_false("ode_loggers_sig.ml", 288, 14)),
        V::PeriodTPoints => return Err(assert_false("ode_loggers_sig.ml", 289, 23)),
        V::NOdeVar => return Err(assert_false("ode_loggers_sig.ml", 290, 17)),
        V::NVar => return Err(assert_false("ode_loggers_sig.ml", 291, 13)),
        V::NObs => return Err(assert_false("ode_loggers_sig.ml", 292, 13)),
        V::NRules => return Err(assert_false("ode_loggers_sig.ml", 293, 15)),
        V::NRows => return Err(assert_false("ode_loggers_sig.ml", 294, 14)),
        V::NMaxStocCoef => return Err(assert_false("ode_loggers_sig.ml", 295, 23)),
        V::Tmp => return Err(assert_false("ode_loggers_sig.ml", 296, 11)),
        V::CurrentTime => return Err(assert_false("ode_loggers_sig.ml", 297, 20)),
        V::TimeScaleFactor => return Err(assert_false("ode_loggers_sig.ml", 298, 25)),
    })
}

/// `Assert_failure` at `core/odes/FILE`, `line`, column `col` (the
/// location OCaml reports for `assert false`: the 6 characters of `assert`)
pub fn assert_false(file: &str, line: u32, col: u32) -> KappaError {
    kappa_ds::error::ocaml_assert_failure(&format!("core/odes/{file}"), line, col, col + 6)
}

/// `get_expr t v`
pub fn get_expr(t: &T, v: Variable) -> Option<Expr> {
    t.0.env.borrow().get(&v).cloned()
}

/// `get_expr` without cloning
pub fn with_expr<R>(t: &T, v: Variable, f: impl FnOnce(Option<&Expr>) -> R) -> R {
    f(t.0.env.borrow().get(&v))
}

fn set_dangerous_global_parameter_name(t: &T, var: Variable) {
    t.0.dangerous_parameters.borrow_mut().insert(var);
}

fn forbidden_char(c: u8) -> bool {
    matches!(c, b'*' | b'+' | b'-' | b'(' | b')')
}

/// `has_forbidden_char t string`
pub fn has_forbidden_char(t: &T, s: &str) -> bool {
    get_encoding_format(t) == Encoding::Dotnet && s.bytes().any(forbidden_char)
}

/// `flag_dangerous t id string`
pub fn flag_dangerous(t: &T, id: Variable, s: &str) {
    if has_forbidden_char(t, s) {
        set_dangerous_global_parameter_name(t, id)
    }
}

/// `set_expr t v expr`
pub fn set_expr(t: &T, v: Variable, expr: Expr) {
    let c = crate::alg_expr_extra::is_constant(&expr);
    if !c {
        t.0.const_.borrow_mut().remove(&v);
    } else {
        t.0.const_.borrow_mut().insert(v);
    }
    if !t.0.keep_jacobian_exprs.get() && is_jacobian_variable(v) {
        return;
    }
    t.0.env.borrow_mut().insert(v, expr);
}

/// `is_const t v`
pub fn is_const(t: &T, v: Variable) -> bool {
    t.0.const_.borrow().contains(&v)
}

/// `get_fresh_reaction_id`
pub fn get_fresh_reaction_id(t: &T) -> i64 {
    let o = t.0.fresh_reaction_id.get();
    t.0.fresh_reaction_id.set(o + 1);
    o
}

/// `get_id_of_global_parameter`
pub fn get_id_of_global_parameter(t: &T, var: Variable) -> String {
    t.0.id_of_parameters.borrow().get(&var).cloned().unwrap_or_default()
}

/// `set_id_of_global_parameter t var id`
pub fn set_id_of_global_parameter(t: &T, var: Variable, id: &str) {
    t.0.id_of_parameters.borrow_mut().insert(var, id.to_string());
    flag_dangerous(t, var, id)
}

/// `allocate_fresh_name t name potential_suffix`
pub fn allocate_fresh_name(t: &T, name: &str, potential_suffix: &str) -> String {
    let set = t.0.idset.borrow();
    let mut name = name.to_string();
    while set.contains(&name) {
        name.push_str(potential_suffix);
    }
    name
}

/// `allocate t name`
pub fn allocate(t: &T, name: &str) {
    t.0.idset.borrow_mut().insert(name.to_string());
}

/// `is_dangerous_ode_variable`
pub fn is_dangerous_ode_variable(t: &T, var: Variable) -> bool {
    t.0.dangerous_parameters.borrow().contains(&var)
}

fn get_ref(c: &Cell<i64>) -> i64 {
    let i = c.get();
    c.set(i + 1);
    i
}

/// `get_fresh_meta_id`
pub fn get_fresh_meta_id(t: &T) -> i64 {
    get_ref(&t.0.fresh_meta_id)
}

/// `get_fresh_obs_id`
pub fn get_fresh_obs_id(t: &T) -> i64 {
    get_ref(&t.0.fresh_obs_id)
}

/// `csv_sep`
pub fn csv_sep(t: &T) -> &str {
    &t.0.csv_sep
}
