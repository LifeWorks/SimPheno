//! Port of core/KaSa_rep/reachability_analysis/composite_domain.ml (the
//! working list of rules, the event propagation, the side effects) and
//! analyzer.ml (the fixpoint iteration), over the product of the selected
//! domains ([`Product`]).

use crate::analyzer_domain_sig::{Domain, DomainInit};
use crate::analyzer_headers::{self, GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_static;
use crate::communication::{self, Event, Precondition, SiteWorkingList};
use crate::product::Product;
use kappa_kasa::frontend::cckappa_sig::{Agent, Compil, EnrichedRule, KappaHandler, Mixture, Rule};
use kappa_kasa::frontend::ckappa_sig::{
    skip_only, AgentSiteMap, AgentSiteSet, CAgentId, CAgentName, CRuleId, CSiteName, CState,
};
use kappa_kasa::ok;
use kappa_kasa::remanent_state::State;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    get_dump_reachability_analysis_iteration, get_dump_reachability_analysis_wl, get_logger, get_trace,
};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_params::story_profiling::{self, LogInfo, StepKind};
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif as Q, Storage};
use kappa_toolset::map_wrapper::{map as wmap, set as wset};
use kappa_toolset::working_list::{self, WorkList};
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/reachability_analysis/composite_domain.ml";
const FILE_ANALYZER: &str = "core/KaSa_rep/reachability_analysis/analyzer.ml";

/// `Analyzer.local_trace`
pub const LOCAL_TRACE: bool = false;

/// `Composite_domain.Make(Domain)` static and dynamic information, and the
/// result of `Analyzer.main` (the static information is `(global, domain)`;
/// the domain's own static information is inside [`Product`])
pub struct Analyzer {
    pub static_: GlobalStatic,
    pub domain: Product,
    pub global: GlobalDynamic,
    pub modified_sites_blackboard: SiteWorkingList,
    pub rule_working_list: WorkList,
    pub bonds: AgentSiteMap<AgentSiteSet>,
}

fn get_parameter(static_: &GlobalStatic) -> &Parameters {
    analyzer_headers::get_parameter(static_)
}

impl Analyzer {
    /// `push_rule`
    fn push_rule(&mut self, error: Errors, r_id: CRuleId) -> Errors {
        let parameters = get_parameter(&self.static_);
        let compiled = analyzer_headers::get_cc_code(&self.static_);
        let working_list = std::mem::take(&mut self.rule_working_list);
        let was_in = working_list::mem(r_id, &working_list);
        let (error, rule_working_list) = working_list::push(parameters, error, r_id, working_list);
        let error = if !was_in && get_dump_reachability_analysis_wl(parameters) {
            let (error, rule_id_string) =
                communication::string_of_rule_or_id_in(FILE, parameters, error, compiled, r_id, 186);
            lfprintf!(get_logger(parameters), "\t\t\t(%s) should be investigated\n", rule_id_string);
            error
        } else {
            error
        };
        self.rule_working_list = rule_working_list;
        error
    }

    /// `push_modified_site`
    fn push_modified_site(&mut self, error: Errors, agent: CAgentName, site: CSiteName) -> Errors {
        let (error, rules_list) = common_static::wake_up(
            get_parameter(&self.static_),
            error,
            agent,
            site,
            analyzer_headers::get_wake_up_relation(&self.static_),
        );
        let mut error = error;
        for r_id in rules_list {
            error = self.push_rule(error, r_id);
        }
        error
    }

    /// `next_rule`
    pub fn next_rule(&mut self, error: Errors) -> (Errors, Option<CRuleId>) {
        if working_list::is_empty(&self.rule_working_list) {
            (error, None)
        } else {
            let working_list = std::mem::take(&mut self.rule_working_list);
            let (error, (rule_id_op, working_list_tail)) =
                working_list::pop(get_parameter(&self.static_), error, working_list);
            self.rule_working_list = working_list_tail;
            (error, rule_id_op)
        }
    }

    /// `push_rule_creation`
    fn push_rule_creation(&mut self, error: Errors, rule_id: CRuleId, rule: &Rule) -> Errors {
        let mut error = error;
        for (agent_id, _agent_type) in &rule.actions.creation {
            let parameters = get_parameter(&self.static_).clone();
            let (e, agent) = ok(Q::get(&parameters, error, *agent_id, &rule.rule_rhs.views));
            error = match agent {
                Some(Agent::DeadAgent(..)) | Some(Agent::Ghost) => e,
                None => warn(&parameters, e, (FILE, 242), "", Exn::Exit, ()).0,
                Some(Agent::UnknownAgent(..)) | Some(Agent::Agent(_)) => self.push_rule(e, rule_id),
            };
        }
        if rule.actions.creation.is_empty() && skip_only(&rule.rule_lhs.c_mixture) {
            self.push_rule(error, rule_id)
        } else {
            error
        }
    }

    /// `scan_rule_creation`
    fn scan_rule_creation(&mut self, error: Errors) -> Errors {
        let parameters = get_parameter(&self.static_).clone();
        let compil = self.static_.global_compilation_result.cc_code.clone();
        let (error, ()) = ok(NearlyInfImperatif::fold(
            &parameters,
            error,
            &mut |_parameters, error, rule_id, rule: EnrichedRule, ()| {
                Ok((self.push_rule_creation(error, rule_id, &rule.e_rule_c_rule), ()))
            },
            &compil.rules,
            (),
        ));
        error
    }

    /// `get_partner`
    fn get_partner(
        parameter: &Parameters,
        error: Errors,
        site: &(CAgentName, CSiteName),
        bonds: &AgentSiteMap<AgentSiteSet>,
    ) -> (Errors, AgentSiteSet) {
        match wmap::find_option_without_logs(parameter, error, site, bonds) {
            (error, None) => (error, AgentSiteSet::empty()),
            (error, Some(set)) => (error, set),
        }
    }

    /// `add_oriented_bond`
    fn add_oriented_bond(
        parameter: &Parameters,
        error: Errors,
        (site, site2): ((CAgentName, CSiteName, CState), (CAgentName, CSiteName, CState)),
        bonds: &AgentSiteMap<AgentSiteSet>,
    ) -> (Errors, AgentSiteMap<AgentSiteSet>) {
        let site = (site.0, site.1);
        let site2 = (site2.0, site2.1);
        let (error, old) = Self::get_partner(parameter, error, &site, bonds);
        let (error, newset) = wset::add_when_not_in(parameter, error, site2, &old);
        wmap::add_or_overwrite(parameter, error, site, newset, bonds)
    }

    /// `apply_event_list`
    fn apply_event_list(&mut self, error: Errors, event_list: Vec<Event>) -> Errors {
        let mut error = error;
        let mut event_list = event_list;
        loop {
            if event_list.is_empty() {
                return error;
            }
            let parameter = get_parameter(&self.static_).clone();
            // split (a fold_left that conses: every list is reversed)
            let mut check_rules = Vec::new();
            let mut modified_sites = Vec::new();
            let mut bonds = Vec::new();
            let mut others = Vec::new();
            for event in &event_list {
                match event {
                    Event::CheckRule(r_id) => check_rules.insert(0, *r_id),
                    Event::ModifiedSites(site) => modified_sites.insert(0, *site),
                    Event::SeeANewBond(bond) => {
                        bonds.insert(0, *bond);
                        others.insert(0, event.clone());
                    }
                    Event::Dummy => others.insert(0, event.clone()),
                }
            }
            let mut dyn_bonds = std::mem::take(&mut self.bonds);
            for (s1, s2) in &bonds {
                let (e, b) = Self::add_oriented_bond(&parameter, error, (*s1, *s2), &dyn_bonds);
                let (e, b) = Self::add_oriented_bond(&parameter, e, (*s2, *s1), &b);
                error = e;
                dyn_bonds = b;
            }
            self.bonds = dyn_bonds;
            let (e, event_list2) = self.domain.apply_event_list(&self.static_, &mut self.global, error, &others);
            error = e;
            let mut blackboard = self.modified_sites_blackboard.clone();
            for (agent, site) in &modified_sites {
                let (e, b) = communication::add_site(&parameter, error, *agent, *site, blackboard);
                let (e, set) = Self::get_partner(&parameter, e, &(*agent, *site), &self.bonds);
                let (e, b) = set.fold(
                    |(agent, site), (error, b)| communication::add_site(&parameter, error, *agent, *site, b),
                    (e, b),
                );
                error = e;
                blackboard = b;
            }
            // OCaml never stores the new blackboard back into the dynamic
            // information: the stored one is created with dimension (0, 0),
            // so every `set` expands into a copy and it stays empty; each
            // call thus starts from an empty blackboard (a site wakes its
            // rules every time it is modified)
            for r_id in &check_rules {
                error = self.push_rule(error, *r_id);
            }
            let (e, ()) = communication::fold_sites(
                &parameter,
                error,
                &mut |parameter, error, (agent, site), (), ()| {
                    let (mut error, list_r_id) = common_static::wake_up(
                        parameter,
                        error,
                        agent,
                        site,
                        analyzer_headers::get_wake_up_relation(&self.static_),
                    );
                    for r_id in list_r_id {
                        error = self.push_rule(error, r_id);
                    }
                    (error, ())
                },
                &blackboard,
                (),
            );
            error = e;
            for event in &others {
                match event {
                    Event::CheckRule(rule_id) => error = self.push_rule(error, *rule_id),
                    Event::ModifiedSites((agent, site)) => error = self.push_modified_site(error, *agent, *site),
                    Event::SeeANewBond(_) | Event::Dummy => {}
                }
            }
            event_list = event_list2;
        }
    }

    /// `Composite_domain.initialize`
    pub fn initialize(
        static_: GlobalStatic,
        mut global: GlobalDynamic,
        inits: &[DomainInit],
        error: Errors,
    ) -> (Errors, Analyzer) {
        let (error, domain, event_list) = Product::initialize(inits, &static_, &mut global, error);
        let parameters = static_.global_parameter.clone();
        let (error, wake_up_tmp) = common_static::empty_site_to_rules(&parameters, error);
        let (error, wake_up_tmp) = domain.complete_wake_up_relation(&static_, error, wake_up_tmp);
        let (error, wake_up) = common_static::consolidate_site_rule_dependencies(&parameters, error, &wake_up_tmp);
        let mut static_ = static_;
        analyzer_headers::add_wake_up_relation(&mut static_, wake_up);
        let (error, sites_blackboard) = communication::init_sites_working_list(&parameters, error);
        let mut a = Analyzer {
            static_,
            domain,
            global,
            modified_sites_blackboard: sites_blackboard,
            rule_working_list: working_list::empty(),
            bonds: AgentSiteMap::empty(),
        };
        let error = a.scan_rule_creation(error);
        let error = a.apply_event_list(error, event_list);
        (error, a)
    }

    /// `add_initial_state`
    pub fn add_initial_state(&mut self, error: Errors, initial_state: &InitialState) -> Errors {
        let (error, event_list) = self.domain.add_initial_state(&self.static_, &mut self.global, error, initial_state);
        self.apply_event_list(error, event_list)
    }

    /// `get_rule`
    fn get_rule(&self, parameter: &Parameters, error: Errors, r_id: CRuleId) -> (Errors, Option<EnrichedRule>) {
        ok(NearlyInfImperatif::get(
            parameter,
            error,
            r_id,
            &analyzer_headers::get_cc_code(&self.static_).rules,
        ))
    }

    /// `apply_one_side_effect`
    fn apply_one_side_effect(
        &mut self,
        error: Errors,
        r_id: CRuleId,
        side_effect: (Option<(CAgentId, CAgentName, CSiteName, CState)>, (CAgentName, CSiteName, CState)),
        precondition: Precondition,
        event_list: Vec<Event>,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let (error, (precondition, mut event_list2)) =
            self.domain
                .apply_one_side_effect(&self.static_, &mut self.global, error, r_id, side_effect, precondition);
        event_list2.extend(event_list);
        (error, (precondition, event_list2))
    }

    /// `check_side_effect`
    fn check_side_effect(
        &mut self,
        error: Errors,
        precondition: Precondition,
        event_list: Vec<Event>,
        r_id: CRuleId,
        rule: &EnrichedRule,
        source: (CAgentId, CAgentName, CSiteName, CState),
        target: (CAgentName, CSiteName, CState),
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let (agent_id, _, site, state) = source;
        let (error, state_list) = communication::get_state_of_site_in_precondition(
            error,
            &self.static_,
            &mut self.global,
            (r_id, rule),
            agent_id,
            site,
            &precondition,
        );
        if state_list.contains(&state) {
            self.apply_one_side_effect(error, r_id, (Some(source), target), precondition, event_list)
        } else {
            (error, (precondition, event_list))
        }
    }

    /// `apply_side_effect`
    fn apply_side_effect(
        &mut self,
        error: Errors,
        r_id: CRuleId,
        precondition: Precondition,
        event_list: Vec<Event>,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let parameters = get_parameter(&self.static_).clone();
        let (error, side_effects) = wmap::find_default_without_logs(
            &parameters,
            error,
            Vec::new(),
            &r_id,
            analyzer_headers::get_potential_side_effects_per_rule(&self.static_),
        );
        let (error, rule_opt) = self.get_rule(&parameters, error, r_id);
        match rule_opt {
            Some(rule) => {
                let f = self.domain.get_side_effects(&self.static_, &self.global);
                let (error, side_effects_opt) = f(&parameters, error, r_id);
                match side_effects_opt {
                    None => {
                        let mut acc = (error, (precondition, event_list));
                        for (source, target) in side_effects {
                            let (error, (precondition, event_list)) = acc;
                            acc = self.check_side_effect(error, precondition, event_list, r_id, &rule, source, target);
                        }
                        acc
                    }
                    Some(side_effects) => {
                        let mut acc = (error, (precondition, event_list));
                        for target in side_effects.seen.elements() {
                            let (error, (precondition, event_list)) = acc;
                            acc = self.apply_one_side_effect(error, r_id, (None, target), precondition, event_list);
                        }
                        let entries: Vec<_> = side_effects
                            .not_seen_yet
                            .fold(Vec::new(), &mut |k, v, mut l: Vec<_>| {
                                l.push((*k, *v));
                                l
                            });
                        for (source, target) in entries {
                            let (error, (precondition, event_list)) = acc;
                            acc =
                                self.apply_one_side_effect(error, r_id, (Some(source), target), precondition, event_list);
                        }
                        acc
                    }
                }
            }
            None => {
                let (error, ()) = warn(&parameters, error, (FILE, 560), "", Exn::Exit, ());
                (error, (precondition, event_list))
            }
        }
    }

    /// `Composite_domain.apply_rule`
    pub fn apply_rule(&mut self, error: Errors, r_id: CRuleId, precondition: Precondition) -> Errors {
        let (error, (precondition, event_list)) =
            self.domain.apply_rule(&self.static_, &mut self.global, error, r_id, precondition);
        let (error, (_precondition, event_list)) = self.apply_side_effect(error, r_id, precondition, event_list);
        self.apply_event_list(error, event_list)
    }

    /// `Composite_domain.is_enabled`
    pub fn is_enabled(&mut self, error: Errors, rule_id: CRuleId) -> (Errors, Option<Precondition>) {
        self.domain.is_enabled(
            &self.static_,
            &mut self.global,
            error,
            rule_id,
            communication::dummy_precondition(),
        )
    }

    /// `Composite_domain.stabilize`
    pub fn stabilize(&mut self, error: Errors) -> Errors {
        self.domain.stabilize(&self.static_, &mut self.global, error)
    }

    /// `Analyzer.print` (`Composite_domain.print`)
    pub fn print(&mut self, error: Errors, loggers: &Logger) -> Errors {
        let dead_rules = self.domain.get_dead_rules(&self.static_, &self.global);
        self.domain.print(&self.static_, &mut self.global, error, Some(&dead_rules), loggers)
    }

    /// `Analyzer.maybe_reachable`
    pub fn maybe_reachable(&mut self, error: Errors, flag: PatternMatchingFlag, pattern: &Mixture) -> (Errors, bool) {
        let (error, precondition) = self.domain.maybe_reachable(
            &self.static_,
            &mut self.global,
            error,
            flag,
            pattern,
            communication::dummy_precondition(),
        );
        (error, precondition.is_some())
    }

    /// `Analyzer.export`
    pub fn export(&mut self, error: Errors, kasa_state: State) -> (Errors, State) {
        let kasa_state = kappa_kasa::remanent_state::set_internal_constraints_list(Vec::new(), kasa_state);
        let (error, kasa_state) = self.domain.export(&self.static_, &mut self.global, error, kasa_state);
        let kasa_state = match kappa_kasa::remanent_state::get_constraints_list(&kasa_state) {
            None => kasa_state,
            Some(l) => {
                let mut l = l.clone();
                l.reverse();
                kappa_kasa::remanent_state::set_constraints_list(l, kasa_state)
            }
        };
        let kasa_state = match kappa_kasa::remanent_state::get_internal_constraints_list(&kasa_state) {
            None => kasa_state,
            Some(l) => {
                let mut l = l.clone();
                l.reverse();
                kappa_kasa::remanent_state::set_internal_constraints_list(l, kasa_state)
            }
        };
        (error, kasa_state)
    }
}

fn add_event(parameters: &Parameters, error: Errors, step: StepKind, log_info: LogInfo) -> (Errors, LogInfo) {
    story_profiling::add_event(parameters, error, step, None, log_info)
}
fn close_event(parameters: &Parameters, error: Errors, step: StepKind, log_info: LogInfo) -> (Errors, LogInfo) {
    story_profiling::close_event(parameters, error, step, None, log_info)
}

/// `Analyzer.main parameters log_info error mvbdu_handler compil
/// kappa_handler` with the selected domains (`Domain_selection`)
pub fn main(
    parameters: &Parameters,
    log_info: LogInfo,
    error: Errors,
    mvbdu_handler: crate::mvbdu_api::MvbduHandler,
    compil: Rc<Compil>,
    kappa_handler: Rc<KappaHandler>,
    inits: &[DomainInit],
) -> (Errors, LogInfo, Analyzer) {
    let (error, log_info) = add_event(parameters, error, StepKind::GlobalInitialization, log_info);
    let (error, static_, mut dynamic) = analyzer_headers::initialize_global_information(
        parameters,
        log_info,
        error,
        mvbdu_handler,
        compil.clone(),
        kappa_handler,
    );
    let log_info = dynamic.log_info.clone();
    let (error, log_info) = close_event(parameters, error, StepKind::GlobalInitialization, log_info);
    analyzer_headers::set_log_info(log_info, &mut dynamic);
    let (error, init) = analyzer_headers::compute_initial_state(error, &static_);
    let log_info = dynamic.log_info.clone();
    let (error, log_info) = add_event(parameters, error, StepKind::DomainsInitialization, log_info);
    analyzer_headers::set_log_info(log_info, &mut dynamic);
    let (error, mut a) = Analyzer::initialize(static_, dynamic, inits, error);
    let log_info = a.global.log_info.clone();
    let (mut error, log_info) = close_event(parameters, error, StepKind::DomainsInitialization, log_info);
    a.global.log_info = log_info;
    for (i, chemical_species) in (1_i64..).zip(init.iter()) {
        let log_info = a.global.log_info.clone();
        let (e, log_info) = add_event(parameters, error, StepKind::InitialState(i), log_info);
        a.global.log_info = log_info;
        let e = a.add_initial_state(e, chemical_species);
        let log_info = a.global.log_info.clone();
        let (e, log_info) = close_event(parameters, e, StepKind::InitialState(i), log_info);
        a.global.log_info = log_info;
        error = e;
    }
    let log = get_logger(parameters).clone();
    let verbose = LOCAL_TRACE || get_dump_reachability_analysis_iteration(parameters) || get_trace(parameters);
    loop {
        let (e, next_opt) = a.next_rule(error);
        error = e;
        match next_opt {
            None => break,
            Some(rule_id) => {
                if verbose {
                    let (e, rule_id_string) =
                        communication::string_of_rule_or_id_in(FILE_ANALYZER, parameters, error, &compil, rule_id, 150);
                    error = e;
                    loggers::print_newline(&log);
                    lfprintf!(&log, "\tApplying %s:", rule_id_string);
                    loggers::print_newline(&log);
                }
                let (e, is_enabled) = a.is_enabled(error, rule_id);
                error = e;
                match is_enabled {
                    None => {
                        if verbose {
                            lfprintf!(&log, "\t\tthe precondition is not satisfied yet");
                            loggers::print_newline(&log);
                        }
                    }
                    Some(precondition) => {
                        if verbose {
                            lfprintf!(&log, "\t\tthe precondition is satisfied");
                            loggers::print_newline(&log);
                        }
                        error = a.apply_rule(error, rule_id, precondition);
                    }
                }
            }
        }
    }
    let error = a.stabilize(error);
    let error = a.print(error, &log);
    let log_info = a.global.log_info.clone();
    (error, log_info, a)
}

