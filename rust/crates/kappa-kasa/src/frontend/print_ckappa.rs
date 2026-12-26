//! Port of core/KaSa_rep/frontend/print_ckappa.ml (`Print_ckappa`): the
//! ckappa printers (on the logger of the parameters).

use super::ckappa_sig::{
    self as ck, string_of_agent_id, string_of_c_link_value, BindingState, Interface, Mixture,
};
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, formatter_of_logger, print_binding_type};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::{get_link_mode, get_logger, get_symbols};
use kappa_params::remanent_parameters_sig::{LinkMode, Parameters};
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_toolset::misc_sa::print_comma;
use ocaml_compat::format::Arg;

/// `local_trace`
pub const LOCAL_TRACE: bool = false;

fn out(parameter: &Parameters, s: &'static str) {
    loggers::fprintf(get_logger(parameter), s, &mut []);
}

/// `print_agent_name`
pub fn print_agent_name(parameter: &Parameters, error: Errors, agent_name: &str) -> Errors {
    lfprintf!(get_logger(parameter), "%s", agent_name);
    error
}

/// `print_site_name`
pub fn print_site_name(parameter: &Parameters, error: Errors, site_name: &str) -> Errors {
    lfprintf!(get_logger(parameter), "%s", site_name);
    error
}

/// `print_internal_state`
pub fn print_internal_state(parameter: &Parameters, error: Errors, internal_state: &str) -> Errors {
    lfprintf!(get_logger(parameter), "%s", internal_state);
    error
}

/// `print_binding_state`
pub fn print_binding_state(
    parameter: &Parameters,
    error: Errors,
    binding_state: &BindingState,
) -> Errors {
    match binding_state {
        BindingState::Free => error,
        BindingState::LnkType(agent_name, site_name) => {
            let sym = get_symbols(parameter).btype_sep;
            print_binding_type(get_logger(parameter), Some(sym), agent_name, site_name);
            error
        }
    }
}

/// `Public_data.string_of_binding_type`
fn string_of_binding_type(binding_type_symbol: &str, agent_name: &str, site_name: &str) -> String {
    format!("{site_name}{binding_type_symbol}{agent_name}")
}

/// `print_link_state`
pub fn print_link_state(parameter: &Parameters, error: Errors, link: &ck::Link) -> Errors {
    let sy = get_symbols(parameter);
    let logger = get_logger(parameter);
    match link {
        ck::Link::LnkValue(agent_index, agent_name, site_name, link_index, _) => {
            match get_link_mode(parameter) {
                LinkMode::BoundIndices => {
                    let l = string_of_c_link_value(*link_index);
                    lfprintf!(
                        logger,
                        "%s%s%s%s",
                        sy.open_binding_state,
                        sy.bound,
                        l.as_str(),
                        sy.close_binding_state
                    );
                    error
                }
                LinkMode::SiteAddress => {
                    let i = string_of_agent_id(*agent_index);
                    lfprintf!(
                        logger,
                        "%s%s(%s,%s)%s%s",
                        sy.open_binding_state,
                        sy.bound,
                        agent_name.as_str(),
                        i.as_str(),
                        sy.at,
                        site_name.as_str()
                    );
                    error
                }
                LinkMode::BoundType => {
                    let s = string_of_binding_type(sy.btype_sep, agent_name, site_name);
                    lfprintf!(
                        logger,
                        "%s%s%s%s",
                        sy.open_binding_state,
                        sy.bound,
                        s.as_str(),
                        sy.close_binding_state
                    );
                    error
                }
            }
        }
        ck::Link::Free => {
            lfprintf!(
                logger,
                "%s%s%s",
                sy.open_binding_state,
                sy.free,
                sy.close_binding_state
            );
            error
        }
        ck::Link::LnkAny(_) => {
            lfprintf!(
                logger,
                "%s%s%s",
                sy.open_binding_state,
                sy.link_to_any,
                sy.close_binding_state
            );
            error
        }
        ck::Link::LnkMissing => error,
        ck::Link::LnkSome(_) => {
            lfprintf!(
                logger,
                "%s%s%s",
                sy.open_binding_state,
                sy.link_to_some,
                sy.close_binding_state
            );
            error
        }
        ck::Link::LnkType((agent_name, _), (site_name, _)) => {
            let s = string_of_binding_type(sy.btype_sep, agent_name, site_name);
            lfprintf!(
                logger,
                "%s%s%s%s",
                sy.open_binding_state,
                sy.bound,
                s.as_str(),
                sy.close_binding_state
            );
            error
        }
    }
}

/// `print_port`
pub fn print_port(parameter: &Parameters, error: Errors, port: &ck::Port) -> Errors {
    let sy = get_symbols(parameter);
    let logger = get_logger(parameter);
    lfprintf!(logger, "%s", port.port_name.as_str());
    for x in &port.port_int {
        let s = match x {
            Some(x) => x.as_str(),
            None => "#",
        };
        lfprintf!(
            logger,
            "%s%s%s%s",
            sy.open_internal_state,
            sy.internal_state_symbol,
            s,
            sy.close_internal_state
        );
    }
    print_link_state(parameter, error, &port.port_link)
}

/// `print_counter`
pub fn print_counter(parameter: &Parameters, error: Errors, counter: &ck::Counter) -> Errors {
    let sy = get_symbols(parameter);
    let logger = get_logger(parameter);
    lfprintf!(logger, "%s", counter.counter_name.as_str());
    match &counter.counter_test {
        Some(ck::CounterTest::Ceq(n)) => {
            lfprintf!(
                logger,
                "%s%s%i%s",
                sy.open_counterceq,
                sy.counterceq_symbol,
                Arg::I(*n),
                sy.close_counterceq
            )
        }
        Some(ck::CounterTest::Cgte(n)) => {
            lfprintf!(
                logger,
                "%s%s%i%s",
                sy.open_countercgte,
                sy.countercgte_symbol,
                Arg::I(*n),
                sy.close_countercgte
            )
        }
        Some(ck::CounterTest::Cvar(s)) => {
            lfprintf!(
                logger,
                "%s%s%s%s",
                sy.open_countercvar,
                sy.countercvar_symbol,
                s.as_str(),
                sy.close_countercvar
            )
        }
        Some(ck::CounterTest::Unknown) | None => {}
    }
    match counter.counter_delta {
        Some(0) | None => {}
        Some(n) if n > 0 => {
            lfprintf!(
                logger,
                "%s%s%i%s",
                sy.open_counterdelta,
                sy.counterdeltaplus_symbol,
                Arg::I(n),
                sy.close_counterdelta
            )
        }
        // UB-82: closed with the delta closing symbol (upstream: the `CVAR`
        // one; both are "" in the shipped symbol tables)
        Some(n) => lfprintf!(
            logger,
            "%s%s%i%s",
            sy.open_counterdelta,
            sy.counterdeltaminus_symbol,
            Arg::I(n.wrapping_neg()),
            sy.close_counterdelta
        ),
    }
    error
}

/// `print_interface`
pub fn print_interface(
    parameter: &Parameters,
    error: Errors,
    interface: &Interface<ck::Counter>,
) -> Errors {
    let comma = get_symbols(parameter).site_sep.0;
    let mut error = error;
    let mut bool_ = false;
    let mut x = interface;
    loop {
        match x {
            Interface::EmptyIntf => return error,
            Interface::CounterSep(counter, i) => {
                print_comma(parameter, bool_, comma);
                error = print_counter(parameter, error, counter);
                bool_ = true;
                x = i;
            }
            Interface::PortSep(port, i) => {
                print_comma(parameter, bool_, comma);
                error = print_port(parameter, error, port);
                bool_ = true;
                x = i;
            }
        }
    }
}

/// `print_agent`
pub fn print_agent(parameter: &Parameters, error: Errors, agent: &ck::Agent) -> Errors {
    let sy = get_symbols(parameter);
    lfprintf!(
        get_logger(parameter),
        "%s%s",
        agent.agent_name.as_str(),
        sy.agent_open
    );
    let error = print_interface(parameter, error, &agent.ag_intf);
    lfprintf!(get_logger(parameter), "%s", sy.agent_close);
    error
}

/// `print_mixture`
pub fn print_mixture(parameter: &Parameters, error: Errors, mixture: &Mixture) -> Errors {
    let sy = get_symbols(parameter);
    let logger = get_logger(parameter);
    let mut error = error;
    let mut bool_ = false;
    let mut m = mixture;
    loop {
        match m {
            Mixture::EmptyMix => return error,
            Mixture::Skip(mm) => {
                if sy.show_ghost {
                    print_comma(parameter, bool_, sy.agent_sep_comma.0);
                    lfprintf!(logger, "%s", sy.ghost_agent);
                    bool_ = true;
                }
                m = mm;
            }
            Mixture::Comma(agent, mm) => {
                print_comma(parameter, bool_, sy.agent_sep_comma.0);
                error = print_agent(parameter, error, agent);
                bool_ = true;
                m = mm;
            }
            Mixture::Dot(i, agent, mm) | Mixture::Plus(i, agent, mm) => {
                let sep = if matches!(m, Mixture::Dot(..)) {
                    sy.agent_sep_dot.0
                } else {
                    sy.agent_sep_plus.0
                };
                if bool_ {
                    let i = string_of_agent_id(*i);
                    lfprintf!(logger, "%s%s", sep, i.as_str());
                }
                error = print_agent(parameter, error, agent);
                bool_ = true;
                m = mm;
            }
        }
    }
}

fn open_sym(parameter: &Parameters) {
    lfprintf!(
        get_logger(parameter),
        "%s",
        get_symbols(parameter).agent_open
    );
}

fn close_sym(parameter: &Parameters) {
    lfprintf!(
        get_logger(parameter),
        "%s",
        get_symbols(parameter).agent_close
    );
}

/// prints on the formatter of the logger, if it has one
/// (`Loggers.formatter_of_logger`)
fn on_formatter(parameter: &Parameters, s: &str) {
    if let Some(f) = formatter_of_logger(get_logger(parameter)) {
        f.with(|f| f.print_string(s));
    }
}

/// `print_alg`
pub fn print_alg(parameter: &Parameters, error: Errors, alg: &AlgExpr<Mixture, String>) -> Errors {
    let logger = get_logger(parameter);
    match alg {
        AlgExpr::BinAlgOp(op, a1, a2) => {
            open_sym(parameter);
            let error = print_alg(parameter, error, &a1.0);
            lfprintf!(logger, "%s", op.to_ocaml_string());
            let error = print_alg(parameter, error, &a2.0);
            close_sym(parameter);
            error
        }
        AlgExpr::UnAlgOp(op, a) => {
            open_sym(parameter);
            lfprintf!(logger, "%s", op.to_ocaml_string());
            let error = print_alg(parameter, error, &a.0);
            close_sym(parameter);
            error
        }
        AlgExpr::StateAlgOp(op) => {
            lfprintf!(logger, "%s", op.to_ocaml_string());
            error
        }
        AlgExpr::AlgVar(s) | AlgExpr::TokenId(s) => {
            lfprintf!(logger, "%s", s.as_str());
            error
        }
        AlgExpr::KappaInstance(mixture) => print_mixture(parameter, error, mixture),
        AlgExpr::Const(t) => {
            let s = t.to_ocaml_string();
            lfprintf!(logger, "%s", s.as_str());
            error
        }
        AlgExpr::DiffToken(expr, token) => {
            out(parameter, "d");
            let error = print_alg(parameter, error, &expr.0);
            lfprintf!(logger, "/d%s", token.as_str());
            error
        }
        AlgExpr::DiffKappaInstance(expr, pattern) => {
            out(parameter, "d");
            let error = print_alg(parameter, error, &expr.0);
            out(parameter, "/d");
            print_mixture(parameter, error, pattern)
        }
        AlgExpr::If(cond, yes, no) => {
            open_sym(parameter);
            let error = print_bool(parameter, error, &cond.0);
            out(parameter, "[?]");
            let error = print_alg(parameter, error, &yes.0);
            out(parameter, "[:]");
            let error = print_alg(parameter, error, &no.0);
            close_sym(parameter);
            error
        }
    }
}

/// `print_bool`
pub fn print_bool(parameter: &Parameters, error: Errors, b: &BoolExpr<Mixture, String>) -> Errors {
    match b {
        BoolExpr::True => {
            out(parameter, "[true]");
            error
        }
        BoolExpr::False => {
            out(parameter, "[false]");
            error
        }
        BoolExpr::CompareOp(op, a1, a2) => {
            open_sym(parameter);
            let error = print_alg(parameter, error, &a1.0);
            on_formatter(parameter, op.to_ocaml_string());
            let error = print_alg(parameter, error, &a2.0);
            close_sym(parameter);
            error
        }
        BoolExpr::BinBoolOp(op, b1, b2) => {
            open_sym(parameter);
            let error = print_bool(parameter, error, &b1.0);
            on_formatter(parameter, op.to_ocaml_string());
            let error = print_bool(parameter, error, &b2.0);
            close_sym(parameter);
            error
        }
        BoolExpr::UnBoolOp(op, b1) => {
            on_formatter(parameter, op.to_ocaml_string());
            open_sym(parameter);
            let error = print_bool(parameter, error, &b1.0);
            close_sym(parameter);
            error
        }
    }
}

/// `print_rule`
pub fn print_rule(parameter: &Parameters, error: Errors, rule: &ck::Rule<Mixture>) -> Errors {
    let error = print_mixture(parameter, error, &rule.lhs);
    lfprintf!(
        get_logger(parameter),
        "%s",
        get_symbols(parameter).uni_arrow
    );
    print_mixture(parameter, error, &rule.rhs)
}
