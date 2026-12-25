//! Port of core/cflow/pseudo_inverse.ml (module `Pseudo_inv`, the `CI` of
//! `S.PH.B.PB.CI`): removal of pairs of pseudo-inverse events (an event
//! that exactly undoes the previous modification of every predicate it
//! modifies).
//!
//! Faithfulness points:
//! - The blackboard's `steps_by_column` *is* the handler's mutable
//!   `QPredicateMap` (shared): `add_step`, `clean` and `pop` update it in
//!   place, including the `clean` calls inside the `List.for_all` checks
//!   whose returned blackboard OCaml discards (the array was mutated
//!   anyway). The short-circuit order of `&&`/`for_all` is kept, so the same
//!   columns are cleaned. At the end the columns of every agent the trace
//!   touched are recycled (fixed upstream bug UB-67, dev/oracle/known_diffs/
//!   UB-67.patch: OCaml recycled only the agents created in the trace, so
//!   the others leaked their entries into the next call).
//! - The per-event arrays are mutable `DynArray`s, also updated in place.
//! - `pop` raises `Exit` when a predicate of the popped event has no column.

use crate::cflow_handler::{self, Handler, Parameter, StepsByColumn};
use crate::kappa_instantiation as k;
use crate::predicate_maps::{string_of_predicate_info, PredicateInfo, PredicateValue, QPredicateMap};
use kappa_ds::dyn_array::DynArray;
use kappa_logging::exn::Exn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::plist::PList;
use kappa_params::story_profiling::LogInfo;
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::{Action, Test};
use kappa_trace::{self as trace, Step};
use std::collections::BTreeMap;

/// `step_id`
pub type StepId = i64;

/// A column entry: step id, value of the predicate after the step, whether
/// the step modifies it
type Entry = (StepId, PredicateValue, bool);
type Column = PList<Entry>;

/// `string_of_predicate_value`
pub fn string_of_predicate_value(pi: &PredicateValue) -> String {
    match *pi {
        PredicateValue::InternalStateIs(s) => (s as i64).to_string(),
        PredicateValue::Undefined => "#Undef".to_string(),
        PredicateValue::Present => "#Here".to_string(),
        PredicateValue::Free => "#Free".to_string(),
        PredicateValue::BoundTo(ag, agent_name, s) => {
            format!("Bound_to {} {} {}", ag as i64, agent_name as i64, s as i64)
        }
    }
}

/// `pseudo_inv_blackboard`
struct Blackboard {
    steps_by_column: StepsByColumn,
    nsteps: StepId,
    predicates_of_event: DynArray<Vec<PredicateInfo>>,
    is_remove_action: DynArray<bool>,
    modified_predicates_of_event: DynArray<i64>,
    has_mod_without_test: DynArray<bool>,
    event: DynArray<Option<Step>>,
    agent_list: Vec<usize>,
}

fn init_blackboard(n_steps: usize, handler: &Handler) -> Blackboard {
    Blackboard {
        steps_by_column: cflow_handler::get_predicate_map(handler).clone(),
        nsteps: -1,
        predicates_of_event: DynArray::make(n_steps, Vec::new()),
        is_remove_action: DynArray::make(n_steps, false),
        has_mod_without_test: DynArray::make(n_steps, false),
        modified_predicates_of_event: DynArray::make(n_steps, 0),
        event: DynArray::make(n_steps, None),
        agent_list: Vec::new(),
    }
}

/// `A.get` of a step id (`Invalid_argument "index out of bounds"` for a
/// negative one)
fn idx(i: StepId) -> Result<usize, Exn> {
    usize::try_from(i).map_err(|_| Exn::InvalidArgument("index out of bounds".into()))
}

/// `predicates_of_action`: (predicate, value) list, created predicates,
/// is a removal, is a creation
fn predicates_of_action(
    blackboard: &mut Blackboard,
    action: &Action<Agent>,
) -> (Vec<(PredicateInfo, PredicateValue)>, Vec<PredicateInfo>, bool, bool) {
    match action {
        Action::Create(ag, interface) => {
            let ag_id = k::agent_id_of_agent(ag);
            let predicate_id = PredicateInfo::Here(ag_id);
            // fold_left prepending: built forward, reversed at the end
            let mut list1 = vec![(predicate_id, PredicateValue::Present)];
            let mut list2 = vec![predicate_id];
            for (s_id, opt) in interface {
                let p = PredicateInfo::BoundSite(ag_id, *s_id);
                list1.push((p, PredicateValue::Free));
                list2.push(p);
                if let Some(x) = opt {
                    let p = PredicateInfo::InternalState(ag_id, *s_id);
                    list1.push((p, PredicateValue::InternalStateIs(*x)));
                    list2.push(p);
                }
            }
            list1.reverse();
            list2.reverse();
            blackboard.agent_list.push(ag_id);
            (list1, list2, false, true)
        }
        Action::ModInternal(site, int) => {
            let p = PredicateInfo::InternalState(k::agent_id_of_site(site), k::site_name_of_site(site));
            (vec![(p, PredicateValue::InternalStateIs(*int))], Vec::new(), false, false)
        }
        Action::BindTo(s1, s2) => {
            let p1 = PredicateInfo::BoundSite(k::agent_id_of_site(s1), k::site_name_of_site(s1));
            let v = PredicateValue::BoundTo(k::agent_id_of_site(s2), k::agent_name_of_site(s2), k::site_name_of_site(s2));
            (vec![(p1, v)], Vec::new(), false, false)
        }
        Action::Bind(s1, s2) => {
            let p1 = PredicateInfo::BoundSite(k::agent_id_of_site(s1), k::site_name_of_site(s1));
            let p2 = PredicateInfo::BoundSite(k::agent_id_of_site(s2), k::site_name_of_site(s2));
            let v1 = PredicateValue::BoundTo(k::agent_id_of_site(s2), k::agent_name_of_site(s2), k::site_name_of_site(s2));
            let v2 = PredicateValue::BoundTo(k::agent_id_of_site(s1), k::agent_name_of_site(s1), k::site_name_of_site(s1));
            (vec![(p1, v1), (p2, v2)], Vec::new(), false, false)
        }
        Action::Free(s) => {
            let p = PredicateInfo::BoundSite(k::agent_id_of_site(s), k::site_name_of_site(s));
            (vec![(p, PredicateValue::Free)], Vec::new(), false, false)
        }
        Action::Remove(ag) => {
            let p = PredicateInfo::Here(k::agent_id_of_agent(ag));
            (vec![(p, PredicateValue::Undefined)], Vec::new(), true, false)
        }
    }
}

fn no_remove(blackboard: &Blackboard, eid: StepId) -> Result<bool, Exn> {
    Ok(!*blackboard.is_remove_action.get(idx(eid)?))
}

fn same_length(blackboard: &Blackboard, eid1: StepId, eid2: StepId) -> Result<bool, Exn> {
    Ok(*blackboard.has_mod_without_test.get(idx(eid1)?)
        || *blackboard.has_mod_without_test.get(idx(eid2)?)
        || blackboard.modified_predicates_of_event.get(idx(eid1)?)
            == blackboard.modified_predicates_of_event.get(idx(eid2)?))
}

/// `clean t column blackboard`: drops the popped non-modifying entries
/// right after the head of the column (updating the shared map in place)
fn clean(t: &PredicateInfo, column: Column, blackboard: &Blackboard) -> Result<Column, Exn> {
    let (head, tail) = match (column.head(), column.tail()) {
        (Some(h), Some(tl)) => (*h, tl.clone()),
        _ => return Ok(column),
    };
    let mut list = tail;
    let mut bool = false;
    while let Some(&(eid, _, false)) = list.head() {
        if eid == -1 {
            break;
        }
        match blackboard.event.get(idx(eid)?) {
            None => {
                let next = list.tail().cloned().unwrap_or_default();
                list = next;
                bool = true;
            }
            Some(_) => break,
        }
    }
    if bool {
        let column = list.cons(head);
        blackboard.steps_by_column.borrow_mut().add(*t, column.clone());
        Ok(column)
    } else {
        Ok(column)
    }
}

fn find_column(blackboard: &Blackboard, p: &PredicateInfo) -> Column {
    blackboard.steps_by_column.borrow().find_default(PList::new(), p)
}

/// The first three entries of a column
fn first3(c: &Column) -> (Option<Entry>, Option<Entry>, Option<Entry>) {
    let mut it = c.iter();
    let a = it.next().copied();
    let b = it.next().copied();
    let d = it.next().copied();
    (a, b, d)
}

fn check(blackboard: &Blackboard) -> Result<Option<(StepId, StepId)>, Exn> {
    let eid = blackboard.nsteps;
    let predicate_list = blackboard.predicates_of_event.get(idx(eid)?).clone();
    // scan
    let mut candidates = None;
    let mut q: &[PredicateInfo] = &[];
    let mut i = 0;
    while i < predicate_list.len() {
        let t = &predicate_list[i];
        let column = find_column(blackboard, t);
        let column = clean(t, column, blackboard)?;
        let rest = &predicate_list[i + 1..];
        match first3(&column) {
            (Some((_, _, false)), _, _) => {
                i += 1;
                continue;
            }
            (Some((_, x, true)), Some((_, y, _)), _) if x == y => {
                i += 1;
                continue;
            }
            (Some((a, x, true)), Some((b, _, true)), Some((_, y, _))) => {
                if a == eid && x == y {
                    candidates = Some((a, b));
                }
                q = rest;
                break;
            }
            _ => {
                q = rest;
                break;
            }
        }
    }
    let Some((eida, eidb)) = candidates else { return Ok(None) };
    if !no_remove(blackboard, eidb)? {
        return Ok(None);
    }
    if !same_length(blackboard, eida, eidb)? {
        return Ok(None);
    }
    for pid in q {
        let column = find_column(blackboard, pid);
        let column = clean(pid, column, blackboard)?;
        let ok = match first3(&column) {
            (Some((_, _, false)), _, _) => true,
            (Some((a, x, true)), Some((b, _, true)), Some((_, y, _))) if b == eidb && a == eida => x == y,
            (Some((a, x, true)), Some((_, y, _)), _) if a == eida => x == y,
            _ => false,
        };
        if !ok {
            return Ok(None);
        }
    }
    let preds_b = blackboard.predicates_of_event.get(idx(eidb)?).clone();
    for pid in &preds_b {
        let column = find_column(blackboard, pid);
        let column = clean(pid, column, blackboard)?;
        let ok = match first3(&column) {
            (Some((a, x, true)), Some((b, _, true)), Some((_, y, _))) if b == eidb && a == eida => x == y,
            _ => {
                // check_aux: b's modification is mute, or b does not modify
                let mut cur = column;
                loop {
                    match first3(&cur) {
                        (Some((b, x, true)), Some((_, y, _)), _) if b == eidb => break x == y,
                        (Some((b, _, bool)), _, _) if b == eidb => break !bool,
                        (Some(_), _, _) => {
                            let next = cur.tail().cloned().unwrap_or_default();
                            cur = next;
                        }
                        (None, _, _) => break true,
                    }
                }
            }
        };
        if !ok {
            return Ok(None);
        }
    }
    Ok(Some((eida, eidb)))
}

fn pop(blackboard: &mut Blackboard, eid: StepId) -> Result<(), Exn> {
    let predicate_list = blackboard.predicates_of_event.get(idx(eid)?).clone();
    for pid in predicate_list {
        let list = match blackboard.steps_by_column.borrow().find_option(&pid) {
            Some(x) => x.clone(),
            None => return Err(Exn::Exit),
        };
        let list = match list.head() {
            Some(&(a, _, _)) if a == eid => list.tail().cloned().unwrap_or_default(),
            _ => list,
        };
        blackboard.steps_by_column.borrow_mut().add(pid, list);
    }
    blackboard.event.set(idx(eid)?, None);
    Ok(())
}

/// `predicates_of_test`
fn predicates_of_test(test: &Test<Agent>) -> Vec<PredicateInfo> {
    let bs = |s: &kappa_terms::instantiation::Site<Agent>| {
        PredicateInfo::BoundSite(k::agent_id_of_site(s), k::site_name_of_site(s))
    };
    match test {
        Test::IsHere(agent) => vec![PredicateInfo::Here(k::agent_id_of_agent(agent))],
        Test::HasInternal(site, _) => {
            vec![PredicateInfo::InternalState(k::agent_id_of_site(site), k::site_name_of_site(site))]
        }
        Test::IsFree(s) | Test::IsBound(s) | Test::HasBindingType(s, _) => vec![bs(s)],
        Test::IsBoundTo(s1, s2) => vec![bs(s1), bs(s2)],
    }
}

fn add_step(step: Step, blackboard: &mut Blackboard) -> Result<(), Exn> {
    let test_list = trace::tests_of_step(&step);
    // (test, action) per predicate; `BTreeMap` iterates in key order like
    // the OCaml `PredicateMap.fold`
    let mut test_map: BTreeMap<PredicateInfo, bool> = BTreeMap::new();
    for test in &test_list {
        for id in predicates_of_test(test) {
            test_map.insert(id, true);
        }
    }
    let mut action_map: BTreeMap<PredicateInfo, PredicateValue> = BTreeMap::new();
    let mut is_remove_action = false;
    {
        let (action_list, _) = trace::actions_of_step(&step);
        for action in action_list {
            let (alist, tlist, b, _bc) = predicates_of_action(blackboard, action);
            for (id, value) in alist {
                action_map.insert(id, value);
            }
            for id in tlist {
                test_map.insert(id, true);
            }
            is_remove_action = is_remove_action || b;
        }
    }
    // monadic_fold2 test_map action_map
    let mut merged: BTreeMap<PredicateInfo, (bool, Option<PredicateValue>)> = BTreeMap::new();
    for (key, test) in &test_map {
        merged.insert(*key, (*test, action_map.get(key).copied()));
    }
    for (key, action) in &action_map {
        merged.entry(*key).or_insert((false, Some(*action)));
    }
    // side effects, from the last one (fold_right)
    for ((a, _), b) in trace::side_effects_of_step(&step).iter().rev() {
        let pid = PredicateInfo::BoundSite(*a, *b);
        let (test2, action2) = merged.get(&pid).copied().unwrap_or((false, None));
        let action = match action2 {
            None => Some(PredicateValue::Free),
            _ => action2,
        };
        merged.insert(pid, (test2, action));
    }
    let nsid = blackboard.nsteps + 1;
    let nsid_u = idx(nsid)?;
    blackboard.event.set(nsid_u, Some(step));
    let mut n_modifications = 0;
    let mut list: Vec<PredicateInfo> = Vec::with_capacity(merged.len());
    let mut mod_without_test = false;
    {
        let mut map = blackboard.steps_by_column.borrow_mut();
        for (id, (test, action)) in &merged {
            let old_list = match map.find_option(id) {
                Some(c) => c.clone(),
                None => PList::new().cons((-1, PredicateValue::Undefined, false)),
            };
            let old_value = match old_list.head() {
                Some(&(_, v, _)) => v,
                None => PredicateValue::Undefined,
            };
            let new_value = action.unwrap_or(old_value);
            let bool_action = match action {
                None => false,
                Some(_) => {
                    n_modifications += 1;
                    mod_without_test = mod_without_test || *test;
                    true
                }
            };
            map.add(*id, old_list.cons((nsid, new_value, bool_action)));
            list.push(*id);
        }
    }
    if is_remove_action {
        blackboard.is_remove_action.set(nsid_u, true);
    }
    // `list` was built by prepending during the in-order fold, and
    // `List.rev_map fst (List.rev list)` keeps that order: the predicates in
    // decreasing key order
    list.reverse();
    blackboard.predicates_of_event.set(nsid_u, list);
    blackboard.modified_predicates_of_event.set(nsid_u, n_modifications);
    blackboard.has_mod_without_test.set(nsid_u, mod_without_test);
    blackboard.nsteps = nsid;
    Ok(())
}

/// The trace after a cut and the number of removed events
pub type CutResult = (Vec<Step>, i64);

/// `cut parameter handler info error list`: the trace without its pairs of
/// pseudo-inverse events, and the number of removed events
pub fn cut(
    _parameter: &Parameter,
    handler: &Handler,
    info: LogInfo,
    error: Errors,
    list: Vec<Step>,
) -> Result<(Errors, LogInfo, CutResult), Exn> {
    let n_steps = list.len();
    let mut blackboard = init_blackboard(n_steps, handler);
    let mut n_cut = 0;
    for step in list {
        add_step(step, &mut blackboard)?;
        if let Some((e1, e2)) = check(&blackboard)? {
            pop(&mut blackboard, e1)?;
            pop(&mut blackboard, e2)?;
            n_cut += 2;
        }
    }
    let mut out = Vec::new();
    let mut kk = blackboard.nsteps;
    while kk != -1 {
        let i = idx(kk)?;
        if let Some(a) = blackboard.event.get_mut(i).and_then(Option::take) {
            out.push(a);
        }
        kk -= 1;
    }
    out.reverse();
    {
        // UB-67: the agents created in the trace, then every agent a
        // predicate of an event (popped ones included) refers to
        let mut tab = blackboard.steps_by_column.borrow_mut();
        for ag in &blackboard.agent_list {
            tab.recycle(*ag);
        }
        for kk in 0..=blackboard.nsteps {
            for p in blackboard.predicates_of_event.get(idx(kk)?) {
                tab.recycle(QPredicateMap::<()>::hash(p));
            }
        }
    }
    Ok((error, info, (out, n_cut)))
}

/// `_print_blackboard` is a debugging printer that is never called; the
/// predicate printer it uses is exported for the other modules
pub fn debug_string_of_predicate_info(p: &PredicateInfo) -> String {
    string_of_predicate_info(p)
}
