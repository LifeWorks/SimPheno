//! Port of core/cflow/generic_branch_and_cut_solver.ml (module `Solver`,
//! the `S` of `S.PH.B`): the branch-and-cut search of a minimal story
//! (`compress`), and the blackboard utilities `detect_independent_events`,
//! `filter`, `sub`, `clean`, `translate`, `translate_result`.
//!
//! Faithfulness points:
//! - The choice stack (`choices`) holds OCaml lists ([`PList`]); the search
//!   (`iter`), the propagation loop and the backtracking are the OCaml tail
//!   recursions written as loops, with the same order of operations.
//! - `iter` drops the profiling information returned by `next_choice`; in
//!   the all-stories mode it exports the blackboard (`FAIL_<n_story>_
//!   <n_branch>.sxw`) when the search is over, ignoring the result but not
//!   the exceptions (OCaml `let _ = ...`).
//! - `compress` sets `Priority.n_branch` to `1 + (n_branch + 1)`.
//! - The stories are compared with the OCaml structural equality
//!   (`sublist`), sorted with a stable sort by length
//!   (`sort_stories_according_to_length`), as in OCaml.
//! - `log_steps` is the constant `false` ([`LOG_STEPS`]); its traces are
//!   kept behind it.

use crate::blackboard::{self as b, AssignResult, BResult, Blackboard};
use crate::blackboard_generation::{self as pb, StepId};
use crate::cflow_handler::{self as h, Handler, Parameter};
use crate::parameter;
use crate::priority;
use crate::propagation_heuristics::{self as ph, PropagationCheckList, UpdateOrder, UpdateOrderList};
use crate::story_json::CurrentCompressionMode;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers;
use kappa_params::exception;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::plist::PList;
use kappa_params::story_profiling::{self as sp, LogInfo};
use kappa_trace::Step;

/// `log_steps`
pub const LOG_STEPS: bool = false;

const FILE: &str = "core/cflow/generic_branch_and_cut_solver.ml";

type R<T> = Result<(Errors, LogInfo, T), Exn>;

fn warn<T>(parameter: &Parameter, error: Errors, line: i64, message: &str, exn: Exn, default: T) -> (Errors, T) {
    exception::warn(h::get_kasa_parameters(parameter), error, (FILE, line), message, exn, default)
}

/// `_combine_output o1 o2`
pub fn combine_output(o1: AssignResult, o2: AssignResult) -> AssignResult {
    if b::is_ignored(o2) {
        o1
    } else {
        o2
    }
}

/// `propagate parameter handler log_info error instruction_list
/// propagate_list blackboard`: applies the instructions, then the
/// propagation checks, until there are none left or one fails
pub fn propagate(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
    blackboard: Blackboard,
) -> R<(Blackboard, AssignResult)> {
    let (mut log_info, mut error, mut instruction_list, mut propagate_list, mut blackboard) =
        (log_info, error, instruction_list, propagate_list, blackboard);
    loop {
        let (bool, l) = b::tick(log_info);
        log_info = l;
        if bool {
            sp::dump_complete_log(h::get_kasa_parameters(parameter), &log_info);
        }
        let (e, l, (bb, il, pl, assign_result)) = match (instruction_list.head(), instruction_list.tail()) {
            (Some(t), Some(q)) => {
                let (t, q) = (*t, q.clone());
                ph::apply_instruction(parameter, handler, log_info, error, blackboard, t, q, propagate_list)?
            }
            _ => match (propagate_list.head(), propagate_list.tail()) {
                (Some(t), Some(q)) => {
                    let (t, q) = (*t, q.clone());
                    ph::propagate(parameter, handler, log_info, error, blackboard, t, instruction_list, q)?
                }
                _ => return Ok((error, log_info, (blackboard, b::success()))),
            },
        };
        if b::is_failed(assign_result) {
            return Ok((e, l, (bb, assign_result)));
        }
        error = e;
        log_info = l;
        blackboard = bb;
        instruction_list = il;
        propagate_list = pl;
    }
}

/// `choices`: the current choices and the stack of the choices of the
/// previous branching points
#[derive(Clone, Default)]
pub struct Choices {
    pub current: UpdateOrderList,
    pub stack: PList<UpdateOrderList>,
}

/// `branch_choice_list choice_list`
fn branch_choice_list(choice_list: Choices) -> Choices {
    Choices { current: PList::new(), stack: choice_list.stack.cons(choice_list.current) }
}

/// `update_current choice_list list`
fn update_current(choice_list: Choices, list: UpdateOrderList) -> Choices {
    Choices { current: list, ..choice_list }
}

/// `pop_next_choice parameter handler error stack`
fn pop_next_choice(parameter: &Parameter, _handler: &Handler, error: Errors, stack: Choices) -> (Errors, (UpdateOrder, Choices)) {
    match (stack.current.head(), stack.current.tail()) {
        (Some(t), Some(q)) => {
            let (t, q) = (*t, q.clone());
            (error, (t, Choices { current: q, ..stack }))
        }
        _ => warn(
            parameter,
            error,
            123,
            "Empty choice stack",
            Exn::Failure("Empty choice list in pop_next_choice".into()),
            (ph::DUMMY_UPDATE_ORDER, stack),
        ),
    }
}

/// `no_more_choice stack`
fn no_more_choice(stack: &Choices) -> bool {
    stack.current.is_empty()
}

/// `backtrack parameter handler log_info error blackboard choice_list`
fn backtrack(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    choice_list: Choices,
) -> (Errors, LogInfo, (Blackboard, Option<Choices>)) {
    let (mut error, mut log_info, mut blackboard) = b::reset_last_branching(parameter, handler, log_info, error, blackboard);
    let mut choice_list = choice_list;
    loop {
        if !choice_list.current.is_empty() {
            return (error, log_info, (blackboard, Some(choice_list)));
        }
        match (choice_list.stack.head(), choice_list.stack.tail()) {
            (Some(t), Some(q)) => {
                choice_list = Choices { current: t.clone(), stack: q.clone() };
                (error, log_info, blackboard) = b::reset_last_branching(parameter, handler, log_info, error, blackboard);
            }
            _ => return (error, log_info, (blackboard, None)),
        }
    }
}

/// `empty_choice_list`
fn empty_choice_list() -> Choices {
    Choices::default()
}

/// `sublist l l'`: is `l` a subsequence of `l'` (OCaml structural
/// equality)?
fn sublist(l: &[(Step, crate::kappa_instantiation::SideEffect)], l_: &[(Step, crate::kappa_instantiation::SideEffect)]) -> bool {
    let (mut i, mut j) = (0, 0);
    loop {
        if i == l.len() {
            return true;
        }
        if j == l_.len() {
            return false;
        }
        if l[i] == l_[j] {
            i += 1;
        }
        j += 1;
    }
}

/// `sort_stories_according_to_length l`
fn sort_stories_according_to_length(l: Vec<BResult>) -> Vec<BResult> {
    let mut v: Vec<(BResult, usize)> = l
        .into_iter()
        .rev()
        .map(|a| {
            let n = a.len();
            (a, n)
        })
        .collect();
    // List.sort is a stable merge sort
    v.sort_by(|(_, a), (_, b)| b.cmp(a));
    v.into_iter().rev().map(|(a, _)| a).collect()
}

/// `filter_out_non_minimal_story l`
fn filter_out_non_minimal_story(l: Vec<BResult>) -> Vec<BResult> {
    let mut to_visit = sort_stories_according_to_length(l);
    to_visit.reverse(); // pop from the end = OCaml head
    // goodones in push order (the OCaml list reversed)
    let mut goodones: Vec<BResult> = Vec::new();
    while let Some(h) = to_visit.pop() {
        to_visit.retain(|story| !sublist(&h, story));
        goodones.retain(|story| !sublist(&h, story));
        goodones.push(h);
    }
    goodones
}

/// `iter parameter handler log_info error blackboard choice_list
/// story_list` (`story_list` in push order, i.e. the OCaml list
/// reversed; the result too)
fn iter(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    choice_list: Choices,
    story_list: Vec<BResult>,
) -> R<(Blackboard, Vec<BResult>)> {
    let (p, hd) = (parameter, handler);
    let (mut log_info, mut error, mut blackboard, mut choice_list, mut story_list) =
        (log_info, error, blackboard, choice_list, story_list);
    loop {
        let (e, l, bool) = b::is_maximal_solution(p, hd, log_info, error, &blackboard);
        if bool {
            // SUCCESS
            let (e, l, list) = b::translate_blackboard(p, hd, l, e, &blackboard);
            if h::get_all_stories_per_obs(p) {
                story_list.push(list);
                let (e, ()) = if !choice_list.current.is_empty() {
                    warn(
                        p,
                        e,
                        192,
                        "In case of success, the current list of choices should be empty",
                        Exn::Failure("In case of success, the current list of choices should be empty".into()),
                        (),
                    )
                } else {
                    (e, ())
                };
                let cl = match (choice_list.stack.head(), choice_list.stack.tail()) {
                    (Some(t), Some(q)) => Choices { current: t.clone(), stack: q.clone() },
                    _ => choice_list,
                };
                let (e, l, (bb, cl)) = backtrack(p, hd, l, e, blackboard, cl);
                match cl {
                    Some(cl) => {
                        error = e;
                        log_info = l;
                        blackboard = bb;
                        choice_list = cl;
                        continue;
                    }
                    None => {
                        let _ = b::export_blackboard_to_xls(
                            p,
                            hd,
                            l.clone(),
                            e.clone(),
                            "FAIL",
                            priority::n_story(),
                            priority::n_branch(),
                            &bb,
                        )?;
                        return Ok((e, l, (bb, story_list)));
                    }
                }
            } else {
                return Ok((e, l, (blackboard, vec![list])));
            }
        }
        let (e, cl) = if no_more_choice(&choice_list) {
            // the profiling information is dropped, as in OCaml
            let (e, _log_info, list) = ph::next_choice(p, hd, l.clone(), e, &blackboard)?;
            (e, update_current(choice_list, list))
        } else {
            (e, choice_list)
        };
        let (e, l, bb) = b::branch(p, hd, l, e, blackboard);
        let (e, (choice, cl)) = pop_next_choice(p, hd, e, cl);
        let (e, l, (bb, output)) = propagate(p, hd, l, e, PList::new().cons(choice), PList::new(), bb)?;
        if b::is_failed(output) {
            let (e, l, (bb, cl)) = backtrack(p, hd, l, e, bb, cl);
            match cl {
                Some(cl) => {
                    error = e;
                    log_info = l;
                    blackboard = bb;
                    choice_list = cl;
                }
                None => return Ok((e, l, (bb, story_list))),
            }
        } else {
            error = e;
            log_info = l;
            blackboard = bb;
            choice_list = branch_choice_list(cl);
        }
    }
}

/// `detect_independent_events parameter handler log_info error blackboard
/// list_eid`
pub fn detect_independent_events(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    list_eid: &[StepId],
) -> (Errors, LogInfo, Vec<StepId>) {
    let (error, log_info, (_blackboard, events_to_keep)) = b::cut(parameter, handler, log_info, error, blackboard, list_eid);
    (error, log_info, events_to_keep)
}

/// `translate parameter handler log_info error blackboard list`: the
/// events `k - 1` for `k` in `list`, and with their side effects
pub fn translate(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    list: &[StepId],
) -> (Errors, LogInfo, (Vec<Step>, BResult)) {
    let list_: BResult = list
        .iter()
        .map(|k| {
            (b::get_event(blackboard, pb::dec_step_id(*k)), b::side_effect_of_event(blackboard, pb::dec_step_id(*k)))
        })
        .collect();
    let list = list_.iter().map(|(s, _)| s.clone()).collect();
    (error, log_info, (list, list_))
}

/// `translate_result result`
pub fn translate_result(result: &BResult) -> Vec<Step> {
    result.iter().map(|(s, _)| s.clone()).collect()
}

/// `clean parameter handler log_info error blackboard`
pub fn clean(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
) -> (Errors, LogInfo, Blackboard) {
    b::reset_init(parameter, handler, log_info, error, blackboard)
}

/// `filter parameter handler log_info error blackboard events_to_keep`
/// (`events_to_keep` in increasing order)
pub fn filter(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    events_to_keep: &[StepId],
) -> R<Blackboard> {
    let log_info = sp::set_step_time(log_info);
    let (error, log_info, blackboard) = b::branch(parameter, handler, log_info, error, blackboard);
    let events_to_remove = {
        let n_events = b::get_n_eid(&blackboard);
        let mut sol = Vec::new();
        let mut list = events_to_keep;
        let mut k = 0;
        while k != n_events {
            match list.split_first() {
                Some((t, q)) if pb::int_of_step_id(*t) == k => list = q,
                _ => sol.push(pb::step_id_of_int(k)),
            }
            k += 1;
        }
        sol
    };
    let (error, log_info, forbidden_events) =
        ph::forbidden_events(parameter, handler, log_info, error, &events_to_remove);
    if LOG_STEPS {
        lfprintf!(h::get_logger(parameter), "Start cutting");
        loggers::print_newline(h::get_logger(parameter));
    }
    let (error, log_info, (blackboard, _output)) =
        propagate(parameter, handler, log_info, error, forbidden_events, PList::new(), blackboard)?;
    let log_info = sp::set_concurrent_event_deletion_time(log_info);
    let log_info = sp::set_step_time(log_info);
    Ok((error, log_info, blackboard))
}

/// `sub parameter handler log_info error to_keep`
pub fn sub(parameter: &Parameter, handler: &Handler, log_info: LogInfo, error: Errors, to_keep: &[Step]) -> R<Blackboard> {
    let log_info = sp::set_step_time(log_info);
    let (error, log_info, blackboard) = b::import(None, parameter, handler, log_info, error, to_keep)?;
    let log_info = sp::set_concurrent_event_deletion_time(log_info);
    let log_info = sp::set_step_time(log_info);
    Ok((error, log_info, blackboard))
}

/// `compress parameter handler log_info error blackboard list_order`:
/// `(blackboard, output, the minimal stories found)`
pub fn compress(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    list_order: UpdateOrderList,
) -> R<(Blackboard, AssignResult, Vec<BResult>)> {
    let (p, hd) = (parameter, handler);
    let (error, log_info, blackboard) = b::branch(p, hd, log_info, error, blackboard);
    let log_info = sp::set_concurrent_event_deletion_time(log_info);
    let log_info = sp::set_step_time(log_info);
    if LOG_STEPS {
        lfprintf!(h::get_logger(p), "After Causal Cut  %i", b::get_n_unresolved_events(&blackboard));
        loggers::print_newline(h::get_logger(p));
    }
    let (error, log_info, (blackboard, output)) = propagate(p, hd, log_info, error, list_order, PList::new(), blackboard)?;
    if b::is_failed(output) {
        if LOG_STEPS {
            lfprintf!(h::get_logger(p), "After observable propagation  FAIL %i @.", b::get_n_unresolved_events(&blackboard));
            loggers::print_newline(h::get_logger(p));
        }
        return Ok((error, log_info, (blackboard, output, Vec::new())));
    }
    if LOG_STEPS {
        lfprintf!(h::get_logger(p), "After observable propagation  %i @.", b::get_n_unresolved_events(&blackboard));
        loggers::print_newline(h::get_logger(p));
    }
    let (bool, string) = match p.current_compression_mode {
        None | Some(CurrentCompressionMode::Causal) => (false, ""),
        Some(CurrentCompressionMode::Weak) => {
            (parameter::DUMP_GRID_AFTER_BRANCHING_DURING_WEAK_COMPRESSION, parameter::XLS_WEAK_FILE_NAME)
        }
        Some(CurrentCompressionMode::Strong) => {
            (parameter::DUMP_GRID_AFTER_BRANCHING_DURING_STRONG_COMPRESSION, parameter::XLS_STRONG_FILE_NAME)
        }
    };
    priority::set_n_branch(1 + (priority::n_branch() + 1));
    let (error, log_info) = if bool {
        let (error, log_info, ()) = b::export_blackboard_to_xls(
            p,
            hd,
            log_info,
            error,
            string,
            priority::n_story(),
            priority::n_branch(),
            &blackboard,
        )?;
        (error, log_info)
    } else {
        (error, log_info)
    };
    let (error, log_info, (blackboard, story_list)) =
        iter(p, hd, log_info, error, blackboard, empty_choice_list(), Vec::new())?;
    let output = if story_list.is_empty() { b::fail() } else { b::success() };
    // story_list is already the OCaml `List.rev story_list`
    Ok((error, log_info, (blackboard, output, filter_out_non_minimal_story(story_list))))
}
