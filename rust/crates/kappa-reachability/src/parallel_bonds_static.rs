//! Port of core/KaSa_rep/reachability_analysis/parallel_bonds_static.ml:
//! the static information of the parallel bonds domain (Phase 8c, fork V).

use crate::common_static;
use crate::parallel_bonds_type::{
    self as pbt, AgentIdTwoSites, AgentSiteKey, AgentTwoSites, PairAgentSite, PairAgentSitesStates,
    PairAgentsSiteState, PairAgentsSitesStates,
};
use crate::v_mvbdu::{Mvbdu, MvbduHandler};
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_kasa::frontend::cckappa_sig::{KappaHandler, Mixture, Rule};
use kappa_kasa::frontend::ckappa_sig::{CRuleId, CSiteName, CState, PairAgentsSiteStateSet, RuleMap};
use kappa_kasa::ok;
use kappa_params::exception::check_point;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::{map, proj, set};

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/parallel_bonds_static.ml";

/// an element of `store_closure`
pub type Closure = (CSiteName, CSiteName, CState, CState, PairAgentSitesStates, PairAgentSitesStates);

/// the lists of `store_*_site_create_parallel_bonds_rhs`
pub type CreateMap = RuleMap<Map<PairAgentsSiteState, Vec<(AgentIdTwoSites, AgentIdTwoSites)>>>;

/// `local_static_information`
#[derive(Clone)]
pub struct LocalStatic {
    pub store_rule_double_bonds_lhs: RuleMap<Map<PairAgentsSitesStates, bool>>,
    pub store_rule_double_bonds_rhs: RuleMap<Map<PairAgentsSitesStates, bool>>,
    pub store_tuples_of_interest: Set<PairAgentSitesStates>,
    pub store_closure: Map<PairAgentSitesStates, Vec<Closure>>,
    pub store_fst_site_create_parallel_bonds_rhs: CreateMap,
    pub store_snd_site_create_parallel_bonds_rhs: CreateMap,
    pub store_tuple_to_sites: Map<PairAgentSite, Set<PairAgentSitesStates>>,
    pub store_sites_to_tuple: Map<AgentSiteKey, Set<PairAgentSitesStates>>,
    pub restriction_mvbdu: Mvbdu,
}

/// `init_local_static`
pub fn init_local_static(restriction_mvbdu: Mvbdu) -> LocalStatic {
    LocalStatic {
        store_rule_double_bonds_lhs: Map::empty(),
        store_rule_double_bonds_rhs: Map::empty(),
        store_tuples_of_interest: Set::empty(),
        store_closure: Map::empty(),
        store_fst_site_create_parallel_bonds_rhs: Map::empty(),
        store_snd_site_create_parallel_bonds_rhs: Map::empty(),
        store_tuple_to_sites: Map::empty(),
        store_sites_to_tuple: Map::empty(),
        restriction_mvbdu,
    }
}

/// `collect_double_bonds_in_pattern parameters error ?tuple_of_interest pattern`
pub fn collect_double_bonds_in_pattern(
    parameters: &Parameters,
    error: Errors,
    tuple_of_interest: Option<&Set<PairAgentSitesStates>>,
    pattern: &Mixture,
) -> (Errors, Map<PairAgentsSitesStates, bool>) {
    let good_tuple = |tuple: &PairAgentsSitesStates| match tuple_of_interest {
        None => true,
        Some(t_set) => t_set.mem(&pbt::project2(tuple)),
    };
    ok(QuickNearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, agent_id_source, bonds_map: kappa_kasa::frontend::ckappa_sig::SiteMap<_>, store_result| {
            Ok(map::fold(
                &mut |site_type_source: &CSiteName, site_add: &kappa_kasa::frontend::cckappa_sig::SiteAddress, (error, store_result)| {
                    let (error, ((agent_type_source, site_type_source, state_source), (agent_type_target, site_type_target, state_target))) =
                        common_static::collect_fingerprint_of_bond(
                            parameters,
                            error,
                            site_add,
                            agent_id_source,
                            *site_type_source,
                            &pattern.views,
                        );
                    map::fold(
                        &mut |site_type_source2: &CSiteName, site_add2: &kappa_kasa::frontend::cckappa_sig::SiteAddress, (error, store_result): (Errors, Map<PairAgentsSitesStates, bool>)| {
                            if site_type_source != *site_type_source2 && site_add.agent_type == site_add2.agent_type {
                                let agent_id_target = site_add.agent_index;
                                let agent_id_target2 = site_add2.agent_index;
                                let b = agent_id_target == agent_id_target2;
                                let (error, ((_, _, state_source2), (_, site_type_target2, state_target2))) =
                                    common_static::collect_fingerprint_of_bond(
                                        parameters,
                                        error,
                                        site_add2,
                                        agent_id_source,
                                        *site_type_source2,
                                        &pattern.views,
                                    );
                                if site_type_target != site_type_target2 {
                                    let tuple = (
                                        agent_id_source,
                                        (
                                            (agent_type_source, site_type_source, *site_type_source2, state_source, state_source2),
                                            (agent_type_target, site_type_target, site_type_target2, state_target, state_target2),
                                        ),
                                    );
                                    if good_tuple(&tuple) {
                                        map::add(parameters, error, tuple, b, &store_result)
                                    } else {
                                        (error, store_result)
                                    }
                                } else {
                                    (error, store_result)
                                }
                            } else {
                                (error, store_result)
                            }
                        },
                        &bonds_map,
                        (error, store_result),
                    )
                },
                &bonds_map,
                (error, store_result),
            ))
        },
        &pattern.bonds,
        Map::empty(),
    ))
}

/// `project_away_ag_id parameters kappa_handler bdu_handler error big_store acc mvbdu restriction_mvbdu`
#[allow(clippy::too_many_arguments)]
pub fn project_away_ag_id(
    parameters: &Parameters,
    _kappa_handler: &KappaHandler,
    bdu_handler: MvbduHandler,
    error: Errors,
    big_store: &Map<PairAgentsSitesStates, bool>,
    acc: Map<PairAgentSitesStates, Mvbdu>,
    mvbdu: &Mvbdu,
    restriction_mvbdu: &Mvbdu,
) -> (Errors, (MvbduHandler, Map<PairAgentSitesStates, Mvbdu>)) {
    map::fold(
        &mut |tuple: &PairAgentsSitesStates, value: &bool, (error, (bdu_handler, acc))| {
            pbt::add_value_bool(
                parameters,
                error,
                &pbt::project2(tuple),
                bdu_handler,
                *value,
                acc,
                mvbdu,
                restriction_mvbdu,
            )
        },
        big_store,
        (error, (bdu_handler, acc)),
    )
}

/// `project_away_ag_id_and_convert_into_set`
pub fn project_away_ag_id_and_convert_into_set(
    parameters: &Parameters,
    error: Errors,
    big_store: &Map<PairAgentsSitesStates, bool>,
    acc: Set<PairAgentSitesStates>,
) -> (Errors, Set<PairAgentSitesStates>) {
    map::fold(
        &mut |tuple: &PairAgentsSitesStates, _: &bool, (error, acc): (Errors, Set<PairAgentSitesStates>)| {
            set::add_when_not_in(parameters, error, pbt::project2(tuple), &acc)
        },
        big_store,
        (error, acc),
    )
}

/// `collect_rule_double_bonds_lhs`
pub fn collect_rule_double_bonds_lhs(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: &RuleMap<Map<PairAgentsSitesStates, bool>>,
) -> (Errors, RuleMap<Map<PairAgentsSitesStates, bool>>) {
    let (error, m) = collect_double_bonds_in_pattern(parameters, error, None, &rule.rule_lhs);
    map::add(parameters, error, rule_id, m, store_result)
}

/// `collect_rule_double_bonds_rhs`
pub fn collect_rule_double_bonds_rhs(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    rule: &Rule,
    store_result: &RuleMap<Map<PairAgentsSitesStates, bool>>,
) -> (Errors, RuleMap<Map<PairAgentsSitesStates, bool>>) {
    let (error, m) = collect_double_bonds_in_pattern(parameters, error, None, &rule.rule_rhs);
    map::add(parameters, error, rule_id, m, store_result)
}

/// `pos`
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pos {
    Fst,
    Snd,
}

/// `collect_site_create_parallel_bonds_gen pos parameters error store_action_binding store_parallel_bonds`
pub fn collect_site_create_parallel_bonds_gen(
    pos: Pos,
    parameters: &Parameters,
    error: Errors,
    store_action_binding: &RuleMap<PairAgentsSiteStateSet>,
    store_parallel_bonds: &Set<PairAgentSitesStates>,
) -> (Errors, CreateMap) {
    let pick = |a: CSiteName, b: CSiteName| match pos {
        Pos::Fst => a,
        Pos::Snd => b,
    };
    map::fold(
        &mut |k: &CRuleId, s: &PairAgentsSiteStateSet, (error, m): (Errors, CreateMap)| {
            let (error, new_set) = set::fold(
                &mut |key: &PairAgentsSiteState, (error, store_result): (Errors, Map<PairAgentsSiteState, Vec<(AgentIdTwoSites, AgentIdTwoSites)>>)| {
                    let ((agent_id, agent_type, site_type, _state), (agent_id2, agent_type2, site_type2, _state2)) = *key;
                    let (error, old_list) = match map::find_option_without_logs(parameters, error, key, &store_result) {
                        (error, None) => (error, Vec::new()),
                        (error, Some(l)) => (error, l),
                    };
                    let error_in = error.clone();
                    let (error2, new_list) = set::fold_inv(
                        &mut |((agent_type1, site_type1, site_type21, state1, state21), (agent_type12, site_type12, site_type22, state12, state22)): &PairAgentSitesStates,
                              (error, mut current_list): (Errors, Vec<(AgentIdTwoSites, AgentIdTwoSites)>)| {
                            if agent_type == *agent_type1
                                && site_type == pick(*site_type1, *site_type21)
                                && agent_type2 == *agent_type12
                                && site_type2 == pick(*site_type12, *site_type22)
                            {
                                current_list.insert(
                                    0,
                                    (
                                        (agent_id, *agent_type1, *site_type1, *site_type21, *state1, *state21),
                                        (agent_id2, *agent_type12, *site_type12, *site_type22, *state12, *state22),
                                    ),
                                );
                                (error, current_list)
                            } else {
                                (error, current_list)
                            }
                        },
                        store_parallel_bonds,
                        (error, old_list),
                    );
                    let error = check_point(parameters, error_in, error2, (FILE, 283), "", Exn::Exit);
                    map::add_or_overwrite(parameters, error, *key, new_list, &store_result)
                },
                s,
                (error, Map::empty()),
            );
            map::add(parameters, error, *k, new_set, &m)
        },
        store_action_binding,
        (error, Map::empty()),
    )
}

/// `collect_fst_site_create_parallel_bonds_rhs`
pub fn collect_fst_site_create_parallel_bonds_rhs(
    parameters: &Parameters,
    error: Errors,
    store_action_binding: &RuleMap<PairAgentsSiteStateSet>,
    store_parallel_bonds: &Set<PairAgentSitesStates>,
) -> (Errors, CreateMap) {
    collect_site_create_parallel_bonds_gen(Pos::Fst, parameters, error, store_action_binding, store_parallel_bonds)
}

/// `collect_snd_site_create_parallel_bonds_rhs`
pub fn collect_snd_site_create_parallel_bonds_rhs(
    parameters: &Parameters,
    error: Errors,
    store_action_binding: &RuleMap<PairAgentsSiteStateSet>,
    store_parallel_bonds: &Set<PairAgentSitesStates>,
) -> (Errors, CreateMap) {
    collect_site_create_parallel_bonds_gen(Pos::Snd, parameters, error, store_action_binding, store_parallel_bonds)
}

fn proj_first_site(a: &AgentTwoSites) -> AgentSiteKey {
    (a.0, a.1)
}

fn proj_second_site(a: &AgentTwoSites) -> AgentSiteKey {
    (a.0, a.2)
}

/// `collect_tuple_to_sites`
pub fn collect_tuple_to_sites(
    parameters: &Parameters,
    error: Errors,
    tuples_of_interest: &Set<PairAgentSitesStates>,
) -> (Errors, Map<PairAgentSite, Set<PairAgentSitesStates>>) {
    proj::monadic_partition_set(
        &mut |_, error, (u, v): &PairAgentSitesStates| {
            (error, (proj_first_site(u), proj_second_site(u), proj_first_site(v), proj_second_site(v)))
        },
        parameters,
        error,
        tuples_of_interest,
    )
}

type SitesToTuple = Map<AgentSiteKey, Set<PairAgentSitesStates>>;

/// `compare_first_pair` / `compare_snd_pair` (`second`: compare with the
/// second site of each half)
fn compare_pair(
    second: bool,
    line: i64,
    parameters: &Parameters,
    error: Errors,
    x: AgentSiteKey,
    tuple_set: &Set<PairAgentSitesStates>,
    store_result: SitesToTuple,
) -> (Errors, SitesToTuple) {
    let (agent_type_x, site_type_x) = x;
    set::fold(
        &mut |(u, v): &PairAgentSitesStates, (error, store_result): (Errors, SitesToTuple)| {
            let (su, sv) = if second { (u.2, v.2) } else { (u.1, v.1) };
            if (agent_type_x == u.0 && site_type_x == su) || (agent_type_x == v.0 && site_type_x == sv) {
                let (error2, new_set) = set::add_when_not_in(parameters, error.clone(), (*u, *v), &Set::empty());
                let error = check_point(parameters, error, error2, (FILE, line), "", Exn::Exit);
                map::add_or_overwrite(parameters, error, x, new_set, &store_result)
            } else {
                (error, store_result)
            }
        },
        tuple_set,
        (error, store_result),
    )
}

/// `collect_sites_to_tuple`
pub fn collect_sites_to_tuple(
    parameters: &Parameters,
    error: Errors,
    map_of_sites: &Map<PairAgentSite, Set<PairAgentSitesStates>>,
    store_result: SitesToTuple,
) -> (Errors, SitesToTuple) {
    fn add_link(
        parameters: &Parameters,
        error: Errors,
        x: &AgentSiteKey,
        tuple_set: &Set<PairAgentSitesStates>,
        store_result: SitesToTuple,
    ) -> (Errors, SitesToTuple) {
        let (error, old_set) = match map::find_option_without_logs(parameters, error, x, &store_result) {
            (error, None) => (error, Set::empty()),
            (error, Some(s)) => (error, s),
        };
        let (error2, new_set) = set::union(parameters, error.clone(), &old_set, tuple_set);
        let error = check_point(parameters, error, error2, (FILE, 447), "", Exn::Exit);
        map::add_or_overwrite(parameters, error, *x, new_set, &store_result)
    }
    map::fold(
        &mut |(x, y, _z, _t): &PairAgentSite, tuple_set: &Set<PairAgentSitesStates>, (error, store_result): (Errors, SitesToTuple)| {
            let (error2, store_result1) =
                compare_pair(false, 370, parameters, error.clone(), *x, tuple_set, Map::empty());
            let error = check_point(parameters, error, error2, (FILE, 422), "", Exn::Exit);
            let (error, store_result2) = compare_pair(true, 399, parameters, error, *y, tuple_set, Map::empty());
            map::fold2(
                parameters,
                error,
                &mut |parameters, error, elt, tuple_set_x, store_result| {
                    add_link(parameters, error, elt, tuple_set_x, store_result)
                },
                &mut |parameters, error, elt, tuple_set_y, store_result| {
                    add_link(parameters, error, elt, tuple_set_y, store_result)
                },
                &mut |parameters, error, elt, tuple_set_x, tuple_set_y, store_result| {
                    let (error2, new_set) = set::union(parameters, error.clone(), tuple_set_x, tuple_set_y);
                    let error = check_point(parameters, error, error2, (FILE, 476), "", Exn::Exit);
                    add_link(parameters, error, elt, &new_set, store_result)
                },
                &store_result1,
                &store_result2,
                store_result,
            )
        },
        map_of_sites,
        (error, store_result),
    )
}
