//! Port of numerical_domains/counters_domain_type.ml: the comparison
//! operators of counter tests (the static information types and their
//! printers come with the counters domain, Phase 8c2).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComparisonOp {
    Lteq,
    Lt,
    Gt,
    Gteq,
    Eq,
}

pub fn string_of_op(op: ComparisonOp) -> &'static str {
    match op {
        ComparisonOp::Lteq => "<=",
        ComparisonOp::Lt => "<",
        ComparisonOp::Gt => ">",
        ComparisonOp::Gteq => ">=",
        ComparisonOp::Eq => "=",
    }
}

use crate::occu1::{string_of_trans, Trans};
use kappa_kasa::frontend::cckappa_sig::KappaHandler;
use kappa_kasa::frontend::ckappa_sig::{
    AgentSiteSet, AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif as AgentSiteQuick, AgentSiteStorage,
    NearlyInf, QuickNearlyInf, SiteSet, SiteType,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_logging::loggers::{fprintf, print_newline};
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_logger, get_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use ocaml_compat::format::Arg;

const FILE: &str = "core/KaSa_rep/abstract_domains/numerical_domains/counters_domain_type.ml";

pub fn string_of_var(x: &Trans) -> String {
    string_of_trans(x)
}

/// `restriction`
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Restriction {
    pub tests: Vec<(Trans, ComparisonOp, i64)>,
    pub invertible_assignments: Vec<(Trans, i64)>,
    pub non_invertible_assignments: Vec<(Trans, i64)>,
}

/// `empty_restriction`
pub fn empty_restriction() -> Restriction {
    Restriction::default()
}

/// `Agent_type_site_quick_nearly_Inf_Int_Int_storage_Imperatif_Imperatif.t`
pub type AgentSiteQuickStorage<A> = <AgentSiteQuick as Storage>::T<A>;

/// `static`
#[derive(Debug, Clone)]
pub struct Static {
    pub counters: AgentSiteSet,
    /// per agent type, per counter: the sites of the pack
    pub packs: NearlyInf<NearlyInf<SiteSet>>,
    pub backward_pointers: AgentSiteStorage<SiteSet>,
    /// per rule, per agent id, per counter
    pub rule_restrictions: QuickNearlyInf<NearlyInf<QuickNearlyInf<Restriction>>>,
    pub rule_creation: QuickNearlyInf<AgentSiteQuickStorage<Vec<Vec<(Trans, i64)>>>>,
}

fn log(parameters: &Parameters, fmt: &str, args: &mut [Arg<'_>]) {
    fprintf(get_logger(parameters), fmt, args)
}

fn nl(parameters: &Parameters) {
    print_newline(get_logger(parameters))
}

pub fn print_packs(parameters: &Parameters, handler: &KappaHandler, error: Errors, packs: &NearlyInf<NearlyInf<SiteSet>>) -> Errors {
    log(parameters, "%sPacks (counters)", &mut [Arg::s(get_prefix(parameters))]);
    nl(parameters);
    let error = ok(NearlyInfImperatif::iter(
        parameters,
        error,
        &mut |parameters, error, agent, a: NearlyInf<SiteSet>| {
            let (error, agent_string) = handler::translate_agent(parameters, error, handler, agent);
            NearlyInfImperatif::iter(
                parameters,
                error,
                &mut |parameters, error, counter, s: SiteSet| {
                    let (error, counter_string) = match handler::translate_site(parameters, error, handler, agent, counter) {
                        (error, SiteType::Counter(s)) => (error, s),
                        (error, _) => warn(parameters, error, (FILE, 65), "", Exn::Exit, "??".to_string()),
                    };
                    nl(parameters);
                    log(
                        parameters,
                        "%s  %s.%s",
                        &mut [Arg::s(get_prefix(parameters)), Arg::s(&agent_string), Arg::s(&counter_string)],
                    );
                    nl(parameters);
                    log(parameters, "%s    ", &mut [Arg::s(get_prefix(parameters))]);
                    let mut error = error;
                    for site in kappa_toolset::map_wrapper::set::elements(&s).iter() {
                        let (e, site_string) = match handler::translate_site(parameters, error, handler, agent, *site) {
                            (e, SiteType::Internal(s) | SiteType::Binding(s) | SiteType::Counter(s)) => (e, s),
                        };
                        error = e;
                        log(parameters, "%s,", &mut [Arg::s(&site_string)]);
                    }
                    Ok(error)
                },
                &a,
            )
        },
        packs,
    ));
    nl(parameters);
    error
}

pub fn print_restriction(parameters: &Parameters, _handler: &KappaHandler, error: Errors, restriction: &Restriction) -> Errors {
    if !restriction.tests.is_empty() {
        log(parameters, "%s        test: ", &mut [Arg::s(get_prefix(parameters))]);
        for (var, op, int) in &restriction.tests {
            log(
                parameters,
                "%s%s%i,",
                &mut [Arg::s(&string_of_var(var)), Arg::s(string_of_op(*op)), Arg::I(*int)],
            );
        }
        nl(parameters);
    }
    if !restriction.invertible_assignments.is_empty() {
        log(parameters, "%s        inversible_assignemets: ", &mut [Arg::s(get_prefix(parameters))]);
        for (var, int) in &restriction.invertible_assignments {
            let int = *int;
            if int != 0 {
                let sign = if int > 0 { "+=" } else { "-=" };
                let v = if int > 0 { int } else { ocaml_compat::int63::neg(int) };
                log(parameters, "%s%s%i,", &mut [Arg::s(&string_of_var(var)), Arg::s(sign), Arg::I(v)]);
            }
        }
        nl(parameters);
    }
    if !restriction.non_invertible_assignments.is_empty() {
        log(parameters, "%s        non_inversible_assignemets: ", &mut [Arg::s(get_prefix(parameters))]);
        for (var, int) in &restriction.non_invertible_assignments {
            log(parameters, "%s:=%i,", &mut [Arg::s(&string_of_var(var)), Arg::I(*int)]);
        }
        nl(parameters);
    }
    error
}

pub fn print_agent_restriction(
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    agent_restriction: &QuickNearlyInf<Restriction>,
) -> Errors {
    ok(QuickNearlyInfImperatif::iter(
        parameters,
        error,
        &mut |parameters, error, site_id, restriction: Restriction| {
            log(parameters, "%s       Pack %i", &mut [Arg::s(get_prefix(parameters)), Arg::I(site_id)]);
            nl(parameters);
            Ok(print_restriction(parameters, handler, error, &restriction))
        },
        agent_restriction,
    ))
}

pub fn print_rule_restriction(
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    rule_restriction: &NearlyInf<QuickNearlyInf<Restriction>>,
) -> Errors {
    ok(NearlyInfImperatif::iter(
        parameters,
        error,
        &mut |parameters, error, agent_id, agent_restriction: QuickNearlyInf<Restriction>| {
            log(parameters, "%s    Agent %i", &mut [Arg::s(get_prefix(parameters)), Arg::I(agent_id)]);
            nl(parameters);
            Ok(print_agent_restriction(parameters, handler, error, &agent_restriction))
        },
        rule_restriction,
    ))
}

pub fn print_restrictions(
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    restrictions: &QuickNearlyInf<NearlyInf<QuickNearlyInf<Restriction>>>,
) -> Errors {
    log(parameters, "%srule restrictions (counters)", &mut [Arg::s(get_prefix(parameters))]);
    nl(parameters);
    ok(QuickNearlyInfImperatif::iter(
        parameters,
        error,
        &mut |parameters, error, rule_id, rule_restriction: NearlyInf<QuickNearlyInf<Restriction>>| {
            log(parameters, "%s Rule %i", &mut [Arg::s(get_prefix(parameters)), Arg::I(rule_id)]);
            nl(parameters);
            Ok(print_rule_restriction(parameters, handler, error, &rule_restriction))
        },
        restrictions,
    ))
}

pub fn print_creations(
    parameters: &Parameters,
    _handler: &KappaHandler,
    error: Errors,
    creations: &QuickNearlyInf<AgentSiteQuickStorage<Vec<Vec<(Trans, i64)>>>>,
) -> Errors {
    log(parameters, "%srule creations (counters)", &mut [Arg::s(get_prefix(parameters))]);
    nl(parameters);
    ok(QuickNearlyInfImperatif::iter(
        parameters,
        error,
        &mut |parameters, error, rule_id, rule_creation: AgentSiteQuickStorage<Vec<Vec<(Trans, i64)>>>| {
            log(parameters, "%s Rule %i", &mut [Arg::s(get_prefix(parameters)), Arg::I(rule_id)]);
            nl(parameters);
            AgentSiteQuick::iter(
                parameters,
                error,
                &mut |parameters, error, (agent_type, counter), creation: Vec<Vec<(Trans, i64)>>| {
                    log(
                        parameters,
                        "%s    Agent_type %i Counter %i ",
                        &mut [Arg::s(get_prefix(parameters)), Arg::I(agent_type), Arg::I(counter)],
                    );
                    nl(parameters);
                    for list in &creation {
                        log(parameters, "%s        ", &mut [Arg::s(get_prefix(parameters))]);
                        for (site, state) in list {
                            log(parameters, "%s:=%i,", &mut [Arg::s(&string_of_trans(site)), Arg::I(*state)]);
                        }
                        nl(parameters);
                    }
                    Ok(error)
                },
                &rule_creation,
            )
        },
        creations,
    ))
}

pub fn print(parameters: &Parameters, handler: &KappaHandler, error: Errors, static_: &Static) -> Errors {
    let error = print_packs(parameters, handler, error, &static_.packs);
    let error = print_restrictions(parameters, handler, error, &static_.rule_restrictions);
    print_creations(parameters, handler, error, &static_.rule_creation)
}
