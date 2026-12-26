//! Port of core/KaSa_rep/reachability_analysis/parallel_bonds.ml: the
//! abstract domain of pairs of bonds (parallel or not), Phase 8c, fork V.
//!
//! `store_value` maps each tuple of sites to an mvbdu over the guard
//! parameters and the "first variable" (is the double bond parallel?).
//! The OCaml record updates of the dynamic information are in-place
//! updates of `self` / `dynamic`; the mvbdu handler is read and written
//! back where OCaml does (`apply_rule` reads it after `apply_gen`: UB-131).

use crate::analyzer_domain_sig::{DeadRulesFn, Domain, SideEffectSource, SideEffectTarget, SideEffectsFn};
use crate::analyzer_headers::{self as ah, GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_static::{self, SiteToRulesTmp};
use crate::communication::{self, Event, Precondition};
use crate::parallel_bonds_init;
use crate::parallel_bonds_static::{self as pbs, LocalStatic};
use crate::parallel_bonds_type::{
    self as pbt, AgentIdTwoSites, AgentTwoSites, PairAgentSite, PairAgentSitesStates, PairAgentsSitesStates,
};
use crate::usual_domains::{lub, FlatLattice, MaybeBool};
use crate::v_mvbdu::{self as vb, Mvbdu, MvbduHandler};
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_kasa::frontend::cckappa_sig::{EnrichedRule, KappaHandler, Mixture, Rule};
use kappa_kasa::frontend::ckappa_sig::{CAgentId, CAgentName, CRuleId, CSiteName, RuleMap, DUMMY_STATE_INDEX_FALSE, DUMMY_STATE_INDEX_TRUE};
use kappa_kasa::ok;
use kappa_kasa::public_data::Lemma;
use kappa_kasa::remanent_state::{self as rs, State};
use kappa_kasa::site_graphs::site_graphs as sg;
use kappa_logging::loggers::{fprintf, print_newline, Logger};
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    get_backend_mode, get_dump_reachability_analysis_diff, get_dump_reachability_analysis_result, get_logger,
    get_prefix, update_prefix,
};
use kappa_params::remanent_parameters_sig::{Parameters, ReachabilityOutput};
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::{map, set};
use ocaml_compat::format::Arg;

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/parallel_bonds.ml";
const LOCAL_TRACE: bool = false;

/// `Parallel_bonds.Domain`: its static information and `store_value`
pub struct ParallelBondsDomain {
    pub local_static: LocalStatic,
    pub store_value: Map<PairAgentSitesStates, Mvbdu>,
}

type DoubleBonds = Map<PairAgentsSitesStates, bool>;

fn get_rule(parameter: &Parameters, error: Errors, static_: &GlobalStatic, r_id: CRuleId) -> (Errors, Option<EnrichedRule>) {
    ok(NearlyInfImperatif::get(parameter, error, r_id, &ah::get_cc_code(static_).rules))
}

/// `scan_rule`
fn scan_rule(parameters: &Parameters, local: &mut LocalStatic, error: Errors, rule_id: CRuleId, rule: &Rule) -> Errors {
    let (error, r) = pbs::collect_rule_double_bonds_lhs(parameters, error, rule_id, rule, &local.store_rule_double_bonds_lhs);
    local.store_rule_double_bonds_lhs = r;
    let (error, r) = pbs::collect_rule_double_bonds_rhs(parameters, error, rule_id, rule, &local.store_rule_double_bonds_rhs);
    local.store_rule_double_bonds_rhs = r;
    error
}

/// `apply_closure_to_tuples_of_interest`
fn apply_closure_to_tuples_of_interest(
    parameter: &Parameters,
    error: Errors,
    tuples_of_interest: &Set<PairAgentSitesStates>,
) -> (Errors, (Set<PairAgentSitesStates>, Map<PairAgentSitesStates, Vec<pbs::Closure>>)) {
    type Q = QuickNearlyInfImperatif;
    let (error, array) = ok(Q::create::<Vec<PairAgentSitesStates>>(parameter, error, 0));
    let (error, array) = set::fold(
        &mut |tuple: &PairAgentSitesStates, (error, array)| {
            let ag = (tuple.0).0;
            let (error, old) = ok(Q::unsafe_get(parameter, error, ag, &array));
            let mut old: Vec<PairAgentSitesStates> = old.unwrap_or_default();
            old.insert(0, *tuple);
            ok(Q::set(parameter, error, ag, old, array))
        },
        tuples_of_interest,
        (error, array),
    );
    let add_single = |parameter: &Parameters,
                      error: Errors,
                      proof: pbs::Closure,
                      key: PairAgentSitesStates,
                      tuples_of_interest: Set<PairAgentSitesStates>,
                      m: Map<PairAgentSitesStates, Vec<pbs::Closure>>| {
        let (error, tuples_of_interest) = set::add_when_not_in(parameter, error, key, &tuples_of_interest);
        let (error, mut old) = map::find_default_without_logs(parameter, error, Vec::new(), &key, &m);
        old.insert(0, proof);
        let (error, m) = map::add_or_overwrite(parameter, error, key, old, &m);
        (error, (tuples_of_interest, m))
    };
    let add = |parameter: &Parameters,
               error: Errors,
               proof: pbs::Closure,
               p1: AgentTwoSites,
               p2: AgentTwoSites,
               tuples_of_interest: Set<PairAgentSitesStates>,
               m: Map<PairAgentSitesStates, Vec<pbs::Closure>>| {
        let (error, (tuples_of_interest, m)) = add_single(parameter, error, proof, (p1, p2), tuples_of_interest, m);
        add_single(parameter, error, proof, (p2, p1), tuples_of_interest, m)
    };
    ok(Q::fold(
        parameter,
        error,
        &mut |parameter, error, agent, list: Vec<PairAgentSitesStates>, (tuples_of_interest, m)| {
            let mut acc = (error, (tuples_of_interest, m));
            for (i, h) in list.iter().enumerate() {
                let (p1, p2) = *h;
                let (_, site1, site1_, state1, state1_) = p1;
                let (agent2, site2, site2_, state2, state2_) = p2;
                for (p1b, p2b) in &list[i + 1..] {
                    let (_, site1b, site1_b, _, state1_b) = *p1b;
                    let (agent2b, site2b, site2_b, _, state2_b) = *p2b;
                    // only pairs that describe two bonds: distinct sites on
                    // each side (UB-149: upstream also built pairs that use
                    // one site twice, whose prints logged Map.add errors)
                    if agent2 == agent2b && site1 == site1b && site2 == site2b && site1_ != site1_b && site2_ != site2_b {
                        let (error, (t, m)) = acc;
                        acc = add(
                            parameter,
                            error,
                            (site1, site2, state1, state2, *h, (*p1b, *p2b)),
                            (agent, site1_, site1_b, state1_, state1_b),
                            (agent2, site2_, site2_b, state2_, state2_b),
                            t,
                            m,
                        );
                    }
                }
            }
            Ok(acc)
        },
        &array,
        (tuples_of_interest.clone(), Map::empty()),
    ))
}

/// `scan_rules` (the static information of the domain)
fn scan_rules(static_: &GlobalStatic, local: &mut LocalStatic, error: Errors) -> Errors {
    let parameters = ah::get_parameter(static_);
    let compil = ah::get_cc_code(static_);
    let (error, ()) = ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |_, error, rule_id, rule: EnrichedRule, ()| Ok((scan_rule(parameters, local, error, rule_id, &rule.e_rule_c_rule), ())),
        &compil.rules,
        (),
    ));
    let lift_map = |error: Errors, s: &RuleMap<DoubleBonds>| {
        map::fold(
            &mut |_: &CRuleId, big_store: &DoubleBonds, (error, s)| pbs::project_away_ag_id_and_convert_into_set(parameters, error, big_store, s),
            s,
            (error, Set::empty()),
        )
    };
    let (error, store_result1) = lift_map(error, &local.store_rule_double_bonds_lhs);
    let (error, store_result2) = lift_map(error, &local.store_rule_double_bonds_rhs);
    let (error, store_result) = set::union(parameters, error, &store_result1, &store_result2);
    let (error, (store_result, m)) = apply_closure_to_tuples_of_interest(parameters, error, &store_result);
    local.store_tuples_of_interest = store_result.clone();
    local.store_closure = m;
    let tuples_of_interest = store_result;
    let store_action_binding = ah::get_action_binding(static_);
    let (error, r) = pbs::collect_fst_site_create_parallel_bonds_rhs(parameters, error, store_action_binding, &tuples_of_interest);
    local.store_fst_site_create_parallel_bonds_rhs = r;
    let (error, r) = pbs::collect_snd_site_create_parallel_bonds_rhs(parameters, error, store_action_binding, &tuples_of_interest);
    local.store_snd_site_create_parallel_bonds_rhs = r;
    let (error, r) = pbs::collect_tuple_to_sites(parameters, error, &local.store_tuples_of_interest);
    local.store_tuple_to_sites = r;
    let (error, r) = pbs::collect_sites_to_tuple(parameters, error, &local.store_tuple_to_sites, local.store_sites_to_tuple.clone());
    local.store_sites_to_tuple = r;
    error
}

/// `init_restriction_bdu`
fn init_restriction_bdu(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Mvbdu) {
    let parameters = ah::get_parameter(static_);
    let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
    let restriction_bdu = ah::get_restriction_mvbdu(static_);
    let pair_list = [(pbt::FIRST_VARIABLE, (Some(DUMMY_STATE_INDEX_FALSE), Some(DUMMY_STATE_INDEX_TRUE)))];
    let (error, bdu_handler, additional) = vb::mvbdu_of_range_list(parameters, bdu_handler, error, &pair_list);
    let (error, bdu_handler, result) = vb::mvbdu_and_for_guards(parameters, bdu_handler, error, restriction_bdu, &additional);
    ah::set_mvbdu_handler(bdu_handler, dynamic);
    (error, result)
}

/// `initialize`
pub fn initialize(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    let (error, restriction_bdu) = init_restriction_bdu(static_, dynamic, error);
    let mut local = pbs::init_local_static(restriction_bdu);
    let error = scan_rules(static_, &mut local, error);
    (
        error,
        Box::new(ParallelBondsDomain {
            local_static: local,
            store_value: Map::empty(),
        }),
        Vec::new(),
    )
}

fn add_dependencies(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    sites: [(CAgentName, CSiteName); 4],
    wake_up: SiteToRulesTmp,
) -> (Errors, SiteToRulesTmp) {
    let mut acc = (error, wake_up);
    for (a, s) in sites {
        acc = common_static::add_dependency_site_rule(parameters, acc.0, a, s, rule_id, acc.1);
    }
    acc
}

/// `common_scan`: `(error, bool, handler, precondition_guard_mvbdu)`
fn common_scan(
    parameters: &Parameters,
    error: Errors,
    bdu_handler: MvbduHandler,
    tuples_of_interest: &Set<PairAgentSitesStates>,
    store_value: &Map<PairAgentSitesStates, Mvbdu>,
    list: &[(PairAgentsSitesStates, bool)],
    guard_mvbdu: Mvbdu,
) -> (Errors, bool, MvbduHandler, Mvbdu) {
    let mut error = error;
    let mut bdu_handler = bdu_handler;
    let mut precondition_guard_mvbdu = guard_mvbdu;
    for (tuple, parallel_or_not) in list {
        let pair = pbt::project2(tuple);
        let (e, h, next_mvbdu) = match map::find_option_without_logs(parameters, error, &pair, store_value) {
            (e, None) => {
                if tuples_of_interest.mem(&pair) {
                    vb::mvbdu_false(parameters, bdu_handler, e)
                } else {
                    vb::mvbdu_true(parameters, bdu_handler, e)
                }
            }
            (e, Some(v)) => (e, bdu_handler, v),
        };
        let (e, h, inter) = pbt::add_first_variable_to_mvbdu(parameters, h, e, *parallel_or_not, &next_mvbdu);
        let (e, h, is_false) = vb::mvbdu_is_false_for_guards(parameters, h, e, &inter);
        if is_false {
            return (e, false, h, precondition_guard_mvbdu);
        }
        let (e, h, next_guard_mvbdu) = pbt::mvbdu_project_abstract_away_first_variable(parameters, h, e, &inter);
        let (e, h, pg) = vb::mvbdu_and_for_guards(parameters, h, e, &precondition_guard_mvbdu, &next_guard_mvbdu);
        let (e, h, is_false) = vb::mvbdu_is_false_for_guards(parameters, h, e, &pg);
        if is_false {
            return (e, false, h, pg);
        }
        error = e;
        bdu_handler = h;
        precondition_guard_mvbdu = pg;
    }
    (error, true, bdu_handler, precondition_guard_mvbdu)
}

/// `necessarily_double`
fn necessarily_double(idx: CAgentId, idy: CAgentId, (x, y): &PairAgentSitesStates, m: &DoubleBonds) -> bool {
    m.mem(&(idx, (*x, *y))) || m.mem(&(idy, (*y, *x)))
}

/// `can_only_be_parallel_bond`
fn can_only_be_parallel_bond(parameters: &Parameters, error: Errors, dynamic: &mut GlobalDynamic, mvbdu: &Mvbdu) -> (Errors, bool) {
    let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
    let (error, bdu_handler, can_be_non_parallel) = pbt::add_first_variable_to_mvbdu(parameters, bdu_handler, error, false, mvbdu);
    let (error, bdu_handler, is_false) = vb::mvbdu_is_false_for_guards(parameters, bdu_handler, error, &can_be_non_parallel);
    ah::set_mvbdu_handler(bdu_handler, dynamic);
    (error, is_false)
}

type LatticeMap = Map<PairAgentsSitesStates, FlatLattice<bool>>;

impl ParallelBondsDomain {
    /// `apply_gen pos`
    #[allow(clippy::too_many_arguments)]
    fn apply_gen(
        &self,
        pos: pbs::Pos,
        parameters: &Parameters,
        error: Errors,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        precondition: Precondition,
        rule_id: CRuleId,
        rule: &EnrichedRule,
    ) -> (Errors, Precondition, LatticeMap) {
        let local = &self.local_static;
        let closure = &local.store_closure;
        let store_value = &self.store_value;
        let store_site_create = match pos {
            pbs::Pos::Fst => &local.store_fst_site_create_parallel_bonds_rhs,
            pbs::Pos::Snd => &local.store_snd_site_create_parallel_bonds_rhs,
        };
        let (error, store_pair_bind_map) = match map::find_option_without_logs(parameters, error, &rule_id, store_site_create) {
            (error, None) => (error, Map::empty()),
            (error, Some(m)) => (error, m),
        };
        let (error, rule_double_bonds_rhs_map) =
            match map::find_option_without_logs(parameters, error, &rule_id, &local.store_rule_double_bonds_rhs) {
                (error, None) => (error, Map::empty()),
                (error, Some(m)) => (error, m),
            };
        map::fold(
            &mut |_, parallel_list: &Vec<(AgentIdTwoSites, AgentIdTwoSites)>, (error, precondition, store_result): (Errors, Precondition, LatticeMap)| {
                let mut acc = (error, precondition, store_result);
                for (z, t) in parallel_list {
                    let (error, precondition, store_result) = acc;
                    let (agent_id, agent_type, site_type1, site_type2, state1, state2) = *z;
                    let (agent_id2, agent_type2, site_type12, site_type22, state12, state22) = *t;
                    let z2 = pbt::project(z);
                    let t2 = pbt::project(t);
                    let (site_specified, site_specified2, state_specified, state_specified2, site_unspecified, site_unspecified2, state_unspecified, state_unspecified2) =
                        match pos {
                            pbs::Pos::Fst => (site_type1, site_type12, state1, state12, site_type2, site_type22, state2, state22),
                            pbs::Pos::Snd => (site_type2, site_type22, state2, state22, site_type1, site_type12, state1, state12),
                        };
                    if necessarily_double(agent_id, agent_id2, &(z2, t2), &rule_double_bonds_rhs_map) {
                        acc = (error, precondition, store_result);
                        continue;
                    }
                    let (error, old_value) =
                        match map::find_option_without_logs(parameters, error, &(agent_id, (z2, t2)), &store_result) {
                            (error, None) => (error, FlatLattice::Undefined),
                            (error, Some(v)) => (error, v),
                        };
                    let (error, state_list) = communication::get_state_of_site_in_postcondition(
                        error,
                        static_,
                        dynamic,
                        (rule_id, rule),
                        agent_id,
                        site_unspecified,
                        &precondition,
                    );
                    let (error, state_list2) = communication::get_state_of_site_in_postcondition(
                        error,
                        static_,
                        dynamic,
                        (rule_id, rule),
                        agent_id2,
                        site_unspecified2,
                        &precondition,
                    );
                    if state_list.is_empty() || state_list2.is_empty() {
                        let (error, ()) = warn(
                            parameters,
                            error,
                            (FILE, 936),
                            "empty list in potential states in post condition",
                            Exn::Exit,
                            (),
                        );
                        acc = (error, precondition, store_result);
                        continue;
                    }
                    // general case: the potential list (consed, so reversed)
                    let mut potential_list: Vec<(AgentIdTwoSites, AgentIdTwoSites)> = Vec::new();
                    for pre_state in &state_list {
                        for pre_state2 in &state_list2 {
                            let tuple = match pos {
                                pbs::Pos::Fst => (
                                    (agent_id, agent_type, site_specified, site_unspecified, state_specified, *pre_state),
                                    (agent_id2, agent_type2, site_specified2, site_unspecified2, state_specified2, *pre_state2),
                                ),
                                pbs::Pos::Snd => (
                                    (agent_id, agent_type, site_unspecified, site_specified, *pre_state, state_specified),
                                    (agent_id2, agent_type2, site_unspecified2, site_specified2, *pre_state2, state_specified2),
                                ),
                            };
                            potential_list.push(tuple);
                        }
                    }
                    potential_list.reverse();
                    let mut error = error;
                    let mut value = old_value;
                    for (x2, y2) in &potential_list {
                        let (pre_state_other, pre_state_other2) = match pos {
                            pbs::Pos::Fst => (x2.5, y2.5),
                            // UB-130: OCaml reads both states from x'; not
                            // fixed: reading y' makes the analysis unsound
                            // (UB-154, the compatible-states branch below)
                            pbs::Pos::Snd => (x2.4, x2.4),
                        };
                        if !(pre_state_other == state_unspecified && pre_state_other2 == state_unspecified2) {
                            value = lub(&value, &FlatLattice::Undefined);
                        } else {
                            let (e, closure_list) =
                                map::find_default_without_logs(parameters, error, Vec::new(), &(z2, t2), closure);
                            let mut e = e;
                            let mut found = false;
                            'outer: for h in &closure_list {
                                let (site_bond_test, site_bond_test2, state_bond_test, state_bond_test2, _, _) = *h;
                                for (site_clo_1, _, state_clo_1, _, _, _) in &closure_list {
                                    if site_bond_test == *site_clo_1
                                        && state_bond_test == *state_clo_1
                                        && necessarily_double(
                                            agent_id,
                                            agent_id2,
                                            &(
                                                (agent_type, site_bond_test, site_specified, state_bond_test, state_specified),
                                                (agent_type2, site_bond_test2, site_specified2, state_bond_test2, state_specified2),
                                            ),
                                            &rule_double_bonds_rhs_map,
                                        )
                                    {
                                            let tuple = (
                                                (agent_type, site_bond_test, site_unspecified, state_bond_test, state_unspecified),
                                                (agent_type2, site_bond_test2, site_unspecified2, state_bond_test2, state_unspecified2),
                                            );
                                            match map::find_option_without_logs(parameters, e, &tuple, store_value) {
                                                (e2, None) => {
                                                    e = e2;
                                                    found = true;
                                                    break 'outer;
                                                }
                                                (e2, Some(mvbdu)) => {
                                                    let (e3, is_parallel_bond) = can_only_be_parallel_bond(parameters, e2, dynamic, &mvbdu);
                                                    e = e3;
                                                    if is_parallel_bond {
                                                        found = true;
                                                        break 'outer;
                                                    }
                                                }
                                            }
                                    }
                                }
                            }
                            error = e;
                            let update_value = if found { FlatLattice::Val(true) } else { FlatLattice::Any };
                            value = lub(&value, &update_value);
                        }
                    }
                    let (error, store_result) = pbt::add_symmetric_tuple_pair(
                        &mut |parameters, error, t, m: LatticeMap| map::add_or_overwrite(parameters, error, t, value.clone(), &m),
                        parameters,
                        error,
                        &(*z, *t),
                        store_result,
                    );
                    acc = (error, precondition, store_result);
                }
                acc
            },
            &store_pair_bind_map,
            (error, precondition, Map::empty()),
        )
    }
}

/// `discover_a_new_pair_of_modify_sites`
fn discover_a_new_pair_of_modify_sites(
    parameters: &Parameters,
    error: Errors,
    store_set: &Set<PairAgentSite>,
    modified_sites: communication::SiteWorkingList,
) -> (Errors, communication::SiteWorkingList) {
    set::fold(
        &mut |(x, y, z, t): &PairAgentSite, (error, modified_sites)| {
            let mut acc = (error, modified_sites);
            for (agent, site) in [*x, *y, *z, *t] {
                acc = communication::add_site(parameters, acc.0, agent, site, acc.1);
            }
            acc
        },
        store_set,
        (error, modified_sites),
    )
}

/// OCaml `can_we_prove_this_is_not_the_first_application`, renamed after
/// what it returns (UB-132): true when the rule is surely applied for the
/// first time (`Maybe` gives false). The boolean is right; only the
/// upstream name and comments are inverted.
fn is_surely_the_first_application(precondition: &Precondition) -> bool {
    match communication::is_the_rule_applied_for_the_first_time(precondition) {
        MaybeBool::SureValue(b) => b,
        MaybeBool::Maybe => false,
    }
}

/// `export_without_formula`
#[allow(clippy::too_many_arguments)]
fn export_without_formula(
    parameters: &Parameters,
    g: &pbt::TupleGraphs,
    c: &pbt::ParallelConstraints,
    mut current_list: Vec<Lemma<sg::T>>,
) -> Vec<Lemma<sg::T>> {
    let build_lemma = |t_1: &sg::T, list_1: &[sg::T], t_2: &sg::T, mut current_list: Vec<Lemma<sg::T>>| {
        let refine: Vec<(sg::T, Option<vb::Formula>)> = list_1.iter().rev().map(|t| (t.clone(), None)).collect();
        let hyp = match get_backend_mode(parameters) {
            ReachabilityOutput::Kappa | ReachabilityOutput::Raw => t_1.clone(),
            ReachabilityOutput::NaturalLanguage => t_2.clone(),
        };
        current_list.insert(0, Lemma { hyp, refinement: refine });
        current_list
    };
    if c.parallel_is_true && c.non_parallel_is_false {
        build_lemma(&g.t_precondition, &g.list_same, &g.t_same, current_list)
    } else if c.parallel_is_false && c.non_parallel_is_true {
        build_lemma(&g.t_precondition, &g.list_distinct, &g.t_distinct, current_list)
    } else if c.parallel_is_true && c.non_parallel_is_true {
        match get_backend_mode(parameters) {
            ReachabilityOutput::Kappa | ReachabilityOutput::Raw => current_list,
            ReachabilityOutput::NaturalLanguage => {
                let refine = g.list_same.iter().rev().map(|t| (t.clone(), None)).collect();
                current_list.insert(
                    0,
                    Lemma {
                        hyp: g.t_same.clone(),
                        refinement: refine,
                    },
                );
                let refine = g.list_distinct.iter().rev().map(|t| (t.clone(), None)).collect();
                current_list.insert(
                    0,
                    Lemma {
                        hyp: g.t_distinct.clone(),
                        refinement: refine,
                    },
                );
                current_list
            }
        }
    } else {
        current_list
    }
}

/// `export_with_formula`
fn export_with_formula(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    bdu_handler: MvbduHandler,
    c: &pbt::ParallelConstraints,
    mut current_list: Vec<Lemma<sg::T>>,
    g: &pbt::TupleGraphs,
) -> (Errors, MvbduHandler, Vec<Lemma<sg::T>>) {
    let (error, bdu_handler, parallel_bonds_formula) =
        vb::mvbdu_to_string_formula(parameters, error, kappa_handler, bdu_handler, &c.parallel_bond_mvbdu);
    let (error, bdu_handler, non_parallel_bond_formula) =
        vb::mvbdu_to_string_formula(parameters, error, kappa_handler, bdu_handler, &c.non_parallel_bond_mvbdu);
    let mut patterns = vec![if !c.parallel_is_true {
        (g.t_same.clone(), Some(parallel_bonds_formula))
    } else {
        (g.t_same.clone(), None)
    }];
    patterns.insert(
        0,
        if !c.non_parallel_is_true {
            (g.t_distinct.clone(), Some(non_parallel_bond_formula))
        } else {
            (g.t_distinct.clone(), None)
        },
    );
    current_list.insert(
        0,
        Lemma {
            hyp: g.t_precondition.clone(),
            refinement: patterns,
        },
    );
    (error, bdu_handler, current_list)
}

impl Domain for ParallelBondsDomain {
    fn complete_wake_up_relation(&self, static_: &GlobalStatic, error: Errors, wake_up: SiteToRulesTmp) -> (Errors, SiteToRulesTmp) {
        let parameters = ah::get_parameter(static_);
        let local = &self.local_static;
        // add_rules_tuples_into_wake_up_relation'
        let with_double_bonds = |error: Errors, store_map: &RuleMap<DoubleBonds>, wake_up: SiteToRulesTmp| {
            map::fold(
                &mut |rule_id: &CRuleId, m: &DoubleBonds, (error, wake_up)| {
                    map::fold(
                        &mut |(_, ((agent_type, site_type1, site_type2, _, _), (agent_type2, site_type12, site_type22, _, _))): &PairAgentsSitesStates,
                              _: &bool,
                              (error, wake_up)| {
                            add_dependencies(
                                parameters,
                                error,
                                *rule_id,
                                [(*agent_type, *site_type1), (*agent_type, *site_type2), (*agent_type2, *site_type12), (*agent_type2, *site_type22)],
                                wake_up,
                            )
                        },
                        m,
                        (error, wake_up),
                    )
                },
                store_map,
                (error, wake_up),
            )
        };
        // add_rules_tuples_into_wake_up_relation
        let with_create = |error: Errors, rule_tuples: &pbs::CreateMap, wake_up: SiteToRulesTmp| {
            map::fold(
                &mut |rule_id: &CRuleId, m: &Map<_, Vec<(AgentIdTwoSites, AgentIdTwoSites)>>, (error, wake_up)| {
                    map::fold(
                        &mut |_, list: &Vec<(AgentIdTwoSites, AgentIdTwoSites)>, (error, wake_up)| {
                            let mut acc = (error, wake_up);
                            for (u, v) in list {
                                let (_, agent_type, site_type1, site_type2, _, _) = *u;
                                let (_, agent_type2, site_type12, site_type22, _, _) = *v;
                                acc = add_dependencies(
                                    parameters,
                                    acc.0,
                                    *rule_id,
                                    [(agent_type, site_type1), (agent_type, site_type2), (agent_type2, site_type12), (agent_type2, site_type22)],
                                    acc.1,
                                );
                            }
                            acc
                        },
                        m,
                        (error, wake_up),
                    )
                },
                rule_tuples,
                (error, wake_up),
            )
        };
        let (error, wake_up) = with_double_bonds(error, &local.store_rule_double_bonds_rhs, wake_up);
        let (error, wake_up) = with_double_bonds(error, &local.store_rule_double_bonds_lhs, wake_up);
        let (error, wake_up) = with_create(error, &local.store_fst_site_create_parallel_bonds_rhs, wake_up);
        with_create(error, &local.store_snd_site_create_parallel_bonds_rhs, wake_up)
    }

    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        species: &InitialState,
    ) -> (Errors, Vec<Event>) {
        // compute_value_init
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
        let store_result = self.store_value.clone();
        let (error, (bdu_handler, store_result)) = parallel_bonds_init::collect_parallel_or_not_bonds_init(
            parameters,
            kappa_handler,
            bdu_handler,
            error,
            &self.local_static.store_tuples_of_interest,
            species,
            store_result,
            &self.local_static.restriction_mvbdu,
        );
        ah::set_mvbdu_handler(bdu_handler, dynamic);
        self.store_value = store_result;
        (error, Vec::new())
    }

    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = ah::get_parameter(static_);
        let local = &self.local_static;
        let (error, parallel_map) = match map::find_option_without_logs(parameters, error, &rule_id, &local.store_rule_double_bonds_lhs) {
            (error, None) => (error, Map::empty()),
            (error, Some(s)) => (error, s),
        };
        let list = map::bindings(&parallel_map);
        // get_bdu_guard
        let handler = ah::get_mvbdu_handler(dynamic).clone();
        let (error, handler, guard_bdu) = vb::get_bdu_guard(ah::get_guard_mvbdus(static_), rule_id, parameters, handler, error);
        ah::set_mvbdu_handler(handler, dynamic);
        let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
        let (error, b, bdu_handler, precondition_guard_mvbdu) =
            common_scan(parameters, error, bdu_handler, &local.store_tuples_of_interest, &self.store_value, &list, guard_bdu);
        ah::set_mvbdu_handler(bdu_handler, dynamic);
        if b {
            let handler = ah::get_mvbdu_handler(dynamic).clone();
            let (error, handler, precondition) =
                communication::update_state_of_guard_parameters(parameters, error, handler, precondition, &precondition_guard_mvbdu);
            ah::set_mvbdu_handler(handler, dynamic);
            (error, Some(precondition))
        } else {
            (error, None)
        }
    }

    fn maybe_reachable(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        flag: PatternMatchingFlag,
        pattern: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = ah::get_parameter(static_);
        let (error, parallel_map) = pbs::collect_double_bonds_in_pattern(parameters, error, None, pattern);
        let list = map::bindings(&parallel_map);
        let list: Vec<(PairAgentsSitesStates, bool)> = match flag {
            PatternMatchingFlag::Morphisms => {
                // List.fold_left (cons if b) [] (List.rev list): the order is kept
                list.into_iter().filter(|(_, b)| *b).collect()
            }
            PatternMatchingFlag::Embeddings => list,
        };
        let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
        let (error, bdu_handler, mvbdu_true) = vb::mvbdu_true(parameters, bdu_handler, error);
        let (error, b, bdu_handler, precondition_guard_mvbdu) = common_scan(
            parameters,
            error,
            bdu_handler,
            &self.local_static.store_tuples_of_interest,
            &self.store_value,
            &list,
            mvbdu_true,
        );
        ah::set_mvbdu_handler(bdu_handler, dynamic);
        if b {
            let handler = ah::get_mvbdu_handler(dynamic).clone();
            let (error, handler, precondition) =
                communication::update_state_of_guard_parameters(parameters, error, handler, precondition, &precondition_guard_mvbdu);
            ah::set_mvbdu_handler(handler, dynamic);
            (error, Some(precondition))
        } else {
            (error, None)
        }
    }

    fn apply_rule(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let parameters = ah::get_parameter(static_);
        let event_list: Vec<Event> = Vec::new();
        // get_state_of_guard_parameters
        let handler = ah::get_mvbdu_handler(dynamic).clone();
        let (error, handler, precondition_mvbdu) = communication::get_state_of_guard_parameters(parameters, handler, error, &precondition);
        ah::set_mvbdu_handler(handler, dynamic);
        let restriction_mvbdu = self.local_static.restriction_mvbdu.clone();
        let (error, modified_sites) = communication::init_sites_working_list(parameters, error);
        let kappa_handler = ah::get_kappa_handler(static_);
        let (error, rule) = get_rule(parameters, error, static_, rule_id);
        let rule = match rule {
            None => {
                let (error, ()) = warn(parameters, error, (FILE, 1195), "", Exn::Exit, ());
                return (error, (precondition, event_list));
            }
            Some(rule) => rule,
        };
        let parameters = &update_prefix(parameters, "\t\t");
        let dump_title = || {
            if LOCAL_TRACE || get_dump_reachability_analysis_diff(parameters) {
                let log = get_logger(parameters);
                fprintf(log, "%sUpdate information about potential double bindings", &mut [Arg::s(get_prefix(parameters))]);
                print_newline(log);
                print_newline(log);
            }
        };
        let (error, precondition, store_value1) =
            self.apply_gen(pbs::Pos::Fst, parameters, error, static_, dynamic, precondition, rule_id, &rule);
        let (error, precondition, store_value2) =
            self.apply_gen(pbs::Pos::Snd, parameters, error, static_, dynamic, precondition, rule_id, &rule);
        let mut b = if store_value1.is_empty() && store_value2.is_empty() {
            false
        } else {
            dump_title();
            true
        };
        let (error, store_value) = map::fold2(
            parameters,
            error,
            &mut |parameters, error, x, value, store_result| pbt::add_value_from_refined_tuple(parameters, error, x, value, store_result),
            &mut |parameters, error, x, value, store_result| pbt::add_value_from_refined_tuple(parameters, error, x, value, store_result),
            &mut |parameters, error, x, value1, value2, store_result| {
                let new_value = lub(value1, value2);
                pbt::add_value_from_refined_tuple(parameters, error, x, &new_value, store_result)
            },
            &store_value1,
            &store_value2,
            Map::empty(),
        );
        let empty_map: RuleMap<DoubleBonds> = Map::empty();
        // first application: record the double bonds created by the rhs;
        // not the first application (or unknown): nothing new to record
        let store_parallel_map = if is_surely_the_first_application(&precondition) {
            &self.local_static.store_rule_double_bonds_rhs
        } else {
            &empty_map
        };
        let (error, double_rhs_list) = match map::find_option_without_logs(parameters, error, &rule_id, store_parallel_map) {
            (error, None) => (error, Map::empty()),
            (error, Some(m)) => (error, m),
        };
        let (error, store_non_parallel) = map::fold(
            &mut |(_, y): &PairAgentsSitesStates, bb: &bool, (error, store_result): (Errors, Map<PairAgentSitesStates, FlatLattice<bool>>)| {
                if *bb {
                    (error, store_result)
                } else {
                    map::add_or_overwrite(parameters, error, *y, FlatLattice::Val(false), &store_result)
                }
            },
            &double_rhs_list,
            (error, Map::empty()),
        );
        let map_value = store_value;
        b = if b || store_non_parallel.is_empty() {
            b
        } else {
            dump_title();
            true
        };
        // UB-131: the handler updated by apply_gen
        let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
        let store_result = self.store_value.clone();
        let (error, (bdu_handler, store_set, store_result)) = map::fold2(
            parameters,
            error,
            &mut |parameters, error, x, value, (bdu_handler, store_set, store_result)| {
                pbt::add_value_and_event(
                    parameters,
                    error,
                    kappa_handler,
                    x,
                    value,
                    store_set,
                    store_result,
                    &precondition_mvbdu,
                    bdu_handler,
                    &restriction_mvbdu,
                )
            },
            &mut |parameters, error, x, value, (bdu_handler, store_set, store_result)| {
                pbt::add_value_and_event(
                    parameters,
                    error,
                    kappa_handler,
                    x,
                    value,
                    store_set,
                    store_result,
                    &precondition_mvbdu,
                    bdu_handler,
                    &restriction_mvbdu,
                )
            },
            &mut |parameters, error, x, value1, value2, (bdu_handler, store_set, store_result)| {
                let new_value = lub(value1, value2);
                pbt::add_value_and_event(
                    parameters,
                    error,
                    kappa_handler,
                    x,
                    &new_value,
                    store_set,
                    store_result,
                    &precondition_mvbdu,
                    bdu_handler,
                    &restriction_mvbdu,
                )
            },
            &map_value,
            &store_non_parallel,
            (bdu_handler, Set::empty(), store_result),
        );
        self.store_value = store_result;
        let (error, modified_sites) = discover_a_new_pair_of_modify_sites(parameters, error, &store_set, modified_sites);
        let (error, store_parallel) = map::fold(
            &mut |xy: &PairAgentsSitesStates, bb: &bool, (error, store_result): (Errors, Map<PairAgentSitesStates, FlatLattice<bool>>)| {
                if *bb {
                    map::add_or_overwrite(parameters, error, pbt::project2(xy), FlatLattice::Val(true), &store_result)
                } else {
                    (error, store_result)
                }
            },
            &double_rhs_list,
            (error, Map::empty()),
        );
        b = if b || store_parallel.is_empty() {
            b
        } else {
            dump_title();
            true
        };
        let store_result = self.store_value.clone();
        let (error, (bdu_handler, store_set, store_result)) = map::fold(
            &mut |x: &PairAgentSitesStates, value: &FlatLattice<bool>, (error, (bdu_handler, store_set, store_result))| {
                pbt::add_value_and_event(
                    parameters,
                    error,
                    kappa_handler,
                    x,
                    value,
                    store_set,
                    store_result,
                    &precondition_mvbdu,
                    bdu_handler,
                    &restriction_mvbdu,
                )
            },
            &store_parallel,
            (error, (bdu_handler, store_set, store_result)),
        );
        self.store_value = store_result;
        ah::set_mvbdu_handler(bdu_handler, dynamic);
        let (error, modified_sites) = discover_a_new_pair_of_modify_sites(parameters, error, &store_set, modified_sites);
        if b && (LOCAL_TRACE || get_dump_reachability_analysis_diff(parameters)) {
            print_newline(get_logger(parameters));
        }
        let (error, event_list) = communication::fold_sites(
            parameters,
            error,
            &mut |_, error, s, (), mut event_list: Vec<Event>| {
                event_list.insert(0, Event::ModifiedSites(s));
                (error, event_list)
            },
            &modified_sites,
            event_list,
        );
        (error, (precondition, event_list))
    }

    fn apply_one_side_effect(
        &mut self,
        _static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        _rule_id: CRuleId,
        _side_effect: (SideEffectSource, SideEffectTarget),
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        (error, (precondition, Vec::new()))
    }

    fn apply_event_list(
        &mut self,
        _static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        _event_list: &[Event],
    ) -> (Errors, Vec<Event>) {
        (error, Vec::new())
    }

    fn stabilize(&mut self, _static_: &GlobalStatic, _dynamic: &mut GlobalDynamic, error: Errors) -> Errors {
        error
    }

    fn print(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _dead_rules: Option<&DeadRulesFn>,
        log: &Logger,
    ) -> Errors {
        let kappa_handler = ah::get_kappa_handler(static_);
        let parameters = ah::get_parameter(static_);
        let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
        let (error, bdu_handler) = if get_dump_reachability_analysis_result(parameters) {
            fprintf(log, "------------------------------------------------------------\n", &mut []);
            fprintf(log, "* Properties of pairs of bonds\n", &mut []);
            fprintf(log, "------------------------------------------------------------\n", &mut []);
            let restriction_bdu = &self.local_static.restriction_mvbdu;
            map::fold(
                &mut |tuple: &PairAgentSitesStates, value: &Mvbdu, (error, bdu_handler)| {
                    pbt::print_parallel_constraint(
                        true,
                        true,
                        true,
                        true,
                        parameters,
                        error,
                        kappa_handler,
                        tuple,
                        value,
                        bdu_handler,
                        restriction_bdu,
                    )
                },
                &self.store_value,
                (error, bdu_handler),
            )
        } else {
            (error, bdu_handler)
        };
        ah::set_mvbdu_handler(bdu_handler, dynamic);
        error
    }

    fn export(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let domain_name = "Parallel bonds";
        let bdu_handler = ah::get_mvbdu_handler(dynamic).clone();
        let restriction_bdu = &self.local_static.restriction_mvbdu;
        let (error, bdu_handler, current_lemma_list) = map::fold(
            &mut |tuple: &PairAgentSitesStates, value: &Mvbdu, (error, bdu_handler, current_lemma_list): (Errors, MvbduHandler, Vec<Lemma<sg::T>>)| {
                let (error, bdu_handler, c) =
                    pbt::compute_mvbdus_and_parallel_constraints(parameters, bdu_handler, error, value, restriction_bdu);
                let ((_, site, site1, _, _), _) = *tuple;
                let (error, g) = pbt::build_tuple_graphs(parameters, error, kappa_handler, tuple);
                if site > site1 {
                    (error, bdu_handler, current_lemma_list)
                } else if c.depends_on_parameters {
                    export_with_formula(parameters, error, kappa_handler, bdu_handler, &c, current_lemma_list, &g)
                } else {
                    let current_lemma_list = export_without_formula(parameters, &g, &c, current_lemma_list);
                    (error, bdu_handler, current_lemma_list)
                }
            },
            &self.store_value,
            (error, bdu_handler, Vec::new()),
        );
        ah::set_mvbdu_handler(bdu_handler, dynamic);
        let (error, internal_constraints_list) = match rs::get_internal_constraints_list(&kasa_state) {
            None => warn(parameters, error, (FILE, 1696), "", Exn::Exit, Vec::new()),
            Some(l) => (error, l.clone()),
        };
        let mut current_lemma_list = current_lemma_list;
        current_lemma_list.reverse();
        let mut pair_list = internal_constraints_list;
        pair_list.insert(0, (domain_name.to_string(), current_lemma_list));
        let kasa_state = rs::set_internal_constraints_list(pair_list, kasa_state);
        (error, kasa_state)
    }

    fn get_dead_rules(&self, _static_: &GlobalStatic, _dynamic: &GlobalDynamic) -> DeadRulesFn {
        crate::analyzer_domain_sig::dummy_dead_rules()
    }

    fn get_side_effects(&self, _static_: &GlobalStatic, _dynamic: &GlobalDynamic) -> SideEffectsFn {
        crate::analyzer_domain_sig::dummy_side_effects()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
