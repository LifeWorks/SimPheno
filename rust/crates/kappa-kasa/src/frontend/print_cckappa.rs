//! Port of core/KaSa_rep/frontend/print_cckappa.ml (`Print_cckappa`): the
//! `--debugging-mode` dump of the compiled model (`Compilation:` lines).

use super::cckappa_sig::{
    self as cc, Actions, CounterAction, KappaHandler, Port, ProperAgent, SiteAddress,
};
use super::ckappa_sig::{self as ck, CAgentId, CAgentName, CSiteName, CState, Interval, SiteType};
use crate::ok;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, StateAlgOp, UnAlgOp};
use kappa_logging::loggers;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::{get_logger, get_prefix, get_symbols, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_terms::alg_expr::AlgExpr;
use kappa_toolset::int_storage::{
    NearlyInfImperatif as NI, QuickNearlyInfImperatif as QS, Storage,
};
use kappa_toolset::map_wrapper::{map, set};
use ocaml_compat::format::Arg;

/// `trace`
pub const TRACE: bool = false;
/// `local_trace`
pub const LOCAL_TRACE: bool = false;

fn pf(p: &Parameters, fmt: &str, args: &mut [Arg<'_>]) {
    loggers::fprintf(get_logger(p), fmt, args);
}

fn nl(p: &Parameters) {
    loggers::print_newline(get_logger(p));
}

use super::ckappa_sig::{string_of_state_index_option_max, string_of_state_index_option_min};

/// `string_of_port parameters port`
pub fn string_of_port(p: &Parameters, port: &Port<Interval<CState>>) -> String {
    format!(
        "[state_min:{};state_max:{}]",
        string_of_state_index_option_min(p, port.site_state.min),
        string_of_state_index_option_max(p, port.site_state.max)
    )
}

fn print_interface(
    p: &Parameters,
    error: Errors,
    interface: &cc::Interface<Interval<CState>>,
) -> Errors {
    map::fold(
        &mut |a: &CSiteName, b: &Port<Interval<CState>>, error: Errors| {
            let sa = a.to_string();
            let sp = string_of_port(p, b);
            pf(
                p,
                "%ssite_type_%s->state:%s",
                &mut [
                    Arg::s(get_prefix(p)),
                    Arg::s(sa.as_str()),
                    Arg::s(sp.as_str()),
                ],
            );
            nl(p);
            error
        },
        interface,
        error,
    )
}

fn agent_prefix(p: &Parameters, agent_name: CAgentName) -> Parameters {
    update_prefix(p, &format!("agent_type_{agent_name}:"))
}

/// `print_agent parameters error handler agent`
pub fn print_agent(
    p: &Parameters,
    error: Errors,
    _handler: &KappaHandler,
    agent: &cc::Agent,
) -> Errors {
    match agent {
        cc::Agent::UnknownAgent(s, _id) => {
            pf(
                p,
                "%sunknown_agent:%s",
                &mut [Arg::s(get_prefix(p)), Arg::s(s.as_str())],
            );
            nl(p);
            error
        }
        cc::Agent::DeadAgent(agent, s, l, l2) => {
            let p = &agent_prefix(p, agent.agent_name);
            let error = print_interface(p, error, &agent.agent_interface);
            let error = set::fold(
                &mut |x: &SiteType<String, String, String>, error: Errors| {
                    let sx = super::print_handler::string_of_site(p, x);
                    pf(
                        p,
                        "%sUndefined site:%s",
                        &mut [Arg::s(get_prefix(p)), Arg::s(sx.as_str())],
                    );
                    nl(p);
                    error
                },
                s,
                error,
            );
            let error = map::fold(
                &mut |s: &CSiteName, _, error: Errors| {
                    let ss = s.to_string();
                    pf(
                        p,
                        "%sdead site type %s",
                        &mut [Arg::s(get_prefix(p)), Arg::s(ss.as_str())],
                    );
                    nl(p);
                    error
                },
                l,
                error,
            );
            map::fold(
                &mut |s: &CSiteName, _, error: Errors| {
                    let ss = s.to_string();
                    pf(
                        p,
                        "%sdead site type %s",
                        &mut [Arg::s(get_prefix(p)), Arg::s(ss.as_str())],
                    );
                    nl(p);
                    error
                },
                l2,
                error,
            )
        }
        cc::Agent::Agent(agent) => {
            let p = &agent_prefix(p, agent.agent_name);
            print_interface(p, error, &agent.agent_interface)
        }
        cc::Agent::Ghost => {
            pf(p, "%sGhost", &mut [Arg::s(get_prefix(p))]);
            nl(p);
            error
        }
    }
}

/// `print_diffagent parameters error handler agent`
pub fn print_diffagent(
    p: &Parameters,
    error: Errors,
    _handler: &KappaHandler,
    agent: &ProperAgent<cc::Interface<Interval<CState>>>,
) -> Errors {
    let p = &agent_prefix(p, agent.agent_name);
    print_interface(p, error, &agent.agent_interface)
}

/// `print_mixture parameters error handler mixture`
pub fn print_mixture(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    mixture: &cc::Mixture,
) -> Errors {
    pf(p, "%s", &mut [Arg::s(get_prefix(p))]);
    nl(p);
    let error = ok(QS::print(
        &update_prefix(p, "agent_id_"),
        error,
        &mut |p: &Parameters, error: Errors, a: cc::Agent| {
            let _ = print_agent(p, error.clone(), handler, &a);
            Ok(error)
        },
        &mixture.views,
    ));
    let error = ok(QS::print(
        &update_prefix(p, "bonds:agent_id_"),
        error,
        &mut |p: &Parameters, error: Errors, a: ck::SiteMap<SiteAddress>| {
            Ok(map::fold(
                &mut |k: &CSiteName, a: &SiteAddress, error: Errors| {
                    let (sk, si, ss) =
                        (k.to_string(), a.agent_index.to_string(), a.site.to_string());
                    pf(
                        p,
                        "%ssite_type_%s->agent_id_%s.site_type_%s",
                        &mut [
                            Arg::s(get_prefix(p)),
                            Arg::s(sk.as_str()),
                            Arg::s(si.as_str()),
                            Arg::s(ss.as_str()),
                        ],
                    );
                    nl(p);
                    error
                },
                &a,
                error,
            ))
        },
        &mixture.bonds,
    ));
    for (i, j) in &mixture.plus {
        pf(p, "%i+%i", &mut [Arg::I(*i), Arg::I(*j)]);
    }
    for (i, j) in &mixture.dot {
        pf(p, "%i.%i", &mut [Arg::I(*i), Arg::I(*j)]);
    }
    error
}

/// `print_diffview parameters error handler diff`
pub fn print_diffview(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    diff: &cc::DiffViews,
) -> Errors {
    pf(p, "%s", &mut [Arg::s(get_prefix(p))]);
    nl(p);
    ok(QS::print(
        &update_prefix(p, "agent_id_"),
        error,
        &mut |p: &Parameters, error: Errors, a: ProperAgent<cc::Interface<Interval<CState>>>| {
            let _ = print_diffagent(p, error.clone(), handler, &a);
            Ok(error)
        },
        diff,
    ))
}

/// `print_short_alg parameters error handler alg`
pub fn print_short_alg<M>(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    alg: &AlgExpr<M, String>,
) -> Errors {
    let sy = get_symbols(p);
    let open = sy.agent_open;
    let close = sy.agent_close;
    let bin = |sep: &str, a1: &AlgExpr<M, String>, a2: &AlgExpr<M, String>, error: Errors| {
        pf(p, "%s", &mut [Arg::s(open)]);
        let error = print_short_alg(p, error, handler, a1);
        pf(p, "%s", &mut [Arg::s(sep)]);
        let error = print_short_alg(p, error, handler, a2);
        pf(p, "%s", &mut [Arg::s(close)]);
        error
    };
    let un = |name: &str, a1: &AlgExpr<M, String>, error: Errors| {
        pf(p, "%s%s%s", &mut [Arg::s(open), Arg::s(name), Arg::s(open)]);
        let error = print_short_alg(p, error, handler, a1);
        pf(p, "%s%s", &mut [Arg::s(close), Arg::s(close)]);
        error
    };
    match alg {
        AlgExpr::BinAlgOp(BinAlgOp::Mult, a1, a2) => bin("*", &a1.0, &a2.0, error),
        AlgExpr::BinAlgOp(BinAlgOp::Sum, a1, a2) => bin(sy.agent_sep_plus.0, &a1.0, &a2.0, error),
        AlgExpr::BinAlgOp(BinAlgOp::Div, a1, a2) => bin("/", &a1.0, &a2.0, error),
        AlgExpr::BinAlgOp(BinAlgOp::Minus, a1, a2) => bin("-", &a1.0, &a2.0, error),
        AlgExpr::BinAlgOp(BinAlgOp::Pow, a1, a2) => bin("**", &a1.0, &a2.0, error),
        AlgExpr::BinAlgOp(BinAlgOp::Modulo, a1, a2) => bin("mod", &a1.0, &a2.0, error),
        AlgExpr::UnAlgOp(UnAlgOp::Log, a1) => un("log", &a1.0, error),
        AlgExpr::UnAlgOp(UnAlgOp::Sqrt, a1) => un("sqrt", &a1.0, error),
        AlgExpr::UnAlgOp(UnAlgOp::Exp, a1) => un("exp", &a1.0, error),
        AlgExpr::UnAlgOp(UnAlgOp::Sinus, a1) => un("sin", &a1.0, error),
        AlgExpr::UnAlgOp(UnAlgOp::Cosinus, a1) => un("cos", &a1.0, error),
        AlgExpr::UnAlgOp(UnAlgOp::Tan, a1) => un("tan", &a1.0, error),
        AlgExpr::StateAlgOp(StateAlgOp::TimeVar) => {
            pf(p, "#TIME#", &mut []);
            error
        }
        AlgExpr::StateAlgOp(StateAlgOp::EventVar) => {
            pf(p, "#EVENT#", &mut []);
            error
        }
        AlgExpr::AlgVar(s) => {
            pf(p, "(OBS(%s))", &mut [Arg::s(s.as_str())]);
            error
        }
        AlgExpr::Const(Nbr::F(f)) => {
            pf(p, "%f ", &mut [Arg::F(*f)]);
            error
        }
        AlgExpr::Const(Nbr::I(i)) => {
            pf(p, "%d ", &mut [Arg::I(*i)]);
            error
        }
        AlgExpr::UnAlgOp(UnAlgOp::UMinus | UnAlgOp::Int, _)
        | AlgExpr::BinAlgOp(BinAlgOp::Max | BinAlgOp::Min, _, _)
        | AlgExpr::StateAlgOp(
            StateAlgOp::NullEventVar
            | StateAlgOp::TmaxVar
            | StateAlgOp::EmaxVar
            | StateAlgOp::CpuTime,
        )
        | AlgExpr::Const(Nbr::I64(_))
        | AlgExpr::DiffToken(..)
        | AlgExpr::DiffKappaInstance(..)
        | AlgExpr::If(..)
        | AlgExpr::TokenId(_)
        | AlgExpr::KappaInstance(_) => error,
    }
}

/// `print_var parameters error handler var`
pub fn print_var(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    var: &cc::EnrichedVariable,
) -> Errors {
    let s = &var.e_id.0;
    if !s.is_empty() {
        pf(p, "%s: ", &mut [Arg::s(s.as_str())]);
    }
    print_short_alg(p, error, handler, &var.c_variable)
}

/// `print_variables parameters error handler var`
pub fn print_variables(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    var: &ck::NearlyInf<cc::EnrichedVariable>,
) -> Errors {
    ok(NI::print(
        p,
        error,
        &mut |p: &Parameters, error: Errors, var: cc::EnrichedVariable| {
            pf(p, "%s", &mut [Arg::s(get_prefix(p))]);
            let error = print_var(p, error, handler, &var);
            nl(p);
            Ok(error)
        },
        var,
    ))
}

/// `print_signatures`
pub fn print_signatures(
    _p: &Parameters,
    error: Errors,
    _handler: &KappaHandler,
    _s: &ck::NearlyInf<cc::AgentSig>,
) -> Errors {
    error
}

/// `print_default_counters parameters error handler map`
pub fn print_default_counters(
    p: &Parameters,
    error: Errors,
    _handler: &KappaHandler,
    m: &kappa_ds::map::Map<(CAgentName, CSiteName), Option<CState>>,
) -> Errors {
    if m.is_empty() {
        return error;
    }
    pf(p, "%s:", &mut [Arg::s(get_prefix(p))]);
    nl(p);
    map::iter(
        &mut |(a, s): &(CAgentName, CSiteName), state_opt: &Option<CState>| {
            let (sa, ss) = (a.to_string(), s.to_string());
            let st = match state_opt {
                None => String::new(),
                Some(a) => format!("->{a}"),
            };
            pf(
                p,
                "%s: %s.%s %s",
                &mut [
                    Arg::s(get_prefix(p)),
                    Arg::s(sa.as_str()),
                    Arg::s(ss.as_str()),
                    Arg::s(st.as_str()),
                ],
            );
            nl(p);
        },
        m,
    );
    error
}

fn addr_args(a: &SiteAddress) -> (String, String, String) {
    (
        a.agent_index.to_string(),
        a.agent_type.to_string(),
        a.site.to_string(),
    )
}

/// `print_bond parameters relation (add1, add2)`
fn print_bond(p: &Parameters, relation: &str, (add1, add2): &(SiteAddress, SiteAddress)) {
    let (a1, b1, c1) = addr_args(add1);
    let (a2, b2, c2) = addr_args(add2);
    pf(
        p,
        "%s(agent_id_%s,agent_type_%s)@@site_type_%s%s(agent_id_%s,agent_type_%s)@@site_type_%s",
        &mut [
            Arg::s(get_prefix(p)),
            Arg::s(a1.as_str()),
            Arg::s(b1.as_str()),
            Arg::s(c1.as_str()),
            Arg::s(relation),
            Arg::s(a2.as_str()),
            Arg::s(b2.as_str()),
            Arg::s(c2.as_str()),
        ],
    );
    nl(p);
}

/// `print_half_bond parameters _relation (add1, _)`
fn print_half_bond(p: &Parameters, add1: &SiteAddress) {
    let (a1, b1, c1) = addr_args(add1);
    pf(
        p,
        "%s(agent_id_%s,agent_type_%s)@@site_type_%s",
        &mut [
            Arg::s(get_prefix(p)),
            Arg::s(a1.as_str()),
            Arg::s(b1.as_str()),
            Arg::s(c1.as_str()),
        ],
    );
    nl(p);
}

/// `print_remove parameters (index, agent, list)`
fn print_remove(
    p: &Parameters,
    (index, agent, list): &(CAgentId, ProperAgent<cc::Interface<()>>, Vec<CSiteName>),
) {
    let (si, sa) = (index.to_string(), agent.agent_name.to_string());
    pf(
        p,
        "%s(agent_id_%s,agent_type_%s)",
        &mut [
            Arg::s(get_prefix(p)),
            Arg::s(si.as_str()),
            Arg::s(sa.as_str()),
        ],
    );
    nl(p);
    let pdoc = update_prefix(p, "documented_site:");
    map::iter(
        &mut |site: &CSiteName, _| {
            let ss = site.to_string();
            pf(
                &pdoc,
                "%s(agent_id_%s,agent_type_%s)@@site_type_%s",
                &mut [
                    Arg::s(get_prefix(&pdoc)),
                    Arg::s(si.as_str()),
                    Arg::s(sa.as_str()),
                    Arg::s(ss.as_str()),
                ],
            );
            nl(p);
        },
        &agent.agent_interface,
    );
    let p = &update_prefix(p, "undocumented_site:");
    for site in list {
        let ss = site.to_string();
        pf(
            p,
            "%s(agent_id_%s,agent_type_%s)@@site_type_%s",
            &mut [
                Arg::s(get_prefix(p)),
                Arg::s(si.as_str()),
                Arg::s(sa.as_str()),
                Arg::s(ss.as_str()),
            ],
        );
        nl(p);
    }
}

/// `print_created_agent parameters (index, agent_name)`
fn print_created_agent(p: &Parameters, (index, agent_name): &(CAgentId, CAgentName)) {
    let (si, sa) = (index.to_string(), agent_name.to_string());
    pf(
        p,
        "%s(agent_id_%s,agent_type_%s)",
        &mut [
            Arg::s(get_prefix(p)),
            Arg::s(si.as_str()),
            Arg::s(sa.as_str()),
        ],
    );
    nl(p);
}

fn bound(_p: &Parameters, x: Option<CState>, none: &str) -> String {
    match x {
        None => none.to_string(),
        Some(i) => i.to_string(),
    }
}

/// `print_translate_counters parameters (site_address, action)`
fn print_translate_counters(p: &Parameters, (sa, action): &(SiteAddress, CounterAction)) {
    let sy = get_symbols(p);
    let (a, b, c) = addr_args(sa);
    let pre = &action.precondition;
    let post = &action.postcondition;
    let open_min = |i: &Interval<CState>| {
        if i.min.is_none() {
            sy.open_int_interval_exclusive
        } else {
            sy.open_int_interval_inclusive
        }
    };
    let close_max = |i: &Interval<CState>| {
        if i.max.is_none() {
            sy.open_int_interval_inclusive
        } else {
            sy.open_int_interval_exclusive
        }
    };
    let (pre_min, pre_max) = (
        bound(p, pre.min, sy.minus_infinity),
        bound(p, pre.max, sy.plus_infinity),
    );
    let (post_min, post_max) = (
        bound(p, post.min, sy.minus_infinity),
        bound(p, post.max, sy.plus_infinity),
    );
    let inc = if action.increment == 0 {
        "-".to_string()
    } else if action.increment > 0 {
        format!("{}{}", sy.counterdeltaplus_symbol, action.increment)
    } else {
        format!("{}{}", sy.counterdeltaminus_symbol, -action.increment)
    };
    pf(
        p,
        "%s(agent_id_%s,agent_type_%s,site_%s):(%s%s%s%s%s/%s%s%s%s%s,%s)",
        &mut [
            Arg::s(get_prefix(p)),
            Arg::s(a.as_str()),
            Arg::s(b.as_str()),
            Arg::s(c.as_str()),
            Arg::s(open_min(pre)),
            Arg::s(pre_min.as_str()),
            Arg::s(sy.int_interval_separator),
            Arg::s(pre_max.as_str()),
            Arg::s(close_max(pre)),
            Arg::s(open_min(post)),
            Arg::s(post_min.as_str()),
            Arg::s(sy.int_interval_separator),
            Arg::s(post_max.as_str()),
            Arg::s(close_max(post)),
            Arg::s(inc.as_str()),
        ],
    );
    nl(p);
}

/// `print_removed_counters parameters (site_address, condition)`
fn print_removed_counters(p: &Parameters, (sa, condition): &(SiteAddress, Interval<CState>)) {
    let sy = get_symbols(p);
    let (a, b, c) = addr_args(sa);
    let open = if condition.min.is_none() {
        sy.open_int_interval_exclusive
    } else {
        sy.open_int_interval_inclusive
    };
    let min = bound(p, condition.min, sy.minus_infinity);
    // a missing upper bound is plus infinity (UB-102: upstream printed minus
    // infinity)
    let max = bound(p, condition.max, sy.plus_infinity);
    let close = if condition.max.is_none() {
        sy.open_int_interval_inclusive
    } else {
        sy.open_int_interval_exclusive
    };
    pf(
        p,
        "%s(agent_id_%s,agent_type_%s,site_%s):(%s%s%s%s%s)--",
        &mut [
            Arg::s(get_prefix(p)),
            Arg::s(a.as_str()),
            Arg::s(b.as_str()),
            Arg::s(c.as_str()),
            Arg::s(open),
            Arg::s(min.as_str()),
            Arg::s(sy.int_interval_separator),
            Arg::s(max.as_str()),
            Arg::s(close),
        ],
    );
    nl(p);
}

/// `print_new_counters parameters (site_address, state)`
fn print_new_counters(p: &Parameters, (sa, state): &(SiteAddress, CState)) {
    let (a, b, c) = addr_args(sa);
    let st = state.to_string();
    pf(
        p,
        "%s(agent_id_%s,agent_type_%s,site_%s):(%s)++",
        &mut [
            Arg::s(get_prefix(p)),
            Arg::s(a.as_str()),
            Arg::s(b.as_str()),
            Arg::s(c.as_str()),
            Arg::s(st.as_str()),
        ],
    );
    nl(p);
}

/// `print_actions parameters error handler actions`
pub fn print_actions(
    p: &Parameters,
    error: Errors,
    _handler: &KappaHandler,
    actions: &Actions,
) -> Errors {
    let pu = update_prefix(p, "unbinding:");
    for b in actions.release.iter().rev() {
        print_bond(&pu, "....", b);
    }
    let ph = update_prefix(p, "1/2unbinding:");
    for (a, _) in actions.half_break.iter().rev() {
        print_half_bond(&ph, a);
    }
    let pr = update_prefix(p, "deletion:");
    for r in actions.remove.iter().rev() {
        print_remove(&pr, r);
    }
    let pc = update_prefix(p, "creation:");
    for c in actions.creation.iter().rev() {
        print_created_agent(&pc, c);
    }
    let pb = update_prefix(p, "binding:");
    for b in actions.bind.iter().rev() {
        print_bond(&pb, "----", b);
    }
    let pt = update_prefix(p, "counters:");
    for t in actions.translate_counters.iter().rev() {
        print_translate_counters(&pt, t);
    }
    for t in actions.removed_counters.iter().rev() {
        print_removed_counters(&pt, t);
    }
    for t in actions.new_counters.iter().rev() {
        print_new_counters(&pt, t);
    }
    error
}

/// `print_rule parameters error handler rule`
pub fn print_rule(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule: &cc::EnrichedRule,
) -> Errors {
    let r = &rule.e_rule_c_rule;
    let error = print_mixture(&update_prefix(p, "lhs:"), error, handler, &r.rule_lhs);
    let error = print_mixture(&update_prefix(p, "rhs:"), error, handler, &r.rule_rhs);
    let error = print_diffview(&update_prefix(p, "direct:"), error, handler, &r.diff_direct);
    let error = print_diffview(
        &update_prefix(p, "reverse:"),
        error,
        handler,
        &r.diff_reverse,
    );
    print_actions(&update_prefix(p, "actions:"), error, handler, &r.actions)
}

/// `print_rules parameters error handler rules`
pub fn print_rules(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rules: &ck::NearlyInf<cc::EnrichedRule>,
) -> Errors {
    ok(NI::print(
        p,
        error,
        &mut |p: &Parameters, error: Errors, rule: cc::EnrichedRule| {
            Ok(print_rule(p, error, handler, &rule))
        },
        rules,
    ))
}

/// `print_init parameters error handler init`
pub fn print_init(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    init: &cc::EnrichedInit,
) -> Errors {
    print_mixture(
        &update_prefix(p, "mixture:"),
        error,
        handler,
        &init.e_init_c_mixture,
    )
}

/// `print_inits parameters error handler init`
pub fn print_inits(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    init: &ck::NearlyInf<cc::EnrichedInit>,
) -> Errors {
    ok(NI::print(
        p,
        error,
        &mut |p: &Parameters, error: Errors, init: cc::EnrichedInit| {
            Ok(print_init(p, error, handler, &init))
        },
        init,
    ))
}

/// `print_agent_annotation parameters error handler`
pub fn print_agent_annotation(p: &Parameters, error: Errors, handler: &KappaHandler) -> Errors {
    ok(NI::iter(
        p,
        error,
        &mut |p: &Parameters,
              error: Errors,
              agent_name: i64,
              (agent_string, locations): (
            String,
            kappa_params::plist::PList<kappa_ds::loc::Loc>,
        )| {
            pf(
                p,
                "%s%i:%s:",
                &mut [
                    Arg::s(get_prefix(p)),
                    Arg::I(agent_name),
                    Arg::s(agent_string.as_str()),
                ],
            );
            nl(p);
            for position in locations.iter() {
                let s = position.to_ocaml_string();
                pf(
                    p,
                    "%s       %s",
                    &mut [Arg::s(get_prefix(p)), Arg::s(s.as_str())],
                );
                nl(p);
            }
            Ok(error)
        },
        &handler.agents_annotation,
    ))
}

/// `print_compil parameters error handler compil`
pub fn print_compil(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &cc::Compil,
) -> Errors {
    pf(p, "%s", &mut [Arg::s(get_prefix(p))]);
    let error = print_variables(
        &update_prefix(p, "variables:"),
        error,
        handler,
        &compil.variables,
    );
    let error = print_signatures(
        &update_prefix(p, "signature:"),
        error,
        handler,
        &compil.signatures,
    );
    let error = print_agent_annotation(&update_prefix(p, "agent definition:"), error, handler);
    let error = print_default_counters(
        &update_prefix(p, "default_counters:"),
        error,
        handler,
        &compil.counter_default,
    );
    let error = print_rules(&update_prefix(p, "rules:"), error, handler, &compil.rules);
    // observables and perturbations are not printed
    print_inits(
        &update_prefix(p, "initial_states:"),
        error,
        handler,
        &compil.init,
    )
}
