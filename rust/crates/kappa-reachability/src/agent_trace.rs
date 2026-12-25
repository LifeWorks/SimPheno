//! Port of core/KaSa_rep/reachability_analysis/agent_trace.ml: the
//! projection of the traces on each insightful subset of sites of each
//! agent (local traces, `--compute-local-traces`), and the separating
//! transitions (bridges). Phase 8c, fork T.
//!
//! Uses `Ckappa_sig.Views_intbdu` (the internalized mvbdu library with a
//! global handler, imported at the start and exported at the end).
//! The `with Sys.Break` of the per-view loop is not emulated (a Ctrl-C
//! kills the Rust process).

use crate::analyzer_domain_sig::DeadRulesFn;
use crate::analyzer_headers::{self as ah, GlobalStatic};
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_kasa::frontend::cckappa_sig::{Agent, Compil, EnrichedRule, Interface, Interval, KappaHandler, Mixture, Port};
use kappa_kasa::frontend::ckappa_sig::{
    AgentTypeNearlyInfIntStorageImperatif, AgentTypeQuickNearlyInfIntStorageImperatif, CAgentId, CAgentName, CRuleId,
    CSiteName, CState, ViewsIntbdu, DUMMY_AGENT_NAME, DUMMY_RULE_ID, DUMMY_STATE_INDEX,
};
use kappa_kasa::frontend::handler::{self, InfoFlags};
use kappa_kasa::ok;
use kappa_logging::channel::OutChannel;
use kappa_logging::graph_loggers;
use kappa_logging::graph_loggers_sig::{self as gls, Linestyle, Options, Shape};
use kappa_logging::loggers::{self, Encoding};
use kappa_mvbdu::boolean_mvbdu::Handler as BduHandler;
use kappa_mvbdu::mvbdu_sig::Mvbdu;
use kappa_mvbdu::mvbdu_wrapper::{HconsedAssociationList, HconsedVariablesList};
use kappa_params::exception::{check_point, raise, warn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters as rp;
use kappa_params::remanent_parameters_sig::{GraphFormat, Parameters};
use kappa_params::story_profiling::LogInfo;
use kappa_toolset::graphs::{self, Node, NodeArray, Nodearray};
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::{map, set};

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/agent_trace.ml";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

fn cp(parameters: &Parameters, error: Errors, error2: Errors, line: i64) -> Errors {
    check_point(parameters, error, error2, pos(line), "", Exn::Exit)
}

type IB = ViewsIntbdu;

/// `fst_label`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FstLabel {
    Rule(CRuleId),
    Init(i64),
}

/// `label`
pub type Label = (FstLabel, CAgentId, i64);

/// `int_of_fst_label`
pub fn int_of_fst_label(i: FstLabel) -> i64 {
    match i {
        FstLabel::Rule(r) => r,
        FstLabel::Init(i) => -(i + 1),
    }
}

/// `int_pair_of_label`
pub fn int_pair_of_label((i, j, _): Label) -> (i64, i64) {
    (int_of_fst_label(i), j)
}

type LabelMap<V> = Map<Label, V>;
type SiteSet = Set<CSiteName>;
type SitePairSet = Set<(CSiteName, CSiteName)>;
type IntMap<V> = Map<i64, V>;
type IntSet = Set<i64>;

/// the support of a rule on an agent: `(test, asso_test, modif, asso_modif)`
type Support = (SiteSet, Mvbdu, SiteSet, HconsedAssociationList);

/// `extensional_representation`
#[derive(Clone)]
pub struct TransitionSystem {
    pub title: String,
    pub agent_type: CAgentName,
    pub agent_string: String,
    pub nodes: Vec<Mvbdu>,
    pub edges: Vec<(Mvbdu, Label, Mvbdu)>,
    pub nodes_creation: Vec<(Mvbdu, Label)>,
    pub nodes_degradation: Vec<(Mvbdu, Label)>,
    pub subframe: IntMap<IntSet>,
    pub nodes_in_bdu: IntSet,
}

/// the views computed by the views domain: for each agent type, the
/// mvbdus of its covering classes
pub type Output = <QuickNearlyInfImperatif as Storage>::T<Map<i64, Mvbdu>>;

/// `bridges`: rule id -> pairs of node labels
pub type Bridges = IntMap<Vec<(String, String)>>;

fn cons<T>(x: T, mut v: Vec<T>) -> Vec<T> {
    v.insert(0, x);
    v
}

/// `mvbdu_of_association_list`
fn mvbdu_of_association_list(asso: &[(i64, i64)]) -> Mvbdu {
    let hconsed_list = IB::build_association_list(asso);
    IB::mvbdu_redefine(&IB::mvbdu_true(), &hconsed_list)
}

/// `mvbdu_of_reverse_order_association_list`
fn mvbdu_of_reverse_order_association_list(asso: &[(i64, i64)]) -> Mvbdu {
    let hconsed_list = IB::build_reverse_sorted_association_list(asso);
    IB::mvbdu_redefine(&IB::mvbdu_true(), &hconsed_list)
}

fn empty_transition_system(title: String, agent_string: String, agent_name: CAgentName) -> TransitionSystem {
    TransitionSystem {
        title,
        agent_type: agent_name,
        agent_string,
        nodes: Vec::new(),
        edges: Vec::new(),
        nodes_creation: Vec::new(),
        nodes_degradation: Vec::new(),
        subframe: Map::empty(),
        nodes_in_bdu: Set::empty(),
    }
}

fn hash_of_association_list(list: &[(i64, i64)]) -> i64 {
    IB::hash_of_association_list(&IB::build_association_list(list))
}

fn build_asso_of_mvbdu(parameters: &Parameters, error: Errors, mvbdu: &Mvbdu) -> (Errors, Vec<(i64, i64)>) {
    let list = IB::extensional_of_mvbdu(mvbdu);
    match list.as_slice() {
        [list] => (error, list.clone()),
        _ => warn(parameters, error, pos(107), "", Exn::Exit, Vec::new()),
    }
}

fn hash_of_mvbdu(parameters: &Parameters, error: Errors, mvbdu: &Mvbdu) -> (Errors, i64) {
    let (error, asso) = build_asso_of_mvbdu(parameters, error, mvbdu);
    (error, hash_of_association_list(&asso))
}

fn add_node(parameters: &Parameters, error: Errors, q: Mvbdu, mut ts: TransitionSystem) -> (Errors, TransitionSystem) {
    let (error, hash) = hash_of_mvbdu(parameters, error, &q);
    if ts.nodes_in_bdu.mem(&hash) {
        (error, ts)
    } else {
        ts.nodes.insert(0, q);
        ts.nodes_in_bdu = ts.nodes_in_bdu.add(hash);
        (error, ts)
    }
}

fn add_edge(q: Mvbdu, q2: Mvbdu, label: Label, mut ts: TransitionSystem) -> TransitionSystem {
    ts.edges.insert(0, (q, label, q2));
    ts
}

fn add_creation(
    parameters: &Parameters,
    error: Errors,
    r_id: FstLabel,
    ag_id: CAgentId,
    mvbdu: Mvbdu,
    ts: TransitionSystem,
) -> (Errors, TransitionSystem) {
    let (error, mut ts) = add_node(parameters, error, mvbdu.clone(), ts);
    ts.nodes_creation.insert(0, (mvbdu, (r_id, ag_id, 0)));
    (error, ts)
}

fn string_key_of_asso(list: &[(i64, i64)]) -> String {
    format!("Node_{}", hash_of_association_list(list))
}

fn string_label_of_asso(
    parameters: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    ts: &TransitionSystem,
    list: &[(CSiteName, CState)],
) -> (Errors, String) {
    let mut string = format!("{}(", ts.agent_string);
    let mut error = error;
    for (k, (site_type, state)) in list.iter().enumerate() {
        if k > 0 {
            string.push(',');
        }
        let (error2, site_string) =
            handler::string_of_site(parameters, error.clone(), handler_kappa, Some(*state), false, ts.agent_type, *site_type);
        error = cp(parameters, error, error2, 179);
        string.push_str(&site_string);
    }
    string.push(')');
    (error, string)
}

fn dump_mvbdu(
    logger: &gls::T,
    parameters: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    ts: &TransitionSystem,
    mvbdu: &Mvbdu,
) -> Errors {
    let (error, list) = build_asso_of_mvbdu(parameters, error, mvbdu);
    let key = string_key_of_asso(&list);
    let (error, label) = string_label_of_asso(parameters, error, handler_kappa, ts, &list);
    graph_loggers::print_node(logger, &[Options::Label(label)], &key);
    error
}

type IntervalPort = Port<Interval<CState>>;

/// `bdu_of_view`
fn bdu_of_view(parameters: &Parameters, error: Errors, test: &[(CSiteName, IntervalPort)]) -> (Errors, Mvbdu) {
    let mvbdu_false = IB::mvbdu_false();
    let mvbdu_true = IB::mvbdu_true();
    test.iter().fold((error, mvbdu_true), |(error, mvbdu), (site, state)| {
        let (error, lub) = match state.site_state.min {
            Some(a) => (error, a),
            None => warn(parameters, error, pos(211), "", Exn::Exit, 0),
        };
        let (error, glb) = match state.site_state.max {
            Some(a) => (error, a),
            None => warn(parameters, error, pos(216), "", Exn::Exit, 0),
        };
        let mut m = mvbdu_false.clone();
        let mut k = lub;
        while k <= glb {
            let m2 = mvbdu_of_association_list(&[(*site, k)]);
            m = IB::mvbdu_or(&m, &m2);
            k += 1;
        }
        (error, IB::mvbdu_and(&mvbdu, &m))
    })
}

/// `asso_of_view_in_list`
fn asso_of_view_in_list(
    parameters: &Parameters,
    error: Errors,
    view: &[(CSiteName, IntervalPort)],
) -> (Errors, HconsedAssociationList) {
    let (error, list) = view.iter().fold((error, Vec::new()), |(error, list), (site, state)| {
        let (error, lub) = match state.site_state.min {
            Some(a) => (error, a),
            None => warn(parameters, error, pos(240), "", Exn::Exit, 0),
        };
        let (error, glb) = match state.site_state.max {
            Some(a) => (error, a),
            None => warn(parameters, error, pos(247), "", Exn::Exit, 0),
        };
        if lub == glb {
            (error, cons((*site, lub), list))
        } else {
            warn(parameters, error, pos(253), "", Exn::Exit, list)
        }
    });
    (error, IB::build_association_list(&list))
}

/// `asso_of_view_in_map`
fn asso_of_view_in_map(
    parameters: &Parameters,
    error: Errors,
    m: &Interface<Interval<CState>>,
) -> (Errors, HconsedAssociationList) {
    let list = m.fold(Vec::new(), &mut |site, state, list| cons((*site, state.clone()), list));
    asso_of_view_in_list(parameters, error, &list)
}

/// `restrict_asso`
fn restrict_asso(asso: &HconsedAssociationList, s: &SiteSet) -> HconsedAssociationList {
    let asso = IB::extensional_of_association_list(asso);
    let asso: Vec<(i64, i64)> = asso.iter().filter(|(a, _)| s.mem(a)).copied().collect();
    IB::build_association_list(&asso)
}

/// `compute_full_support_output`
#[allow(dead_code)]
enum FullSupport {
    Mod(CAgentName, SiteSet, Mvbdu, SiteSet, HconsedAssociationList),
    Creation(CAgentName, SiteSet, HconsedAssociationList),
    Degradation(CAgentName, SiteSet, Mvbdu),
    Nil,
}

type Parsed = (SiteSet, Vec<(CSiteName, IntervalPort)>);

/// `compute_full_support`
fn compute_full_support(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    ag_id: CAgentId,
    rule: &EnrichedRule,
) -> (Errors, FullSupport) {
    let test = &rule.e_rule_c_rule.rule_lhs;
    let diff = &rule.e_rule_c_rule.diff_direct;
    let (error2, agent) = ok(QuickNearlyInfImperatif::get(parameters, error.clone(), ag_id, &test.views));
    let error = cp(parameters, error, error2, 292);
    let view = match agent {
        None | Some(Agent::Ghost) | Some(Agent::DeadAgent(..)) | Some(Agent::UnknownAgent(..)) => None,
        Some(Agent::Agent(ag)) => Some((ag.agent_name, ag.agent_interface)),
    };
    let parse = |error: Errors, v: Option<(CAgentName, Interface<Interval<CState>>)>| -> (Errors, Option<CAgentName>, Option<Parsed>) {
        match v {
            Some((agent_name, interface)) => {
                let (error, list, list2) = interface.fold(
                    (error, SiteSet::empty(), Vec::new()),
                    &mut |site, state, (error, list, list2)| {
                        let (error, b_counter) = handler::is_counter(parameters, error, handler, agent_name, *site);
                        if !b_counter {
                            let (error2, list) = set::add(parameters, error.clone(), *site, &list);
                            let error = cp(parameters, error, error2, 317);
                            (error, list, cons((*site, state.clone()), list2))
                        } else {
                            (error, list, list2)
                        }
                    },
                );
                (error, Some(agent_name), Some((list, list2)))
            }
            None => (error, None, None),
        }
    };
    let (error2, agent) = ok(QuickNearlyInfImperatif::unsafe_get(parameters, error.clone(), ag_id, diff));
    let error = check_point(parameters, error, error2, pos(334), &ag_id.to_string(), Exn::Exit);
    let (error, name1, test_opt) = parse(error, view);
    let (error, name2, diff) = parse(error, agent.map(|a| (a.agent_name, a.agent_interface)));
    let (error, name) = match (name1, name2) {
        (Some(a), Some(a2)) if a == a2 => (error, a),
        (Some(a), None) | (None, Some(a)) => (error, a),
        _ => warn(parameters, error, pos(343), "", Exn::Exit, DUMMY_AGENT_NAME),
    };
    match diff {
        None => match test_opt {
            None => warn(parameters, error, pos(348), "", Exn::Exit, FullSupport::Nil),
            Some((list, list2)) => {
                let (error, list2) = bdu_of_view(parameters, error, &list2);
                (error, FullSupport::Degradation(name, list, list2))
            }
        },
        Some((list3, list4)) => {
            let (error, list4) = asso_of_view_in_list(parameters, error, &list4);
            match test_opt {
                None => (error, FullSupport::Creation(name, list3, list4)),
                Some((list, list2)) => {
                    let (error, list2) = bdu_of_view(parameters, error, &list2);
                    (error, FullSupport::Mod(name, list, list2, list3, list4))
                }
            }
        }
    }
}

/// `empty_hs`
fn empty_hs(parameters: &Parameters, error: Errors, hand_side: &Mixture) -> (Errors, bool) {
    ok(QuickNearlyInfImperatif::fold(
        parameters,
        error,
        &mut |_, error, _, agent: Agent, b| match agent {
            Agent::Ghost => Ok((error, b)),
            _ => Ok((error, false)),
        },
        &hand_side.views,
        true,
    ))
}

/// `empty_rule`
fn empty_rule(parameters: &Parameters, error: Errors, rule: &EnrichedRule) -> (Errors, bool) {
    let (error, b) = empty_hs(parameters, error, &rule.e_rule_c_rule.rule_lhs);
    if b {
        empty_hs(parameters, error, &rule.e_rule_c_rule.rule_rhs)
    } else {
        (error, b)
    }
}

type CreationMap = Map<CAgentName, Vec<((FstLabel, CAgentId), HconsedAssociationList)>>;
type DegradationMap = Map<CAgentName, LabelMap<Mvbdu>>;
type SupportMap = Map<CAgentName, LabelMap<Support>>;

/// `build_support`
fn build_support(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rules: &<NearlyInfImperatif as Storage>::T<EnrichedRule>,
    dead_rules: &DeadRulesFn,
) -> (Errors, (SupportMap, CreationMap, DegradationMap)) {
    ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, r_id, rule: EnrichedRule, (m, creation, degradation)| {
            let (error, b) = dead_rules(parameters, error, r_id);
            let (error, b2) = empty_rule(parameters, error, &rule);
            if b || b2 {
                return Ok((error, (m, creation, degradation)));
            }
            QuickNearlyInfImperatif::fold(
                parameters,
                error,
                &mut |parameters, error, ag_id, _agent: Agent, (m, creation, degradation): (SupportMap, CreationMap, DegradationMap)| {
                    let label = (FstLabel::Rule(r_id), ag_id, 0);
                    Ok(match compute_full_support(parameters, error, handler, ag_id, &rule) {
                        (error, FullSupport::Nil) => (error, (m, creation, degradation)),
                        (error, FullSupport::Creation(agent_name, _, asso)) => {
                            let (error2, old_list) =
                                map::find_default_without_logs(parameters, error.clone(), Vec::new(), &agent_name, &creation);
                            let error = cp(parameters, error, error2, 402);
                            let (error, creation) = map::add_or_overwrite(
                                parameters,
                                error,
                                agent_name,
                                cons(((FstLabel::Rule(r_id), ag_id), asso), old_list),
                                &creation,
                            );
                            (error, (m, creation, degradation))
                        }
                        (error, FullSupport::Degradation(agent_name, _, mvbdu)) => {
                            let (error2, old_map) =
                                map::find_default_without_logs(parameters, error.clone(), Map::empty(), &agent_name, &degradation);
                            let error = cp(parameters, error, error2, 418);
                            let (error2, new_map) = map::add(parameters, error.clone(), label, mvbdu, &old_map);
                            let error = cp(parameters, error, error2, 426);
                            let (error, degradation) = map::add_or_overwrite(parameters, error, agent_name, new_map, &degradation);
                            (error, (m, creation, degradation))
                        }
                        (error, FullSupport::Mod(agent_name, set_test, asso_test, set_mod, asso_mod)) => {
                            let (error2, old_map) =
                                map::find_default_without_logs(parameters, error.clone(), Map::empty(), &agent_name, &m);
                            let error = cp(parameters, error, error2, 440);
                            let (error2, new_map) =
                                map::add(parameters, error.clone(), label, (set_test, asso_test, set_mod, asso_mod), &old_map);
                            let error = cp(parameters, error, error2, 449);
                            let (error, m) = map::add_or_overwrite(parameters, error, agent_name, new_map, &m);
                            (error, (m, creation, degradation))
                        }
                    })
                },
                &rule.e_rule_c_rule.rule_lhs.views,
                (m, creation, degradation),
            )
        },
        rules,
        (Map::empty(), Map::empty(), Map::empty()),
    ))
}

type PwList = Vec<Vec<(CSiteName, CState)>>;

/// `pw`
fn pw<X>(parameters: &Parameters, error: Errors, list: &[(X, (CSiteName, CState))]) -> (Errors, PwList) {
    let (error, m) = list.iter().fold((error, Map::<CSiteName, Vec<CState>>::empty()), |(error, acc), (_, (a, b))| {
        let (error, old) = map::find_default_without_logs(parameters, error, Vec::new(), a, &acc);
        map::add_or_overwrite(parameters, error, *a, cons(*b, old), &acc)
    });
    let result = m.fold(vec![Vec::new()], &mut |a, l, acc: PwList| {
        let orig = acc.clone();
        let mut acc = acc;
        for list in &orig {
            for b in l {
                acc.insert(0, cons((*a, *b), list.clone()));
            }
        }
        acc
    });
    (error, result)
}

type Smashed = <NearlyInfImperatif as Storage>::T<Set<CRuleId>>;

/// `smash_side_effect`
fn smash_side_effect(parameters: &Parameters, error: Errors, static_: &GlobalStatic, dead_rules: &DeadRulesFn) -> (Errors, Smashed) {
    let (error, init) = ok(AgentTypeNearlyInfIntStorageImperatif::create(parameters, error, 0));
    ah::get_potential_side_effects(static_).fold((error, init), &mut |(agent_name, rule_id), _, (error, m)| {
        let (error, b) = dead_rules(parameters, error, *rule_id);
        if b {
            return (error, m);
        }
        let (error, old_asso) = match ok(AgentTypeNearlyInfIntStorageImperatif::unsafe_get(parameters, error, *agent_name, &m)) {
            (error, None) => (error, Set::empty()),
            (error, Some(s)) => (error, s),
        };
        let (error, new_asso) = set::add(parameters, error, *rule_id, &old_asso);
        ok(AgentTypeNearlyInfIntStorageImperatif::set(parameters, error, *agent_name, new_asso, m))
    })
}

type SideEffectStorage = <NearlyInfImperatif as Storage>::T<PwList>;

/// `build_side_effect`
fn build_side_effect(
    parameters: &Parameters,
    error: Errors,
    static_: &GlobalStatic,
    agent_name: CAgentName,
    site_set: &SiteSet,
    smashed_map: &Smashed,
) -> (Errors, SideEffectStorage) {
    let (error, init) = ok(NearlyInfImperatif::create(parameters, error, 0));
    let (error, ruleset) = match ok(AgentTypeNearlyInfIntStorageImperatif::unsafe_get(parameters, error, agent_name, smashed_map)) {
        (error, None) => (error, Set::empty()),
        (error, Some(s)) => (error, s),
    };
    let potential = ah::get_potential_side_effects(static_);
    ruleset.fold(
        |r_id, (error, m)| {
            let (error2, list) =
                map::find_default_without_logs(parameters, error.clone(), Vec::new(), &(agent_name, *r_id), potential);
            let error = cp(parameters, error, error2, 530);
            let list: Vec<_> = list.into_iter().filter(|(_, (a, _))| site_set.mem(a)).collect();
            let (error, list) = pw(parameters, error, &list);
            ok(NearlyInfImperatif::set(parameters, error, *r_id, list, m))
        },
        (error, init),
    )
}

/// `commute`
fn commute(parameters: &Parameters, error: Errors, label1: &Label, label2: &Label, support: &LabelMap<Support>) -> (Errors, bool) {
    let (error, opt1) = map::find_option(parameters, error, label1, support);
    let (error, opt2) = map::find_option(parameters, error, label2, support);
    match (opt1, opt2) {
        (None, _) | (_, None) => (error, true),
        (Some((test1, _, act1, _)), Some((test2, _, act2, _))) => {
            let (error, inter1) = set::inter(parameters, error, &test1, &act2);
            if inter1.is_empty() {
                let (error, inter2) = set::inter(parameters, error, &test2, &act1);
                (error, inter2.is_empty())
            } else {
                (error, false)
            }
        }
    }
}

/// `cannot_be_concurrent`
fn cannot_be_concurrent(mvbdu: &Mvbdu, mvbdu1: &Mvbdu, mvbdu2: &Mvbdu) -> bool {
    let mvbdu_and = IB::mvbdu_and(mvbdu1, mvbdu2);
    let mvbdu = IB::mvbdu_and(&mvbdu_and, mvbdu);
    IB::equal(&IB::mvbdu_false(), &mvbdu)
}

type Concurrent = LabelMap<(SiteSet, HconsedVariablesList)>;

/// `concurrent_sites` (the first definition)
fn concurrent_sites_aux(parameters: &Parameters, error: Errors, mvbdu: &Mvbdu, support: &LabelMap<Support>) -> (Errors, Concurrent) {
    support.fold((error, Map::empty()), &mut |label, (_test, asso, _act, _), (error, map2)| {
        let (error, sites_in_conflict) = support.fold((error, SiteSet::empty()), &mut |label2, (_, asso2, act, _), (error, accu)| {
            let (error, is_commute) = commute(parameters, error, label, label2, support);
            if is_commute {
                if cannot_be_concurrent(mvbdu, asso, asso2) {
                    (error, accu)
                } else {
                    set::union(parameters, error, &accu, act)
                }
            } else {
                (error, accu)
            }
        });
        let ext_list = set::elements(&sites_in_conflict);
        let hconsed = IB::build_variables_list(&ext_list);
        let (error2, map2) = map::add(parameters, error.clone(), *label, (sites_in_conflict, hconsed), &map2);
        let error = cp(parameters, error, error2, 588);
        (error, map2)
    })
}

/// `trivial_concurrent_sites`
fn trivial_concurrent_sites(error: Errors, support: &LabelMap<Support>) -> (Errors, Concurrent) {
    let hconsed = IB::build_variables_list(&[]);
    (error, support.map(&mut |_| (SiteSet::empty(), hconsed.clone())))
}

/// `compute_var_set`
fn compute_var_set(ts: &TransitionSystem) -> (IntMap<HconsedVariablesList>, IntMap<Vec<Mvbdu>>) {
    ts.nodes.iter().fold((Map::empty(), Map::empty()), |(map_interface, map_domain), mvbdu| {
        let varlist = IB::variables_list_of_mvbdu(mvbdu);
        let hash = IB::hash_of_variables_list(&varlist);
        let map_interface = map_interface.add(hash, varlist);
        let old_list = map_domain.find_default(Vec::new(), &hash);
        let map_domain = map_domain.add(hash, cons(mvbdu.clone(), old_list));
        (map_interface, map_domain)
    })
}

/// `distrib_list` (the debugging version, which prints on stdout)
fn distrib_list(list1: &[CSiteName], list2: &[CSiteName]) -> (Vec<CSiteName>, Vec<CSiteName>, Vec<CSiteName>) {
    let mut l12 = Vec::new();
    let mut l1wo2 = Vec::new();
    let mut l2wo1 = Vec::new();
    let (mut i, mut j) = (0, 0);
    loop {
        if i >= list1.len() {
            l2wo1.extend_from_slice(&list2[j..]);
            break;
        }
        if j >= list2.len() {
            l1wo2.extend_from_slice(&list1[i..]);
            break;
        }
        let (h, h2) = (list1[i], list2[j]);
        if h == h2 {
            l12.push(h);
            i += 1;
            j += 1;
        } else if h < h2 {
            l1wo2.push(h);
            i += 1;
        } else {
            l2wo1.push(h2);
            j += 1;
        }
    }
    let out = OutChannel::stdout();
    let f = |list: &[CSiteName]| {
        for s in list {
            out.output_string(format!("{s};"));
        }
        out.output_string("\n");
    };
    out.output_string("DISTRIB\n");
    f(list1);
    f(list2);
    f(&l12);
    f(&l1wo2);
    f(&l2wo1);
    out.output_string("\n");
    (l12, l1wo2, l2wo1)
}

type Proof = Vec<(i64, HconsedVariablesList)>;

/// `powerset`
fn powerset(map_interface: &IntMap<HconsedVariablesList>) -> IntMap<Vec<Proof>> {
    let list: Vec<(i64, HconsedVariablesList)> =
        map_interface.fold(Vec::new(), &mut |hash, hconsed, list| cons((*hash, hconsed.clone()), list));
    let mut list = list;
    list.sort_by(|(_, b), (_, d)| IB::nbr_variables(d).cmp(&IB::nbr_variables(b)));
    let hconsed = IB::build_variables_list(&[]);
    let hash = IB::hash_of_variables_list(&hconsed);
    let mut already_built: Vec<(i64, HconsedVariablesList, Proof)> = vec![(hash, hconsed, Vec::new())];
    for (hash, hconsed) in &list {
        let mut out = Vec::new();
        for (hash2, hconsed2, proof) in already_built {
            let hconsed3 = IB::merge_variables_lists(hconsed, &hconsed2);
            let hash3 = IB::hash_of_variables_list(&hconsed3);
            if hash2 != hash3 {
                let p = cons((*hash, hconsed.clone()), proof.clone());
                out.insert(0, (hash2, hconsed2, proof));
                out.insert(0, (hash3, hconsed3, p));
            } else {
                out.insert(0, (hash2, hconsed2, proof));
            }
        }
        already_built = out;
    }
    let extended_map = already_built.into_iter().fold(Map::<i64, Vec<Proof>>::empty(), |extended_map, (hash, _, proof)| {
        let old_list = extended_map.find_default(Vec::new(), &hash);
        let new_list = if proof.len() <= 1 { old_list } else { cons(proof, old_list) };
        extended_map.add(hash, new_list)
    });
    extended_map.fold(Map::empty(), &mut |hash, list, m: IntMap<Vec<Proof>>| {
        let list: Vec<Proof> = list.iter().filter(|l| !l.iter().any(|(a, _)| a == hash)).cloned().collect();
        if list.len() <= 1 {
            m
        } else {
            m.add(*hash, list)
        }
    })
}

/// `add_singular`
fn add_singular(parameters: &Parameters, error: Errors, ts: TransitionSystem) -> (Errors, TransitionSystem) {
    let (map1, map2) = compute_var_set(&ts);
    let ambiguous_node = powerset(&map1);
    let gen = |proof: &Proof| {
        proof.iter().fold(IB::mvbdu_true(), |mvbdu, (hashvarlist, _)| {
            let m2 = map2
                .find_default(Vec::new(), hashvarlist)
                .iter()
                .fold(IB::mvbdu_false(), |m, m3| IB::mvbdu_or(&m, m3));
            IB::mvbdu_and(&m2, &mvbdu)
        })
    };
    let micro = rp::get_add_singular_microstates(parameters) || rp::get_compute_separating_transitions(parameters);
    let macro_ = rp::get_add_singular_macrostates(parameters) || rp::get_compute_separating_transitions(parameters);
    ambiguous_node.fold((error, ts), &mut |_, proof_list, (error, ts)| {
        let mut acc = (error, ts);
        for (k, proof) in proof_list.iter().enumerate() {
            for proof2 in &proof_list[k + 1..] {
                let mvbdu = IB::mvbdu_and(&gen(proof), &gen(proof2));
                let (mut error, mut ts) = acc;
                if micro {
                    for asso in IB::extensional_of_mvbdu(&mvbdu).iter() {
                        let r = add_node(parameters, error, IB::mvbdu_of_association_list(asso), ts);
                        error = r.0;
                        ts = r.1;
                    }
                }
                if macro_ {
                    for (_, hconsed) in proof2 {
                        let length = IB::nbr_variables(hconsed);
                        let list_var = IB::extensional_of_variables_list(hconsed);
                        for (_, hconsed2) in proof {
                            let length2 = IB::nbr_variables(hconsed2);
                            let hconsed3 = IB::merge_variables_lists(hconsed, hconsed2);
                            let length3 = IB::nbr_variables(&hconsed3);
                            if length2 == length3 || length == length3 {
                                continue;
                            }
                            let list_var2 = IB::extensional_of_variables_list(hconsed2);
                            let (lista, listb, listc) = distrib_list(&list_var, &list_var2);
                            for list_var in [lista, listb, listc] {
                                let hconsed = IB::build_variables_list(&list_var);
                                let restricted_mvbdu = IB::mvbdu_project_keep_only(&mvbdu, &hconsed);
                                for asso in IB::extensional_of_mvbdu(&restricted_mvbdu).iter() {
                                    let r = add_node(parameters, error, IB::mvbdu_of_association_list(asso), ts);
                                    error = r.0;
                                    ts = r.1;
                                }
                            }
                        }
                    }
                }
                acc = (error, ts);
            }
        }
        acc
    })
}

/// `merge_neighbour`
fn merge_neighbour(parameters: &Parameters, error: Errors, concurrent_sites: &Concurrent) -> (Errors, Concurrent) {
    concurrent_sites.fold((error, concurrent_sites.clone()), &mut |label, (sites_in_conflict, _), (error, m)| {
        let (error, s, _list) = concurrent_sites.fold(
            (error, SitePairSet::empty(), Vec::<Label>::new()),
            &mut |label2, (sites_in_conflict2, _), (error, s, list)| {
                let (error, diff1) = set::minus(parameters, error, sites_in_conflict, sites_in_conflict2);
                let (error, diff2) = set::minus(parameters, error, sites_in_conflict2, sites_in_conflict);
                if set::cardinal(&diff1) == 1 && set::cardinal(&diff2) == 1 {
                    match (diff1.min_elt(), diff2.min_elt()) {
                        (Some(a1), Some(a2)) => {
                            let (error, s) = set::add_when_not_in(parameters, error, (*a1, *a2), &s);
                            (error, s, cons(*label2, list))
                        }
                        _ => {
                            let (error, s) = warn(parameters, error, pos(854), "", Exn::Exit, s);
                            (error, s, list)
                        }
                    }
                } else {
                    (error, s, list)
                }
            },
        );
        if set::cardinal(&s) == 1 {
            match s.min_elt() {
                None => warn(parameters, error, pos(864), "", Exn::Exit, m),
                Some((a1, _a2)) => {
                    let (error, sites_in_conflict) = set::remove(parameters, error, a1, sites_in_conflict);
                    let ext_list = set::elements(&sites_in_conflict);
                    let hconsed = IB::build_variables_list(&ext_list);
                    map::overwrite(parameters, error, *label, (sites_in_conflict, hconsed), &m)
                }
            }
        } else {
            (error, m)
        }
    })
}

/// `concurrent_sites` (the second definition)
fn concurrent_sites(parameters: &Parameters, error: Errors, mvbdu: &Mvbdu, support: &LabelMap<Support>) -> (Errors, Concurrent) {
    if rp::get_use_macrotransitions_in_local_traces(parameters) {
        let (error, concurrent) = concurrent_sites_aux(parameters, error, mvbdu, support);
        if rp::get_ignore_local_losanges(parameters) {
            merge_neighbour(parameters, error, &concurrent)
        } else {
            (error, concurrent)
        }
    } else {
        trivial_concurrent_sites(error, support)
    }
}

fn addsub(small: i64, big: i64, mut ts: TransitionSystem) -> TransitionSystem {
    let old_set = ts.subframe.find_default(Set::empty(), &small);
    ts.subframe = ts.subframe.add(small, old_set.add(big));
    ts
}

/// `add_whether_subframe`
fn add_whether_subframe(parameters: &Parameters, error: Errors, m1: &Mvbdu, m2: &Mvbdu, ts: TransitionSystem) -> (Errors, TransitionSystem) {
    if IB::equal(m1, m2) {
        return (error, ts);
    }
    let mvbdu_lub = IB::mvbdu_or(m1, m2);
    if IB::equal(&mvbdu_lub, m2) {
        let (error, hash1) = hash_of_mvbdu(parameters, error, m1);
        let (error, hash2) = hash_of_mvbdu(parameters, error, m2);
        (error, addsub(hash1, hash2, ts))
    } else {
        (error, ts)
    }
}

/// `check_all_subframes`
fn check_all_subframes(parameters: &Parameters, error: Errors, ts: TransitionSystem) -> (Errors, TransitionSystem) {
    let nodes = ts.nodes.clone();
    let mut acc = (error, ts);
    for m1 in &nodes {
        for m2 in &nodes {
            let (error, ts) = acc;
            acc = add_whether_subframe(parameters, error, m1, m2, ts);
        }
    }
    acc
}

/// `reduce_subframes`
fn reduce_subframes(mut ts: TransitionSystem) -> TransitionSystem {
    let subframe = ts.subframe.clone();
    ts.subframe = subframe.map(&mut |s: &IntSet| {
        s.filter(&mut |i| set::for_all(&mut |j| !subframe.find_default(Set::empty(), j).mem(i), s))
    });
    ts
}

fn rule_name_flags() -> InfoFlags {
    InfoFlags {
        with_rule: false,
        with_rule_name: true,
        with_rule_id: true,
        with_loc: false,
        with_ast: false,
    }
}

fn rule_name_of_label(parameters: &Parameters, error: Errors, compil: &Compil, label: &Label) -> (Errors, String) {
    if rp::get_show_rule_names_in_local_traces(parameters) {
        match label.0 {
            FstLabel::Rule(r) => handler::string_of_rule(rule_name_flags(), parameters, error, compil, r),
            FstLabel::Init(_) => (error, String::new()),
        }
    } else {
        (error, String::new())
    }
}

/// `print logger parameters compil handler_kappa handler error transition_system`
pub fn print(
    logger: &gls::T,
    parameters: &Parameters,
    compil: &Compil,
    handler_kappa: &KappaHandler,
    error: Errors,
    ts: &TransitionSystem,
) -> Errors {
    graph_loggers::print_graph_preamble(logger, None, &[], &[], &ts.title);
    let invisible = || vec![Options::Width(0), Options::Height(0), Options::Shape(Shape::Invisible), Options::Label(String::new())];
    let mut error = error;
    for (mvbdu, _) in &ts.nodes_creation {
        let (e, key) = hash_of_mvbdu(parameters, error, mvbdu);
        error = e;
        graph_loggers::print_node(logger, &invisible(), &format!("Init_{key}"));
    }
    for (mvbdu, _) in &ts.nodes_degradation {
        let (e, key) = hash_of_mvbdu(parameters, error, mvbdu);
        error = e;
        graph_loggers::print_node(logger, &invisible(), &format!("Final_{key}"));
    }
    for mvbdu in &ts.nodes {
        error = dump_mvbdu(logger, parameters, error, handler_kappa, ts, mvbdu);
    }
    for (q, label, q2) in &ts.edges {
        let (e, key) = hash_of_mvbdu(parameters, error, q);
        let (e, key2) = hash_of_mvbdu(parameters, e, q2);
        let (e, rule_name) = rule_name_of_label(parameters, e, compil, label);
        error = e;
        graph_loggers::print_edge(logger, &[Options::Label(rule_name)], "", &format!("Node_{key}"), &format!("Node_{key2}"));
    }
    for (q, label) in &ts.nodes_creation {
        let (e, key) = hash_of_mvbdu(parameters, error, q);
        let (e, rule_name) = rule_name_of_label(parameters, e, compil, label);
        error = e;
        graph_loggers::print_edge(logger, &[Options::Label(rule_name)], "", &format!("Init_{key}"), &format!("Node_{key}"));
    }
    for (q, label) in &ts.nodes_degradation {
        let (e, key) = hash_of_mvbdu(parameters, error, q);
        let (e, rule_name) = rule_name_of_label(parameters, e, compil, label);
        error = e;
        graph_loggers::print_edge(logger, &[Options::Label(rule_name)], "", &format!("Node_{key}"), &format!("Final_{key}"));
    }
    ts.subframe.iter(&mut |key, l| {
        if !l.is_empty() {
            let k = format!("Node_{key}");
            let mut list = l.fold(|i, list: Vec<String>| cons(format!("Node_{i}"), list), Vec::new());
            list.reverse();
            graph_loggers::print_one_to_n_relation(logger, &[], Linestyle::Dotted, Linestyle::Dashed, &k, &list);
        }
    });
    graph_loggers::print_graph_foot(logger);
    error
}

/// `add_bridge (a, b, c) set`
fn add_bridge((a, b, c): (String, CRuleId, String), s: Bridges) -> Bridges {
    let old = s.find_default(Vec::new(), &b);
    s.add(b, cons((a, c), old))
}

/// the result of `agent_trace`: `(error, log_info, handler, bridges,
/// transition_system_length)`
pub type AgentTraceResult = (Errors, LogInfo, BduHandler, Option<Bridges>, Option<Vec<i64>>);

/// `agent_trace parameters log_info error dead_rules handler static
/// handler_kappa compil output`
#[allow(clippy::too_many_arguments)]
pub fn agent_trace(
    parameters: &Parameters,
    log_info: LogInfo,
    error: Errors,
    dead_rules: &DeadRulesFn,
    handler: BduHandler,
    static_: &GlobalStatic,
    handler_kappa: &KappaHandler,
    compil: &Compil,
    output: &Output,
) -> AgentTraceResult {
    let mut transition_system_length: Vec<i64> = Vec::new();
    let mut bridges: Bridges = Map::empty();
    let (error, low) = ok(Nodearray::create::<i64>(parameters, error, 1));
    let (error, pre) = ok(Nodearray::create::<i64>(parameters, error, 1));
    let (error, on_stack) = ok(Nodearray::create::<bool>(parameters, error, 1));
    let (error, scc) = ok(Nodearray::create::<i64>(parameters, error, 1));
    let (mut low, mut pre, mut on_stack, mut scc): (NodeArray<i64>, NodeArray<i64>, NodeArray<bool>, NodeArray<i64>) =
        (low, pre, on_stack, scc);
    IB::import_handler(handler.clone());
    let rules = &compil.rules;
    let init = &compil.init;
    let (error, side_effects) = smash_side_effect(parameters, error, static_, dead_rules);
    let (error, (support, creation, degradation)) = build_support(parameters, error, handler_kappa, rules, dead_rules);
    let (error, init) = ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, i_id, init: kappa_kasa::frontend::cckappa_sig::EnrichedInit, init_map: CreationMap| {
            let mixture = &init.e_init_c_mixture;
            QuickNearlyInfImperatif::fold(
                parameters,
                error,
                &mut |parameters, error, ag_id, view: Agent, init_map: CreationMap| {
                    Ok(match view {
                        Agent::Agent(agent) => {
                            let (error2, old_list) =
                                map::find_default_without_logs(parameters, error.clone(), Vec::new(), &agent.agent_name, &init_map);
                            let error = cp(parameters, error, error2, 1120);
                            let (error, asso) = asso_of_view_in_map(parameters, error, &agent.agent_interface);
                            map::add_or_overwrite(
                                parameters,
                                error,
                                agent.agent_name,
                                cons(((FstLabel::Init(i_id), ag_id), asso), old_list),
                                &init_map,
                            )
                        }
                        _ => warn(parameters, error, pos(1135), "", Exn::Exit, init_map),
                    })
                },
                &mixture.views,
                init_map,
            )
        },
        init,
        creation,
    ));
    let empty = IB::build_variables_list(&[]);
    let (error, ()) = ok(AgentTypeQuickNearlyInfIntStorageImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, agent_type, m: Map<i64, Mvbdu>, ()| {
            let (error, support) = map::find_default_without_logs(parameters, error, Map::empty(), &agent_type, &support);
            let (error, degradation) = map::find_default_without_logs(parameters, error, Map::empty(), &agent_type, &degradation);
            // `try ... with _`: a missing agent raises nothing in the Rust
            // handler (it warns at handler.ml's position instead)
            let (error2, agent_string) = handler::string_of_agent(parameters, error.clone(), handler_kappa, agent_type);
            let error = cp(parameters, error, error2, 1160);
            let error = m.fold(error, &mut |_, mvbdu, error| {
                let sites = IB::variables_list_of_mvbdu(mvbdu);
                let ext_list = IB::extensional_of_variables_list(&sites);
                let def_list: Vec<(i64, i64)> = ext_list.iter().rev().map(|i| (*i, 0)).collect();
                let mvbdu_default_value = mvbdu_of_reverse_order_association_list(&def_list);
                let (error2, site_set) = ext_list
                    .iter()
                    .fold((error.clone(), SiteSet::empty()), |(error, s), site| set::add(parameters, error, *site, &s));
                let error = cp(parameters, error, error2, 1196);
                let (error, potential_side_effect) =
                    build_side_effect(parameters, error, static_, agent_type, &site_set, &side_effects);
                let (error, support) = support.fold(
                    (error, Map::empty()),
                    &mut |label, (test, asso_test, modif, asso_modif), (error, m2): (Errors, LabelMap<Support>)| {
                        let (error, test) = set::inter(parameters, error, test, &site_set);
                        let asso_test = IB::mvbdu_project_keep_only(asso_test, &sites);
                        let (error, modif) = set::inter(parameters, error, modif, &site_set);
                        if modif.is_empty() {
                            return (error, m2);
                        }
                        let asso_modif = restrict_asso(asso_modif, &site_set);
                        let (error2, m2) = map::add(parameters, error.clone(), *label, (test, asso_test, modif, asso_modif), &m2);
                        let error = cp(parameters, error, error2, 1238);
                        (error, m2)
                    },
                );
                let (error, support) = ok(NearlyInfImperatif::fold(
                    parameters,
                    error,
                    &mut |parameters, error, r_id, list: PwList, support: LabelMap<Support>| {
                        let mut acc = (error, support);
                        for (id, list) in list.iter().enumerate() {
                            let (error, support) = acc;
                            let (error2, test) = list
                                .iter()
                                .fold((error.clone(), SiteSet::empty()), |(error, s), (a, _)| set::add(parameters, error, *a, &s));
                            let error = cp(parameters, error, error2, 1259);
                            let modif = test.clone();
                            let asso_test = IB::build_association_list(list);
                            let asso_test = IB::mvbdu_redefine(&IB::mvbdu_true(), &asso_test);
                            let asso_modif: Vec<(i64, i64)> = list.iter().map(|(a, _)| (*a, DUMMY_STATE_INDEX)).collect();
                            let asso_modif = IB::build_association_list(&asso_modif);
                            let label = (FstLabel::Rule(r_id), -1, id as i64);
                            let (error2, support) =
                                map::add(parameters, error.clone(), label, (test, asso_test, modif, asso_modif), &support);
                            let error = cp(parameters, error, error2, 1289);
                            acc = (error, support);
                        }
                        Ok(acc)
                    },
                    &potential_side_effect,
                    support,
                ));
                let (error, concurrent) = concurrent_sites(parameters, error, mvbdu, &support);
                let (error, concurrent) = merge_neighbour(parameters, error, &concurrent);
                let (error, file_name) = ext_list.iter().fold(
                    (
                        error,
                        format!(
                            "{}{}{}",
                            rp::get_local_trace_directory(parameters),
                            rp::get_local_trace_prefix(parameters),
                            agent_string
                        ),
                    ),
                    |(error, string), site| {
                        let (error, site_string) =
                            handler::string_of_site_in_file_name(parameters, error, handler_kappa, agent_type, *site);
                        (error, format!("{string}.{site_string}"))
                    },
                );
                let ts = empty_transition_system(file_name.clone(), agent_string.clone(), agent_type);
                let fic = if rp::get_compute_local_traces(parameters) {
                    match rp::open_out(&file_name, rp::ext_format(rp::get_local_trace_format(parameters))) {
                        Ok(c) => Some(c),
                        Err(e) => raise(e),
                    }
                } else {
                    None
                };
                let (error2, init_list) = map::find_default_without_logs(parameters, error.clone(), Vec::new(), &agent_type, &init);
                let error = cp(parameters, error, error2, 1340);
                // initial/creation states
                let (error, ts) = init_list.iter().fold((error, ts), |(error, ts), ((i_id, ag_id), asso)| {
                    let update = restrict_asso(asso, &site_set);
                    let mvbdu = IB::mvbdu_redefine(&mvbdu_default_value, &update);
                    add_creation(parameters, error, *i_id, *ag_id, mvbdu, ts)
                });
                // regular transitions
                let (error, ts) = support.fold((error, ts), &mut |label, (_test, asso, modif, asso_modif), (error, ts)| {
                    if modif.is_empty() {
                        return (error, ts);
                    }
                    let (error2, concurrent_site) =
                        map::find_default(parameters, error.clone(), (SiteSet::empty(), empty.clone()), label, &concurrent);
                    let error = cp(parameters, error, error2, 1372);
                    let mvbdu = IB::mvbdu_project_abstract_away(mvbdu, &concurrent_site.1);
                    let mvbdu = IB::mvbdu_and(&mvbdu, asso);
                    let pre = IB::extensional_of_mvbdu(&mvbdu);
                    pre.iter().fold((error, ts), |(error, ts), list| {
                        let pre = mvbdu_of_association_list(list);
                        let post = IB::mvbdu_redefine(&pre, asso_modif);
                        let (error, ts) = add_node(parameters, error, pre.clone(), ts);
                        let (error, ts) = add_node(parameters, error, post.clone(), ts);
                        (error, add_edge(pre, post, *label, ts))
                    })
                });
                // degradation transitions
                let ts = degradation.fold(ts, &mut |label, asso, ts| {
                    let nodes = ts.nodes.clone();
                    nodes.iter().fold(ts, |mut ts, mvbdu| {
                        if IB::equal(&IB::mvbdu_false(), &IB::mvbdu_and(mvbdu, asso)) {
                            ts
                        } else {
                            ts.nodes_degradation.insert(0, (mvbdu.clone(), *label));
                            ts
                        }
                    })
                });
                transition_system_length.insert(0, ts.edges.len() as i64);
                let (error, ts) = if rp::get_add_singular_macrostates(parameters) || rp::get_add_singular_microstates(parameters) {
                    add_singular(parameters, error, ts)
                } else {
                    (error, ts)
                };
                let (error, ts) = check_all_subframes(parameters, error, ts);
                let ts = reduce_subframes(ts);
                let error = match fic {
                    Some(fic) => {
                        let format = match rp::get_local_trace_format(parameters) {
                            GraphFormat::Gephi => Encoding::Gephi,
                            GraphFormat::Dim => Encoding::Matrix,
                            GraphFormat::Dot => Encoding::Dot,
                            GraphFormat::Html => Encoding::HtmlGraph,
                        };
                        let logger = loggers::open_logger_from_channel(Some(format), &fic);
                        let logger = gls::extend_logger(&logger);
                        let error = print(&logger, parameters, compil, handler_kappa, error, &ts);
                        fic.close_out();
                        error
                    }
                    None => error,
                };
                let (error, nodes, node_labels) = ts.nodes.iter().fold(
                    (error, Vec::<Node>::new(), Map::<Node, String>::empty()),
                    |(error, nodes, node_labels), mvbdu| {
                        let (error, node) = hash_of_mvbdu(parameters, error, mvbdu);
                        let (error, list) = build_asso_of_mvbdu(parameters, error, mvbdu);
                        let (error, label) = string_label_of_asso(parameters, error, handler_kappa, &ts, &list);
                        let node = graphs::node_of_int(node);
                        (error, cons(node, nodes), node_labels.add(node, label))
                    },
                );
                let (error, edges) = ts.edges.iter().fold((error, Vec::new()), |(error, edges), (m1, label, m2)| {
                    let (error, node1) = hash_of_mvbdu(parameters, error, m1);
                    let (error, node2) = hash_of_mvbdu(parameters, error, m2);
                    match label.0 {
                        FstLabel::Init(_) => (error, edges),
                        FstLabel::Rule(id) => (error, cons((graphs::node_of_int(node1), id, graphs::node_of_int(node2)), edges)),
                    }
                });
                let edges = ts.subframe.fold(edges, &mut |_, l, edges| {
                    if l.is_empty() {
                        return edges;
                    }
                    let (first_last, edges) = l.fold(
                        |next, (first_last, edges): (Option<(Node, Node)>, Vec<(Node, CRuleId, Node)>)| {
                            let next = graphs::node_of_int(*next);
                            match first_last {
                                None => (Some((next, next)), edges),
                                Some((first, last)) => (Some((first, next)), cons((last, DUMMY_RULE_ID, next), edges)),
                            }
                        },
                        (None, edges),
                    );
                    match first_last {
                        None => edges,
                        Some((x, y)) if x == y => edges,
                        Some((first, last)) => cons((last, DUMMY_RULE_ID, first), edges),
                    }
                });
                let (error, graph) = ok(graphs::create(
                    parameters,
                    error,
                    &mut |node| node_labels.find_default(String::new(), &node),
                    &nodes,
                    &edges,
                ));
                // UB-124 (a): add_bridges returns (low, pre, ...) in that order
                let (error, low2, pre2, on_stack2, scc2, bridges2) = ok(graphs::add_bridges(
                    Some(low.clone()),
                    Some(pre.clone()),
                    Some(on_stack.clone()),
                    Some(scc.clone()),
                    &mut |(a, b, c), s| add_bridge((a, b, c), s),
                    parameters,
                    error,
                    &mut |n: &String| n.clone(),
                    &mut |e: &CRuleId| e.to_string(),
                    &graph,
                    std::mem::take(&mut bridges),
                ));
                pre = pre2;
                low = low2;
                on_stack = on_stack2;
                scc = scc2;
                bridges = bridges2;
                error
            });
            Ok((error, ()))
        },
        output,
        (),
    ));
    let bridges = if rp::get_compute_separating_transitions(parameters) { Some(bridges) } else { None };
    let transition_system_length = Some(transition_system_length);
    match IB::export_handler(error) {
        (error, Some(h)) => (error, log_info, h, bridges, transition_system_length),
        (error, None) => {
            let (error, h) = warn(parameters, error, pos(1580), "", Exn::Exit, handler);
            (error, log_info, h, bridges, transition_system_length)
        }
    }
}
