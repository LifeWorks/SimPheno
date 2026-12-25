//! Port of core/cflow/kappa_instantiation.ml (module `Cflow_linker`, the
//! `K` of `S.PH.B.PB.CI.Po.K`): accessors on concrete agents and sites,
//! `build_grid`, `level_of_event`, and the trace transformations
//! `disambiguate`, `clean_events`, `split_init`, `fill_siphon`.
//!
//! Faithfulness points:
//! - `split_init` folds over the reversed trace, prepending: the initial
//!   steps split out of one `Init` come out in the *reverse* order of the
//!   agent creations, preceded by the left-over `Init` (actions on agents
//!   that are not created), if any. `fill_siphon` folds forward and
//!   reverses at the end: there the split steps keep the creation order and
//!   the left-over comes last.
//! - `convert_init`: fixed upstream bug UB-68 (dev/oracle/known_diffs/
//!   UB-68.patch): a `Bind` goes with the agents of both its sites and a
//!   `Remove` with its agent (OCaml raised `Failure "Problematic initial
//!   event"` on any `Init` with a creation and a `Bind`/`Remove`). An
//!   action goes with the first created agent (in creation order) it is
//!   about; an agent with a `Bind`, `Bind_to` or `Remove` is not standalone.
//!   The partition per created agent is done with one grouping pass
//!   (linear) instead of OCaml's repeated partitions (quadratic); a second
//!   creation of an already split agent id gets an empty `Init []`, as in
//!   OCaml.
//! - `fill_siphon` raises `Assert_failure` (lines 520/556) on `Subs` and
//!   `Dummy` steps.
//! - `disambiguate`'s renaming applies the mapping *before* the step to its
//!   tests, side effects and removals, and the mapping *after* the step to
//!   its other actions (`subst_map2_agent_in_concrete_event`).
//! - The sets of agent ids folded over (`AgentIdSet.fold`) are visited in
//!   increasing order.

use std::rc::Rc;
use crate::causal::{self, Grid};
use crate::cflow_handler::{self, Handler, Parameter};
use crate::priority::{self, Level, Priorities};
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers::Logger;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::story_profiling::LogInfo;
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::{Action, BindingState, Event, Site, Test};
use kappa_trace::{self as trace, EventKind as TraceEventKind, Step};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// `debug_mode`
pub const DEBUG_MODE: bool = false;

/// `agent_id`
pub type AgentId = usize;

/// `AgentIdSet` (`Mods.IntSet`)
pub type AgentIdSet = Set<AgentId>;

/// `internal_state`
pub type InternalState = usize;

/// `side_effect`
pub type SideEffect = Vec<Site<Agent>>;

/// `empty_side_effect`
pub fn empty_side_effect() -> SideEffect {
    Vec::new()
}

/// `agent_name_of_binding_type`
pub fn agent_name_of_binding_type(x: (usize, usize)) -> usize {
    x.0
}
/// `site_name_of_binding_type`
pub fn site_name_of_binding_type(x: (usize, usize)) -> usize {
    x.1
}
/// `agent_id_of_agent`
pub fn agent_id_of_agent(x: &Agent) -> AgentId {
    x.0
}
/// `agent_name_of_agent`
pub fn agent_name_of_agent(x: &Agent) -> usize {
    x.1
}
/// `agent_of_site`
pub fn agent_of_site(x: &Site<Agent>) -> Agent {
    x.0
}
/// `agent_id_of_site`
pub fn agent_id_of_site(x: &Site<Agent>) -> AgentId {
    (x.0).0
}
/// `agent_name_of_site`
pub fn agent_name_of_site(x: &Site<Agent>) -> usize {
    (x.0).1
}
/// `site_name_of_site`
pub fn site_name_of_site(x: &Site<Agent>) -> usize {
    x.1
}

/// `get_time_of_refined_step`
pub fn get_time_of_refined_step(x: &Step) -> Option<f64> {
    trace::simulation_info_of_step(x).map(|a| a.story_time)
}

/// `get_id_of_refined_step`
pub fn get_id_of_refined_step(x: &Step) -> Option<i64> {
    trace::simulation_info_of_step(x).map(|a| a.story_event)
}

// ---------------------------------------------------------------------------
// agent substitutions (Instantiation.subst_map*_agent_in_concrete_*)
// ---------------------------------------------------------------------------

fn sa(f: &dyn Fn(usize) -> usize, a: &Agent) -> Agent {
    (f(a.0), a.1)
}

fn ss(f: &dyn Fn(usize) -> usize, s: &Site<Agent>) -> Site<Agent> {
    (sa(f, &s.0), s.1)
}

fn subst_test(f: &dyn Fn(usize) -> usize, t: &Test<Agent>) -> Test<Agent> {
    match t {
        Test::IsHere(a) => Test::IsHere(sa(f, a)),
        Test::HasInternal(s, i) => Test::HasInternal(ss(f, s), *i),
        Test::IsFree(s) => Test::IsFree(ss(f, s)),
        Test::IsBound(s) => Test::IsBound(ss(f, s)),
        Test::HasBindingType(s, b) => Test::HasBindingType(ss(f, s), *b),
        Test::IsBoundTo(s1, s2) => Test::IsBoundTo(ss(f, s1), ss(f, s2)),
    }
}

/// `subst_map2_agent_in_action f f'` (`Remove` uses `f`, the others `f'`)
fn subst_action2(f: &dyn Fn(usize) -> usize, f2: &dyn Fn(usize) -> usize, a: &Action<Agent>) -> Action<Agent> {
    match a {
        Action::Create(ag, l) => Action::Create(sa(f2, ag), l.clone()),
        Action::ModInternal(s, i) => Action::ModInternal(ss(f2, s), *i),
        Action::Bind(s1, s2) => Action::Bind(ss(f2, s1), ss(f2, s2)),
        Action::BindTo(s1, s2) => Action::BindTo(ss(f2, s1), ss(f2, s2)),
        Action::Free(s) => Action::Free(ss(f2, s)),
        Action::Remove(ag) => Action::Remove(sa(f, ag)),
    }
}

fn subst_side_effect(f: &dyn Fn(usize) -> usize, x: &(Site<Agent>, BindingState<Agent>)) -> (Site<Agent>, BindingState<Agent>) {
    let b = match x.1 {
        BindingState::BoundTo(s) => BindingState::BoundTo(ss(f, &s)),
        b => b,
    };
    (ss(f, &x.0), b)
}

fn subst_tests(f: &dyn Fn(usize) -> usize, tests: &[Vec<Test<Agent>>]) -> Vec<Vec<Test<Agent>>> {
    tests.iter().map(|l| l.iter().map(|t| subst_test(f, t)).collect()).collect()
}

/// `subst_map2_agent_in_concrete_event f f' e`
fn subst_event2(f: &dyn Fn(usize) -> usize, f2: &dyn Fn(usize) -> usize, e: &Event<Agent>) -> Event<Agent> {
    Event {
        tests: subst_tests(f, &e.tests),
        actions: e.actions.iter().map(|a| subst_action2(f, f2, a)).collect(),
        side_effects_src: e.side_effects_src.iter().map(|x| subst_side_effect(f, x)).collect(),
        side_effects_dst: e.side_effects_dst.iter().map(|s| ss(f, s)).collect(),
        connectivity_tests: e.connectivity_tests.iter().map(|t| subst_test(f, t)).collect(),
    }
}

// ---------------------------------------------------------------------------
// build_grid
// ---------------------------------------------------------------------------

/// `build_grid list bool handler`: the causal grid of a trace whose steps
/// come with their side effects. With `bool = false` the side effects of
/// the steps since the last event are accumulated into the next one.
pub fn build_grid(list: &[(Step, SideEffect)], bool: bool, handler: &Handler) -> Result<Grid, Exn> {
    let env = &*handler.env;
    let mut grid = causal::empty_grid();
    // the accumulated side effects (OCaml list order)
    let mut side_effect: SideEffect = Vec::new();
    let mut counter: i64 = 1;
    let mut subs: BTreeMap<usize, usize> = BTreeMap::new();
    // `maybe_side_effect` on a step's side effects
    let maybe = |side_effect: &SideEffect, side: &[Site<Agent>], se: Vec<Site<Agent>>| -> Vec<Site<Agent>> {
        if bool {
            se
        } else {
            let mut v: Vec<Site<Agent>> = side_effect.iter().rev().copied().collect();
            v.extend_from_slice(side);
            v
        }
    };
    for (k, side) in list {
        let translate = |y: usize| subs.get(&y).copied().unwrap_or(y);
        match k {
            Step::Rule(_, event, _) | Step::Pert(_, event, _) => {
                let mut event2 = subst_event2(&translate, &translate, event);
                let dst = std::mem::take(&mut event2.side_effects_dst);
                event2.side_effects_dst = maybe(&side_effect, side, dst);
                let kind = if let Step::Pert(id, _, _) = k {
                    TraceEventKind::Pert(id.clone())
                } else {
                    TraceEventKind::Rule(rule_id_of_step(k))
                };
                causal::record(kind, &event2, counter, env, &mut grid)?;
                side_effect = Vec::new();
                counter += 1;
                subs = BTreeMap::new();
            }
            Step::Obs(id, tests, _) => {
                let tests2 = subst_tests(&translate, tests);
                causal::record_obs(id, &tests2, &side_effect, counter, &mut grid)?;
                let new_se = maybe(&side_effect, side, Vec::new());
                side_effect = new_se;
                counter += 1;
                subs = BTreeMap::new();
            }
            Step::Subs(a, b) => {
                subs.insert(*a, *b);
            }
            Step::Init(actions) => {
                let actions2: Vec<Action<Agent>> = actions.iter().map(|a| subst_action2(&translate, &translate, a)).collect();
                let lbl = trace::creation_of_actions(|a: &Agent| a.1, &actions2);
                causal::record_init(lbl, &actions2, counter, env, &mut grid)?;
                counter += 1;
                subs = BTreeMap::new();
            }
            Step::Dummy(_) => {
                side_effect = maybe(&side_effect, side, Vec::new());
            }
        }
    }
    Ok(grid)
}

fn rule_id_of_step(k: &Step) -> usize {
    match k {
        Step::Rule(id, _, _) => *id,
        _ => 0,
    }
}

/// `clean_events`: drops the `Dummy` and `Subs` steps
pub fn clean_events(l: Vec<Step>) -> Vec<Step> {
    l.into_iter()
        .filter(|s| match s {
            Step::Rule(..) | Step::Pert(..) | Step::Obs(..) | Step::Init(_) => true,
            Step::Dummy(_) | Step::Subs(..) => false,
        })
        .collect()
}

/// `print_side_effect log`
pub fn print_side_effect(log: &Logger, l: &[Site<Agent>]) {
    for ((a, _), b) in l {
        lfprintf!(log, "(%i,%i),", *a as i64, *b as i64);
    }
}

/// `side_effect_of_list`
pub fn side_effect_of_list(l: Vec<Site<Agent>>) -> SideEffect {
    l
}

/// `level_of_event priority_opt parameter handler log_info error e set`
pub fn level_of_event(
    priority_opt: Option<&Priorities>,
    parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    e: &Step,
    set: &dyn Fn(AgentId) -> bool,
) -> (Errors, LogInfo, Level) {
    let from_param = cflow_handler::get_priorities(parameter);
    let priorities = match (priority_opt, from_param.as_ref()) {
        (None, None) => return (error, log_info, priority::HIGHEST),
        (Some(p), _) | (None, Some(p)) => p,
    };
    match e {
        Step::Obs(..) => (error, log_info, priorities.other_events),
        Step::Rule(..) | Step::Pert(..) => {
            let (actions, _) = trace::actions_of_step(e);
            let mut priority = priorities.other_events;
            for a in actions {
                match a {
                    Action::Create(ag, _) => {
                        if !set(agent_id_of_agent(ag)) {
                            priority = priority::min_level(priority, priorities.creation);
                        }
                    }
                    Action::Remove(_) => priority = priority::min_level(priority, priorities.removal),
                    Action::ModInternal(..) => {}
                    Action::Free(_) => priority = priority::min_level(priority, priorities.unbinding),
                    Action::Bind(..) | Action::BindTo(..) => {}
                }
            }
            (error, log_info, priority)
        }
        Step::Dummy(_) | Step::Subs(..) | Step::Init(_) => (error, log_info, priorities.substitution),
    }
}

/// `subs_agent_in_event mapping mapping'`: `mapping` before the event
/// (including the agents to be removed), `mapping'` after it (including
/// the agents to be created)
fn subs_agent_in_event(mapping: &Map<usize, usize>, mapping2: &Map<usize, usize>, step: Step) -> Step {
    let f = |x: usize| mapping.find_option(&x).copied().unwrap_or(x);
    let f2 = |x: usize| mapping2.find_option(&x).copied().unwrap_or(x);
    match step {
        Step::Rule(a, event, info) => Step::Rule(a, Rc::new(subst_event2(&f, &f2, &event)), info),
        Step::Pert(a, event, info) => Step::Pert(a, Rc::new(subst_event2(&f, &f2, &event)), info),
        Step::Obs(a, b, c) => Step::Obs(a, Rc::new(subst_tests(&f, &b)), c),
        Step::Init(b) => Step::Init(Rc::new(b.iter().map(|x| subst_action2(&f2, &f2, x)).collect())),
        s @ (Step::Dummy(_) | Step::Subs(..)) => s,
    }
}

/// `disambiguate event_list`: renames the agents so that no agent id is
/// created twice
pub fn disambiguate(event_list: Vec<Step>) -> Vec<Step> {
    let mut max_id: usize = 0;
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut mapping: Map<usize, usize> = Map::empty();
    let mut out = Vec::with_capacity(event_list.len());
    for event in event_list {
        let mut mapping2 = mapping.clone();
        for x in trace::creation_of_step(&event) {
            if used.contains(&x) {
                max_id += 1;
                used.insert(max_id);
                mapping2 = mapping2.add(x, max_id);
            } else {
                max_id = max_id.max(x);
                used.insert(x);
            }
        }
        out.push(subs_agent_in_event(&mapping, &mapping2, event));
        mapping = mapping2;
    }
    out
}

/// `agent_info`
#[derive(Debug, Clone)]
struct AgentInfo {
    initial_step: Step,
    internal_states: BTreeMap<usize, InternalState>,
    bound_sites: BTreeSet<usize>,
    sites_with_wrong_internal_state: BTreeSet<usize>,
}

type Remanent = BTreeMap<AgentId, AgentInfo>;

/// The agent ids an initial action is about (the predicate of OCaml's
/// `extract_agent`; `Bind_to` only for its first site)
fn init_action_agents(a: &Action<Agent>) -> [Option<AgentId>; 2] {
    match a {
        Action::Create((id, _), _) | Action::Remove((id, _)) => [Some(*id), None],
        Action::ModInternal(((id, _), _), _) | Action::Free(((id, _), _)) | Action::BindTo(((id, _), _), _) => {
            [Some(*id), None]
        }
        Action::Bind(((id1, _), _), ((id2, _), _)) => [Some(*id1), Some(*id2)],
    }
}

/// `convert_init remanent step_list action_list`: pushes (OCaml `::`) the
/// split initial steps onto `acc` (whose head is its last element)
fn convert_init(remanent: &mut Remanent, acc: &mut Vec<Step>, action_list: &[Action<Agent>]) -> Result<(), Exn> {
    // the rank of each created agent (its first creation)
    let mut rank: HashMap<AgentId, usize> = HashMap::new();
    for a in action_list {
        if let Action::Create((id, _), _) = a {
            let r = rank.len();
            rank.entry(*id).or_insert(r);
        }
    }
    // the actions of each agent, in order: an action goes with the created
    // agent of lowest rank it is about
    let mut groups: HashMap<AgentId, Vec<usize>> = HashMap::new();
    for (i, a) in action_list.iter().enumerate() {
        let owner = init_action_agents(a).into_iter().flatten().filter_map(|id| rank.get(&id).map(|r| (*r, id))).min();
        if let Some((_, id)) = owner {
            groups.entry(id).or_default().push(i);
        }
    }
    let mut taken = vec![false; action_list.len()];
    for a in action_list {
        if let Action::Create((id, _), site_list) = a {
            let this: Vec<Action<Agent>> = match groups.remove(id) {
                Some(ix) => ix
                    .into_iter()
                    .map(|i| {
                        taken[i] = true;
                        action_list[i].clone()
                    })
                    .collect(),
                None => Vec::new(),
            };
            let standalone = this
                .iter()
                .all(|x| matches!(x, Action::Create(..) | Action::Free(_) | Action::ModInternal(..)));
            let this = Step::Init(Rc::new(this));
            if standalone {
                let mut map = BTreeMap::new();
                for (s, u) in site_list {
                    if let Some(u) = u {
                        map.insert(*s, *u);
                    }
                }
                remanent.insert(
                    *id,
                    AgentInfo {
                        initial_step: this.clone(),
                        internal_states: map,
                        bound_sites: BTreeSet::new(),
                        sites_with_wrong_internal_state: BTreeSet::new(),
                    },
                );
            }
            acc.push(this);
        }
    }
    let soup: Vec<Action<Agent>> =
        action_list.iter().zip(taken).filter(|(_, t)| !*t).map(|(a, _)| a.clone()).collect();
    if !soup.is_empty() {
        acc.push(Step::Init(Rc::new(soup)));
    }
    Ok(())
}

fn as_init(restriction_map: &Map<AgentId, Set<usize>>, agid: AgentId, agent_info: &AgentInfo) -> bool {
    match restriction_map.find_option(&agid) {
        None => true,
        Some(restriction) => {
            !agent_info.bound_sites.iter().any(|s| restriction.mem(s))
                && !agent_info.sites_with_wrong_internal_state.iter().any(|s| restriction.mem(s))
        }
    }
}

fn mod_site(
    restriction_map: &Map<AgentId, Set<usize>>,
    site: &Site<Agent>,
    state: InternalState,
    remanent: &mut Remanent,
    set: &mut BTreeSet<AgentId>,
) {
    let agid = agent_id_of_site(site);
    let s_name = site_name_of_site(site);
    let Some(ag_info) = remanent.get_mut(&agid) else { return };
    let Some(state_ref) = ag_info.internal_states.get(&s_name).copied() else { return };
    if state_ref == state {
        // back to the original internal state
        if ag_info.sites_with_wrong_internal_state.remove(&s_name) && as_init(restriction_map, agid, ag_info) {
            set.insert(agid);
        }
    } else if !ag_info.sites_with_wrong_internal_state.contains(&s_name) {
        // no longer the default state
        ag_info.sites_with_wrong_internal_state.insert(s_name);
        if !as_init(restriction_map, agid, ag_info) {
            set.remove(&agid);
        }
    }
}

fn unbind(
    restriction_map: &Map<AgentId, Set<usize>>,
    site: &Site<Agent>,
    remanent: &mut Remanent,
    set: &mut BTreeSet<AgentId>,
) {
    let agid = agent_id_of_site(site);
    let s_name = site_name_of_site(site);
    let Some(ag_info) = remanent.get_mut(&agid) else { return };
    if ag_info.bound_sites.remove(&s_name) && as_init(restriction_map, agid, ag_info) {
        set.insert(agid);
    }
}

fn bind(
    restriction_map: &Map<AgentId, Set<usize>>,
    site: &Site<Agent>,
    remanent: &mut Remanent,
    set: &mut BTreeSet<AgentId>,
) {
    let agid = agent_id_of_site(site);
    let s_name = site_name_of_site(site);
    let Some(ag_info) = remanent.get_mut(&agid) else { return };
    if ag_info.bound_sites.insert(s_name) && !as_init(restriction_map, agid, ag_info) {
        set.remove(&agid);
    }
}

/// `split_init refined_step_list`: one initial step per created agent
pub fn split_init(refined_step_list: Vec<Step>) -> Result<Vec<Step>, Exn> {
    let mut remanent: Remanent = BTreeMap::new();
    let mut acc: Vec<Step> = Vec::with_capacity(refined_step_list.len());
    for refined_step in refined_step_list.into_iter().rev() {
        match refined_step {
            Step::Init(init) => convert_init(&mut remanent, &mut acc, &init)?,
            s => acc.push(s),
        }
    }
    acc.reverse();
    Ok(acc)
}

fn add_in_scope(site: &Site<Agent>, scope: Map<AgentId, Set<usize>>) -> Map<AgentId, Set<usize>> {
    let agid = agent_id_of_site(site);
    let s_name = site_name_of_site(site);
    let old_set = scope.find_default(Set::empty(), &agid);
    if old_set.mem(&s_name) {
        scope
    } else {
        scope.add(agid, old_set.add(s_name))
    }
}

fn deal_with_tests(tests: &[Vec<Test<Agent>>], mut scope: Map<AgentId, Set<usize>>) -> Map<AgentId, Set<usize>> {
    for l in tests {
        for x in l {
            scope = match x {
                Test::IsHere(_) => scope,
                Test::IsBound(site) | Test::IsFree(site) | Test::HasBindingType(site, _) | Test::HasInternal(site, _) => {
                    add_in_scope(site, scope)
                }
                Test::IsBoundTo(site1, site2) => add_in_scope(site1, add_in_scope(site2, scope)),
            };
        }
    }
    scope
}

fn fill_siphon_assert_failure(line: u32, c0: u32, c1: u32) -> Exn {
    Exn::Other(format!(
        "File \"core/cflow/kappa_instantiation.ml\", line {line}, characters {c0}-{c1}: Assertion failed"
    ))
}

/// `fill_siphon refined_step_list`: re-inserts the initial state of an
/// agent after each event that brings it back into it (siphons)
pub fn fill_siphon(refined_step_list: Vec<Step>) -> Result<Vec<Step>, Exn> {
    // the scope of each step: the sites tested by the later steps
    let n = refined_step_list.len();
    let mut scopes: Vec<Map<AgentId, Set<usize>>> = Vec::with_capacity(n);
    let mut scope: Map<AgentId, Set<usize>> = Map::empty();
    for refined_step in refined_step_list.iter().rev() {
        match refined_step {
            Step::Init(_) => scopes.push(scope.clone()),
            Step::Rule(_, event, _) | Step::Pert(_, event, _) => {
                scopes.push(scope.clone());
                scope = deal_with_tests(&event.tests, scope);
            }
            Step::Obs(_, tests, _) => {
                scopes.push(scope.clone());
                scope = deal_with_tests(tests, scope);
            }
            Step::Subs(..) | Step::Dummy(_) => return Err(fill_siphon_assert_failure(520, 44, 50)),
        }
    }
    scopes.reverse();
    let mut remanent: Remanent = BTreeMap::new();
    let mut acc: Vec<Step> = Vec::with_capacity(n);
    for (refined_step, scope) in refined_step_list.into_iter().zip(scopes) {
        match refined_step {
            Step::Init(init) => convert_init(&mut remanent, &mut acc, &init)?,
            Step::Rule(_, ref event, _) | Step::Pert(_, ref event, _) => {
                let mut set: BTreeSet<AgentId> = BTreeSet::new();
                for a in &event.actions {
                    match a {
                        Action::Create(..) | Action::Remove(_) => {}
                        Action::ModInternal(site, state) => mod_site(&scope, site, *state, &mut remanent, &mut set),
                        Action::Bind(site1, site2) | Action::BindTo(site1, site2) => {
                            bind(&scope, site2, &mut remanent, &mut set);
                            bind(&scope, site1, &mut remanent, &mut set);
                        }
                        Action::Free(site) => unbind(&scope, site, &mut remanent, &mut set),
                    }
                }
                for site in event.side_effects_dst.iter().rev() {
                    unbind(&scope, site, &mut remanent, &mut set);
                }
                acc.push(refined_step);
                for id in &set {
                    if let Some(x) = remanent.get(id) {
                        acc.push(x.initial_step.clone());
                    }
                }
            }
            s @ Step::Obs(..) => acc.push(s),
            Step::Subs(..) | Step::Dummy(_) => return Err(fill_siphon_assert_failure(556, 50, 56)),
        }
    }
    Ok(acc)
}

/// `agent_id_in_obs parameter handler info error step`: the agents tested
/// present by an observable
pub fn agent_id_in_obs(
    _parameter: &Parameter,
    _handler: &Handler,
    info: LogInfo,
    error: Errors,
    step: &Step,
) -> (Errors, LogInfo, AgentIdSet) {
    match step {
        Step::Subs(..) | Step::Rule(..) | Step::Pert(..) | Step::Init(_) | Step::Dummy(_) => (error, info, Set::empty()),
        Step::Obs(_, tests, _) => {
            let mut l = Set::empty();
            for t in tests.iter().flatten() {
                if let Test::IsHere(x) = t {
                    l = l.add(agent_id_of_agent(x));
                }
            }
            (error, info, l)
        }
    }
}
