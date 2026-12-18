//! Port of core/KaSa_rep/reachability_analysis/analyzer_headers.ml: the
//! global static and dynamic information of the reachability analysis.
//!
//! The OCaml setters return a new record; here the static information is
//! built once (by [`initialize_global_information`]) and read through
//! `&GlobalStatic`; the dynamic information is threaded as `&mut
//! GlobalDynamic` (OCaml never keeps an older copy of it, see
//! `analyzer_domain_sig`).

use crate::common_static::{self, CommonViews, SiteToRules};
use crate::mvbdu_api::{self as views_bdu, Mvbdu, MvbduHandler};
use kappa_kasa::frontend::cckappa_sig::{Compil, EnrichedInit, KappaHandler};
use kappa_kasa::frontend::handler;
use kappa_kasa::frontend::ckappa_sig::{CGuardParameter, CRuleId, CSiteName};
use kappa_kasa::ok;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_params::story_profiling::LogInfo;
use kappa_toolset::int_storage::{NearlyInfImperatif, Storage};
use std::rc::Rc;

/// `pattern_matching_flag`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternMatchingFlag {
    Embeddings,
    Morphisms,
}

/// `compilation_result` (shared with the KaSa state)
#[derive(Clone)]
pub struct CompilationResult {
    pub cc_code: Rc<Compil>,
    pub kappa_handler: Rc<KappaHandler>,
}

/// `global_static_information`
#[derive(Clone)]
pub struct GlobalStatic {
    pub global_compilation_result: CompilationResult,
    pub global_parameter: Parameters,
    pub global_common_views: CommonViews,
    pub global_wake_up_relation: SiteToRules,
    pub global_guard_mvbdus: kappa_ds::map::Map<CRuleId, Mvbdu>,
    pub global_restriction_mvbdu: Mvbdu,
}

/// `add_wake_up_relation`
pub fn add_wake_up_relation(static_: &mut GlobalStatic, wake: SiteToRules) {
    static_.global_wake_up_relation = wake;
}

/// `global_dynamic_information`
#[derive(Clone)]
pub struct GlobalDynamic {
    pub mvbdu_handler: MvbduHandler,
    pub log_info: LogInfo,
}

/// `initial_state`
pub type InitialState = EnrichedInit;

pub fn get_wake_up_relation(static_: &GlobalStatic) -> &SiteToRules {
    &static_.global_wake_up_relation
}
pub fn get_parameter(static_: &GlobalStatic) -> &Parameters {
    &static_.global_parameter
}
pub fn get_compilation_information(static_: &GlobalStatic) -> &CompilationResult {
    &static_.global_compilation_result
}
pub fn get_kappa_handler(static_: &GlobalStatic) -> &KappaHandler {
    &static_.global_compilation_result.kappa_handler
}
pub fn get_cc_code(static_: &GlobalStatic) -> &Compil {
    &static_.global_compilation_result.cc_code
}
pub fn get_common_views(static_: &GlobalStatic) -> &CommonViews {
    &static_.global_common_views
}
pub fn get_agent_name(static_: &GlobalStatic) -> &kappa_kasa::frontend::ckappa_sig::RuleAgentMap<kappa_kasa::frontend::ckappa_sig::CAgentName> {
    &static_.global_common_views.store_agent_name
}
pub fn get_agent_name_from_pattern(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::AgentIdMap<kappa_kasa::frontend::ckappa_sig::CAgentName> {
    &static_.global_common_views.store_agent_name_from_pattern
}
pub fn get_side_effects_views(static_: &GlobalStatic) -> &common_static::SideEffectsViews {
    &static_.global_common_views.store_side_effects_views
}
pub fn get_side_effects(static_: &GlobalStatic) -> &(common_static::HalfBreakAction, common_static::RemoveAction) {
    &get_side_effects_views(static_).store_side_effects
}
pub fn get_potential_side_effects(static_: &GlobalStatic) -> &common_static::PotentialSideEffect {
    &get_side_effects_views(static_).store_potential_side_effects
}
pub fn get_potential_side_effects_per_rule(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::RuleMap<Vec<common_static::PotentialSideEffectPerRule>> {
    &static_.global_common_views.store_potential_side_effects_per_rule
}
pub fn get_binding_views(static_: &GlobalStatic) -> &common_static::BindingViews {
    &static_.global_common_views.store_binding_views
}
pub fn get_bonds_rhs(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::RuleMap<kappa_kasa::frontend::ckappa_sig::PairAgentsSiteStateSet> {
    &get_binding_views(static_).store_bonds_rhs
}
pub fn get_bonds_lhs(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::RuleMap<kappa_kasa::frontend::ckappa_sig::PairAgentsSiteStateSet> {
    &get_binding_views(static_).store_bonds_lhs
}
pub fn get_action_binding(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::RuleMap<kappa_kasa::frontend::ckappa_sig::PairAgentsSiteStateSet> {
    &get_binding_views(static_).store_action_binding
}
pub fn get_test_views(static_: &GlobalStatic) -> &common_static::TestViews {
    &static_.global_common_views.store_test
}
pub type ViewsMap = kappa_kasa::frontend::ckappa_sig::RuleMap<
    kappa_kasa::frontend::ckappa_sig::AgentIdMap<
        kappa_kasa::frontend::ckappa_sig::SiteMap<kappa_kasa::frontend::ckappa_sig::PairOfStates>,
    >,
>;
pub fn get_views_rhs(static_: &GlobalStatic) -> &ViewsMap {
    &get_test_views(static_).store_views_rhs
}
pub fn get_views_lhs(static_: &GlobalStatic) -> &ViewsMap {
    &get_test_views(static_).store_views_lhs
}
pub fn get_modified_views(static_: &GlobalStatic) -> &common_static::ModificationViews {
    &static_.global_common_views.store_modification
}
pub fn get_modified_map(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::RuleMap<kappa_kasa::frontend::ckappa_sig::AgentsSiteStateSet> {
    &get_modified_views(static_).store_modified_map
}
pub fn get_project_modified_map(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::RuleMap<kappa_kasa::frontend::ckappa_sig::AgentSiteSet> {
    &get_modified_views(static_).store_project_modified_map
}
pub fn get_test_modif_map(
    static_: &GlobalStatic,
) -> &kappa_kasa::frontend::ckappa_sig::AgentSiteMap<kappa_kasa::frontend::ckappa_sig::RuleSet> {
    &static_.global_common_views.store_test_modif_map
}

/// `compute_initial_state` (the initial states, in increasing id order)
pub fn compute_initial_state(error: Errors, static_: &GlobalStatic) -> (Errors, Vec<InitialState>) {
    let parameters = get_parameter(static_);
    let compil = get_cc_code(static_);
    let (error, init) = ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |_parameters, error, _, i: EnrichedInit, mut l: Vec<EnrichedInit>| {
            l.push(i);
            Ok((error, l))
        },
        &compil.init,
        Vec::new(),
    ));
    (error, init)
}

pub fn get_mvbdu_handler(dynamic: &GlobalDynamic) -> &MvbduHandler {
    &dynamic.mvbdu_handler
}
pub fn set_mvbdu_handler(handler: MvbduHandler, dynamic: &mut GlobalDynamic) {
    dynamic.mvbdu_handler = handler;
}
pub fn get_guard_mvbdus(static_: &GlobalStatic) -> &kappa_ds::map::Map<CRuleId, Mvbdu> {
    &static_.global_guard_mvbdus
}
pub fn get_restriction_mvbdu(static_: &GlobalStatic) -> &Mvbdu {
    &static_.global_restriction_mvbdu
}
pub fn get_nr_guard_parameters(static_: &GlobalStatic) -> CGuardParameter {
    handler::get_nr_guard_parameters(get_kappa_handler(static_))
}
pub fn get_nsites(static_: &GlobalStatic) -> CSiteName {
    handler::get_nsites(get_kappa_handler(static_))
}
pub fn get_log_info(dynamic: &GlobalDynamic) -> &LogInfo {
    &dynamic.log_info
}
pub fn set_log_info(log_info: LogInfo, dynamic: &mut GlobalDynamic) {
    dynamic.log_info = log_info;
}

/// `scan_rule static error mvbdu_handler`
pub fn scan_rule(static_: &mut GlobalStatic, error: Errors, mvbdu_handler: MvbduHandler) -> (Errors, MvbduHandler) {
    let parameters = static_.global_parameter.clone();
    let kappa_handler = static_.global_compilation_result.kappa_handler.clone();
    let nsites = get_nsites(static_);
    let nr_guard_parameters = get_nr_guard_parameters(static_);
    let compilation = static_.global_compilation_result.cc_code.clone();
    let (error, store_result) = common_static::scan_rule_set(&parameters, error, &kappa_handler, &compilation);
    static_.global_common_views = store_result;
    let (error, mvbdu_handler, restriction_mvbdu) =
        common_static::compute_restriction_mvbdu(&parameters, error, mvbdu_handler, nr_guard_parameters, nsites);
    static_.global_restriction_mvbdu = restriction_mvbdu.clone();
    let (error, mvbdu_handler, guard_mvbdus) = common_static::collect_guard_mvbdus(
        &parameters,
        error,
        mvbdu_handler,
        &compilation,
        &restriction_mvbdu,
        nsites,
    );
    static_.global_guard_mvbdus = guard_mvbdus;
    (error, mvbdu_handler)
}

/// `initialize_global_information parameters log_info error mvbdu_handler
/// compilation kappa_handler`
pub fn initialize_global_information(
    parameters: &Parameters,
    log_info: LogInfo,
    error: Errors,
    mvbdu_handler: MvbduHandler,
    compilation: Rc<Compil>,
    kappa_handler: Rc<KappaHandler>,
) -> (Errors, GlobalStatic, GlobalDynamic) {
    let (error, init_common) = common_static::init_common_views(parameters, error);
    let (error, wake_up) = common_static::empty_site_to_rules(parameters, error);
    let (error, mvbdu_handler, restriction_mvbdu) = views_bdu::mvbdu_true(parameters, mvbdu_handler, error);
    let mut static_ = GlobalStatic {
        global_compilation_result: CompilationResult {
            cc_code: compilation,
            kappa_handler,
        },
        global_parameter: parameters.clone(),
        global_common_views: init_common,
        global_wake_up_relation: wake_up,
        global_guard_mvbdus: kappa_ds::map::Map::empty(),
        global_restriction_mvbdu: restriction_mvbdu,
    };
    let (error, mvbdu_handler) = scan_rule(&mut static_, error, mvbdu_handler);
    (error, static_, GlobalDynamic { mvbdu_handler, log_info })
}

/// `dummy_dead_rules`
pub fn dummy_dead_rules(_: &Parameters, error: Errors, _: CRuleId) -> (Errors, bool) {
    (error, false)
}

/// `dummy_side_effects`
pub fn dummy_side_effects(
    _: &Parameters,
    error: Errors,
    _: CRuleId,
) -> (Errors, Option<kappa_kasa::frontend::ckappa_sig::SideEffects>) {
    (error, None)
}
