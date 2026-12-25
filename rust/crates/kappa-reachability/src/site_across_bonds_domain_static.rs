//! Port of core/KaSa_rep/reachability_analysis/site_across_bonds_domain_static.ml:
//! the static information of the sites-across-bonds domain (potential
//! tuple pairs and their partitions).

use crate::common_map;
use crate::site_across_bonds_domain_type::{
    self as ty, AgentSiteMap, PairAgentSiteStateMap, PairAgentSitesPStatesSet, PairAgentSitesStateSet,
};
use kappa_kasa::frontend::cckappa_sig::KappaHandler;
use kappa_kasa::frontend::ckappa_sig::{
    AgentIdMap, CAgentId, CAgentName, CRuleId, CSiteName, CState, PairAgentsSiteStateSet, PairOfStates, RuleMap,
    SiteMap,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::frontend::ckappa_sig::views_bdu;
use kappa_params::exception::{check_point, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::map_wrapper::{map, proj, set};

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/site_across_bonds_domain_static.ml";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

pub const LOCAL_TRACE: bool = false;

/// `potential_tuple_pair_views`
#[derive(Debug, Clone, Default)]
pub struct PotentialTuplePairViews {
    pub store_potential_tuple_pair: PairAgentSitesStateSet,
    pub store_potential_tuple_pair_lhs: RuleMap<PairAgentSitesPStatesSet>,
    pub store_potential_tuple_pair_rule_rhs: RuleMap<PairAgentSitesStateSet>,
}

/// `potential_tuple_pair_creation_bonds`
#[derive(Debug, Clone, Default)]
pub struct PotentialTuplePairCreationBonds {
    pub store_partition_created_bonds_map: PairAgentSiteStateMap<PairAgentSitesStateSet>,
    pub store_partition_created_bonds_map_1: AgentSiteMap<PairAgentSitesStateSet>,
    pub store_partition_created_bonds_map_2: AgentSiteMap<PairAgentSitesStateSet>,
    pub store_rule_partition_created_bonds_map_1: RuleMap<PairAgentSitesStateSet>,
    pub store_rule_partition_created_bonds_map_2: RuleMap<PairAgentSitesStateSet>,
}

/// `potential_tuple_pair_modification`
#[derive(Debug, Clone, Default)]
pub struct PotentialTuplePairModification {
    pub store_partition_modified_map_1: AgentSiteMap<PairAgentSitesStateSet>,
    pub store_partition_modified_map_2: AgentSiteMap<PairAgentSitesStateSet>,
    pub store_rule_partition_modified_map_1: RuleMap<PairAgentSitesStateSet>,
    pub store_rule_partition_modified_map_2: RuleMap<PairAgentSitesStateSet>,
}

/// `basic_static_information`
#[derive(Debug, Clone, Default)]
pub struct BasicStaticInformation {
    pub store_potential_tuple_pair_views: PotentialTuplePairViews,
    pub store_potential_tuple_pair_creation_bonds: PotentialTuplePairCreationBonds,
    pub store_potential_tuple_pair_modification: PotentialTuplePairModification,
}

/// `init_basic_static_information`
pub fn init_basic_static_information() -> BasicStaticInformation {
    BasicStaticInformation::default()
}

type Single = (CAgentId, CAgentName, CSiteName, CState);
type Views = AgentIdMap<SiteMap<PairOfStates>>;

/// `collect_tuple`: the list is built by pushing on the front
pub fn collect_tuple(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    (agent_id, agent_type, site_type, state): &Single,
    views_set: &Views,
    current_list: Vec<ty::AgentSitesState>,
) -> (Errors, Vec<ty::AgentSitesState>) {
    let (error, b) = handler::is_counter(parameters, error, kappa_handler, *agent_type, *site_type);
    if b {
        return (error, current_list);
    }
    let (error, site_map) = common_map::get_agent_id(parameters, error, *agent_id, SiteMap::empty(), views_set);
    site_map.fold((error, current_list), &mut |site_type_v, _pair, (error, mut current_list)| {
        if site_type != site_type_v {
            let (error, b) = handler::is_counter(parameters, error, kappa_handler, *agent_type, *site_type_v);
            if b {
                (error, current_list)
            } else {
                current_list.insert(0, (*agent_type, *site_type, *site_type_v, *state));
                (error, current_list)
            }
        } else {
            (error, current_list)
        }
    })
}

/// `collect_tuples`
pub fn collect_tuples(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    (agent_id, agent_type, site_type, state): &Single,
    views_set: &Views,
    current_list: Vec<ty::AgentSitesPStates>,
) -> (Errors, Vec<ty::AgentSitesPStates>) {
    let (error, b) = handler::is_counter(parameters, error, kappa_handler, *agent_type, *site_type);
    if b {
        return (error, current_list);
    }
    let (error, site_map) = common_map::get_agent_id(parameters, error, *agent_id, SiteMap::empty(), views_set);
    site_map.fold((error, current_list), &mut |site_type_v, pair_of_state_v, (error, mut current_list)| {
        if site_type != site_type_v {
            let (error, b) = handler::is_counter(parameters, error, kappa_handler, *agent_type, *site_type_v);
            if b {
                (error, current_list)
            } else {
                current_list.insert(0, (*agent_type, *site_type, *site_type_v, *state, *pair_of_state_v));
                (error, current_list)
            }
        } else {
            (error, current_list)
        }
    })
}

/// `store_set parameters error fst_list snd_list store_result`
pub fn store_set(
    parameters: &Parameters,
    error: Errors,
    fst_list: &[ty::AgentSitesPStates],
    snd_list: &[ty::AgentSitesPStates],
    store_result: PairAgentSitesPStatesSet,
) -> (Errors, PairAgentSitesPStatesSet) {
    fst_list.iter().fold((error, store_result), |(error, store_result), x| {
        snd_list.iter().fold((error, store_result), |(error, store_result), y| {
            set::add_when_not_in(parameters, error, (*x, *y), &store_result)
        })
    })
}

/// `collect_potential_tuple_pair`
pub fn collect_potential_tuple_pair(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule_id: CRuleId,
    store_bonds_rhs: &RuleMap<PairAgentsSiteStateSet>,
    store_views_rhs: &RuleMap<Views>,
    store_result: PairAgentSitesStateSet,
) -> (Errors, PairAgentSitesStateSet) {
    let (error, bonds_set) =
        common_map::get_rule_id_map_and_set(parameters, error, rule_id, PairAgentsSiteStateSet::empty(), store_bonds_rhs);
    let (error, views_set) =
        common_map::get_rule_id_map_and_set(parameters, error, rule_id, AgentIdMap::empty(), store_views_rhs);
    bonds_set.fold(
        |(x, y), (error, store_result)| {
            let (error, fst_list) = collect_tuple(parameters, error, kappa_handler, x, &views_set, Vec::new());
            let (error, snd_list) = collect_tuple(parameters, error, kappa_handler, y, &views_set, Vec::new());
            fst_list.iter().fold((error, store_result), |(error, store_result), x| {
                snd_list.iter().fold((error, store_result), |(error, store_result), y| {
                    set::add_when_not_in(parameters, error, (*x, *y), &store_result)
                })
            })
        },
        (error, store_result),
    )
}

/// `collect_potential_tuple_pair_rule_rhs`
pub fn collect_potential_tuple_pair_rule_rhs(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    store_potential_tuple_pair_rhs: PairAgentSitesStateSet,
    store_result: &RuleMap<PairAgentSitesStateSet>,
) -> (Errors, RuleMap<PairAgentSitesStateSet>) {
    map::add(parameters, error, rule_id, store_potential_tuple_pair_rhs, store_result)
}

/// `build_potential_tuple_pair_set`
pub fn build_potential_tuple_pair_set(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    bonds_set: &PairAgentsSiteStateSet,
    views_map: &Views,
) -> (Errors, PairAgentSitesPStatesSet) {
    bonds_set.fold(
        |(x, y), (error, store_result)| {
            let (error, fst_list) = collect_tuples(parameters, error, kappa_handler, x, views_map, Vec::new());
            let (error, snd_list) = collect_tuples(parameters, error, kappa_handler, y, views_map, Vec::new());
            store_set(parameters, error, &fst_list, &snd_list, store_result)
        },
        (error, PairAgentSitesPStatesSet::empty()),
    )
}

/// `collect_potential_tuple_pair_lhs`
pub fn collect_potential_tuple_pair_lhs(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule_id: CRuleId,
    store_bonds_lhs: &RuleMap<PairAgentsSiteStateSet>,
    store_views_lhs: &RuleMap<Views>,
    store_result: &RuleMap<PairAgentSitesPStatesSet>,
) -> (Errors, RuleMap<PairAgentSitesPStatesSet>) {
    let (error, bonds_lhs_set) =
        common_map::get_rule_id_map_and_set(parameters, error, rule_id, PairAgentsSiteStateSet::empty(), store_bonds_lhs);
    let (error, views_lhs_map) =
        common_map::get_rule_id_map_and_set(parameters, error, rule_id, AgentIdMap::empty(), store_views_lhs);
    let (error, pair_set) =
        build_potential_tuple_pair_set(parameters, error, kappa_handler, &bonds_lhs_set, &views_lhs_map);
    map::add(parameters, error, rule_id, pair_set, store_result)
}

/// `collect_partition_created_bonds_map`
pub fn collect_partition_created_bonds_map(
    parameters: &Parameters,
    error: Errors,
    store_potential_tuple_pair_set: &PairAgentSitesStateSet,
) -> (Errors, PairAgentSiteStateMap<PairAgentSitesStateSet>) {
    proj::monadic_partition_set(
        &mut |_, error, (x, y): &ty::PairAgentSitesState| {
            (error, (common_map::project_second_site(x), common_map::project_second_site(y)))
        },
        parameters,
        error,
        store_potential_tuple_pair_set,
    )
}

fn collect_partition_created_bonds_map_aux(
    parameters: &Parameters,
    error: Errors,
    x: (CAgentName, CSiteName),
    tuple_set: &PairAgentSitesStateSet,
    store_result: &AgentSiteMap<PairAgentSitesStateSet>,
) -> (Errors, AgentSiteMap<PairAgentSitesStateSet>) {
    let (error, old_set) = match map::find_option_without_logs(parameters, error, &x, store_result) {
        (error, None) => (error, PairAgentSitesStateSet::empty()),
        (error, Some(s)) => (error, s),
    };
    let (error2, new_set) = set::union(parameters, error.clone(), &old_set, tuple_set);
    let error = check_point(parameters, error, error2, pos(318), "", Exn::Exit);
    map::add_or_overwrite(parameters, error, x, new_set, store_result)
}

/// `collect_partition_created_bonds_map_1`
pub fn collect_partition_created_bonds_map_1(
    parameters: &Parameters,
    error: Errors,
    store_partition_created_bonds_map: &PairAgentSiteStateMap<PairAgentSitesStateSet>,
    store_result: AgentSiteMap<PairAgentSitesStateSet>,
) -> (Errors, AgentSiteMap<PairAgentSitesStateSet>) {
    store_partition_created_bonds_map.fold((error, store_result), &mut |(x, _), tuple_set, (error, store_result)| {
        collect_partition_created_bonds_map_aux(parameters, error, common_map::project_state(x), tuple_set, &store_result)
    })
}

/// `collect_partition_created_bonds_map_2`
pub fn collect_partition_created_bonds_map_2(
    parameters: &Parameters,
    error: Errors,
    store_partition_created_bonds_map: &PairAgentSiteStateMap<PairAgentSitesStateSet>,
    store_result: AgentSiteMap<PairAgentSitesStateSet>,
) -> (Errors, AgentSiteMap<PairAgentSitesStateSet>) {
    store_partition_created_bonds_map.fold((error, store_result), &mut |(_, y), tuple_set, (error, store_result)| {
        collect_partition_created_bonds_map_aux(parameters, error, common_map::project_state(y), tuple_set, &store_result)
    })
}

fn collect_rule_partition_aux(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    m: &AgentSiteMap<PairAgentSitesStateSet>,
    store_result: RuleMap<PairAgentSitesStateSet>,
) -> (Errors, RuleMap<PairAgentSitesStateSet>) {
    m.fold((error, store_result), &mut |_pair_site, tuple_set, (error, store_result)| {
        let (error1, old_set) = common_map::get_rule_id_map_and_set(
            parameters,
            error.clone(),
            rule_id,
            PairAgentSitesStateSet::empty(),
            &store_result,
        );
        // UB-124 (b): upstream checked `error error` (a no-op) and went on with error1
        let error = check_point(parameters, error, error1, pos(354), "", Exn::Exit);
        let (error2, new_set) = set::union(parameters, error.clone(), &old_set, tuple_set);
        let error = check_point(parameters, error, error2, pos(362), "", Exn::Exit);
        map::add_or_overwrite(parameters, error, rule_id, new_set, &store_result)
    })
}

fn collect_rule_partition_gen(
    parameters: &Parameters,
    error: Errors,
    store: &RuleMap<PairAgentSitesStateSet>,
    store_result: RuleMap<PairAgentSitesStateSet>,
    proj_f: fn(&ty::PairAgentSitesState) -> (CAgentName, CSiteName),
) -> (Errors, RuleMap<PairAgentSitesStateSet>) {
    store.fold((error, store_result), &mut |rule_id, tuple_set, (error, store_result)| {
        let (error, m) =
            proj::monadic_partition_set(&mut |_, error, x| (error, proj_f(x)), parameters, error, tuple_set);
        collect_rule_partition_aux(parameters, error, *rule_id, &m, store_result)
    })
}

/// `collect_rule_partition_created_bonds_map_1`
pub fn collect_rule_partition_created_bonds_map_1(
    parameters: &Parameters,
    error: Errors,
    store_rule_potential_tuple_pair_set_rhs: &RuleMap<PairAgentSitesStateSet>,
    store_result: RuleMap<PairAgentSitesStateSet>,
) -> (Errors, RuleMap<PairAgentSitesStateSet>) {
    collect_rule_partition_gen(parameters, error, store_rule_potential_tuple_pair_set_rhs, store_result, |(x, _)| {
        common_map::project_second_site_state(x)
    })
}

/// `collect_rule_partition_created_bonds_map_2`
pub fn collect_rule_partition_created_bonds_map_2(
    parameters: &Parameters,
    error: Errors,
    store_rule_potential_tuple_pair_set_rhs: &RuleMap<PairAgentSitesStateSet>,
    store_result: RuleMap<PairAgentSitesStateSet>,
) -> (Errors, RuleMap<PairAgentSitesStateSet>) {
    collect_rule_partition_gen(parameters, error, store_rule_potential_tuple_pair_set_rhs, store_result, |(_, y)| {
        common_map::project_second_site_state(y)
    })
}

/// `collect_partition_modified_map_1`
pub fn collect_partition_modified_map_1(
    parameters: &Parameters,
    error: Errors,
    store_potential_tuple_pair_set: &PairAgentSitesStateSet,
) -> (Errors, AgentSiteMap<PairAgentSitesStateSet>) {
    proj::monadic_partition_set(
        &mut |_, error, (x, _): &ty::PairAgentSitesState| (error, common_map::project_first_site_state(x)),
        parameters,
        error,
        store_potential_tuple_pair_set,
    )
}

/// `collect_partition_modified_map_2`
pub fn collect_partition_modified_map_2(
    parameters: &Parameters,
    error: Errors,
    store_potential_tuple_pair_set: &PairAgentSitesStateSet,
) -> (Errors, AgentSiteMap<PairAgentSitesStateSet>) {
    proj::monadic_partition_set(
        &mut |_, error, (_, y): &ty::PairAgentSitesState| (error, common_map::project_first_site_state(y)),
        parameters,
        error,
        store_potential_tuple_pair_set,
    )
}

/// `collect_rule_partition_modified_map_1`
pub fn collect_rule_partition_modified_map_1(
    parameters: &Parameters,
    error: Errors,
    store_potential_tuple_pair_rule_rhs: &RuleMap<PairAgentSitesStateSet>,
    store_result: RuleMap<PairAgentSitesStateSet>,
) -> (Errors, RuleMap<PairAgentSitesStateSet>) {
    collect_rule_partition_gen(parameters, error, store_potential_tuple_pair_rule_rhs, store_result, |(x, _)| {
        common_map::project_first_site_state(x)
    })
}

/// `collect_rule_partition_modified_map_2`
pub fn collect_rule_partition_modified_map_2(
    parameters: &Parameters,
    error: Errors,
    store_potential_tuple_pair_rule_rhs: &RuleMap<PairAgentSitesStateSet>,
    store_result: RuleMap<PairAgentSitesStateSet>,
) -> (Errors, RuleMap<PairAgentSitesStateSet>) {
    collect_rule_partition_gen(parameters, error, store_potential_tuple_pair_rule_rhs, store_result, |(_, y)| {
        common_map::project_first_site_state(y)
    })
}

/// `collect_potential_tuple_pair_init`
#[allow(clippy::too_many_arguments)]
pub fn collect_potential_tuple_pair_init(
    parameters: &Parameters,
    error: Errors,
    bdu_false: &kappa_mvbdu::mvbdu_sig::Mvbdu,
    handler: kappa_mvbdu::boolean_mvbdu::Handler,
    kappa_handler: &KappaHandler,
    tuple_init: &PairAgentSitesPStatesSet,
    store_result: ty::PairAgentSitesStateMap<kappa_mvbdu::mvbdu_sig::Mvbdu>,
    restriction_bdu: &kappa_mvbdu::mvbdu_sig::Mvbdu,
    guard_bdu: &kappa_mvbdu::mvbdu_sig::Mvbdu,
) -> (Errors, kappa_mvbdu::boolean_mvbdu::Handler, ty::PairAgentSitesStateMap<kappa_mvbdu::mvbdu_sig::Mvbdu>) {
    tuple_init.fold(
        |(x, y), (error, handler, store_result)| {
            let (agent_type, site_type1, site_type2, state1, pair_of_state2) = *x;
            let (agent_type2, site_type12, site_type22, state12, pair_of_state22) = *y;
            let pair_list = [
                (kappa_kasa::frontend::ckappa_sig::FST_SITE, pair_of_state2),
                (kappa_kasa::frontend::ckappa_sig::SND_SITE, pair_of_state22),
            ];
            let (error, handler, mvbdu) = views_bdu::mvbdu_of_range_list(parameters, handler, error, &pair_list);
            let (error, handler, mvbdu_with_guard) =
                kappa_kasa::frontend::ckappa_sig::mvbdu_and_for_guards(parameters, handler, error, &mvbdu, guard_bdu);
            ty::add_link(
                parameters,
                error,
                bdu_false,
                handler,
                kappa_handler,
                &(
                    (agent_type, site_type1, site_type2, state1),
                    (agent_type2, site_type12, site_type22, state12),
                ),
                &mvbdu_with_guard,
                store_result,
                restriction_bdu,
            )
        },
        (error, handler, store_result),
    )
}
