//! Port of core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml:
//! the abstract domain recording the relations between the states of two
//! sites of two agents connected by a bond (Phase 8c, fork T).
//!
//! `store_value` maps each tuple (A,x,y,B,z,t) to an mvbdu whose first two
//! variables (`FST_SITE`, `SND_SITE`) are the states of y and t, the other
//! ones the guard parameters. The OCaml record updates of the dynamic
//! information are in-place updates of `self` / `dynamic`.

use crate::analyzer_domain_sig::{
    dummy_dead_rules, dummy_side_effects, DeadRulesFn, Domain, SideEffectSource, SideEffectTarget, SideEffectsFn,
};
use crate::analyzer_headers::{self as ah, GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_map;
use crate::common_static::{self, SiteToRulesTmp};
use crate::communication::{self, Event, Path, PathDefinedIn, PathInPattern, Precondition, SiteWorkingList, Step};
use crate::mvbdu_api;
use crate::site_across_bonds_domain_static::{self as st, BasicStaticInformation};
use crate::site_across_bonds_domain_type::{
    self as ty, AgentSitesState, BduHandler, Mvbdu, PairAgentSitesPStates, PairAgentSitesPStatesSet, PairAgentSitesState,
    PairAgentSitesStateMap, PairAgentSitesStateSet, PairSiteSet,
};
use crate::translation_in_natural_language as tnl;
use crate::usual_domains::FlatLattice;
use kappa_kasa::backend::ckappa_site_graph;
use kappa_kasa::frontend::cckappa_sig::{Agent, EnrichedRule, KappaHandler, Mixture};
use kappa_kasa::frontend::ckappa_sig::{
    self as ck, views_bdu, AgentsSiteStateSet, CAgentId, CAgentName, CRuleId, CSiteName, CState, PairAgentsSiteStateSet,
    FST_SITE, SND_SITE,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_kasa::public_data::Lemma;
use kappa_kasa::remanent_state::{self as rs, State};
use kappa_kasa::site_graphs::site_graphs as sg;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::{check_point, warn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{self as rp, get_logger, get_prefix};
use kappa_params::remanent_parameters_sig::{Parameters, ReachabilityOutput};
use kappa_params::story_profiling::{self, StepKind};
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::{map, proj, set};

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

const LOCAL_TRACE: bool = false;
const DOMAIN_NAME: &str = "Site accross bonds domain";

/// `Site_across_bonds_domain.Domain`: its static information and `store_value`
pub struct SiteAcrossBondsDomain {
    pub store_basic_static_information: BasicStaticInformation,
    pub store_value: PairAgentSitesStateMap<Mvbdu>,
}

type Acc = (Errors, bool, Precondition, SiteWorkingList);

fn get_rule(parameters: &Parameters, error: Errors, static_: &GlobalStatic, r_id: CRuleId) -> (Errors, Option<EnrichedRule>) {
    ok(NearlyInfImperatif::get(parameters, error, r_id, &ah::get_cc_code(static_).rules))
}

fn handler_of(dynamic: &GlobalDynamic) -> BduHandler {
    ah::get_mvbdu_handler(dynamic).clone()
}

fn mvbdu_false(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Mvbdu) {
    let (error, h, b) = views_bdu::mvbdu_false(ah::get_parameter(static_), handler_of(dynamic), error);
    ah::set_mvbdu_handler(h, dynamic);
    (error, b)
}

fn mvbdu_true(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Mvbdu) {
    let (error, h, b) = views_bdu::mvbdu_true(ah::get_parameter(static_), handler_of(dynamic), error);
    ah::set_mvbdu_handler(h, dynamic);
    (error, b)
}

fn get_state_of_guard_parameters(
    parameters: &Parameters,
    dynamic: &mut GlobalDynamic,
    error: Errors,
    precondition: &Precondition,
) -> (Errors, Mvbdu) {
    let (error, h, s) = communication::get_state_of_guard_parameters(parameters, handler_of(dynamic), error, precondition);
    ah::set_mvbdu_handler(h, dynamic);
    (error, s)
}

/// `context rule_id agent_id site_type`
fn context(rule_id: CRuleId, agent_id: CAgentId, site_type: CSiteName) -> String {
    format!(" rule {rule_id} agent_id {agent_id} site_type {site_type}")
}

/// `scan_rule`
fn scan_rule(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule_id: CRuleId,
    static_: &GlobalStatic,
    local: &mut BasicStaticInformation,
) -> Errors {
    let views = &mut local.store_potential_tuple_pair_views;
    // UB-121: the rule's own tuples (upstream folded them into the global
    // set and mapped the rule to the cumulative set of the rules scanned so
    // far, a wake-up relation that depends on the order of the rules)
    let (error, rule_tuple_pair) = st::collect_potential_tuple_pair(
        parameters,
        error,
        kappa_handler,
        rule_id,
        ah::get_bonds_rhs(static_),
        ah::get_views_rhs(static_),
        PairAgentSitesStateSet::empty(),
    );
    let (error, r) = set::union(parameters, error, &views.store_potential_tuple_pair, &rule_tuple_pair);
    views.store_potential_tuple_pair = r;
    let (error, r) = st::collect_potential_tuple_pair_rule_rhs(
        parameters,
        error,
        rule_id,
        rule_tuple_pair,
        &views.store_potential_tuple_pair_rule_rhs,
    );
    views.store_potential_tuple_pair_rule_rhs = r;
    let (error, r) = st::collect_potential_tuple_pair_lhs(
        parameters,
        error,
        kappa_handler,
        rule_id,
        ah::get_bonds_lhs(static_),
        ah::get_views_lhs(static_),
        &views.store_potential_tuple_pair_lhs,
    );
    views.store_potential_tuple_pair_lhs = r;
    error
}

/// `scan_rules`
fn scan_rules(static_: &GlobalStatic, local: &mut BasicStaticInformation, error: Errors) -> Errors {
    let parameters = ah::get_parameter(static_);
    let compil = ah::get_cc_code(static_);
    let kappa_handler = ah::get_kappa_handler(static_);
    let (error, ()) = ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, rule_id, _rule: EnrichedRule, ()| {
            Ok((scan_rule(parameters, error, kappa_handler, rule_id, static_, local), ()))
        },
        &compil.rules,
        (),
    ));
    let tuple_pair = local.store_potential_tuple_pair_views.store_potential_tuple_pair.clone();
    let (error, r) = st::collect_partition_created_bonds_map(parameters, error, &tuple_pair);
    local.store_potential_tuple_pair_creation_bonds.store_partition_created_bonds_map = r;
    let (error, r) = st::collect_partition_modified_map_1(parameters, error, &tuple_pair);
    local.store_potential_tuple_pair_modification.store_partition_modified_map_1 = r;
    let (error, r) = st::collect_partition_modified_map_2(parameters, error, &tuple_pair);
    local.store_potential_tuple_pair_modification.store_partition_modified_map_2 = r;
    let rule_rhs = local.store_potential_tuple_pair_views.store_potential_tuple_pair_rule_rhs.clone();
    let modif = &mut local.store_potential_tuple_pair_modification;
    let (error, r) = st::collect_rule_partition_modified_map_1(
        parameters,
        error,
        &rule_rhs,
        modif.store_rule_partition_modified_map_1.clone(),
    );
    modif.store_rule_partition_modified_map_1 = r;
    let (error, r) = st::collect_rule_partition_modified_map_2(
        parameters,
        error,
        &rule_rhs,
        modif.store_rule_partition_modified_map_2.clone(),
    );
    modif.store_rule_partition_modified_map_2 = r;
    let created = &mut local.store_potential_tuple_pair_creation_bonds;
    let (error, r) = st::collect_partition_created_bonds_map_1(
        parameters,
        error,
        &created.store_partition_created_bonds_map,
        created.store_partition_created_bonds_map_1.clone(),
    );
    created.store_partition_created_bonds_map_1 = r;
    let (error, r) = st::collect_partition_created_bonds_map_2(
        parameters,
        error,
        &created.store_partition_created_bonds_map,
        created.store_partition_created_bonds_map_2.clone(),
    );
    created.store_partition_created_bonds_map_2 = r;
    let (error, r) = st::collect_rule_partition_created_bonds_map_1(
        parameters,
        error,
        &rule_rhs,
        created.store_rule_partition_created_bonds_map_1.clone(),
    );
    created.store_rule_partition_created_bonds_map_1 = r;
    // UB-122: upstream computed map_2 with collect_rule_partition_created_bonds_map_1
    // (no observable difference: both re-union the partition of each rule)
    let (error, r) = st::collect_rule_partition_created_bonds_map_2(
        parameters,
        error,
        &rule_rhs,
        created.store_rule_partition_created_bonds_map_2.clone(),
    );
    created.store_rule_partition_created_bonds_map_2 = r;
    // restrict the tuples in the lhs to the tuples of interest
    let views = &mut local.store_potential_tuple_pair_views;
    let tuples = &views.store_potential_tuple_pair;
    views.store_potential_tuple_pair_lhs = map::map(
        &mut |s: &PairAgentSitesPStatesSet| {
            s.filter(&mut |((a, b, c, d, _), (a2, b2, c2, d2, _)): &PairAgentSitesPStates| {
                tuples.mem(&((*a, *b, *c, *d), (*a2, *b2, *c2, *d2)))
            })
        },
        &views.store_potential_tuple_pair_lhs,
    );
    error
}

/// `initialize`
pub fn initialize(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    let parameters = ah::get_parameter(static_);
    let log_info = ah::get_log_info(dynamic).clone();
    let (error, log_info) = story_profiling::add_event(
        parameters,
        error,
        StepKind::DomainInitialization(DOMAIN_NAME.to_string()),
        None,
        log_info,
    );
    ah::set_log_info(log_info, dynamic);
    let mut local = st::init_basic_static_information();
    let error = scan_rules(static_, &mut local, error);
    let log_info = ah::get_log_info(dynamic).clone();
    let (error, log_info) = story_profiling::close_event(
        parameters,
        error,
        StepKind::DomainInitialization(DOMAIN_NAME.to_string()),
        None,
        log_info,
    );
    ah::set_log_info(log_info, dynamic);
    (
        error,
        Box::new(SiteAcrossBondsDomain {
            store_basic_static_information: local,
            store_value: map::empty(),
        }),
        Vec::new(),
    )
}

/// `add_rules_tuples_into_wake_up_relation`
fn add_rules_tuples_into_wake_up_relation(
    parameters: &Parameters,
    error: Errors,
    rule_tuples: &ck::RuleMap<PairAgentSitesStateSet>,
    wake_up: SiteToRulesTmp,
) -> (Errors, SiteToRulesTmp) {
    rule_tuples.fold((error, wake_up), &mut |rule_id, tuple_pairs, (error, wake_up)| {
        tuple_pairs.fold(
            |(x, y), (error, wake_up)| {
                let (agent_type, site_type1, site_type2, _) = *x;
                let (agent_type2, site_type12, site_type22, _) = *y;
                let (error, wake_up) =
                    common_static::add_dependency_site_rule(parameters, error, agent_type, site_type1, *rule_id, wake_up);
                let (error, wake_up) =
                    common_static::add_dependency_site_rule(parameters, error, agent_type, site_type2, *rule_id, wake_up);
                let (error, wake_up) =
                    common_static::add_dependency_site_rule(parameters, error, agent_type2, site_type12, *rule_id, wake_up);
                common_static::add_dependency_site_rule(parameters, error, agent_type2, site_type22, *rule_id, wake_up)
            },
            (error, wake_up),
        )
    })
}

/// `build_mvbdu_range_list`
fn build_mvbdu_range_list(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    tuple: &PairAgentSitesPStates,
    mvbdu_value: &Mvbdu,
) -> (Errors, Mvbdu) {
    let ((_, _, _, _, pair_of_state2), (_, _, _, _, pair_of_state2b)) = *tuple;
    let pair_list = [
        (FST_SITE, pair_of_state2),
        (SND_SITE, pair_of_state2b),
    ];
    let (error, h, mvbdu) = views_bdu::mvbdu_of_range_list(parameters, handler_of(dynamic), error, &pair_list);
    let (error, h, new_mvbdu) = views_bdu::mvbdu_and(parameters, h, error, &mvbdu, mvbdu_value);
    ah::set_mvbdu_handler(h, dynamic);
    (error, new_mvbdu)
}

/// `common_scan`: `(error, bool, precondition_bdu)`
fn common_scan(
    parameters: &Parameters,
    error: Errors,
    bdu_false: &Mvbdu,
    dynamic: &mut GlobalDynamic,
    store_value: &PairAgentSitesStateMap<Mvbdu>,
    list: &[PairAgentSitesPStates],
    guard_bdu: Mvbdu,
) -> (Errors, bool, Mvbdu) {
    let mut error = error;
    let mut precondition_bdu = guard_bdu.clone();
    for tuple in list {
        let ((b, c, d, e, _), (b2, c2, d2, e2, _)) = *tuple;
        let tuple2: PairAgentSitesState = ((b, c, d, e), (b2, c2, d2, e2));
        let (e1, mvbdu_value) = ty::get_mvbdu_from_tuple_pair(parameters, error, &tuple2, bdu_false, store_value);
        let (e1, h, mvbdu_value_with_guard) =
            ck::mvbdu_and_for_guards(parameters, handler_of(dynamic), e1, &mvbdu_value, &guard_bdu);
        ah::set_mvbdu_handler(h, dynamic);
        let (e1, new_mvbdu) = build_mvbdu_range_list(parameters, e1, dynamic, tuple, &mvbdu_value_with_guard);
        if views_bdu::equal(&new_mvbdu, bdu_false) {
            return (e1, false, bdu_false.clone());
        }
        let (e1, h, bdu_restricted_to_guards) =
            ty::mvbdu_project_abstract_away_sites(parameters, handler_of(dynamic), e1, &new_mvbdu);
        let (e1, h, bdu_inter) = ck::mvbdu_and_for_guards(parameters, h, e1, &precondition_bdu, &bdu_restricted_to_guards);
        ah::set_mvbdu_handler(h, dynamic);
        error = e1;
        precondition_bdu = bdu_inter;
    }
    (error, true, precondition_bdu)
}


/// `whether_or_not_it_has_precondition`
fn whether_or_not_it_has_precondition(
    parameters: &Parameters,
    error: Errors,
    bdu_false: &Mvbdu,
    tuple_set: &PairAgentSitesPStatesSet,
    dynamic: &mut GlobalDynamic,
    store_value: &PairAgentSitesStateMap<Mvbdu>,
    precondition: Precondition,
    guard_bdu: Mvbdu,
) -> (Errors, Option<Precondition>) {
    let list = set::elements(tuple_set);
    let (error, bool, precondition_bdu) =
        common_scan(parameters, error, bdu_false, dynamic, store_value, &list, guard_bdu);
    let (error, h, precondition) =
        communication::update_state_of_guard_parameters(parameters, error, handler_of(dynamic), precondition, &precondition_bdu);
    ah::set_mvbdu_handler(h, dynamic);
    if bool {
        (error, Some(precondition))
    } else {
        (error, None)
    }
}

/// `check_association_list`
fn check_association_list(
    parameters: &Parameters,
    error: Errors,
    bdu_false: &Mvbdu,
    pair: &PairAgentSitesState,
    check: &[(ck::CMvbduVar, CState)],
    dynamic: &mut GlobalDynamic,
    store_value: &PairAgentSitesStateMap<Mvbdu>,
) -> (Errors, bool) {
    let (error, h, mvbdu) = views_bdu::mvbdu_of_association_list(parameters, handler_of(dynamic), error, check);
    let (error, h, bool) = ty::check(parameters, error, bdu_false, h, pair, &mvbdu, store_value);
    ah::set_mvbdu_handler(h, dynamic);
    (error, bool)
}

/// `build_mvbdu_association_list`: `(error, bool, modified_sites)`
#[allow(clippy::too_many_arguments)]
fn build_mvbdu_association_list(
    parameters: &Parameters,
    error: Errors,
    bdu_false: &Mvbdu,
    kappa_handler: &KappaHandler,
    dump_title: &mut dyn FnMut(),
    bool: bool,
    modified_sites: SiteWorkingList,
    pair: &PairAgentSitesState,
    pair_list: &[(ck::CMvbduVar, CState)],
    dynamic: &mut GlobalDynamic,
    store_value: &mut PairAgentSitesStateMap<Mvbdu>,
    guard_bdu: &Mvbdu,
    restriction_bdu: &Mvbdu,
) -> (Errors, bool, SiteWorkingList) {
    let store_result = store_value.clone();
    let (error, h, mvbdu) = views_bdu::mvbdu_of_association_list(parameters, handler_of(dynamic), error, pair_list);
    let (error, h, mvbdu_with_guard) = ck::mvbdu_and_for_guards(parameters, h, error, &mvbdu, guard_bdu);
    let (error, bool, h, modified_sites, store_result) = ty::add_link_and_check(
        parameters,
        error,
        bdu_false,
        h,
        kappa_handler,
        bool,
        dump_title,
        pair,
        &mvbdu_with_guard,
        modified_sites,
        store_result,
        restriction_bdu,
    );
    *store_value = store_result;
    ah::set_mvbdu_handler(h, dynamic);
    (error, bool, modified_sites)
}

/// `apply_rule_created_bonds`
#[allow(clippy::too_many_arguments)]
fn apply_rule_created_bonds(
    local: &BasicStaticInformation,
    store_value: &mut PairAgentSitesStateMap<Mvbdu>,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    error: Errors,
    bool: bool,
    dump_title: &mut dyn FnMut(),
    rule_id: CRuleId,
    rule: &EnrichedRule,
    precondition: Precondition,
    modified_sites: SiteWorkingList,
) -> Acc {
    let parameters = ah::get_parameter(static_);
    let kappa_handler = ah::get_kappa_handler(static_);
    let (error, bdu_false) = mvbdu_false(static_, dynamic, error);
    let (error, guard_bdu) = get_state_of_guard_parameters(parameters, dynamic, error, &precondition);
    let restriction_bdu = ah::get_restriction_mvbdu(static_);
    let (error, created_bonds_set) = common_map::get_rule_id_map_and_set(
        parameters,
        error,
        rule_id,
        PairAgentsSiteStateSet::empty(),
        ah::get_action_binding(static_),
    );
    let (error, created_bonds_set) = created_bonds_set.fold(
        |(t, u), (error, modified_sites)| set::add_when_not_in(parameters, error, (*u, *t), &modified_sites),
        (error, created_bonds_set.clone()),
    );
    let partition = &local.store_potential_tuple_pair_creation_bonds.store_partition_created_bonds_map;
    created_bonds_set.fold(
        |(t, u), (error, bool, precondition, modified_sites)| {
            let (agent_id_t, agent_type_t, site_type_t, state_t) = *t;
            let (agent_id_u, agent_type_u, site_type_u, state_u) = *u;
            let (error, potential_tuple_pair_set) = match map::find_option_without_logs(
                parameters,
                error,
                &((agent_type_t, site_type_t, state_t), (agent_type_u, site_type_u, state_u)),
                partition,
            ) {
                (error, None) => (error, PairAgentSitesStateSet::empty()),
                (error, Some(s)) => (error, s),
            };
            let (error, proj_set): (Errors, PairSiteSet) = proj::proj_set(
                &mut |((_, _, d, _), (_, _, d2, _)): &PairAgentSitesState| (*d, *d2),
                parameters,
                error,
                &potential_tuple_pair_set,
            );
            proj_set.fold(
                |(site_type_x2, site_type_y2), (error, bool, precondition, modified_sites)| {
                    let (error2, state_list_x) = communication::get_state_of_site_in_postcondition(
                        error.clone(),
                        static_,
                        dynamic,
                        (rule_id, rule),
                        agent_id_t,
                        *site_type_x2,
                        &precondition,
                    );
                    let error = check_point(
                        parameters,
                        error,
                        error2,
                        pos(1087),
                        &context(rule_id, agent_id_t, *site_type_x2),
                        Exn::Exit,
                    );
                    let (error2, state_list_y) = communication::get_state_of_site_in_postcondition(
                        error.clone(),
                        static_,
                        dynamic,
                        (rule_id, rule),
                        agent_id_u,
                        *site_type_y2,
                        &precondition,
                    );
                    let error = check_point(
                        parameters,
                        error,
                        error2,
                        pos(1098),
                        &context(rule_id, agent_id_u, *site_type_y2),
                        Exn::Exit,
                    );
                    if state_list_x.is_empty() || state_list_y.is_empty() {
                        let (error, ()) = warn(
                            parameters,
                            error,
                            pos(1109),
                            "empty list in potential states in post condition",
                            Exn::Exit,
                            (),
                        );
                        return (error, bool, precondition, modified_sites);
                    }
                    let mut acc = (error, bool, modified_sites);
                    for state_x in &state_list_x {
                        for state_y in &state_list_y {
                            let pair_list = [(FST_SITE, *state_x), (SND_SITE, *state_y)];
                            let pair = (
                                (agent_type_t, site_type_t, *site_type_x2, state_t),
                                (agent_type_u, site_type_u, *site_type_y2, state_u),
                            );
                            let (error, bool, modified_sites) = acc;
                            acc = build_mvbdu_association_list(
                                parameters,
                                error,
                                &bdu_false,
                                kappa_handler,
                                dump_title,
                                bool,
                                modified_sites,
                                &pair,
                                &pair_list,
                                dynamic,
                                store_value,
                                &guard_bdu,
                                restriction_bdu,
                            );
                        }
                    }
                    let (error, bool, modified_sites) = acc;
                    (error, bool, precondition, modified_sites)
                },
                (error, bool, precondition, modified_sites),
            )
        },
        (error, bool, precondition, modified_sites),
    )
}

/// the common part of `get_state_of_site_in_pre_post_condition_2` and
/// `get_state_of_site_in_precondition_2`
#[allow(clippy::too_many_arguments)]
fn state_list_of_path(
    error: Errors,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    path: &PathInPattern<'_>,
    precondition: &Precondition,
    agent_type: CAgentName,
    site_type: CSiteName,
    line: i64,
) -> (Errors, Vec<CState>) {
    let (error, state_list_lattice) = communication::get_state_of_site(error, precondition, static_, dynamic, path);
    match state_list_lattice {
        FlatLattice::Val(l) => (error, l),
        FlatLattice::Undefined => (error, Vec::new()),
        FlatLattice::Any => {
            let parameter = ah::get_parameter(static_);
            let (error, ()) = if rp::get_view_analysis(parameter) {
                warn(parameter, error, pos(line), "", Exn::Exit, ())
            } else {
                (error, ())
            };
            handler::state_list(parameter, ah::get_kappa_handler(static_), error, agent_type, site_type)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PosSel {
    Fst,
    Snd,
}

/// `get_state_of_site_in_postcondition_gen`
#[allow(clippy::too_many_arguments)]
fn get_state_of_site_in_postcondition_gen(
    pos_sel: PosSel,
    error: Errors,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    rule: (CRuleId, &EnrichedRule),
    agent_id_mod: CAgentId,
    x: &AgentSitesState,
    y: &AgentSitesState,
    precondition: &Precondition,
) -> (Errors, Vec<CState>) {
    let (agent_type_x, site_type_x, site_type_x2, _) = *x;
    let (agent_type_y, site_type_y, site_type_y2, _) = *y;
    let (site_out, agent_type_in, site_in, site) = match pos_sel {
        PosSel::Fst => (site_type_x, agent_type_y, site_type_y, site_type_y2),
        PosSel::Snd => (site_type_y, agent_type_x, site_type_x, site_type_x2),
    };
    let path = PathInPattern {
        defined_in: PathDefinedIn::Rhs(rule.0, rule.1),
        path: Path {
            agent_id: agent_id_mod,
            relative_address: vec![Step { site_out, site_in, agent_type_in }],
            site,
        },
    };
    // in the `Any` case, the states of the path's site (UB-120: upstream
    // listed the states of the bond site `site_in`)
    state_list_of_path(error, static_, dynamic, &path, precondition, agent_type_in, site, 1192)
}

/// `get_state_of_site_in_precondition_2`
#[allow(clippy::too_many_arguments)]
fn get_state_of_site_in_precondition_2(
    error: Errors,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    rule: (CRuleId, &EnrichedRule),
    agent_id: CAgentId,
    agent_type: CAgentName,
    site: CSiteName,
    precondition: &Precondition,
) -> (Errors, Vec<CState>) {
    let path = PathInPattern {
        defined_in: PathDefinedIn::Lhs(rule.0, rule.1),
        path: Path {
            agent_id,
            relative_address: Vec::new(),
            site,
        },
    };
    state_list_of_path(error, static_, dynamic, &path, precondition, agent_type, site, 1230)
}

/// `apply_rule_modified_explicity_gen`
#[allow(clippy::too_many_arguments)]
fn apply_rule_modified_explicity_gen(
    pos_sel: PosSel,
    bdu_false: &Mvbdu,
    local: &BasicStaticInformation,
    store_value: &mut PairAgentSitesStateMap<Mvbdu>,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    error: Errors,
    bool: bool,
    dump_title: &mut dyn FnMut(),
    rule_id: CRuleId,
    rule: &EnrichedRule,
    precondition: Precondition,
    modified_set: &AgentsSiteStateSet,
    modified_sites: SiteWorkingList,
) -> Acc {
    let parameters = ah::get_parameter(static_);
    let kappa_handler = ah::get_kappa_handler(static_);
    let modif = &local.store_potential_tuple_pair_modification;
    let store_partition_modified_map = match pos_sel {
        PosSel::Fst => &modif.store_partition_modified_map_1,
        PosSel::Snd => &modif.store_partition_modified_map_2,
    };
    let (error, guard_bdu) = get_state_of_guard_parameters(parameters, dynamic, error, &precondition);
    let restriction_bdu = ah::get_restriction_mvbdu(static_);
    modified_set.fold(
        |mod_tuple, (error, bool, precondition, modified_sites)| {
            let (agent_id_mod, agent_type_mod, site_type_mod, state_mod) = *mod_tuple;
            let (error, potential_tuple_pair_set) = match map::find_option_without_logs(
                parameters,
                error,
                &(agent_type_mod, site_type_mod),
                store_partition_modified_map,
            ) {
                (error, None) => (error, PairAgentSitesStateSet::empty()),
                (error, Some(s)) => (error, s),
            };
            potential_tuple_pair_set.fold(
                |(x, y), (error, bool, precondition, modified_sites)| {
                    let (agent_type_x, site_type_x, site_type_x2, state_x) = *x;
                    let (agent_type_y, site_type_y, site_type_y2, state_y) = *y;
                    let (error2, state_list_other_post) = get_state_of_site_in_postcondition_gen(
                        pos_sel,
                        error.clone(),
                        static_,
                        dynamic,
                        (rule_id, rule),
                        agent_id_mod,
                        x,
                        y,
                        &precondition,
                    );
                    let (error2, (agent_y, site_y)) =
                        ty::convert_single_without_state(parameters, error2, kappa_handler, (agent_type_y, site_type_y));
                    let (error2, (agent_x, site_x)) =
                        ty::convert_single_without_state(parameters, error2, kappa_handler, (agent_type_x, site_type_x));
                    if !error2.ptr_eq(&error) {
                        lfprintf!(
                            get_logger(parameters),
                            "\nWRONG TUPLE: !!! \n Rule %i agent_id_t: %i%s:%s( site_type_x: %i:%s), agent_type_y:%i:%s: (site_type_y:%i:%s) \n",
                            rule_id,
                            agent_id_mod,
                            match pos_sel {
                                PosSel::Fst => "->",
                                PosSel::Snd => "<-",
                            },
                            agent_x.as_str(),
                            site_type_x,
                            site_x.as_str(),
                            agent_type_y,
                            agent_y.as_str(),
                            site_type_y,
                            site_y.as_str()
                        );
                    }
                    let error = check_point(
                        parameters,
                        error,
                        error2,
                        pos(1349),
                        // the modified site of the side (UB-124 (c): upstream named site_type'_x for Snd too)
                        &context(
                            rule_id,
                            agent_id_mod,
                            match pos_sel {
                                PosSel::Fst => site_type_x2,
                                PosSel::Snd => site_type_y2,
                            },
                        ),
                        Exn::Exit,
                    );
                    let (error2, state_list_other) = {
                        let (error, agent) = match ok(QuickNearlyInfImperatif::get(
                            parameters,
                            error.clone(),
                            agent_id_mod,
                            &rule.e_rule_c_rule.rule_lhs.views,
                        )) {
                            (error, None) => warn(parameters, error, pos(1360), "", Exn::Exit, Agent::Ghost),
                            (error, Some(a)) => (error, a),
                        };
                        match agent {
                            Agent::Ghost | Agent::UnknownAgent(..) | Agent::DeadAgent(..) => (error, Vec::new()),
                            Agent::Agent(_) => get_state_of_site_in_precondition_2(
                                error,
                                static_,
                                dynamic,
                                (rule_id, rule),
                                agent_id_mod,
                                agent_type_mod,
                                site_type_mod,
                                &precondition,
                            ),
                        }
                    };
                    let error = check_point(
                        parameters,
                        error,
                        error2,
                        pos(1375),
                        &context(rule_id, agent_id_mod, site_type_mod),
                        Exn::Exit,
                    );
                    let not_modified = state_list_other_post.len() != 1;
                    let mut acc = (error, bool, modified_sites);
                    for state_other in &state_list_other_post {
                        let pair_list = match pos_sel {
                            PosSel::Fst => [(FST_SITE, state_mod), (SND_SITE, *state_other)],
                            PosSel::Snd => [(FST_SITE, *state_other), (SND_SITE, state_mod)],
                        };
                        let pair = (
                            (agent_type_x, site_type_x, site_type_x2, state_x),
                            (agent_type_y, site_type_y, site_type_y2, state_y),
                        );
                        let mut check: Vec<(ck::CMvbduVar, CState)> = match (state_list_other.as_slice(), pos_sel) {
                            ([a], PosSel::Fst) => vec![(FST_SITE, *a)],
                            ([a], PosSel::Snd) => vec![(SND_SITE, *a)],
                            _ => Vec::new(),
                        };
                        if not_modified {
                            match pos_sel {
                                PosSel::Fst => check.insert(0, (SND_SITE, *state_other)),
                                PosSel::Snd => check.insert(0, (FST_SITE, *state_other)),
                            }
                        }
                        let (error, bool, modified_sites) = acc;
                        let (error, unmodified_sites_ok) =
                            check_association_list(parameters, error, bdu_false, &pair, &check, dynamic, store_value);
                        acc = if unmodified_sites_ok {
                            build_mvbdu_association_list(
                                parameters,
                                error,
                                bdu_false,
                                kappa_handler,
                                dump_title,
                                bool,
                                modified_sites,
                                &pair,
                                &pair_list,
                                dynamic,
                                store_value,
                                &guard_bdu,
                                restriction_bdu,
                            )
                        } else {
                            (error, bool, modified_sites)
                        };
                    }
                    let (error, bool, modified_sites) = acc;
                    (error, bool, precondition, modified_sites)
                },
                (error, bool, precondition, modified_sites),
            )
        },
        (error, bool, precondition, modified_sites),
    )
}

/// `apply_rule_modified_explicity`
#[allow(clippy::too_many_arguments)]
fn apply_rule_modified_explicity(
    local: &BasicStaticInformation,
    store_value: &mut PairAgentSitesStateMap<Mvbdu>,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    error: Errors,
    bool: bool,
    dump_title: &mut dyn FnMut(),
    rule_id: CRuleId,
    rule: &EnrichedRule,
    precondition: Precondition,
    modified_sites: SiteWorkingList,
) -> Acc {
    let parameters = ah::get_parameter(static_);
    let (error, bdu_false) = mvbdu_false(static_, dynamic, error);
    let (error, modified_set) = common_map::get_rule_id_map_and_set(
        parameters,
        error,
        rule_id,
        AgentsSiteStateSet::empty(),
        ah::get_modified_map(static_),
    );
    let (error, bool, precondition, modified_sites) = apply_rule_modified_explicity_gen(
        PosSel::Fst,
        &bdu_false,
        local,
        store_value,
        static_,
        dynamic,
        error,
        bool,
        dump_title,
        rule_id,
        rule,
        precondition,
        &modified_set,
        modified_sites,
    );
    apply_rule_modified_explicity_gen(
        PosSel::Snd,
        &bdu_false,
        local,
        store_value,
        static_,
        dynamic,
        error,
        bool,
        dump_title,
        rule_id,
        rule,
        precondition,
        &modified_set,
        modified_sites,
    )
}

/// `free_site_gen`
#[allow(clippy::too_many_arguments)]
fn free_site_gen(
    pos_sel: PosSel,
    local: &BasicStaticInformation,
    store_value: &mut PairAgentSitesStateMap<Mvbdu>,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    error: Errors,
    bool: bool,
    dump_title: &mut dyn FnMut(),
    agent: CAgentName,
    site_name: CSiteName,
    state: CState,
    modified_sites: SiteWorkingList,
) -> (Errors, bool, SiteWorkingList) {
    let parameters = ah::get_parameter(static_);
    let kappa_handler = ah::get_kappa_handler(static_);
    let modif = &local.store_potential_tuple_pair_modification;
    let store_partition_modified_map = match pos_sel {
        PosSel::Fst => &modif.store_partition_modified_map_1,
        PosSel::Snd => &modif.store_partition_modified_map_2,
    };
    let (error, potential_tuple_pair_set) =
        match map::find_option_without_logs(parameters, error, &(agent, site_name), store_partition_modified_map) {
            (error, None) => (error, PairAgentSitesStateSet::empty()),
            (error, Some(s)) => (error, s),
        };
    let (error, bdu_false) = mvbdu_false(static_, dynamic, error);
    let restriction_bdu = ah::get_restriction_mvbdu(static_);
    potential_tuple_pair_set.fold(
        |xy, (error, bool, modified_sites)| {
            let handler = handler_of(dynamic);
            let result = store_value.clone();
            let (error, mvbdu_opt) = map::find_option_without_logs(parameters, error, xy, &result);
            match mvbdu_opt {
                None => (error, bool, modified_sites),
                Some(mvbdu) => {
                    let var = match pos_sel {
                        PosSel::Fst => FST_SITE,
                        PosSel::Snd => SND_SITE,
                    };
                    let (error, handler, cap) = views_bdu::mvbdu_of_association_list(parameters, handler, error, &[(var, state)]);
                    let (error, handler, redefine) =
                        views_bdu::build_association_list(parameters, handler, error, &[(var, ck::DUMMY_STATE_INDEX)]);
                    let (error, handler, mvbdu_cap) = views_bdu::mvbdu_and(parameters, handler, error, &mvbdu, &cap);
                    let (error, handler, mvbdu2) = views_bdu::mvbdu_redefine(parameters, handler, error, &mvbdu_cap, &redefine);
                    let (error, bool, handler, modified_sites, result) = ty::add_link_and_check(
                        parameters,
                        error,
                        &bdu_false,
                        handler,
                        kappa_handler,
                        bool,
                        dump_title,
                        xy,
                        &mvbdu2,
                        modified_sites,
                        result,
                        restriction_bdu,
                    );
                    ah::set_mvbdu_handler(handler, dynamic);
                    *store_value = result;
                    (error, bool, modified_sites)
                }
            }
        },
        (error, bool, modified_sites),
    )
}

fn dump_title_gen(parameters: &Parameters) {
    if LOCAL_TRACE || rp::get_dump_reachability_analysis_diff(parameters) {
        lfprintf!(
            get_logger(parameters),
            "%sUpdate information about potential sites across domain",
            get_prefix(parameters)
        );
        loggers::print_newline(get_logger(parameters));
    }
}

fn events_of_modified_sites(parameters: &Parameters, error: Errors, modified_sites: &SiteWorkingList, event_list: Vec<Event>) -> (Errors, Vec<Event>) {
    communication::fold_sites(
        parameters,
        error,
        &mut |_, error, s, (), mut event_list: Vec<Event>| {
            event_list.insert(0, Event::ModifiedSites(s));
            (error, event_list)
        },
        modified_sites,
        event_list,
    )
}

impl SiteAcrossBondsDomain {
    /// `export_aux ~final_result`
    fn export_aux(
        &self,
        final_result: bool,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        kasa_state: State,
    ) -> (Errors, State) {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let handler = handler_of(dynamic);
        let domain_name = "Connected agents";
        let restriction_bdu = ah::get_restriction_mvbdu(static_);
        let nsites = handler::get_nsites(kappa_handler);
        let (error, (handler, current_list)) = self.store_value.fold(
            (error, (handler, Vec::new())),
            &mut |tuple: &PairAgentSitesState, mvbdu: &Mvbdu, (error, (handler, mut current_list)): (Errors, (BduHandler, Vec<Lemma<sg::T>>))| {
                let ((agent_type1, site_type1, site_type1b, _), (agent_type2, site_type2, site_type2b, _)) = *tuple;
                let (error, (agent1, site1, site1b, _, agent2, site2, site2b, _)) =
                    ty::convert_tuple(parameters, error, kappa_handler, tuple);
                if (agent1.as_str(), site1.as_str(), site1b.as_str()) > (agent2.as_str(), site2.as_str(), site2b.as_str()) {
                    return (error, (handler, current_list));
                }
                let (error, handler, non_relational) = if final_result {
                    tnl::non_relational(parameters, handler, error, mvbdu)
                } else {
                    (error, handler, false)
                };
                if non_relational {
                    return (error, (handler, current_list));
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
                        let (error, (handler, refine)) = ckappa_site_graph::internal_pair_list_to_list(
                            parameters,
                            error,
                            handler,
                            kappa_handler,
                            &pattern,
                            agent_id1,
                            site_type1b,
                            agent_id2,
                            site_type2b,
                            &pair_list,
                            restriction_bdu,
                        );
                        current_list.insert(0, Lemma { hyp: pattern, refinement: refine });
                        (error, (handler, current_list))
                    }
                    ReachabilityOutput::NaturalLanguage => (error, (handler, current_list)),
                }
            },
        );
        ah::set_mvbdu_handler(handler, dynamic);
        let (error, internal_constraints_list) = match rs::get_internal_constraints_list(&kasa_state) {
            None => warn(parameters, error, pos(1779), "", Exn::Exit, Vec::new()),
            Some(l) => (error, l.clone()),
        };
        let mut current_list = current_list;
        current_list.reverse();
        let mut pair_list = internal_constraints_list;
        pair_list.insert(0, (domain_name.to_string(), current_list));
        let kasa_state = rs::set_internal_constraints_list(pair_list, kasa_state);
        (error, kasa_state)
    }
}

impl Domain for SiteAcrossBondsDomain {
    fn complete_wake_up_relation(&self, static_: &GlobalStatic, error: Errors, wake_up: SiteToRulesTmp) -> (Errors, SiteToRulesTmp) {
        let parameters = ah::get_parameter(static_);
        let created = &self.store_basic_static_information.store_potential_tuple_pair_creation_bonds;
        let modif = &self.store_basic_static_information.store_potential_tuple_pair_modification;
        let (error, wake_up) =
            add_rules_tuples_into_wake_up_relation(parameters, error, &created.store_rule_partition_created_bonds_map_1, wake_up);
        let (error, wake_up) =
            add_rules_tuples_into_wake_up_relation(parameters, error, &created.store_rule_partition_created_bonds_map_2, wake_up);
        let (error, wake_up) =
            add_rules_tuples_into_wake_up_relation(parameters, error, &modif.store_rule_partition_modified_map_1, wake_up);
        let (error, wake_up) =
            add_rules_tuples_into_wake_up_relation(parameters, error, &modif.store_rule_partition_modified_map_2, wake_up);
        // UB-121: the tuples of each rule's lhs too (`is_enabled` reads them:
        // a rule that tests a tuple it does not keep in its rhs, e.g. one
        // that breaks the bond, must be woken up when that tuple's relation
        // grows; upstream relied on the cumulative tuple sets, which miss it
        // when the rule comes first, so with --no-views-domain the rule was
        // reported dead)
        let lhs = &self.store_basic_static_information.store_potential_tuple_pair_views.store_potential_tuple_pair_lhs;
        let (error, wake_up) = lhs.fold((error, wake_up), &mut |rule_id, tuple_pairs, (error, wake_up)| {
            tuple_pairs.fold(
                |(x, y), (error, wake_up)| {
                    let (agent_type, site_type1, site_type2, _, _) = *x;
                    let (agent_type2, site_type12, site_type22, _, _) = *y;
                    [(agent_type, site_type1), (agent_type, site_type2), (agent_type2, site_type12), (agent_type2, site_type22)]
                        .into_iter()
                        .fold((error, wake_up), |(error, wake_up), (agent_type, site_type)| {
                            common_static::add_dependency_site_rule(parameters, error, agent_type, site_type, *rule_id, wake_up)
                        })
                },
                (error, wake_up),
            )
        });
        ah::get_potential_side_effects_per_rule(static_).fold((error, wake_up), &mut |rule_id, list, (error, wake_up)| {
            list.iter().fold((error, wake_up), |(error, wake_up), (_, (agent_type, site_type, _))| {
                common_static::add_dependency_site_rule(parameters, error, *agent_type, *site_type, *rule_id, wake_up)
            })
        })
    }

    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        species: &InitialState,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let views = &species.e_init_c_mixture.views;
        let (error, store_views_init) =
            common_static::collect_views_pattern_aux(true, parameters, kappa_handler, error, views, map::empty());
        let (error, store_bonds_init) = common_static::collect_bonds_pattern(
            parameters,
            error,
            views,
            &species.e_init_c_mixture.bonds,
            PairAgentsSiteStateSet::empty(),
        );
        let store_result = self.store_value.clone();
        let nsites = handler::get_nsites(kappa_handler);
        let (error, bdu_false) = mvbdu_false(static_, dynamic, error);
        let handler = handler_of(dynamic);
        let restriction_bdu = ah::get_restriction_mvbdu(static_);
        let (error, handler, mvbdu_guard) =
            ck::guard_to_bdu_opt(parameters, error, handler, species.e_init_guard.as_ref(), restriction_bdu, nsites);
        let (error, tuple_init) =
            st::build_potential_tuple_pair_set(parameters, error, kappa_handler, &store_bonds_init, &store_views_init);
        let (error, handler, store_result) = st::collect_potential_tuple_pair_init(
            parameters,
            error,
            &bdu_false,
            handler,
            kappa_handler,
            &tuple_init,
            store_result,
            restriction_bdu,
            &mvbdu_guard,
        );
        ah::set_mvbdu_handler(handler, dynamic);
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
        let (error, bdu_false) = mvbdu_false(static_, dynamic, error);
        let (error, h, guard_bdu) =
            mvbdu_api::get_bdu_guard(ah::get_guard_mvbdus(static_), rule_id, parameters, handler_of(dynamic), error);
        ah::set_mvbdu_handler(h, dynamic);
        let (error, tuple_set) = common_map::get_rule_id_map_and_set(
            parameters,
            error,
            rule_id,
            PairAgentSitesPStatesSet::empty(),
            &self.store_basic_static_information.store_potential_tuple_pair_views.store_potential_tuple_pair_lhs,
        );
        whether_or_not_it_has_precondition(
            parameters,
            error,
            &bdu_false,
            &tuple_set,
            dynamic,
            &self.store_value,
            precondition,
            guard_bdu,
        )
    }

    fn maybe_reachable(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _flag: PatternMatchingFlag,
        pattern: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let (error, bdu_false) = mvbdu_false(static_, dynamic, error);
        let (error, bdu_true) = mvbdu_true(static_, dynamic, error);
        let (error, bonds_lhs) = common_static::collect_bonds_pattern(
            parameters,
            error,
            &pattern.views,
            &pattern.bonds,
            PairAgentsSiteStateSet::empty(),
        );
        let (error, views_lhs) =
            common_static::collect_views_pattern_aux(false, parameters, kappa_handler, error, &pattern.views, map::empty());
        let (error, tuple_set) = st::build_potential_tuple_pair_set(parameters, error, kappa_handler, &bonds_lhs, &views_lhs);
        let tuples = &self.store_basic_static_information.store_potential_tuple_pair_views.store_potential_tuple_pair;
        let tuple_set = tuple_set.filter(&mut |((a, b, c, d, _), (a2, b2, c2, d2, _)): &PairAgentSitesPStates| {
            tuples.mem(&((*a, *b, *c, *d), (*a2, *b2, *c2, *d2)))
        });
        whether_or_not_it_has_precondition(
            parameters,
            error,
            &bdu_false,
            &tuple_set,
            dynamic,
            &self.store_value,
            precondition,
            bdu_true,
        )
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
        let (error, rule) = get_rule(parameters, error, static_, rule_id);
        let rule = match rule {
            None => {
                let (error, ()) = warn(parameters, error, pos(1552), "", Exn::Exit, ());
                return (error, (precondition, event_list));
            }
            Some(rule) => rule,
        };
        let parameters = &rp::update_prefix(parameters, "\t\t");
        let mut dump_title = || dump_title_gen(parameters);
        let (error, modified_sites) = communication::init_sites_working_list(parameters, error);
        let local = &self.store_basic_static_information;
        let store_value = &mut self.store_value;
        let (error, bool, precondition, modified_sites) = apply_rule_created_bonds(
            local,
            store_value,
            static_,
            dynamic,
            error,
            false,
            &mut dump_title,
            rule_id,
            &rule,
            precondition,
            modified_sites,
        );
        let (error, bool, precondition, modified_sites) = apply_rule_modified_explicity(
            local,
            store_value,
            static_,
            dynamic,
            error,
            bool,
            &mut dump_title,
            rule_id,
            &rule,
            precondition,
            modified_sites,
        );
        if bool && (LOCAL_TRACE || rp::get_dump_reachability_analysis_diff(parameters)) {
            loggers::print_newline(get_logger(parameters));
            loggers::print_newline(get_logger(parameters));
        }
        let (error, event_list) = events_of_modified_sites(parameters, error, &modified_sites, event_list);
        (error, (precondition, event_list))
    }

    fn apply_one_side_effect(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _rule_id: CRuleId,
        side_effect: (SideEffectSource, SideEffectTarget),
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let parameters = ah::get_parameter(static_);
        let (_, (agent_name, site, state)) = side_effect;
        let mut dump_title = || dump_title_gen(parameters);
        let (error, modified_sites) = communication::init_sites_working_list(parameters, error);
        let local = &self.store_basic_static_information;
        let store_value = &mut self.store_value;
        let (error, bool, modified_sites) = free_site_gen(
            PosSel::Fst,
            local,
            store_value,
            static_,
            dynamic,
            error,
            false,
            &mut dump_title,
            agent_name,
            site,
            state,
            modified_sites,
        );
        let (error, bool, modified_sites) = free_site_gen(
            PosSel::Snd,
            local,
            store_value,
            static_,
            dynamic,
            error,
            bool,
            &mut dump_title,
            agent_name,
            site,
            state,
            modified_sites,
        );
        let (error, event_list) = events_of_modified_sites(parameters, error, &modified_sites, Vec::new());
        if bool && (LOCAL_TRACE || rp::get_dump_reachability_analysis_diff(parameters)) {
            loggers::print_newline(get_logger(parameters));
            loggers::print_newline(get_logger(parameters));
        }
        (error, (precondition, event_list))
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

    fn export(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        self.export_aux(true, static_, dynamic, error, kasa_state)
    }

    fn print(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _dead_rules: Option<&DeadRulesFn>,
        log: &Logger,
    ) -> Errors {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let restriction_bdu = ah::get_restriction_mvbdu(static_);
        let handler = handler_of(dynamic);
        let (error, handler) = if rp::get_dump_reachability_analysis_result(parameters) {
            lfprintf!(log, "------------------------------------------------------------");
            loggers::print_newline(log);
            lfprintf!(log, "* Properties in connected agents");
            loggers::print_newline(log);
            lfprintf!(log, "------------------------------------------------------------");
            loggers::print_newline(log);
            self.store_value.fold((error, handler), &mut |xy, mvbdu, (error, handler)| {
                ty::print_site_across_bonds_domain(
                    true,
                    true,
                    parameters,
                    error,
                    kappa_handler,
                    handler,
                    xy,
                    mvbdu,
                    restriction_bdu,
                )
            })
        } else {
            (error, handler)
        };
        ah::set_mvbdu_handler(handler, dynamic);
        error
    }

    fn get_dead_rules(&self, _static_: &GlobalStatic, _dynamic: &GlobalDynamic) -> DeadRulesFn {
        dummy_dead_rules()
    }

    fn get_side_effects(&self, _static_: &GlobalStatic, _dynamic: &GlobalDynamic) -> SideEffectsFn {
        dummy_side_effects()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
