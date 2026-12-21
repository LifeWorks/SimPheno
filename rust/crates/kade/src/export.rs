//! Port of the export half of core/odes/odes.ml: `export_network` (the
//! main function, the initial state, the ODE system, the Jacobian, the
//! observables, the follow-up main function) on the loggers of
//! `kappa-odes`.

use crate::interface::{self as i_, Compil};
use crate::odes::{self, Coef, Decl, Network, OdeVar, SortRulesAndDecl};
use kappa_ds::error::KResult;
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::StateAlgOp;
use kappa_logging::loggers::{self, Encoding, Logger};
use kappa_odes::alg_expr_extra;
use kappa_odes::network_handler::T as Handler;
use kappa_odes::ode_loggers::{self as ol, Correct};
use kappa_odes::ode_loggers_sig::{self as sig, Variable as V};
use kappa_odes::sbml_backend as sb;
use kappa_odes::Expr;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_symmetries::dyn_array::DynArray;
use kappa_terms::alg_expr::AlgExpr;
use ocaml_compat::format::{asprint, Arg, Formatter};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

type DepSet = (BTreeSet<i64>, BTreeSet<i64>);

fn enc(t: &sig::T) -> Encoding {
    sig::get_encoding_format(t)
}

/// `handler_expr network` (built once per network: `varmap` does not
/// change during the export)
fn handler_expr(network: &Network) -> Handler {
    network
        .handler_cache
        .get_or_init(|| {
            let varmap: Rc<BTreeMap<i64, i64>> = Rc::new(network.varmap.clone());
            Handler { int_of_obs: Rc::new(move |s| *varmap.get(&s).unwrap_or(&s)), int_of_kappa_instance: Rc::new(|i| i), int_of_token_id: Rc::new(|i| i) }
        })
        .clone()
}

/// `string_of_var_id ?compil ?init_mode logger` (a closure on ids)
fn sov<'a>(compil: Option<&'a Compil>, init_mode: Option<bool>, t: &sig::T) -> impl Fn(i64) -> String + 'a {
    let e = enc(t);
    move |id| i_::string_of_var_id(compil, init_mode, e, id)
}

/// `fresh_is_zero network`
fn fresh_is_zero(network: &Network) -> impl FnMut(i64) -> bool {
    let mut a: DynArray<bool> = DynArray::create(usize::try_from(network.fresh_ode_var_id).unwrap_or(0), true);
    move |x| {
        let i = usize::try_from(x).unwrap_or(usize::MAX);
        if a.get(i) {
            a.set(i, false);
            true
        } else {
            false
        }
    }
}

/// `increment ~propagate_constants is_zero ?init_mode ?comment
/// string_of_var logger logger_buffer logger_err x`
#[allow(clippy::too_many_arguments)]
fn increment(
    propagate_constants: bool,
    is_zero: &mut dyn FnMut(i64) -> bool,
    init_mode: bool,
    comment: &str,
    string_of_var: &dyn Fn(i64) -> String,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    x: i64,
    expr: &Expr,
    h: &Handler,
) -> KResult<()> {
    if is_zero(x) {
        ol::associate(propagate_constants, Some(init_mode), Some(comment), string_of_var, logger, logger_buffer, logger_err, V::Init(x), expr, h)
    } else {
        ol::increment(Some(init_mode), Some(comment), string_of_var, logger, logger_err, V::Init(x), expr, h)
    }
}

fn species_comment(compil: &Compil, species: &kappa_terms::pattern::Cc) -> KResult<String> {
    let mut err = Ok(());
    let s = asprint(|f| err = i_::print_chemical_species(f, Some(compil), species));
    err?;
    Ok(ocaml_compat::ostr::of_bytes(&s))
}

/// `affect_var ~propagate_constants is_zero ?init_mode logger
/// logger_buffer logger_err compil network decl`
#[allow(clippy::too_many_arguments)]
fn affect_var(
    propagate_constants: bool,
    is_zero: &mut dyn FnMut(i64) -> bool,
    init_mode: bool,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    compil: &Compil,
    network: &Network,
    decl: &Decl,
) -> KResult<()> {
    let h = handler_expr(network);
    let s = sov(Some(compil), Some(init_mode), logger);
    match decl {
        Decl::DummyDecl => Ok(()),
        Decl::InitExpr(id2, expr, list) => match list.as_slice() {
            [] => Ok(()),
            [a] => {
                let (species, n) = network.species_of_species_id(*a);
                let expr = odes::to_var(compil, odes::from_nocc(compil, expr.clone(), n), n);
                let comment = species_comment(compil, &species)?;
                increment(propagate_constants, is_zero, init_mode, &comment, &s, logger, logger_buffer, logger_err, *a, &expr, &h)
            }
            _ => {
                ol::associate(propagate_constants, Some(init_mode), None, &s, logger, logger_buffer, logger_err, V::Expr(*id2), expr, &h)?;
                let hi = Handler::identity();
                for id in list {
                    let n = network.species_of_species_id(*id).1;
                    let expr = odes::to_var(compil, odes::from_nocc(compil, (AlgExpr::AlgVar(*id2), Loc::dummy()), n), n);
                    increment(propagate_constants, is_zero, init_mode, "", &s, logger, logger_buffer, logger_err, *id, &expr, &hi)?;
                }
                Ok(())
            }
        },
        Decl::Var(id, comment, expr) => {
            let expr = if sb::is_dotnet(logger) { sb::propagate_dangerous_var_names_in_alg_expr(logger, &h, expr)? } else { expr.clone() };
            ol::associate(propagate_constants, Some(init_mode), comment.as_deref(), &s, logger, logger_buffer, logger_err, V::Expr(*id), &expr, &h)
        }
    }
}

/// `get_dep ?time_var dep_map expr`
fn get_dep(time_var: Option<i64>, dep_map: &BTreeMap<i64, DepSet>, expr: &Expr) -> KResult<DepSet> {
    alg_expr_extra::dep(
        (BTreeSet::new(), BTreeSet::new()),
        &|a: &i64, (mut b, c): DepSet| {
            b.insert(*a);
            (b, c)
        },
        &|a: &i64, (b, mut c): DepSet| {
            c.insert(*a);
            (b, c)
        },
        &|(a, b): DepSet, (c, d): DepSet| (a.union(&c).copied().collect(), b.union(&d).copied().collect()),
        &|id: &i64| dep_map.get(&(id + 1)).cloned().unwrap_or_default(),
        time_var.as_ref(),
        expr,
    )
}

/// `build_time_var network`
fn build_time_var(network: &Network) -> Option<i64> {
    if network.may_be_not_time_homogeneous() {
        Some(network.get_last_ode_var_id())
    } else {
        None
    }
}

/// The derivatives of `expr` with respect to its dependencies, associated
/// to `variable_of_derived_variable var dt`
#[allow(clippy::too_many_arguments)]
fn associate_derivatives(
    propagate_constants: bool,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    compil: &Compil,
    network: &Network,
    var: V,
    expr: &Expr,
    dep: &DepSet,
) -> KResult<()> {
    let time_var = build_time_var(network);
    let h = handler_expr(network);
    let s = sov(Some(compil), None, logger);
    // `simplify` of the subtrees of `expr`, shared by all its derivatives
    let memo = alg_expr_extra::DiffMemo::default();
    for dt in &dep.0 {
        let e = alg_expr_extra::simplify_diff_mixture(&memo, time_var.as_ref(), expr, dt)?;
        ol::associate(propagate_constants, Some(false), None, &s, logger, logger_buffer, logger_err, sig::variable_of_derived_variable(var, *dt)?, &e, &h)?;
    }
    for dt in &dep.1 {
        let e = alg_expr_extra::simplify_diff_token(&memo, expr, dt)?;
        ol::associate(propagate_constants, Some(false), None, &s, logger, logger_buffer, logger_err, sig::variable_of_derived_variable(var, *dt)?, &e, &h)?;
    }
    Ok(())
}

/// `declare_rates_global_gen g logger network`
fn declare_rates_global_gen(jac: bool, logger: &sig::T, network: &Network) -> KResult<()> {
    let n = network.n_rules;
    for v in [V::Rate(n), V::Rated(n), V::Rateun(n), V::Rateund(n), V::StochiometricCoef(n, network.max_stoch_coef)] {
        let v = if jac { sig::variable_of_derived_variable(v, 1)? } else { v };
        ol::declare_global(logger, v);
    }
    if let Encoding::Octave | Encoding::Matlab = enc(logger) {
        ol::print_newline(logger);
    }
    Ok(())
}

fn declare_rates_global(logger: &sig::T, network: &Network) -> KResult<()> {
    declare_rates_global_gen(false, logger, network)
}

fn declare_jacobian_rates_global(logger: &sig::T, network: &Network) -> KResult<()> {
    declare_rates_global_gen(true, logger, network)
}

const BREAKLINE: Option<bool> = Some(true);

fn good_step(step: i64, logger: &sig::T) -> bool {
    match enc(logger) {
        Encoding::Mathematica | Encoding::Maple => step == 2,
        _ => step == 1,
    }
}

/// The arguments of `export_network` (and of `export_main_gen`)
pub struct ExportArgs {
    pub command_line: String,
    pub command_line_quotes: String,
    pub data_file: Option<String>,
    pub init_t: Option<f64>,
    pub max_t: f64,
    pub plot_period: Option<f64>,
    pub compute_jacobian: bool,
    pub propagate_constants: bool,
    pub show_time_advance: bool,
    pub nonnegative: bool,
    pub initial_step: f64,
    pub max_step: f64,
    pub abstol: f64,
    pub reltol: f64,
}

/// `export_main_gen ~step ...`
#[allow(clippy::too_many_arguments)]
fn export_main_gen(
    a: &ExportArgs,
    step: i64,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    compil: &Compil,
    network: &Network,
    split: &SortRulesAndDecl,
) -> KResult<()> {
    let propagate_constants = a.propagate_constants;
    let data_file = a.data_file.clone().unwrap_or_else(|| "data.csv".to_string());
    let init_t = a.init_t.unwrap_or(0.);
    let plot_period = a.plot_period.unwrap_or(1.);
    let mut is_zero = fresh_is_zero(network);
    let nodevar = network.get_last_ode_var_id();
    let nobs = network.n_obs;
    let h = handler_expr(network);
    let s = sov(Some(compil), None, logger);
    if good_step(step, logger) {
        ol::open_procedure(logger, "main", "main", &[]);
    }
    let quotes = a.command_line_quotes.clone();
    let command_line_closure = |logger: &sig::T| -> KResult<()> {
        ol::print_comment(BREAKLINE, logger, None, &[], "command line: ");
        ol::print_comment(BREAKLINE, logger, None, &[], &format!("     {quotes}"));
        Ok(())
    };
    let may_be_not_time_homogeneous = network.may_be_not_time_homogeneous();
    if step == 1 {
        ol::print_ode_preamble(
            logger,
            &command_line_closure,
            may_be_not_time_homogeneous,
            compil.count,
            compil.rule_rate_convention,
            compil.reaction_rate_convention,
            None,
            &[],
        )?;
        ol::print_newline(logger);
        sb::open_box(None, logger_buffer, logger_err, "listOfParameters");
        sb::line_dotnet_or_sbml(logger_buffer, logger_err);
        if !propagate_constants {
            sb::open_box_dotnet(None, logger_buffer, logger_err, "begin parameters");
        }
        sb::line_dotnet(logger_buffer, logger_err);
        let assoc = |v: V, e: Expr| ol::associate(propagate_constants, None, None, &s, logger, logger_buffer, logger_err, v, &e, &h);
        assoc(V::Tinit, kappa_terms::alg_expr::float(init_t))?;
        assoc(V::Tend, kappa_terms::alg_expr::float(a.max_t))?;
        assoc(V::InitialStep, kappa_terms::alg_expr::float(a.initial_step))?;
        assoc(V::MaxStep, kappa_terms::alg_expr::float(a.max_step))?;
        assoc(V::RelTol, kappa_terms::alg_expr::float(a.reltol))?;
        assoc(V::AbsTol, kappa_terms::alg_expr::float(a.abstol))?;
        assoc(V::PeriodTPoints, kappa_terms::alg_expr::float(plot_period))?;
        ol::associate_nonnegative(logger_buffer, a.nonnegative);
        ol::print_newline(logger_buffer);
        ol::declare_global(logger_buffer, V::NOdeVar);
        assoc(V::NOdeVar, odes::e_int(nodevar))?;
        ol::declare_global(logger_buffer, V::NMaxStocCoef);
        assoc(V::NMaxStocCoef, odes::e_int(network.max_stoch_coef))?;
        assoc(V::NVar, odes::e_int(network.get_last_var_id()))?;
        assoc(V::NObs, odes::e_int(network.n_obs))?;
        assoc(V::NRules, odes::e_int(network.n_rules))?;
        ol::print_newline(logger_buffer);
        ol::declare_global(logger_buffer, V::Expr(network.fresh_var_id));
        ol::initialize(nodevar, logger_buffer, V::Expr(network.fresh_var_id));
        ol::declare_global(logger_buffer, V::Init(network.fresh_ode_var_id));
        ol::initialize(nodevar, logger_buffer, V::Init(network.fresh_ode_var_id));
        declare_rates_global(logger_buffer, network)?;
        ol::initialize(nodevar, logger_buffer, V::StochiometricCoef(network.n_rules, network.max_stoch_coef));
        ol::initialize(nodevar, logger_buffer, V::Rate(network.n_rules));
        ol::initialize(nodevar, logger_buffer, V::Rated(network.n_rules));
        ol::initialize(nodevar, logger_buffer, V::Rateun(network.n_rules));
        ol::initialize(nodevar, logger_buffer, V::Rateund(network.n_rules));
        if a.compute_jacobian {
            let f = network.fresh_ode_var_id;
            ol::declare_global(logger_buffer, V::JacobianVar(f, f));
            ol::initialize(nodevar, logger_buffer, V::JacobianVar(f, f));
            declare_jacobian_rates_global(logger_buffer, network)?;
            ol::initialize(nodevar, logger_buffer, V::JacobianRate(network.n_rules, f));
            ol::initialize(nodevar, logger_buffer, V::JacobianRated(network.n_rules, f));
            ol::initialize(nodevar, logger_buffer, V::JacobianRateun(network.n_rules, f));
            ol::initialize(nodevar, logger_buffer, V::JacobianRateund(network.n_rules, f));
        }
        ol::print_newline(logger_buffer);
        ol::start_time(logger_buffer, init_t);
        ol::print_newline(logger_buffer);
        if may_be_not_time_homogeneous {
            if let Encoding::Sbml | Encoding::Octave | Encoding::Matlab | Encoding::Dotnet = enc(logger) {
                ol::associate(
                    propagate_constants,
                    None,
                    None,
                    &s,
                    logger,
                    logger_buffer,
                    logger_err,
                    V::Init(network.get_last_ode_var_id()),
                    &(AlgExpr::StateAlgOp(StateAlgOp::TimeVar), Loc::dummy()),
                    &Handler::identity(),
                )?;
                sb::print_parameters(
                    &|t: &sig::T, id: i64| i_::string_of_var_id(None, None, enc(t), id),
                    logger,
                    logger_buffer,
                    logger_err,
                    V::TimeScaleFactor,
                    Nbr::I(1),
                )?;
                sb::line_dotnet(logger, logger_err);
            }
        }
        for decl in &network.var_declaration {
            affect_var(propagate_constants, &mut is_zero, true, logger, logger_buffer, logger_err, compil, network, decl)?;
        }
        ol::print_newline(logger_buffer);
        for (rule, coefs) in &split.const_rate {
            for coef in coefs {
                match coef {
                    Coef::R(rate) => ol::associate(
                        propagate_constants,
                        None,
                        Some(&rule.comment),
                        &s,
                        logger,
                        logger_buffer,
                        logger_err,
                        odes::var_of_rate(rule.rule_id_with_mode),
                        rate,
                        &h,
                    )?,
                    Coef::S(n, stoc) => ol::associate(
                        propagate_constants,
                        None,
                        None,
                        &s,
                        logger,
                        logger_buffer,
                        logger_err,
                        V::StochiometricCoef(rule.rule_id(), *n),
                        stoc,
                        &h,
                    )?,
                }
            }
        }
        sb::do_dotnet(logger, logger_err, &|logger: &sig::T, logger_err: &Logger| {
            let s = sov(Some(compil), None, logger);
            for (rule, coefs) in &split.var_rate {
                for coef in coefs {
                    if let Coef::R(rate) = coef {
                        match sb::eval_const_alg_expr(logger, &h, rate)? {
                            Some(_) => ol::associate(
                                propagate_constants,
                                None,
                                Some(&rule.comment),
                                &s,
                                logger,
                                logger_buffer,
                                logger_err,
                                odes::var_of_rate(rule.rule_id_with_mode),
                                rate,
                                &h,
                            )?,
                            None => {
                                sb::warn_expr(
                                    None,
                                    &rate.1,
                                    "DOTNET backend does not support non-constant rates for rules: cowardly replacing it with 1",
                                    logger,
                                    logger_err,
                                );
                                ol::associate(
                                    propagate_constants,
                                    None,
                                    Some(&rule.comment),
                                    &s,
                                    logger,
                                    logger_buffer,
                                    logger_err,
                                    odes::var_of_rate(rule.rule_id_with_mode),
                                    &(AlgExpr::Const(Nbr::I(1)), rate.1.clone()),
                                    &h,
                                )?
                            }
                        }
                    }
                }
            }
            Ok(())
        })?;
        sb::close_box(logger_buffer, logger_err, "listOfParameters");
        if !propagate_constants {
            sb::close_box_dotnet(logger_buffer, logger_err, "end parameters");
        }
        ol::print_newline(logger);
        ol::print_license_check(logger);
        ol::print_newline(logger);
        let pos = |i: i64| matches!(network.ode_vars_tab.get(usize::try_from(i).unwrap_or(usize::MAX)), OdeVar::Nembed(_) | OdeVar::Noccurrences(_));
        let nodevar2 = network.fresh_ode_var_id - 1;
        ol::print_options(a.compute_jacobian, &pos, nodevar2, logger);
        ol::print_newline(logger);
    }
    let titles = i_::get_obs_titles(compil)?;
    if good_step(step, logger) {
        ol::print_integrate(nobs, nodevar, logger);
        ol::print_newline(logger);
        ol::associate_nrows(logger);
        ol::initialize(nodevar, logger, V::Tmp);
        ol::print_newline(logger);
        ol::print_interpolate(logger);
        ol::print_newline(logger);
        ol::print_dump_plots(nobs, &data_file, &a.command_line, &titles, logger);
        ol::print_newline(logger);
    }
    if step == 1 {
        ol::close_procedure(logger);
        ol::print_newline(logger);
        ol::print_newline(logger);
    }
    ol::print_newline(logger);
    Ok(())
}

/// `print_rule_name ~compil` of a rule, as a string
fn rule_string(compil: &Compil, r: &kappa_terms::primitives::ElementaryRule) -> KResult<String> {
    let mut err = Ok(());
    let s = asprint(|f| err = i_::print_rule_name(f, Some(compil), r));
    err?;
    Ok(ocaml_compat::ostr::of_bytes(&s))
}

/// The `dump` and `dump_token_list` printers of the reaction comments
fn reaction_comment(compil: &Compil, network: &Network, logger: &sig::T, reactants: &[i64], products: &[i64], rule: &kappa_terms::primitives::ElementaryRule, dotnet: bool) -> KResult<String> {
    let err: RefCell<KResult<()>> = RefCell::new(Ok(()));
    let keep = |r: KResult<()>| {
        if let Err(e) = r {
            let mut b = err.borrow_mut();
            if b.is_ok() {
                *b = Err(e);
            }
        }
    };
    let compil2 = compil.with_dot_and_plus();
    let dump = |f: &mut Formatter, list: &[i64]| {
        for (k, id) in list.iter().rev().enumerate() {
            if k > 0 {
                kade_backend_sep_plus(&compil2, f);
            }
            let species = network.species_of_species_id(*id).0;
            let mut e2 = Ok(());
            let s = asprint(|f| e2 = i_::print_chemical_species(f, Some(&compil2), &species));
            keep(e2);
            f.print_string(s.as_slice());
        }
    };
    let e = enc(logger);
    let dump_token_list = |f: &mut Formatter| {
        for (k, ((alg, _), tok)) in rule.delta_tokens.iter().rev().enumerate() {
            // the OCaml source has a UTF-8 no-break space (no plain space) after the bar (OCaml
            // strings are bytes: one char per byte here)
            let prefix = if k > 0 { ", " } else { " |\u{c2}\u{a0}" };
            f.print_string(prefix);
            let pr_mix = |f: &mut Formatter, mixture: &Vec<Vec<kappa_terms::pattern::Id>>| {
                f.print_string("|");
                let mut first = true;
                for ccs in mixture {
                    for cc in ccs {
                        if !first {
                            f.print_string(" , ");
                        }
                        first = false;
                        keep(i_::print_connected_component(f, Some(compil), *cc));
                    }
                }
                f.print_string("|");
            };
            let pr_tok = |f: &mut Formatter, k: &usize| keep(i_::print_token(f, Some(compil), *k));
            let pr_var = |f: &mut Formatter, v: &usize| f.print_string(i_::string_of_var_id(Some(compil), None, e, *v as i64 + 1));
            kappa_terms::alg_expr::print(&pr_mix, &pr_tok, &pr_var, f, alg);
            f.print_string(" ");
            keep(i_::print_token(f, Some(compil), *tok));
        }
    };
    let s = asprint(|f| {
        if !dotnet {
            f.print_string("reaction: ");
        }
        dump(f, reactants);
        f.print_string(" -> ");
        dump(f, products);
        dump_token_list(f);
    });
    err.into_inner()?;
    Ok(ocaml_compat::ostr::of_bytes(&s))
}

fn kade_backend_sep_plus(compil: &Compil, f: &mut Formatter) {
    kappa_symmetries::kade_backend::utils::print_agent_sep_plus(&compil.symbol_table, f)
}

/// `export_dydt ~propagate_constants ~show_time_advance logger logger_err
/// compil network split`
fn export_dydt(
    propagate_constants: bool,
    show_time_advance: bool,
    logger: &sig::T,
    logger_err: &Logger,
    compil: &Compil,
    network: &mut Network,
    split: &SortRulesAndDecl,
) -> KResult<()> {
    let nodevar = network.get_last_ode_var_id();
    let mut is_zero = fresh_is_zero(network);
    let label = "listOfReactions";
    let label_dotnet = "begin reactions";
    ol::open_procedure(logger, "dydt", "ode_aux", &["t", "y"]);
    if show_time_advance {
        ol::show_time_advance(logger);
    }
    sb::open_box(None, logger, logger_err, label);
    sb::line_dotnet_or_sbml(logger, logger_err);
    sb::line_dotnet(logger, logger_err);
    sb::open_box_dotnet(None, logger, logger_err, label_dotnet);
    sb::line_dotnet(logger, logger_err);
    ol::print_newline(logger);
    ol::declare_global(logger, V::NOdeVar);
    ol::declare_global(logger, V::NMaxStocCoef);
    ol::declare_global(logger, V::Expr(1));
    declare_rates_global(logger, network)?;
    let h = handler_expr(network);
    let s = sov(Some(compil), None, logger);
    if !sb::is_dotnet(logger) {
        for decl in &split.var_decl {
            affect_var(propagate_constants, &mut is_zero, false, logger, logger, logger_err, compil, network, decl)?;
        }
        ol::print_newline(logger);
        for (rule, coefs) in &split.var_rate {
            for coef in coefs {
                match coef {
                    Coef::R(rate) => ol::associate(propagate_constants, None, None, &s, logger, logger, logger_err, odes::var_of_rule(rule), rate, &h)?,
                    Coef::S(n, stoc) => ol::associate(
                        propagate_constants,
                        None,
                        None,
                        &s,
                        logger,
                        logger,
                        logger_err,
                        V::StochiometricCoef(rule.rule_id(), *n),
                        stoc,
                        &h,
                    )?,
                }
            }
        }
        ol::print_newline(logger);
    }
    ol::initialize(nodevar, logger, V::Deriv(1));
    let embeddings = compil.do_we_count_in_embeddings();
    let reactions: Vec<odes::Reaction> = network.reactions().cloned().collect();
    for ((reactants, products, token_vector, enriched_rule), nocc) in &reactions {
        let nocc = *nocc;
        let add_factor = |l: &[i64]| -> Vec<(i64, i64)> {
            l.iter().map(|x| (*x, if embeddings { network.species_of_species_id(*x).1 } else { 1 })).collect()
        };
        let reactants2 = add_factor(reactants);
        let products2 = add_factor(products);
        if compil.show_reactions {
            let rs = rule_string(compil, &enriched_rule.rule)?;
            ol::print_newline(logger);
            ol::print_comment(BREAKLINE, logger, None, &[], &format!("rule    : {rs}"));
            match enc(logger) {
                Encoding::Matlab | Encoding::Octave | Encoding::Sbml | Encoding::Mathematica | Encoding::Maple => {
                    let c = reaction_comment(compil, network, logger, reactants, products, &enriched_rule.rule, false)?;
                    ol::print_comment(BREAKLINE, logger, None, &[], &c);
                }
                Encoding::Dotnet => {
                    let c = reaction_comment(compil, network, logger, reactants, products, &enriched_rule.rule, true)?;
                    ol::print_comment(BREAKLINE, logger, None, &[], &c);
                }
                _ => (),
            }
        }
        let rule_name = || rule_string(compil, &enriched_rule.rule).unwrap_or_default();
        sb::dump_sbml_reaction(
            propagate_constants,
            &s,
            enriched_rule.rule_id(),
            &rule_name,
            logger,
            logger_err,
            &h,
            &reactants2,
            &products2,
            token_vector,
            odes::var_of_rule(enriched_rule),
            enriched_rule.divide_rate_by,
            nocc,
            network.fictitious_species,
        )?;
        if let Some(fmt) = sig::formatter_of_logger(logger) {
            loggers::flush_and_clean(logger_err, &fmt);
        }
        let reactants3: Vec<(V, Correct)> = reactants
            .iter()
            .map(|x| {
                let nauto = network.species_of_species_id(*x).1;
                (V::Concentration(*x), to_ol_correct(odes::to_nocc_correct(compil, nauto)))
            })
            .collect();
        let nauto_in_lhs = enriched_rule.divide_rate_by;
        ol::print_newline(logger);
        let var_rule = odes::var_of_rule(enriched_rule);
        for species in reactants {
            let nauto_in_species = if embeddings { network.species_of_species_id(*species).1 } else { 1 };
            ol::consume(logger, V::Deriv(*species), nauto_in_species, nauto_in_lhs, nocc, var_rule, &reactants3);
        }
        for species in products {
            let nauto_in_species = if embeddings { network.species_of_species_id(*species).1 } else { 1 };
            ol::produce(logger, V::Deriv(*species), nauto_in_species, nauto_in_lhs, nocc, var_rule, &reactants3);
        }
        for (n, token) in token_vector.iter().enumerate() {
            ol::update_token(logger, V::Deriv(*token), nauto_in_lhs, nocc, var_rule, odes::var_of_stoch(enriched_rule, n as i64 + 1), &reactants3);
        }
    }
    if network.may_be_not_time_homogeneous() {
        if sb::is_dotnet(logger) {
            let s = "DOTNET backend does not support time dependent expressions\n";
            ocaml_compat::stdio::with_out(|f| f.print_flush());
            ocaml_compat::stdio::print_out(s);
            sb::print_comment(logger, logger_err, s);
        } else {
            let last = network.get_last_ode_var_id();
            ol::associate(propagate_constants, None, None, &s, logger, logger, logger_err, V::Deriv(last), &odes::e_int(1), &h)?;
            network.has_time_reaction = Some(true);
            ol::print_newline(logger);
            sb::time_advance(logger, logger_err)?;
        }
    }
    ol::close_procedure(logger);
    sb::close_box(logger, logger_err, label);
    sb::close_box_dotnet(logger, logger_err, "end reactions");
    if let Some(fmt) = sig::formatter_of_logger(logger) {
        loggers::flush_and_clean(logger_err, &fmt);
    }
    ol::print_newline(logger);
    ol::print_newline(logger);
    Ok(())
}

fn to_ol_correct(c: odes::Correct) -> Correct {
    match c {
        odes::Correct::Div(n) => Correct::Div(n),
        odes::Correct::Mul(n) => Correct::Mul(n),
        odes::Correct::Nil => Correct::Nil,
    }
}

/// `export_jac ~propagate_constants logger logger_err compil network split`
fn export_jac(propagate_constants: bool, logger: &sig::T, logger_err: &Logger, compil: &Compil, network: &Network, split: &SortRulesAndDecl) -> KResult<()> {
    let nodevar = network.get_last_ode_var_id();
    if !matches!(enc(logger), Encoding::Matlab | Encoding::Octave) {
        return Ok(());
    }
    let mut is_zero = fresh_is_zero(network);
    let label = "listOfReactions";
    ol::open_procedure(logger, "jac", "ode_jacobian", &["t", "y"]);
    ol::print_newline(logger);
    ol::declare_global(logger, V::NOdeVar);
    ol::declare_global(logger, V::NMaxStocCoef);
    ol::declare_global(logger, V::JacobianVar(1, 1));
    ol::declare_global(logger, V::Expr(1));
    declare_rates_global(logger, network)?;
    declare_jacobian_rates_global(logger, network)?;
    for decl in &split.var_decl {
        affect_var(propagate_constants, &mut is_zero, false, logger, logger, logger_err, compil, network, decl)?;
    }
    ol::print_newline(logger);
    let h = handler_expr(network);
    let s = sov(Some(compil), None, logger);
    for (rule, coefs) in &split.var_rate {
        for coef in coefs {
            match coef {
                Coef::R(rate) => ol::associate(propagate_constants, None, None, &s, logger, logger, logger_err, odes::var_of_rule(rule), rate, &h)?,
                Coef::S(n, rate) => ol::associate(propagate_constants, None, None, &s, logger, logger, logger_err, odes::var_of_stoch(rule, *n), rate, &h)?,
            }
        }
    }
    let time_var = build_time_var(network);
    // affect_deriv_var over the variable declarations
    let mut dep_var: BTreeMap<i64, DepSet> = BTreeMap::new();
    for decl in &split.var_decl {
        if let Decl::Var(id, _, expr) = decl {
            let d = get_dep(time_var, &dep_var, expr)?;
            dep_var.insert(*id, d.clone());
            associate_derivatives(propagate_constants, logger, logger, logger_err, compil, network, V::Expr(*id), expr, &d)?;
        }
    }
    ol::print_newline(logger);
    // affect_deriv_rate / affect_deriv_stoch: `VMAP` (OCaml compare on
    // variables: only looked up)
    let mut dep_rates: std::collections::HashMap<V, Rc<DepSet>> = std::collections::HashMap::new();
    for (rule, coefs) in &split.var_rate {
        for coef in coefs {
            let (var, rate) = match coef {
                Coef::R(rate) => (odes::var_of_rule(rule), rate),
                Coef::S(n, rate) => (odes::var_of_stoch(rule, *n), rate),
            };
            let d = get_dep(time_var, &dep_var, rate)?;
            associate_derivatives(propagate_constants, logger, logger, logger_err, compil, network, var, rate, &d)?;
            dep_rates.insert(var, Rc::new(d));
        }
    }
    let empty: Rc<DepSet> = Rc::new(DepSet::default());
    let find = |v: V| -> Rc<DepSet> { dep_rates.get(&v).cloned().unwrap_or_else(|| empty.clone()) };
    // `IntSet.union (fst dep_set) (snd dep_set)`, per rule variable
    let mut unions: std::collections::HashMap<V, Rc<BTreeSet<i64>>> = std::collections::HashMap::new();
    ol::print_newline(logger);
    let f = network.fresh_ode_var_id;
    ol::initialize(nodevar, logger, V::Jacobian(f, f));
    let embeddings = compil.do_we_count_in_embeddings();
    for ((reactants, products, token_vector, enriched_rule), nocc) in network.reactions() {
        let nocc = *nocc;
        let dep_set_rate = unions
            .entry(odes::var_of_rule(enriched_rule))
            .or_insert_with(|| {
                let dep_set = find(odes::var_of_rule(enriched_rule));
                Rc::new(dep_set.0.union(&dep_set.1).copied().collect())
            })
            .clone();
        if compil.show_reactions {
            let rs = rule_string(compil, &enriched_rule.rule)?;
            ol::print_newline(logger);
            ol::print_comment(BREAKLINE, logger, None, &[], &format!("rule    : {rs}"));
            let c = reaction_comment(compil, network, logger, reactants, products, &enriched_rule.rule, false)?;
            ol::print_comment(BREAKLINE, logger, None, &[], &c);
        }
        let reactants2: Vec<(i64, Correct)> = reactants
            .iter()
            .map(|x| {
                let nauto = network.species_of_species_id(*x).1;
                (*x, to_ol_correct(odes::to_nocc_correct(compil, nauto)))
            })
            .collect();
        let nauto_in_lhs = enriched_rule.divide_rate_by;
        ol::print_newline(logger);
        let var_rule = odes::var_of_rule(enriched_rule);
        for species in reactants {
            let nauto_in_species = if embeddings { network.species_of_species_id(*species).1 } else { 1 };
            ol::consume_jac(logger, V::Concentration(*species), nauto_in_species, nauto_in_lhs, nocc, var_rule, &reactants2, &dep_set_rate)?;
        }
        for species in products {
            let nauto_in_species = if embeddings { network.species_of_species_id(*species).1 } else { 1 };
            ol::produce_jac(logger, V::Concentration(*species), nauto_in_species, nauto_in_lhs, nocc, var_rule, &reactants2, &dep_set_rate)?;
        }
        for (n, token) in token_vector.iter().enumerate() {
            let n = n as i64 + 1;
            let dep_tok = find(odes::var_of_stoch(enriched_rule, n));
            ol::update_token_jac(
                logger,
                V::Concentration(*token),
                nauto_in_lhs,
                nocc,
                var_rule,
                odes::var_of_stoch(enriched_rule, n),
                &reactants2,
                &dep_set_rate,
                &dep_tok.0,
                &dep_tok.1,
            )?;
        }
    }
    ol::close_procedure(logger);
    sb::close_box(logger, logger_err, label);
    ol::print_newline(logger);
    ol::print_newline(logger);
    Ok(())
}

/// `export_init logger logger_err compil network`
fn export_init(logger: &sig::T, logger_err: &Logger, compil: &Compil, network: &Network) -> KResult<()> {
    let nodevar = network.get_last_ode_var_id();
    let label = "listOfSpecies";
    sb::open_box(None, logger, logger_err, label);
    sb::line_dotnet_or_sbml(logger, logger_err);
    sb::open_box_dotnet(None, logger, logger_err, "begin species");
    sb::line_dotnet(logger, logger_err);
    ol::open_procedure(logger, "Init", "ode_init", &[]);
    ol::print_newline(logger);
    ol::declare_global(logger, V::NOdeVar);
    ol::declare_global(logger, V::Init(network.get_last_ode_var_id()));
    ol::initialize(nodevar, logger, V::Initbis(network.get_last_ode_var_id()));
    ol::print_newline(logger);
    let h = handler_expr(network);
    let fresh = network.fresh_ode_var_id;
    let mnth = network.may_be_not_time_homogeneous();
    let mut k = 1;
    while !(k >= fresh || (k == fresh - 1 && sb::is_dotnet(logger) && mnth)) {
        let species_string = |compil: &Compil, k: i64| species_comment(compil, &network.species_of_species_id(k).0);
        let (id, comment, units): (String, String, Option<&str>) = if mnth && k == fresh - 1 {
            ("time".into(), "t".into(), Some("substance"))
        } else if network.fictitious_species == Some(k) {
            (k.to_string(), "I()".into(), Some(""))
        } else {
            let variable = network.ode_vars_tab.get(usize::try_from(k).unwrap_or(usize::MAX));
            match variable {
                OdeVar::Dummy => ("dummy".into(), String::new(), None),
                OdeVar::Token(id) => {
                    let tok = || -> KResult<String> {
                        let mut err = Ok(());
                        let s = asprint(|f| err = i_::print_token(f, Some(compil), id as usize));
                        err?;
                        Ok(ocaml_compat::ostr::of_bytes(&s))
                    };
                    match enc(logger) {
                        Encoding::Sbml => (format!("t{k}"), tok()?, Some("substance")),
                        Encoding::Dotnet => (k.to_string(), tok()?, Some("substance")),
                        _ => (String::new(), species_string(compil, k)?, None),
                    }
                }
                OdeVar::Nembed(_) | OdeVar::Noccurrences(_) => match enc(logger) {
                    Encoding::Sbml => (format!("s{k}"), species_string(compil, k)?, Some("substance")),
                    Encoding::Dotnet => (k.to_string(), species_string(&compil.to_dotnet(), k)?, Some("")),
                    _ => (String::new(), species_string(compil, k)?, None),
                },
            }
        };
        ol::declare_init(Some(&comment), logger, k);
        sb::dump_initial_species(units, logger, logger_err, &h, k, &comment, &id)?;
        k += 1;
    }
    ol::close_procedure(logger);
    ol::print_newline(logger);
    ol::print_newline(logger);
    sb::close_box(logger, logger_err, label);
    sb::close_box_dotnet(logger, logger_err, "end species");
    Ok(())
}

/// `export_obs ~propagate_constants logger logger_err compil network split`
fn export_obs(propagate_constants: bool, logger: &sig::T, logger_err: &Logger, compil: &Compil, network: &Network, split: &SortRulesAndDecl) -> KResult<()> {
    let nodevar = network.get_last_ode_var_id();
    let mut is_zero = fresh_is_zero(network);
    ol::open_procedure(logger, "obs", "ode_obs", &["y"]);
    ol::print_newline(logger);
    ol::declare_global(logger, V::NObs);
    ol::declare_global(logger, V::Expr(1));
    ol::initialize(nodevar, logger, V::Obs(network.n_obs));
    ol::print_newline(logger);
    if network.obs_may_be_not_time_homogeneous() {
        ol::associate_t(logger, network.get_last_ode_var_id());
    }
    let titles = i_::get_obs_titles(compil)?;
    if let Encoding::Dotnet | Encoding::Matlab | Encoding::Octave = enc(logger) {
        for decl in &split.var_decl {
            affect_var(propagate_constants, &mut is_zero, false, logger, logger, logger_err, compil, network, decl)?;
        }
    }
    if sb::is_dotnet(logger) && network.obs.iter().all(|(_, e)| ol::is_time(e)) {
        // no observable in the model
    } else {
        sb::do_dotnet(logger, logger_err, &|log: &sig::T, _| {
            ol::print_newline(log);
            Ok(())
        })?;
        sb::line_dotnet_or_sbml(logger, logger_err);
        sb::open_box_dotnet(None, logger, logger_err, "begin groups");
        sb::line_dotnet(logger, logger_err);
        sb::do_dotnet(logger, logger_err, &|log: &sig::T, _| {
            ol::print_newline(log);
            Ok(())
        })?;
        loggers::print_newline(logger_err);
        let h = handler_expr(network);
        let s = sov(Some(compil), None, logger);
        let mut titles: &[String] = &titles;
        for (id, expr) in &network.obs {
            match titles.split_first() {
                Some((comment, tail)) => {
                    ol::associate(propagate_constants, None, Some(comment), &s, logger, logger, logger_err, V::Obs(*id), expr, &h)?;
                    titles = tail;
                }
                None => loggers::fprintf(logger_err, "Internal error, more obs than obs labels", &mut []),
            }
        }
        if !titles.is_empty() {
            loggers::fprintf(logger_err, "Internal error, less obs than obs labels", &mut []);
        }
        if sb::is_dotnet(logger) {
            sb::close_box_dotnet(logger, logger_err, "end groups");
        }
        ol::print_newline(logger);
    }
    ol::close_procedure(logger);
    ol::print_newline(logger);
    ol::print_newline(logger);
    Ok(())
}

/// `export_network ~command_line ~command_line_quotes ?data_file ?init_t
/// ~max_t ?plot_period ~compute_jacobian ~propagate_constants
/// ~show_time_advance ~nonnegative ~initial_step ~max_step ~abstol ~reltol
/// parameters logger logger_buffer logger_err compil network`
pub fn export_network(
    a: &ExportArgs,
    parameters: &Parameters,
    logger: &sig::T,
    logger_buffer: &sig::T,
    logger_err: &Logger,
    compil: &Compil,
    network: &mut Network,
) -> KResult<()> {
    let log = kasim::cli_init::log;
    if network.may_be_not_time_homogeneous() {
        // a spurious variable for time
        network.fresh_ode_var_id += 1;
    }
    let split = odes::split_rules_and_decl(parameters, compil, network)?;
    log("+ exporting the network... ");
    log("\t -main function ");
    export_main_gen(a, 1, logger, logger_buffer, logger_err, compil, network, &split)?;
    log("\t -initial state ");
    export_init(logger, logger_err, compil, network)?;
    if let Some(fmt) = sig::formatter_of_logger(logger) {
        sig::flush_buffer(logger_buffer, &fmt);
        loggers::flush_and_clean(logger_err, &fmt);
    }
    log("\t -ode system ");
    export_dydt(a.propagate_constants, a.show_time_advance, logger, logger_err, compil, network, &split)?;
    if a.compute_jacobian {
        log("\t -jacobian ");
        export_jac(a.propagate_constants, logger, logger_err, compil, network, &split)?;
    }
    log("\t -observables ");
    export_obs(a.propagate_constants, logger, logger_err, compil, network, &split)?;
    ol::launch_main(logger);
    export_main_gen(a, 2, logger, logger_buffer, logger_err, compil, network, &split)?;
    Ok(())
}

#[allow(dead_code)]
fn _unused(_: Arg<'_>) {}
