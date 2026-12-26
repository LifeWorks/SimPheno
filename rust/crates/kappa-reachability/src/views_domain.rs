//! Port of core/KaSa_rep/reachability_analysis/views_domain.ml: the
//! monolithic views domain (one mvbdu per agent type and covering class),
//! Phase 8c, fork V.
//!
//! The OCaml static information (`domain_static_information*`) and local
//! dynamic information (`fixpoint_result`, `ranges`, ...) are the fields of
//! [`ViewsDomain`]; the OCaml record updates are in-place updates of `self`
//! / `dynamic`. The mvbdu handler is read from and written back to the
//! global dynamic information exactly where OCaml does (a read is a
//! `clone`, as OCaml keeps the old value). The `False` exception of
//! `is_enable_aux` / `maybe_reachable_aux` stops the folds: the error and
//! the dynamic information at the raise are kept, the precondition is the
//! original one. The `aux` closures of the precondition refinements keep
//! the error they captured (as in OCaml: the errors logged before a
//! recursive call to `aux` are dropped).

use crate::analyzer_domain_sig::{
    dummy_dead_rules, dummy_side_effects, DeadRulesFn, Domain, SideEffectSource, SideEffectTarget, SideEffectsFn,
};
use crate::analyzer_headers::{self as ah, GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_static::{self, SiteToRulesTmp};
use crate::communication::{self, Event, Path, Precondition, Step};
use crate::translation_in_natural_language as tnl;
use crate::usual_domains::{glb_list, FlatLattice, MaybeBool};
use crate::v_mvbdu::{self as vb, HconsedAssociationList, Mvbdu, MvbduHandler};
use crate::v_views_deps::agent_trace::{self, Bridges};
use crate::v_views_deps::bdu_dynamic_views::{self, BduAnalysisDynamic};
use crate::v_views_deps::bdu_static_views::{self, BduAnalysisStatic, BduAnalysisStaticPattern};
use crate::v_views_deps::covering_classes_main;
use crate::v_views_deps::covering_classes_type::{AgentCvMap, AgentsCvMap, CvId, PredicateCoveringClasses, RemanentTriple};
use kappa_ds::map::Map;
use kappa_kasa::frontend::cckappa_sig::{Agent, Compil, KappaHandler, Mixture, Rule};
use kappa_kasa::frontend::ckappa_sig::{
    self as ck, AgentIdMap, AgentSiteOrGuardMap, AgentSiteStateMap, AgentSiteStateSet, AgentTypeQuickNearlyInfIntStorageImperatif,
    AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif, CAgentName, CBindingState, CMvbduVar, CRuleId, CSiteName,
    CSiteOrGuardP, CState, NearlyInf, QuickNearlyInf, RuleAgentMap, SiteType, StateDic, DUMMY_AGENT_NAME,
    DUMMY_MVBDU_VAR, DUMMY_SITE_NAME, DUMMY_SITE_NAME_MINUS1, DUMMY_STATE_INDEX,
};
use kappa_kasa::frontend::{handler, preprocess};
use kappa_kasa::ok;
use kappa_kasa::public_data::{self, AccuracyLevel};
use kappa_kasa::remanent_state::{self as rs, State};
use kappa_kasa::site_graphs::site_graphs as sg;
use kappa_logging::loggers::{fprintf, print_newline, Logger};
use kappa_params::exception::{catch, check_point, warn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    get_compute_local_traces, get_compute_separating_transitions, get_dump_reachability_analysis_diff,
    get_dump_reachability_analysis_result, get_dump_reachability_analysis_wl,
    get_hide_one_d_relations_from_cartesian_decomposition, get_hide_reverse_rule_without_label_from_dead_rules,
    get_logger, get_prefix, get_trace, get_use_macrotransitions_in_local_traces, set_compute_separating_transitions,
    set_use_macrotransitions_in_local_traces, update_prefix,
};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::map;
use kappa_toolset::misc_sa;
use kappa_toolset::tools_kasa;
use kappa_toolset::wrapped_modules::LoggedIntMap;
use ocaml_compat::format::Arg;
use std::rc::Rc;

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/views_domain.ml";
const LOCAL_TRACE: bool = false;
const DOMAIN_NAME: &str = "View domain";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

/// `Site_type_nearly_Inf_Int_storage_Imperatif.t` (map1) and
/// `Mvbdu_var_nearly_Inf_Int_storage_Imperatif.t` (map2) of a covering class
type SiteCorrespondencePair = (NearlyInf<CMvbduVar>, NearlyInf<CSiteName>);
/// `site_correspondence` of `predicate_covering_classes`
type SiteCorrespondenceMap = QuickNearlyInf<NearlyInf<SiteCorrespondencePair>>;
/// `store_remanent_triple`
type RemanentTripleArray = QuickNearlyInf<RemanentTriple>;
/// the `ranges` (and the output of `smash_map`)
pub type Ranges = QuickNearlyInf<LoggedIntMap<Mvbdu>>;
/// `potential states` answered to the precondition
type StateList = FlatLattice<Vec<CState>>;

/// `Views_domain.Domain`: its static information and its local dynamic
/// information
pub struct ViewsDomain {
    pub domain_static_information: BduAnalysisStatic,
    pub domain_static_information_pattern: BduAnalysisStaticPattern,
    pub domain_static_information_covering_class: PredicateCoveringClasses,
    pub fixpoint_result: AgentCvMap<Mvbdu>,
    pub domain_dynamic_information: BduAnalysisDynamic,
    pub subviews: Option<()>,
    pub ranges: Option<Ranges>,
    pub separating_edges: Option<Bridges>,
    pub transition_system_length: Option<Vec<i64>>,
}

// ---------------------------------------------------------------------------
// handler helpers

fn handler_of(dynamic: &GlobalDynamic) -> MvbduHandler {
    ah::get_mvbdu_handler(dynamic).clone()
}

/// `get_mvbdu_false global_static dynamic error`
fn get_mvbdu_false(parameters: &Parameters, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Mvbdu) {
    let (error, h, b) = vb::mvbdu_false(parameters, handler_of(dynamic), error);
    ah::set_mvbdu_handler(h, dynamic);
    (error, b)
}

/// `get_mvbdu_true global_static dynamic error`
fn get_mvbdu_true(parameters: &Parameters, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Mvbdu) {
    let (error, h, b) = vb::mvbdu_true(parameters, handler_of(dynamic), error);
    ah::set_mvbdu_handler(h, dynamic);
    (error, b)
}

/// `get_state_of_guard_parameters parameters dynamic error precondition`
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

/// `update_state_of_guard_parameters parameters error dynamic precondition
/// state_guard_parameters`
fn update_state_of_guard_parameters(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    precondition: Precondition,
    state_guard_parameters: &Mvbdu,
) -> (Errors, Precondition) {
    let (error, h, precondition) = communication::update_state_of_guard_parameters(
        parameters,
        error,
        handler_of(dynamic),
        precondition,
        state_guard_parameters,
    );
    ah::set_mvbdu_handler(h, dynamic);
    (error, precondition)
}

/// `try Handler.string_of_agent parameters error handler_kappa agent_type
/// with _ -> Exception.warn parameters error __POS__ Exit
/// (Ckappa_sig.string_of_agent_name agent_type)`
fn try_string_of_agent(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_type: CAgentName,
    line: i64,
) -> (Errors, String) {
    let e = error.clone();
    match catch(move || handler::string_of_agent(parameters, e, kappa_handler, agent_type)) {
        Ok(r) => r,
        Err(_) => warn(parameters, error, pos(line), "", Exn::Exit, ck::string_of_agent_name(agent_type)),
    }
}

/// `try Handler.string_of_site_or_guard parameters error handler_kappa
/// ?state ~add_parentheses agent_type site_type with _ -> warn ...`
#[allow(clippy::too_many_arguments)]
fn try_string_of_site_or_guard(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    state: Option<CState>,
    add_parentheses: bool,
    agent_type: CAgentName,
    site_type: CSiteOrGuardP,
    line: i64,
) -> (Errors, String) {
    let e = error.clone();
    match catch(move || {
        handler::string_of_site_or_guard(parameters, e, kappa_handler, state, add_parentheses, agent_type, site_type)
    }) {
        Ok(r) => r,
        Err(_) => warn(parameters, error, pos(line), "", Exn::Exit, ck::string_of_site_or_guard(site_type)),
    }
}

/// `AgentCV_map_and_set.Map.find_option_without_logs ... (agent_type,
/// cv_id) fixpoint_result` defaulting to `bdu_false`
fn find_bdu(fixpoint_result: &AgentCvMap<Mvbdu>, key: (CAgentName, CvId), bdu_false: &Mvbdu) -> Mvbdu {
    match fixpoint_result.find_option(&key) {
        None => bdu_false.clone(),
        Some(bdu) => bdu.clone(),
    }
}

// ---------------------------------------------------------------------------
// site correspondence

/// `travel_in_site_correspondence parameters error cv_id site_correspondence`
fn travel_in_site_correspondence(
    parameters: &Parameters,
    error: Errors,
    cv_id: CvId,
    site_correspondence: &RemanentTriple,
) -> (Errors, Vec<CSiteOrGuardP>) {
    for (h, list, _) in site_correspondence {
        if *h == cv_id {
            return (error, list.clone());
        }
    }
    warn(parameters, error, pos(513), "", Exn::Exit, Vec::new())
}

/// `get_site_correspondence parameters error agent_type site_correspondence`
fn get_site_correspondence(
    parameters: &Parameters,
    error: Errors,
    agent_type: CAgentName,
    site_correspondence: &RemanentTripleArray,
) -> (Errors, RemanentTriple) {
    match ok(AgentTypeQuickNearlyInfIntStorageImperatif::get(parameters, error, agent_type, site_correspondence)) {
        (error, None) => warn(parameters, error, pos(527), "", Exn::Exit, Vec::new()),
        (error, Some(a)) => (error, a),
    }
}

/// `get_list_of_sites_correspondence parameters error agent_type cv_id
/// site_correspondence`
fn get_list_of_sites_correspondence(
    parameters: &Parameters,
    error: Errors,
    agent_type: CAgentName,
    cv_id: CvId,
    site_correspondence: &RemanentTripleArray,
) -> (Errors, Vec<CSiteOrGuardP>) {
    let (error, site_correspondence) = get_site_correspondence(parameters, error, agent_type, site_correspondence);
    travel_in_site_correspondence(parameters, error, cv_id, &site_correspondence)
}

/// `get_list_of_sites_correspondence_map parameters error agent_type cv_id
/// site_correspondence`
fn get_list_of_sites_correspondence_map(
    parameters: &Parameters,
    error: Errors,
    agent_type: CAgentName,
    cv_id: CvId,
    site_correspondence: &SiteCorrespondenceMap,
) -> (Errors, SiteCorrespondencePair) {
    let empty = |parameters: &Parameters, error: Errors, line: i64| {
        let (error, map1) = ok(NearlyInfImperatif::create::<CMvbduVar>(parameters, error, 0));
        let (error, map2) = ok(NearlyInfImperatif::create::<CSiteName>(parameters, error, 0));
        warn(parameters, error, pos(line), "", Exn::Exit, (map1, map2))
    };
    let (error, cv_id_array_opt) =
        ok(AgentTypeQuickNearlyInfIntStorageImperatif::get(parameters, error, agent_type, site_correspondence));
    match cv_id_array_opt {
        None => empty(parameters, error, 558),
        Some(cv_id_array) => {
            let (error, pair_opt) = ok(NearlyInfImperatif::get(parameters, error, cv_id, &cv_id_array));
            match pair_opt {
                None => empty(parameters, error, 574),
                Some(pair) => (error, pair),
            }
        }
    }
}

/// `get_new_site_name parameters error site_name map1`
fn get_new_site_name(
    parameters: &Parameters,
    error: Errors,
    site_name: CSiteName,
    map1: &NearlyInf<CMvbduVar>,
) -> (Errors, CMvbduVar) {
    match ok(NearlyInfImperatif::get(parameters, error, site_name, map1)) {
        (error, None) => warn(parameters, error, pos(1115), "", Exn::Exit, DUMMY_MVBDU_VAR),
        (error, Some(i)) => (error, i),
    }
}

/// `is_new_site_name parameters error site_name map1`
fn is_new_site_name(
    parameters: &Parameters,
    error: Errors,
    site_name: CSiteName,
    map1: &NearlyInf<CMvbduVar>,
) -> (Errors, bool) {
    match ok(NearlyInfImperatif::unsafe_get(parameters, error, site_name, map1)) {
        (error, None) => (error, false),
        (error, Some(_)) => (error, true),
    }
}

/// `rename_bdu_to_original_names parameters error handler bdu map2 nsites`
fn rename_bdu_to_original_names(
    parameters: &Parameters,
    error: Errors,
    handler: MvbduHandler,
    bdu: &Mvbdu,
    map2: &NearlyInf<CSiteName>,
    nsites: CSiteName,
) -> (Errors, MvbduHandler, Mvbdu) {
    let (error, handler, mvbdu_var_list) = vb::variables_list_of_mvbdu(parameters, handler, error, bdu);
    let (error, handler, mvbdu_var_list) = vb::extensional_of_variables_list(parameters, handler, error, &mvbdu_var_list);
    let mut error = error;
    let mut renaming_list: Vec<(CMvbduVar, CMvbduVar)> = Vec::new();
    for var in mvbdu_var_list.iter() {
        let var = *var;
        match ck::site_or_guard_p_of_mvbdu_var(var, nsites) {
            CSiteOrGuardP::GuardP(_) => renaming_list.insert(0, (var, var)),
            CSiteOrGuardP::Site(_) => {
                let (e, renamed) = ok(NearlyInfImperatif::get(parameters, error, var, map2));
                match renamed {
                    None => {
                        let (e, l) = warn(parameters, e, pos(702), "", Exn::Exit, renaming_list);
                        renaming_list = l;
                        error = e;
                        continue;
                    }
                    Some(renamed) => renaming_list.insert(0, (var, renamed)),
                }
                error = e;
            }
        }
    }
    let (error, handler, renaming_list) = vb::build_renaming_list(parameters, handler, error, &renaming_list);
    vb::mvbdu_rename(parameters, handler, error, bdu, &renaming_list)
}

impl ViewsDomain {
    fn get_list_of_site_type_in_covering_classes(&self) -> &AgentCvMap<Vec<CSiteOrGuardP>> {
        &self.domain_static_information_covering_class.store_list_of_site_type_in_covering_classes
    }
    fn get_covering_classes_id(&self) -> &AgentSiteOrGuardMap<Vec<CvId>> {
        &self.domain_static_information_covering_class.store_covering_classes_id
    }
    fn get_site_correspondence_array(&self) -> &SiteCorrespondenceMap {
        &self.domain_static_information_covering_class.site_correspondence
    }
    fn get_remanent_triple(&self) -> &RemanentTripleArray {
        &self.domain_static_information_covering_class.store_remanent_triple
    }
    fn get_store_dual_contact_map(&self) -> &AgentSiteStateMap<AgentSiteStateSet> {
        &self.domain_dynamic_information.store_dual_contact_map
    }
}

// ---------------------------------------------------------------------------
// initialisation

/// `scan_rule_set_static static dynamic error`
fn scan_rule_set_static(
    static_: &GlobalStatic,
    domain: &mut ViewsDomain,
    dynamic: &mut GlobalDynamic,
    error: Errors,
) -> Errors {
    let parameters = ah::get_parameter(static_);
    let kappa_handler = ah::get_kappa_handler(static_);
    let compiled = ah::get_cc_code(static_);
    let handler_bdu = handler_of(dynamic);
    let potential_side_effects = ah::get_potential_side_effects(static_);
    let log_info = ah::get_log_info(dynamic).clone();
    let guard_mvbdus = ah::get_guard_mvbdus(static_);
    let restriction_bdu = ah::get_restriction_mvbdu(static_);
    let (error, (handler_bdu, log_info, result)) = bdu_static_views::scan_rule_set(
        parameters,
        log_info,
        handler_bdu,
        error,
        kappa_handler,
        compiled,
        potential_side_effects,
        domain.get_remanent_triple(),
        guard_mvbdus,
        restriction_bdu,
    );
    ah::set_log_info(log_info, dynamic);
    ah::set_mvbdu_handler(handler_bdu, dynamic);
    domain.domain_static_information = result;
    let (error, result) =
        bdu_static_views::scan_rule_set_pattern(parameters, error, domain.get_remanent_triple(), compiled);
    domain.domain_static_information_pattern = result;
    error
}

/// `scan_rule_set_dynamic static dynamic error`
fn scan_rule_set_dynamic(
    static_: &GlobalStatic,
    domain: &mut ViewsDomain,
    dynamic: &mut GlobalDynamic,
    error: Errors,
) -> Errors {
    let parameters = ah::get_parameter(static_);
    let compiled = ah::get_cc_code(static_);
    let kappa_handler = ah::get_kappa_handler(static_);
    let handler_bdu = handler_of(dynamic);
    let store_test_modif_map = ah::get_test_modif_map(static_);
    let covering_classes = &domain.domain_static_information_covering_class.store_covering_classes_predicate;
    let covering_classes_id = domain.get_covering_classes_id();
    let potential_side_effects = ah::get_potential_side_effects(static_);
    let log_info = ah::get_log_info(dynamic).clone();
    let (error, (handler_bdu, log_info, store_result)) = bdu_dynamic_views::scan_rule_set_dynamic(
        parameters,
        log_info,
        error,
        compiled,
        kappa_handler,
        handler_bdu,
        store_test_modif_map,
        covering_classes,
        covering_classes_id,
        potential_side_effects,
    );
    ah::set_log_info(log_info, dynamic);
    ah::set_mvbdu_handler(handler_bdu, dynamic);
    domain.domain_dynamic_information = store_result;
    error
}

/// `initialize static dynamic error`
pub fn initialize(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    use kappa_params::story_profiling::{self, StepKind};
    let parameters = ah::get_parameter(static_);
    let log_info = ah::get_log_info(dynamic).clone();
    let (error, log_info) = story_profiling::add_event(
        parameters,
        error,
        StepKind::DomainInitialization(DOMAIN_NAME.to_string()),
        None,
        log_info,
    );
    let compil = ah::get_cc_code(static_);
    let handler_kappa = ah::get_kappa_handler(static_);
    ah::set_log_info(log_info, dynamic);
    let (error, init_bdu_analysis_static) = bdu_static_views::init_bdu_analysis_static(parameters, error);
    let init_bdu_analysis_static_pattern = bdu_static_views::init_bdu_analysis_static_pattern();
    let (error, init_covering_class) =
        covering_classes_main::scan_predicate_covering_classes(parameters, error, handler_kappa, compil);
    let mut domain = ViewsDomain {
        domain_static_information: init_bdu_analysis_static,
        domain_static_information_pattern: init_bdu_analysis_static_pattern,
        domain_static_information_covering_class: init_covering_class,
        fixpoint_result: Map::empty(),
        domain_dynamic_information: bdu_dynamic_views::init_bdu_analysis_dynamic(),
        subviews: None,
        ranges: None,
        separating_edges: None,
        transition_system_length: None,
    };
    let error = scan_rule_set_static(static_, &mut domain, dynamic, error);
    let error = scan_rule_set_dynamic(static_, &mut domain, dynamic, error);
    let log_info = ah::get_log_info(dynamic).clone();
    let (error, log_info) = story_profiling::close_event(
        parameters,
        error,
        StepKind::DomainInitialization(DOMAIN_NAME.to_string()),
        None,
        log_info,
    );
    ah::set_log_info(log_info, dynamic);
    (error, Box::new(domain), Vec::new())
}

/// `add_wake_up_common parameters error rule_id (agent_type, cv_id)
/// store_list_of_site_type_in_covering_classes wake_up`
fn add_wake_up_common(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    key: (CAgentName, CvId),
    store_list_of_site_type_in_covering_classes: &AgentCvMap<Vec<CSiteOrGuardP>>,
    wake_up: SiteToRulesTmp,
) -> (Errors, SiteToRulesTmp) {
    let (error, list_of_site_type) =
        match map::find_option_without_logs(parameters, error, &key, store_list_of_site_type_in_covering_classes) {
            (error, None) => (error, Vec::new()),
            (error, Some(l)) => (error, ck::to_site_list(&l)),
        };
    let mut acc = (error, wake_up);
    for site_type in list_of_site_type {
        acc = common_static::add_dependency_site_rule(parameters, acc.0, key.0, site_type, rule_id, acc.1);
    }
    acc
}

// ---------------------------------------------------------------------------
// printing of the updates

impl ViewsDomain {
    /// `dump_cv_label static error bool (agent_type, cv_id)`
    fn dump_cv_label(&self, static_: &GlobalStatic, error: Errors, bool: bool, (agent_type, cv_id): (CAgentName, CvId)) -> Errors {
        let parameters = ah::get_parameter(static_);
        let handler_kappa = ah::get_kappa_handler(static_);
        let site_correspondence = self.get_remanent_triple();
        if LOCAL_TRACE || get_trace(parameters) || bool {
            let log = get_logger(parameters);
            let parameter_cv = update_prefix(parameters, "Updating the views for");
            let prefix = get_prefix(&parameter_cv).to_string();
            let (error, agent_string) = try_string_of_agent(parameters, error, handler_kappa, agent_type, 593);
            let (error, site_correspondence) =
                get_list_of_sites_correspondence(parameters, error, agent_type, cv_id, site_correspondence);
            print_newline(log);
            fprintf(log, "\t\t%s %s(", &mut [Arg::s(&prefix), Arg::s(&agent_string)]);
            let mut error = error;
            let mut bool = false;
            for site_type in site_correspondence {
                let (e, site_string) =
                    try_string_of_site_or_guard(parameters, error, handler_kappa, None, true, agent_type, site_type, 611);
                fprintf(log, "%s%s", &mut [Arg::s(if bool { "," } else { "" }), Arg::s(&site_string)]);
                error = e;
                bool = true;
            }
            fprintf(log, ")", &mut []);
            print_newline(log);
            error
        } else {
            error
        }
    }

    /// `updates_list2event_list ?title static dynamic error event_list`
    fn updates_list2event_list(&self, parameters: &Parameters, error: Errors, event_list: Vec<Event>) -> (Errors, Vec<Event>) {
        let store_covering_classes_modification_update_full = &self.domain_dynamic_information.store_update;
        let store_list_of_site_type_in_covering_classes = self.get_list_of_site_type_in_covering_classes();
        let (error, modified_sites) = communication::init_sites_working_list(parameters, error);
        // discover_a_modify_sites
        let (error, modified_sites) = store_covering_classes_modification_update_full.fold(
            (error, modified_sites),
            &mut |key, _rule_id_set, (error, modified_sites)| {
                let (error, list_of_site_type) =
                    match map::find_option_without_logs(parameters, error, key, store_list_of_site_type_in_covering_classes) {
                        (error, None) => (error, Vec::new()),
                        (error, Some(l)) => (error, ck::to_site_list(&l)),
                    };
                let mut acc = (error, modified_sites);
                for site in list_of_site_type {
                    acc = communication::add_site(parameters, acc.0, key.0, site, acc.1);
                }
                acc
            },
        );
        communication::fold_sites(
            parameters,
            error,
            &mut |_, error, s, (), mut event_list: Vec<Event>| {
                event_list.insert(0, Event::ModifiedSites(s));
                (error, event_list)
            },
            &modified_sites,
            event_list,
        )
    }

    /// `dump_view_diff static dynamic error (agent_type, cv_id) bdu_old
    /// bdu_union restriction_bdu`
    #[allow(clippy::too_many_arguments)]
    fn dump_view_diff(
        &self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        (agent_type, cv_id): (CAgentName, CvId),
        bdu_old: &Mvbdu,
        bdu_union: &Mvbdu,
        restriction_bdu: &Mvbdu,
    ) -> Errors {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let site_correspondence = self.get_site_correspondence_array();
        let nsites = ah::get_nsites(static_);
        let bdu_handler = handler_of(dynamic);
        if !(LOCAL_TRACE || get_dump_reachability_analysis_diff(parameters) || get_trace(parameters)) {
            return error;
        }
        let prefix = get_prefix(parameters).to_string();
        let (error, bdu_handler, bdu_diff) = vb::mvbdu_xor(parameters, bdu_handler, error, bdu_old, bdu_union);
        let (error, agent_string) = try_string_of_agent(parameters, error, kappa_handler, agent_type, 740);
        let (error, (_, map2)) =
            get_list_of_sites_correspondence_map(parameters, error, agent_type, cv_id, site_correspondence);
        let log = get_logger(parameters);
        if LOCAL_TRACE || get_trace(parameters) {
            fprintf(log, "%sINTENSIONAL DESCRIPTION:", &mut [Arg::s(&prefix)]);
            print_newline(log);
            vb::print(parameters, &bdu_diff);
            fprintf(log, "%sEXTENSIONAL DESCRIPTION:", &mut [Arg::s(&prefix)]);
            print_newline(log);
        }
        let (error, bdu_handler, bdu_diff) =
            rename_bdu_to_original_names(parameters, error, bdu_handler, &bdu_diff, &map2, nsites);
        let threshold = nsites - 1;
        let (error, bdu_handler, split_list) =
            vb::parametric_conditions_of_mvbdu(parameters, bdu_handler, error, threshold, &bdu_diff);
        let mut error = error;
        let mut bdu_handler = bdu_handler;
        for (l, bdu) in split_list.iter() {
            let mut bool = false;
            for (site_type, state) in l {
                let site_type = ck::site_or_guard_p_of_mvbdu_var(*site_type, nsites);
                let (e, site_string) = try_string_of_site_or_guard(
                    parameters,
                    error,
                    kappa_handler,
                    Some(*state),
                    false,
                    agent_type,
                    site_type,
                    792,
                );
                error = e;
                if bool {
                    fprintf(log, ",", &mut []);
                } else {
                    fprintf(log, "\t\t%s%s(", &mut [Arg::s(&prefix), Arg::s(&agent_string)]);
                }
                fprintf(log, "%s", &mut [Arg::s(&site_string)]);
                bool = true;
            }
            if bool {
                fprintf(log, ")", &mut []);
            }
            let (e, h, is_true) = vb::mvbdu_is_true_for_guards(parameters, bdu_handler, error, bdu, restriction_bdu);
            let (e, h) = if !is_true {
                fprintf(get_logger(parameters), " => ", &mut []);
                vb::print_guard_mvbdu(parameters, e, kappa_handler, h, bdu)
            } else {
                (e, h)
            };
            error = e;
            bdu_handler = h;
            if bool {
                print_newline(log);
            }
        }
        if !split_list.is_empty() {
            print_newline(log);
        }
        ah::set_mvbdu_handler(bdu_handler, dynamic);
        error
    }

    /// `add_link ?title error static dynamic (agent_type, cv_id) bdu
    /// event_list`
    fn add_link(
        &mut self,
        title: Option<&str>,
        error: Errors,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        key: (CAgentName, CvId),
        bdu: &Mvbdu,
        event_list: Vec<Event>,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let log = get_logger(parameters);
        let (error, bdu_false) = get_mvbdu_false(parameters, dynamic, error);
        let store = self.fixpoint_result.clone();
        let (error, bdu_old) = match map::find_option_without_logs(parameters, error, &key, &store) {
            (error, None) => (error, bdu_false),
            (error, Some(bdu)) => (error, bdu),
        };
        let handler = handler_of(dynamic);
        let restriction_bdu = ah::get_restriction_mvbdu(static_);
        let (error, handler, bdu_union) = vb::mvbdu_or_for_guards(parameters, handler, error, &bdu_old, bdu, restriction_bdu);
        ah::set_mvbdu_handler(handler, dynamic);
        let (error, is_new_views) = if vb::equal(&bdu_old, &bdu_union) {
            (error, false)
        } else {
            if let Some(s) = title {
                if LOCAL_TRACE || get_dump_reachability_analysis_diff(parameters) || get_trace(parameters) {
                    if s.is_empty() {
                        print_newline(log);
                    } else {
                        fprintf(log, "\t%s", &mut [Arg::s(s)]);
                        print_newline(log);
                        print_newline(log);
                    }
                }
            }
            let error = self.dump_view_diff(static_, dynamic, error, key, &bdu_old, &bdu_union, restriction_bdu);
            let (error, store) = map::add_or_overwrite(parameters, error, key, bdu_union, &store);
            self.fixpoint_result = store;
            (error, true)
        };
        if is_new_views {
            self.updates_list2event_list(parameters, error, event_list)
        } else {
            (error, event_list)
        }
    }

    /// `build_init_restriction static dynamic error init_state`
    fn build_init_restriction(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        init_state: &InitialState,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let store_remanent_triple = self.get_remanent_triple().clone();
        let restriction_bdu = ah::get_restriction_mvbdu(static_);
        let nsites = ah::get_nsites(static_);
        let (error, event_list) = ok(QuickNearlyInfImperatif::fold(
            parameters,
            error,
            &mut |parameters, error, _agent_id, agent: Agent, event_list: Vec<Event>| match agent {
                Agent::UnknownAgent(..) | Agent::Ghost => Ok((error, event_list)),
                Agent::DeadAgent(..) => Ok(warn(parameters, error, pos(945), "", Exn::Exit, event_list)),
                Agent::Agent(agent) => {
                    let agent_type = agent.agent_name;
                    match ok(AgentTypeQuickNearlyInfIntStorageImperatif::unsafe_get(
                        parameters,
                        error,
                        agent_type,
                        &store_remanent_triple,
                    )) {
                        (error, Some(triple_list)) => {
                            let (error, get_pair_list) =
                                bdu_static_views::get_pair_cv_map_with_missing_association_creation(
                                    parameters,
                                    error,
                                    &agent,
                                    &triple_list,
                                );
                            let mut acc = (error, event_list);
                            for (cv_id, map_res) in get_pair_list {
                                let (error, event_list) = acc;
                                let pair_list: Vec<(CMvbduVar, (Option<CState>, Option<CState>))> = map_res
                                    .fold(Vec::new(), &mut |site, state, mut l: Vec<_>| {
                                        l.insert(0, (*site, (Some(*state), Some(*state))));
                                        l
                                    });
                                // bdu_build
                                let (error, h, bdu_init) =
                                    vb::mvbdu_of_range_list(parameters, handler_of(dynamic), error, &pair_list);
                                ah::set_mvbdu_handler(h, dynamic);
                                let handler = handler_of(dynamic);
                                // build_init_guard_bdu
                                let (error, handler, guard_bdu) = vb::guard_to_bdu_opt(
                                    parameters,
                                    error,
                                    handler,
                                    init_state.e_init_guard.as_ref(),
                                    restriction_bdu,
                                    nsites,
                                );
                                let (error, handler, bdu_init_with_guard) =
                                    vb::mvbdu_and_for_guards(parameters, handler, error, &guard_bdu, &bdu_init);
                                ah::set_mvbdu_handler(handler, dynamic);
                                acc = self.add_link(
                                    Some("Views in initial state:"),
                                    error,
                                    static_,
                                    dynamic,
                                    (agent_type, cv_id),
                                    &bdu_init_with_guard,
                                    event_list,
                                );
                            }
                            Ok(acc)
                        }
                        (error, None) => Ok((error, event_list)),
                    }
                }
            },
            &init_state.e_init_c_mixture.views,
            Vec::new(),
        ));
        (error, event_list)
    }
}

// ---------------------------------------------------------------------------
// enabledness and preconditions

/// `project_bdu_keep_only_guard_parameters parameters error handler bdu
/// nr_guard_parameters nsites`
fn project_bdu_keep_only_guard_parameters(
    parameters: &Parameters,
    error: Errors,
    handler: MvbduHandler,
    bdu: &Mvbdu,
    nr_guard_parameters: ck::CGuardParameter,
    nsites: CSiteName,
) -> (Errors, MvbduHandler, Mvbdu) {
    let guard_parameter_list: Vec<CMvbduVar> = ck::get_list_of_guard_parameters(nr_guard_parameters)
        .into_iter()
        .map(|x| ck::mvbdu_var_of_guard(x, nsites))
        .collect();
    let (error, handler, renamed_list) = vb::build_variables_list(parameters, handler, error, &guard_parameter_list);
    vb::mvbdu_project_keep_only(parameters, handler, error, bdu, &renamed_list)
}

/// the payload of the `False` exception: the error at the raise (the
/// dynamic information is updated in place)
struct False(Errors);

/// `collect_bdu_enabled parameters error static dynamic bdu_false
/// fixpoint_result proj_bdu_test_restriction precondition handler_kappa`
#[allow(clippy::too_many_arguments)]
fn collect_bdu_enabled(
    parameters: &Parameters,
    error: Errors,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    bdu_false: &Mvbdu,
    fixpoint_result: &AgentCvMap<Mvbdu>,
    proj_bdu_test_restriction: &AgentsCvMap<Mvbdu>,
    precondition: Precondition,
    handler_kappa: &KappaHandler,
) -> Result<(Errors, Precondition), False> {
    let nr_guard_parameters = handler::get_nr_guard_parameters(handler_kappa);
    let nsites = ah::get_nsites(static_);
    let (error, state_guard_parameters) = get_state_of_guard_parameters(parameters, dynamic, error, &precondition);
    let (error, _, bdu_guard) = proj_bdu_test_restriction.try_fold(
        (error, AgentIdCvMap::empty(), state_guard_parameters),
        &mut |(agent_id, agent_type, cv_id), bdu_test, (error, map, result_bdu_guard)| {
            let (error, bdu_x) = match map::find_option_without_logs(parameters, error, &(*agent_type, *cv_id), fixpoint_result) {
                (error, None) => (error, bdu_false.clone()),
                (error, Some(bdu)) => (error, bdu),
            };
            let handler = handler_of(dynamic);
            let (error, handler, bdu_inter) = vb::mvbdu_and_for_guards(parameters, handler, error, bdu_test, &bdu_x);
            ah::set_mvbdu_handler(handler.clone(), dynamic);
            if vb::equal(&bdu_inter, bdu_false) {
                Err(False(error))
            } else {
                let (error, map) = map::add(parameters, error, (*agent_id, *cv_id), bdu_inter.clone(), &map);
                let (error, handler, bdu_proj_guard) =
                    project_bdu_keep_only_guard_parameters(parameters, error, handler, &bdu_inter, nr_guard_parameters, nsites);
                let (error, handler, result_bdu_guard) =
                    vb::mvbdu_and_for_guards(parameters, handler, error, &result_bdu_guard, &bdu_proj_guard);
                ah::set_mvbdu_handler(handler, dynamic);
                Ok((error, map, result_bdu_guard))
            }
        },
    )?;
    Ok(update_state_of_guard_parameters(parameters, error, dynamic, precondition, &bdu_guard))
}

type AgentIdCvMap<V> = crate::v_views_deps::covering_classes_type::AgentIdCvMap<V>;

/// the data the precondition refinements of `is_enabled` and
/// `maybe_reachable` capture
#[derive(Clone)]
struct NavCtx {
    kappa_handler: Rc<KappaHandler>,
    bdu_false: Mvbdu,
    bdu_true: Mvbdu,
    site_correspondence: RemanentTripleArray,
    site_correspondence_map: SiteCorrespondenceMap,
    store_covering_classes_id: AgentSiteOrGuardMap<Vec<CvId>>,
    fixpoint_result: AgentCvMap<Mvbdu>,
    dual_contact_map: AgentSiteStateMap<AgentSiteStateSet>,
}

/// the `[(_, state)]` states of an extensional description (in order),
/// warning on the other elements
fn states_of_extensional(
    parameters: &Parameters,
    error: Errors,
    list: &[Vec<(CMvbduVar, CState)>],
    line: i64,
    message: &str,
) -> (Errors, Vec<CState>) {
    let mut error = error;
    let mut output = Vec::new();
    for l in list {
        match l.as_slice() {
            [(_, state)] => output.push(*state),
            _ => error = warn(parameters, error, pos(line), message, Exn::Exit, ()).0,
        }
    }
    (error, output)
}

/// the common part of `step_list_empty` and `precondition_empty_aux`: the
/// conjunction, over the covering classes, of the projections of
/// `bdu_X /\ bdu_test` on the site, renamed into the site
#[allow(clippy::too_many_arguments)]
fn project_cv_on_site(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    agent_type: CAgentName,
    site_name: CSiteName,
    cv_id: CvId,
    bdu_x: &Mvbdu,
    bdu_test: &Mvbdu,
    bdu: &Mvbdu,
    new_site_name: CMvbduVar,
) -> (Errors, Mvbdu) {
    let _ = (agent_type, cv_id);
    let handler = handler_of(dynamic);
    let (error, handler, bdu_test_x) = vb::mvbdu_and_for_guards(parameters, handler, error, bdu_x, bdu_test);
    let (error, handler, singleton) = vb::build_variables_list(parameters, handler, error, &[new_site_name]);
    let (error, handler, bdu_proj) = vb::mvbdu_project_keep_only(parameters, handler, error, &bdu_test_x, &singleton);
    let (error, handler, new_site_name_1) =
        vb::build_renaming_list(parameters, handler, error, &[(new_site_name, site_name)]);
    let (error, handler, bdu_renamed) = vb::mvbdu_rename(parameters, handler, error, &bdu_proj, &new_site_name_1);
    let (error, handler, bdu) = vb::mvbdu_and_for_guards(parameters, handler, error, bdu, &bdu_renamed);
    ah::set_mvbdu_handler(handler, dynamic);
    (error, bdu)
}

/// `step_list_empty dynamic parameters error agent_id agent_type site_name
/// cv_list fixpoint_result proj_bdu_test_restriction bdu_false bdu_true
/// site_correspondence`
#[allow(clippy::too_many_arguments)]
fn step_list_empty(
    dynamic: &mut GlobalDynamic,
    parameters: &Parameters,
    error: Errors,
    agent_id: ck::CAgentId,
    agent_type: CAgentName,
    site_name: CSiteName,
    cv_list: &[CvId],
    ctx: &NavCtx,
    proj_bdu_test_restriction: &AgentsCvMap<Mvbdu>,
) -> (Errors, StateList) {
    let mut error = error;
    let mut bdu = ctx.bdu_true.clone();
    for cv_id in cv_list {
        let cv_id = *cv_id;
        let (e, (map1, _)) =
            get_list_of_sites_correspondence_map(parameters, error, agent_type, cv_id, &ctx.site_correspondence_map);
        let (e, new_site_name) = get_new_site_name(parameters, e, site_name, &map1);
        let bdu_x = find_bdu(&ctx.fixpoint_result, (agent_type, cv_id), &ctx.bdu_false);
        let bdu_test = match proj_bdu_test_restriction.find_option(&(agent_id, agent_type, cv_id)) {
            None => ctx.bdu_true.clone(),
            Some(bdu) => bdu.clone(),
        };
        let (e, b) =
            project_cv_on_site(parameters, e, dynamic, agent_type, site_name, cv_id, &bdu_x, &bdu_test, &bdu, new_site_name);
        error = e;
        bdu = b;
    }
    let (error, h, list) = vb::extensional_of_mvbdu(parameters, handler_of(dynamic), error, &bdu);
    ah::set_mvbdu_handler(h, dynamic);
    let (error, state_list) = states_of_extensional(parameters, error, &list, 1215, "state is empty");
    (error, FlatLattice::Val(state_list))
}

/// `precondition_empty_step_list parameters error dynamic rule_id path
/// store_agent_name bdu_false bdu_true store_covering_classes_id
/// site_correspondence fixpoint_result proj_bdu_test_restriction`
fn precondition_empty_step_list(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    rule_id: CRuleId,
    path: &Path,
    store_agent_name: &RuleAgentMap<CAgentName>,
    ctx: &NavCtx,
    proj_bdu_test_restriction: &AgentsCvMap<Mvbdu>,
) -> (Errors, StateList) {
    let (error, agent_type) = match map::find_option_without_logs(parameters, error, &(rule_id, path.agent_id), store_agent_name)
    {
        (error, None) => warn(parameters, error, pos(1235), "unknown agent type", Exn::Exit, DUMMY_AGENT_NAME),
        (error, Some(a)) => (error, a),
    };
    let (error, cv_list) = match map::find_option_without_logs(
        parameters,
        error,
        &(agent_type, CSiteOrGuardP::Site(path.site)),
        &ctx.store_covering_classes_id,
    ) {
        (error, None) => warn(
            parameters,
            error,
            pos(1260),
            "the site does not belong to the last agent type of a path",
            Exn::Exit,
            Vec::new(),
        ),
        (error, Some(l)) => (error, l),
    };
    step_list_empty(dynamic, parameters, error, path.agent_id, agent_type, path.site, &cv_list, ctx, proj_bdu_test_restriction)
}

/// `Agent_type_site_nearly_Inf_Int_Int_storage_Imperatif_Imperatif.get
/// ... kappa_handler.states_dic`, warning (and an empty dictionary) when
/// missing
fn get_state_dic(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    key: (CAgentName, CSiteName),
    line: i64,
) -> (Errors, StateDic) {
    misc_sa::unsome(
        ok(AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif::get(parameters, error, key, &kappa_handler.states_dic)),
        |error| warn(parameters, error, pos(line), "", Exn::Exit, StateDic::init()),
    )
}

/// `Dictionary_of_States.member parameters error (Binding (C_Lnk_type
/// (agent, site))) state_dic`
fn member_lnk(parameters: &Parameters, error: Errors, agent: CAgentName, site: CSiteName, state_dic: &StateDic) -> (Errors, bool) {
    StateDic::member(parameters, error, &SiteType::Binding(CBindingState::CLnkType(agent, site)), state_dic)
}

/// `Dictionary_of_States.allocate parameters error compare_unit_state_index
/// (Binding (C_Lnk_type (agent, site))) () Misc_sa.const_unit state_dic`:
/// the state index, if any
fn allocate_lnk(
    parameters: &Parameters,
    error: Errors,
    agent: CAgentName,
    site: CSiteName,
    state_dic: &StateDic,
) -> (Errors, Option<CState>) {
    let (error, output) = StateDic::allocate(
        parameters,
        error,
        &mut |_, _| DUMMY_STATE_INDEX,
        SiteType::Binding(CBindingState::CLnkType(agent, site)),
        (),
        &mut |_| (),
        state_dic,
    );
    (error, output.map(|(state, _, _, _)| state))
}

/// `precondition_typing parameters error kappa_handler rule_id step_list
/// path store_agent_name dual_contact_map` (and the identical `aux` of
/// `maybe_reachable_aux`, `agent_type_of` giving the agent type of the
/// path)
#[allow(clippy::too_many_arguments)]
fn precondition_typing(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    step_list: &[Step],
    agent_type_of: &dyn Fn(&Parameters, Errors) -> (Errors, CAgentName),
    dual_contact_map: &AgentSiteStateMap<AgentSiteStateSet>,
    lines: [i64; 4],
) -> (Errors, StateList) {
    match step_list.split_first() {
        None => (error, FlatLattice::Any),
        Some((step, tl)) => {
            let (error, agent_type) = agent_type_of(parameters, error);
            let (error, state_dic) = get_state_dic(parameters, error, kappa_handler, (agent_type, step.site_out), lines[0]);
            let (error, b) = member_lnk(parameters, error, step.agent_type_in, step.site_in, &state_dic);
            if b {
                match allocate_lnk(parameters, error, step.agent_type_in, step.site_in, &state_dic) {
                    (error, None) => warn(parameters, error, pos(lines[1]), "", Exn::Exit, FlatLattice::Undefined),
                    (error, Some(state)) => {
                        match map::find_option_without_logs(parameters, error, &(agent_type, step.site_out, state), dual_contact_map)
                        {
                            (error, None) => warn(parameters, error, pos(lines[2]), "", Exn::Exit, FlatLattice::Undefined),
                            (error, Some(_)) => precondition_typing(
                                parameters,
                                error,
                                kappa_handler,
                                tl,
                                agent_type_of,
                                dual_contact_map,
                                lines,
                            ),
                        }
                    }
                }
            } else {
                warn(parameters, error, pos(lines[3]), "", Exn::Exit, FlatLattice::Undefined)
            }
        }
    }
}

/// `get_tuple_pattern error path agent_type`
fn get_tuple_pattern(path: &Path, agent_type: CAgentName) -> (CAgentName, CSiteName, CSiteName, CAgentName) {
    let mut rev = path.relative_address.iter().rev();
    match (rev.next(), rev.next()) {
        (None, _) => (DUMMY_AGENT_NAME, DUMMY_SITE_NAME, DUMMY_SITE_NAME, DUMMY_AGENT_NAME),
        (Some(x), None) => (agent_type, x.site_out, x.site_in, x.agent_type_in),
        (Some(h), Some(h2)) => (h2.agent_type_in, h.site_out, h.site_in, h.agent_type_in),
    }
}

/// `precondition_outside_pattern parameters error dynamic kappa_handler
/// path agent_type bdu_false bdu_true _site_correspondence
/// site_correspondence_map store_covering_classes_id fixpoint_result`
fn precondition_outside_pattern(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    path: &Path,
    agent_type: CAgentName,
    ctx: &NavCtx,
) -> (Errors, StateList) {
    let kappa_handler: &KappaHandler = &ctx.kappa_handler;
    let (agent_type_p, site_out, site_in, agent_type_in) = get_tuple_pattern(path, agent_type);
    let site_path = path.site;
    let (error, state_dic_a_x) = get_state_dic(parameters, error, kappa_handler, (agent_type_p, site_out), 1432);
    let (error, state_dic_b_y) = get_state_dic(parameters, error, kappa_handler, (agent_type_in, site_in), 1442);
    let (error, b_a_x) = member_lnk(parameters, error, agent_type_in, site_in, &state_dic_a_x);
    let (error, b_b_y) = member_lnk(parameters, error, agent_type_p, site_out, &state_dic_b_y);
    if !(b_a_x && b_b_y) {
        return warn(parameters, error, pos(1562), "", Exn::Exit, FlatLattice::Undefined);
    }
    match allocate_lnk(parameters, error, agent_type_p, site_out, &state_dic_b_y) {
        (error, None) => (error, FlatLattice::Undefined),
        (error, Some(state)) => {
            let (error, cv_list) = match map::find_option_without_logs(
                parameters,
                error,
                &(agent_type_in, CSiteOrGuardP::Site(site_path)),
                &ctx.store_covering_classes_id,
            ) {
                (error, None) => warn(parameters, error, pos(1475), "", Exn::Exit, Vec::new()),
                (error, Some(l)) => (error, l),
            };
            let mut error = error;
            let mut bdu = ctx.bdu_true.clone();
            for cv_id in cv_list {
                let (e, (map1, _)) =
                    get_list_of_sites_correspondence_map(parameters, error, agent_type_in, cv_id, &ctx.site_correspondence_map);
                let (e, b) = is_new_site_name(parameters, e, site_in, &map1);
                let (e, bdu_x) = match map::find_option_without_logs(parameters, e, &(agent_type_in, cv_id), &ctx.fixpoint_result) {
                    (e, None) => (e, ctx.bdu_false.clone()),
                    (e, Some(bdu)) => (e, bdu),
                };
                let handler = handler_of(dynamic);
                let (e, new_site_name_z) = get_new_site_name(parameters, e, site_path, &map1);
                let (e, handler, singleton) = vb::build_variables_list(parameters, handler, e, &[new_site_name_z]);
                let (e, handler, new_bdu) = if b {
                    let (e, new_site_name_y) = get_new_site_name(parameters, e, site_in, &map1);
                    let (e, handler, mvbdu_b_y) =
                        vb::mvbdu_of_reverse_sorted_association_list(parameters, handler, e, &[(new_site_name_y, state)]);
                    vb::mvbdu_and_for_guards(parameters, handler, e, &bdu_x, &mvbdu_b_y)
                } else {
                    (e, handler, bdu_x)
                };
                let (e, handler, bdu_proj) = vb::mvbdu_project_keep_only(parameters, handler, e, &new_bdu, &singleton);
                let (e, handler, new_site_name_1) =
                    vb::build_renaming_list(parameters, handler, e, &[(new_site_name_z, site_path)]);
                let (e, handler, bdu_renamed) = vb::mvbdu_rename(parameters, handler, e, &bdu_proj, &new_site_name_1);
                let (e, handler, b2) = vb::mvbdu_and_for_guards(parameters, handler, e, &bdu, &bdu_renamed);
                ah::set_mvbdu_handler(handler, dynamic);
                error = e;
                bdu = b2;
            }
            let (error, h, list) = vb::extensional_of_mvbdu(parameters, handler_of(dynamic), error, &bdu);
            ah::set_mvbdu_handler(h, dynamic);
            let (error, state_list) = states_of_extensional(parameters, error, &list, 1554, "");
            (error, FlatLattice::Val(state_list))
        }
    }
}

/// `precondition_outside_pattern` followed by `Exception.check_point`
fn outside_checked(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    path: &Path,
    agent_type: CAgentName,
    ctx: &NavCtx,
    line: i64,
) -> (Errors, StateList) {
    let (error2, new_answer) = precondition_outside_pattern(parameters, error.clone(), dynamic, path, agent_type, ctx);
    (check_point(parameters, error, error2, pos(line), "", Exn::Exit), new_answer)
}

/// `aux error dynamic path` of the precondition refinements (UB-134: the
/// error log is an argument; upstream the closure captured the log of the
/// refinement, so a recursive navigation dropped the errors logged before
/// it)
type Aux<'a> = &'a dyn Fn(Errors, &mut GlobalDynamic, &Path) -> (Errors, StateList);

/// `follow_path_inside_cc` then the `Cannot_exist` / `May_exist` /
/// `Located` cases (`precondition_inside_pattern`, and the inline copy of
/// `precondition_step_pattern`)
#[allow(clippy::too_many_arguments)]
fn inside_pattern(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    path: &Path,
    agent_type: CAgentName,
    aux: Aux<'_>,
    pattern: &Mixture,
    ctx: &NavCtx,
    line: i64,
) -> (Errors, StateList) {
    let (error, output) = communication::follow_path_inside_cc(parameters, error, &ctx.kappa_handler, pattern, path);
    match output {
        communication::Output::CannotExist => (error, FlatLattice::Undefined),
        communication::Output::MayExist(_) => outside_checked(parameters, error, dynamic, path, agent_type, ctx, line),
        communication::Output::Located(agent_id) => {
            let next_path = Path {
                site: path.site,
                agent_id,
                relative_address: Vec::new(),
            };
            aux(error, dynamic, &next_path)
        }
    }
}

/// `scan_bot ~also_scan_top pos parameters error elt string`
fn scan_bot(also_scan_top: bool, line: i64, parameters: &Parameters, error: Errors, elt: &StateList, string: &str) -> Errors {
    match elt {
        FlatLattice::Undefined => {
            let message = format!("bot generated while fetching the potential state of a site{string}");
            warn(parameters, error, pos(line), &message, Exn::Exit, ()).0
        }
        FlatLattice::Any if also_scan_top => {
            let message = format!("top generated while fetching the potential state of a site{string}");
            warn(parameters, error, pos(line), &message, Exn::Exit, ()).0
        }
        FlatLattice::Val(_) | FlatLattice::Any => error,
    }
}

/// `scan_bot_warn ~also_scan_top (a, _, _, _) parameters error elt string`
fn scan_bot_warn(also_scan_top: bool, parameters: &Parameters, error: Errors, elt: &StateList, string: &str) -> Errors {
    match elt {
        FlatLattice::Undefined => {
            if get_dump_reachability_analysis_wl(parameters) {
                let log = get_logger(parameters);
                fprintf(
                    log,
                    "%s%sbot generated while fetching the potential state of a site %s",
                    &mut [Arg::s(get_prefix(parameters)), Arg::s(FILE), Arg::s(string)],
                );
                print_newline(log);
            }
        }
        FlatLattice::Any if also_scan_top => {
            if get_dump_reachability_analysis_wl(parameters) {
                let log = get_logger(parameters);
                fprintf(
                    log,
                    "%stop generated while fetching the potential state of a site %s",
                    &mut [Arg::s(get_prefix(parameters)), Arg::s(string)],
                );
                print_newline(log);
            }
        }
        FlatLattice::Val(_) | FlatLattice::Any => {}
    }
    error
}

/// "Try to navigate through a free site: bottom reduction"
fn dump_free_site(parameters: &Parameters) {
    if LOCAL_TRACE || get_dump_reachability_analysis_wl(parameters) || get_trace(parameters) {
        let log = get_logger(parameters);
        fprintf(log, "Try to navigate through a free site: bottom reduction", &mut []);
        print_newline(log);
    }
}

/// `compute_pattern_navigation` (`is_rule = true`) and
/// `precondition_step_pattern` (`is_rule = false`): they differ by the
/// warnings and by the inside-pattern case (`precondition_inside_pattern`
/// for rules, an inline copy for patterns)
#[allow(clippy::too_many_arguments)]
fn pattern_navigation(
    is_rule: bool,
    parameters: &Parameters,
    error: Errors,
    aux: Aux<'_>,
    dynamic: &mut GlobalDynamic,
    path: &Path,
    pattern: &Mixture,
    step: &Step,
    ctx: &NavCtx,
) -> (Errors, StateList) {
    // the OCaml line numbers of the two copies
    let l = |rule_line: i64, pattern_line: i64| if is_rule { rule_line } else { pattern_line };
    let (error, agent) = match ok(QuickNearlyInfImperatif::get(parameters, error, path.agent_id, &pattern.views)) {
        (error, None) => warn(parameters, error, pos(l(1670, 2000)), "", Exn::Exit, Agent::Ghost),
        (error, Some(a)) => (error, a),
    };
    match agent {
        Agent::Ghost | Agent::UnknownAgent(..) | Agent::DeadAgent(..) => {
            warn(parameters, error, pos(l(1677, 2007)), "", Exn::Exit, FlatLattice::Undefined)
        }
        Agent::Agent(agent) => {
            let agent_type = agent.agent_name;
            match map::find_option_without_logs(parameters, error, &step.site_out, &agent.agent_interface) {
                (error, None) => {
                    let (error, new_answer) = if is_rule {
                        outside_checked(parameters, error, dynamic, path, agent_type, ctx, 1703)
                    } else {
                        precondition_outside_pattern(parameters, error, dynamic, path, agent_type, ctx)
                    };
                    let error =
                        scan_bot(false, l(1706, 2028), parameters, error, &new_answer, " in precondition outside a pattern");
                    (error, new_answer)
                }
                (error, Some(port)) => match port.site_free {
                    Some(true) => {
                        dump_free_site(parameters);
                        (error, FlatLattice::Undefined)
                    }
                    None | Some(false) => {
                        let agent_type_partner = step.agent_type_in;
                        let site_x_partner = step.site_in;
                        let agent_id = path.agent_id;
                        let site_x = step.site_out;
                        match ok(QuickNearlyInfImperatif::unsafe_get(parameters, error, agent_id, &pattern.bonds)) {
                            (error, None) => outside_checked(parameters, error, dynamic, path, agent_type, ctx, l(1761, 2072)),
                            (error, Some(m)) => match map::find_option_without_logs(parameters, error, &site_x, &m) {
                                (error, None) => {
                                    outside_checked(parameters, error, dynamic, path, agent_type, ctx, l(1779, 2090))
                                }
                                (error, Some(site_add)) => {
                                    if site_add.agent_type == agent_type_partner && site_add.site == site_x_partner {
                                        if is_rule {
                                            // precondition_inside_pattern (check_point at line 1588)
                                            let (error2, new_answer) = inside_pattern(
                                                parameters,
                                                error.clone(),
                                                dynamic,
                                                path,
                                                agent_type,
                                                aux,
                                                pattern,
                                                ctx,
                                                1588,
                                            );
                                            (check_point(parameters, error, error2, pos(1804), "", Exn::Exit), new_answer)
                                        } else {
                                            inside_pattern(parameters, error, dynamic, path, agent_type, aux, pattern, ctx, 2116)
                                        }
                                    } else {
                                        outside_checked(parameters, error, dynamic, path, agent_type, ctx, l(1817, 2138))
                                    }
                                }
                            },
                        }
                    }
                },
            }
        }
    }
}

/// what the precondition refinement of `is_enabled` captures
struct EnableCtx {
    nav: NavCtx,
    rule: Rc<Rule>,
    rule_id: CRuleId,
    store_agent_name: RuleAgentMap<CAgentName>,
    proj_bdu_test_restriction: AgentsCvMap<Mvbdu>,
}

/// `aux error dynamic path` of `compute_precondition_enable` (UB-134: the
/// recursive navigation gets the current error log)
fn enable_aux(
    c: &EnableCtx,
    parameters: &Parameters,
    error: &Errors,
    dynamic: &mut GlobalDynamic,
    path: &Path,
    former_answer: &StateList,
) -> (Errors, StateList) {
    match path.relative_address.first() {
        Some(step) => {
            let aux = |e: Errors, d: &mut GlobalDynamic, p: &Path| enable_aux(c, parameters, &e, d, p, former_answer);
            let (error, new_answer) =
                pattern_navigation(true, parameters, error.clone(), &aux, dynamic, path, &c.rule.rule_lhs, step, &c.nav);
            let error = scan_bot(false, 1876, parameters, error, &new_answer, " while navigating");
            (error, glb_list(&new_answer, former_answer))
        }
        None => {
            let (error, new_answer) = precondition_empty_step_list(
                parameters,
                error.clone(),
                dynamic,
                c.rule_id,
                path,
                &c.store_agent_name,
                &c.nav,
                &c.proj_bdu_test_restriction,
            );
            let error = scan_bot(false, 1893, parameters, error, &new_answer, " while navigating (empty path)");
            (error, glb_list(&new_answer, former_answer))
        }
    }
}

/// `compute_precondition_enable error kappa_handler rule rule_id
/// precondition bdu_false bdu_true dual_contact_map store_agent_name
/// site_correspondence site_correspondence_map store_covering_classes_id
/// fixpoint_result proj_bdu_test_restriction`
fn compute_precondition_enable(precondition: Precondition, c: EnableCtx) -> Precondition {
    communication::refine_information_about_state_of_sites_in_precondition(
        precondition,
        Rc::new(move |parameters: &Parameters, error: Errors, dynamic: &mut GlobalDynamic, current_path: &Path, former_answer: StateList| {
            let error = scan_bot(false, 1845, parameters, error, &former_answer, " from overlying domain");
            let agent_type_of = |parameters: &Parameters, error: Errors| match map::find_option_without_logs(
                parameters,
                error,
                &(c.rule_id, current_path.agent_id),
                &c.store_agent_name,
            ) {
                (error, None) => (error, DUMMY_AGENT_NAME),
                (error, Some(a)) => (error, a),
            };
            let (error, answer_contact_map) = precondition_typing(
                parameters,
                error,
                &c.nav.kappa_handler,
                &current_path.relative_address,
                &agent_type_of,
                &c.nav.dual_contact_map,
                [1330, 1354, 1364, 1371],
            );
            let error = scan_bot_warn(false, parameters, error, &answer_contact_map, " in the contact map");
            let (error, new_answer) = enable_aux(&c, parameters, &error, dynamic, current_path, &former_answer);
            (error, glb_list(&answer_contact_map, &new_answer))
        }),
    )
}

/// `build_bdu_test_pattern parameters error pattern site_correspondence
/// dynamic`
fn build_bdu_test_pattern(
    parameters: &Parameters,
    error: Errors,
    pattern: &Mixture,
    site_correspondence: &RemanentTriple,
    dynamic: &mut GlobalDynamic,
) -> (Errors, Vec<(CAgentName, Mvbdu)>) {
    ok(QuickNearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, _agent_id, agent: Agent, current_list: Vec<(CAgentName, Mvbdu)>| match agent {
            Agent::UnknownAgent(..) | Agent::Ghost | Agent::DeadAgent(..) => {
                Ok(warn(parameters, error, pos(2157), "", Exn::Exit, current_list))
            }
            Agent::Agent(agent) => {
                let agent_type = agent.agent_name;
                let (error, get_pair_list) =
                    bdu_static_views::get_pair_cv_map_with_restriction_views(parameters, error, &agent, site_correspondence);
                let mut error = error;
                let mut current_list = current_list;
                for (_cv_id, map_res) in get_pair_list {
                    if map_res.is_empty() {
                        continue;
                    }
                    let pair_list = range_list_of_map(&map_res);
                    let (e, h, bdu_test) =
                        vb::mvbdu_of_reverse_sorted_range_list(parameters, handler_of(dynamic), error, &pair_list);
                    ah::set_mvbdu_handler(h, dynamic);
                    error = e;
                    current_list.insert(0, (agent_type, bdu_test));
                }
                Ok((error, current_list))
            }
        },
        &pattern.views,
        Vec::new(),
    ))
}

/// the `(site', (state.min, state.max)) :: current_list` fold over a
/// `MvbduVar_map_and_set.Map.t` of intervals
fn range_list_of_map(
    map_res: &ck::MvbduVarMap<ck::Interval<CState>>,
) -> Vec<(CMvbduVar, (Option<CState>, Option<CState>))> {
    map_res.fold(Vec::new(), &mut |site, state, mut l: Vec<_>| {
        l.insert(0, (*site, (state.min, state.max)));
        l
    })
}

/// `precondition_empty_aux parameters error path pattern dynamic bdu_false
/// bdu_true site_correspondence site_correspondence_map fixpoint_result
/// cv_list`
fn precondition_empty_aux(
    parameters: &Parameters,
    error: Errors,
    path: &Path,
    pattern: &Mixture,
    dynamic: &mut GlobalDynamic,
    site_correspondence: &RemanentTriple,
    ctx: &NavCtx,
    cv_list: &[CvId],
) -> (Errors, StateList) {
    let (error, list) = build_bdu_test_pattern(parameters, error, pattern, site_correspondence, dynamic);
    let mut error = error;
    let mut bdu = ctx.bdu_true.clone();
    for (agent_type, bdu_test) in list {
        for cv_id in cv_list {
            let cv_id = *cv_id;
            let site_name = path.site;
            let (e, (map1, _)) =
                get_list_of_sites_correspondence_map(parameters, error, agent_type, cv_id, &ctx.site_correspondence_map);
            let (e, new_site_name) = get_new_site_name(parameters, e, site_name, &map1);
            let (e, bdu_x) = match map::find_option_without_logs(parameters, e, &(agent_type, cv_id), &ctx.fixpoint_result) {
                (e, None) => (e, ctx.bdu_false.clone()),
                (e, Some(bdu)) => (e, bdu),
            };
            let (e, b) =
                project_cv_on_site(parameters, e, dynamic, agent_type, site_name, cv_id, &bdu_x, &bdu_test, &bdu, new_site_name);
            error = e;
            bdu = b;
        }
    }
    let (error, h, list) = vb::extensional_of_mvbdu(parameters, handler_of(dynamic), error, &bdu);
    ah::set_mvbdu_handler(h, dynamic);
    let (error, state_lists) = states_of_extensional(parameters, error, &list, 2273, "state is empty");
    (error, FlatLattice::Val(state_lists))
}

/// what the precondition refinement of `maybe_reachable` captures
struct ReachCtx {
    nav: NavCtx,
    pattern: Rc<Mixture>,
    store_agent_name_from_pattern: AgentIdMap<CAgentName>,
}

/// `precondition_empty_pattern parameters error path pattern dynamic
/// bdu_false bdu_true store_agent_name_from_pattern site_correspondence
/// site_correspondence_map store_covering_classes_id fixpoint_result`
fn precondition_empty_pattern(
    parameters: &Parameters,
    error: Errors,
    path: &Path,
    dynamic: &mut GlobalDynamic,
    c: &ReachCtx,
) -> (Errors, StateList) {
    let (error, agent_type) =
        match map::find_option_without_logs(parameters, error, &path.agent_id, &c.store_agent_name_from_pattern) {
            (error, None) => warn(parameters, error, pos(2288), "unknown agent type", Exn::Exit, DUMMY_AGENT_NAME),
            (error, Some(a)) => (error, a),
        };
    let (error, site_correspondence) = match ok(AgentTypeQuickNearlyInfIntStorageImperatif::get(
        parameters,
        error,
        agent_type,
        &c.nav.site_correspondence,
    )) {
        (error, None) => warn(parameters, error, pos(2297), "", Exn::Exit, Vec::new()),
        (error, Some(l)) => (error, l),
    };
    let (error, cv_list) = match map::find_option_without_logs(
        parameters,
        error,
        &(agent_type, CSiteOrGuardP::Site(path.site)),
        &c.nav.store_covering_classes_id,
    ) {
        (error, None) => warn(
            parameters,
            error,
            pos(2308),
            "the site does not belong to the last agent type of a path",
            Exn::Exit,
            Vec::new(),
        ),
        (error, Some(l)) => (error, l),
    };
    precondition_empty_aux(parameters, error, path, &c.pattern, dynamic, &site_correspondence, &c.nav, &cv_list)
}

/// `aux error dynamic path` of `maybe_reachable_aux` (UB-134)
fn reach_aux(
    c: &ReachCtx,
    parameters: &Parameters,
    error: &Errors,
    dynamic: &mut GlobalDynamic,
    path: &Path,
    former_answer: &StateList,
) -> (Errors, StateList) {
    match path.relative_address.first() {
        Some(step) => {
            let aux = |e: Errors, d: &mut GlobalDynamic, p: &Path| reach_aux(c, parameters, &e, d, p, former_answer);
            let (error, new_answer) =
                pattern_navigation(false, parameters, error.clone(), &aux, dynamic, path, &c.pattern, step, &c.nav);
            let error = scan_bot(false, 2547, parameters, error, &new_answer, " whie navigating");
            (error, glb_list(&new_answer, former_answer))
        }
        None => {
            let (error, new_answer) = precondition_empty_pattern(parameters, error.clone(), path, dynamic, c);
            let error = scan_bot(false, 2562, parameters, error, &new_answer, " while navigating (empty path)");
            (error, glb_list(&new_answer, former_answer))
        }
    }
}

impl ViewsDomain {
    fn nav_ctx(&self, static_: &GlobalStatic, bdu_false: Mvbdu, bdu_true: Mvbdu) -> NavCtx {
        NavCtx {
            kappa_handler: static_.global_compilation_result.kappa_handler.clone(),
            bdu_false,
            bdu_true,
            site_correspondence: self.get_remanent_triple().clone(),
            site_correspondence_map: self.get_site_correspondence_array().clone(),
            store_covering_classes_id: self.get_covering_classes_id().clone(),
            fixpoint_result: self.fixpoint_result.clone(),
            dual_contact_map: self.get_store_dual_contact_map().clone(),
        }
    }

    /// `is_enable_aux static dynamic error rule_id precondition`
    fn is_enable_aux(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Precondition, bool) {
        let parameters = ah::get_parameter(static_);
        let compil = ah::get_cc_code(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let (error, rule) = match ok(NearlyInfImperatif::unsafe_get(parameters, error, rule_id, &compil.rules)) {
            (error, None) => {
                let (error, rule) = preprocess::empty_rule(parameters, error);
                warn(parameters, error, pos(1926), "unknown rule", Exn::Exit, rule)
            }
            (error, Some(rule)) => (error, rule.e_rule_c_rule),
        };
        let (error, bdu_false) = get_mvbdu_false(parameters, dynamic, error);
        let (error, bdu_true) = get_mvbdu_true(parameters, dynamic, error);
        let proj_bdu_test_restriction = match self.domain_static_information.store_proj_bdu_test_restriction.find_option(&rule_id) {
            None => Map::empty(),
            Some(m) => m.clone(),
        };
        let nav = self.nav_ctx(static_, bdu_false.clone(), bdu_true);
        match collect_bdu_enabled(
            parameters,
            error,
            static_,
            dynamic,
            &bdu_false,
            &self.fixpoint_result,
            &proj_bdu_test_restriction,
            precondition.clone(),
            kappa_handler,
        ) {
            Err(False(error)) => (error, precondition, false),
            Ok((error, precondition)) => {
                let precondition = compute_precondition_enable(
                    precondition,
                    EnableCtx {
                        nav,
                        rule: Rc::new(rule),
                        rule_id,
                        store_agent_name: ah::get_agent_name(static_).clone(),
                        proj_bdu_test_restriction,
                    },
                );
                (error, precondition, true)
            }
        }
    }

    /// `maybe_reachable_aux static dynamic error pattern precondition`
    fn maybe_reachable_aux(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        pattern: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Precondition, bool) {
        let parameters = ah::get_parameter(static_);
        let (error, bdu_false) = get_mvbdu_false(parameters, dynamic, error);
        let (error, bdu_true) = get_mvbdu_true(parameters, dynamic, error);
        let kappa_handler = ah::get_kappa_handler(static_);
        let fixpoint_result = self.fixpoint_result.clone();
        let site_correspondence = self.get_remanent_triple().clone();
        let nr_guard_parameters = handler::get_nr_guard_parameters(kappa_handler);
        let nsites = handler::get_nsites(kappa_handler);
        // the `False` exception: the folding goes on without effect once
        // raised
        let mut raised: Option<Errors> = None;
        let (error, result_bdu_guard) = ok(QuickNearlyInfImperatif::fold(
            parameters,
            error,
            &mut |parameters, error, _agent_id, agent: Agent, result_bdu_guard: Mvbdu| {
                if raised.is_some() {
                    return Ok((error, result_bdu_guard));
                }
                match agent {
                    Agent::UnknownAgent(..) | Agent::Ghost | Agent::DeadAgent(..) => Ok((error, result_bdu_guard)),
                    Agent::Agent(agent) => {
                        let agent_type = agent.agent_name;
                        if agent.agent_interface.is_empty() {
                            return Ok((error, result_bdu_guard));
                        }
                        let (error, site_correspondence) = match ok(AgentTypeQuickNearlyInfIntStorageImperatif::get(
                            parameters,
                            error,
                            agent_type,
                            &site_correspondence,
                        )) {
                            (error, None) => warn(parameters, error, pos(2369), "", Exn::Exit, Vec::new()),
                            (error, Some(l)) => (error, l),
                        };
                        let (error, get_pair_list) = bdu_static_views::get_pair_cv_map_with_restriction_views(
                            parameters,
                            error,
                            &agent,
                            &site_correspondence,
                        );
                        let mut error = error;
                        let mut result_bdu_guard = result_bdu_guard;
                        for (cv_id, map_res) in get_pair_list {
                            if map_res.is_empty() {
                                continue;
                            }
                            let pair_list = range_list_of_map(&map_res);
                            let (e, h, bdu_test) =
                                vb::mvbdu_of_reverse_sorted_range_list(parameters, handler_of(dynamic), error, &pair_list);
                            ah::set_mvbdu_handler(h, dynamic);
                            let (e, bdu_x) =
                                match map::find_option_without_logs(parameters, e, &(agent_type, cv_id), &fixpoint_result) {
                                    (e, None) => (e, bdu_false.clone()),
                                    (e, Some(bdu)) => (e, bdu),
                                };
                            let (e, h, bdu_inter) = vb::mvbdu_and_for_guards(parameters, handler_of(dynamic), e, &bdu_test, &bdu_x);
                            ah::set_mvbdu_handler(h.clone(), dynamic);
                            if vb::equal(&bdu_inter, &bdu_false) {
                                raised = Some(e.clone());
                                return Ok((e, result_bdu_guard));
                            }
                            let (e, h, bdu_proj_guard) =
                                project_bdu_keep_only_guard_parameters(parameters, e, h, &bdu_inter, nr_guard_parameters, nsites);
                            let (e, h, r) = vb::mvbdu_and_for_guards(parameters, h, e, &result_bdu_guard, &bdu_proj_guard);
                            ah::set_mvbdu_handler(h, dynamic);
                            error = e;
                            result_bdu_guard = r;
                        }
                        Ok((error, result_bdu_guard))
                    }
                }
            },
            &pattern.views,
            bdu_true.clone(),
        ));
        if let Some(error) = raised {
            return (error, precondition, false);
        }
        let (error, precondition) = update_state_of_guard_parameters(parameters, error, dynamic, precondition, &result_bdu_guard);
        let c = ReachCtx {
            nav: self.nav_ctx(static_, bdu_false, bdu_true),
            pattern: Rc::new(pattern.clone()),
            store_agent_name_from_pattern: ah::get_agent_name_from_pattern(static_).clone(),
        };
        let precondition = communication::refine_information_about_state_of_sites_in_precondition(
            precondition,
            Rc::new(move |parameters: &Parameters, error: Errors, dynamic: &mut GlobalDynamic, current_path: &Path, former_answer: StateList| {
                let error = scan_bot(false, 2463, parameters, error, &former_answer, " from overlying domain");
                let agent_type_of = |parameters: &Parameters, error: Errors| match map::find_option_without_logs(
                    parameters,
                    error,
                    &current_path.agent_id,
                    &c.store_agent_name_from_pattern,
                ) {
                    (error, None) => (error, DUMMY_AGENT_NAME),
                    (error, Some(a)) => (error, a),
                };
                let (error, answer_contact_map) = precondition_typing(
                    parameters,
                    error,
                    &c.nav.kappa_handler,
                    &current_path.relative_address,
                    &agent_type_of,
                    &c.nav.dual_contact_map,
                    [2489, 2510, 2520, 2526],
                );
                let error = scan_bot_warn(false, parameters, error, &answer_contact_map, " in the contact map");
                let (error, new_answer) = reach_aux(&c, parameters, &error, dynamic, current_path, &former_answer);
                (error, glb_list(&answer_contact_map, &new_answer))
            }),
        );
        (error, precondition, true)
    }
}

// ---------------------------------------------------------------------------
// rule application

impl ViewsDomain {
    /// `compute_bdu_update_aux` (= `compute_bdu_update_views`) and
    /// `compute_bdu_update_side_effects` (the same code)
    fn compute_bdu_update_views(
        &self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        bdu_test: &Mvbdu,
        list_a: &HconsedAssociationList,
        bdu_x: &Mvbdu,
        precondition_guard_bdu: &Mvbdu,
    ) -> (Errors, Mvbdu) {
        let parameters = ah::get_parameter(static_);
        let restriction_bdu = ah::get_restriction_mvbdu(static_);
        let parameter_views = update_prefix(parameters, "\t\t\t");
        let handler = handler_of(dynamic);
        let (error, handler, bdu_inter) = vb::mvbdu_and_for_guards(&parameter_views, handler, error, bdu_x, bdu_test);
        let (error, handler, bdu_redefine) = vb::mvbdu_redefine(&parameter_views, handler, error, &bdu_inter, list_a);
        let (error, handler, bdu_with_guard) =
            vb::mvbdu_and_for_guards(&parameter_views, handler, error, &bdu_redefine, precondition_guard_bdu);
        let (error, handler, bdu_result) =
            vb::mvbdu_or_for_guards(parameters, handler, error, &bdu_with_guard, bdu_x, restriction_bdu);
        ah::set_mvbdu_handler(handler, dynamic);
        (error, bdu_result)
    }

    /// `compute_bdu_update_creation static dynamic error bdu_creation bdu_X
    /// precondition_guard_bdu`
    fn compute_bdu_update_creation(
        &self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        bdu_creation: &Mvbdu,
        bdu_x: &Mvbdu,
        precondition_guard_bdu: &Mvbdu,
    ) -> (Errors, Mvbdu) {
        let parameters = ah::get_parameter(static_);
        let handler = handler_of(dynamic);
        let restriction_bdu = ah::get_restriction_mvbdu(static_);
        let (error, handler, bdu_with_guard) =
            vb::mvbdu_and_for_guards(parameters, handler, error, bdu_creation, precondition_guard_bdu);
        let (error, handler, bdu_result) =
            vb::mvbdu_or_for_guards(parameters, handler, error, &bdu_with_guard, bdu_x, restriction_bdu);
        ah::set_mvbdu_handler(handler, dynamic);
        (error, bdu_result)
    }

    /// `compute_views_test_enabled static dynamic error rule_id event_list
    /// precondition_guard_bdu`
    fn compute_views_test_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        event_list: Vec<Event>,
        precondition_guard_bdu: &Mvbdu,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let proj_bdu_test_restriction = match self.domain_static_information.store_proj_bdu_test_restriction.find_option(&rule_id) {
            None => Map::empty(),
            Some(m) => m.clone(),
        };
        let store_modif_list_restriction_map = self.domain_static_information.store_modif_list_restriction_map.clone();
        proj_bdu_test_restriction.fold((error, event_list), &mut |&(agent_id, agent_type, cv_id), _, (error, event_list)| {
            let (error, bdu_false) = get_mvbdu_false(parameters, dynamic, error);
            let (error, bdu_true) = get_mvbdu_true(parameters, dynamic, error);
            let error = self.dump_cv_label(static_, error, get_dump_reachability_analysis_diff(parameters), (agent_type, cv_id));
            let store_result = &self.fixpoint_result;
            let (error, bdu_x) = match map::find_option_without_logs(parameters, error, &(agent_type, cv_id), store_result) {
                (error, None) => (error, bdu_false),
                (error, Some(bdu)) => (error, bdu),
            };
            let bdu_test = match proj_bdu_test_restriction.find_option(&(agent_id, agent_type, cv_id)) {
                None => bdu_true,
                Some(bdu) => bdu.clone(),
            };
            let (error, bdu_update) = match map::find_option_without_logs(
                parameters,
                error,
                &(agent_id, agent_type, rule_id, cv_id),
                &store_modif_list_restriction_map,
            ) {
                (error, None) => (error, bdu_x),
                (error, Some(list_a)) => {
                    self.compute_bdu_update_views(static_, dynamic, error, &bdu_test, &list_a, &bdu_x, precondition_guard_bdu)
                }
            };
            self.add_link(Some(""), error, static_, dynamic, (agent_type, cv_id), &bdu_update, event_list)
        })
    }

    /// `compute_views_creation_enabled static dynamic error rule_id
    /// event_list precondition_guard_bdu`
    fn compute_views_creation_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        event_list: Vec<Event>,
        precondition_guard_bdu: &Mvbdu,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let bdu_creation_map =
            match self.domain_static_information.store_proj_bdu_creation_restriction_map.find_option(&rule_id) {
                None => Map::empty(),
                Some(m) => m.clone(),
            };
        bdu_creation_map.fold((error, event_list), &mut |&key, bdu_creation, (error, event_list)| {
            let (error, bdu_false) = get_mvbdu_false(parameters, dynamic, error);
            let (error, bdu_x) = match map::find_option_without_logs(parameters, error, &key, &self.fixpoint_result) {
                (error, None) => (error, bdu_false),
                (error, Some(bdu)) => (error, bdu),
            };
            let (error, bdu_update) =
                self.compute_bdu_update_creation(static_, dynamic, error, bdu_creation, &bdu_x, precondition_guard_bdu);
            self.add_link(Some("Dealing with creation"), error, static_, dynamic, key, &bdu_update, event_list)
        })
    }

    /// `compute_views_enabled static dynamic error rule_id precondition`
    fn compute_views_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: &Precondition,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let (error, precondition_guard_bdu) = get_state_of_guard_parameters(parameters, dynamic, error, precondition);
        let (error, event_list) =
            self.compute_views_test_enabled(static_, dynamic, error, rule_id, Vec::new(), &precondition_guard_bdu);
        // can_we_prove_this_is_the_first_application
        let b = matches!(communication::is_the_rule_applied_for_the_first_time(precondition), MaybeBool::SureValue(true));
        if b {
            self.compute_views_creation_enabled(static_, dynamic, error, rule_id, event_list, &precondition_guard_bdu)
        } else {
            (error, event_list)
        }
    }

    /// `apply_one_side_effect static dynamic error _rule_id (_, (agent_name,
    /// site, state)) precondition`
    fn apply_one_side_effect_aux(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        (agent_name, site, state): SideEffectTarget,
        precondition: &Precondition,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let (error, precondition_guard_bdu) = get_state_of_guard_parameters(parameters, dynamic, error, precondition);
        let site: CMvbduVar = site;
        let (error, site_list_opt) = ok(ck::AgentTypeMvbduVarNearlyInfIntIntStorageImperatifImperatif::unsafe_get(
            parameters,
            error,
            (agent_name, site),
            &self.domain_static_information.site_to_renamed_site_list,
        ));
        let site_list = site_list_opt.unwrap_or_default();
        let mut acc = (error, Vec::new());
        for (cv_id, site_p) in site_list {
            let (error, event_list) = acc;
            let list_test = [(site_p, state)];
            let list_modif = [(site_p, DUMMY_STATE_INDEX)];
            let handler = handler_of(dynamic);
            let (error, handler, bdu_test) =
                vb::mvbdu_of_reverse_sorted_association_list(parameters, handler, error, &list_test);
            let (error, handler, list_modif) = vb::build_association_list(parameters, handler, error, &list_modif);
            ah::set_mvbdu_handler(handler, dynamic);
            let fixpoint_result = self.fixpoint_result.clone();
            let (error, bdu_false) = get_mvbdu_false(parameters, dynamic, error);
            let (error, bdu_x) = match map::find_option_without_logs(parameters, error, &(agent_name, cv_id), &fixpoint_result) {
                (error, None) => (error, bdu_false),
                (error, Some(bdu)) => (error, bdu),
            };
            let (error, bdu_update) = self.compute_bdu_update_views(
                static_,
                dynamic,
                error,
                &bdu_test,
                &list_modif,
                &bdu_x,
                &precondition_guard_bdu,
            );
            acc = self.add_link(
                Some("Dealing with side effects"),
                error,
                static_,
                dynamic,
                (agent_name, cv_id),
                &bdu_update,
                event_list,
            );
        }
        acc
    }
}

// ---------------------------------------------------------------------------
// printing and exporting the result

/// a decomposition of an mvbdu (`?threshold`)
type Decomposition = fn(&Parameters, MvbduHandler, Errors, Option<i64>, &Mvbdu) -> (Errors, MvbduHandler, Vec<Mvbdu>);

/// `mvbdu_cartesian_abstraction parameters bdu_handler error ?threshold bdu`
fn mvbdu_cartesian_abstraction(
    parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    threshold: Option<i64>,
    bdu: &Mvbdu,
) -> (Errors, MvbduHandler, Vec<Mvbdu>) {
    match threshold {
        None => vb::mvbdu_cartesian_abstraction(parameters, handler, error, bdu),
        Some(threshold) => vb::mvbdu_cartesian_abstraction_with_threshold(parameters, handler, error, threshold, bdu),
    }
}

/// `mvbdu_full_cartesian_decomposition parameters bdu_handler error
/// ?threshold bdu`
fn mvbdu_full_cartesian_decomposition(
    parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    threshold: Option<i64>,
    bdu: &Mvbdu,
) -> (Errors, MvbduHandler, Vec<Mvbdu>) {
    match threshold {
        None => vb::mvbdu_full_cartesian_decomposition(parameters, handler, error, bdu),
        Some(threshold) => vb::mvbdu_full_cartesian_decomposition_with_threshold(parameters, handler, error, threshold, bdu),
    }
}

/// the decomposition of `print`: `[a]`
fn identity_decomposition(
    _parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    _threshold: Option<i64>,
    bdu: &Mvbdu,
) -> (Errors, MvbduHandler, Vec<Mvbdu>) {
    (error, handler, vec![bdu.clone()])
}

/// `print_bdu_update_map parameters error handler_kappa result`
fn print_bdu_update_map(parameters: &Parameters, error: Errors, handler_kappa: &KappaHandler, result: &AgentCvMap<Mvbdu>) -> Errors {
    result.fold(error, &mut |&(agent_type, cv_id), bdu_update, error| {
        let (error2, agent_string) = handler::string_of_agent(parameters, error.clone(), handler_kappa, agent_type);
        let error = check_point(parameters, error, error2, pos(2936), "", Exn::Exit);
        let log = get_logger(parameters);
        fprintf(
            log,
            "agent_type:%i:%s:cv_id:%i",
            &mut [Arg::I(agent_type), Arg::s(&agent_string), Arg::I(cv_id)],
        );
        print_newline(log);
        vb::print(parameters, bdu_update);
        error
    })
}

/// `smash_map decomposition ?threshold ~show_dep_with_dimmension_higher_than
/// parameters handler error handler_kappa site_correspondence result`
#[allow(clippy::too_many_arguments)]
fn smash_map(
    decomposition: Decomposition,
    threshold: Option<i64>,
    parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    handler_kappa: &KappaHandler,
    site_correspondence: &SiteCorrespondenceMap,
    result: &AgentCvMap<Mvbdu>,
) -> (Errors, MvbduHandler, Ranges) {
    let nsites = handler::get_nsites(handler_kappa);
    let (error_p, handler, mvbdu_true) = vb::mvbdu_true(parameters, handler, error.clone());
    let error = check_point(parameters, error, error_p, pos(2963), "", Exn::Exit);
    let (error, agent_map) = ok(QuickNearlyInfImperatif::create::<LoggedIntMap<Mvbdu>>(parameters, error, 0));
    result.fold((error, handler, agent_map), &mut |&(agent_type, cv_id), bdu, (error, handler, output)| {
        let (error, handler, list) = decomposition(parameters, handler, error, threshold, bdu);
        let (error, (_, map2)) = get_list_of_sites_correspondence_map(parameters, error, agent_type, cv_id, site_correspondence);
        let mut acc = (error, handler, output);
        for bdu in list {
            let (error, handler, output) = acc;
            // UB-133: checked against the log taken just before the renaming
            // (upstream: against the stale `error'` of `mvbdu_true`, which
            // replaced the real errors by an `Exit` warning per mvbdu)
            let (error_r, handler, renamed_mvbdu) =
                rename_bdu_to_original_names(parameters, error.clone(), handler, &bdu, &map2, nsites);
            let error = check_point(parameters, error, error_r, pos(2983), "", Exn::Exit);
            let (error, handler, hconsed_vars) = vb::variables_list_of_mvbdu(parameters, handler, error, &renamed_mvbdu);
            let (error, cv_map_opt) = ok(QuickNearlyInfImperatif::unsafe_get(parameters, error, agent_type, &output));
            let cv_map = cv_map_opt.unwrap_or_else(Map::empty);
            let (error, handler, cv_map_p) = vb::store_by_variables_list(
                &mut |p, e, d: &Mvbdu, k, m: &LoggedIntMap<Mvbdu>| map::find_default_without_logs(p, e, d.clone(), &k, m),
                &mut |p, e, k, d, m: LoggedIntMap<Mvbdu>| map::add_or_overwrite(p, e, k, d, &m),
                &mvbdu_true,
                &mut |p, h, e, a, b| vb::mvbdu_and_for_guards(p, h, e, a, b),
                parameters,
                handler,
                error,
                &hconsed_vars,
                &renamed_mvbdu,
                cv_map,
            );
            let (error, output) = ok(QuickNearlyInfImperatif::set(parameters, error, agent_type, cv_map_p, output));
            acc = (error, handler, output);
        }
        acc
    })
}

/// an element of the list of `stabilise_bdu_update_map_gen_decomposition`
type Translated = (String, CAgentName, Mvbdu, tnl::Token);

/// `INTENSIONAL DESCRIPTION` / `EXTENSIONAL DESCRIPTION` trace
fn trace_mvbdu(parameters: &Parameters, mvbdu: &Mvbdu) {
    if LOCAL_TRACE || get_trace(parameters) {
        let log = get_logger(parameters);
        fprintf(log, "INTENSIONAL DESCRIPTION:", &mut []);
        print_newline(log);
        vb::print(parameters, mvbdu);
        fprintf(log, "EXTENSIONAL DESCRIPTION:", &mut []);
        print_newline(log);
    }
}

/// `stabilise_bdu_update_map_gen_decomposition decomposition ~smash
/// ~show_dep_with_dimmension_higher_than parameters handler error
/// handler_kappa site_correspondence result restriction_bdu with_threshold`
#[allow(clippy::too_many_arguments)]
fn stabilise_bdu_update_map_gen_decomposition(
    decomposition: Decomposition,
    smash: bool,
    parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    handler_kappa: &KappaHandler,
    site_correspondence: &SiteCorrespondenceMap,
    result: &AgentCvMap<Mvbdu>,
    restriction_bdu: &Mvbdu,
    with_threshold: bool,
) -> (Errors, MvbduHandler, Vec<Translated>) {
    let nsites = handler::get_nsites(handler_kappa);
    let log = get_logger(parameters);
    let threshold = if with_threshold { Some(nsites - 1) } else { None };
    if smash {
        let (error2, handler, output) = smash_map(
            decomposition,
            threshold,
            parameters,
            handler,
            error.clone(),
            handler_kappa,
            site_correspondence,
            result,
        );
        let error = check_point(parameters, error, error2, pos(3038), "", Exn::Exit);
        let (error, (handler, list)) = ok(QuickNearlyInfImperatif::fold(
            parameters,
            error,
            &mut |parameters, error, agent_type, map: LoggedIntMap<Mvbdu>, (handler, list): (MvbduHandler, Vec<Translated>)| {
                let (error, agent_string) = try_string_of_agent(parameters, error, handler_kappa, agent_type, 3050);
                let r = map.fold((error, (handler, list)), &mut |_, mvbdu, (error, (handler, mut list))| {
                    let (error, handler, is_true) =
                        vb::mvbdu_is_true_for_guards(parameters, handler, error, mvbdu, restriction_bdu);
                    if is_true && with_threshold {
                        (error, (handler, list))
                    } else {
                        trace_mvbdu(parameters, mvbdu);
                        let (error, (handler, translation)) = tnl::translate(
                            parameters,
                            handler,
                            error,
                            handler_kappa,
                            &|_, e, i| (e, i),
                            mvbdu,
                            nsites,
                            restriction_bdu,
                        );
                        list.insert(0, (agent_string.clone(), agent_type, mvbdu.clone(), translation));
                        (error, (handler, list))
                    }
                });
                Ok(r)
            },
            &output,
            (handler, Vec::new()),
        ));
        let mut list = list;
        list.reverse();
        (error, handler, list)
    } else {
        let (error, (handler, list)) =
            result.fold((error, (handler, Vec::new())), &mut |&(agent_type, cv_id), bdu_update, (error, (handler, list))| {
                let (error, agent_string) = try_string_of_agent(parameters, error, handler_kappa, agent_type, 3100);
                if LOCAL_TRACE || get_trace(parameters) {
                    fprintf(
                        log,
                        "agent_type:%i:%s:cv_id:%i",
                        &mut [Arg::I(agent_type), Arg::s(&agent_string), Arg::I(cv_id)],
                    );
                    print_newline(log);
                }
                let (error, (_, map2)) =
                    get_list_of_sites_correspondence_map(parameters, error, agent_type, cv_id, site_correspondence);
                let (error, handler, list_p) = decomposition(parameters, handler, error, threshold, bdu_update);
                let rename_site = |parameters: &Parameters, error: Errors, site_type: CMvbduVar| match ck::site_or_guard_p_of_mvbdu_var(
                    site_type, nsites,
                ) {
                    CSiteOrGuardP::GuardP(_) => (error, site_type),
                    CSiteOrGuardP::Site(_) => match ok(NearlyInfImperatif::get(parameters, error, site_type, &map2)) {
                        (error, None) => warn(parameters, error, pos(3152), "", Exn::Exit, DUMMY_SITE_NAME_MINUS1),
                        (error, Some(i)) => (error, i),
                    },
                };
                let mut acc = (error, (handler, list));
                for mvbdu in list_p {
                    let (error, (handler, mut list)) = acc;
                    trace_mvbdu(parameters, &mvbdu);
                    let (error, (handler, translation)) = tnl::translate(
                        parameters,
                        handler,
                        error,
                        handler_kappa,
                        &rename_site,
                        &mvbdu,
                        nsites,
                        restriction_bdu,
                    );
                    list.insert(0, (agent_string.clone(), agent_type, mvbdu, translation));
                    acc = (error, (handler, list));
                }
                acc
            });
        let mut list = list;
        list.reverse();
        (error, handler, list)
    }
}

/// `print_bdu_update_map_gen_decomposition decomposition ~sort ~smash
/// ~show_dep_with_dimmension_higher_than parameters handler error
/// handler_kappa with_threshold site_correspondence result restriction_bdu`
#[allow(clippy::too_many_arguments)]
fn print_bdu_update_map_gen_decomposition(
    decomposition: Decomposition,
    sort: bool,
    smash: bool,
    dim_min: i64,
    parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    handler_kappa: &KappaHandler,
    with_threshold: bool,
    site_correspondence: &SiteCorrespondenceMap,
    result: &AgentCvMap<Mvbdu>,
    restriction_bdu: &Mvbdu,
) -> (Errors, MvbduHandler) {
    let (error, handler, list) = stabilise_bdu_update_map_gen_decomposition(
        decomposition,
        smash,
        parameters,
        handler,
        error,
        handler_kappa,
        site_correspondence,
        result,
        restriction_bdu,
        with_threshold,
    );
    let (error, list) = if sort {
        tools_kasa::sort_list(
            &mut |parameters: &Parameters, error: Errors, (agent_string, agent_id, _, translation): &Translated| match translation {
                tnl::Token::Range(x, _) => {
                    let (error, x) = handler::string_of_site_or_guard_contact_map_gen(
                        None,
                        None,
                        "",
                        parameters,
                        error,
                        handler_kappa,
                        *agent_id,
                        *x,
                    );
                    (error, (agent_string.clone(), x))
                }
                tnl::Token::Equiv(..) | tnl::Token::NoKnownTranslation(_) | tnl::Token::Partition(..) | tnl::Token::Imply(..) => {
                    (error, (agent_string.clone(), String::new()))
                }
            },
            parameters,
            error,
            &list,
        )
    } else {
        (error, list)
    };
    let mut acc = (error, handler);
    for (agent_string, agent_type, _, translation) in &list {
        acc = tnl::print(
            tnl::PrintOptions::new(dim_min),
            parameters,
            handler_kappa,
            acc.1,
            restriction_bdu,
            acc.0,
            agent_string,
            *agent_type,
            translation,
        );
    }
    acc
}

/// `print_separating_edges parameters handler error compil _handler_kappa
/// list`
fn print_separating_edges(parameters: &Parameters, handler: MvbduHandler, error: Errors, compil: &Compil, list: &Bridges) -> (Errors, MvbduHandler) {
    let log = get_logger(parameters);
    print_newline(log);
    fprintf(log, "------------------------------------------------------------", &mut []);
    print_newline(log);
    if list.is_empty() {
        fprintf(log, "There may be no separating transitions", &mut []);
        (error, handler)
    } else {
        fprintf(log, "The following transitions are separating:", &mut []);
        print_newline(log);
        print_newline(log);
        let error = list.fold(error, &mut |&r_id, l, error| {
            let (error, r) = handler::string_of_rule(handler::InfoFlags::default(), parameters, error, compil, r_id);
            fprintf(log, "  * %s:", &mut [Arg::s(&r)]);
            print_newline(log);
            for (s1, s2) in l {
                fprintf(log, "      %s -> %s", &mut [Arg::s(s1), Arg::s(s2)]);
                print_newline(log);
            }
            print_newline(log);
            error
        });
        print_newline(log);
        (error, handler)
    }
}

/// a line of dashes followed by a new line
fn dashes(log: &Logger) {
    fprintf(log, "------------------------------------------------------------", &mut []);
    print_newline(log);
}

/// `print_result_fixpoint_aux parameters handler error handler_kappa
/// site_correspondence result static`
fn print_result_fixpoint_aux(
    parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    handler_kappa: &KappaHandler,
    site_correspondence: &SiteCorrespondenceMap,
    result: &AgentCvMap<Mvbdu>,
    static_: &GlobalStatic,
) -> (Errors, MvbduHandler) {
    let log = get_logger(parameters);
    if !get_dump_reachability_analysis_result(parameters) {
        return (error, handler);
    }
    let error = if LOCAL_TRACE || get_trace(parameters) {
        fprintf(log, "", &mut []);
        print_newline(log);
        dashes(log);
        fprintf(log, "* Fixpoint iteration :", &mut []);
        print_newline(log);
        dashes(log);
        print_bdu_update_map(parameters, error, handler_kappa, result)
    } else {
        error
    };
    print_newline(log);
    fprintf(log, "------------------------------------------------------------", &mut []);
    let i = handler::get_nr_guard_parameters(handler_kappa);
    print_newline(log);
    fprintf(log, "* Non relational properties:", &mut []);
    print_newline(log);
    dashes(log);
    let og_restriction_bdu = ah::get_restriction_mvbdu(static_);
    // print_bdu_update_map_cartesian_abstraction
    let (error, handler) = print_bdu_update_map_gen_decomposition(
        mvbdu_cartesian_abstraction,
        true,
        i <= 0,
        1,
        parameters,
        handler,
        error,
        handler_kappa,
        i > 0,
        site_correspondence,
        result,
        og_restriction_bdu,
    );
    print_newline(log);
    dashes(log);
    fprintf(log, "* Relational properties:", &mut []);
    print_newline(log);
    dashes(log);
    // print_bdu_update_map_cartesian_decomposition ~sort:true
    let dim_min = if get_hide_one_d_relations_from_cartesian_decomposition(parameters) { 2 } else { 1 };
    print_bdu_update_map_gen_decomposition(
        mvbdu_full_cartesian_decomposition,
        true,
        i <= 0,
        dim_min,
        parameters,
        handler,
        error,
        handler_kappa,
        i > 0,
        site_correspondence,
        result,
        og_restriction_bdu,
    )
}

/// the `(agent_string, agent_type, mvbdu, translation)` -> lemmas of
/// `export_relation_properties_aux`, then the update of the KaSa state
#[allow(clippy::too_many_arguments)]
fn export_relation_properties_aux(
    sort: bool,
    smash: bool,
    dim_min: i64,
    decomposition: Decomposition,
    domain_name: &str,
    parameters: &Parameters,
    dynamic: &mut GlobalDynamic,
    error: Errors,
    handler_kappa: &KappaHandler,
    restriction_bdu: &Mvbdu,
    with_threshold: bool,
    site_correspondence: &SiteCorrespondenceMap,
    fixpoint_result: &AgentCvMap<Mvbdu>,
    kasa_state: State,
) -> (Errors, State) {
    let bdu_handler = handler_of(dynamic);
    let (error2, bdu_handler, list) = stabilise_bdu_update_map_gen_decomposition(
        decomposition,
        smash,
        parameters,
        bdu_handler,
        error.clone(),
        handler_kappa,
        site_correspondence,
        fixpoint_result,
        restriction_bdu,
        with_threshold,
    );
    let error = check_point(parameters, error, error2, pos(3614), "", Exn::Exit);
    let mut acc: (Errors, MvbduHandler, Vec<public_data::Lemma<sg::T>>) = (error.clone(), bdu_handler, Vec::new());
    for (agent_string, agent_type, _, translation) in &list {
        let (error, bdu_handler, current_list) = acc;
        let (error2, bdu_handler, current_list) = tnl::convert_views_internal_constraints_list(
            dim_min,
            parameters,
            handler_kappa,
            bdu_handler,
            error.clone(),
            agent_string,
            *agent_type,
            translation,
            current_list,
        );
        let error = check_point(parameters, error, error2, pos(3629), "", Exn::Exit);
        acc = (error, bdu_handler, current_list);
    }
    let (error2, bdu_handler, current_list) = acc;
    let error = check_point(parameters, error, error2, pos(3636), "", Exn::Exit);
    let (error, internal_constraints_list) = match rs::get_internal_constraints_list(&kasa_state) {
        None => warn(parameters, error, pos(3644), "", Exn::Exit, Vec::new()),
        Some(l) => (error, l.clone()),
    };
    let (error, current_list) = if sort {
        tools_kasa::sort_list(
            &mut |parameters: &Parameters, error: Errors, lemma: &public_data::Lemma<sg::T>| {
                sg::to_string(parameters, error, public_data::get_hyp(lemma))
            },
            parameters,
            error,
            &current_list,
        )
    } else {
        (error, current_list)
    };
    let mut pair_list = internal_constraints_list;
    pair_list.insert(0, (domain_name.to_string(), current_list));
    let kasa_state = rs::set_internal_constraints_list(pair_list, kasa_state);
    ah::set_mvbdu_handler(bdu_handler, dynamic);
    (error, kasa_state)
}

impl ViewsDomain {
    /// `print_fixpoint_result static dynamic error _loggers`
    fn print_fixpoint_result(&self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> Errors {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let site_correspondence = self.get_site_correspondence_array();
        let fixpoint_result = &self.fixpoint_result;
        let handler = handler_of(dynamic);
        let compil = ah::get_cc_code(static_);
        let (error, handler) = if LOCAL_TRACE || get_compute_separating_transitions(parameters) {
            match &self.separating_edges {
                None => (error, handler),
                Some(l) => print_separating_edges(parameters, handler, error, compil, l),
            }
        } else {
            (error, handler)
        };
        let (error, handler) = if LOCAL_TRACE || get_dump_reachability_analysis_result(parameters) {
            print_result_fixpoint_aux(parameters, handler, error, kappa_handler, site_correspondence, fixpoint_result, static_)
        } else {
            (error, handler)
        };
        ah::set_mvbdu_handler(handler, dynamic);
        error
    }

    /// `print ?dead_rules static dynamic error loggers`
    fn print_aux(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, dead_rules: Option<&DeadRulesFn>) -> Errors {
        let dummy = dummy_dead_rules();
        let dead_rules = dead_rules.unwrap_or(&dummy);
        let parameters = ah::get_parameter(static_);
        let error = if get_compute_local_traces(parameters) || get_compute_separating_transitions(parameters) {
            let handler_kappa = ah::get_kappa_handler(static_);
            let handler = handler_of(dynamic);
            let compil = ah::get_cc_code(static_);
            let site_correspondence = self.get_site_correspondence_array();
            let (error, handler, output) = smash_map(
                identity_decomposition,
                None,
                parameters,
                handler,
                error,
                handler_kappa,
                site_correspondence,
                &self.fixpoint_result,
            );
            let (error, log_info, handler, bridges, transition_systems_length) =
                if get_compute_separating_transitions(parameters) && get_use_macrotransitions_in_local_traces(parameters) {
                    let parameters_p = set_use_macrotransitions_in_local_traces(parameters, false);
                    let (error, log_info, handler, bridges, _) = agent_trace::agent_trace(
                        &parameters_p,
                        ah::get_log_info(dynamic).clone(),
                        error,
                        dead_rules,
                        handler,
                        static_,
                        handler_kappa,
                        compil,
                        &output,
                    );
                    let parameters_p = set_compute_separating_transitions(parameters, false);
                    let (error, log_info, handler, _, transition_systems_length) = agent_trace::agent_trace(
                        &parameters_p,
                        log_info,
                        error,
                        dead_rules,
                        handler,
                        static_,
                        handler_kappa,
                        compil,
                        &output,
                    );
                    (error, log_info, handler, bridges, transition_systems_length)
                } else {
                    agent_trace::agent_trace(
                        parameters,
                        ah::get_log_info(dynamic).clone(),
                        error,
                        dead_rules,
                        handler,
                        static_,
                        handler_kappa,
                        compil,
                        &output,
                    )
                };
            if let Some(bridges) = bridges {
                self.separating_edges = Some(bridges);
            }
            if let Some(l) = transition_systems_length {
                self.transition_system_length = Some(l);
            }
            ah::set_log_info(log_info, dynamic);
            ah::set_mvbdu_handler(handler, dynamic);
            error
        } else {
            error
        };
        self.print_fixpoint_result(static_, dynamic, error)
    }

    /// `export_contact_map static dynamic error kasa_state`
    fn export_contact_map(&self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        let ranges = match &self.ranges {
            None => return (error, kasa_state),
            Some(ranges) => ranges,
        };
        let kappa_handler = ah::get_kappa_handler(static_);
        let handler = handler_of(dynamic);
        let parameters = ah::get_parameter(static_);
        let nsites = handler::get_nsites(kappa_handler);
        let contact_map = preprocess::init_contact_map();
        let (error, (handler, contact_map)) = ok(QuickNearlyInfImperatif::fold(
            parameters,
            error,
            &mut |parameters, error, ag_type, site_map: LoggedIntMap<Mvbdu>, (handler, contact_map): (MvbduHandler, preprocess::ContactMap)| {
                let (error, contact_map) = preprocess::declare_agent(parameters, error, ag_type, &contact_map);
                let r = site_map.fold((error, (handler, contact_map)), &mut |_, mvbdu, (error, (handler, contact_map))| {
                    let (error, handler, list_of_states) = vb::extensional_of_mvbdu(parameters, handler, error, mvbdu);
                    match list_of_states.first().map(|l| l.as_slice()) {
                        None => (error, (handler, contact_map)),
                        Some([(site_type, _)]) => match ck::site_or_guard_p_of_mvbdu_var(*site_type, nsites) {
                            CSiteOrGuardP::GuardP(_) => (error, (handler, contact_map)),
                            CSiteOrGuardP::Site(site_type) => {
                                let (error, contact_map) =
                                    preprocess::declare_site(parameters, error, ag_type, site_type, &contact_map);
                                let (error, site) = handler::translate_site(parameters, error, kappa_handler, ag_type, site_type);
                                match site {
                                    SiteType::Internal(_) => {
                                        let mut acc = (error, contact_map);
                                        for l in list_of_states.iter() {
                                            acc = match l.as_slice() {
                                                [(site_type_p, state)] if *site_type_p == site_type => {
                                                    preprocess::add_internal_state_in_contact_map(
                                                        parameters,
                                                        acc.0,
                                                        (ag_type, site_type),
                                                        *state,
                                                        &acc.1,
                                                    )
                                                }
                                                _ => warn(parameters, acc.0, pos(3550), "", Exn::Exit, acc.1),
                                            };
                                        }
                                        (acc.0, (handler, acc.1))
                                    }
                                    SiteType::Counter(_) => (error, (handler, contact_map)),
                                    SiteType::Binding(_) => {
                                        let mut acc = (error, contact_map);
                                        for l in list_of_states.iter() {
                                            acc = match l.as_slice() {
                                                [(site_type_p, state)] if *site_type_p == site_type => {
                                                    if *state == 0 {
                                                        acc
                                                    } else {
                                                        let (error, dual) =
                                                            handler::dual(parameters, acc.0, kappa_handler, ag_type, site_type, *state);
                                                        match dual {
                                                            None => warn(parameters, error, pos(3574), "", Exn::Exit, acc.1),
                                                            Some((ag_type_p, site_type_p, _)) => preprocess::add_link_in_contact_map(
                                                                parameters,
                                                                error,
                                                                (ag_type, site_type),
                                                                (ag_type_p, site_type_p),
                                                                &acc.1,
                                                            ),
                                                        }
                                                    }
                                                }
                                                _ => warn(parameters, acc.0, pos(3582), "", Exn::Exit, acc.1),
                                            };
                                        }
                                        (acc.0, (handler, acc.1))
                                    }
                                }
                            }
                        },
                        Some(_) => warn(parameters, error, pos(3588), "", Exn::Exit, (handler, contact_map)),
                    }
                });
                Ok(r)
            },
            ranges,
            (handler, contact_map),
        ));
        ah::set_mvbdu_handler(handler, dynamic);
        let kasa_state = rs::set_internal_contact_map(AccuracyLevel::Medium, contact_map, kasa_state);
        (error, kasa_state)
    }

    /// `export_views_properties static dynamic error kasa_state`
    fn export_views_properties(&self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        let parameters = ah::get_parameter(static_);
        let handler_kappa = ah::get_kappa_handler(static_);
        let site_correspondence = self.get_site_correspondence_array();
        let fixpoint_result = &self.fixpoint_result;
        let og_restriction_bdu = ah::get_restriction_mvbdu(static_);
        let i = handler::get_nr_guard_parameters(handler_kappa);
        let with_threshold = i != 0;
        // export_non_relation_properties
        let (error, kasa_state) = export_relation_properties_aux(
            true,
            !with_threshold,
            1,
            mvbdu_cartesian_abstraction,
            "Views domain - non relational properties",
            parameters,
            dynamic,
            error,
            handler_kappa,
            og_restriction_bdu,
            with_threshold,
            site_correspondence,
            fixpoint_result,
            kasa_state,
        );
        // export_relation_properties
        let dim_min = if get_hide_one_d_relations_from_cartesian_decomposition(parameters) { 2 } else { 1 };
        export_relation_properties_aux(
            false,
            !with_threshold,
            dim_min,
            mvbdu_full_cartesian_decomposition,
            "Views domain - relational properties",
            parameters,
            dynamic,
            error,
            handler_kappa,
            og_restriction_bdu,
            with_threshold,
            site_correspondence,
            fixpoint_result,
            kasa_state,
        )
    }

    /// `export_separating_edges static dynamic error kasa_state`
    fn export_separating_edges(&self, static_: &GlobalStatic, error: Errors, kasa_state: State) -> (Errors, State) {
        let m = match &self.separating_edges {
            None => return (error, kasa_state),
            Some(m) => m,
        };
        let compil = ah::get_cc_code(static_);
        let parameters = ah::get_parameter(static_);
        let hide_reverse_rule = get_hide_reverse_rule_without_label_from_dead_rules(parameters);
        let original = hide_reverse_rule;
        let (error, l) = m.fold((error, Vec::new()), &mut |&i, c, (error, mut l): (Errors, public_data::SeparatingTransitions)| {
            let (error, info) = handler::info_of_rule(parameters, false, original, error, compil, i);
            let (error, b1) = handler::is_reverse(parameters, error, compil, i);
            let (error, b2) = handler::has_no_label(parameters, error, compil, i);
            let rule = rs::info_to_rule(info);
            let rule = if b1 && b2 && hide_reverse_rule { handler::hide(rule) } else { rule };
            l.insert(0, (rule, c.clone()));
            (error, l)
        });
        (error, rs::set_separating_transitions(l, kasa_state))
    }

    /// `export_transition_system_length _static dynamic error kasa_state`
    fn export_transition_system_length(&self, error: Errors, kasa_state: State) -> (Errors, State) {
        match &self.transition_system_length {
            None => (error, kasa_state),
            Some(l) => (error, rs::set_transition_system_length(l.clone(), kasa_state)),
        }
    }
}

impl Domain for ViewsDomain {
    fn complete_wake_up_relation(&self, static_: &GlobalStatic, error: Errors, wake_up: SiteToRulesTmp) -> (Errors, SiteToRulesTmp) {
        let parameters = ah::get_parameter(static_);
        let store_list_of_site_type_in_covering_classes = self.get_list_of_site_type_in_covering_classes();
        let s = &self.domain_static_information;
        let (error, wake_up) = s.store_modif_list_restriction_map.fold(
            (error, wake_up),
            &mut |&(_, agent_type, rule_id, cv_id), _, (error, wake_up)| {
                add_wake_up_common(parameters, error, rule_id, (agent_type, cv_id), store_list_of_site_type_in_covering_classes, wake_up)
            },
        );
        let (error, wake_up) = s.store_proj_bdu_potential_restriction_map.fold((error, wake_up), &mut |&rule_id, m, acc| {
            m.fold(acc, &mut |&(agent_type, _, cv_id), _, (error, wake_up)| {
                add_wake_up_common(parameters, error, rule_id, (agent_type, cv_id), store_list_of_site_type_in_covering_classes, wake_up)
            })
        });
        s.store_proj_bdu_test_restriction.fold((error, wake_up), &mut |&rule_id, m, acc| {
            m.fold(acc, &mut |&(_, agent_type, cv_id), _, (error, wake_up)| {
                add_wake_up_common(parameters, error, rule_id, (agent_type, cv_id), store_list_of_site_type_in_covering_classes, wake_up)
            })
        })
    }

    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        initial_state: &InitialState,
    ) -> (Errors, Vec<Event>) {
        self.build_init_restriction(static_, dynamic, error, initial_state)
    }

    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let (error, precondition, is_enable) = self.is_enable_aux(static_, dynamic, error, rule_id, precondition);
        if is_enable {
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
        let (error, event_list) = self.compute_views_enabled(static_, dynamic, error, rule_id, &precondition);
        (error, (precondition, event_list))
    }

    fn apply_one_side_effect(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _rule_id: CRuleId,
        (_, target): (SideEffectSource, SideEffectTarget),
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let (error, event_list) = self.apply_one_side_effect_aux(static_, dynamic, error, target, &precondition);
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

    fn stabilize(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> Errors {
        let parameters = ah::get_parameter(static_);
        let handler = handler_of(dynamic);
        let handler_kappa = ah::get_kappa_handler(static_);
        let (error, handler, ranges) = smash_map(
            mvbdu_cartesian_abstraction,
            None,
            parameters,
            handler,
            error,
            handler_kappa,
            self.get_site_correspondence_array(),
            &self.fixpoint_result,
        );
        self.ranges = Some(ranges);
        ah::set_mvbdu_handler(handler, dynamic);
        error
    }

    fn export(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        let (error, kasa_state) = self.export_contact_map(static_, dynamic, error, kasa_state);
        let (error, kasa_state) = self.export_views_properties(static_, dynamic, error, kasa_state);
        let (error, kasa_state) = self.export_separating_edges(static_, error, kasa_state);
        self.export_transition_system_length(error, kasa_state)
    }

    fn print(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        dead_rules: Option<&DeadRulesFn>,
        _loggers: &Logger,
    ) -> Errors {
        self.print_aux(static_, dynamic, error, dead_rules)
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
        let (error, precondition, maybe_reachable) = self.maybe_reachable_aux(static_, dynamic, error, pattern, precondition);
        if maybe_reachable {
            (error, Some(precondition))
        } else {
            (error, None)
        }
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
