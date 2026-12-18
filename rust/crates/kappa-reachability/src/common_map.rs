//! Port of core/KaSa_rep/reachability_analysis/common_map.ml. OCaml lists
//! are `Vec`s head first.

use kappa_kasa::frontend::cckappa_sig::{IntervalAgent, KappaHandler, ProperAgent};
use kappa_kasa::frontend::ckappa_sig::{
    AgentSiteMap, AgentSiteOrGuardMap, AgentRuleMap, AgentsSiteMap, CAgentId, CAgentName, CMvbduVar, CRuleId,
    CSiteName, CSiteOrGuardP, CState, MvbduVarMap, RuleSet, SiteMap, SiteOrGuardMap, SiteOrGuardSet,
    DUMMY_SITE_NAME, DUMMY_STATE_INDEX,
};
use kappa_kasa::frontend::handler;
use kappa_params::exception::check_point;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::map_wrapper::{map as wmap, proj, set as wset};

const FILE: &str = "core/KaSa_rep/reachability_analysis/common_map.ml";

pub const TRACE: bool = false;

/// `get_list_from_agent_site`
pub fn get_list_from_agent_site<V: Clone>(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentName, CSiteOrGuardP),
    store_result: &AgentSiteOrGuardMap<Vec<V>>,
) -> (Errors, Vec<V>) {
    match wmap::find_option_without_logs(parameters, error, &key, store_result) {
        (error, None) => (error, Vec::new()),
        (error, Some(l)) => (error, l),
    }
}

/// `add_dependency_pair_sites_cv`
pub fn add_dependency_pair_sites_cv<V: Clone>(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentName, CSiteOrGuardP),
    cv_id: V,
    store_result: &AgentSiteOrGuardMap<Vec<V>>,
) -> (Errors, AgentSiteOrGuardMap<Vec<V>>) {
    let (error, mut old) = get_list_from_agent_site(parameters, error, key, store_result);
    old.insert(0, cv_id);
    wmap::add_or_overwrite(parameters, error, key, old, store_result)
}

/// `add_dependency_pair_sites`
pub fn add_dependency_pair_sites<L: Clone, X: Clone>(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentName, CSiteName),
    x: X,
    store_result: &AgentSiteMap<(Vec<L>, Vec<X>)>,
) -> (Errors, AgentSiteMap<(Vec<L>, Vec<X>)>) {
    let (error, (l, mut old)) = match wmap::find_option_without_logs(parameters, error, &key, store_result) {
        (error, None) => (error, (Vec::new(), Vec::new())),
        (error, Some(p)) => (error, p),
    };
    old.insert(0, x);
    wmap::add_or_overwrite(parameters, error, key, (l, old), store_result)
}

/// `add_dependency_pair_sites_rule` (`l @ old`)
pub fn add_dependency_pair_sites_rule<V: Clone>(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentName, CRuleId),
    l: &[V],
    store_result: &AgentRuleMap<Vec<V>>,
) -> (Errors, AgentRuleMap<Vec<V>>) {
    let (error, old) = match wmap::find_option_without_logs(parameters, error, &key, store_result) {
        (error, None) => (error, Vec::new()),
        (error, Some(l)) => (error, l),
    };
    let mut new_list = l.to_vec();
    new_list.extend(old);
    wmap::add_or_overwrite(parameters, error, key, new_list, store_result)
}

/// `add_dependency_triple_sites_rule`
pub fn add_dependency_triple_sites_rule(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentId, CAgentName, CSiteName),
    rule_id_set: &RuleSet,
    store_result: &AgentsSiteMap<RuleSet>,
) -> (Errors, AgentsSiteMap<RuleSet>) {
    let (error, old) = match wmap::find_option_without_logs(parameters, error, &key, store_result) {
        (error, None) => (error, RuleSet::empty()),
        (error, Some(s)) => (error, s),
    };
    let (error2, union) = wset::union(parameters, error.clone(), &old, rule_id_set);
    let error = check_point(parameters, error, error2, (FILE, 101), "", Exn::Exit);
    wmap::add_or_overwrite(parameters, error, key, union, store_result)
}

/// `add_triple_agents_site_rule`
pub fn add_triple_agents_site_rule(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentId, CAgentName, CSiteName),
    rule_id: CRuleId,
    store_result: &AgentsSiteMap<RuleSet>,
) -> (Errors, AgentsSiteMap<RuleSet>) {
    let (error2, current_set) = wset::add(parameters, error.clone(), rule_id, &RuleSet::empty());
    let error = check_point(parameters, error, error2, (FILE, 119), "", Exn::Exit);
    wmap::add_or_overwrite(parameters, error, key, current_set, store_result)
}

/// `collect_projection_agent_id_from_triple`
pub fn collect_projection_agent_id_from_triple(
    parameters: &Parameters,
    error: Errors,
    store_result: &AgentsSiteMap<RuleSet>,
) -> (Errors, AgentSiteMap<RuleSet>) {
    proj::monadic_proj_map(
        &mut |_parameters, error, (_agent_id, agent_type, site_type): &(CAgentId, CAgentName, CSiteName)| {
            (error, (*agent_type, *site_type))
        },
        parameters,
        error,
        &RuleSet::empty(),
        &mut |parameters, error, s1: &RuleSet, s2: &RuleSet| {
            let (error2, new_set) = wset::union(parameters, error.clone(), s1, s2);
            let error = check_point(parameters, error, error2, (FILE, 142), "", Exn::Exit);
            (error, new_set)
        },
        store_result,
    )
}

pub fn project_second_site<B: Clone, C: Clone, D, E: Clone>((b, c, _, e): &(B, C, D, E)) -> (B, C, E) {
    (b.clone(), c.clone(), e.clone())
}
pub fn project_second_site_state<B: Clone, C: Clone, D, E>((b, c, _, _): &(B, C, D, E)) -> (B, C) {
    (b.clone(), c.clone())
}
pub fn project_first_site_state<B: Clone, C, D: Clone, E>((b, _, d, _): &(B, C, D, E)) -> (B, D) {
    (b.clone(), d.clone())
}
pub fn project_state<B: Clone, C: Clone, D>((b, c, _): &(B, C, D)) -> (B, C) {
    (b.clone(), c.clone())
}

/// `get_rule_id_map_and_set`
pub fn get_rule_id_map_and_set<V: Clone>(
    parameter: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    empty: V,
    store_result: &kappa_kasa::frontend::ckappa_sig::RuleMap<V>,
) -> (Errors, V) {
    match wmap::find_option_without_logs(parameter, error, &rule_id, store_result) {
        (error, None) => (error, empty),
        (error, Some(s)) => (error, s),
    }
}

/// `get_agent_id`
pub fn get_agent_id<V: Clone>(
    parameter: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    empty: V,
    store_result: &kappa_kasa::frontend::ckappa_sig::AgentIdMap<V>,
) -> (Errors, V) {
    match wmap::find_option_without_logs(parameter, error, &agent_id, store_result) {
        (error, None) => (error, empty),
        (error, Some(s)) => (error, s),
    }
}

/// `get_agent_type`
pub fn get_agent_type<V: Clone>(
    parameters: &Parameters,
    error: Errors,
    agent_type: CAgentName,
    empty: V,
    store_result: &kappa_kasa::frontend::ckappa_sig::AgentMap<V>,
) -> (Errors, V) {
    match wmap::find_option_without_logs(parameters, error, &agent_type, store_result) {
        (error, None) => (error, empty),
        (error, Some(l)) => (error, l),
    }
}

/// `list2set`
pub fn list2set(parameters: &Parameters, error: Errors, list: &[CSiteOrGuardP]) -> (Errors, SiteOrGuardSet) {
    let mut acc = (error.clone(), SiteOrGuardSet::empty());
    for elt in list {
        let (e, s) = acc;
        acc = wset::add(parameters, e, *elt, &s);
    }
    let (error2, set) = acc;
    let error = check_point(parameters, error, error2, (FILE, 205), "", Exn::Exit);
    (error, set)
}

/// `new_index_pair_map`
pub fn new_index_pair_map(
    parameters: &Parameters,
    error: Errors,
    l: &[CSiteOrGuardP],
) -> (Errors, (SiteOrGuardMap<CMvbduVar>, MvbduVarMap<CSiteOrGuardP>)) {
    let mut map1 = SiteOrGuardMap::empty();
    let mut map2 = MvbduVarMap::empty();
    let mut error2 = error.clone();
    for (k, h) in (1 as CMvbduVar..).zip(l.iter()) {
        let (e, m1) = wmap::add(parameters, error2, *h, k, &map1);
        let (e, m2) = wmap::add(parameters, e, k, *h, &map2);
        error2 = e;
        map1 = m1;
        map2 = m2;
    }
    let error = check_point(parameters, error, error2, (FILE, 233), "", Exn::Exit);
    (error, (map1, map2))
}

/// `collect_sites_map_in_agent_interface`
pub fn collect_sites_map_in_agent_interface<I>(
    parameters: &Parameters,
    error: Errors,
    agent: &ProperAgent<SiteMap<I>>,
    rule_id: CRuleId,
    (agent_id, agent_type): (CAgentId, CAgentName),
    store_result: AgentsSiteMap<RuleSet>,
) -> (Errors, AgentsSiteMap<RuleSet>)
where
    I: Clone,
{
    agent.agent_interface.fold((error, store_result), &mut |site_type, _, (error, store_result)| {
        add_triple_agents_site_rule(parameters, error, (agent_id, agent_type, *site_type), rule_id, &store_result)
    })
}

/// `collect_site_map_for_views ?init parameters handler error agent`
pub fn collect_site_map_for_views(
    init: bool,
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    agent: &IntervalAgent,
) -> (Errors, SiteMap<(Option<CState>, Option<CState>)>) {
    let (error, last_site) = handler::last_site_of_agent(parameters, error, handler, agent.agent_name);
    let (error, site_map) = if init {
        let mut output = (error, SiteMap::empty());
        let mut k = last_site;
        while k >= DUMMY_SITE_NAME {
            let (e, m) = output;
            output = wmap::add(parameters, e, k, (Some(DUMMY_STATE_INDEX), Some(DUMMY_STATE_INDEX)), &m);
            k -= 1;
        }
        output
    } else {
        (error, SiteMap::empty())
    };
    agent.agent_interface.fold((error, site_map), &mut |site_type, port, (error, store_map)| {
        let state_max = port.site_state.max;
        let state_min = port.site_state.min;
        wmap::add_or_overwrite(parameters, error, *site_type, (state_min, state_max), &store_map)
    })
}
