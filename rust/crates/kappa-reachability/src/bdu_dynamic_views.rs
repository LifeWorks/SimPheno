//! Port of core/KaSa_rep/reachability_analysis/bdu_dynamic_views.ml: which
//! rules may update each covering class (the "update" relation of the
//! views domain), and the dual of the contact map.

use crate::covering_classes_type::{AgentCvMap, CvId, PairDic, Remanent};
use kappa_kasa::frontend::cckappa_sig::{Compil, KappaHandler};
use kappa_kasa::frontend::ckappa_sig::{
    AgentSiteMap, AgentSiteOrGuardMap, AgentSiteStateMap, AgentSiteStateSet, CAgentName, CSiteName,
    CSiteOrGuardP, CState, QuickNearlyInf, RuleSet,
};
use kappa_kasa::ok;
use kappa_mvbdu::boolean_mvbdu::Handler;
use kappa_params::exception::check_point;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_params::story_profiling::{self, LogInfo, StepKind};
use kappa_toolset::int_storage::{
    NearlyInfIntIntIntStorageImperatifImperatifImperatif as S3, QuickNearlyInfImperatif as Q,
    Storage,
};
use kappa_toolset::map_wrapper::{map as wmap, set as wset};

const FILE: &str = "core/KaSa_rep/reachability_analysis/bdu_dynamic_views.ml";

pub const LOCAL_TRACE: bool = false;

/// `bdu_analysis_dynamic`
#[derive(Clone, Debug, Default)]
pub struct BduAnalysisDynamic {
    pub store_update: AgentCvMap<RuleSet>,
    pub store_dual_contact_map: AgentSiteStateMap<AgentSiteStateSet>,
}

/// `add_link parameters error (agent_type, cv_id) rule_id_set store_result`
pub fn add_link(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentName, CvId),
    rule_id_set: &RuleSet,
    store_result: &AgentCvMap<RuleSet>,
) -> (Errors, AgentCvMap<RuleSet>) {
    let (error, old_set) =
        match wmap::find_option_without_logs(parameters, error, &key, store_result) {
            (error, None) => (error, RuleSet::empty()),
            (error, Some(s)) => (error, s),
        };
    let (error2, new_set) = wset::union(parameters, error.clone(), rule_id_set, &old_set);
    let error = check_point(parameters, error, error2, (FILE, 44), "", Exn::Exit);
    wmap::add_or_overwrite(parameters, error, key, new_set, store_result)
}

/// `store_covering_classes_modification_update_aux`
pub fn store_covering_classes_modification_update_aux(
    parameters: &Parameters,
    error: Errors,
    agent_type_cv: CAgentName,
    site_type_cv: CSiteName,
    cv_id: CvId,
    store_test_modification_map: &AgentSiteMap<RuleSet>,
    store_result: &AgentCvMap<RuleSet>,
) -> (Errors, AgentCvMap<RuleSet>) {
    let (error, rule_id_set) = match wmap::find_option_without_logs(
        parameters,
        error,
        &(agent_type_cv, site_type_cv),
        store_test_modification_map,
    ) {
        (error, None) => (error, RuleSet::empty()),
        (error, Some(s)) => (error, s),
    };
    let (error, result) = add_link(
        parameters,
        error,
        (agent_type_cv, cv_id),
        &rule_id_set,
        store_result,
    );
    (error, wmap::map(&mut |x: &RuleSet| x.clone(), &result))
}

/// `store_covering_classes_modification_update parameters error store_test_modification_map store_covering_classes_id`
pub fn store_covering_classes_modification_update(
    parameters: &Parameters,
    error: Errors,
    store_test_modification_map: &AgentSiteMap<RuleSet>,
    store_covering_classes_id: &AgentSiteOrGuardMap<Vec<CvId>>,
) -> (Errors, AgentCvMap<RuleSet>) {
    let (error, store_result) = store_covering_classes_id.fold(
        (error, AgentCvMap::empty()),
        &mut |(agent_type_cv, site_type_cv), l2, store_result| match site_type_cv {
            CSiteOrGuardP::GuardP(_) => store_result,
            CSiteOrGuardP::Site(site_type_cv) => {
                l2.iter().fold(store_result, |(error, current), cv_id| {
                    store_covering_classes_modification_update_aux(
                        parameters,
                        error,
                        *agent_type_cv,
                        *site_type_cv,
                        *cv_id,
                        store_test_modification_map,
                        &current,
                    )
                })
            }
        },
    );
    (
        error,
        wmap::map(&mut |x: &RuleSet| x.clone(), &store_result),
    )
}

/// the potential side effects (`Common_static.store_potential_side_effects`)
pub type PotentialSideEffects = crate::bdu_static_views::PotentialSideEffects;

/// `store_covering_classes_modification_side_effects parameters error store_test_modification_map store_potential_side_effects covering_classes store_result`
pub fn store_covering_classes_modification_side_effects(
    parameters: &Parameters,
    error: Errors,
    store_test_modification_map: &AgentSiteMap<RuleSet>,
    store_potential_side_effects: &PotentialSideEffects,
    covering_classes: &QuickNearlyInf<Remanent>,
    store_result: AgentCvMap<RuleSet>,
) -> (Errors, AgentCvMap<RuleSet>) {
    store_potential_side_effects.fold(
        (error, store_result),
        &mut |(agent_type_partner, rule_id_effect), pair_list, acc| {
            let mut acc = acc;
            for (_, (site_type_partner, _state)) in pair_list {
                let (error, store_result) = acc;
                let (error, rule_id_set) = match wmap::find_option_without_logs(
                    parameters,
                    error,
                    &(*agent_type_partner, *site_type_partner),
                    store_test_modification_map,
                ) {
                    (error, None) => (error, RuleSet::empty()),
                    (error, Some(s)) => (error, s),
                };
                let (error, new_rule_id_set) = wset::add_when_not_in(parameters, error, *rule_id_effect, &rule_id_set);
                acc = ok(Q::fold(
                    parameters,
                    error,
                    &mut |parameters, error, _agent_type_cv, remanent: Remanent, store_result: AgentCvMap<RuleSet>| {
                        Ok(PairDic::fold(
                            &mut |_list_of_site_type, _, cv_id, (error, store_result): (Errors, AgentCvMap<RuleSet>)| {
                                add_link(parameters, error, (*agent_type_partner, cv_id), &new_rule_id_set, &store_result)
                            },
                            &remanent.store_dic,
                            (error, store_result),
                        ))
                    },
                    covering_classes,
                    store_result,
                ));
            }
            acc
        },
    )
}

/// `store_update parameters log_info error store_test_modification_map store_potential_side_effects store_covering_classes_id covering_classes store_result`
#[allow(clippy::too_many_arguments)]
pub fn store_update(
    parameters: &Parameters,
    log_info: LogInfo,
    error: Errors,
    store_test_modification_map: &AgentSiteMap<RuleSet>,
    store_potential_side_effects: &PotentialSideEffects,
    store_covering_classes_id: &AgentSiteOrGuardMap<Vec<CvId>>,
    covering_classes: &QuickNearlyInf<Remanent>,
    store_result: AgentCvMap<RuleSet>,
) -> (Errors, LogInfo, AgentCvMap<RuleSet>) {
    let (error, log_info) = story_profiling::add_event(
        parameters,
        error,
        StepKind::RegularInfluences,
        None,
        log_info,
    );
    let (error, store_update_modification) = store_covering_classes_modification_update(
        parameters,
        error,
        store_test_modification_map,
        store_covering_classes_id,
    );
    let (error, log_info) = story_profiling::close_event(
        parameters,
        error,
        StepKind::RegularInfluences,
        None,
        log_info,
    );
    let (error, log_info) = story_profiling::add_event(
        parameters,
        error,
        StepKind::SideEffectsInfluences,
        None,
        log_info,
    );
    let (error, store_update_with_side_effects) = store_covering_classes_modification_side_effects(
        parameters,
        error,
        store_test_modification_map,
        store_potential_side_effects,
        covering_classes,
        AgentCvMap::empty(),
    );
    let (error, log_info) = story_profiling::close_event(
        parameters,
        error,
        StepKind::SideEffectsInfluences,
        None,
        log_info,
    );
    let (error, log_info) =
        story_profiling::add_event(parameters, error, StepKind::MergeInfluences, None, log_info);
    let (error, store_result) = wmap::fold2(
        parameters,
        error,
        &mut |parameters, error, key, rule_id_set, store_result| {
            add_link(parameters, error, *key, rule_id_set, &store_result)
        },
        &mut |parameters, error, key, rule_id_set, store_result| {
            add_link(parameters, error, *key, rule_id_set, &store_result)
        },
        &mut |parameters, error, key, s1, s2, store_result| {
            let (error, union_set) = wset::union(parameters, error, s1, s2);
            add_link(parameters, error, *key, &union_set, &store_result)
        },
        &store_update_modification,
        &store_update_with_side_effects,
        store_result,
    );
    let (error, log_info) =
        story_profiling::close_event(parameters, error, StepKind::MergeInfluences, None, log_info);
    (error, log_info, store_result)
}

/// `collect_dual_map parameters error handler store_result`
pub fn collect_dual_map(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    store_result: AgentSiteStateMap<AgentSiteStateSet>,
) -> (Errors, AgentSiteStateMap<AgentSiteStateSet>) {
    ok(S3::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              (agent_type, (site_type, state)),
              (agent_type2, site_type2, state2): (CAgentName, CSiteName, CState),
              store_result: AgentSiteStateMap<AgentSiteStateSet>| {
            let key = (agent_type, site_type, state);
            let (error, old_set) =
                match wmap::find_option_without_logs(parameters, error, &key, &store_result) {
                    (error, None) => (error, AgentSiteStateSet::empty()),
                    (error, Some(s)) => (error, s),
                };
            let (error2, set) = wset::add_when_not_in(
                parameters,
                error.clone(),
                (agent_type2, site_type2, state2),
                &AgentSiteStateSet::empty(),
            );
            let error = check_point(parameters, error, error2, (FILE, 263), "", Exn::Exit);
            let (error2, new_set) = wset::union(parameters, error.clone(), &set, &old_set);
            let error = check_point(parameters, error, error2, (FILE, 271), "", Exn::Exit);
            Ok(wmap::add_or_overwrite(
                parameters,
                error,
                key,
                new_set,
                &store_result,
            ))
        },
        &handler.dual,
        store_result,
    ))
}

/// `scan_rule_dynamic parameters log_info error _compiled kappa_handler handler_bdu covering_classes store_covering_classes_id store_potential_side_effects store_test_modif_map store_result`
#[allow(clippy::too_many_arguments)]
pub fn scan_rule_dynamic(
    parameters: &Parameters,
    log_info: LogInfo,
    error: Errors,
    _compiled: &Compil,
    kappa_handler: &KappaHandler,
    handler_bdu: Handler,
    covering_classes: &QuickNearlyInf<Remanent>,
    store_covering_classes_id: &AgentSiteOrGuardMap<Vec<CvId>>,
    store_potential_side_effects: &PotentialSideEffects,
    store_test_modif_map: &AgentSiteMap<RuleSet>,
    store_result: BduAnalysisDynamic,
) -> (Errors, Handler, LogInfo, BduAnalysisDynamic) {
    let (error, log_info, store_update) = store_update(
        parameters,
        log_info,
        error,
        store_test_modif_map,
        store_potential_side_effects,
        store_covering_classes_id,
        covering_classes,
        store_result.store_update,
    );
    let (error, store_dual_contact_map) = collect_dual_map(
        parameters,
        error,
        kappa_handler,
        store_result.store_dual_contact_map,
    );
    (
        error,
        handler_bdu,
        log_info,
        BduAnalysisDynamic {
            store_update,
            store_dual_contact_map,
        },
    )
}

/// `init_bdu_analysis_dynamic`
pub fn init_bdu_analysis_dynamic() -> BduAnalysisDynamic {
    BduAnalysisDynamic::default()
}

/// `scan_rule_set_dynamic parameters log_info error compiled kappa_handler handler_bdu store_test_modif_map covering_classes store_covering_classes_id store_potential_side_effects`
#[allow(clippy::too_many_arguments)]
pub fn scan_rule_set_dynamic(
    parameters: &Parameters,
    log_info: LogInfo,
    error: Errors,
    compiled: &Compil,
    kappa_handler: &KappaHandler,
    handler_bdu: Handler,
    store_test_modif_map: &AgentSiteMap<RuleSet>,
    covering_classes: &QuickNearlyInf<Remanent>,
    store_covering_classes_id: &AgentSiteOrGuardMap<Vec<CvId>>,
    store_potential_side_effects: &PotentialSideEffects,
) -> (Errors, (Handler, LogInfo, BduAnalysisDynamic)) {
    let (error, handler_bdu, log_info, store_result) = scan_rule_dynamic(
        parameters,
        log_info,
        error,
        compiled,
        kappa_handler,
        handler_bdu,
        covering_classes,
        store_covering_classes_id,
        store_potential_side_effects,
        store_test_modif_map,
        init_bdu_analysis_dynamic(),
    );
    (error, (handler_bdu, log_info, store_result))
}
