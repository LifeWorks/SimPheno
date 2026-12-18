//! Port of core/KaSa_rep/backend/ckappa_site_graph.ml: printing of the
//! (internal) constraint lists and conversion of site graphs to the list
//! form of `Public_data`.

use crate::frontend::cckappa_sig::KappaHandler;
use crate::frontend::handler;
use crate::public_data::Lemma;
use crate::site_graphs::site_graphs::{self as sg, Agent, StringVersion, T};
use kappa_ds::logical_formulae::Formula;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::Pos;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::get_logger;
use kappa_params::remanent_parameters_sig::Parameters;

pub const FILE: &str = "core/KaSa_rep/backend/ckappa_site_graph.ml";

pub fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

/// the list form of a site graph (`(agent_string, site_map) list`)
pub type SiteGraphList = Vec<Agent>;

/// `print_formula_option parameters formula`
pub fn print_formula_option(parameters: &Parameters, formula: &Option<Formula<String>>) {
    if let Some(formula) = formula {
        lfprintf!(get_logger(parameters), " [ only if ");
        handler::print_formula(parameters, formula);
        lfprintf!(get_logger(parameters), " ]");
    }
}

fn header(logger: &Logger, what: &str, domain_name: &str) {
    lfprintf!(logger, "------------------------------------------------------------\n");
    lfprintf!(logger, "* Export %s to JSon (%s):\n", domain_name, what);
    lfprintf!(logger, "------------------------------------------------------------\n");
}

/// `print_internal_pattern_aux ?logger parameters error kappa_handler internal_constraints_list`
pub fn print_internal_pattern_aux(
    logger: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    _kappa_handler: &KappaHandler,
    internal_constraints_list: &(String, Vec<Lemma<T>>),
) -> Errors {
    let logger = logger.unwrap_or_else(|| get_logger(parameters));
    let (domain_name, lemma_list) = internal_constraints_list;
    header(logger, "internal constraints_list", domain_name);
    lemma_list.iter().fold(error, |error, lemma| {
        let error = sg::print(logger, parameters, error, &lemma.hyp);
        lfprintf!(logger, "=> [");
        let error = match lemma.refinement.as_slice() {
            [] => error,
            [(hyp, formula)] => {
                let error = sg::print(logger, parameters, error, hyp);
                print_formula_option(parameters, formula);
                error
            }
            l => {
                let (error, _) = l.iter().rev().fold((error, false), |(error, bool), (hyp, formula)| {
                    loggers::print_newline(get_logger(parameters));
                    lfprintf!(get_logger(parameters), if bool { "\t\tv " } else { "\t\t  " });
                    let error = sg::print(logger, parameters, error, hyp);
                    print_formula_option(parameters, formula);
                    (error, true)
                });
                error
            }
        };
        lfprintf!(logger, "]");
        loggers::print_newline(logger);
        error
    })
}

/// `print_internal_pattern ?logger parameters error kappa_handler list`
pub fn print_internal_pattern(
    logger: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    list: &[(String, Vec<Lemma<T>>)],
) -> Errors {
    let logger2 = logger.unwrap_or_else(|| get_logger(parameters));
    list.iter().fold(error, |error, pattern| {
        let error = print_internal_pattern_aux(logger, parameters, error, kappa_handler, pattern);
        loggers::print_newline(logger2);
        error
    })
}

/// `print_for_list logger parameter error t`
pub fn print_for_list(logger: &Logger, parameter: &Parameters, error: Errors, t: &[Agent]) -> Errors {
    let (error, _) = t.iter().fold((error, false), |(error, bool), (agent_string, site_map)| {
        (sg::print_agent(logger, parameter, error, agent_string, site_map, bool), true)
    });
    lfprintf!(logger, " ");
    error
}

/// `print_pattern_aux ?logger parameters error constraints_list`
pub fn print_pattern_aux(
    logger: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    constraints_list: &(String, Vec<Lemma<SiteGraphList>>),
) -> (Errors, bool) {
    let logger = logger.unwrap_or_else(|| get_logger(parameters));
    let (domain_name, lemma_list) = constraints_list;
    header(logger, "constraints_list", domain_name);
    lemma_list.iter().fold((error, false), |(error, _), lemma| {
        let error = print_for_list(logger, parameters, error, &lemma.hyp);
        lfprintf!(logger, " => [");
        let (error, b) = lemma.refinement.iter().rev().fold((error, false), |(error, bool), (hyp, formula)| {
            loggers::print_newline(get_logger(parameters));
            lfprintf!(get_logger(parameters), if bool { "\t\tv " } else { "\t\t  " });
            let error = print_for_list(logger, parameters, error, hyp);
            print_formula_option(parameters, formula);
            (error, true)
        });
        lfprintf!(logger, "]");
        loggers::print_newline(logger);
        (error, b)
    })
}

/// `_print_pattern ?logger parameters error kappa_handler list` (unused upstream)
pub fn print_pattern(
    logger: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    _kappa_handler: &KappaHandler,
    list: &[(String, Vec<Lemma<SiteGraphList>>)],
) -> Errors {
    let logger2 = logger.unwrap_or_else(|| get_logger(parameters));
    list.iter().fold(error, |error, pattern| {
        let (error, _) = print_pattern_aux(logger, parameters, error, pattern);
        loggers::print_newline(logger2);
        error
    })
}

/// `site_graph_to_list error string_version`
pub fn site_graph_to_list(error: Errors, string_version: &StringVersion) -> (Errors, SiteGraphList) {
    // fold pushes on the front then `List.rev`: the bindings in key order
    let l = string_version.fold(Vec::new(), &mut |_, agent, mut l| {
        l.push(agent.clone());
        l
    });
    (error, l)
}

/// `site_graph_list_to_list error list`: note the reversed order of the
/// result (a `fold_left` pushing on the front)
pub fn site_graph_list_to_list<M: Clone>(error: Errors, list: &[(T, M)]) -> (Errors, Vec<(SiteGraphList, M)>) {
    let (error, mut out) = list.iter().fold((error, Vec::new()), |(error, mut out), (t, mvbdu)| {
        let (error, site_graph) = site_graph_to_list(error, sg::get_string_version(t));
        out.push((site_graph, mvbdu.clone()));
        (error, out)
    });
    out.reverse();
    (error, out)
}

/// `internal_pair_list_to_list parameters error handler kappa_handler pattern
/// agent_id1 site_type1' agent_id2 site_type2' pair_list restriction_bdu`:
/// the result list is reversed (a `fold_left` pushing on the front)
#[allow(clippy::too_many_arguments)]
pub fn internal_pair_list_to_list(
    parameters: &Parameters,
    error: Errors,
    handler: kappa_mvbdu::boolean_mvbdu::Handler,
    kappa_handler: &KappaHandler,
    pattern: &T,
    agent_id1: sg::AgentId,
    site_type1: crate::frontend::ckappa_sig::CSiteName,
    agent_id2: sg::AgentId,
    site_type2: crate::frontend::ckappa_sig::CSiteName,
    pair_list: &[(Vec<(crate::frontend::ckappa_sig::CMvbduVar, crate::frontend::ckappa_sig::CState)>, kappa_mvbdu::mvbdu_sig::Mvbdu)],
    restriction_bdu: &kappa_mvbdu::mvbdu_sig::Mvbdu,
) -> (Errors, (kappa_mvbdu::boolean_mvbdu::Handler, Vec<(T, Option<Formula<String>>)>)) {
    use crate::frontend::ckappa_sig::{mvbdu_is_true_for_guards, FST_SITE, SND_SITE};
    pair_list.iter().fold((error, (handler, Vec::new())), |(error, (handler, mut current_list)), (l, mvbdu)| {
        let (error, handler, is_true) = mvbdu_is_true_for_guards(parameters, handler, error, mvbdu, restriction_bdu);
        let (error, handler, formula) = if is_true {
            (error, handler, None)
        } else {
            let (error, handler, formula) = handler::mvbdu_to_string_formula(parameters, error, kappa_handler, handler, mvbdu);
            (error, handler, Some(formula))
        };
        match l.as_slice() {
            [(siteone, state1), (sitetwo, state2)] if *siteone == FST_SITE && *sitetwo == SND_SITE => {
                let (error, pattern) = sg::add_state(parameters, error, kappa_handler, agent_id1, site_type1, *state1, pattern);
                let (error, pattern) = sg::add_state(parameters, error, kappa_handler, agent_id2, site_type2, *state2, &pattern);
                current_list.insert(0, (pattern, formula));
                (error, (handler, current_list))
            }
            _ => kappa_params::exception::warn(parameters, error, pos(263), "", kappa_params::exn::Exn::Exit, (handler, Vec::new())),
        }
    })
}
