//! Port of core/KaSa_rep/reachability_analysis/communication.ml: the
//! events and the preconditions exchanged between the domains.
//!
//! The OCaml precondition is a record of closures; here the closures are
//! `Rc<dyn Fn>` (a domain that refines a precondition captures what it
//! needs, by `Rc` clone or by value). `partner_fold` is polymorphic in
//! OCaml (`'a. 'a fold`) but only ever folds a `State_map`; here it yields
//! the `(state, partner)` pairs in the fold order, and
//! [`fold_over_potential_partners`] folds the callback over them.

use crate::analyzer_headers::{self, GlobalDynamic, GlobalStatic};
use crate::mvbdu_api::{self as views_bdu, Mvbdu, MvbduHandler};
use crate::usual_domains::{FlatLattice, MaybeBool, TopOrNot};
use kappa_kasa::frontend::cckappa_sig::{Agent, EnrichedRule, Mixture, Rule};
use kappa_kasa::frontend::ckappa_sig::{
    AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif, CAgentId, CAgentName, CRuleId, CSiteName, CState,
    DUMMY_AGENT_NAME, DUMMY_STATE_INDEX,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_logging::lfprintf;
use kappa_logging::loggers;
use kappa_params::exception::{catch, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_dump_reachability_analysis_wl, get_logger, get_prefix, get_view_analysis};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{QuickNearlyInfImperatif as Q, Storage};
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/reachability_analysis/communication.ml";

/// `path_defined_in` (the rule is borrowed from the compilation)
#[derive(Clone, Copy)]
pub enum PathDefinedIn<'a> {
    Lhs(CRuleId, &'a EnrichedRule),
    Rhs(CRuleId, &'a EnrichedRule),
    Pattern,
}

/// `event`
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Dummy,
    CheckRule(CRuleId),
    SeeANewBond(((CAgentName, CSiteName, CState), (CAgentName, CSiteName, CState))),
    ModifiedSites((CAgentName, CSiteName)),
}

/// `step`
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Step {
    pub site_out: CSiteName,
    pub site_in: CSiteName,
    pub agent_type_in: CAgentName,
}

/// `path` (the derived order is OCaml's `compare` on the record: fields in
/// declaration order)
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Path {
    pub agent_id: CAgentId,
    pub relative_address: Vec<Step>,
    pub site: CSiteName,
}

/// `path_in_pattern`
#[derive(Clone)]
pub struct PathInPattern<'a> {
    pub defined_in: PathDefinedIn<'a>,
    pub path: Path,
}

pub fn get_defined_in<'a>(p: &PathInPattern<'a>) -> PathDefinedIn<'a> {
    p.defined_in
}
pub fn get_agent_id(p: &PathInPattern<'_>) -> CAgentId {
    p.path.agent_id
}
pub fn get_site(p: &PathInPattern<'_>) -> CSiteName {
    p.path.site
}
pub fn get_relative_address<'b>(p: &'b PathInPattern<'_>) -> &'b [Step] {
    &p.path.relative_address
}

/// `PathMap` (`PathSetMap.Map`; `empty _` ignores its argument)
pub type PathMap<V> = kappa_ds::map::Map<Path, V>;

/// `state_of_sites_in_precondition`
pub type StateOfSitesFn =
    Rc<dyn Fn(&Parameters, Errors, &mut GlobalDynamic, &Path) -> (Errors, FlatLattice<Vec<CState>>)>;

/// `partner_map`
pub type PartnerMapFn =
    Rc<dyn Fn(Errors, CAgentName, CSiteName, CState) -> (Errors, FlatLattice<(CAgentName, CSiteName, CState)>)>;

/// the folded `(state, partner)` pairs of a `partner_fold` (in the order
/// of the OCaml fold)
pub type PartnerList = Vec<(CState, (CAgentName, CSiteName, CState))>;

/// `partner_fold` (see the module doc)
pub type PartnerFoldFn = Rc<dyn Fn(&Parameters, Errors, CAgentName, CSiteName) -> (Errors, FlatLattice<PartnerList>)>;

/// `prefold`
#[derive(Clone)]
pub struct Prefold {
    pub fold: PartnerFoldFn,
}

/// `precondition`
#[derive(Clone)]
pub struct Precondition {
    pub the_rule_is_applied_for_the_first_time: MaybeBool,
    pub state_of_sites_in_precondition: StateOfSitesFn,
    pub cache_state_of_sites: PathMap<FlatLattice<Vec<CState>>>,
    pub state_of_guard_parameters: Option<Mvbdu>,
    pub partner_map: PartnerMapFn,
    pub partner_fold: PartnerFoldFn,
}

pub fn is_the_rule_applied_for_the_first_time(precondition: &Precondition) -> MaybeBool {
    precondition.the_rule_is_applied_for_the_first_time
}

/// `the_rule_is_or_not_applied_for_the_first_time`
pub fn the_rule_is_or_not_applied_for_the_first_time(
    bool: bool,
    parameter: &Parameters,
    error: Errors,
    precondition: Precondition,
) -> (Errors, Precondition) {
    match precondition.the_rule_is_applied_for_the_first_time {
        MaybeBool::Maybe => (
            error,
            Precondition {
                the_rule_is_applied_for_the_first_time: MaybeBool::SureValue(bool),
                ..precondition
            },
        ),
        MaybeBool::SureValue(b) if b == bool => (error, precondition),
        MaybeBool::SureValue(_) => warn(
            parameter,
            error,
            (FILE, 153),
            "inconsistent computation in three-value logic",
            Exn::Exit,
            precondition,
        ),
    }
}

pub fn the_rule_is_applied_for_the_first_time(
    p: &Parameters,
    e: Errors,
    wp: Precondition,
) -> (Errors, Precondition) {
    the_rule_is_or_not_applied_for_the_first_time(true, p, e, wp)
}

pub fn the_rule_is_not_applied_for_the_first_time(
    p: &Parameters,
    e: Errors,
    wp: Precondition,
) -> (Errors, Precondition) {
    the_rule_is_or_not_applied_for_the_first_time(false, p, e, wp)
}

/// `get_state_of_guard_parameters`
pub fn get_state_of_guard_parameters(
    parameters: &Parameters,
    handler: MvbduHandler,
    error: Errors,
    precondition: &Precondition,
) -> (Errors, MvbduHandler, Mvbdu) {
    match &precondition.state_of_guard_parameters {
        None => views_bdu::mvbdu_true(parameters, handler, error),
        Some(bdu) => (error, handler, bdu.clone()),
    }
}

pub fn set_state_of_guard_parameters(precondition: Precondition, bdu: Mvbdu) -> Precondition {
    Precondition {
        state_of_guard_parameters: Some(bdu),
        ..precondition
    }
}

/// `update_state_of_guard_parameters`
pub fn update_state_of_guard_parameters(
    parameters: &Parameters,
    error: Errors,
    bdu_handler: MvbduHandler,
    precondition: Precondition,
    state_guard_parameters: &Mvbdu,
) -> (Errors, MvbduHandler, Precondition) {
    let (error, bdu_handler, old_state) =
        get_state_of_guard_parameters(parameters, bdu_handler, error, &precondition);
    let (error, bdu_handler, new_state) =
        views_bdu::mvbdu_and_for_guards(parameters, bdu_handler, error, &old_state, state_guard_parameters);
    (error, bdu_handler, set_state_of_guard_parameters(precondition, new_state))
}

/// `dummy_precondition`
pub fn dummy_precondition() -> Precondition {
    Precondition {
        the_rule_is_applied_for_the_first_time: MaybeBool::Maybe,
        state_of_sites_in_precondition: Rc::new(|_, error, _, _| (error, FlatLattice::Any)),
        cache_state_of_sites: PathMap::empty(),
        state_of_guard_parameters: None,
        partner_map: Rc::new(|error, _, _, _| (error, FlatLattice::Any)),
        partner_fold: Rc::new(|_, error, _, _| (error, FlatLattice::Any)),
    }
}

/// `get_potential_partner`
pub fn get_potential_partner(
    precondition: Precondition,
    error: Errors,
    agent_type: CAgentName,
    site: CSiteName,
    state: CState,
) -> (Errors, Precondition, FlatLattice<(CAgentName, CSiteName, CState)>) {
    let (error, rep) = (precondition.partner_map)(error, agent_type, site, state);
    (error, precondition, rep)
}

/// `fold_over_potential_partners parameters error precondition agent_type
/// site f init` (`f parameters state partner (error, acc)`)
pub fn fold_over_potential_partners<A>(
    parameters: &Parameters,
    error: Errors,
    precondition: Precondition,
    agent_type: CAgentName,
    site: CSiteName,
    f: &mut dyn FnMut(&Parameters, CState, (CAgentName, CSiteName, CState), (Errors, A)) -> (Errors, A),
    init: A,
) -> (Errors, Precondition, TopOrNot<A>) {
    match (precondition.partner_fold)(parameters, error, agent_type, site) {
        (error, FlatLattice::Any) => (error, precondition, TopOrNot::Top),
        (error, FlatLattice::Undefined) => {
            let (error, ()) = warn(parameters, error, (FILE, 205), "bottom propagation", Exn::Exit, ());
            (error, precondition, TopOrNot::NotTop(init))
        }
        (error, FlatLattice::Val(v)) => {
            let mut acc = (error, init);
            for (state, partner) in v {
                acc = f(parameters, state, partner, acc);
            }
            let (error, output) = acc;
            (error, precondition, TopOrNot::NotTop(output))
        }
    }
}

/// `overwrite_potential_partners_map`
pub fn overwrite_potential_partners_map(
    _parameters: &Parameters,
    error: Errors,
    precondition: Precondition,
    f: PartnerMapFn,
    fold: Prefold,
) -> (Errors, Precondition) {
    (
        error,
        Precondition {
            partner_map: f,
            partner_fold: fold.fold,
            ..precondition
        },
    )
}

/// `output`
#[derive(Clone, Debug)]
pub enum Output {
    CannotExist,
    MayExist(Path),
    Located(CAgentId),
}

/// `last_agent_type`
pub fn last_agent_type(parameters: &Parameters, error: Errors, rule: &Rule, path: &Path) -> (Errors, CAgentName) {
    match path.relative_address.last() {
        None => {
            let (error, agent) = ok(Q::unsafe_get(parameters, error, path.agent_id, &rule.rule_rhs.views));
            match agent {
                None => warn(parameters, error, (FILE, 241), "", Exn::Exit, DUMMY_AGENT_NAME),
                Some(Agent::Ghost) | Some(Agent::DeadAgent(..)) | Some(Agent::UnknownAgent(..)) => {
                    warn(parameters, error, (FILE, 246), "", Exn::Exit, DUMMY_AGENT_NAME)
                }
                Some(Agent::Agent(proper_agent)) => (error, proper_agent.agent_name),
            }
        }
        Some(head) => (error, head.agent_type_in),
    }
}

/// `may_be_modified`
pub fn may_be_modified(parameters: &Parameters, error: Errors, rule: &Rule, path: &Path) -> (Errors, Vec<CState>) {
    let (error, agent_name) = last_agent_type(parameters, error, rule, path);
    let site_name = path.site;
    let (error, list) = ok(Q::fold(
        parameters,
        error,
        &mut |parameters, error, _, agent: kappa_kasa::frontend::cckappa_sig::ProperAgent<_>, list: Vec<CState>| {
            if agent.agent_name == agent_name {
                let interface: &kappa_kasa::frontend::ckappa_sig::SiteMap<
                    kappa_kasa::frontend::cckappa_sig::Port<kappa_kasa::frontend::ckappa_sig::Interval<CState>>,
                > = &agent.agent_interface;
                match interface.find_option(&site_name) {
                    None => Ok((error, list)),
                    Some(interval) => {
                        let range = &interval.site_state;
                        if range.min == range.max {
                            match range.min {
                                None => Ok(warn(parameters, error, (FILE, 268), "", Exn::Exit, list)),
                                Some(a) => {
                                    let mut list = list;
                                    list.insert(0, a);
                                    Ok((error, list))
                                }
                            }
                        } else {
                            Ok(warn(parameters, error, (FILE, 271), "", Exn::Exit, list))
                        }
                    }
                }
            } else {
                Ok((error, list))
            }
        },
        &rule.diff_direct,
        Vec::new(),
    ));
    (error, list)
}

/// `may_get_free_by_side_effect`
pub fn may_get_free_by_side_effect(
    parameters: &Parameters,
    error: Errors,
    static_: &GlobalStatic,
    _precondition: &Precondition,
    rule_id: CRuleId,
    rule: &Rule,
    path: &Path,
) -> (Errors, bool) {
    let (error, agent_name) = last_agent_type(parameters, error, rule, path);
    let list = analyzer_headers::get_potential_side_effects(static_)
        .find_option(&(agent_name, rule_id))
        .cloned()
        .unwrap_or_default();
    let site_name = path.site;
    (error, list.iter().any(|(_, (a, _))| *a == site_name))
}

/// `min_not_free`
pub fn min_not_free(interv: &kappa_kasa::frontend::ckappa_sig::Interval<CState>) -> CState {
    match interv.min {
        None => 1,
        Some(min) => {
            if min == DUMMY_STATE_INDEX {
                1
            } else {
                min
            }
        }
    }
}

/// `check_state_compatibility`
#[allow(clippy::too_many_arguments)]
pub fn check_state_compatibility(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &kappa_kasa::frontend::cckappa_sig::KappaHandler,
    cc: &Mixture,
    agent_id_source: CAgentId,
    site_source: CSiteName,
    agent_target: CAgentName,
    site_target: CSiteName,
) -> (Errors, bool) {
    match ok(Q::unsafe_get(parameters, error, agent_id_source, &cc.views)) {
        (error, Some(Agent::Ghost)) => (error, true),
        (error, None) | (error, Some(Agent::DeadAgent(..))) | (error, Some(Agent::UnknownAgent(..))) => {
            warn(parameters, error, (FILE, 306), "null pointer", Exn::Exit, false)
        }
        (error, Some(Agent::Agent(ag))) => {
            let agent_source = ag.agent_name;
            match ag.agent_interface.find_option(&site_source) {
                None => (error, true),
                Some(i) if i.site_state.min.is_none() || i.site_state.max.is_none() => {
                    warn(parameters, error, (FILE, 318), "", Exn::Exit, true)
                }
                Some(i) => {
                    let interv = &i.site_state;
                    match (interv.min, interv.max) {
                        (None, _) | (_, None) => warn(parameters, error, (FILE, 322), "", Exn::Exit, true),
                        (Some(_), Some(max)) => {
                            let mut error = error;
                            let mut k = min_not_free(interv);
                            loop {
                                if k > max {
                                    return (error, false);
                                }
                                let (error2, opt) =
                                    handler::dual(parameters, error, kappa_handler, agent_source, site_source, k);
                                error = error2;
                                match opt {
                                    Some((agent_target2, site_target2, _))
                                        if agent_target2 == agent_target && site_target2 == site_target =>
                                    {
                                        return (error, true)
                                    }
                                    Some(_) => k += 1,
                                    None => {
                                        let (error2, ()) = warn(parameters, error, (FILE, 338), "", Exn::Exit, ());
                                        error = error2;
                                        k += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// `follow_path_inside_cc`
pub fn follow_path_inside_cc(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &kappa_kasa::frontend::cckappa_sig::KappaHandler,
    cc: &Mixture,
    path: &Path,
) -> (Errors, Output) {
    let mut path = path.clone();
    let mut error = error;
    loop {
        if path.relative_address.is_empty() {
            return (error, Output::Located(path.agent_id));
        }
        let head = path.relative_address[0].clone();
        let (error2, map) = ok(Q::unsafe_get(parameters, error, path.agent_id, &cc.bonds));
        error = error2;
        let site_add = map.and_then(|map| map.find_option(&head.site_out).cloned());
        match site_add {
            None => {
                let (error, bool) = check_state_compatibility(
                    parameters,
                    error,
                    kappa_handler,
                    cc,
                    path.agent_id,
                    head.site_out,
                    head.agent_type_in,
                    head.site_in,
                );
                return if bool {
                    (error, Output::MayExist(path))
                } else {
                    (error, Output::CannotExist)
                };
            }
            Some(site_add) => {
                if site_add.agent_type == head.agent_type_in && site_add.site == head.site_in {
                    path.agent_id = site_add.agent_index;
                    path.relative_address.remove(0);
                } else {
                    return (error, Output::CannotExist);
                }
            }
        }
    }
}

/// `post_condition`
#[allow(clippy::too_many_arguments)]
pub fn post_condition(
    error: Errors,
    rule_id: CRuleId,
    r: &EnrichedRule,
    precondition: &Precondition,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    path: &Path,
) -> (Errors, FlatLattice<Vec<CState>>) {
    let parameters = analyzer_headers::get_parameter(static_);
    let kappa_handler = analyzer_headers::get_kappa_handler(static_);
    let rule = &r.e_rule_c_rule;
    let cc = &rule.rule_rhs;
    let (error, (potential_values, continuation_opt)) =
        match follow_path_inside_cc(parameters, error, kappa_handler, cc, path) {
            (error, Output::CannotExist) => (error, (FlatLattice::Undefined, None)),
            (error, Output::MayExist(continuation)) => (error, (FlatLattice::Any, Some(continuation))),
            (error, Output::Located(agent_id)) => {
                match ok(Q::unsafe_get(parameters, error, agent_id, &cc.views)) {
                    (error, None) => warn(parameters, error, (FILE, 412), "", Exn::Exit, (FlatLattice::Undefined, None)),
                    (error, Some(Agent::Ghost))
                    | (error, Some(Agent::DeadAgent(..)))
                    | (error, Some(Agent::UnknownAgent(..))) => warn(
                        parameters,
                        error,
                        (FILE, 418),
                        &agent_id.to_string(),
                        Exn::Exit,
                        (FlatLattice::Undefined, None),
                    ),
                    (error, Some(Agent::Agent(proper_agent))) => match proper_agent.agent_interface.find_option(&path.site)
                    {
                        None => {
                            if rule.actions.creation.iter().any(|(a, _)| *a == agent_id) {
                                (error, (FlatLattice::Val(vec![DUMMY_STATE_INDEX]), None))
                            } else {
                                (
                                    error,
                                    (
                                        FlatLattice::Any,
                                        Some(Path {
                                            agent_id,
                                            relative_address: Vec::new(),
                                            site: path.site,
                                        }),
                                    ),
                                )
                            }
                        }
                        Some(interval) => {
                            let interval = &interval.site_state;
                            let (error, min) = match interval.min {
                                Some(a) => (error, a),
                                None => warn(parameters, error, (FILE, 446), "", Exn::Exit, DUMMY_STATE_INDEX),
                            };
                            let (error, max) = match interval.max {
                                Some(a) => (error, a),
                                None => warn(parameters, error, (FILE, 453), "", Exn::Exit, DUMMY_STATE_INDEX),
                            };
                            let list: Vec<CState> = if max < min { Vec::new() } else { (min..=max).collect() };
                            (error, (FlatLattice::Val(list), None))
                        }
                    },
                }
            }
        };
    match potential_values {
        FlatLattice::Undefined | FlatLattice::Val(_) => (error, potential_values),
        FlatLattice::Any => {
            let (error, path) = match continuation_opt {
                None => warn(parameters, error, (FILE, 473), "", Exn::Exit, path.clone()),
                Some(path) => (error, path),
            };
            if rule.actions.creation.iter().any(|(a, _)| *a == path.agent_id) {
                (error, FlatLattice::Undefined)
            } else {
                let path = PathInPattern {
                    defined_in: PathDefinedIn::Lhs(rule_id, r),
                    path,
                };
                let (error, values) = get_state_of_site(error, precondition, static_, dynamic, &path);
                let (error, bool) =
                    may_get_free_by_side_effect(parameters, error, static_, precondition, rule_id, rule, &path.path);
                let (error, list) = may_be_modified(parameters, error, rule, &path.path);
                match values {
                    FlatLattice::Val(l) => {
                        if bool || !list.is_empty() {
                            let mut l_side = l;
                            if bool {
                                l_side.insert(0, 0);
                            }
                            // List.rev_append list l_side, sorted, without
                            // consecutive doubles
                            let mut l_all: Vec<CState> = list.iter().rev().copied().collect();
                            l_all.extend(l_side);
                            l_all.sort();
                            l_all.dedup();
                            (error, FlatLattice::Val(l_all))
                        } else {
                            (error, FlatLattice::Val(l))
                        }
                    }
                    FlatLattice::Undefined | FlatLattice::Any => (error, values),
                }
            }
        }
    }
}

/// `get_state_of_site` (the precondition is returned unchanged in OCaml)
pub fn get_state_of_site(
    error: Errors,
    precondition: &Precondition,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    path: &PathInPattern<'_>,
) -> (Errors, FlatLattice<Vec<CState>>) {
    let parameters = analyzer_headers::get_parameter(static_);
    match path.defined_in {
        PathDefinedIn::Lhs(..) | PathDefinedIn::Pattern => {
            (precondition.state_of_sites_in_precondition)(parameters, error, dynamic, &path.path)
        }
        PathDefinedIn::Rhs(rule_id, rule) => {
            post_condition(error, rule_id, rule, precondition, static_, dynamic, &path.path)
        }
    }
}

/// `refine_information_about_state_of_sites_in_precondition precondition f`
/// (`f parameter error dynamic path old_output`)
pub fn refine_information_about_state_of_sites_in_precondition(
    precondition: Precondition,
    f: Rc<
        dyn Fn(
            &Parameters,
            Errors,
            &mut GlobalDynamic,
            &Path,
            FlatLattice<Vec<CState>>,
        ) -> (Errors, FlatLattice<Vec<CState>>),
    >,
) -> Precondition {
    let old = precondition.state_of_sites_in_precondition.clone();
    let new_f: StateOfSitesFn = Rc::new(move |parameter, error, dynamic, path| {
        let (error, old_output) = old(parameter, error, dynamic, path);
        f(parameter, error, dynamic, path, old_output)
    });
    Precondition {
        cache_state_of_sites: PathMap::empty(),
        state_of_sites_in_precondition: new_f,
        ..precondition
    }
}

/// `get_state_of_site_in_pre_post_condition` (on the global static and
/// dynamic information; the precondition is unchanged)
pub fn get_state_of_site_in_pre_post_condition(
    error: Errors,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    agent_id: CAgentId,
    site_type: CSiteName,
    defined_in: PathDefinedIn<'_>,
    precondition: &Precondition,
) -> (Errors, Vec<CState>) {
    let parameter = analyzer_headers::get_parameter(static_);
    let path_in_pattern = Path {
        agent_id,
        relative_address: Vec::new(),
        site: site_type,
    };
    let path = PathInPattern {
        defined_in,
        path: path_in_pattern.clone(),
    };
    let (error, state_list_lattice) = get_state_of_site(error, precondition, static_, dynamic, &path);
    match state_list_lattice {
        FlatLattice::Val(l) => (error, l),
        FlatLattice::Undefined => warn(parameter, error, (FILE, 559), "", Exn::Exit, Vec::new()),
        FlatLattice::Any => {
            let (error, ()) = if get_view_analysis(parameter) {
                warn(parameter, error, (FILE, 563), "", Exn::Exit, ())
            } else {
                (error, ())
            };
            match defined_in {
                PathDefinedIn::Rhs(_, r) | PathDefinedIn::Lhs(_, r) => {
                    let rule = &r.e_rule_c_rule;
                    let (error, agent_type) = last_agent_type(parameter, error, rule, &path_in_pattern);
                    let (error, l) = handler::state_list(
                        parameter,
                        analyzer_headers::get_kappa_handler(static_),
                        error,
                        agent_type,
                        site_type,
                    );
                    if l.is_empty() {
                        warn(parameter, error, (FILE, 580), "", Exn::Exit, Vec::new())
                    } else {
                        (error, l)
                    }
                }
                PathDefinedIn::Pattern => warn(parameter, error, (FILE, 583), "", Exn::Exit, Vec::new()),
            }
        }
    }
}

/// `get_state_of_site_in_precondition` (before applying a rule)
pub fn get_state_of_site_in_precondition(
    error: Errors,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    rule: (CRuleId, &EnrichedRule),
    agent_id: CAgentId,
    site_type: CSiteName,
    precondition: &Precondition,
) -> (Errors, Vec<CState>) {
    get_state_of_site_in_pre_post_condition(
        error,
        static_,
        dynamic,
        agent_id,
        site_type,
        PathDefinedIn::Lhs(rule.0, rule.1),
        precondition,
    )
}

/// `get_state_of_site_in_postcondition`
pub fn get_state_of_site_in_postcondition(
    error: Errors,
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    rule: (CRuleId, &EnrichedRule),
    agent_id: CAgentId,
    site_type: CSiteName,
    precondition: &Precondition,
) -> (Errors, Vec<CState>) {
    get_state_of_site_in_pre_post_condition(
        error,
        static_,
        dynamic,
        agent_id,
        site_type,
        PathDefinedIn::Rhs(rule.0, rule.1),
        precondition,
    )
}

/// `add_rule ?local_trace parameters compiled kappa_handler error rule_id
/// event_list` (the event is consed in front)
pub fn add_rule(
    local_trace: bool,
    parameters: &Parameters,
    compiled: &kappa_kasa::frontend::cckappa_sig::Compil,
    error: Errors,
    rule_id: CRuleId,
    mut event_list: Vec<Event>,
) -> (Errors, Vec<Event>) {
    let error = if local_trace || get_dump_reachability_analysis_wl(parameters) {
        let (error, rule_id_string) = string_of_rule_or_id(parameters, error, compiled, rule_id, 618);
        let tab = "\t\t\t";
        lfprintf!(
            get_logger(parameters),
            "%s%s(%s) should be investigated ",
            get_prefix(parameters),
            tab,
            rule_id_string
        );
        loggers::print_newline(get_logger(parameters));
        error
    } else {
        error
    };
    event_list.insert(0, Event::CheckRule(rule_id));
    (error, event_list)
}

/// `try Handler.string_of_rule parameters error compiled rule_id with _ ->
/// Exception.warn ... (Ckappa_sig.string_of_rule_id rule_id)`
pub fn string_of_rule_or_id(
    parameters: &Parameters,
    error: Errors,
    compiled: &kappa_kasa::frontend::cckappa_sig::Compil,
    rule_id: CRuleId,
    line: i64,
) -> (Errors, String) {
    string_of_rule_or_id_in(FILE, parameters, error, compiled, rule_id, line)
}

/// [`string_of_rule_or_id`] warning from another OCaml file
pub fn string_of_rule_or_id_in(
    file: &'static str,
    parameters: &Parameters,
    error: Errors,
    compiled: &kappa_kasa::frontend::cckappa_sig::Compil,
    rule_id: CRuleId,
    line: i64,
) -> (Errors, String) {
    string_of_rule_or_id_with(file, Default::default(), parameters, error, compiled, rule_id, line)
}

/// `try Handler.string_of_rule ~flags ... with _ -> Exception.warn ... (string_of_rule_id rule_id)`
pub fn string_of_rule_or_id_with(
    file: &'static str,
    flags: handler::InfoFlags,
    parameters: &Parameters,
    error: Errors,
    compiled: &kappa_kasa::frontend::cckappa_sig::Compil,
    rule_id: CRuleId,
    line: i64,
) -> (Errors, String) {
    let e = error.clone();
    match catch(move || handler::string_of_rule(flags, parameters, e, compiled, rule_id)) {
        Ok(r) => r,
        Err(_) => warn(parameters, error, (file, line), "", Exn::Exit, rule_id.to_string()),
    }
}

/// `site_working_list`
pub type SiteWorkingList = <AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif as Storage>::T<()>;

/// `init_sites_working_list`
pub fn init_sites_working_list(parameters: &Parameters, error: Errors) -> (Errors, SiteWorkingList) {
    ok(AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif::create(parameters, error, (0, 0)))
}

/// `clear_sites_working_list`
pub fn clear_sites_working_list(parameters: &Parameters, error: Errors, sites_wl: SiteWorkingList) -> (Errors, SiteWorkingList) {
    ok(AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif::free_all(parameters, error, sites_wl))
}

/// `add_site`
pub fn add_site(
    parameters: &Parameters,
    error: Errors,
    agent: CAgentName,
    site: CSiteName,
    sites_wl: SiteWorkingList,
) -> (Errors, SiteWorkingList) {
    type S = AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif;
    match ok(S::unsafe_get(parameters, error, (agent, site), &sites_wl)) {
        (error, None) => ok(S::set(parameters, error, (agent, site), (), sites_wl)),
        (error, Some(_)) => (error, sites_wl),
    }
}

/// `fold_sites`
pub fn fold_sites<B>(
    p: &Parameters,
    e: Errors,
    f: &mut dyn FnMut(&Parameters, Errors, (CAgentName, CSiteName), (), B) -> (Errors, B),
    acc: &SiteWorkingList,
    init: B,
) -> (Errors, B) {
    ok(AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif::fold(
        p,
        e,
        &mut |p, e, k, v, b| Ok(f(p, e, k, v, b)),
        acc,
        init,
    ))
}

