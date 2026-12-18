//! Port of core/KaSa_rep/reachability_analysis/site_across_bonds_domain_type.ml:
//! the keys of the sites-across-bonds domain, its printers and the
//! store updates.

use crate::communication::{self, SiteWorkingList};
use crate::translation_in_natural_language as tnl;
use kappa_kasa::frontend::cckappa_sig::KappaHandler;
use kappa_kasa::frontend::ckappa_sig::{
    self as ck, site_or_guard_p_of_mvbdu_var, CAgentId, CAgentName, CMvbduVar, CSiteName, CSiteOrGuardP, CState,
    PairOfStates,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::site_graphs::site_graphs as sg;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_kasa::frontend::ckappa_sig::views_bdu;
use kappa_params::exception::{check_point, warn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{self as rp, get_logger, get_prefix};
use kappa_params::remanent_parameters_sig::{Parameters, ReachabilityOutput};
use kappa_toolset::map_wrapper::map;

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/site_across_bonds_domain_type.ml";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

pub type Mvbdu = kappa_mvbdu::mvbdu_sig::Mvbdu;
pub type BduHandler = kappa_mvbdu::boolean_mvbdu::Handler;

/// `AgentsSiteState_map_and_set` keys
pub type AgentsSiteState = (CAgentId, CAgentName, CSiteName, CState);
pub type AgentsSiteStateMap<V> = kappa_ds::map::Map<AgentsSiteState, V>;
pub type AgentsSiteStateSet = kappa_ds::set::Set<AgentsSiteState>;
/// `AgentsSitesState_map_and_set`
pub type AgentsSitesState = (CAgentId, CAgentName, CSiteName, CSiteName, CState);
pub type AgentsSitesStateMap<V> = kappa_ds::map::Map<AgentsSitesState, V>;
pub type AgentsSitesStateSet = kappa_ds::set::Set<AgentsSitesState>;
/// `AgentsSitesStates_map_and_set`
pub type AgentsSitesStates = (CAgentId, CAgentName, CSiteName, CSiteName, CState, CState);
pub type AgentsSitesStatesMap<V> = kappa_ds::map::Map<AgentsSitesStates, V>;
pub type AgentsSitesStatesSet = kappa_ds::set::Set<AgentsSitesStates>;

/// `(agent_name, site, state)`
pub type AgentSiteState = (CAgentName, CSiteName, CState);
/// `(agent_name, site, site', state)`
pub type AgentSitesState = (CAgentName, CSiteName, CSiteName, CState);
/// `(agent_name, site, site', state, state')`
pub type AgentSitesStates = (CAgentName, CSiteName, CSiteName, CState, CState);
/// `(agent_name, site, site', state, pair_of_states)`
pub type AgentSitesPStates = (CAgentName, CSiteName, CSiteName, CState, PairOfStates);

/// `PairAgentSiteState_map_and_set`
pub type PairAgentSiteState = (AgentSiteState, AgentSiteState);
pub type PairAgentSiteStateMap<V> = kappa_ds::map::Map<PairAgentSiteState, V>;
pub type PairAgentSiteStateSet = kappa_ds::set::Set<PairAgentSiteState>;
/// `PairAgentSitesState_map_and_set`
pub type PairAgentSitesState = (AgentSitesState, AgentSitesState);
pub type PairAgentSitesStateMap<V> = kappa_ds::map::Map<PairAgentSitesState, V>;
pub type PairAgentSitesStateSet = kappa_ds::set::Set<PairAgentSitesState>;
/// `PairAgentSitesStates_map_and_set`
pub type PairAgentSitesStates = (AgentSitesStates, AgentSitesStates);
pub type PairAgentSitesStatesMap<V> = kappa_ds::map::Map<PairAgentSitesStates, V>;
pub type PairAgentSitesStatesSet = kappa_ds::set::Set<PairAgentSitesStates>;
/// `PairAgentSitesPStates_map_and_set`
pub type PairAgentSitesPStates = (AgentSitesPStates, AgentSitesPStates);
pub type PairAgentSitesPStatesMap<V> = kappa_ds::map::Map<PairAgentSitesPStates, V>;
pub type PairAgentSitesPStatesSet = kappa_ds::set::Set<PairAgentSitesPStates>;
/// `PairAgentsSiteState_map_and_set`
pub type PairAgentsSiteState = (AgentsSiteState, AgentsSiteState);
pub type PairAgentsSiteStateMap<V> = kappa_ds::map::Map<PairAgentsSiteState, V>;
pub type PairAgentsSiteStateSet = kappa_ds::set::Set<PairAgentsSiteState>;
/// `PairAgentsSitesState_map_and_set`
pub type PairAgentsSitesState = (AgentsSitesState, AgentsSitesState);
pub type PairAgentsSitesStateMap<V> = kappa_ds::map::Map<PairAgentsSitesState, V>;
pub type PairAgentsSitesStateSet = kappa_ds::set::Set<PairAgentsSitesState>;
/// `PairAgentsSitesStates_map_and_set`
pub type PairAgentsSitesStates = (AgentsSitesStates, AgentsSitesStates);
pub type PairAgentsSitesStatesMap<V> = kappa_ds::map::Map<PairAgentsSitesStates, V>;
pub type PairAgentsSitesStatesSet = kappa_ds::set::Set<PairAgentsSitesStates>;
/// `PairSite_map_and_set`
pub type PairSiteMap<V> = kappa_ds::map::Map<(CSiteName, CSiteName), V>;
pub type PairSiteSet = kappa_ds::set::Set<(CSiteName, CSiteName)>;
/// `AgentSite_map_and_set`
pub type AgentSiteMap<V> = kappa_ds::map::Map<(CAgentName, CSiteName), V>;
pub type AgentSiteSet = kappa_ds::set::Set<(CAgentName, CSiteName)>;
/// `PairAgentSite_map_and_set`
pub type PairAgentSite = ((CAgentName, CSiteName), (CAgentName, CSiteName));
pub type PairAgentSiteMap<V> = kappa_ds::map::Map<PairAgentSite, V>;
pub type PairAgentSiteSet = kappa_ds::set::Set<PairAgentSite>;

/// `mvbdu_project_abstract_away_sites`
pub fn mvbdu_project_abstract_away_sites(
    parameters: &Parameters,
    bdu_handler: BduHandler,
    error: Errors,
    mvbdu: &Mvbdu,
) -> (Errors, BduHandler, Mvbdu) {
    let (error, bdu_handler, variable_list) =
        views_bdu::build_variables_list(parameters, bdu_handler, error, &[ck::FST_SITE, ck::SND_SITE]);
    views_bdu::mvbdu_project_abstract_away(parameters, bdu_handler, error, mvbdu, &variable_list)
}

/// `mvbdu_project_keep_only_sites`
pub fn mvbdu_project_keep_only_sites(
    parameters: &Parameters,
    bdu_handler: BduHandler,
    error: Errors,
    mvbdu: &Mvbdu,
) -> (Errors, BduHandler, Mvbdu) {
    let (error, bdu_handler, variable_list) =
        views_bdu::build_variables_list(parameters, bdu_handler, error, &[ck::FST_SITE, ck::SND_SITE]);
    views_bdu::mvbdu_project_keep_only(parameters, bdu_handler, error, mvbdu, &variable_list)
}

fn translate_agent(parameters: &Parameters, error: Errors, kappa_handler: &KappaHandler, a: CAgentName, line: i64) -> (Errors, String) {
    handler::translate_agent_gen(Some(pos(line)), None, "unknown agent type", parameters, error, kappa_handler, a)
}

/// `convert_single_without_state`
pub fn convert_single_without_state(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    (agent, site): (CAgentName, CSiteName),
) -> (Errors, (String, String)) {
    let (error, site) = handler::string_of_site_contact_map(parameters, error, kappa_handler, agent, site);
    let (error, agent) = translate_agent(parameters, error, kappa_handler, agent, 244);
    (error, (agent, site))
}

/// `convert_single`
pub fn convert_single(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    (agent, site, state): AgentSiteState,
) -> (Errors, (String, String, String)) {
    let (error, state) =
        handler::string_of_state_fully_deciphered(parameters, error, kappa_handler, agent, site, state);
    let (error, site) = handler::string_of_site_contact_map(parameters, error, kappa_handler, agent, site);
    let (error, agent) = translate_agent(parameters, error, kappa_handler, agent, 259);
    (error, (agent, site, state))
}

/// the converted tuple: `(agent, site, site', state, agent'', site'', site''', state'')`
pub type ConvertedTuple = (String, String, String, String, String, String, String, String);

/// `convert_tuple`
pub fn convert_tuple(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    tuple: &PairAgentSitesState,
) -> (Errors, ConvertedTuple) {
    let ((agent, site, site1, state), (agent2, site2, site3, state2)) = *tuple;
    let kh = kappa_handler;
    let (error, state) = handler::string_of_state_fully_deciphered(parameters, error, kh, agent, site, state);
    let (error, state2) = handler::string_of_state_fully_deciphered(parameters, error, kh, agent2, site2, state2);
    let (error, site) = handler::string_of_site_contact_map(parameters, error, kh, agent, site);
    let (error, site1) = handler::string_of_site_contact_map(parameters, error, kh, agent, site1);
    let (error, agent) = translate_agent(parameters, error, kh, agent, 284);
    let (error, site2) = handler::string_of_site_contact_map(parameters, error, kh, agent2, site2);
    let (error, site3) = handler::string_of_site_contact_map(parameters, error, kh, agent2, site3);
    let (error, agent2) = translate_agent(parameters, error, kh, agent2, 296);
    (error, (agent, site, site1, state, agent2, site2, site3, state2))
}

/// `project (_, b, c, d, _, _)`
pub fn project(&(_, b, c, d, _, _): &AgentsSitesStates) -> (CAgentName, CSiteName, CSiteName) {
    (b, c, d)
}

/// `project2`
pub fn project2((x, y): &PairAgentsSitesStates) -> ((CAgentName, CSiteName, CSiteName), (CAgentName, CSiteName, CSiteName)) {
    (project(x), project(y))
}

/// `print_guard_mvbdu parameters error handler kappa_handler mvbdu restriction_bdu`
pub fn print_guard_mvbdu(
    parameters: &Parameters,
    error: Errors,
    handler: BduHandler,
    kappa_handler: &KappaHandler,
    mvbdu: &Mvbdu,
    restriction_bdu: &Mvbdu,
) -> (Errors, BduHandler) {
    let (error, handler, is_true) = ck::mvbdu_is_true_for_guards(parameters, handler, error, mvbdu, restriction_bdu);
    if is_true {
        (error, handler)
    } else {
        handler::print_guard_option(parameters, error, kappa_handler, handler, Some(mvbdu))
    }
}

/// the pairs `(variable * state) list * mvbdu` of `parametric_conditions_of_mvbdu`
pub type PairList = Vec<(Vec<(CMvbduVar, CState)>, Mvbdu)>;

#[allow(clippy::too_many_arguments)]
fn print_site_across_bonds_domain_raw(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    handler: BduHandler,
    log: &Logger,
    final_result: bool,
    pair_list: &PairList,
    nsites: CSiteName,
    agent_id1: sg::AgentId,
    site_type1b: CSiteName,
    agent_id2: sg::AgentId,
    site_type2b: CSiteName,
    pattern: &sg::T,
    restriction_bdu: &Mvbdu,
) -> (Errors, BduHandler) {
    let error = if final_result {
        let error = sg::print(log, parameters, error, pattern);
        lfprintf!(log, " => ");
        error
    } else {
        error
    };
    if pair_list.is_empty() {
        lfprintf!(log, "");
        return (error, handler);
    }
    if final_result {
        loggers::print_newline(log);
        lfprintf!(log, "\t[");
    }
    let (error, handler, _) =
        pair_list.iter().fold((error, handler, false), |(error, handler, add_or), (l, mvbdu)| {
            loggers::print_newline(log);
            lfprintf!(
                log,
                if add_or {
                    "\t\tv "
                } else if final_result {
                    "\t\t  "
                } else {
                    "\t\t"
                }
            );
            let (error, add_comma, pattern) =
                l.iter().fold((error, false, pattern.clone()), |(error, add_comma, pattern), (site_or_guard, state)| {
                    let (error, (pattern, add_comma)) = match site_or_guard_p_of_mvbdu_var(*site_or_guard, nsites) {
                        CSiteOrGuardP::Site(_) => {
                            if *site_or_guard == ck::FST_SITE {
                                let (error, pattern) = sg::add_state(
                                    parameters,
                                    error,
                                    kappa_handler,
                                    agent_id1,
                                    site_type1b,
                                    *state,
                                    &pattern,
                                );
                                (error, (pattern, add_comma))
                            } else if *site_or_guard == ck::SND_SITE {
                                let (error, pattern) = sg::add_state(
                                    parameters,
                                    error,
                                    kappa_handler,
                                    agent_id2,
                                    site_type2b,
                                    *state,
                                    &pattern,
                                );
                                (error, (pattern, add_comma))
                            } else {
                                warn(parameters, error, pos(387), "", Exn::Exit, (pattern, add_comma))
                            }
                        }
                        CSiteOrGuardP::GuardP(_) => warn(parameters, error, pos(391), "", Exn::Exit, (pattern, add_comma)),
                    };
                    (error, add_comma, pattern)
                });
            if add_comma {
                lfprintf!(log, ",");
            }
            let error = sg::print(log, parameters, error, &pattern);
            let (error, handler) = print_guard_mvbdu(parameters, error, handler, kappa_handler, mvbdu, restriction_bdu);
            (error, handler, true)
        });
    if final_result {
        loggers::print_newline(log);
        lfprintf!(log, "\t]");
        loggers::print_newline(log);
    }
    (error, handler)
}

#[allow(clippy::too_many_arguments)]
fn print_site_across_bonds_domain_natural_language(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    handler: BduHandler,
    log: &Logger,
    pair_list: &PairList,
    nsites: CSiteName,
    prefix: &str,
    (site1, site2, site1b, agent1, site2b, agent2): (&str, &str, &str, &str, &str, &str),
    agent_type1: CAgentName,
    site_type1: CSiteName,
    agent_type2: CAgentName,
    site_type2: CSiteName,
    restriction_bdu: &Mvbdu,
) -> (Errors, BduHandler) {
    lfprintf!(
        log,
        "%sWhenever the site %s of %s and the site %s of %s are bound together, then the site %s of %s and %s of %s can have the following respective states:",
        prefix,
        site1,
        agent1,
        site2,
        agent2,
        site1b,
        agent1,
        site2b,
        agent2
    );
    loggers::print_newline(log);
    let prefix = format!("{prefix}\t");
    pair_list.iter().fold((error, handler), |(error, handler), (l, mvbdu)| {
        lfprintf!(log, "%s", prefix.as_str());
        let (error, _) = l.iter().fold((error, false), |(error, add_comma), (site_or_guard, state)| {
            if add_comma {
                lfprintf!(log, ",");
            }
            let (error, string) = match site_or_guard_p_of_mvbdu_var(*site_or_guard, nsites) {
                CSiteOrGuardP::Site(_) => {
                    if *site_or_guard == ck::FST_SITE {
                        let (error, (_, _, statex)) =
                            convert_single(parameters, error, kappa_handler, (agent_type1, site_type1, *state));
                        (error, statex)
                    } else if *site_or_guard == ck::SND_SITE {
                        let (error, (_, _, statey)) =
                            convert_single(parameters, error, kappa_handler, (agent_type2, site_type2, *state));
                        (error, statey)
                    } else {
                        warn(parameters, error, pos(455), "", Exn::Exit, String::new())
                    }
                }
                CSiteOrGuardP::GuardP(_) => warn(parameters, error, pos(458), "", Exn::Exit, String::new()),
            };
            lfprintf!(log, "%s", string.as_str());
            (error, true)
        });
        let (error, handler) = print_guard_mvbdu(parameters, error, handler, kappa_handler, mvbdu, restriction_bdu);
        loggers::print_newline(log);
        (error, handler)
    })
}

/// `print_site_across_bonds_domain ?verbose ?sparse ?final_result ?dump_any
/// parameters error kappa_handler handler tuple mvbdu restriction_bdu`
#[allow(clippy::too_many_arguments)]
pub fn print_site_across_bonds_domain(
    sparse: bool,
    final_result: bool,
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    handler: BduHandler,
    tuple: &PairAgentSitesState,
    mvbdu: &Mvbdu,
    restriction_bdu: &Mvbdu,
) -> (Errors, BduHandler) {
    let prefix = get_prefix(parameters);
    let log = get_logger(parameters);
    let nsites = handler::get_nsites(kappa_handler);
    let ((agent_type1, site_type1, site_type1b, _), (agent_type2, site_type2, site_type2b, _)) = *tuple;
    let (error, (agent1, site1, site1b, _, agent2, site2, site2b, _)) =
        convert_tuple(parameters, error, kappa_handler, tuple);
    if sparse
        && (agent1.as_str(), site1.as_str(), site1b.as_str()).cmp(&(agent2.as_str(), site2.as_str(), site2b.as_str()))
            == std::cmp::Ordering::Greater
    {
        return (error, handler);
    }
    let (error, handler, non_relational) = if final_result {
        tnl::non_relational(parameters, handler, error, mvbdu)
    } else {
        (error, handler, false)
    };
    if non_relational {
        return (error, handler);
    }
    let (error, handler, is_true) = ck::mvbdu_is_true_for_guards(parameters, handler, error, mvbdu, restriction_bdu);
    if is_true {
        return (error, handler);
    }
    let threshold = nsites - 1;
    let (error, handler, pair_list) =
        views_bdu::parametric_conditions_of_mvbdu(parameters, handler, error, threshold, mvbdu);
    match rp::get_backend_mode(parameters) {
        ReachabilityOutput::Kappa | ReachabilityOutput::Raw => {
            let pattern = sg::empty();
            let (error, agent_id1, pattern) = sg::add_agent(parameters, error, kappa_handler, agent_type1, &pattern);
            let (error, agent_id2, pattern) = sg::add_agent(parameters, error, kappa_handler, agent_type2, &pattern);
            let (error, pattern) =
                sg::add_bond(parameters, error, kappa_handler, agent_id1, site_type1, agent_id2, site_type2, &pattern);
            print_site_across_bonds_domain_raw(
                parameters,
                error,
                kappa_handler,
                handler,
                log,
                final_result,
                &pair_list,
                nsites,
                agent_id1,
                site_type1b,
                agent_id2,
                site_type2b,
                &pattern,
                restriction_bdu,
            )
        }
        ReachabilityOutput::NaturalLanguage => print_site_across_bonds_domain_natural_language(
            parameters,
            error,
            kappa_handler,
            handler,
            log,
            &pair_list,
            nsites,
            prefix,
            (&site1, &site2, &site1b, &agent1, &site2b, &agent2),
            agent_type1,
            site_type1,
            agent_type2,
            site_type2,
            restriction_bdu,
        ),
    }
}

/// `get_mvbdu_from_tuple_pair`
pub fn get_mvbdu_from_tuple_pair(
    parameters: &Parameters,
    error: Errors,
    tuple: &PairAgentSitesState,
    bdu_false: &Mvbdu,
    store_value: &PairAgentSitesStateMap<Mvbdu>,
) -> (Errors, Mvbdu) {
    match map::find_option_without_logs(parameters, error, tuple, store_value) {
        (error, None) => (error, bdu_false.clone()),
        (error, Some(mvbdu)) => (error, mvbdu),
    }
}

/// `add_link`
#[allow(clippy::too_many_arguments)]
pub fn add_link(
    parameter: &Parameters,
    error: Errors,
    bdu_false: &Mvbdu,
    handler: BduHandler,
    kappa_handler: &KappaHandler,
    pair: &PairAgentSitesState,
    mvbdu: &Mvbdu,
    store_result: PairAgentSitesStateMap<Mvbdu>,
    restriction_mvbdu: &Mvbdu,
) -> (Errors, BduHandler, PairAgentSitesStateMap<Mvbdu>) {
    let (error, bdu_old) = get_mvbdu_from_tuple_pair(parameter, error, pair, bdu_false, &store_result);
    let (error, handler, new_bdu) = views_bdu::mvbdu_or(parameter, handler, error, &bdu_old, mvbdu);
    let (error, handler) = if rp::get_dump_reachability_analysis_diff(parameter) {
        let parameter = rp::update_prefix(parameter, "                ");
        print_site_across_bonds_domain(
            false,
            false,
            &parameter,
            error,
            kappa_handler,
            handler,
            pair,
            mvbdu,
            restriction_mvbdu,
        )
    } else {
        (error, handler)
    };
    let (error, store_result) = map::add_or_overwrite(parameter, error, *pair, new_bdu, &store_result);
    (error, handler, store_result)
}

/// `add_sites_from_tuples`
pub fn add_sites_from_tuples(
    parameters: &Parameters,
    error: Errors,
    tuple: &PairAgentSitesState,
    modified_sites: SiteWorkingList,
) -> (Errors, SiteWorkingList) {
    let ((agent, site1, site2, _), (agent2, site12, site22, _)) = *tuple;
    [(agent, site1), (agent, site2), (agent2, site12), (agent2, site22)]
        .iter()
        .fold((error, modified_sites), |(error, modified_sites), (agent, site)| {
            communication::add_site(parameters, error, *agent, *site, modified_sites)
        })
}

/// `check parameters error bdu_false handler pair mvbdu store_result`
pub fn check(
    parameters: &Parameters,
    error: Errors,
    bdu_false: &Mvbdu,
    handler: BduHandler,
    pair: &PairAgentSitesState,
    mvbdu: &Mvbdu,
    store_result: &PairAgentSitesStateMap<Mvbdu>,
) -> (Errors, BduHandler, bool) {
    let (error, bdu_old) = get_mvbdu_from_tuple_pair(parameters, error, pair, bdu_false, store_result);
    let (error, handler, new_bdu) = views_bdu::mvbdu_and(parameters, handler, error, &bdu_old, mvbdu);
    if views_bdu::equal(&new_bdu, bdu_false) {
        (error, handler, false)
    } else {
        (error, handler, true)
    }
}

/// `add_link_and_check`: `(error, bool, handler, modified_sites, store_result)`
#[allow(clippy::too_many_arguments)]
pub fn add_link_and_check(
    parameter: &Parameters,
    error: Errors,
    bdu_false: &Mvbdu,
    handler: BduHandler,
    kappa_handler: &KappaHandler,
    bool: bool,
    dump_title: &mut dyn FnMut(),
    x: &PairAgentSitesState,
    mvbdu: &Mvbdu,
    modified_sites: SiteWorkingList,
    store_result: PairAgentSitesStateMap<Mvbdu>,
    restriction_mvbdu: &Mvbdu,
) -> (Errors, bool, BduHandler, SiteWorkingList, PairAgentSitesStateMap<Mvbdu>) {
    let (error, bdu_old) = get_mvbdu_from_tuple_pair(parameter, error, x, bdu_false, &store_result);
    let (error, handler, new_bdu) = views_bdu::mvbdu_or(parameter, handler, error, &bdu_old, mvbdu);
    if views_bdu::equal(&new_bdu, &bdu_old) {
        return (error, bool, handler, modified_sites, store_result);
    }
    let (error, handler) = if rp::get_dump_reachability_analysis_diff(parameter) {
        let parameter = rp::update_prefix(parameter, "\t\t");
        if !bool {
            dump_title();
        }
        print_site_across_bonds_domain(
            false,
            false,
            &parameter,
            error,
            kappa_handler,
            handler,
            x,
            mvbdu,
            restriction_mvbdu,
        )
    } else {
        (error, handler)
    };
    let (error, store_result) = map::add_or_overwrite(parameter, error, *x, new_bdu, &store_result);
    let (error2, modified_sites) = add_sites_from_tuples(parameter, error.clone(), x, modified_sites);
    let error = check_point(parameter, error, error2, pos(645), "", Exn::Exit);
    (error, true, handler, modified_sites, store_result)
}
