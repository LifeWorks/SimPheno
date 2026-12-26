//! Port of core/KaSa_rep/influence_map/quark.ml (`Quark`): the quarks of
//! a compiled model (which rule / variable tests, creates, removes or
//! modifies which agent, site, state or counter).
//!
//! The quark storages are the imperative `Int_storage` ports: a storage
//! read from a map is a handle on the same array, so `set` on it updates
//! every copy (OCaml shares the arrays the same way); this is observable
//! where OCaml drops a result (e.g. the `site_test_bound` and `dead_*`
//! accumulators of the lhs scan) but the inner storages were mutated in
//! place. The `new == old` shortcuts of the label sets are `ptr_eq`.
//!
//! Upstream bug fixed (batch b5, see docs/rust-rewrite/UPSTREAM_BUGS.md):
//! UB-103 (`clean_bound_modif` decodes a side-effect label `l < 0` as agent
//! `-1 - l`; upstream `1 - l`). Upstream quirk reproduced: UB-104 (the
//! bound-site tests of the lhs and the dead agents/sites/states tested by
//! rules are computed and dropped; only the in-place updates of shared
//! storages remain). Its fix was withdrawn in batch b5: keeping them adds
//! influence-map arcs, some malformed (UPSTREAM_BUGS.md, UB-104).

use crate::frontend::cckappa_sig::{
    Agent, Compil, EnrichedRule, EnrichedVariable, Interval, IntervalAgent, KappaHandler, Mixture, Port, ProperAgent,
    Rule, Views,
};
use crate::frontend::ckappa_sig::{CAgentId, CAgentName, CRuleId, CSiteName, CState, NearlyInf, SiteMap, SiteType, StateDic};
use crate::frontend::handler;
use crate::frontend::influence_labels::{self as labels, Label, LabelSet};
use crate::frontend::quark_type::{
    AgentStorage, BoundSiteSet, CounterMapStorage, DeadSiteMapStorage, KaSimSiteMap, Quarks, RuleLabels,
    RuleStorage, SiteMapStorage, StringMap,
};
use crate::ok;
use kappa_ds::set::Set;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_terms::alg_expr::AlgExpr;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{
    NearlyInfImperatif, NearlyInfIntIntStorageImperatifImperatif, QuickNearlyInfImperatif, Storage,
};
use kappa_toolset::map_wrapper::map as wmap;
use kappa_toolset::misc_sa;

const FILE: &str = "core/KaSa_rep/influence_map/quark.ml";

/// `local_trace`
pub const LOCAL_TRACE: bool = false;

type AgentQ = QuickNearlyInfImperatif;
type Sites = <SiteMapStorage as Storage>::T<RuleLabels>;
type Agents = AgentStorage<RuleLabels>;
type Counters = <CounterMapStorage as Storage>::T<RuleLabels>;
type DeadStates = <DeadSiteMapStorage as Storage>::T<RuleLabels>;
type DeadSites = AgentStorage<KaSimSiteMap<RuleLabels>>;
type DeadAgents = StringMap<RuleLabels>;
type KSite = SiteType<String, String, String>;
type DiffAgent = ProperAgent<SiteMap<Port<Interval<CState>>>>;

fn w<T>(p: &Parameters, error: Errors, line: i64, default: T) -> (Errors, T) {
    warn(p, error, (FILE, line), "", Exn::Exit, default)
}

/// `empty_quarks parameter error handler`
pub fn empty_quarks(parameter: &Parameters, error: Errors, handler: &KappaHandler) -> (Errors, Quarks) {
    let n = handler.nagents;
    let agent = |e: Errors| -> (Errors, Agents) { ok(AgentQ::create_biggest_key(parameter, e, n)) };
    let site = |e: Errors| -> (Errors, Sites) { ok(SiteMapStorage::create_biggest_key(parameter, e, (n, (0, 0)))) };
    let dead_state =
        |e: Errors| -> (Errors, DeadStates) { ok(DeadSiteMapStorage::create_biggest_key(parameter, e, (n, 0))) };
    let counter = |e: Errors| -> (Errors, Counters) { ok(CounterMapStorage::create_biggest_key(parameter, e, (n, 0))) };
    let dead_site = |e: Errors| -> (Errors, DeadSites) { ok(AgentQ::create_biggest_key(parameter, e, n)) };
    let (error, agent_modif_plus) = agent(error);
    let (error, agent_modif_minus) = agent(error);
    let (error, agent_test) = agent(error);
    let (error, site_modif_plus) = site(error);
    let (error, site_modif_minus) = site(error);
    let (error, site_test) = site(error);
    let (error, site_modif_bound_plus) = site(error);
    let (error, site_modif_bound_minus) = site(error);
    let (error, site_bound_test) = site(error);
    let (error, agent_var_plus) = agent(error);
    let (error, site_var_plus) = site(error);
    let (error, site_bound_var_minus) = site(error);
    let (error, site_bound_var_plus) = site(error);
    let (error, agent_var_minus) = agent(error);
    let (error, site_var_minus) = site(error);
    let (error, dead_sites_plus) = dead_site(error);
    let (error, dead_states_plus) = dead_state(error);
    let (error, dead_sites_minus) = dead_site(error);
    let (error, dead_states_minus) = dead_state(error);
    let (error, dead_sites) = dead_site(error);
    let (error, dead_states) = dead_state(error);
    let (error, counter_test_geq) = counter(error);
    let (error, counter_test_leq) = counter(error);
    let (error, counter_delta_plus) = counter(error);
    let (error, counter_delta_minus) = counter(error);
    (
        error,
        Quarks {
            dead_agent_plus: StringMap::empty(),
            dead_agent_minus: StringMap::empty(),
            dead_sites_minus,
            dead_states_minus,
            dead_agent: StringMap::empty(),
            dead_sites,
            dead_states,
            dead_sites_plus,
            dead_states_plus,
            agent_modif_plus,
            agent_modif_minus,
            agent_test,
            agent_var_minus,
            site_modif_plus,
            site_modif_minus,
            site_test,
            site_modif_bound_plus,
            site_modif_bound_minus,
            site_test_bound: site_bound_test,
            site_var_minus,
            site_bound_var_minus,
            site_bound_var_plus,
            agent_var_plus,
            site_var_plus,
            counter_test_geq,
            counter_test_leq,
            counter_delta_plus,
            counter_delta_minus,
        },
    )
}

/// the rule storage of a key (`create 0` when absent)
fn rule_storage_or_new(parameter: &Parameters, error: Errors, x: Option<RuleLabels>) -> (Errors, RuleLabels) {
    match x {
        None => ok(RuleStorage::create(parameter, error, 0)),
        Some(x) => (error, x),
    }
}

/// the label set of `rule_id` in a rule storage (empty when absent)
fn label_set_of(parameter: &Parameters, error: Errors, rule_id: CRuleId, s: &RuleLabels) -> (Errors, LabelSet) {
    match ok(RuleStorage::unsafe_get(parameter, error, rule_id, s)) {
        (error, None) => (error, labels::empty()),
        (error, Some(x)) => (error, x),
    }
}

/// `member_site` (`member_generic SiteMap.unsafe_get`)
#[allow(clippy::too_many_arguments)]
fn member_site(
    parameter: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site_type: CSiteName,
    state: CState,
    map: &Sites,
) -> (Errors, bool) {
    let (error, x) = ok(SiteMapStorage::unsafe_get(parameter, error, (agent_type, (site_type, state)), map));
    let (error, agent) = rule_storage_or_new(parameter, error, x);
    match ok(RuleStorage::unsafe_get(parameter, error, rule_id, &agent)) {
        (error, None) => (error, false),
        (error, Some(x)) => (error, labels::member(agent_id, &x)),
    }
}

/// `add_generic S.unsafe_get S.set` and `remove_generic` (`add`: which)
fn add_or_remove_generic<S: Storage>(
    add: bool,
    parameter: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    key: S::Key,
    map: S::T<RuleLabels>,
) -> (Errors, S::T<RuleLabels>) {
    let (error, x) = ok(S::unsafe_get(parameter, error, key.clone(), &map));
    let (error, old_agent) = rule_storage_or_new(parameter, error, x);
    let (error, old_label_set) = label_set_of(parameter, error, rule_id, &old_agent);
    let new_label_set =
        if add { labels::add_set(agent_id, &old_label_set) } else { labels::remove_set(agent_id, &old_label_set) };
    if new_label_set.ptr_eq(&old_label_set) {
        (error, map)
    } else {
        let (error, new_agent) = ok(RuleStorage::set(parameter, error, rule_id, new_label_set, old_agent));
        ok(S::set(parameter, error, key, new_agent, map))
    }
}

/// `add_agent` / `add_var` (`what`: the trace's `rule_id` / `var_id`)
fn add_agent_gen(
    what: &str,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    map: Agents,
) -> (Errors, Agents) {
    misc_sa::trace(parameters, || format!("{what}:{rule_id},agent_type:{agent_type}\n"));
    add_or_remove_generic::<AgentQ>(true, parameters, error, rule_id, agent_id, agent_type, map)
}

/// `add_site` / `add_site_var`
#[allow(clippy::too_many_arguments)]
fn add_site_gen(
    what: &str,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site_type: CSiteName,
    state: CState,
    map: Sites,
) -> (Errors, Sites) {
    misc_sa::trace(parameters, || {
        format!("{what}:{rule_id},agent_type:{agent_type},site_type:{site_type},state:{state}\n")
    });
    add_or_remove_generic::<SiteMapStorage>(true, parameters, error, rule_id, agent_id, (agent_type, (site_type, state)), map)
}

#[allow(clippy::too_many_arguments)]
fn add_site(
    p: &Parameters,
    e: Errors,
    r: CRuleId,
    a: Label,
    t: CAgentName,
    s: CSiteName,
    st: CState,
    m: Sites,
) -> (Errors, Sites) {
    add_site_gen("rule_id", p, e, r, a, t, s, st, m)
}

/// `add_bound_site_test`
fn add_bound_site_test(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site_type: CSiteName,
    map: Sites,
) -> (Errors, Sites) {
    misc_sa::trace(parameters, || {
        format!("rule_id:{rule_id},agent_type:{agent_type},site_type:{site_type},state: Bound \n")
    });
    add_or_remove_generic::<SiteMapStorage>(true, parameters, error, rule_id, agent_id, (agent_type, (site_type, 1)), map)
}

/// `add_bound_site`
fn add_bound_site(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site_type: CSiteName,
    set: BoundSiteSet,
) -> (Errors, BoundSiteSet) {
    misc_sa::trace(parameters, || {
        format!("rule_id:{rule_id},agent_type:{agent_type},site_type:{site_type},state: bound\n")
    });
    (error, set.add((rule_id, agent_id, agent_type, site_type)))
}

/// `add_counter string parameters error rule_id agent_id agent_type counter map`
#[allow(clippy::too_many_arguments)]
fn add_counter(
    string: &str,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    counter: CSiteName,
    map: Counters,
) -> (Errors, Counters) {
    misc_sa::trace(parameters, || format!("rule_id:{rule_id},agent_type:{agent_type},site_type:{counter}{string}\n"));
    add_or_remove_generic::<CounterMapStorage>(true, parameters, error, rule_id, agent_id, (agent_type, counter), map)
}

type Half = (Sites, Sites, BoundSiteSet);

/// `add_half_bond_breaking`
#[allow(clippy::too_many_arguments)]
fn add_half_bond_breaking(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site: CSiteName,
    k: CState,
    acc: Half,
) -> (Errors, Half) {
    let (site_modif_plus, site_modif_minus, site_bound_modif_minus) = acc;
    match handler::dual(parameter, error, handler, agent_type, site, k) {
        (error, None) => (error, (site_modif_plus, site_modif_minus, site_bound_modif_minus)),
        (error, Some((agent_type2, site2, k2))) => {
            let (error, site_modif_plus) =
                add_site(parameter, error, rule_id, agent_id, agent_type2, site2, 0, site_modif_plus);
            let (error, site_modif_minus) =
                add_site(parameter, error, rule_id, agent_id, agent_type2, site2, k2, site_modif_minus);
            let (error, site_bound_modif_minus) =
                add_bound_site(parameter, error, rule_id, agent_id, agent_type2, site2, site_bound_modif_minus);
            (error, (site_modif_plus, site_modif_minus, site_bound_modif_minus))
        }
    }
}

/// `add_dead_state s ...` on `map` then `map'`
#[allow(clippy::too_many_arguments)]
fn add_dead_state(
    s: &str,
    parameters: &Parameters,
    error: Errors,
    var_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site_type: CSiteName,
    map: DeadStates,
    map2: DeadStates,
) -> (Errors, DeadStates, DeadStates) {
    misc_sa::trace(parameters, || format!("{s}_id:{var_id},agent_type:{agent_type},site_type:{site_type}\n"));
    let k = (agent_type, site_type);
    let (error, map) = add_or_remove_generic::<DeadSiteMapStorage>(true, parameters, error, var_id, agent_id, k, map);
    let (error, map2) = add_or_remove_generic::<DeadSiteMapStorage>(true, parameters, error, var_id, agent_id, k, map2);
    (error, map, map2)
}

/// `remove_dead_state`
#[allow(clippy::too_many_arguments)]
fn remove_dead_state(
    s: &str,
    parameters: &Parameters,
    error: Errors,
    var_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site_type: CSiteName,
    map: DeadStates,
) -> (Errors, DeadStates) {
    misc_sa::trace(parameters, || {
        format!("{s}_id:{var_id},agent_type:{agent_type},site_type:{site_type} (REMOVE)\n")
    });
    add_or_remove_generic::<DeadSiteMapStorage>(false, parameters, error, var_id, agent_id, (agent_type, site_type), map)
}

/// the `f` of `add_dead_agent` / `remove_dead_agent`
fn dead_agent_f(
    add: bool,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: &str,
    map: DeadAgents,
) -> (Errors, DeadAgents) {
    let key = agent_type.to_string();
    let (error, old_agent) = rule_storage_or_new(parameters, error, map.find_option(&key).cloned());
    let (error, old_label_set) = label_set_of(parameters, error, rule_id, &old_agent);
    let new_label_set =
        if add { labels::add_set(agent_id, &old_label_set) } else { labels::remove_set(agent_id, &old_label_set) };
    if new_label_set.ptr_eq(&old_label_set) {
        (error, map)
    } else {
        let (error, new_agent) = ok(RuleStorage::set(parameters, error, rule_id, new_label_set, old_agent));
        (error, map.add(key, new_agent))
    }
}

/// `add_dead_agent s parameters error rule_id agent_id agent_type map map'`
#[allow(clippy::too_many_arguments)]
fn add_dead_agent(
    s: &str,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: &str,
    map: DeadAgents,
    map2: DeadAgents,
) -> (Errors, DeadAgents, DeadAgents) {
    misc_sa::trace(parameters, || format!("{s}_id:{rule_id},agent_type:{agent_type}(Dead agent)\n"));
    let (error, map) = dead_agent_f(true, parameters, error, rule_id, agent_id, agent_type, map);
    let (error, map2) = dead_agent_f(true, parameters, error, rule_id, agent_id, agent_type, map2);
    (error, map, map2)
}

/// `remove_dead_agent`
fn remove_dead_agent(
    s: &str,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: &str,
    map: DeadAgents,
) -> (Errors, DeadAgents) {
    misc_sa::trace(parameters, || format!("{s}_id:{rule_id},agent_type:{agent_type}(REMOVE Dead agent)\n"));
    dead_agent_f(false, parameters, error, rule_id, agent_id, agent_type, map)
}

/// the `f` of `add_dead_sites` / `remove_dead_sites`
#[allow(clippy::too_many_arguments)]
fn dead_sites_f(
    add: bool,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site: &KSite,
    map: DeadSites,
) -> (Errors, DeadSites) {
    let (error, old_agent) = match ok(AgentQ::unsafe_get(parameters, error, agent_type, &map)) {
        (error, None) => (error, KaSimSiteMap::empty()),
        (error, Some(x)) => (error, x),
    };
    let (error, x) = wmap::find_option_without_logs(parameters, error, site, &old_agent);
    let (error, old_site) = rule_storage_or_new(parameters, error, x);
    let (error, old_label_set) = label_set_of(parameters, error, rule_id, &old_site);
    let new_label_set =
        if add { labels::add_set(agent_id, &old_label_set) } else { labels::remove_set(agent_id, &old_label_set) };
    if new_label_set.ptr_eq(&old_label_set) {
        (error, map)
    } else {
        let (error, new_site) = ok(RuleStorage::set(parameters, error, rule_id, new_label_set, old_site));
        let (error, new_agent) = wmap::add_or_overwrite(parameters, error, site.clone(), new_site, &old_agent);
        ok(AgentQ::set(parameters, error, agent_type, new_agent, map))
    }
}

/// `add_dead_sites`
#[allow(clippy::too_many_arguments)]
fn add_dead_sites(
    s: &str,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site: &KSite,
    map: DeadSites,
    map2: DeadSites,
) -> (Errors, DeadSites, DeadSites) {
    misc_sa::trace(parameters, || format!("{s}_id:{rule_id},agent_type:{agent_type}site: todo (Dead site)\n"));
    let (error, map) = dead_sites_f(true, parameters, error, rule_id, agent_id, agent_type, site, map);
    let (error, map2) = dead_sites_f(true, parameters, error, rule_id, agent_id, agent_type, site, map2);
    (error, map, map2)
}

/// `remove_dead_sites`
#[allow(clippy::too_many_arguments)]
fn remove_dead_sites(
    s: &str,
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    agent_id: Label,
    agent_type: CAgentName,
    site: &KSite,
    map: DeadSites,
) -> (Errors, DeadSites) {
    misc_sa::trace(parameters, || {
        format!("{s}_id:{rule_id},agent_type:{agent_type}site: todo (REMOVE Dead site)\n")
    });
    dead_sites_f(false, parameters, error, rule_id, agent_id, agent_type, site, map)
}

/// `clean_bound_modif parameter error common_prefix (map1, set1) (map2,
/// set2)` (UB-103: `agent_id_of_label l = 1 - l` for `l < 0`). The set
/// differences are only folded over (ascending), so their tree shapes do
/// not matter.
fn clean_bound_modif(
    parameter: &Parameters,
    error: Errors,
    common_prefix: CAgentId,
    (map1, set1): (Sites, BoundSiteSet),
    (map2, set2): (Sites, BoundSiteSet),
) -> (Errors, Sites, Sites) {
    // UB-103: side-effect labels are `-1 - agent_id` (upstream decoded
    // them as `1 - l`, i.e. `agent_id + 2`)
    let agent_id_of_label = |l: Label| if l >= 0 { l } else { -1 - l };
    let filter = |s: &BoundSiteSet| s.filter(&mut |&(_, agent_id, _, _)| agent_id_of_label(agent_id) < common_prefix);
    let minus = |a: &BoundSiteSet, b: &BoundSiteSet| a.filter(&mut |x| !b.mem(x));
    let set1_ = filter(&set1);
    let set2_ = filter(&set2);
    let set1p = minus(&set1, &set2_);
    let set2p = minus(&set2, &set1_);
    let (error, map1) = set1p.fold(
        |&(rule_id, agent_id, agent_type, site_type), (error, map): (Errors, Sites)| {
            misc_sa::trace(parameter, || {
                format!("MODIF PLUS rule_id:{rule_id},agent_type:{agent_type},site_type:{site_type},state: BOUND\n")
            });
            add_site(parameter, error, rule_id, agent_id, agent_type, site_type, 1, map)
        },
        (error, map1),
    );
    let (error, map2) = set2p.fold(
        |&(rule_id, agent_id, agent_type, site_type), (error, map): (Errors, Sites)| {
            misc_sa::trace(parameter, || {
                format!("MODIF MOINS: rule_id:{rule_id},agent_type:{agent_type},site_type:{site_type},state: BOUND\n")
            });
            add_site(parameter, error, rule_id, agent_id, agent_type, site_type, 1, map)
        },
        (error, map2),
    );
    (error, map1, map2)
}

/// `scan_mixture_in_var bool parameter error handler var_id mixture quarks`
fn scan_mixture_in_var(
    bool: bool,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    var_id: CRuleId,
    mixture: &Mixture,
    quarks: Quarks,
) -> (Errors, Quarks) {
    let (mut agent_var, mut site_var, mut site_bound_var, mut dead_agents, mut dead_sites, mut dead_states) = if bool {
        (
            quarks.agent_var_plus.clone(),
            quarks.site_var_plus.clone(),
            quarks.site_bound_var_plus.clone(),
            quarks.dead_agent_plus.clone(),
            quarks.dead_sites_plus.clone(),
            quarks.dead_states_plus.clone(),
        )
    } else {
        (
            quarks.agent_var_minus.clone(),
            quarks.site_var_minus.clone(),
            quarks.site_bound_var_minus.clone(),
            quarks.dead_agent_minus.clone(),
            quarks.dead_sites_minus.clone(),
            quarks.dead_states_minus.clone(),
        )
    };
    let dealwith = |agent: &IntervalAgent, error: Errors, acc: (Agents, Sites, Sites)| -> (Errors, (Agents, Sites, Sites)) {
        let (agent_var, site_var, site_bound_var) = acc;
        let (error, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
        let agent_type = agent.agent_name;
        let (error, agent_var) = add_agent_gen("var_id", parameter, error, var_id, kasim_id, agent_type, agent_var);
        let (error, site_var, site_bound_var) = agent.agent_interface.fold(
            (error, site_var, site_bound_var),
            &mut |&site, port, (error, site_var, site_bound_var)| {
                let (max, min) = (port.site_state.max, port.site_state.min);
                let (error, binding_state) = handler::is_binding_site(parameter, error, handler, agent_type, site);
                if (binding_state && port.site_free.is_none()) || (!binding_state && min != max) {
                    (error, site_var, site_bound_var)
                } else {
                    match (min, max) {
                        (Some(min), Some(max)) if min == max => {
                            let (error, site_var) =
                                add_site_gen("var_id", parameter, error, var_id, kasim_id, agent_type, site, min, site_var);
                            (error, site_var, site_bound_var)
                        }
                        (Some(_), Some(_)) => {
                            let (error, site_bound_var) = add_site_gen(
                                "var_id",
                                parameter,
                                error,
                                var_id,
                                kasim_id,
                                agent_type,
                                site,
                                1,
                                site_bound_var,
                            );
                            (error, site_var, site_bound_var)
                        }
                        _ => {
                            let (error, (a, b)) = w(parameter, error, 714, (site_var, site_bound_var));
                            (error, a, b)
                        }
                    }
                }
            },
        );
        (error, (agent_var, site_var, site_bound_var))
    };
    let (error, ()) = ok(QuickNearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, _agent_id, agent: Agent, ()| {
            let error = match &agent {
                Agent::UnknownAgent(string, id_int) => {
                    let (error, kasim_id) = labels::label_of_int(parameter, error, *id_int);
                    let (error, d, _) = add_dead_agent(
                        "var",
                        parameter,
                        error,
                        var_id,
                        kasim_id,
                        string,
                        dead_agents.clone(),
                        dead_agents.clone(),
                    );
                    dead_agents = d;
                    error
                }
                Agent::Ghost => error,
                Agent::DeadAgent(agent, deadsite, deadstate, deadstate2) => {
                    let (error, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
                    let (error, (a, s, b)) =
                        dealwith(agent, error, (agent_var.clone(), site_var.clone(), site_bound_var.clone()));
                    agent_var = a;
                    site_var = s;
                    site_bound_var = b;
                    let name = agent.agent_name;
                    let (error, d, _) = deadsite.fold(
                        |s, (error, d, d_): (Errors, DeadSites, DeadSites)| {
                            add_dead_sites("var", parameter, error, var_id, kasim_id, name, s, d, d_)
                        },
                        (error, dead_sites.clone(), dead_sites.clone()),
                    );
                    dead_sites = d;
                    let (error, d, _) =
                        deadstate.fold((error, dead_states.clone(), dead_states.clone()), &mut |&s, _, (error, d, d_)| {
                            add_dead_state("var", parameter, error, var_id, kasim_id, name, s, d, d_)
                        });
                    let (error, d, _) = deadstate2.fold((error, d.clone(), d), &mut |&s, _, (error, d, d_)| {
                        add_dead_state("var", parameter, error, var_id, kasim_id, name, s, d, d_)
                    });
                    dead_states = d;
                    error
                }
                Agent::Agent(agent) => {
                    let (error, (a, s, b)) =
                        dealwith(agent, error, (agent_var.clone(), site_var.clone(), site_bound_var.clone()));
                    agent_var = a;
                    site_var = s;
                    site_bound_var = b;
                    error
                }
            };
            Ok((error, ()))
        },
        &mixture.views,
        (),
    ));
    let quarks = if bool {
        Quarks {
            agent_var_plus: agent_var,
            site_var_plus: site_var,
            site_bound_var_plus: site_bound_var,
            dead_agent_plus: dead_agents,
            dead_sites_plus: dead_sites,
            dead_states_plus: dead_states,
            ..quarks
        }
    } else {
        Quarks {
            agent_var_minus: agent_var,
            site_var_minus: site_var,
            site_bound_var_minus: site_bound_var,
            dead_agent_minus: dead_agents,
            dead_sites_minus: dead_sites,
            dead_states_minus: dead_states,
            ..quarks
        }
    };
    (error, quarks)
}

/// `mixtures_of_alg_expr pol acc var` (UB-105): the Kappa instances of
/// an algebraic expression, pushed onto (positive, negative) lists in
/// traversal order (the reverse of the OCaml lists, which are consed).
/// `pol`: `Some(true)` positive, `Some(false)` negative, `None` both. `SUM`
/// keeps the polarity, `MINUS` flips its right operand, `UMINUS` flips,
/// the branches of `IF` keep it; the other operators, the condition of
/// `IF` and the derivatives give both; constants, tokens, state and
/// variable references add nothing.
pub fn mixtures_of_alg_expr<'a>(
    pol: Option<bool>,
    acc: &mut (Vec<&'a Mixture>, Vec<&'a Mixture>),
    var: &'a AlgExpr<Mixture, String>,
) {
    use kappa_ds::operator::{BinAlgOp, UnAlgOp};
    let add = |m: &'a Mixture, acc: &mut (Vec<&'a Mixture>, Vec<&'a Mixture>)| match pol {
        Some(true) => acc.0.push(m),
        Some(false) => acc.1.push(m),
        None => {
            acc.0.push(m);
            acc.1.push(m);
        }
    };
    let flip = pol.map(|b| !b);
    match var {
        AlgExpr::KappaInstance(m) => add(m, acc),
        AlgExpr::BinAlgOp(BinAlgOp::Sum, a, b) => {
            mixtures_of_alg_expr(pol, acc, &a.0);
            mixtures_of_alg_expr(pol, acc, &b.0);
        }
        AlgExpr::BinAlgOp(BinAlgOp::Minus, a, b) => {
            mixtures_of_alg_expr(pol, acc, &a.0);
            mixtures_of_alg_expr(flip, acc, &b.0);
        }
        AlgExpr::UnAlgOp(UnAlgOp::UMinus, a) => mixtures_of_alg_expr(flip, acc, &a.0),
        AlgExpr::BinAlgOp(_, a, b) => {
            mixtures_of_alg_expr(None, acc, &a.0);
            mixtures_of_alg_expr(None, acc, &b.0);
        }
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) => mixtures_of_alg_expr(None, acc, &a.0),
        AlgExpr::DiffKappaInstance(a, m) => {
            mixtures_of_alg_expr(None, acc, &a.0);
            acc.0.push(m);
            acc.1.push(m);
        }
        AlgExpr::If(c, a, b) => {
            mixtures_of_bool(acc, &c.0);
            mixtures_of_alg_expr(pol, acc, &a.0);
            mixtures_of_alg_expr(pol, acc, &b.0);
        }
        AlgExpr::Const(_) | AlgExpr::TokenId(_) | AlgExpr::StateAlgOp(_) | AlgExpr::AlgVar(_) => {}
    }
}

/// `mixtures_of_bool acc b`: the instances of a condition, with both
/// polarities
fn mixtures_of_bool<'a>(
    acc: &mut (Vec<&'a Mixture>, Vec<&'a Mixture>),
    b: &'a kappa_terms::alg_expr::BoolExpr<Mixture, String>,
) {
    use kappa_terms::alg_expr::BoolExpr;
    match b {
        BoolExpr::True | BoolExpr::False => {}
        BoolExpr::BinBoolOp(_, x, y) => {
            mixtures_of_bool(acc, &x.0);
            mixtures_of_bool(acc, &y.0);
        }
        BoolExpr::UnBoolOp(_, x) => mixtures_of_bool(acc, &x.0),
        BoolExpr::CompareOp(_, x, y) => {
            mixtures_of_alg_expr(None, acc, &x.0);
            mixtures_of_alg_expr(None, acc, &y.0);
        }
    }
}

/// `scan_var parameter error handler var_id var quarks`: every Kappa
/// instance of the expression is scanned, positively and/or negatively
/// (UB-105: upstream scanned only a bare instance at the root, positively)
fn scan_var(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    var_id: CRuleId,
    var: &AlgExpr<Mixture, String>,
    quarks: Quarks,
) -> (Errors, Quarks) {
    let mut acc = (Vec::new(), Vec::new());
    mixtures_of_alg_expr(Some(true), &mut acc, var);
    let (list_pos, list_neg) = acc;
    // the OCaml lists are consed: their order is the reverse
    let mut error = error;
    let mut quarks = quarks;
    for mixture in list_pos.into_iter().rev() {
        (error, quarks) = scan_mixture_in_var(true, parameter, error, handler, var_id, mixture, quarks);
    }
    for mixture in list_neg.into_iter().rev() {
        (error, quarks) = scan_mixture_in_var(false, parameter, error, handler, var_id, mixture, quarks);
    }
    (error, quarks)
}

/// `is_tested_and_not_question_mark parameter error agent_id site views`
fn is_tested_and_not_question_mark(
    parameter: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site: CSiteName,
    views: &Views,
) -> (Errors, bool) {
    let (error, agent_opt) = ok(QuickNearlyInfImperatif::get(parameter, error, agent_id, views));
    match agent_opt {
        None | Some(Agent::Ghost) | Some(Agent::DeadAgent(..)) | Some(Agent::UnknownAgent(..)) => (error, false),
        Some(Agent::Agent(agent)) => {
            let (error, port_opt) = wmap::find_option_without_logs(parameter, error, &site, &agent.agent_interface);
            match port_opt {
                None => (error, false),
                Some(port) => match (port.site_state.min, port.site_state.max) {
                    (Some(min), Some(max)) => (error, max == 0 || min > 0),
                    (None, Some(_)) | (Some(_), None) => w(parameter, error, 882, true),
                    (None, None) => w(parameter, error, 883, false),
                },
            }
        }
    }
}

/// `last_entry` of the state dictionary of (agent_type, site) (a warning
/// at `line` and an empty dictionary when absent)
fn last_state_entry(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_type: CAgentName,
    site: CSiteName,
    line: i64,
) -> (Errors, CState) {
    let (error, state_dic): (Errors, StateDic) = misc_sa::unsome(
        ok(NearlyInfIntIntStorageImperatifImperatif::get(parameter, error, (agent_type, site), &handler.states_dic)),
        |e| w(parameter, e, line, Dictionary::init()),
    );
    Dictionary::last_entry(parameter, error, &state_dic)
}

/// `scan_rule parameter error handler rule_id rule quarks`
fn scan_rule(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule_id: CRuleId,
    rule: &Rule,
    quarks: Quarks,
) -> (Errors, Quarks) {
    let common_prefix: CAgentId = rule.prefix;
    let viewslhs = &rule.rule_lhs.views;
    let viewsrhs = &rule.rule_rhs.views;
    let mut agent_test = quarks.agent_test.clone();
    let mut site_test = quarks.site_test.clone();
    let mut site_bound_test = quarks.site_test_bound.clone();
    let dead_agents_test = quarks.dead_agent.clone();
    let dead_sites_test = quarks.dead_sites.clone();
    let dead_states_test = quarks.dead_states.clone();
    let mut dead_agents_minus = quarks.dead_agent_minus.clone();
    let mut dead_sites_minus = quarks.dead_sites_minus.clone();
    let mut dead_states_minus = quarks.dead_states_minus.clone();

    misc_sa::trace(parameter, || "TEST\n".to_string());
    // what is tested in the lhs (UB-104: the bound-site tests and the
    // tested dead agents/sites/states are computed, then dropped; only the
    // in-place updates of shared storages remain)
    let mut dead_agents = dead_agents_test.clone();
    let mut dead_sites = dead_sites_test.clone();
    let mut dead_states = dead_states_test.clone();
    let dealwith = |agent: &IntervalAgent, error: Errors, acc: (Agents, Sites, Sites)| -> (Errors, (Agents, Sites, Sites)) {
        let (agent_test, site_test, site_bound_test) = acc;
        let (error, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
        let agent_type = agent.agent_name;
        let (error, agent_test) = add_agent_gen("rule_id", parameter, error, rule_id, kasim_id, agent_type, agent_test);
        let (error, site_test, site_bound_test) = agent.agent_interface.fold(
            (error, site_test, site_bound_test),
            &mut |&site, port, (error, site_test, site_bound_test)| {
                let (error, b) = handler::is_counter(parameter, error, handler, agent_type, site);
                if b {
                    return (error, site_test, site_bound_test);
                }
                let (max, min) = (port.site_state.max, port.site_state.min);
                let (error, binding_state) = handler::is_binding_site(parameter, error, handler, agent_type, site);
                match (min, max) {
                    (Some(min), Some(max)) => {
                        if (binding_state && port.site_free.is_none()) || (!binding_state && min != max) {
                            (error, site_test, site_bound_test)
                        } else if min == max {
                            let (error, site_test) =
                                add_site(parameter, error, rule_id, kasim_id, agent_type, site, min, site_test);
                            (error, site_test, site_bound_test)
                        } else {
                            let (error, site_bound_test) = add_bound_site_test(
                                parameter,
                                error,
                                rule_id,
                                kasim_id,
                                agent_type,
                                site,
                                site_bound_test,
                            );
                            (error, site_test, site_bound_test)
                        }
                    }
                    _ => {
                        let (error, (a, b)) = w(parameter, error, 981, (site_test, site_bound_test));
                        (error, a, b)
                    }
                }
            },
        );
        (error, (agent_test, site_test, site_bound_test))
    };
    let (error, ()) = ok(QuickNearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, _agent_id, agent: Agent, ()| {
            let error = match &agent {
                Agent::UnknownAgent(string, id_int) => {
                    let (error, kasim_id) = labels::label_of_int(parameter, error, *id_int);
                    let (error, a, b) = add_dead_agent(
                        "rule",
                        parameter,
                        error,
                        rule_id,
                        kasim_id,
                        string,
                        dead_agents.clone(),
                        dead_agents_minus.clone(),
                    );
                    dead_agents = a;
                    dead_agents_minus = b;
                    error
                }
                Agent::Ghost => error,
                Agent::DeadAgent(agent, deadsite, deadstate, deadstate2) => {
                    let (error, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
                    let (error, (a, s, b)) =
                        dealwith(agent, error, (agent_test.clone(), site_test.clone(), site_bound_test.clone()));
                    agent_test = a;
                    site_test = s;
                    site_bound_test = b;
                    let name = agent.agent_name;
                    let (error, a, b) = deadsite.fold(
                        |s, (error, d, dm): (Errors, DeadSites, DeadSites)| {
                            add_dead_sites("rule", parameter, error, rule_id, kasim_id, name, s, d, dm)
                        },
                        (error, dead_sites.clone(), dead_sites_minus.clone()),
                    );
                    dead_sites = a;
                    dead_sites_minus = b;
                    let (error, a, b) = deadstate.fold(
                        (error, dead_states.clone(), dead_states_minus.clone()),
                        &mut |&s, _, (error, d, dm)| {
                            add_dead_state("rule", parameter, error, rule_id, kasim_id, name, s, d, dm)
                        },
                    );
                    let (error, a, b) = deadstate2.fold((error, a, b), &mut |&s, _, (error, d, dm)| {
                        add_dead_state("rule", parameter, error, rule_id, kasim_id, name, s, d, dm)
                    });
                    dead_states = a;
                    dead_states_minus = b;
                    error
                }
                Agent::Agent(agent) => {
                    let (error, (a, s, b)) =
                        dealwith(agent, error, (agent_test.clone(), site_test.clone(), site_bound_test.clone()));
                    agent_test = a;
                    site_test = s;
                    site_bound_test = b;
                    error
                }
            };
            Ok((error, ()))
        },
        viewslhs,
        (),
    ));
    let _ = (dead_agents, dead_sites, dead_states, site_bound_test);
    misc_sa::trace(parameter, || "CLEANING QUARKS FOR DEAD AGENTS\n".to_string());
    // what is dead in the rhs
    let (error, ()) = ok(QuickNearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, _agent_id, agent: Agent, ()| {
            let error = match &agent {
                Agent::UnknownAgent(string, id_int) => {
                    let (error, kasim_id) = labels::label_of_int(parameter, error, *id_int);
                    let (error, a) =
                        remove_dead_agent("rule", parameter, error, rule_id, kasim_id, string, dead_agents_minus.clone());
                    dead_agents_minus = a;
                    error
                }
                Agent::Ghost | Agent::Agent(_) => error,
                Agent::DeadAgent(agent, deadsite, deadstate, deadstate2) => {
                    let (error, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
                    let name = agent.agent_name;
                    let (error, a) = deadsite.fold(
                        |s, (error, dm): (Errors, DeadSites)| {
                            remove_dead_sites("rule", parameter, error, rule_id, kasim_id, name, s, dm)
                        },
                        (error, dead_sites_minus.clone()),
                    );
                    dead_sites_minus = a;
                    let (error, a) = deadstate.fold((error, dead_states_minus.clone()), &mut |&s, _, (error, dm)| {
                        remove_dead_state("rule", parameter, error, rule_id, kasim_id, name, s, dm)
                    });
                    let (error, a) = deadstate2.fold((error, a), &mut |&s, _, (error, dm)| {
                        remove_dead_state("rule", parameter, error, rule_id, kasim_id, name, s, dm)
                    });
                    dead_states_minus = a;
                    error
                }
            };
            Ok((error, ()))
        },
        viewsrhs,
        (),
    ));
    misc_sa::trace(parameter, || "CREATION\n".to_string());
    // the agents that are created
    let mut error = error;
    let mut agent_modif_plus = quarks.agent_modif_plus.clone();
    for &(agent_id, agent_type) in &rule.actions.creation {
        let (e, agent) = ok(QuickNearlyInfImperatif::get(parameter, error, agent_id, viewsrhs));
        let (e, a) = match agent {
            None => w(parameter, e, 1155, agent_modif_plus),
            Some(Agent::UnknownAgent(..)) | Some(Agent::Ghost) => (e, agent_modif_plus),
            Some(Agent::DeadAgent(agent, ..)) | Some(Agent::Agent(agent)) => {
                let (e, kasim_id) = labels::label_of_int(parameter, e, agent.agent_kasim_id);
                add_agent_gen("rule_id", parameter, e, rule_id, kasim_id, agent_type, agent_modif_plus)
            }
        };
        error = e;
        agent_modif_plus = a;
    }
    misc_sa::trace(parameter, || "REMOVAL\n".to_string());
    // the agents that are removed
    let mut agent_modif_minus = quarks.agent_modif_minus.clone();
    let mut acc: Half = (quarks.site_modif_plus.clone(), quarks.site_modif_minus.clone(), Set::empty());
    for (agent_id, agent, list) in &rule.actions.remove {
        let agent_type = agent.agent_name;
        let (e, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
        let (e, mkasim_id) = labels::label_of_int(parameter, e, -1 - agent.agent_kasim_id);
        let (e, a) = add_agent_gen("rule_id", parameter, e, rule_id, kasim_id, agent_type, agent_modif_minus);
        agent_modif_minus = a;
        let mut e = e;
        for &site in list {
            let (e2, is_binding) = handler::is_binding_site(parameter, e, handler, agent_type, site);
            e = e2;
            if is_binding {
                let (e2, tested) = is_tested_and_not_question_mark(parameter, e, *agent_id, site, viewslhs);
                e = e2;
                if !tested {
                    let (e2, last_entry) = last_state_entry(parameter, e, handler, agent_type, site, 1214);
                    e = e2;
                    let mut k: CState = 1;
                    while k <= last_entry {
                        let (e2, a) =
                            add_half_bond_breaking(parameter, e, handler, rule_id, mkasim_id, agent_type, site, k, acc);
                        e = e2;
                        acc = a;
                        k += 1;
                    }
                }
            }
        }
        error = e;
    }
    let (mut site_modif_plus, mut site_modif_minus, mut site_bound_modif_minus) = acc;
    misc_sa::trace(parameter, || "MODIFICATION+\n".to_string());
    // the sites that are directly modified (excluding side-effects)
    let mut site_bound_modif_plus: BoundSiteSet = Set::empty();
    let (error, ()) = ok(QuickNearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, _agent_id, agent: DiffAgent, ()| {
            let (error, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
            let agent_type = agent.agent_name;
            let (error, a, b) = agent.agent_interface.fold(
                (error, site_modif_plus.clone(), site_bound_modif_plus.clone()),
                &mut |&site, port, (error, site_modif_plus, site_bound_modif_plus)| {
                    let (error, b) = handler::is_counter(parameter, error, handler, agent_type, site);
                    if b {
                        return (error, site_modif_plus, site_bound_modif_plus);
                    }
                    let (max, min) = (port.site_state.max, port.site_state.min);
                    let (error, binding_state) = handler::is_binding_site(parameter, error, handler, agent_type, site);
                    let (error, site_bound_modif_plus) = match (min, max) {
                        (Some(min), Some(_)) => {
                            if binding_state && min > 0 {
                                add_bound_site(parameter, error, rule_id, kasim_id, agent_type, site, site_bound_modif_plus)
                            } else {
                                (error, site_bound_modif_plus)
                            }
                        }
                        _ => w(parameter, error, 1316, site_bound_modif_plus),
                    };
                    match (min, max) {
                        (Some(min), Some(max)) => {
                            let mut k = min;
                            let mut error = error;
                            let mut site_modif_plus = site_modif_plus;
                            while k <= max {
                                let (e, m) =
                                    add_site(parameter, error, rule_id, kasim_id, agent_type, site, k, site_modif_plus);
                                error = e;
                                site_modif_plus = m;
                                k += 1;
                            }
                            (error, site_modif_plus, site_bound_modif_plus)
                        }
                        _ => {
                            let (error, (a, b)) = w(parameter, error, 1333, (site_modif_plus, site_bound_modif_plus));
                            (error, a, b)
                        }
                    }
                },
            );
            site_modif_plus = a;
            site_bound_modif_plus = b;
            Ok((error, ()))
        },
        &rule.diff_direct,
        (),
    ));
    misc_sa::trace(parameter, || "MODIFICATION-\n".to_string());
    // the sites that are directly modified (excluding side-effects)
    let (error, ()) = ok(QuickNearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, agent_id, agent: DiffAgent, ()| {
            let (error, kasim_id) = labels::label_of_int(parameter, error, agent.agent_kasim_id);
            let is_in_common_prefix = agent_id < rule.prefix;
            let agent_type = agent.agent_name;
            let (error, a, b) = agent.agent_interface.fold(
                (error, site_modif_minus.clone(), site_bound_modif_minus.clone()),
                &mut |&site, port, (error, site_modif_minus, site_bound_modif_minus)| {
                    let (error, b) = handler::is_counter(parameter, error, handler, agent_type, site);
                    if b {
                        return (error, site_modif_minus, site_bound_modif_minus);
                    }
                    let (max, min) = (port.site_state.max, port.site_state.min);
                    match (min, max) {
                        (Some(min), Some(max)) => {
                            let (error, binding_state) =
                                handler::is_binding_site(parameter, error, handler, agent_type, site);
                            let (error, site_bound_modif_minus) = if binding_state && min > 0 {
                                add_bound_site(parameter, error, rule_id, kasim_id, agent_type, site, site_bound_modif_minus)
                            } else {
                                (error, site_bound_modif_minus)
                            };
                            let mut k = min;
                            let mut error = error;
                            let mut modif = site_modif_minus;
                            while k <= max {
                                let (e, m) = if is_in_common_prefix {
                                    match member_site(parameter, error, rule_id, kasim_id, agent_type, site, k, &site_modif_plus)
                                    {
                                        (e, true) => (e, modif),
                                        (e, false) => add_site(parameter, e, rule_id, kasim_id, agent_type, site, k, modif),
                                    }
                                } else {
                                    add_site(parameter, error, rule_id, kasim_id, agent_type, site, k, modif)
                                };
                                error = e;
                                modif = m;
                                k += 1;
                            }
                            (error, modif, site_bound_modif_minus)
                        }
                        _ => {
                            let (error, (a, b)) = w(parameter, error, 1411, (site_modif_minus, site_bound_modif_minus));
                            (error, a, b)
                        }
                    }
                },
            );
            site_modif_minus = a;
            site_bound_modif_minus = b;
            Ok((error, ()))
        },
        &rule.diff_reverse,
        (),
    ));
    // the sites that are released via half bond breaking
    misc_sa::trace(parameter, || "HALF BOND BREAKING\n".to_string());
    let mut error = error;
    let mut acc: Half = (site_modif_plus, site_modif_minus, site_bound_modif_minus);
    for (add, state) in &rule.actions.half_break {
        let (e, mkasim_id) = labels::label_of_int(parameter, error, -1 - add.agent_index);
        let agent_type = add.agent_type;
        let site = add.site;
        let (e, (min, max)) = match state {
            None => {
                let (e, last_entry) = last_state_entry(parameter, e, handler, agent_type, site, 1442);
                (e, (1, last_entry))
            }
            Some(interval) => match (interval.min, interval.max) {
                (Some(min), Some(max)) => (e, (min, max)),
                _ => w(parameter, e, 1454, (0, 0)),
            },
        };
        let mut e = e;
        let mut k = min;
        while k <= max {
            let (e2, a) = add_half_bond_breaking(parameter, e, handler, rule_id, mkasim_id, agent_type, site, k, acc);
            e = e2;
            acc = a;
            k += 1;
        }
        error = e;
    }
    let (site_modif_plus, site_modif_minus, site_bound_modif_minus) = acc;
    // if a quark appears in both, remove them
    let (error, site_bound_modif_plus, site_bound_modif_minus) = clean_bound_modif(
        parameter,
        error,
        common_prefix,
        (quarks.site_modif_bound_plus.clone(), site_bound_modif_plus),
        (quarks.site_modif_bound_minus.clone(), site_bound_modif_minus),
    );
    let mut error = error;
    let mut counter_test_geq = quarks.counter_test_geq.clone();
    let mut counter_test_leq = quarks.counter_test_leq.clone();
    let mut counter_delta_plus = quarks.counter_delta_plus.clone();
    let mut counter_delta_minus = quarks.counter_delta_minus.clone();
    for (site, action) in &rule.actions.translate_counters {
        let pre = &action.precondition;
        let delta = action.increment;
        let (i, t, s) = (site.agent_index, site.agent_type, site.site);
        let (e, a) = match pre.max {
            None => (error, counter_test_geq),
            Some(_) => add_counter(">=", parameter, error, rule_id, i, t, s, counter_test_geq),
        };
        counter_test_geq = a;
        let (e, a) = match pre.min {
            None => (e, counter_test_leq),
            Some(_) => add_counter("<=", parameter, e, rule_id, i, t, s, counter_test_leq),
        };
        counter_test_leq = a;
        let (e, a) = if delta < 0 {
            add_counter("-=", parameter, e, rule_id, i, t, s, counter_delta_minus)
        } else {
            (e, counter_delta_minus)
        };
        counter_delta_minus = a;
        let (e, a) =
            if delta > 0 { add_counter("+=", parameter, e, rule_id, i, t, s, counter_delta_plus) } else { (e, counter_delta_plus) };
        counter_delta_plus = a;
        error = e;
    }
    (
        error,
        Quarks {
            agent_test,
            site_test,
            dead_agent: dead_agents_test,
            dead_sites: dead_sites_test,
            dead_states: dead_states_test,
            dead_agent_minus: dead_agents_minus,
            dead_sites_minus,
            dead_states_minus,
            agent_modif_plus,
            site_modif_plus,
            agent_modif_minus,
            site_modif_minus,
            site_modif_bound_plus: site_bound_modif_plus,
            site_modif_bound_minus: site_bound_modif_minus,
            counter_test_geq,
            counter_test_leq,
            counter_delta_plus,
            counter_delta_minus,
            ..quarks
        },
    )
}

/// `scan_rule_set parameter error handler rules`
fn scan_rule_set(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rules: &NearlyInf<EnrichedRule>,
) -> (Errors, Quarks) {
    let (error, init) = empty_quarks(parameter, error, handler);
    ok(NearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, rule_id, rule: EnrichedRule, quark_maps| {
            misc_sa::trace(parameter, || format!("Rule {rule_id}\n"));
            Ok(scan_rule(parameter, error, handler, rule_id, &rule.e_rule_c_rule, quark_maps))
        },
        rules,
        init,
    ))
}

/// `scan_var_set parameter error handler vars quarks`
fn scan_var_set(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    vars: &NearlyInf<EnrichedVariable>,
    quarks: Quarks,
) -> (Errors, Quarks) {
    ok(NearlyInfImperatif::fold(
        parameter,
        error,
        &mut |parameter, error, var_id, var: EnrichedVariable, quark_maps| {
            let (_, (v, _)) = &var.e_variable;
            misc_sa::trace(parameter, || format!("Var {var_id}\n"));
            Ok(scan_var(parameter, error, handler, var_id, v, quark_maps))
        },
        vars,
        quarks,
    ))
}

/// `quarkify parameters error handler cc_compil`
pub fn quarkify(parameters: &Parameters, error: Errors, handler: &KappaHandler, compil: &Compil) -> (Errors, Quarks) {
    misc_sa::trace(parameters, || "Quarkify\n".to_string());
    let (error, quarks) = scan_rule_set(parameters, error, handler, &compil.rules);
    scan_var_set(parameters, error, handler, &compil.variables, quarks)
}
