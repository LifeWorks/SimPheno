//! Port of core/KaSa_rep/site_graphs/site_graphs.ml (`Site_graphs.KaSa_site_graph`)
//! and of the signature core/KaSa_rep/site_graphs/kasa_site_graphs_sig.ml
//! (the only implementation is this one, so the signature is not a trait).
//!
//! A site graph keeps two views: the numeric one (`views`, `bonds`) and
//! the `string_version` (agent ids to agent names and, per site name, the
//! optional internal state, binding state and counter range), which is
//! what is printed and exported.

use crate::frontend::cckappa_sig::{max_state_index_option_min, min_state_index_option_max, KappaHandler};
use crate::frontend::ckappa_sig::{
    compare_state_index_option_max, compare_state_index_option_min, site_or_guard_p_of_mvbdu_var, AgentIdMap,
    CAgentId, CAgentName, CMvbduVar, CSiteName, CSiteOrGuardP, CState, SiteDic, SiteMap, SiteType,
    DUMMY_AGENT_ID, DUMMY_AGENT_NAME, DUMMY_SITE_NAME, DUMMY_STATE_INDEX, DUMMY_STATE_INDEX_1,
};
use crate::frontend::handler;
use crate::ok;
use kappa_ds::json::Json;
use kappa_logging::channel::Fmt;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::{check_point, warn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::get_symbols;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::map;
use kappa_toolset::wrapped_modules::LoggedStringMap;
use std::cmp::Ordering;

pub const FILE: &str = "core/KaSa_rep/site_graphs/site_graphs.ml";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

pub type AgentId = CAgentId;
pub type BondIndex = i64;

/// `binding_state`
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingState {
    Free,
    Wildcard,
    BoundToUnknown,
    /// `Binding_type (agent_name, site_name)`
    BindingType(String, String),
    BoundTo(BondIndex),
}

/// the description of a site in the string version: internal state,
/// binding state, counter range
pub type SiteDescr = (Option<String>, Option<BindingState>, Option<(Option<i64>, Option<i64>)>);

/// `agent`: agent name and its sites
pub type Agent = (String, LoggedStringMap<SiteDescr>);

/// `string_version`
pub type StringVersion = AgentIdMap<Agent>;

const AGENT: &str = "agent";
const SITE: &str = "site";
const FREE: &str = "";
const WILDCARD: &str = "?";
const BOND_ID: &str = "bond id";
const BOUND_TO: &str = "bound to";
const BINDING_TYPE: &str = "binding type";

pub fn int_of_bond_index(a: BondIndex) -> i64 {
    a
}

pub fn bond_index_of_int(a: i64) -> BondIndex {
    a
}

/// `binding_state_to_json`
pub fn binding_state_to_json(b: &BindingState) -> Json {
    let assoc = |k: &str, v: Json| Json::Assoc(vec![(k.to_string(), v)]);
    match b {
        BindingState::Free => assoc(FREE, Json::Null),
        BindingState::Wildcard => assoc(WILDCARD, Json::Null),
        BindingState::BoundToUnknown => assoc(BOUND_TO, Json::Null),
        BindingState::BoundTo(i) => assoc(BOND_ID, Json::Int(int_of_bond_index(*i))),
        BindingState::BindingType(agent_name, site_name) => assoc(
            BINDING_TYPE,
            Json::Assoc(vec![
                (AGENT.to_string(), Json::String(agent_name.clone())),
                (SITE.to_string(), Json::String(site_name.clone())),
            ]),
        ),
    }
}

/// `binding_state_of_json` (`Err` carries the `Yojson.Basic.Util.Type_error`
/// message and value)
pub fn binding_state_of_json(json: &Json) -> Result<BindingState, (String, Json)> {
    let bad = |msg: &str| Err((msg.to_string(), json.clone()));
    match json {
        Json::Assoc(l) if l.len() == 1 => {
            let (s, j) = &l[0];
            match j {
                Json::Null if s == FREE => Ok(BindingState::Free),
                Json::Null if s == WILDCARD => Ok(BindingState::Wildcard),
                Json::Null if s == BOUND_TO => Ok(BindingState::BoundToUnknown),
                _ if s == BOND_ID => match j {
                    Json::Int(i) => Ok(BindingState::BoundTo(bond_index_of_int(*i))),
                    _ => bad("wrong binding id"),
                },
                _ if s == BINDING_TYPE => {
                    let get = |k: &str| match j {
                        Json::Assoc(l) => l.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()),
                        _ => None,
                    };
                    match (get(AGENT), get(SITE)) {
                        (Some(Json::String(a)), Some(Json::String(s))) => Ok(BindingState::BindingType(a, s)),
                        _ => bad("binding type"),
                    }
                }
                _ => bad("wrong binding state"),
            }
        }
        _ => bad("wrong binding state"),
    }
}

/// `KaSa_site_graph.t`
#[derive(Debug, Clone, PartialEq)]
pub struct T {
    pub views: AgentIdMap<(CAgentName, SiteMap<(Option<CState>, Option<CState>)>)>,
    pub fresh_agent_id: AgentId,
    pub fresh_bond_id: BondIndex,
    pub bonds: AgentIdMap<SiteMap<BondIndex>>,
    pub string_version: StringVersion,
}

impl Default for T {
    fn default() -> Self {
        empty()
    }
}

pub fn get_string_version(t: &T) -> &StringVersion {
    &t.string_version
}

pub fn set_string_version(s_v: StringVersion, t: &T) -> T {
    T { string_version: s_v, ..t.clone() }
}

/// `empty`
pub fn empty() -> T {
    T {
        views: AgentIdMap::empty(),
        fresh_agent_id: DUMMY_AGENT_ID,
        fresh_bond_id: 1,
        bonds: AgentIdMap::empty(),
        string_version: AgentIdMap::empty(),
    }
}

/// `add_agent parameter error kappa_handler agent_type t`
pub fn add_agent(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_type: CAgentName,
    t: &T,
) -> (Errors, AgentId, T) {
    let (error, agent_string) = handler::translate_agent_gen(
        Some(pos(90)),
        None,
        "unknown agent type",
        parameter,
        error,
        kappa_handler,
        agent_type,
    );
    let agent_id = t.fresh_agent_id;
    let (error2, views) = map::add(
        parameter,
        error.clone(),
        agent_id,
        (agent_type, SiteMap::empty()),
        &t.views,
    );
    let error = check_point(parameter, error, error2, pos(99), "this agent id is already used", Exn::Exit);
    let (error2, string_version) = map::add(
        parameter,
        error.clone(),
        agent_id,
        (agent_string, LoggedStringMap::empty()),
        &t.string_version,
    );
    let error = check_point(parameter, error, error2, pos(108), "this agent id is already used", Exn::Exit);
    (
        error,
        t.fresh_agent_id,
        T {
            fresh_agent_id: t.fresh_agent_id + 1,
            views,
            string_version,
            ..t.clone()
        },
    )
}

/// `has_a_counter parameter error kappa_handler agent_type site`
pub fn has_a_counter(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_type: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    let (error, site) = handler::translate_site(parameter, error, kappa_handler, agent_type, site);
    match site {
        SiteType::Internal(s) | SiteType::Binding(s) => {
            let new_site = SiteType::Counter(s);
            let (error, dic_opt) = ok(NearlyInfImperatif::get(parameter, error, agent_type, &kappa_handler.sites));
            match dic_opt {
                None => warn(parameter, error, pos(132), "", Exn::Exit, false),
                Some(dic) => SiteDic::member(parameter, error, &new_site, &dic),
            }
        }
        SiteType::Counter(_) => warn(parameter, error, pos(135), "", Exn::Exit, false),
    }
}

/// `has_a_binding_state parameter error kappa_handler agent_type site`
pub fn has_a_binding_state(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_type: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    let (error, site) = handler::translate_site(parameter, error, kappa_handler, agent_type, site);
    match site {
        SiteType::Internal(s) | SiteType::Counter(s) => {
            let new_site = SiteType::Binding(s);
            let (error, dic_opt) = ok(NearlyInfImperatif::get(parameter, error, agent_type, &kappa_handler.sites));
            match dic_opt {
                None => warn(parameter, error, pos(149), "", Exn::Exit, false),
                Some(dic) => SiteDic::member(parameter, error, &new_site, &dic),
            }
        }
        SiteType::Binding(_) => warn(parameter, error, pos(152), "", Exn::Exit, false),
    }
}

/// `add_site_or_guard parameter error kappa_handler agent_id site t`
pub fn add_site_or_guard(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CMvbduVar,
    t: &T,
) -> (Errors, T) {
    let nsites = handler::get_nsites(kappa_handler);
    let site_or_guard = site_or_guard_p_of_mvbdu_var(site, nsites);
    let (error, agent_op) = map::find_option(parameter, error, &agent_id, &t.views);
    match agent_op {
        None => warn(parameter, error, pos(163), "unknown agent type", Exn::Exit, t.clone()),
        Some((agent_type, _map)) => {
            let (error2, (agent_string, sitemap)) = map::find_default(
                parameter,
                error.clone(),
                (String::new(), LoggedStringMap::empty()),
                &agent_id,
                &t.string_version,
            );
            let error = check_point(parameter, error, error2, pos(172), "", Exn::Exit);
            let (error2, site_string) = handler::string_of_site_or_guard_contact_map_gen(
                Some(pos(175)),
                None,
                "undefined site",
                parameter,
                error.clone(),
                kappa_handler,
                agent_type,
                site,
            );
            let error = check_point(parameter, error, error2, pos(180), "", Exn::Exit);
            let (error, sitemap) = match site_or_guard {
                CSiteOrGuardP::Site(_) => {
                    let (error, state_opt) = map::find_option_without_logs(parameter, error, &site_string, &sitemap);
                    let state = state_opt.unwrap_or((None, None, None));
                    map::add_or_overwrite(parameter, error, site_string, state, &sitemap)
                }
                CSiteOrGuardP::GuardP(_) => warn(
                    parameter,
                    error,
                    pos(200),
                    "It is not possible to add a guard parameter to the site graph",
                    Exn::Exit,
                    sitemap,
                ),
            };
            let (error2, string_version) = map::overwrite(
                parameter,
                error.clone(),
                agent_id,
                (agent_string, sitemap),
                &t.string_version,
            );
            let error = check_point(parameter, error, error2, pos(210), "", Exn::Exit);
            (error, T { string_version, ..t.clone() })
        }
    }
}

/// `add_state_interv parameter error kappa_handler agent_id site state_min state_max t`
#[allow(clippy::too_many_arguments)]
fn add_state_interv(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CSiteName,
    state_min: Option<CState>,
    state_max: Option<CState>,
    t: &T,
) -> (Errors, T) {
    let (error, agent_op) = map::find_option(parameter, error, &agent_id, &t.views);
    let (agent_type, smap) = match agent_op {
        None => return warn(parameter, error, pos(222), "unknown agent type", Exn::Exit, t.clone()),
        Some(x) => x,
    };
    let (error, site_string) = handler::string_of_site_contact_map_gen(
        Some(pos(226)),
        None,
        "undefined site",
        parameter,
        error,
        kappa_handler,
        agent_type,
        site,
    );
    let (error, b_counter) = handler::is_counter(parameter, error, kappa_handler, agent_type, site);
    let error = if b_counter {
        error
    } else {
        match state_min {
            Some(state_min) => {
                handler::translate_state_gen(
                    Some(pos(240)),
                    None,
                    "undefined site state",
                    parameter,
                    error,
                    kappa_handler,
                    agent_type,
                    site,
                    state_min,
                )
                .0
            }
            None => error,
        }
    };
    let error = if b_counter {
        error
    } else {
        match state_max {
            Some(state_max) => {
                handler::translate_state_gen(
                    Some(pos(255)),
                    None,
                    "undefined site state",
                    parameter,
                    error,
                    kappa_handler,
                    agent_type,
                    site,
                    state_max,
                )
                .0
            }
            None => error,
        }
    };
    let (error, old_asso) = map::find_option_without_logs(parameter, error, &site, &smap);
    let (error, (new_map, range_opt)) = match old_asso {
        None => {
            let (error, m) = map::add(parameter, error, site, (state_min, state_max), &smap);
            (error, (m, Some((state_min, state_max))))
        }
        Some((old_min, old_max)) => {
            if compare_state_index_option_min(old_min, state_min) != Ordering::Greater
                || compare_state_index_option_max(state_max, old_max) != Ordering::Greater
            {
                let new_min = max_state_index_option_min(state_min, old_min);
                let new_max = min_state_index_option_max(state_max, old_max);
                let (error2, m) = map::overwrite(parameter, error.clone(), site, (new_min, new_max), &smap);
                let error = check_point(parameter, error, error2, pos(292), "", Exn::Exit);
                (error, (m, Some((new_min, new_max))))
            } else {
                warn(parameter, error, pos(296), "incompatible states", Exn::Exit, (smap.clone(), None))
            }
        }
    };
    let (error, views) = map::add_or_overwrite(parameter, error, agent_id, (agent_type, new_map), &t.views);
    let (state_min, state_max) = match range_opt {
        None => return (error, t.clone()),
        Some(r) => r,
    };
    let (error, is_binding_site) = handler::is_binding_site(parameter, error, kappa_handler, agent_type, site);
    let (error, (internal_state_string_opt, binding_state_opt, counter_state_opt)) =
        match (state_min == state_max, is_binding_site, b_counter, state_min) {
            (true, true, false, Some(state_min)) => {
                if state_min == DUMMY_STATE_INDEX {
                    (error, (None, Some(BindingState::Free), None))
                } else {
                    let (error, triple_opt) = handler::dual(parameter, error, kappa_handler, agent_type, site, state_min);
                    let (error, (agent_type2, site2)) = match triple_opt {
                        None => warn(parameter, error, pos(326), "", Exn::Exit, (DUMMY_AGENT_NAME, DUMMY_SITE_NAME)),
                        Some((a, s, _)) => (error, (a, s)),
                    };
                    let (error, agent_string2) = handler::translate_agent_gen(
                        Some(pos(332)),
                        None,
                        "unknown agent type",
                        parameter,
                        error,
                        kappa_handler,
                        agent_type2,
                    );
                    let (error, site_string2) =
                        handler::string_of_site_contact_map(parameter, error, kappa_handler, agent_type2, site2);
                    (error, (None, Some(BindingState::BindingType(agent_string2, site_string2)), None))
                }
            }
            (true, false, false, Some(state_min)) => {
                let (error, state_string) =
                    handler::string_of_state(parameter, error, kappa_handler, agent_type, site, state_min);
                (error, (Some(state_string), None, None))
            }
            (false, true, false, _) | (_, true, false, None) => {
                if state_min == Some(DUMMY_STATE_INDEX) {
                    (error, (None, Some(BindingState::Wildcard), None))
                } else {
                    (error, (None, Some(BindingState::BoundToUnknown), None))
                }
            }
            (_, false, true, _) => (error, (None, None, Some((state_min, state_max)))),
            (false, false, false, _) | (_, false, false, None) | (_, true, true, _) => {
                warn(parameter, error, pos(356), "", Exn::Exit, (None, None, None))
            }
        };
    let (error, (agent_string, sitemap)) = map::find_default(
        parameter,
        error,
        (String::new(), LoggedStringMap::empty()),
        &agent_id,
        &t.string_version,
    );
    let (error, (old_state, old_binding, old_counter)) =
        map::find_default_without_logs(parameter, error, (None, None, None), &site_string, &sitemap);
    let new_internal_state = match internal_state_string_opt {
        None => old_state,
        Some(x) => Some(x),
    };
    let new_counter_state = match counter_state_opt {
        None => old_counter,
        Some((inf, sup)) => match old_counter {
            None => Some((inf, sup)),
            // polymorphic max / min on int options (None is the smallest)
            Some((inf2, sup2)) => Some((std::cmp::max(inf, inf2), std::cmp::min(sup, sup2))),
        },
    };
    let new_binding_state = match binding_state_opt {
        None => old_binding,
        Some(_) => binding_state_opt,
    };
    let (error, sitemap) = map::add_or_overwrite(
        parameter,
        error,
        site_string,
        (new_internal_state, new_binding_state, new_counter_state),
        &sitemap,
    );
    let (error2, string_version) =
        map::overwrite(parameter, error.clone(), agent_id, (agent_string, sitemap), &t.string_version);
    let error = check_point(parameter, error, error2, pos(406), "", Exn::Exit);
    (error, T { views, string_version, ..t.clone() })
}

/// `add_state parameter error kappa_handler agent_id site state t`
pub fn add_state(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CSiteName,
    state: CState,
    t: &T,
) -> (Errors, T) {
    add_state_interv(parameter, error, kappa_handler, agent_id, site, Some(state), Some(state), t)
}

/// `add_state_or_guard parameter error kappa_handler agent_id site_or_guard state t`
pub fn add_state_or_guard(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site_or_guard: CMvbduVar,
    state: CState,
    t: &T,
) -> (Errors, T) {
    let nsites = handler::get_nsites(kappa_handler);
    match site_or_guard_p_of_mvbdu_var(site_or_guard, nsites) {
        CSiteOrGuardP::Site(site_name) => add_state(parameter, error, kappa_handler, agent_id, site_name, state, t),
        CSiteOrGuardP::GuardP(_) => warn(
            parameter,
            error,
            pos(422),
            "It is not possible to add a guard parameter to the site graph",
            Exn::Exit,
            t.clone(),
        ),
    }
}

/// `add_counter_range parameter error kappa_handler agent_id site ?inf ?sup t`
#[allow(clippy::too_many_arguments)]
pub fn add_counter_range(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CSiteName,
    inf: Option<i64>,
    sup: Option<i64>,
    t: &T,
) -> (Errors, T) {
    add_state_interv(parameter, error, kappa_handler, agent_id, site, inf, sup, t)
}

fn agent_type_of(parameter: &Parameters, error: Errors, agent_id: AgentId, t: &T) -> (Errors, CAgentName) {
    let (error, (agent_type, _)) =
        map::find_default(parameter, error, (DUMMY_AGENT_NAME, SiteMap::empty()), &agent_id, &t.views);
    (error, agent_type)
}

/// `add_bound_to_unknown parameter error kappa_handler agent_id site t`
pub fn add_bound_to_unknown(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CSiteName,
    t: &T,
) -> (Errors, T) {
    let (error, agent_type) = agent_type_of(parameter, error, agent_id, t);
    let (error, state_max) = handler::last_state_of_site(parameter, error, kappa_handler, agent_type, site);
    add_state_interv(
        parameter,
        error,
        kappa_handler,
        agent_id,
        site,
        Some(DUMMY_STATE_INDEX_1),
        Some(state_max),
        t,
    )
}

fn add_bond_to(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CSiteName,
    bond_id: BondIndex,
    t: &T,
) -> (Errors, T) {
    let (error, agent_type) = agent_type_of(parameter, error, agent_id, t);
    let (error, old_site_map) = map::find_default_without_logs(parameter, error, SiteMap::empty(), &agent_id, &t.bonds);
    let (error, new_site_map) = map::add(parameter, error, site, bond_id, &old_site_map);
    let (error2, new_bonds) = map::add_or_overwrite(parameter, error.clone(), agent_id, new_site_map, &t.bonds);
    let error = check_point(parameter, error, error2, pos(471), "", Exn::Exit);
    let (error, (agent_string, old_site_map)) = map::find_default(
        parameter,
        error,
        (String::new(), LoggedStringMap::empty()),
        &agent_id,
        &t.string_version,
    );
    let (error, site_string) = handler::string_of_site_contact_map(parameter, error, kappa_handler, agent_type, site);
    let (error, (old_internal, _old_binding, old_counter)) =
        map::find_default_without_logs(parameter, error, (None, None, None), &site_string, &old_site_map);
    let (error, new_site_map) = map::add_or_overwrite(
        parameter,
        error,
        site_string,
        (old_internal, Some(BindingState::BoundTo(bond_id)), old_counter),
        &old_site_map,
    );
    let (error2, string_version) =
        map::overwrite(parameter, error.clone(), agent_id, (agent_string, new_site_map), &t.string_version);
    let error = check_point(parameter, error, error2, pos(498), "", Exn::Exit);
    (error, T { bonds: new_bonds, string_version, ..t.clone() })
}

/// `add_bond_type parameter error kappa_handler agent_id site agent_name' site' t`
#[allow(clippy::too_many_arguments)]
pub fn add_bond_type(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CSiteName,
    agent_name2: CAgentName,
    site2: CSiteName,
    t: &T,
) -> (Errors, T) {
    let (error, agent_type) = agent_type_of(parameter, error, agent_id, t);
    let (error, state_id) =
        handler::id_of_binding_type(parameter, error, kappa_handler, agent_type, site, agent_name2, site2);
    add_state(parameter, error, kappa_handler, agent_id, site, state_id, t)
}

/// `add_bond parameter error kappa_handler agent_id site agent_id' site' t`
#[allow(clippy::too_many_arguments)]
pub fn add_bond(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: AgentId,
    site: CSiteName,
    agent_id2: AgentId,
    site2: CSiteName,
    t: &T,
) -> (Errors, T) {
    let bond_id = t.fresh_bond_id;
    let error_ref = error.clone();
    let (error, agent_type) = agent_type_of(parameter, error, agent_id, t);
    let (error, agent_type2) = agent_type_of(parameter, error, agent_id2, t);
    let (error, state_id) =
        handler::id_of_binding_type(parameter, error, kappa_handler, agent_type, site, agent_type2, site2);
    let (error, state_id2) =
        handler::id_of_binding_type(parameter, error, kappa_handler, agent_type2, site2, agent_type, site);
    let (error, t) = add_state(parameter, error, kappa_handler, agent_id, site, state_id, t);
    let (error, t) = add_state(parameter, error, kappa_handler, agent_id2, site2, state_id2, &t);
    if error.ptr_eq(&error_ref) {
        let (error, t) = add_bond_to(parameter, error, kappa_handler, agent_id, site, bond_id, &t);
        let (error, t) = add_bond_to(parameter, error, kappa_handler, agent_id2, site2, bond_id, &t);
        let fresh_bond_id = t.fresh_bond_id + 1;
        (error, T { fresh_bond_id, ..t })
    } else {
        warn(parameter, error, pos(551), "incompatible binding states", Exn::Exit, t)
    }
}

/// `print_agent logger parameter error agent_string site_map bool`
pub fn print_agent(
    logger: &Logger,
    parameter: &Parameters,
    error: Errors,
    agent_string: &str,
    site_map: &LoggedStringMap<SiteDescr>,
    bool: bool,
) -> Errors {
    let sy = get_symbols(parameter);
    if bool {
        lfprintf!(logger, "%s", sy.site_sep.0);
    }
    lfprintf!(logger, "%s%s", agent_string, sy.agent_open);
    site_map.fold(false, &mut |site_string, (internal, binding, counter), bool| {
        if bool {
            lfprintf!(logger, "%s", sy.site_sep.0);
        }
        lfprintf!(logger, "%s", site_string.as_str());
        if let Some(s) = internal {
            lfprintf!(
                logger,
                "%s%s%s%s",
                sy.open_internal_state,
                sy.internal_state_symbol,
                s.as_str(),
                sy.close_internal_state
            );
        }
        match binding {
            None => lfprintf!(logger, "%s", sy.missing_binding_state),
            Some(BindingState::Free) => {
                lfprintf!(logger, "%s%s%s", sy.open_binding_state, sy.free, sy.close_binding_state)
            }
            Some(BindingState::Wildcard) => {
                lfprintf!(logger, "%s%s%s", sy.open_binding_state, sy.link_to_any, sy.close_binding_state)
            }
            Some(BindingState::BoundToUnknown) => {
                lfprintf!(logger, "%s%s%s", sy.open_binding_state, sy.link_to_some, sy.close_binding_state)
            }
            Some(BindingState::BoundTo(int)) => lfprintf!(
                logger,
                "%s%s%i%s",
                sy.open_binding_state,
                sy.bound,
                *int,
                sy.close_binding_state
            ),
            Some(BindingState::BindingType(agent_name, site_name)) => {
                let binding = handler::string_of_binding_type(sy.btype_sep, agent_name, site_name);
                lfprintf!(
                    logger,
                    "%s%s%s%s",
                    sy.open_binding_state,
                    sy.bound,
                    binding.as_str(),
                    sy.close_binding_state
                )
            }
        }
        match counter {
            None | Some((None, None)) => {}
            Some((None, Some(i))) => lfprintf!(
                logger,
                ":%s%s%s%i%s",
                sy.open_int_interval_infinity,
                sy.minus_infinity,
                sy.int_interval_separator,
                *i,
                sy.close_int_interval_inclusive
            ),
            Some((Some(i), None)) => lfprintf!(
                logger,
                ":%s%i%s%s%s",
                sy.open_int_interval_inclusive,
                *i,
                sy.int_interval_separator,
                sy.plus_infinity,
                sy.close_int_interval_infinity
            ),
            Some((Some(i), Some(j))) => lfprintf!(
                logger,
                ":%s%i%s%i%s",
                sy.open_int_interval_inclusive,
                *i,
                sy.int_interval_separator,
                *j,
                sy.close_int_interval_inclusive
            ),
        }
        true
    });
    lfprintf!(logger, "%s", sy.agent_close);
    error
}

/// `print logger parameter error t`
pub fn print(logger: &Logger, parameter: &Parameters, error: Errors, t: &T) -> Errors {
    print_string_version(logger, parameter, error, &t.string_version)
}

/// `print` on a string version
pub fn print_string_version(logger: &Logger, parameter: &Parameters, error: Errors, sv: &StringVersion) -> Errors {
    sv.fold((error, false), &mut |_, (agent_string, site_map), (error, bool)| {
        (print_agent(logger, parameter, error, agent_string, site_map, bool), true)
    })
    .0
}

/// `print_list logger parameter error kappa_handler list`
pub fn print_list(
    logger: &Logger,
    parameter: &Parameters,
    error: Errors,
    _kappa_handler: &KappaHandler,
    list: &[T],
) -> Errors {
    match list {
        [] => error,
        [a] => print(logger, parameter, error, a),
        _ => {
            let sy = get_symbols(parameter);
            lfprintf!(logger, "%s ", sy.open_binding_state);
            let (error, _) = list.iter().fold((error, false), |(error, bool), pattern| {
                if bool {
                    lfprintf!(logger, " v ");
                }
                (print(logger, parameter, error, pattern), true)
            });
            lfprintf!(logger, " %s", sy.close_binding_state);
            error
        }
    }
}

/// `to_string parameters error t`
pub fn to_string(parameters: &Parameters, error: Errors, t: &T) -> (Errors, String) {
    let fmt = Fmt::buffer();
    let logger = loggers::open_logger_from_formatter(None, &fmt);
    let error = print(&logger, parameters, error, t);
    fmt.print_flush();
    (error, ocaml_compat::ostr::of_bytes(&fmt.contents()))
}
