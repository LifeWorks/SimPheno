//! Port of core/KaSa_rep/frontend/build_graph.ml (Phase 8c): primitives
//! to build a site graph in Cckappa.
//!
//! The only caller (`Contact_map_scc.mixture_of_edge`) builds with
//! `~cckappa_only:true`: the `Ckappa_sig` side of the mixture
//! (`c_mixture`) is never extended, so only that mode is ported (the
//! printing of the names, which OCaml evaluates in both modes, is kept for
//! its error log).

use super::cckappa_sig::{Agent, KappaHandler, Mixture, Port, ProperAgent, SiteAddress};
use super::ckappa_sig::{CAgentId, CAgentName, CSiteName, CState, Interval, DUMMY_AGENT_ID, DUMMY_STATE_INDEX};
use super::handler;
use super::preprocess;
use crate::ok;
use kappa_ds::loc::Loc;
use kappa_params::exception::{check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{QuickNearlyInfImperatif as Q, Storage};
use kappa_toolset::map_wrapper::map as wmap;

const FILE: &str = "core/KaSa_rep/frontend/build_graph.ml";

fn cp(parameters: &Parameters, error: Errors, error2: Errors, line: i64) -> Errors {
    check_point(parameters, error, error2, (FILE, line), "", Exn::Exit)
}

type IPort = Port<Interval<CState>>;

fn add_agent_mixture(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_id: CAgentId,
    agent_type: CAgentName,
    mixture: Mixture,
) -> (Errors, Mixture) {
    let (error, _agent_string) = handler::string_of_agent(parameters, error, handler, agent_type);
    let agent = ProperAgent {
        agent_kasim_id: agent_id,
        agent_name: agent_type,
        agent_interface: Default::default(),
        agent_position: Loc::dummy(),
        is_created: false,
    };
    let (error2, views) = ok(Q::set(parameters, error.clone(), agent_id, Agent::Agent(agent), mixture.views));
    let error = cp(parameters, error, error2, 41);
    (error, Mixture { views, ..mixture })
}

fn add_site_mixture(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_id: CAgentId,
    site_name: CSiteName,
    mixture: Mixture,
) -> (Errors, Mixture) {
    let (error2, agent) = ok(Q::get(parameters, error.clone(), agent_id, &mixture.views));
    let error = cp(parameters, error, error2, 63);
    match agent {
        Some(Agent::Agent(ag)) => {
            let agent_name = ag.agent_name;
            let (error, _site_string) =
                handler::string_of_site(parameters, error, handler, None, false, agent_name, site_name);
            let (error, max_state_index) = handler::last_state_of_site(parameters, error, handler, agent_name, site_name);
            let site: IPort = Port {
                site_name,
                site_position: Loc::dummy(),
                site_free: None,
                site_state: Interval {
                    min: Some(DUMMY_STATE_INDEX),
                    max: Some(max_state_index),
                },
            };
            let (error2, interface) = wmap::add(parameters, error.clone(), site_name, site, &ag.agent_interface);
            let error = cp(parameters, error, error2, 98);
            let ag = ProperAgent {
                agent_interface: interface,
                ..ag
            };
            let (error2, views) = ok(Q::set(parameters, error.clone(), agent_id, Agent::Agent(ag), mixture.views));
            let error = cp(parameters, error, error2, 107);
            (error, Mixture { views, ..mixture })
        }
        _ => warn(parameters, error, (FILE, 114), "", Exn::Exit, mixture),
    }
}

fn add_state(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: CSiteName,
    state: CState,
    mixture: Mixture,
) -> (Errors, Mixture) {
    let (error2, agent) = ok(Q::get(parameters, error.clone(), agent_id, &mixture.views));
    let error = cp(parameters, error, error2, 122);
    match agent {
        Some(Agent::Agent(ag)) => {
            let empty_port: IPort = Port {
                site_name: super::ckappa_sig::DUMMY_SITE_NAME,
                site_position: Loc::dummy(),
                site_free: None,
                site_state: Interval {
                    min: Some(DUMMY_STATE_INDEX),
                    max: Some(DUMMY_STATE_INDEX),
                },
            };
            let (error, site) =
                wmap::find_default_without_logs(parameters, error, empty_port, &site_name, &ag.agent_interface);
            let (error, ()) = if super::ckappa_sig::compare_state_index_option_min(Some(state), site.site_state.min).is_lt()
                || super::ckappa_sig::compare_state_index_option_max(site.site_state.max, Some(state)).is_lt()
            {
                warn(parameters, error, (FILE, 139), "", Exn::Exit, ())
            } else {
                (error, ())
            };
            let site = Port {
                site_state: Interval {
                    min: Some(state),
                    max: Some(state),
                },
                ..site
            };
            let (error2, agent_interface) = wmap::overwrite(parameters, error.clone(), site_name, site, &ag.agent_interface);
            let error = cp(parameters, error, error2, 155);
            let ag = ProperAgent { agent_interface, ..ag };
            let (error2, views) = ok(Q::set(parameters, error.clone(), agent_id, Agent::Agent(ag), mixture.views));
            let error = cp(parameters, error, error2, 164);
            (error, Mixture { views, ..mixture })
        }
        _ => warn(parameters, error, (FILE, 171), "", Exn::Exit, mixture),
    }
}

fn add_pointer(
    parameter: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: CSiteName,
    address: SiteAddress,
    mixture: Mixture,
) -> (Errors, Mixture) {
    let (error, old) = ok(Q::unsafe_get(parameter, error, agent_id, &mixture.bonds));
    let old = old.unwrap_or_default();
    let (error2, old2) = wmap::add(parameter, error.clone(), site_name, address, &old);
    let error = cp(parameter, error, error2, 187);
    let (error, bonds) = ok(Q::set(parameter, error, agent_id, old2, mixture.bonds));
    (error, Mixture { bonds, ..mixture })
}

#[allow(clippy::too_many_arguments)]
fn add_link_mixture(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_id: CAgentId,
    site_name: CSiteName,
    agent_id2: CAgentId,
    site_name2: CSiteName,
    mixture: Mixture,
) -> (Errors, Mixture) {
    let (error, agent) = ok(Q::get(parameters, error, agent_id, &mixture.views));
    let (error, agent2) = ok(Q::get(parameters, error, agent_id2, &mixture.views));
    match (agent, agent2) {
        (Some(Agent::Agent(ag)), Some(Agent::Agent(ag2))) => {
            let agent_type = ag.agent_name;
            let (error, _) = handler::string_of_agent(parameters, error, handler, agent_type);
            let agent_type2 = ag2.agent_name;
            let (error, _) = handler::string_of_agent(parameters, error, handler, agent_type2);
            let (error, _) = handler::string_of_site(parameters, error, handler, None, false, agent_type, site_name);
            let (error, _) = handler::string_of_site(parameters, error, handler, None, false, agent_type2, site_name2);
            let (error, state) =
                handler::id_of_binding_type(parameters, error, handler, agent_type, site_name, agent_type2, site_name2);
            let (error, mixture) = add_state(parameters, error, agent_id, site_name, state, mixture);
            let (error, state2) =
                handler::id_of_binding_type(parameters, error, handler, agent_type2, site_name2, agent_type, site_name);
            let (error, mixture) = add_state(parameters, error, agent_id2, site_name2, state2, mixture);
            let site_address = SiteAddress {
                agent_index: agent_id2,
                site: site_name2,
                agent_type: agent_type2,
            };
            let (error, mixture) = add_pointer(parameters, error, agent_id, site_name, site_address, mixture);
            let site_address2 = SiteAddress {
                agent_index: agent_id,
                site: site_name,
                agent_type,
            };
            add_pointer(parameters, error, agent_id2, site_name2, site_address2, mixture)
        }
        _ => warn(parameters, error, (FILE, 274), "", Exn::Exit, mixture),
    }
}

/// `in_progress` (`cckappa_only = true`)
pub struct InProgress<'a> {
    pub fresh_agent_id: CAgentId,
    pub fresh_bond_id: i64,
    pub mixture: Mixture,
    pub kappa_handler: &'a KappaHandler,
}

/// `init ~cckappa_only:true parameters error kappa_handler`
pub fn init<'a>(parameters: &Parameters, error: Errors, kappa_handler: &'a KappaHandler) -> (Errors, InProgress<'a>) {
    let (error, mixture) = preprocess::empty_mixture(parameters, error);
    (
        error,
        InProgress {
            fresh_agent_id: DUMMY_AGENT_ID,
            fresh_bond_id: 0,
            mixture,
            kappa_handler,
        },
    )
}

/// `add_agent parameters error agent_type in_progress`
pub fn add_agent<'a>(
    parameters: &Parameters,
    error: Errors,
    agent_type: CAgentName,
    in_progress: InProgress<'a>,
) -> (Errors, CAgentId, InProgress<'a>) {
    let agent_id = in_progress.fresh_agent_id;
    let (error, mixture) =
        add_agent_mixture(parameters, error, in_progress.kappa_handler, agent_id, agent_type, in_progress.mixture);
    (
        error,
        agent_id,
        InProgress {
            fresh_agent_id: agent_id + 1,
            mixture,
            ..in_progress
        },
    )
}

/// `add_site parameters error agent_id site_name in_progress`
pub fn add_site<'a>(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: CSiteName,
    in_progress: InProgress<'a>,
) -> (Errors, InProgress<'a>) {
    let (error, mixture) =
        add_site_mixture(parameters, error, in_progress.kappa_handler, agent_id, site_name, in_progress.mixture);
    (error, InProgress { mixture, ..in_progress })
}

/// `add_link parameters error agent_id site_name agent_id' site_name' in_progress`
pub fn add_link<'a>(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: CSiteName,
    agent_id2: CAgentId,
    site_name2: CSiteName,
    in_progress: InProgress<'a>,
) -> (Errors, InProgress<'a>) {
    let (error, mixture) = add_link_mixture(
        parameters,
        error,
        in_progress.kappa_handler,
        agent_id,
        site_name,
        agent_id2,
        site_name2,
        in_progress.mixture,
    );
    (
        error,
        InProgress {
            fresh_bond_id: in_progress.fresh_bond_id + 1,
            mixture,
            ..in_progress
        },
    )
}

/// `export in_progress`
pub fn export(in_progress: InProgress<'_>) -> Mixture {
    in_progress.mixture
}
