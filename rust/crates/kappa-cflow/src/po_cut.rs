//! Port of core/cflow/po_cut.ml (module `Po_cut`, the `Po` of
//! `S.PH.B.PB.CI.Po`): removal of the events that are concurrent to the
//! observables (a backward sweep keeping the events that act on a predicate
//! tested by a kept later event).
//!
//! `cut_step` decides whether to keep an event with the "seen" set it
//! received (OCaml's `keep`/`keep2` close over it before the created
//! predicates are removed from the shadowing `seen`).
//!
//! The set of "seen" predicates is a `SetMap` set in OCaml; only `mem`,
//! `add` and `remove` are used, so its shape is unobservable and a
//! `BTreeSet` stands in for it.

use crate::cflow_handler::{Handler, Parameter};
use crate::kappa_instantiation as k;
use crate::predicate_maps::PredicateInfo;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::story_profiling::LogInfo;
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::{Action, Site, Test};
use kappa_trace::{self as trace, Step};
use std::collections::BTreeSet;

fn create_predicates(ag: &Agent, interface: &[(usize, Option<usize>)]) -> Vec<PredicateInfo> {
    // fold_left prepending onto [Here ag_id]: the result is reversed
    let ag_id = k::agent_id_of_agent(ag);
    let mut v = vec![PredicateInfo::Here(ag_id)];
    for (s_id, opt) in interface {
        v.push(PredicateInfo::BoundSite(ag_id, *s_id));
        if opt.is_some() {
            v.push(PredicateInfo::InternalState(ag_id, *s_id));
        }
    }
    v.reverse();
    v
}

/// `created_predicates_of_action`
pub fn created_predicates_of_action(action: &Action<Agent>) -> Vec<PredicateInfo> {
    match action {
        Action::Create(ag, interface) => create_predicates(ag, interface),
        Action::Bind(..) | Action::BindTo(..) | Action::Remove(_) | Action::Free(_) | Action::ModInternal(..) => {
            Vec::new()
        }
    }
}

fn bound_site(s: &Site<Agent>) -> PredicateInfo {
    PredicateInfo::BoundSite(k::agent_id_of_site(s), k::site_name_of_site(s))
}

/// `predicates_of_action`
pub fn predicates_of_action(action: &Action<Agent>) -> Vec<PredicateInfo> {
    match action {
        Action::Create(ag, interface) => create_predicates(ag, interface),
        Action::ModInternal(site, _) => {
            vec![PredicateInfo::InternalState(k::agent_id_of_site(site), k::site_name_of_site(site))]
        }
        Action::BindTo(s1, s2) | Action::Bind(s1, s2) => vec![bound_site(s1), bound_site(s2)],
        Action::Free(s) => vec![bound_site(s)],
        Action::Remove(_) => Vec::new(),
    }
}

/// `predicates_of_test`
pub fn predicates_of_test(test: &Test<Agent>) -> Vec<PredicateInfo> {
    match test {
        Test::IsHere(agent) => vec![PredicateInfo::Here(k::agent_id_of_agent(agent))],
        Test::HasInternal(site, _) => {
            vec![PredicateInfo::InternalState(k::agent_id_of_site(site), k::site_name_of_site(site))]
        }
        Test::IsFree(s) | Test::IsBound(s) | Test::HasBindingType(s, _) => vec![bound_site(s)],
        Test::IsBoundTo(s1, s2) => vec![bound_site(s1), bound_site(s2)],
    }
}

/// `predicates_of_side_effects`
pub fn predicates_of_side_effects(sides: &[Site<Agent>]) -> Vec<PredicateInfo> {
    sides.iter().map(|((ag_id, _), s_id)| PredicateInfo::BoundSite(*ag_id, *s_id)).collect()
}

/// `on_the_fly_state`: the seen predicates, the kept events (an OCaml list
/// built by prepending: stored in push order, the head is the last
/// element), the number of cut events
#[derive(Debug, Clone, Default)]
pub struct OnTheFlyState {
    seen: BTreeSet<PredicateInfo>,
    kept: Vec<Step>,
    n_cut: i64,
}

/// `init_cut`
pub fn init_cut() -> OnTheFlyState {
    OnTheFlyState::default()
}

/// `finalize_cut`: the kept events (in list order) and the number of cut
/// events
pub fn finalize_cut(state: OnTheFlyState) -> (Vec<Step>, i64) {
    let mut kept = state.kept;
    kept.reverse();
    (kept, state.n_cut)
}

/// `cut_step state event` (events are fed from the last one)
pub fn cut_step(state: OnTheFlyState, event: Step) -> OnTheFlyState {
    let OnTheFlyState { mut seen, mut kept, n_cut } = state;
    let (action_list, _) = trace::actions_of_step(&event);
    // `keep`/`keep2` are closures over the `seen` of the arguments: they
    // test the predicates *before* the created ones are removed
    let keep = action_list.iter().any(|a| predicates_of_action(a).iter().any(|p| seen.contains(p)));
    let side_preds = predicates_of_side_effects(trace::side_effects_of_step(&event));
    let keep2 = side_preds.iter().any(|p| seen.contains(p));
    for action in action_list {
        for elt in created_predicates_of_action(action) {
            seen.remove(&elt);
        }
    }
    if trace::step_is_obs(&event) || keep || keep2 {
        for test in trace::tests_of_step(&event) {
            for p in predicates_of_test(&test) {
                seen.insert(p);
            }
        }
        for p in side_preds {
            seen.insert(p);
        }
        kept.push(event);
        OnTheFlyState { seen, kept, n_cut }
    } else {
        OnTheFlyState { seen, kept, n_cut: n_cut + 1 }
    }
}

/// `cut_rev_trace rev_event_list` (the events in reverse order): the kept
/// events in the right order, and the number of cut events
pub fn cut_rev_trace(rev_event_list: Vec<Step>) -> (Vec<Step>, i64) {
    let mut state = init_cut();
    for e in rev_event_list {
        state = cut_step(state, e);
    }
    finalize_cut(state)
}

/// `cut parameter handler info error event_list`
pub fn cut(
    _parameter: &Parameter,
    _handler: &Handler,
    info: LogInfo,
    error: Errors,
    event_list: Vec<Step>,
) -> (Errors, LogInfo, (Vec<Step>, i64)) {
    let mut rev = event_list;
    rev.reverse();
    let trace = cut_rev_trace(rev);
    (error, info, trace)
}
