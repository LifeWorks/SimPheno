//! Port of core/KaSa_rep/reachability_analysis/common_static.ml: the static
//! information shared by the domains (agent names, side effects, bonds,
//! views, modifications), the guard mvbdus and the wake-up relation.
//! OCaml lists are `Vec`s head first.

use crate::common_map;
use crate::mvbdu_api::{self as views_bdu, Mvbdu, MvbduHandler};
use kappa_kasa::frontend::cckappa_sig::{
    Agent, Compil, DiffViews, EnrichedRule, Interval, KappaHandler, Mixture, ProperAgent, Rule,
    SiteAddress, Views,
};
use kappa_kasa::frontend::ckappa_sig::{
    AgentIdMap, AgentRuleMap, AgentSiteMap, AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif, AgentsSiteMap,
    AgentsSiteStateSet, AgentSiteSet, CAgentId, CAgentName, CGuardParameter, CRuleId, CSiteName, CState,
    PairAgentSitesStateSet, PairAgentsSiteStateSet, PairOfStates, RuleAgentMap, RuleMap, RuleSet, SiteMap,
    DUMMY_AGENT_NAME, DUMMY_STATE_INDEX,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_params::exception::{check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif as Q, Storage};
use kappa_toolset::map_wrapper::{map as wmap, proj, set as wset};

const FILE: &str = "core/KaSa_rep/reachability_analysis/common_static.ml";

pub const TRACE: bool = false;

type DiffAgent = ProperAgent<SiteMap<kappa_kasa::frontend::cckappa_sig::Port<Interval<CState>>>>;
type AgentsSiteState = (CAgentId, CAgentName, CSiteName, CState);

/// `modification_views`
#[derive(Clone, Debug, Default)]
pub struct ModificationViews {
    pub store_modified_map: RuleMap<AgentsSiteStateSet>,
    pub store_project_modified_map: RuleMap<AgentSiteSet>,
    pub store_modification_sites: AgentsSiteMap<RuleSet>,
}

/// `test_views`
#[derive(Clone, Debug, Default)]
pub struct TestViews {
    pub store_views_rhs: RuleMap<AgentIdMap<SiteMap<PairOfStates>>>,
    pub store_views_lhs: RuleMap<AgentIdMap<SiteMap<PairOfStates>>>,
    pub store_test_sites: AgentsSiteMap<RuleSet>,
}

/// `half_break_action`
pub type HalfBreakAction = AgentSiteMap<(Vec<i64>, Vec<(CRuleId, PairOfStates)>)>;
/// `remove_action`
pub type RemoveAction = AgentSiteMap<(Vec<i64>, Vec<CRuleId>)>;
/// `potential_side_effect`
pub type PotentialSideEffect = AgentRuleMap<Vec<(AgentsSiteState, (CSiteName, CState))>>;

/// `side_effects_views`
#[derive(Clone, Debug, Default)]
pub struct SideEffectsViews {
    pub store_side_effects: (HalfBreakAction, RemoveAction),
    pub store_potential_side_effects: PotentialSideEffect,
}

/// `binding_views`
#[derive(Clone, Debug, Default)]
pub struct BindingViews {
    pub store_bonds_rhs: RuleMap<PairAgentsSiteStateSet>,
    pub store_bonds_lhs: RuleMap<PairAgentsSiteStateSet>,
    pub store_action_binding: RuleMap<PairAgentsSiteStateSet>,
}

/// the elements of `store_potential_side_effects_per_rule`
pub type PotentialSideEffectPerRule = (AgentsSiteState, (CAgentName, CSiteName, CState));

/// `common_views`
#[derive(Clone, Debug, Default)]
pub struct CommonViews {
    pub store_agent_name: RuleAgentMap<CAgentName>,
    pub store_agent_name_from_pattern: AgentIdMap<CAgentName>,
    pub store_potential_side_effects_per_rule: RuleMap<Vec<PotentialSideEffectPerRule>>,
    pub store_side_effects_views: SideEffectsViews,
    pub store_binding_views: BindingViews,
    pub store_modification: ModificationViews,
    pub store_test: TestViews,
    pub store_test_modification_sites: AgentsSiteMap<RuleSet>,
    pub store_test_modif_map: AgentSiteMap<RuleSet>,
}

/// `init_common_views`
pub fn init_common_views(_parameters: &Parameters, error: Errors) -> (Errors, CommonViews) {
    (error, CommonViews::default())
}

/// `collect_agent_name`
pub fn collect_agent_name(
    parameter: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: RuleAgentMap<CAgentName>,
) -> (Errors, RuleAgentMap<CAgentName>) {
    ok(Q::fold(
        parameter,
        error,
        &mut |parameter, error, agent_id, agent: Agent, store_result: RuleAgentMap<CAgentName>| match agent {
            Agent::Ghost => Ok((error, store_result)),
            Agent::UnknownAgent(..) => Ok(warn(parameter, error, (FILE, 216), "", Exn::Exit, store_result)),
            Agent::DeadAgent(agent, ..) | Agent::Agent(agent) => Ok(wmap::add_or_overwrite(
                parameter,
                error,
                (rule_id, agent_id),
                agent.agent_name,
                &store_result,
            )),
        },
        &rule.rule_lhs.views,
        store_result,
    ))
}

/// `collect_agent_name_from_pattern`
pub fn collect_agent_name_from_pattern(
    parameters: &Parameters,
    error: Errors,
    pattern: &Mixture,
    store_result: AgentIdMap<CAgentName>,
) -> (Errors, AgentIdMap<CAgentName>) {
    ok(Q::fold(
        parameters,
        error,
        &mut |parameters, error, agent_id, agent: Agent, store_result: AgentIdMap<CAgentName>| match agent {
            Agent::Ghost => Ok((error, store_result)),
            Agent::UnknownAgent(..) => Ok(warn(parameters, error, (FILE, 239), "", Exn::Exit, store_result)),
            Agent::DeadAgent(agent, ..) | Agent::Agent(agent) => {
                Ok(wmap::add_or_overwrite(parameters, error, agent_id, agent.agent_name, &store_result))
            }
        },
        &pattern.views,
        store_result,
    ))
}

/// `get_last_entry_in_state_dic`
pub fn get_last_entry_in_state_dic(
    parameters: &Parameters,
    error: Errors,
    (agent_type, site_type): (CAgentName, CSiteName),
    handler: &KappaHandler,
) -> (Errors, CState) {
    type S = AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif;
    let (error, state_dic) = kappa_toolset::misc_sa::unsome(
        ok(S::get(parameters, error, (agent_type, site_type), &handler.states_dic)),
        |error| warn(parameters, error, (FILE, 263), "", Exn::Exit, Dictionary::init()),
    );
    Dictionary::last_entry(parameters, error, &state_dic)
}

/// `get_states_in_handler`
pub fn get_states_in_handler(
    parameter: &Parameters,
    error: Errors,
    add: &SiteAddress,
    handler: &KappaHandler,
    state_op: &Option<Interval<CState>>,
) -> (Errors, PairOfStates) {
    match state_op {
        None => {
            let (error, last_entry) =
                get_last_entry_in_state_dic(parameter, error, (add.agent_type, add.site), handler);
            (error, (Some(1), Some(last_entry)))
        }
        Some(interval) => (error, (interval.min, interval.max)),
    }
}

/// `half_break_action`
pub fn half_break_action(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    half_break: &[(SiteAddress, Option<Interval<CState>>)],
    store_result: HalfBreakAction,
) -> (Errors, HalfBreakAction) {
    let mut acc = (error, store_result);
    for (site_address, state_op) in half_break {
        let (error, store_result) = acc;
        let (error, (state_min, state_max)) =
            get_states_in_handler(parameters, error, site_address, handler, state_op);
        acc = common_map::add_dependency_pair_sites(
            parameters,
            error,
            (site_address.agent_type, site_address.site),
            (rule_id, (state_min, state_max)),
            &store_result,
        );
    }
    let (error, store_result) = acc;
    let store_result = store_result.map(&mut |(l, x)| {
        let mut l = l.clone();
        l.reverse();
        (l, x.clone())
    });
    (error, store_result)
}

/// `remove_action`
pub fn remove_action(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    remove: &[(CAgentId, ProperAgent<SiteMap<kappa_kasa::frontend::cckappa_sig::Port<()>>>, Vec<CSiteName>)],
    store_result: RemoveAction,
) -> (Errors, RemoveAction) {
    let mut acc = (error, store_result);
    for (_agent_index, agent, list_undoc) in remove {
        let agent_type = agent.agent_name;
        for site_type in list_undoc {
            let (error, store_result) = acc;
            acc = common_map::add_dependency_pair_sites(parameters, error, (agent_type, *site_type), rule_id, &store_result);
        }
    }
    let (error, store_result) = acc;
    let store_result = store_result.map(&mut |(l, x)| {
        let mut l = l.clone();
        l.reverse();
        (l, x.clone())
    });
    (error, store_result)
}

/// `collect_side_effects`
pub fn collect_side_effects(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    half_break: &[(SiteAddress, Option<Interval<CState>>)],
    remove: &[(CAgentId, ProperAgent<SiteMap<kappa_kasa::frontend::cckappa_sig::Port<()>>>, Vec<CSiteName>)],
    store_result: (HalfBreakAction, RemoveAction),
) -> (Errors, (HalfBreakAction, RemoveAction)) {
    let (store_half_break_action, store_remove_action) = store_result;
    let (error, store_half_break_action) =
        half_break_action(parameter, error, handler, rule_id, half_break, store_half_break_action);
    let (error, store_remove_action) = remove_action(parameter, error, rule_id, remove, store_remove_action);
    (error, (store_half_break_action, store_remove_action))
}

type PotentialPair = (PotentialSideEffect, PotentialSideEffect);

/// `collect_potential_free_and_bind`
pub fn collect_potential_free_and_bind(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    (agent_id, agent_type, site_type): (CAgentId, CAgentName, CSiteName),
    k: CState,
    store_result: PotentialPair,
) -> (Errors, PotentialPair) {
    match handler::dual(parameter, error, handler, agent_type, site_type, k) {
        (error, None) => (error, store_result),
        (error, Some((agent_type2, site2, state2))) => {
            let (error, store_potential_free) = common_map::add_dependency_pair_sites_rule(
                parameter,
                error,
                (agent_type2, rule_id),
                &[((agent_id, agent_type, site_type, k), (site2, DUMMY_STATE_INDEX))],
                &store_result.0,
            );
            let (error, store_potential_bind) = common_map::add_dependency_pair_sites_rule(
                parameter,
                error,
                (agent_type2, rule_id),
                &[((agent_id, agent_type, site_type, k), (site2, state2))],
                &store_result.1,
            );
            (error, (store_potential_free, store_potential_bind))
        }
    }
}

/// `get_potential_partner`
pub fn get_potential_partner(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    triple: (CAgentId, CAgentName, CSiteName),
    (state_min, state_max): PairOfStates,
    store_result: PotentialPair,
) -> (Errors, PotentialPair) {
    let (error, state_min) = match state_min {
        None => warn(parameter, error, (FILE, 391), "", Exn::Exit, DUMMY_STATE_INDEX),
        Some(i) => (error, i),
    };
    let (error, state_max) = match state_max {
        None => warn(parameter, error, (FILE, 397), "", Exn::Exit, DUMMY_STATE_INDEX),
        Some(i) => (error, i),
    };
    let mut acc = (error, store_result);
    let mut k = state_min;
    while k <= state_max {
        let (error, store_result) = acc;
        acc = collect_potential_free_and_bind(parameter, error, handler, rule_id, triple, k, store_result);
        k += 1;
    }
    acc
}

/// `store_potential_half_break`
pub fn store_potential_half_break(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    half_break: &[(SiteAddress, Option<Interval<CState>>)],
    store_result: PotentialPair,
) -> (Errors, PotentialPair) {
    let mut acc = (error, store_result);
    for (add, state_op) in half_break {
        let (error, store_result) = acc;
        let (error, states) = get_states_in_handler(parameter, error, add, handler, state_op);
        acc = get_potential_partner(
            parameter,
            error,
            handler,
            rule_id,
            (add.agent_index, add.agent_type, add.site),
            states,
            store_result,
        );
    }
    acc
}

/// `store_potential_remove`
pub fn store_potential_remove(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    remove: &[(CAgentId, ProperAgent<SiteMap<kappa_kasa::frontend::cckappa_sig::Port<()>>>, Vec<CSiteName>)],
    store_result: PotentialPair,
) -> (Errors, PotentialPair) {
    let mut acc = (error, store_result);
    for (agent_index, agent, list_undoc) in remove {
        let agent_type = agent.agent_name;
        for site_type in list_undoc {
            let (error, store_result) = acc;
            let (error, is_binding) = handler::is_binding_site(parameter, error, handler, agent_type, *site_type);
            acc = if is_binding {
                let (error, last_entry) =
                    get_last_entry_in_state_dic(parameter, error, (agent_type, *site_type), handler);
                get_potential_partner(
                    parameter,
                    error,
                    handler,
                    rule_id,
                    (*agent_index, agent_type, *site_type),
                    (Some(1), Some(last_entry)),
                    store_result,
                )
            } else {
                (error, store_result)
            };
        }
    }
    acc
}

/// `combine_half_break_and_remove`
pub fn combine_half_break_and_remove(
    parameter: &Parameters,
    error: Errors,
    hb: &PotentialSideEffect,
    remove: &PotentialSideEffect,
    store_result_map: PotentialSideEffect,
) -> (Errors, PotentialSideEffect) {
    wmap::fold2(
        parameter,
        error,
        &mut |parameter, error, key, l1: &Vec<_>, store_result: PotentialSideEffect| {
            common_map::add_dependency_pair_sites_rule(parameter, error, *key, l1, &store_result)
        },
        &mut |parameter, error, key, l2: &Vec<_>, store_result: PotentialSideEffect| {
            common_map::add_dependency_pair_sites_rule(parameter, error, *key, l2, &store_result)
        },
        &mut |parameter, error, key, l1: &Vec<_>, l2: &Vec<_>, store_result: PotentialSideEffect| {
            let mut concat = l1.clone();
            concat.extend(l2.iter().cloned());
            common_map::add_dependency_pair_sites_rule(parameter, error, *key, &concat, &store_result)
        },
        hb,
        remove,
        store_result_map,
    )
}

fn empty_pair() -> PotentialPair {
    (AgentRuleMap::empty(), AgentRuleMap::empty())
}

/// `collect_potential_side_effects_free`
pub fn collect_potential_side_effects_free(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    half_break: &[(SiteAddress, Option<Interval<CState>>)],
    remove: &[(CAgentId, ProperAgent<SiteMap<kappa_kasa::frontend::cckappa_sig::Port<()>>>, Vec<CSiteName>)],
    store_result_map: PotentialSideEffect,
) -> (Errors, PotentialSideEffect) {
    let (error, store_result_hb) = store_potential_half_break(parameter, error, handler, rule_id, half_break, empty_pair());
    let (error, store_result_remove) = store_potential_remove(parameter, error, handler, rule_id, remove, empty_pair());
    combine_half_break_and_remove(parameter, error, &store_result_hb.0, &store_result_remove.0, store_result_map)
}

/// `collect_potential_side_effects_bind`
pub fn collect_potential_side_effects_bind(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    half_break: &[(SiteAddress, Option<Interval<CState>>)],
    remove: &[(CAgentId, ProperAgent<SiteMap<kappa_kasa::frontend::cckappa_sig::Port<()>>>, Vec<CSiteName>)],
    store_result_map: PotentialSideEffect,
) -> (Errors, PotentialSideEffect) {
    let (error, store_result_hb) = store_potential_half_break(parameter, error, handler, rule_id, half_break, empty_pair());
    let (error, store_result_remove) = store_potential_remove(parameter, error, handler, rule_id, remove, empty_pair());
    combine_half_break_and_remove(parameter, error, &store_result_hb.1, &store_result_remove.1, store_result_map)
}

/// `scan_rule_side_effects_views`
pub fn scan_rule_side_effects_views(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: &SideEffectsViews,
) -> (Errors, SideEffectsViews) {
    let (error, store_side_effects) = collect_side_effects(
        parameter,
        error,
        kappa_handler,
        rule_id,
        &rule.actions.half_break,
        &rule.actions.remove,
        store_result.store_side_effects.clone(),
    );
    let (error, store_potential_side_effects) = collect_potential_side_effects_bind(
        parameter,
        error,
        kappa_handler,
        rule_id,
        &rule.actions.half_break,
        &rule.actions.remove,
        store_result.store_potential_side_effects.clone(),
    );
    (
        error,
        SideEffectsViews {
            store_side_effects,
            store_potential_side_effects,
        },
    )
}

/// `collect_agent_type_binding_state`
pub fn collect_agent_type_binding_state(
    parameter: &Parameters,
    error: Errors,
    agent: &Agent,
    site_type: CSiteName,
) -> (Errors, (CAgentName, CState)) {
    match agent {
        Agent::Ghost | Agent::UnknownAgent(..) => (error, (DUMMY_AGENT_NAME, DUMMY_STATE_INDEX)),
        Agent::DeadAgent(..) => warn(parameter, error, (FILE, 563), "", Exn::Exit, (DUMMY_AGENT_NAME, DUMMY_STATE_INDEX)),
        Agent::Agent(agent1) => {
            let agent_type1 = agent1.agent_name;
            let (error, state1) = match agent1.agent_interface.find_option(&site_type) {
                None => warn(parameter, error, (FILE, 573), "", Exn::Exit, DUMMY_STATE_INDEX),
                Some(port) => match (port.site_state.min, port.site_state.max) {
                    (Some(a), Some(b)) if a == b => (error, a),
                    _ => warn(parameter, error, (FILE, 581), "", Exn::Exit, DUMMY_STATE_INDEX),
                },
            };
            (error, (agent_type1, state1))
        }
    }
}

/// `collect_fingerprint_of_binding`
pub fn collect_fingerprint_of_binding(
    parameter: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_type: CSiteName,
    views: &Views,
) -> (Errors, (CAgentName, CState)) {
    let (error, agent_source) = match ok(Q::get(parameter, error, agent_id, views)) {
        (error, None) => warn(parameter, error, (FILE, 593), "", Exn::Exit, Agent::Ghost),
        (error, Some(agent)) => (error, agent),
    };
    collect_agent_type_binding_state(parameter, error, &agent_source, site_type)
}

/// `collect_fingerprint_of_bond`
pub fn collect_fingerprint_of_bond(
    parameter: &Parameters,
    error: Errors,
    site_add: &SiteAddress,
    agent_id: CAgentId,
    site_type_source: CSiteName,
    views: &Views,
) -> (Errors, ((CAgentName, CSiteName, CState), (CAgentName, CSiteName, CState))) {
    let agent_index_target = site_add.agent_index;
    let site_type_target = site_add.site;
    let (error, (agent_type1, state1)) =
        collect_fingerprint_of_binding(parameter, error, agent_id, site_type_source, views);
    let (error, (agent_type2, state2)) =
        collect_fingerprint_of_binding(parameter, error, agent_index_target, site_type_target, views);
    (
        error,
        ((agent_type1, site_type_source, state1), (agent_type2, site_type_target, state2)),
    )
}

/// `collect_bonds_pattern`
pub fn collect_bonds_pattern(
    parameters: &Parameters,
    error: Errors,
    views: &Views,
    bonds: &<Q as Storage>::T<SiteMap<SiteAddress>>,
    store_result: PairAgentsSiteStateSet,
) -> (Errors, PairAgentsSiteStateSet) {
    ok(Q::fold(
        parameters,
        error,
        &mut |parameters, error, agent_id, bonds_map: SiteMap<SiteAddress>, store_result: PairAgentsSiteStateSet| {
            Ok(bonds_map.fold((error, store_result), &mut |site_type_source, site_add, (error, store_result)| {
                let agent_id_target = site_add.agent_index;
                let (error, ((agent_type1, site_type_source, state1), (agent_type2, site_type_target, state2))) =
                    collect_fingerprint_of_bond(parameters, error, site_add, agent_id, *site_type_source, views);
                let (error, new_set) = wset::add_when_not_in(
                    parameters,
                    error,
                    (
                        (agent_id, agent_type1, site_type_source, state1),
                        (agent_id_target, agent_type2, site_type_target, state2),
                    ),
                    &store_result,
                );
                wset::add_when_not_in(
                    parameters,
                    error,
                    (
                        (agent_id_target, agent_type2, site_type_target, state2),
                        (agent_id, agent_type1, site_type_source, state1),
                    ),
                    &new_set,
                )
            }))
        },
        bonds,
        store_result,
    ))
}

/// `collect_bonds`
pub fn collect_bonds(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    views: &Views,
    bonds: &<Q as Storage>::T<SiteMap<SiteAddress>>,
    store_result: &RuleMap<PairAgentsSiteStateSet>,
) -> (Errors, RuleMap<PairAgentsSiteStateSet>) {
    let (error, store_set) = collect_bonds_pattern(parameters, error, views, bonds, PairAgentsSiteStateSet::empty());
    wmap::add_or_overwrite(parameters, error, rule_id, store_set, store_result)
}

/// `collect_action_binding`
pub fn collect_action_binding(
    parameter: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: RuleMap<PairAgentsSiteStateSet>,
) -> (Errors, RuleMap<PairAgentsSiteStateSet>) {
    let mut acc = (error, store_result);
    for (site_add1, site_add2) in &rule.actions.bind {
        let (error, store_result) = acc;
        let agent_id1 = site_add1.agent_index;
        let site_type1 = site_add1.site;
        let agent_id2 = site_add2.agent_index;
        let site_type2 = site_add2.site;
        let (error, (agent_type1, state1)) =
            collect_fingerprint_of_binding(parameter, error, agent_id1, site_type1, &rule.rule_rhs.views);
        let (error, (agent_type2, state2)) =
            collect_fingerprint_of_binding(parameter, error, agent_id2, site_type2, &rule.rule_rhs.views);
        let (error, old_set) = common_map::get_rule_id_map_and_set(
            parameter,
            error,
            rule_id,
            PairAgentsSiteStateSet::empty(),
            &store_result,
        );
        let (error, set) = wset::add_when_not_in(
            parameter,
            error,
            (
                (agent_id1, agent_type1, site_type1, state1),
                (agent_id2, agent_type2, site_type2, state2),
            ),
            &old_set,
        );
        let (error, set) = wset::add_when_not_in(
            parameter,
            error,
            (
                (agent_id2, agent_type2, site_type2, state2),
                (agent_id1, agent_type1, site_type1, state1),
            ),
            &set,
        );
        acc = wmap::add_or_overwrite(parameter, error, rule_id, set, &store_result);
    }
    acc
}

/// `scan_rule_binding_views`
pub fn scan_rule_binding_views(
    parameter: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: &BindingViews,
) -> (Errors, BindingViews) {
    let (error, store_bonds_rhs) = collect_bonds(
        parameter,
        error,
        rule_id,
        &rule.rule_rhs.views,
        &rule.rule_rhs.bonds,
        &store_result.store_bonds_rhs,
    );
    let (error, store_bonds_lhs) = collect_bonds(
        parameter,
        error,
        rule_id,
        &rule.rule_lhs.views,
        &rule.rule_lhs.bonds,
        &store_result.store_bonds_lhs,
    );
    let (error, store_action_binding) =
        collect_action_binding(parameter, error, rule_id, rule, store_result.store_action_binding.clone());
    (
        error,
        BindingViews {
            store_bonds_rhs,
            store_bonds_lhs,
            store_action_binding,
        },
    )
}

/// `collect_views_pattern_aux ?init parameter handler error views store_result`
pub fn collect_views_pattern_aux(
    init: bool,
    parameter: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    views: &Views,
    store_result: AgentIdMap<SiteMap<PairOfStates>>,
) -> (Errors, AgentIdMap<SiteMap<PairOfStates>>) {
    ok(Q::fold(
        parameter,
        error,
        &mut |parameter, error, agent_id, agent: Agent, store_result: AgentIdMap<SiteMap<PairOfStates>>| match agent {
            Agent::Ghost => Ok((error, store_result)),
            Agent::UnknownAgent(..) => Ok(warn(parameter, error, (FILE, 750), "", Exn::Exit, store_result)),
            Agent::DeadAgent(agent, ..) | Agent::Agent(agent) => {
                let (error, site_map) = common_map::collect_site_map_for_views(init, parameter, handler, error, &agent);
                Ok(wmap::add(parameter, error, agent_id, site_map, &store_result))
            }
        },
        views,
        store_result,
    ))
}

/// `collect_test_sites`
pub fn collect_test_sites(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    viewslhs: &Views,
    store_result: AgentsSiteMap<RuleSet>,
) -> (Errors, AgentsSiteMap<RuleSet>) {
    let (error, store_result) = ok(Q::fold(
        parameters,
        error,
        &mut |_parameters, error, agent_id, agent: Agent, store_result: AgentsSiteMap<RuleSet>| match agent {
            Agent::UnknownAgent(..) => Ok(warn(parameters, error, (FILE, 772), "", Exn::Exit, store_result)),
            Agent::Ghost => Ok((error, store_result)),
            Agent::DeadAgent(agent, ..) | Agent::Agent(agent) => {
                let agent_type = agent.agent_name;
                Ok(common_map::collect_sites_map_in_agent_interface(
                    parameters,
                    error,
                    &agent,
                    rule_id,
                    (agent_id, agent_type),
                    store_result,
                ))
            }
        },
        viewslhs,
        store_result,
    ));
    (error, store_result.map(&mut |x| x.clone()))
}

/// `collect_views_aux`
pub fn collect_views_aux(
    parameter: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    rule_id: CRuleId,
    views: &Views,
    store_result: &RuleMap<AgentIdMap<SiteMap<PairOfStates>>>,
) -> (Errors, RuleMap<AgentIdMap<SiteMap<PairOfStates>>>) {
    let (error, old_map) =
        common_map::get_rule_id_map_and_set(parameter, error, rule_id, AgentIdMap::empty(), store_result);
    let (error, map) = collect_views_pattern_aux(false, parameter, handler, error, views, old_map);
    wmap::add_or_overwrite(parameter, error, rule_id, map, store_result)
}

/// `scan_rule_test`
pub fn scan_rule_test(
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: &TestViews,
) -> (Errors, TestViews) {
    let (error, store_views_rhs) =
        collect_views_aux(parameters, handler, error, rule_id, &rule.rule_rhs.views, &store_result.store_views_rhs);
    let (error, store_views_lhs) =
        collect_views_aux(parameters, handler, error, rule_id, &rule.rule_lhs.views, &store_result.store_views_lhs);
    let (error, store_test_sites) =
        collect_test_sites(parameters, error, rule_id, &rule.rule_lhs.views, store_result.store_test_sites.clone());
    (
        error,
        TestViews {
            store_views_rhs,
            store_views_lhs,
            store_test_sites,
        },
    )
}

/// `collect_sites_from_agent_interface`
pub fn collect_sites_from_agent_interface(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_id: CAgentId,
    agent: &ProperAgent<SiteMap<kappa_kasa::frontend::cckappa_sig::Port<Interval<CState>>>>,
    store_result: AgentsSiteStateSet,
) -> (Errors, AgentsSiteStateSet) {
    let agent_type = agent.agent_name;
    agent.agent_interface.fold((error, store_result), &mut |site_type, port, (error, store_result)| {
        let (error, b) = handler::is_counter(parameters, error, kappa_handler, agent_type, *site_type);
        if b {
            (error, store_result)
        } else {
            let (error, state) = match (port.site_state.min, port.site_state.max) {
                (Some(a), Some(b)) if a == b => (error, a),
                _ => warn(parameters, error, (FILE, 847), "", Exn::Exit, DUMMY_STATE_INDEX),
            };
            wset::add_when_not_in(parameters, error, (agent_id, agent_type, *site_type, state), &store_result)
        }
    })
}

/// `collect_modified_map`
pub fn collect_modified_map(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: RuleMap<AgentsSiteStateSet>,
) -> (Errors, RuleMap<AgentsSiteStateSet>) {
    ok(Q::fold(
        parameter,
        error,
        &mut |parameter, error, agent_id, agent: DiffAgent, store_result: RuleMap<AgentsSiteStateSet>| {
            if agent.agent_interface.is_empty() {
                Ok((error, store_result))
            } else {
                let (error, old_set) = common_map::get_rule_id_map_and_set(
                    parameter,
                    error,
                    rule_id,
                    AgentsSiteStateSet::empty(),
                    &store_result,
                );
                let (error, new_set) =
                    collect_sites_from_agent_interface(parameter, error, kappa_handler, agent_id, &agent, old_set);
                Ok(wmap::add_or_overwrite(parameter, error, rule_id, new_set, &store_result))
            }
        },
        &rule.diff_direct,
        store_result,
    ))
}

/// `collect_modification_sites`
pub fn collect_modification_sites(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    diff_direct: &DiffViews,
    store_result: AgentsSiteMap<RuleSet>,
) -> (Errors, AgentsSiteMap<RuleSet>) {
    let (error, store_result) = ok(Q::fold(
        parameters,
        error,
        &mut |parameters, error, agent_id, agent_modif: DiffAgent, store_result: AgentsSiteMap<RuleSet>| {
            if agent_modif.agent_interface.is_empty() {
                Ok((error, store_result))
            } else {
                let agent_type = agent_modif.agent_name;
                Ok(common_map::collect_sites_map_in_agent_interface(
                    parameters,
                    error,
                    &agent_modif,
                    rule_id,
                    (agent_id, agent_type),
                    store_result,
                ))
            }
        },
        diff_direct,
        store_result,
    ));
    (error, store_result.map(&mut |x| x.clone()))
}

/// `store_project_modified_map`
pub fn store_project_modified_map(
    parameter: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    store_modified_map: &RuleMap<AgentsSiteStateSet>,
    store_result: &RuleMap<AgentSiteSet>,
) -> (Errors, RuleMap<AgentSiteSet>) {
    let (error, modified_set) = common_map::get_rule_id_map_and_set(
        parameter,
        error,
        rule_id,
        AgentsSiteStateSet::empty(),
        store_modified_map,
    );
    let (error, project_set) = proj::proj_set(
        &mut |(_, agent_type, site_type, _): &AgentsSiteState| (*agent_type, *site_type),
        parameter,
        error,
        &modified_set,
    );
    wmap::add(parameter, error, rule_id, project_set, store_result)
}

/// `scan_rule_modification`
pub fn scan_rule_modification(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: &ModificationViews,
) -> (Errors, ModificationViews) {
    let (error, store_modified_map) = collect_modified_map(
        parameters,
        error,
        kappa_handler,
        rule_id,
        rule,
        store_result.store_modified_map.clone(),
    );
    let (error, store_project_modified_map) = store_project_modified_map(
        parameters,
        error,
        rule_id,
        &store_modified_map,
        &store_result.store_project_modified_map,
    );
    let (error, store_modification_sites) = collect_modification_sites(
        parameters,
        error,
        rule_id,
        &rule.diff_direct,
        store_result.store_modification_sites.clone(),
    );
    (
        error,
        ModificationViews {
            store_modified_map,
            store_project_modified_map,
            store_modification_sites,
        },
    )
}

/// `collect_test_modification_sites`
pub fn collect_test_modification_sites(
    parameters: &Parameters,
    error: Errors,
    store_modification_map: &AgentsSiteMap<RuleSet>,
    store_test_map: &AgentsSiteMap<RuleSet>,
    store_result: AgentsSiteMap<RuleSet>,
) -> (Errors, AgentsSiteMap<RuleSet>) {
    wmap::fold2(
        parameters,
        error,
        &mut |parameters, error, key, s1: &RuleSet, store_result: AgentsSiteMap<RuleSet>| {
            common_map::add_dependency_triple_sites_rule(parameters, error, *key, s1, &store_result)
        },
        &mut |parameters, error, key, s2: &RuleSet, store_result: AgentsSiteMap<RuleSet>| {
            common_map::add_dependency_triple_sites_rule(parameters, error, *key, s2, &store_result)
        },
        &mut |parameters, error, key, s1: &RuleSet, s2: &RuleSet, store_result: AgentsSiteMap<RuleSet>| {
            let (error2, union) = wset::union(parameters, error.clone(), s1, s2);
            let error = check_point(parameters, error, error2, (FILE, 989), "", Exn::Exit);
            common_map::add_dependency_triple_sites_rule(parameters, error, *key, &union, &store_result)
        },
        store_modification_map,
        store_test_map,
        store_result,
    )
}

/// `scan_rule`
pub fn scan_rule(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: CommonViews,
) -> (Errors, CommonViews) {
    let (error, store_agent_name) =
        collect_agent_name(parameter, error, rule_id, rule, store_result.store_agent_name.clone());
    let (error, store_agent_name_from_pattern) = collect_agent_name_from_pattern(
        parameter,
        error,
        &rule.rule_lhs,
        store_result.store_agent_name_from_pattern.clone(),
    );
    let (error, store_side_effects_views) = scan_rule_side_effects_views(
        parameter,
        error,
        kappa_handler,
        rule_id,
        rule,
        &store_result.store_side_effects_views,
    );
    let (error, store_binding_views) =
        scan_rule_binding_views(parameter, error, rule_id, rule, &store_result.store_binding_views);
    let (error, store_modification) =
        scan_rule_modification(parameter, error, kappa_handler, rule_id, rule, &store_result.store_modification);
    let (error, store_test) = scan_rule_test(parameter, kappa_handler, error, rule_id, rule, &store_result.store_test);
    let (error, store_test_modification_sites) = collect_test_modification_sites(
        parameter,
        error,
        &store_modification.store_modification_sites,
        &store_test.store_test_sites,
        store_result.store_test_modification_sites.clone(),
    );
    let (error, store_test_modif_map) =
        common_map::collect_projection_agent_id_from_triple(parameter, error, &store_test_modification_sites);
    (
        error,
        CommonViews {
            store_agent_name,
            store_agent_name_from_pattern,
            store_side_effects_views,
            store_binding_views,
            store_modification,
            store_test,
            store_test_modification_sites,
            store_test_modif_map,
            ..store_result
        },
    )
}

/// `scan_rule_set`
pub fn scan_rule_set(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    compil: &Compil,
) -> (Errors, CommonViews) {
    let (error, init_common_views) = init_common_views(parameter, error);
    let (error, store_result) = ok(NearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, rule_id, rule: EnrichedRule, store_result: CommonViews| {
            Ok(scan_rule(parameter, error, kappa_handler, rule_id, &rule.e_rule_c_rule, store_result))
        },
        &compil.rules,
        init_common_views,
    ));
    let (error, potential_side_effects_per_rule) = proj::monadic_proj_map_i(
        &mut |_parameter, error, (_, rule_id): &(CAgentName, CRuleId)| (error, *rule_id),
        parameter,
        error,
        &Vec::new(),
        &mut |_parameters,
              error,
              old: &Vec<PotentialSideEffectPerRule>,
              (agent_name, _): &(CAgentName, CRuleId),
              l: &Vec<(AgentsSiteState, (CSiteName, CState))>| {
            let mut new_list = old.clone();
            for (source, (x, y)) in l {
                new_list.insert(0, (*source, (*agent_name, *x, *y)));
            }
            (error, new_list)
        },
        &store_result.store_side_effects_views.store_potential_side_effects,
    );
    (
        error,
        CommonViews {
            store_potential_side_effects_per_rule: potential_side_effects_per_rule,
            ..store_result
        },
    )
}

/// `compute_restriction_mvbdu`
pub fn compute_restriction_mvbdu(
    parameters: &Parameters,
    error: Errors,
    mvbdu_handler: MvbduHandler,
    nr_guard_parameters: CGuardParameter,
    nsites: CSiteName,
) -> (Errors, MvbduHandler, Mvbdu) {
    let guard_p_list = kappa_kasa::frontend::ckappa_sig::get_list_of_guard_parameters(nr_guard_parameters);
    let pair_list: Vec<_> = guard_p_list
        .iter()
        .map(|guard| {
            (
                kappa_kasa::frontend::ckappa_sig::mvbdu_var_of_guard(*guard, nsites),
                (Some(0), Some(1)),
            )
        })
        .collect();
    views_bdu::mvbdu_of_range_list(parameters, mvbdu_handler, error, &pair_list)
}

/// `collect_guard_mvbdus` (a `Rule_setmap.Map`)
pub fn collect_guard_mvbdus(
    parameters: &Parameters,
    error: Errors,
    mvbdu_handler: MvbduHandler,
    compilation: &Compil,
    bdu_restriction: &Mvbdu,
    nsites: CSiteName,
) -> (Errors, MvbduHandler, kappa_ds::map::Map<CRuleId, Mvbdu>) {
    let (error, (mvbdu_handler, guard_mvbdus)) = ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              rule_id,
              rule: EnrichedRule,
              (mvbdu_handler, guard_mvbdus): (MvbduHandler, kappa_ds::map::Map<CRuleId, Mvbdu>)| {
            match &rule.e_rule_c_rule.guard {
                None => Ok((error, (mvbdu_handler, guard_mvbdus))),
                Some(guard) => {
                    let (error, mvbdu_handler, bdu) =
                        views_bdu::guard_to_bdu(parameters, error, mvbdu_handler, guard, bdu_restriction, nsites);
                    Ok((error, (mvbdu_handler, guard_mvbdus.add(rule_id, bdu))))
                }
            }
        },
        &compilation.rules,
        (mvbdu_handler, kappa_ds::map::Map::empty()),
    ));
    (error, mvbdu_handler, guard_mvbdus)
}

/// `site_to_rules_tmp`
pub type SiteToRulesTmp = <AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif as Storage>::T<RuleSet>;
/// `site_to_rules`
pub type SiteToRules = <AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif as Storage>::T<Vec<CRuleId>>;

/// `add_dependency_site_rule`
pub fn add_dependency_site_rule(
    parameter: &Parameters,
    error: Errors,
    agent: CAgentName,
    site: CSiteName,
    rule_id: CRuleId,
    site_to_rules: SiteToRulesTmp,
) -> (Errors, SiteToRulesTmp) {
    type S = AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif;
    let (error, oldset) = match ok(S::unsafe_get(parameter, error, (agent, site), &site_to_rules)) {
        (error, None) => (error, RuleSet::empty()),
        (error, Some(old)) => (error, old),
    };
    let (error, newset) = wset::add_when_not_in(parameter, error, rule_id, &oldset);
    ok(S::set(parameter, error, (agent, site), newset, site_to_rules))
}

/// `empty_site_to_rules`
pub fn empty_site_to_rules<A: Clone>(
    parameter: &Parameters,
    error: Errors,
) -> (Errors, <AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif as Storage>::T<A>) {
    ok(AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif::create(parameter, error, (0, 0)))
}

/// `consolidate_site_rule_dependencies`
pub fn consolidate_site_rule_dependencies(
    parameter: &Parameters,
    error: Errors,
    site_to_rules: &SiteToRulesTmp,
) -> (Errors, SiteToRules) {
    type S = AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif;
    let (error, output) = empty_site_to_rules(parameter, error);
    ok(S::fold(
        parameter,
        error,
        &mut |parameter, error, key, set: RuleSet, output: SiteToRules| {
            let list = set.elements();
            S::set(parameter, error, key, list, output)
        },
        site_to_rules,
        output,
    ))
}

/// `wake_up`
pub fn wake_up(
    parameter: &Parameters,
    error: Errors,
    agent: CAgentName,
    site: CSiteName,
    site_to_rules: &SiteToRules,
) -> (Errors, Vec<CRuleId>) {
    match ok(AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif::unsafe_get(
        parameter,
        error,
        (agent, site),
        site_to_rules,
    )) {
        (error, None) => (error, Vec::new()),
        (error, Some(l)) => (error, l),
    }
}

/// `get_tuple_of_interest`
pub fn get_tuple_of_interest(
    parameters: &Parameters,
    error: Errors,
    agent: CAgentName,
    site: CSiteName,
    map: &AgentSiteMap<PairAgentSitesStateSet>,
) -> (Errors, PairAgentSitesStateSet) {
    match wmap::find_option_without_logs(parameters, error, &(agent, site), map) {
        (error, None) => (error, PairAgentSitesStateSet::empty()),
        (error, Some(s)) => (error, s),
    }
}

