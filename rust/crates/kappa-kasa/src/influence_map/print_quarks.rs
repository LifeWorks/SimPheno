//! Port of core/KaSa_rep/influence_map/print_quarks.ml (`Print_quarks`):
//! the text dump of the quarks, the text dump of the wake-up / inhibition
//! maps, and the influence map as a graph (DOT, HTML, DIM, GEPHI).

use crate::frontend::cckappa_sig::{Compil, KappaHandler};
use crate::frontend::ckappa_sig::{
    string_of_agent_name, string_of_rule_id, string_of_site_name, string_of_state_index, CRuleId,
};
use crate::frontend::handler::{self, LabelOfRuleF, LabelOfVarF, PrintRuleF, PrintVarF};
use crate::frontend::influence_labels as labels;
use crate::frontend::quark_type::{
    AgentStorage, InfluenceMap, Quarks, RuleLabels, RuleStorage, SiteMapStorage, StringMap,
};
use crate::ok;
use crate::remanent_state::InternalInfluenceMap;
use kappa_logging::channel::Fmt;
use kappa_logging::graph_loggers;
use kappa_logging::graph_loggers_sig::{self as gls, Options};
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::raise;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::headers;
use kappa_params::remanent_parameters::{
    get_inhibition_arrow, get_inhibition_color, get_logger, get_prefix, get_rule_color, get_rule_shape,
    get_variable_color, get_variable_shape, get_wake_up_arrow, get_wake_up_color, open_influence_map_file,
    set_logger, update_prefix,
};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{QuickNearlyInfImperatif, Storage};

/// `string_of_rule_var parameters error handler compilation print_rule
/// print_var get_label_of_rule get_label_of_var k`: what
/// `Handler.print_rule_or_var` prints, into a buffer
#[allow(clippy::too_many_arguments)]
fn string_of_rule_var(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compilation: &Compil,
    print_rule: PrintRuleF,
    print_var: PrintVarF,
    get_label_of_rule: LabelOfRuleF,
    get_label_of_var: LabelOfVarF,
    k: CRuleId,
) -> (Errors, bool, String) {
    let fmt = Fmt::buffer();
    let parameters = set_logger(parameters, loggers::open_logger_from_formatter(None, &fmt));
    let (error, bool) = handler::print_rule_or_var(
        &parameters,
        error,
        handler,
        compilation,
        print_rule,
        print_var,
        get_label_of_rule,
        get_label_of_var,
        k,
    );
    fmt.print_flush();
    (error, bool, ocaml_compat::ostr::of_bytes(&fmt.contents()))
}

/// the inner `Rule_quick_nearly_Inf_Int_storage_Imperatif.iter` of the
/// printers: `"%s<head>,<what>:%s->"`, `Labels.dump`, newline
fn print_rule_labels(parameters: &Parameters, error: Errors, head: &str, what: &str, im: &RuleLabels) -> Errors {
    ok(RuleStorage::iter(
        parameters,
        error,
        &mut |parameters, error, key, im| {
            let log = get_logger(parameters);
            lfprintf!(log, "%s%s,%s:%s->", get_prefix(parameters), head, what, string_of_rule_id(key).as_str());
            let _ = labels::dump(parameters, error.clone(), &im);
            loggers::print_newline(log);
            Ok(error)
        },
        im,
    ))
}

/// `print_agent_map` (`what` = `rule`) / `print_agent_var_map` (`var`)
fn print_agent_map(parameters: &Parameters, error: Errors, what: &str, map: &AgentStorage<RuleLabels>) -> Errors {
    ok(QuickNearlyInfImperatif::iter(
        parameters,
        error,
        &mut |parameters, error, key, im: RuleLabels| {
            let head = format!("agent_type:{}", string_of_agent_name(key));
            Ok(print_rule_labels(parameters, error, &head, what, &im))
        },
        map,
    ))
}

/// `print_string_map` (`what` = `rule_id`) / `print_var_string_map`
/// (`var_id`)
fn print_string_map(parameters: &Parameters, error: Errors, what: &str, map: &StringMap<RuleLabels>) -> Errors {
    map.fold(error, &mut |key, im, error| {
        let head = format!("agent_type:{key}");
        print_rule_labels(parameters, error, &head, what, im)
    })
}

/// `print_site_map` (`what` = `rule`) / `print_site_var_map` (`var`)
fn print_site_map(
    parameter: &Parameters,
    error: Errors,
    what: &str,
    map: &<SiteMapStorage as Storage>::T<RuleLabels>,
) -> Errors {
    ok(SiteMapStorage::iter(
        parameter,
        error,
        &mut |parameters, error, (agent_type, (site_type, state)), im: RuleLabels| {
            let head = format!(
                "agent_type:{},site_type:{},state:{}",
                string_of_agent_name(agent_type),
                string_of_site_name(site_type),
                string_of_state_index(state)
            );
            Ok(print_rule_labels(parameters, error, &head, what, &im))
        },
        map,
    ))
}

/// `print_agents`
fn print_agents(parameters: &Parameters, error: Errors, quark: &Quarks) -> Errors {
    let error = print_agent_map(&update_prefix(parameters, "agent_var++**:"), error, "var", &quark.agent_var_plus);
    let error = print_agent_map(&update_prefix(parameters, "agent_var--**:"), error, "var", &quark.agent_var_minus);
    let error = print_agent_map(&update_prefix(parameters, "agent_test**:"), error, "rule", &quark.agent_test);
    let error = print_agent_map(&update_prefix(parameters, "agent_modif+:"), error, "rule", &quark.agent_modif_plus);
    print_agent_map(&update_prefix(parameters, "agent_modif-:"), error, "rule", &quark.agent_modif_minus)
}

/// `print_sites`
fn print_sites(parameter: &Parameters, error: Errors, quark: &Quarks) -> Errors {
    let error = print_site_map(&update_prefix(parameter, "site_vars++**:"), error, "var", &quark.site_var_plus);
    let error = print_site_map(&update_prefix(parameter, "site_vars--**:"), error, "var", &quark.site_var_minus);
    let error = print_site_map(&update_prefix(parameter, "site_test**:"), error, "rule", &quark.site_test);
    let error = print_site_map(&update_prefix(parameter, "site_modif+:"), error, "rule", &quark.site_modif_plus);
    print_site_map(&update_prefix(parameter, "site_modif-:"), error, "rule", &quark.site_modif_minus)
}

/// `print_dead_agents`
fn print_dead_agents(parameter: &Parameters, error: Errors, quark: &Quarks) -> Errors {
    let error = print_string_map(&update_prefix(parameter, "dead_agent**:"), error, "rule_id", &quark.dead_agent);
    let error = print_string_map(&update_prefix(parameter, "dead_agent++**:"), error, "var_id", &quark.dead_agent_plus);
    print_string_map(&update_prefix(parameter, "dead_agent--**:"), error, "var_id", &quark.dead_agent_minus)
}

/// `print_quarks parameters error handler quarks`
pub fn print_quarks(parameters: &Parameters, error: Errors, _handler: &KappaHandler, quarks: &Quarks) -> Errors {
    let log = get_logger(parameters);
    loggers::print_newline(log);
    lfprintf!(
        log,
        "REMARKS: The notation [i] is a position of an agent in a rule/var. If a position is a negative number [-i], then it refers an agent that is connected to the agent at position (i-1) that is modified by side effects."
    );
    loggers::print_newline(log);
    let error = print_agents(parameters, error, quarks);
    let error = print_sites(parameters, error, quarks);
    print_dead_agents(parameters, error, quarks)
}

/// `print_maps ?directives parameters logger error handler compilation
/// print_rule print_var get_label_of_rule get_label_of_var
/// Handler.print_labels prefix _suffix map`
#[allow(clippy::too_many_arguments)]
fn print_maps(
    directives: &[Options],
    parameters: &Parameters,
    logger: &gls::T,
    error: Errors,
    handler: &KappaHandler,
    compilation: &Compil,
    print_rule: PrintRuleF,
    print_var: PrintVarF,
    get_label_of_rule: LabelOfRuleF,
    get_label_of_var: LabelOfVarF,
    prefix: &str,
    map: &InfluenceMap,
) -> Errors {
    map.fold(error, &mut |&(a, b), couple, error| {
        let (error, _, s1) = string_of_rule_var(
            parameters,
            error,
            handler,
            compilation,
            print_rule,
            print_var,
            get_label_of_rule,
            get_label_of_var,
            a,
        );
        let (error, _, s2) = string_of_rule_var(
            parameters,
            error,
            handler,
            compilation,
            print_rule,
            print_var,
            get_label_of_rule,
            get_label_of_var,
            b,
        );
        let fmt = Fmt::buffer();
        let p = set_logger(parameters, loggers::open_logger_from_formatter(None, &fmt));
        let error = handler::print_labels(&p, error, handler, couple);
        fmt.print_flush();
        let s3 = ocaml_compat::ostr::of_bytes(&fmt.contents());
        let mut d = Vec::with_capacity(directives.len() + 1);
        d.push(Options::Label(s3));
        d.extend(directives.iter().cloned());
        graph_loggers::print_edge(logger, &d, prefix, &s1, &s2);
        error
    })
}

/// the text instance of `print_maps` used by `print_wake_up_map` and
/// `print_inhibition_map`
fn print_maps_txt(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compilation: &Compil,
    map: &InfluenceMap,
) -> Errors {
    let logger = gls::extend_logger(get_logger(parameters));
    print_maps(
        &[],
        parameters,
        &logger,
        error,
        handler,
        compilation,
        handler::print_rule_txt,
        handler::print_var_txt,
        handler::get_label_of_rule_txt,
        handler::get_label_of_var_txt,
        get_prefix(parameters),
        map,
    )
}

/// `print_wake_up_map parameters error handler compil Handler.print_rule_txt
/// Handler.print_var_txt Handler.get_label_of_rule_txt
/// Handler.get_label_of_var_txt Handler.print_labels "\n" map` (the only
/// instance KaSa uses)
pub fn print_wake_up_map(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
    map: &InfluenceMap,
) -> Errors {
    let parameters = update_prefix(parameters, "Wake_up_map:");
    let log = get_logger(&parameters);
    lfprintf!(
        log,
        "Influence_map: The notation [i -> j] means an agent at position [i] of the first rule/var has an influence to an agent at position [j] of the second rule/var."
    );
    loggers::print_newline(log);
    print_maps_txt(&parameters, error, handler, compil, map)
}

/// `print_inhibition_map` (same instance as [`print_wake_up_map`])
pub fn print_inhibition_map(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
    map: &InfluenceMap,
) -> Errors {
    let parameters = update_prefix(parameters, "Inhibition_map:");
    print_maps_txt(&parameters, error, handler, compil, map)
}

/// the dot instance of `print_maps`
fn print_maps_dot(
    directives: &[Options],
    parameters_dot: &Parameters,
    logger: &gls::T,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
    map: &InfluenceMap,
) -> Errors {
    print_maps(
        directives,
        parameters_dot,
        logger,
        error,
        handler,
        compil,
        handler::print_rule_dot,
        handler::print_var_dot,
        handler::get_label_of_rule_dot,
        handler::get_label_of_var_dot,
        "",
        map,
    )
}

/// `dot_of_influence_map ?logger parameters error handler compil
/// (nodes, wake_up_map, inhibition_map)`
pub fn dot_of_influence_map(
    logger: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
    im: &InternalInfluenceMap,
) -> Errors {
    let (nodes, wake_up_map, inhibition_map) = im;
    let parameters_dot = match logger {
        None => match open_influence_map_file(parameters) {
            Ok(p) => p,
            Err(e) => raise(e),
        },
        Some(l) => set_logger(parameters, l.clone()),
    };
    let glogger = gls::extend_logger(get_logger(&parameters_dot));
    let mut header = headers::head(&parameters_dot);
    header.extend(headers::HEAD_INFLUENCE_MAP_IN_DOT.iter().map(|s| s.to_string()));
    graph_loggers::print_graph_preamble(&glogger, None, &[], &header, "Influence_map");
    let nrules = handler::nrules(parameters, &error, handler);
    let mut error = error;
    for &k in nodes {
        let (e, bool, s) = string_of_rule_var(
            parameters,
            error,
            handler,
            compil,
            handler::print_rule_dot,
            handler::print_var_dot,
            handler::get_label_of_rule_dot,
            handler::get_label_of_var_dot,
            k,
        );
        error = e;
        if k < nrules {
            if bool {
                graph_loggers::print_node(
                    &glogger,
                    &[Options::Shape(get_rule_shape(&parameters_dot)), Options::FillColor(get_rule_color(&parameters_dot))],
                    &s,
                );
            }
        } else {
            if k == nrules {
                loggers::print_newline(gls::lift(&glogger));
            }
            if bool {
                graph_loggers::print_node(
                    &glogger,
                    &[
                        Options::Shape(get_variable_shape(&parameters_dot)),
                        Options::FillColor(get_variable_color(&parameters_dot)),
                    ],
                    &s,
                );
            }
        }
    }
    let error = if wake_up_map.is_empty() {
        error
    } else {
        print_maps_dot(
            &[Options::Color(get_wake_up_color(&parameters_dot)), Options::ArrowHead(get_wake_up_arrow(&parameters_dot))],
            &parameters_dot,
            &glogger,
            error,
            handler,
            compil,
            wake_up_map,
        )
    };
    let error = if inhibition_map.is_empty() {
        error
    } else {
        print_maps_dot(
            &[
                Options::Color(get_inhibition_color(&parameters_dot)),
                Options::ArrowHead(get_inhibition_arrow(&parameters_dot)),
            ],
            &parameters_dot,
            &glogger,
            error,
            handler,
            compil,
            inhibition_map,
        )
    };
    graph_loggers::print_graph_foot(&glogger);
    match logger {
        None => loggers::close_logger(get_logger(&parameters_dot)),
        Some(_) => loggers::flush_logger(get_logger(&parameters_dot)),
    }
    error
}
