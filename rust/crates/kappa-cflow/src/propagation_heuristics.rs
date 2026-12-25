//! Port of core/cflow/propagation_heuristics.ml (module
//! `Propagation_heuristic`, the `PH` of `S.PH.B`): the update orders of the
//! branch-and-cut engine (keep/discard/cut an event, refine a wire value),
//! their application to the blackboard, the propagation of the wire values
//! up and down the columns, and the choice heuristic (`next_choice`).
//!
//! Faithfulness points:
//! - The OCaml `update_order list` / `propagation_check list` are
//!   [`PList`]s (persistent cons lists): every `x :: l`, `[]` and
//!   `t :: q` of the OCaml code is reproduced as is, so the order in which
//!   instructions and propagations are processed (hence the story found)
//!   is the OCaml one.
//! - `debug_mode` is the constant `false` ([`DEBUG_MODE`]); the debugging
//!   traces are kept (behind it) as lists of printing items ([`D`]).
//! - `look_up_for_better_cut`/`look_down_for_better_cut` are the
//!   `Parameter` constants (both `true`): `last_chance_up`/`look_down` are
//!   selected on them as in OCaml.
//! - `next_choice` increments `Priority.n_branch`, keeps the profiling
//!   information returned by the search of the unresolved event (fixed
//!   upstream bug UB-73, latent and output-neutral: OCaml dropped it), prints `ERROR 249: <level>` on the debugging channel (with a
//!   warning) when the selected wire has no unresolved event of the level
//!   (warning texts fixed, upstream bug UB-72),
//!   and breaks ties as `Tools.min_pos_int_not_zero` (keeps the first
//!   wire) / `Tools.max_pos_int_not_zero` (keeps the last one).
//! - `keep_case` refines the values before and after the event both from
//!   the incoming propagation list, and drops the returned propagation
//!   lists; `discard_case` drops the propagation list returned by
//!   `refine_value_after` -- as OCaml does.
//! - The profiling counters (`add_propagation_case_up/down`,
//!   `add_look_up/down_case`) can raise `Invalid_argument` in OCaml (array
//!   bounds; never with the constant indices used here): `Result<_, Exn>`.

use crate::blackboard::{self as b, AssignResult, Blackboard, EventCaseAddress};
use crate::blackboard_generation::{self as pb, PredicateId, PredicateValue, StepId, StepShortId};
use crate::cflow_handler::{self as h, Handler, Parameter};
use crate::parameter;
use crate::priority::{self, Level, Priorities, SelectionStrategy, TryToRemoveFirst};
use crate::story_json::CurrentCompressionMode;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::plist::PList;
use kappa_params::story_profiling::{self as sp, LogInfo};
use kappa_trace::SimulationInfo;
use ocaml_compat::format::Arg;

/// `debug_mode`
pub const DEBUG_MODE: bool = false;

const FILE: &str = "core/cflow/propagation_heuristics.ml";

fn warn<T>(parameter: &Parameter, error: Errors, line: i64, message: &str, exn: Exn, default: T) -> (Errors, T) {
    exception::warn(h::get_kasa_parameters(parameter), error, (FILE, line), message, exn, default)
}

/// `update_order`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOrder {
    KeepEvent(StepId),
    DiscardEvent(StepId),
    CutEvent(StepId),
    RefineValueAfter(EventCaseAddress, PredicateValue),
    RefineValueBefore(EventCaseAddress, PredicateValue),
    Skip,
}

/// `dummy_update_order`
pub const DUMMY_UPDATE_ORDER: UpdateOrder = UpdateOrder::Skip;

/// `propagation_check`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropagationCheck {
    PropagateUp(EventCaseAddress),
    PropagateDown(EventCaseAddress),
}

/// `update_order list`
pub type UpdateOrderList = PList<UpdateOrder>;
/// `propagation_check list`
pub type PropagationCheckList = PList<PropagationCheck>;

/// The result of `apply_instruction`/`propagate`: `(blackboard,
/// update_order list, propagation_check list, assign_result)`
pub type Outcome = (Blackboard, UpdateOrderList, PropagationCheckList, AssignResult);

type R<T> = Result<(Errors, LogInfo, T), Exn>;

/// `_print_output log x`
pub fn print_output(log: &Logger, x: AssignResult) {
    if b::is_failed(x) {
        lfprintf!(log, "FAILED");
    } else if b::is_ignored(x) {
        lfprintf!(log, "IGNORED");
    } else {
        lfprintf!(log, "SUCCESS");
    }
}

/// `forced_events parameter handler log_info error blackboard`: for each
/// observable hit, the orders to keep its events, the events, and its
/// simulation info (OCaml order)
#[allow(clippy::type_complexity)]
pub fn forced_events(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, Vec<(UpdateOrderList, Vec<StepId>, Option<SimulationInfo<()>>)>) {
    let list = b::forced_events(blackboard);
    let out = list
        .into_iter()
        .map(|(l, info)| {
            let orders = l.iter().rev().fold(PList::new(), |acc, x| acc.cons(UpdateOrder::KeepEvent(*x)));
            (orders, l, info)
        })
        .collect();
    (error, log_info, out)
}

/// `forbidden_events parameter handler log_info error list`
pub fn forbidden_events(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    list: &[StepId],
) -> (Errors, LogInfo, UpdateOrderList) {
    let l = list.iter().rev().fold(PList::new(), |acc, x| acc.cons(UpdateOrder::CutEvent(*x)));
    (error, log_info, l)
}

type LinkedEvent = fn(&Blackboard, PredicateId) -> Option<StepShortId>;

#[allow(clippy::too_many_arguments)]
fn get_gen_unresolved_event_on_pid(
    first: LinkedEvent,
    last: LinkedEvent,
    succ: fn(StepShortId) -> StepShortId,
    stop: fn(StepShortId, StepShortId) -> bool,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    p_id: PredicateId,
    level: Level,
) -> (Errors, LogInfo, Option<StepId>) {
    let k_init = first(blackboard, p_id);
    let k_end = last(blackboard, p_id);
    let (Some(mut i), Some(j)) = (k_init, k_end) else {
        return (error, log_info, None);
    };
    let (mut error, mut log_info) = (error, log_info);
    loop {
        if stop(i, j) {
            return (error, log_info, None);
        }
        let event_case_address = b::build_event_case_address(p_id, b::build_pointer(i));
        let (e, l, exist) = b::exist_case(parameter, handler, log_info, error, blackboard, &event_case_address);
        match exist {
            None => {
                let (e, l, (_seid, eid, _test, _action)) =
                    b::get_static(parameter, handler, l, e, blackboard, &event_case_address);
                let (e, l, level_of_event) = b::level_of_event(parameter, handler, l, e, blackboard, eid);
                if level_of_event == level {
                    return (e, l, Some(eid));
                }
                error = e;
                log_info = l;
                i = succ(i);
            }
            Some(_) => {
                error = e;
                log_info = l;
                i = succ(i);
            }
        }
    }
}

fn get_last_unresolved_event_on_pid(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    p_id: PredicateId,
    level: Level,
) -> (Errors, LogInfo, Option<StepId>) {
    get_gen_unresolved_event_on_pid(
        b::get_last_linked_event,
        b::get_first_linked_event,
        pb::dec_step_short_id,
        |i, j| i < j,
        parameter,
        handler,
        log_info,
        error,
        blackboard,
        p_id,
        level,
    )
}

fn get_first_unresolved_event_on_pid(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    p_id: PredicateId,
    level: Level,
) -> (Errors, LogInfo, Option<StepId>) {
    get_gen_unresolved_event_on_pid(
        b::get_first_linked_event,
        b::get_last_linked_event,
        pb::inc_step_short_id,
        |i, j| i > j,
        parameter,
        handler,
        log_info,
        error,
        blackboard,
        p_id,
        level,
    )
}

#[allow(clippy::too_many_arguments)]
fn get_gen_unresolved_event(
    first: StepId,
    last: StepId,
    succ: fn(StepId) -> StepId,
    stop: fn(StepId, StepId) -> bool,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    level: Level,
) -> (Errors, LogInfo, Option<StepId>) {
    let (mut error, mut log_info, mut i) = (error, log_info, first);
    loop {
        if stop(i, last) {
            return (error, log_info, None);
        }
        let (e, l, exist) = b::is_selected_event(parameter, handler, log_info, error, i, blackboard);
        match exist {
            None => {
                let (e, l, level_of_event) = b::level_of_event(parameter, handler, l, e, blackboard, i);
                if level_of_event == level {
                    return (e, l, Some(i));
                }
                error = e;
                log_info = l;
                i = succ(i);
            }
            Some(_) => {
                error = e;
                log_info = l;
                i = succ(i);
            }
        }
    }
}

fn get_last_unresolved_event(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    level: Level,
) -> (Errors, LogInfo, Option<StepId>) {
    get_gen_unresolved_event(
        pb::step_id_of_int(b::get_n_eid(blackboard)),
        pb::ZERO_STEP_ID,
        pb::dec_step_id,
        |i, j| i < j,
        parameter,
        handler,
        log_info,
        error,
        blackboard,
        level,
    )
}

fn get_first_unresolved_event(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    level: Level,
) -> (Errors, LogInfo, Option<StepId>) {
    get_gen_unresolved_event(
        pb::ZERO_STEP_ID,
        pb::step_id_of_int(b::get_n_eid(blackboard)),
        pb::inc_step_id,
        |i, j| i > j,
        parameter,
        handler,
        log_info,
        error,
        blackboard,
        level,
    )
}

/// `Tools.min_pos_int_not_zero`
fn min_pos_int_not_zero(a: (i64, i64), b: (i64, i64)) -> (i64, i64) {
    if a.0 == 0 {
        b
    } else if b.0 == 0 {
        a
    } else if a.0 > b.0 {
        b
    } else {
        a
    }
}

/// `Tools.max_pos_int_not_zero`
fn max_pos_int_not_zero(a: (i64, i64), b: (i64, i64)) -> (i64, i64) {
    if a.0 > b.0 {
        a
    } else {
        b
    }
}

/// `next_choice parameter handler log_info error blackboard`
pub fn next_choice(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
) -> R<UpdateOrderList> {
    let (bool, string) = match parameter.current_compression_mode {
        None | Some(CurrentCompressionMode::Causal) => (false, ""),
        Some(CurrentCompressionMode::Weak) => {
            (parameter::DUMP_GRID_AFTER_BRANCHING_DURING_WEAK_COMPRESSION, parameter::XLS_WEAK_FILE_NAME)
        }
        Some(CurrentCompressionMode::Strong) => {
            (parameter::DUMP_GRID_AFTER_BRANCHING_DURING_STRONG_COMPRESSION, parameter::XLS_STRONG_FILE_NAME)
        }
    };
    priority::set_n_branch(priority::n_branch() + 1);
    let (error, log_info) = if bool {
        let (error, log_info, ()) = b::export_blackboard_to_xls(
            parameter,
            handler,
            log_info,
            error,
            string,
            priority::n_story(),
            priority::n_branch(),
            blackboard,
        )?;
        (error, log_info)
    } else {
        (error, log_info)
    };
    let (error, priority) = match h::get_priorities(parameter) {
        Some(x) => (error, x),
        None => warn(
            parameter,
            error,
            227,
            "Compression mode has not been selected",
            Exn::Failure("Compression mode has not been selected".into()),
            priority::CAUSAL,
        ),
    };
    let n_p_id = b::get_npredicate_id(blackboard);
    let (error, ()) = match priority.candidate_set_of_events {
        SelectionStrategy::AllRemainingEvents => warn(
            parameter,
            error,
            235,
            "All_remaining_events strategy is not implemented yet",
            Exn::Failure("All remaining events strategy is not implemented yet".into()),
            (),
        ),
        SelectionStrategy::WireWithTheLeastNumberOfEvents | SelectionStrategy::WireWithTheMostNumberOfEvents => {
            (error, ())
        }
    };
    let best_pair = |x: &Priorities, a: (i64, i64), b: (i64, i64)| match x.candidate_set_of_events {
        SelectionStrategy::AllRemainingEvents | SelectionStrategy::WireWithTheMostNumberOfEvents => {
            max_pos_int_not_zero(a, b)
        }
        SelectionStrategy::WireWithTheLeastNumberOfEvents => min_pos_int_not_zero(a, b),
    };
    let get_unresolved_event = |x: &Priorities, log_info: LogInfo, error: Errors, p_id: PredicateId, level: Level| {
        match x.try_to_remove_first {
            TryToRemoveFirst::LateEvents => match x.candidate_set_of_events {
                SelectionStrategy::AllRemainingEvents => {
                    get_last_unresolved_event(parameter, handler, log_info, error, blackboard, level)
                }
                SelectionStrategy::WireWithTheMostNumberOfEvents | SelectionStrategy::WireWithTheLeastNumberOfEvents => {
                    get_last_unresolved_event_on_pid(parameter, handler, log_info, error, blackboard, p_id, level)
                }
            },
            TryToRemoveFirst::EarlyEvents => match x.candidate_set_of_events {
                SelectionStrategy::AllRemainingEvents => {
                    get_first_unresolved_event(parameter, handler, log_info, error, blackboard, level)
                }
                SelectionStrategy::WireWithTheMostNumberOfEvents | SelectionStrategy::WireWithTheLeastNumberOfEvents => {
                    get_first_unresolved_event_on_pid(parameter, handler, log_info, error, blackboard, p_id, level)
                }
            },
        }
    };
    let (error, log_info, list) = if n_p_id == 0 {
        (error, log_info, PList::new())
    } else {
        let mut error = error;
        let mut log_info = log_info;
        let mut level_opt = Some(priority::HIGHEST);
        loop {
            let Some(level) = level_opt else {
                break (error, log_info, PList::new());
            };
            let mut best = (b::get_n_unresolved_events_of_pid_by_level(blackboard, 0, level), 0);
            for step in 1..n_p_id {
                let grade = b::get_n_unresolved_events_of_pid_by_level(blackboard, step, level);
                best = best_pair(&priority, best, (grade, step));
            }
            let (n, p_id) = best;
            if n == 0 {
                level_opt = priority::lower(level);
                continue;
            }
            // UB-73: the profiling information is kept
            let (e, l, event_id) = get_unresolved_event(&priority, log_info, error, p_id, level);
            log_info = l;
            match event_id {
                None => {
                    let log = h::get_debugging_channel(parameter);
                    let (e, ()) = warn(
                        parameter,
                        e,
                        307,
                        // UB-72 (fixed; dev/oracle/known_diffs/UB-72.patch)
                        &format!(
                            "No unresolved event found on wire {p_id} although {n} were counted at level {}",
                            priority::string_of_level(level)
                        ),
                        Exn::Failure("An empty wire has been selected".into()),
                        (),
                    );
                    lfprintf!(log, "ERROR 249: %s\n", priority::string_of_level(level));
                    error = e;
                    level_opt = priority::lower(level);
                }
                Some(event_id) => {
                    break (
                        e,
                        log_info,
                        PList::new().cons(UpdateOrder::KeepEvent(event_id)).cons(UpdateOrder::DiscardEvent(event_id)),
                    );
                }
            }
        }
    };
    Ok((error, log_info, list))
}

/// One item of a debugging trace (`debug_mode` only)
enum D<'a> {
    /// `Loggers.print_newline`
    N,
    /// `Loggers.fprintf log "..."`
    S(&'static str),
    /// `Loggers.fprintf log "...%i..." (int_of_step_id eid)`
    I(&'static str, StepId),
    /// `print_event_case_address ... case`
    E(&'a EventCaseAddress),
    /// `B.PB.print_predicate_value log v`
    P(PredicateValue),
}

/// `print_event_case_address parameter handler log_info error blackboard case`
fn print_event_case_address(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    case: &EventCaseAddress,
) -> (Errors, LogInfo) {
    let (error, log_info, (_, eid, _, _)) = b::get_static(parameter, handler, log_info, error, blackboard, case);
    let log = h::get_debugging_channel(parameter);
    lfprintf!(log, "Event: %i, Predicate: %i", pb::int_of_step_id(eid), b::predicate_id_of_case_address(case));
    loggers::print_newline(log);
    (error, log_info)
}

/// A debugging trace on the debugging channel
fn debug(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    items: &[D<'_>],
) -> (Errors, LogInfo) {
    let log = h::get_debugging_channel(parameter);
    let (mut error, mut log_info) = (error, log_info);
    for item in items {
        match item {
            D::N => loggers::print_newline(log),
            D::S(s) => loggers::fprintf(log, s, &mut []),
            D::I(s, i) => loggers::fprintf(log, s, &mut [Arg::I(pb::int_of_step_id(*i))]),
            D::E(case) => {
                (error, log_info) = print_event_case_address(parameter, handler, log_info, error, blackboard, case);
            }
            D::P(v) => pb::print_predicate_value(log, *v),
        }
    }
    (error, log_info)
}

macro_rules! debug_block {
    ($parameter:expr, $handler:expr, $log_info:expr, $error:expr, $blackboard:expr, [$($item:expr),* $(,)?]) => {
        if DEBUG_MODE {
            debug($parameter, $handler, $log_info, $error, $blackboard, &[$($item),*])
        } else {
            ($error, $log_info)
        }
    };
}

/// `propagate_down parameter handler log_info error blackboard
/// event_case_address instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
fn propagate_down(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    event_case_address: EventCaseAddress,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> R<Outcome> {
    let (p, hd) = (parameter, handler);
    let eca = &event_case_address;
    let (error, log_info, bool) = b::exist_case(p, hd, log_info, error, &blackboard, eca);
    match bool {
        Some(false) => {
            // the case has been removed from the blackboard, nothing to be done
            Ok((error, log_info, (blackboard, instruction_list, propagate_list, b::success())))
        }
        Some(true) | None => {
            // we know that the pair (test/action) can been executed
            let case_address = b::case_address_of_case_event_address(eca);
            let (error, log_info, case_value) = b::get(p, hd, log_info, error, &case_address, &blackboard);
            let (error, log_info, predicate_value) = b::predicate_value_of_case_value(p, hd, log_info, error, &case_value);
            let (error, log_info, next_event_case_address) = b::follow_pointer_down(p, hd, log_info, error, &blackboard, eca);
            let (error, log_info, bool2) = b::exist_case(p, hd, log_info, error, &blackboard, &next_event_case_address);
            let next_eca = next_event_case_address;
            match bool2 {
                Some(false) => {
                    // The blackboard is inconsistent: pointers should not
                    // point to removed events.
                    let (error, ()) = warn(
                        p,
                        error,
                        377,
                        "inconsistent pointers in blackboard",
                        Exn::Failure("inconsistent pointers in blackboard".into()),
                        (),
                    );
                    Ok((error, log_info, (blackboard, instruction_list, propagate_list, b::success())))
                }
                Some(true) => {
                    // next event is selected
                    let (error, log_info, (_next_seid, _next_eid, next_test, next_action)) =
                        b::get_static(p, hd, log_info, error, &blackboard, &next_eca);
                    let case_address = b::case_address_of_case_event_address(eca);
                    let (error, log_info, case_value) = b::get(p, hd, log_info, error, &case_address, &blackboard);
                    let (error, log_info, predicate_value) =
                        b::predicate_value_of_case_value(p, hd, log_info, error, &case_value);
                    let bb = &blackboard;
                    match (pb::is_unknown(next_test), pb::is_unknown(next_action)) {
                        (true, true) => {
                            // no test, no action in next event
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down (case 1):"), D::N, D::E(eca), D::S("next event is kept but has no test and no action"), D::N, D::S("Value is propagated after the next event"), D::N, D::S("***"), D::N]);
                            // we propagate the value after the next event
                            let log_info = sp::add_propagation_case_down(1, log_info)?;
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list.cons(UpdateOrder::RefineValueAfter(next_eca, predicate_value)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        }
                        (true, false) => {
                            // no test, but an action in next event:
                            // nothing to propagate downward
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 2):"), D::N, D::E(eca), D::S("next event is kept, no test, but an action"), D::N, D::S("Nothing to be done"), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_down(2, log_info)?;
                            Ok((error, log_info, (blackboard, instruction_list, propagate_list, b::success())))
                        }
                        (false, true) => {
                            // no action, but a test in next event
                            if pb::compatible(predicate_value, next_test) {
                                // the test is compatible with the value
                                let (error, log_info, conj) = pb::conj(p, hd, log_info, error, next_test, predicate_value);
                                let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 3):"), D::N, D::E(eca), D::S("next event is kept, a test but no action "), D::N, D::S("Next event Test: "), D::P(next_test), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Propagate new predicate_value "), D::P(conj), D::S(" before and after next event"), D::N, D::S("***"), D::N]);
                                // we propagate the meet of the test and the
                                // value before and after the next event
                                let log_info = sp::add_propagation_case_down(3, log_info)?;
                                Ok((
                                    error,
                                    log_info,
                                    (
                                        blackboard,
                                        instruction_list
                                            .cons(UpdateOrder::RefineValueAfter(next_eca, conj))
                                            .cons(UpdateOrder::RefineValueBefore(next_eca, conj)),
                                        propagate_list,
                                        b::success(),
                                    ),
                                ))
                            } else {
                                // the test and the value are incompatible
                                let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 4):"), D::N, D::E(eca), D::S("next event is kept, a test but no action"), D::N, D::S("Next event Test: "), D::P(next_test), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Cut"), D::N, D::S("***"), D::N]);
                                let log_info = sp::add_propagation_case_down(4, log_info)?;
                                // we cut the exploration
                                Ok((error, log_info, (blackboard, PList::new(), PList::new(), b::fail())))
                            }
                        }
                        (false, false) => {
                            // there is a test and an action in the next event
                            if pb::compatible(predicate_value, next_test) {
                                // the test and the value are compatible
                                let (error, log_info, conj) = pb::conj(p, hd, log_info, error, next_test, predicate_value);
                                let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 5):"), D::N, D::E(eca), D::S("next event is kept, there is a test and an action"), D::N, D::S("next event Test: "), D::P(next_test), D::S("next event Action:"), D::P(next_action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Propagate new predicate_value "), D::P(conj), D::S(" before the next event"), D::N, D::S("***"), D::N]);
                                let log_info = sp::add_propagation_case_down(5, log_info)?;
                                // we propagate the meet of the test and the
                                // value before the next event
                                Ok((
                                    error,
                                    log_info,
                                    (
                                        blackboard,
                                        instruction_list.cons(UpdateOrder::RefineValueBefore(next_eca, conj)),
                                        propagate_list,
                                        b::success(),
                                    ),
                                ))
                            } else {
                                // test and value are incompatible
                                let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 6):"), D::N, D::E(eca), D::S("next event is kept, a test, an action"), D::N, D::S("Next event Test: "), D::P(next_test), D::N, D::S("Next event Action: "), D::P(next_action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Cut"), D::N, D::S("***"), D::N]);
                                let log_info = sp::add_propagation_case_down(6, log_info)?;
                                // we cut the exploration
                                Ok((error, log_info, (blackboard, PList::new(), PList::new(), b::fail())))
                            }
                        }
                    }
                }
                None => {
                    // we do not know whether the event is played or not
                    let (error, log_info, (_next_seid, next_eid, next_test, next_action)) =
                        b::get_static(p, hd, log_info, error, &blackboard, &next_eca);
                    let bb = &blackboard;
                    if pb::is_unknown(next_action) {
                        // there is no action in the next event
                        if pb::is_unknown(next_test) {
                            // there is no test in the next event
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 7):"), D::N, D::E(eca), D::S("we do not know if the next event is kept"), D::N, D::S("there is no test, no action"), D::N, D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("The value is propagated after and before the next event"), D::N, D::S("***\n"), D::N]);
                            let log_info = sp::add_propagation_case_down(7, log_info)?;
                            // we propagate the value after the next event
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list.cons(UpdateOrder::RefineValueAfter(next_eca, predicate_value)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        } else if pb::compatible(next_test, predicate_value) {
                            // test and predicate_value are compatible
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 8):"), D::N, D::E(eca), D::S("we do not know if the next event is kept"), D::N, D::S("there is a test, but no action"), D::N, D::S("next event Test: "), D::P(next_test), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("The value "), D::P(predicate_value), D::S(" is propagated after and before the next event"), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_down(8, log_info)?;
                            // we propagate the value after the next event
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list.cons(UpdateOrder::RefineValueAfter(next_eca, predicate_value)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        } else {
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 9):"), D::N, D::E(eca), D::S("we do not know if the next event is kept"), D::N, D::S("there is a test, but no action"), D::N, D::S("next event Test: "), D::P(next_test), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::I("We discard the next event (%i)", next_eid), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_down(9, log_info)?;
                            // the test is not compatible with the value: we
                            // discard the next event
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list.cons(UpdateOrder::DiscardEvent(next_eid)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        }
                    } else if !pb::compatible(next_action, predicate_value) {
                        // there is an action in the next event, not
                        // compatible with the value
                        let (error, log_info, computed_next_predicate_value) =
                            pb::disjunction(p, hd, log_info, error, predicate_value, next_action);
                        let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 10):"), D::N, D::E(eca), D::S("we do not know if the next event is kept"), D::N, D::S("there is an action"), D::N, D::S("next event Action: "), D::P(next_action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("The value "), D::P(computed_next_predicate_value), D::S(" is propagated after the next event"), D::N, D::S("***"), D::N]);
                        let log_info = sp::add_propagation_case_down(10, log_info)?;
                        // we propagate the join of the value and the action
                        // after the next event
                        Ok((
                            error,
                            log_info,
                            (
                                blackboard,
                                instruction_list
                                    .cons(UpdateOrder::RefineValueAfter(next_eca, computed_next_predicate_value)),
                                propagate_list,
                                b::success(),
                            ),
                        ))
                    } else {
                        // the action is compatible with the value
                        let (error, log_info, computed_next_predicate_value) =
                            pb::disjunction(p, hd, log_info, error, predicate_value, next_action);
                        if pb::is_unknown(next_test) {
                            // there is no test in the next event
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 11):"), D::N, D::E(eca), D::S("we do not know if the next event is kept"), D::N, D::S("there is no test, but there is an action"), D::N, D::S("next event Action: "), D::P(next_action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("The value "), D::P(computed_next_predicate_value), D::S(" is propagated after the next event"), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_down(11, log_info)?;
                            // we propagate the join of the value and the
                            // action after the next event
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list
                                        .cons(UpdateOrder::RefineValueAfter(next_eca, computed_next_predicate_value)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        } else if pb::compatible(next_test, predicate_value) {
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 12):"), D::N, D::E(eca), D::S("we do not know if the next event is kept"), D::N, D::S("there is a test, but there is an action"), D::N, D::S("next event Test: "), D::P(next_test), D::N, D::S("next event Action: "), D::P(next_action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("The value "), D::P(computed_next_predicate_value), D::S(" is propagated after the next event"), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_down(12, log_info)?;
                            // we propagate the join of the value and the
                            // action after the next event
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list
                                        .cons(UpdateOrder::RefineValueAfter(next_eca, computed_next_predicate_value)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        } else {
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_down  (case 13):"), D::N, D::E(eca), D::S("we do not know if the next event is kept"), D::N, D::S("there is a test, but there is an action"), D::N, D::S("next event Test: "), D::P(next_test), D::N, D::S("next event Action: "), D::P(next_action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::I("Next event (%i) is discarded", next_eid), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_down(13, log_info)?;
                            // the test is not compatible with the value: we
                            // discard the next event
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list.cons(UpdateOrder::DiscardEvent(next_eid)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        }
                    }
                }
            }
        }
    }
}

/// `last_chance_up` (the recursive one): can the value `predicate_value`
/// not be reached from above `event_case_address`? (tail recursion =
/// loop)
fn last_chance_up_rec(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    predicate_value: PredicateValue,
    event_case_address: EventCaseAddress,
) -> Result<(Errors, bool, LogInfo), Exn> {
    let (p, hd, bb) = (parameter, handler, blackboard);
    let (mut error, mut log_info, mut event_case_address) = (error, log_info, event_case_address);
    loop {
        let (e, l, bool) = b::exist_case(p, hd, log_info, error, bb, &event_case_address);
        match bool {
            Some(false) => return Ok((e, false, l)),
            Some(true) => {
                let (e, l, (_seid, _eid, _test, action)) = b::get_static(p, hd, l, e, bb, &event_case_address);
                if pb::is_unknown(action) {
                    let (e, l, preview_event_case_address) = b::follow_pointer_up(p, hd, l, e, bb, &event_case_address);
                    let preview_case_address = b::case_address_of_case_event_address(&preview_event_case_address);
                    let (e, l, preview_case_value) = b::get(p, hd, l, e, &preview_case_address, bb);
                    let (e, l, preview_predicate_value) = b::predicate_value_of_case_value(p, hd, l, e, &preview_case_value);
                    if pb::compatible(preview_predicate_value, predicate_value) {
                        let (e, l, bool) = b::is_boundary(p, hd, l, e, bb, &event_case_address);
                        if bool {
                            let l = sp::add_look_up_case(1, l)?;
                            return Ok((e, !pb::is_undefined(predicate_value), l));
                        }
                        error = e;
                        log_info = l;
                        event_case_address = preview_event_case_address;
                    } else {
                        let l = sp::add_look_up_case(2, l)?;
                        return Ok((e, true, l));
                    }
                } else if pb::more_refined(action, predicate_value) {
                    return Ok((e, false, l));
                } else {
                    let l = sp::add_look_up_case(3, l)?;
                    return Ok((e, true, l));
                }
            }
            None => {
                let (e, l, (_seid, _eid, _test, action)) = b::get_static(p, hd, l, e, bb, &event_case_address);
                if pb::more_refined(action, predicate_value) {
                    return Ok((e, false, l));
                }
                let (e, l, preview_event_case_address) = b::follow_pointer_up(p, hd, l, e, bb, &event_case_address);
                let preview_case_address = b::case_address_of_case_event_address(&preview_event_case_address);
                let (e, l, preview_case_value) = b::get(p, hd, l, e, &preview_case_address, bb);
                let (e, l, preview_predicate_value) = b::predicate_value_of_case_value(p, hd, l, e, &preview_case_value);
                if pb::compatible(preview_predicate_value, predicate_value) {
                    error = e;
                    log_info = l;
                    event_case_address = preview_event_case_address;
                } else {
                    let l = sp::add_look_up_case(4, l)?;
                    return Ok((e, true, l));
                }
            }
        }
    }
}

/// `last_chance_up parameter handler log_info error blackboard
/// predicate_value address` (`(error, bool, log_info)`; the blackboard is
/// unchanged)
fn last_chance_up(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    predicate_value: PredicateValue,
    address: EventCaseAddress,
) -> Result<(Errors, bool, LogInfo), Exn> {
    if parameter::LOOK_UP_FOR_BETTER_CUT {
        if pb::is_unknown(predicate_value) {
            Ok((error, false, log_info))
        } else {
            last_chance_up_rec(parameter, handler, log_info, error, blackboard, predicate_value, address)
        }
    } else {
        Ok((error, false, log_info))
    }
}

/// `propagate_up parameter handler log_info error blackboard
/// event_case_address instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
fn propagate_up(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    event_case_address: EventCaseAddress,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> R<Outcome> {
    let (p, hd) = (parameter, handler);
    let eca = &event_case_address;
    let (error, log_info, bool) = b::exist_case(p, hd, log_info, error, &blackboard, eca);
    match bool {
        Some(false) => {
            // the case has been removed from the blackboard, nothing to be done
            Ok((error, log_info, (blackboard, instruction_list, propagate_list, b::success())))
        }
        Some(true) => {
            // we know that the pair (test/action) has been executed
            let (error, log_info, (_seid, _eid, test, action)) = b::get_static(p, hd, log_info, error, &blackboard, eca);
            let case_address = b::case_address_of_case_event_address(eca);
            let (error, log_info, case_value) = b::get(p, hd, log_info, error, &case_address, &blackboard);
            let (error, log_info, predicate_value) = b::predicate_value_of_case_value(p, hd, log_info, error, &case_value);
            let bb = &blackboard;
            if pb::is_unknown(action) {
                // no action, we keep on propagating with the conjonction of
                // the test of the value
                if pb::compatible(test, predicate_value) {
                    let (error, log_info, new_value) = pb::conj(p, hd, log_info, error, test, predicate_value);
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 1):"), D::N, D::E(eca), D::S("The event before is kept, there is no action"), D::N, D::S("before event Test: "), D::P(test), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Refine before the event (before) with the state "), D::P(new_value), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(1, log_info)?;
                    Ok((
                        error,
                        log_info,
                        (
                            blackboard,
                            instruction_list.cons(UpdateOrder::RefineValueBefore(event_case_address, new_value)),
                            propagate_list,
                            b::success(),
                        ),
                    ))
                } else {
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 2):"), D::N, D::E(eca), D::S("The event before is kept, there is no action"), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Cut"), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(2, log_info)?;
                    Ok((error, log_info, (blackboard, PList::new(), PList::new(), b::fail())))
                }
            } else if pb::more_refined(action, predicate_value) {
                if pb::is_undefined(test) {
                    // the wire has just be created, nothing to be done
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 3):"), D::N, D::E(eca), D::S("The event before is kept, there is an action and a test"), D::N, D::S("before event Test: "), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Nothing to be done"), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(3, log_info)?;
                    Ok((error, log_info, (blackboard, instruction_list, propagate_list, b::success())))
                } else if pb::compatible(test, pb::DEFINED) {
                    // we know that the wire was defined before
                    let (error, log_info, state) = pb::conj(p, hd, log_info, error, test, pb::DEFINED);
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 4):"), D::N, D::E(eca), D::S("The event before is kept, there is an action and a test"), D::N, D::S("before event Test: "), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Refine before the event (before) with the state "), D::P(state), D::N, D::S(""), D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(4, log_info)?;
                    Ok((
                        error,
                        log_info,
                        (
                            blackboard,
                            instruction_list.cons(UpdateOrder::RefineValueBefore(event_case_address, state)),
                            propagate_list,
                            b::success(),
                        ),
                    ))
                } else {
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 5):"), D::N, D::E(eca), D::S("The event before is kept, there is an action and a test"), D::N, D::S("before event Test: "), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Cut"), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(5, log_info)?;
                    Ok((error, log_info, (blackboard, PList::new(), PList::new(), b::fail())))
                }
            } else {
                // The event has to be discarded which is absurd
                let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 6):"), D::N, D::E(eca), D::S("The event before is kept, there is an action"), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Cut"), D::N, D::S("***"), D::N]);
                let log_info = sp::add_propagation_case_up(6, log_info)?;
                Ok((error, log_info, (blackboard, PList::new(), PList::new(), b::fail())))
            }
        }
        None => {
            // we do not know whether the pair (test/action) has been executed
            let (error, log_info, (_seid, eid, test, action)) = b::get_static(p, hd, log_info, error, &blackboard, eca);
            let case_address = b::case_address_of_case_event_address(eca);
            let (error, log_info, case_value) = b::get(p, hd, log_info, error, &case_address, &blackboard);
            let (error, log_info, predicate_value) = b::predicate_value_of_case_value(p, hd, log_info, error, &case_value);
            let bb = &blackboard;
            if pb::is_unknown(action) {
                if pb::is_unknown(test) {
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 7):"), D::N, D::E(eca), D::S("we do not know if the event before is kept,"), D::N, D::S("there is neither a test, nor  action "), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Refine before the event (before) with the state "), D::P(predicate_value), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(7, log_info)?;
                    Ok((
                        error,
                        log_info,
                        (
                            blackboard,
                            instruction_list.cons(UpdateOrder::RefineValueBefore(event_case_address, predicate_value)),
                            propagate_list,
                            b::success(),
                        ),
                    ))
                } else if pb::compatible(test, predicate_value) {
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 8):"), D::N, D::E(eca), D::S("we do not know if the event is kept,"), D::N, D::S("there is a  test, but no action"), D::N, D::S("before event Test: "), D::P(test), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Refine before the event (before) with the state "), D::P(predicate_value), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(8, log_info)?;
                    Ok((
                        error,
                        log_info,
                        (
                            blackboard,
                            instruction_list.cons(UpdateOrder::RefineValueBefore(event_case_address, predicate_value)),
                            propagate_list,
                            b::success(),
                        ),
                    ))
                } else {
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 9):"), D::N, D::E(eca), D::S("we do not know if the event before is kept,"), D::N, D::S("there is a  test, but no action"), D::N, D::S("before event Test: "), D::P(test), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::I("Event before (%i) is discarded", eid), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(9, log_info)?;
                    Ok((
                        error,
                        log_info,
                        (blackboard, instruction_list.cons(UpdateOrder::DiscardEvent(eid)), propagate_list, b::success()),
                    ))
                }
            } else {
                let (error, log_info, preview_event_case_address) = b::follow_pointer_up(p, hd, log_info, error, bb, eca);
                let preview_case_address = b::case_address_of_case_event_address(&preview_event_case_address);
                let (error, log_info, preview_case_value) = b::get(p, hd, log_info, error, &preview_case_address, bb);
                let (error, log_info, preview_predicate_value) =
                    b::predicate_value_of_case_value(p, hd, log_info, error, &preview_case_value);
                if pb::compatible(preview_predicate_value, predicate_value) {
                    if pb::more_refined(action, predicate_value) {
                        let (error, bool, log_info) =
                            last_chance_up(p, hd, log_info, error, bb, predicate_value, preview_event_case_address)?;
                        if bool {
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 10):"), D::N, D::E(eca), D::N, D::S("we do not know if the event before is kept,"), D::N, D::S(" there is an action"), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_up(10, log_info)?;
                            Ok((
                                error,
                                log_info,
                                (blackboard, instruction_list.cons(UpdateOrder::KeepEvent(eid)), propagate_list, b::success()),
                            ))
                        } else if pb::is_unknown(test) {
                            let (error, log_info, new_predicate_value) =
                                pb::disjunction(p, hd, log_info, error, test, predicate_value);
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 11):"), D::N, D::E(eca), D::N, D::S("we do not know if the event before is kept,"), D::N, D::S("there is an action, but no test"), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Refine before the event (before) with the state "), D::P(new_predicate_value), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_up(11, log_info)?;
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list
                                        .cons(UpdateOrder::RefineValueBefore(event_case_address, new_predicate_value)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        } else if pb::compatible(test, predicate_value) {
                            if pb::compatible(test, preview_predicate_value) {
                                let (error, log_info, new_test) =
                                    pb::conj(p, hd, log_info, error, test, preview_predicate_value);
                                let (error, log_info, new_predicate_value) =
                                    pb::disjunction(p, hd, log_info, error, new_test, predicate_value);
                                let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 12):"), D::N, D::N, D::S("we do not know if the event before is kept,"), D::N, D::S(" there is an action and a test"), D::N, D::S("before event Test:"), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Refine before the event (before) with the state "), D::P(new_predicate_value), D::N, D::S("***"), D::N]);
                                let log_info = sp::add_propagation_case_up(12, log_info)?;
                                Ok((
                                    error,
                                    log_info,
                                    (
                                        blackboard,
                                        instruction_list
                                            .cons(UpdateOrder::RefineValueBefore(event_case_address, new_predicate_value)),
                                        propagate_list,
                                        b::success(),
                                    ),
                                ))
                            } else {
                                let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 13):"), D::N, D::S("we do not know if the event before is kept,"), D::N, D::S(" there is an action and a test"), D::N, D::S("before event Test:"), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::I("Discard the event before (%i)", eid), D::N, D::S("***"), D::N]);
                                let log_info = sp::add_propagation_case_up(13, log_info)?;
                                Ok((
                                    error,
                                    log_info,
                                    (
                                        blackboard,
                                        instruction_list.cons(UpdateOrder::DiscardEvent(eid)),
                                        propagate_list,
                                        b::success(),
                                    ),
                                ))
                            }
                        } else {
                            let (error, log_info, prev_) = pb::disjunction(p, hd, log_info, error, predicate_value, test);
                            let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 14):"), D::N, D::S("we do not know if the event before is kept,"), D::N, D::S("there is an action and a test"), D::N, D::S("before event Test:"), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Refine before the event (before) with the state "), D::P(prev_), D::N, D::S("***"), D::N]);
                            let log_info = sp::add_propagation_case_up(14, log_info)?;
                            Ok((
                                error,
                                log_info,
                                (
                                    blackboard,
                                    instruction_list.cons(UpdateOrder::RefineValueBefore(event_case_address, prev_)),
                                    propagate_list,
                                    b::success(),
                                ),
                            ))
                        }
                    } else {
                        let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 15):"), D::N, D::E(eca), D::S("we do not know if the event before is kept,"), D::N, D::S(" there is an action and maybe a test"), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::I("Discard the event before (%i)", eid), D::N, D::S("***"), D::N]);
                        let log_info = sp::add_propagation_case_up(15, log_info)?;
                        Ok((
                            error,
                            log_info,
                            (blackboard, instruction_list.cons(UpdateOrder::DiscardEvent(eid)), propagate_list, b::success()),
                        ))
                    }
                } else if pb::more_refined(action, predicate_value) {
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 16):"), D::N, D::E(eca), D::S("we do not know if the event before is kept,"), D::N, D::S(" there is an action and a test"), D::N, D::S("before event Test:"), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Previous wire state: "), D::P(preview_predicate_value), D::N, D::I("Select the event before (%i)", eid), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(16, log_info)?;
                    Ok((
                        error,
                        log_info,
                        (blackboard, instruction_list.cons(UpdateOrder::KeepEvent(eid)), propagate_list, b::success()),
                    ))
                } else {
                    let (error, log_info) = debug_block!(p, hd, log_info, error, bb, [D::N, D::S("Propagate_up  (case 17):"), D::N, D::E(eca), D::S("we do not know if the event before is kept,"), D::N, D::S(" there is an action and a test"), D::N, D::S("before event Test:"), D::P(test), D::N, D::S("before event Action: "), D::P(action), D::N, D::S("Wire_state: "), D::P(predicate_value), D::N, D::S("Cut"), D::N, D::S("***"), D::N]);
                    let log_info = sp::add_propagation_case_up(17, log_info)?;
                    Ok((error, log_info, (blackboard, PList::new(), PList::new(), b::fail())))
                }
            }
        }
    }
}

/// `propagate parameter handler log_info error blackboard check
/// instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
pub fn propagate(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    check: PropagationCheck,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> R<Outcome> {
    match check {
        PropagationCheck::PropagateUp(x) => {
            propagate_up(parameter, handler, log_info, error, blackboard, x, instruction_list, propagate_list)
        }
        PropagationCheck::PropagateDown(x) => {
            propagate_down(parameter, handler, log_info, error, blackboard, x, instruction_list, propagate_list)
        }
    }
}

/// `(error, log_info, blackboard, instruction_list, propagate_list)`
type State = (Errors, LogInfo, Blackboard, UpdateOrderList, PropagationCheckList);

type CaseResult = Result<(State, AssignResult), Exn>;

/// `cut_case parameter handler case (error, log_info, blackboard,
/// instruction_list, propagate_list)`
fn cut_case(parameter: &Parameter, handler: &Handler, case: &EventCaseAddress, x: State) -> (State, AssignResult) {
    let (p, hd) = (parameter, handler);
    let (error, log_info, blackboard, instruction_list, propagate_list) = x;
    let (error, log_info, pointer_next) = b::follow_pointer_down(p, hd, log_info, error, &blackboard, case);
    let (error, log_info, pointer_previous) = b::follow_pointer_up(p, hd, log_info, error, &blackboard, case);
    // we remove the case
    let (error, log_info, (blackboard, result)) =
        b::refine(p, hd, log_info, error, &b::exist(case), &b::boolean(Some(false)), blackboard);
    if b::is_failed(result) {
        ((error, log_info, blackboard, PList::new(), PList::new()), result)
    } else if b::is_ignored(result) {
        ((error, log_info, blackboard, instruction_list, propagate_list), result)
    } else {
        let (error, log_info, blackboard) =
            b::dec(p, hd, log_info, error, &b::n_unresolved_events_in_column(case), blackboard);
        // we plug pointer next of the previous event
        let (error, log_info, blackboard) = b::overwrite(
            p,
            hd,
            log_info,
            error,
            &b::pointer_to_next(&pointer_previous),
            &b::pointer(&pointer_next),
            blackboard,
        );
        // we plug pointer previous of the next event
        let (error, log_info, blackboard) = b::overwrite(
            p,
            hd,
            log_info,
            error,
            &b::pointer_to_previous(&pointer_next),
            &b::pointer(&pointer_previous),
            blackboard,
        );
        ((error, log_info, blackboard, instruction_list, propagate_list), result)
    }
}

/// `look_down parameter handler log_info error blackboard propagate_list
/// case` (the blackboard is unchanged)
fn look_down(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    propagate_list: PropagationCheckList,
    case: &EventCaseAddress,
) -> Result<(Errors, LogInfo, PropagationCheckList), Exn> {
    if !parameter::LOOK_DOWN_FOR_BETTER_CUT {
        return Ok((error, log_info, propagate_list));
    }
    let (p, hd, bb) = (parameter, handler, blackboard);
    let (error, log_info, (_, _, _, action)) = b::get_static(p, hd, log_info, error, bb, case);
    if pb::is_unknown(action) {
        return Ok((error, log_info, propagate_list));
    }
    let list_values = pb::weakening(action);
    let (mut propagate_list, mut error, mut log_info) = (propagate_list, error, log_info);
    for value in list_values {
        let mut case = *case;
        let mut bool = false;
        loop {
            let ca = b::case_address_of_case_event_address(&case);
            let (e, l, case_value) = b::get(p, hd, log_info, error, &ca, bb);
            let (e, l, predicate_value) = b::predicate_value_of_case_value(p, hd, l, e, &case_value);
            if pb::more_refined(predicate_value, value) {
                let (e, l, pointer_next) = b::follow_pointer_down(p, hd, l, e, bb, &case);
                let l = sp::add_look_down_case(1, l)?;
                propagate_list = propagate_list.cons(PropagationCheck::PropagateUp(pointer_next));
                error = e;
                log_info = l;
                break;
            }
            let (e, l, next_case) = b::follow_pointer_down(p, hd, l, e, bb, &case);
            let (e, l, exist) = b::exist_case(p, hd, l, e, bb, &next_case);
            match exist {
                Some(true) => {
                    let l = sp::add_look_down_case(2, l)?;
                    error = e;
                    log_info = l;
                    break;
                }
                Some(false) => {
                    error = e;
                    log_info = l;
                    case = next_case;
                }
                None => {
                    let (e, l, (_, _, _, next_action)) = b::get_static(p, hd, l, e, bb, &next_case);
                    error = e;
                    log_info = l;
                    if pb::more_refined(next_action, value) {
                        if bool {
                            log_info = sp::add_look_down_case(3, log_info)?;
                            break;
                        }
                        case = next_case;
                        bool = true;
                    } else {
                        case = next_case;
                    }
                }
            }
        }
    }
    Ok((error, log_info, propagate_list))
}

/// `refine_value_after parameter handler log_info error blackboard address
/// value instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
fn refine_value_after(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    address: EventCaseAddress,
    value: PredicateValue,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> (Errors, LogInfo, Outcome) {
    let case_address = b::value_after(&address);
    let state = b::state(value);
    let (error, log_info, (blackboard, result)) =
        b::refine(parameter, handler, log_info, error, &case_address, &state, blackboard);
    if b::is_ignored(result) {
        (error, log_info, (blackboard, instruction_list, propagate_list, result))
    } else if b::is_failed(result) {
        (error, log_info, (blackboard, PList::new(), PList::new(), result))
    } else {
        let propagate_list =
            propagate_list.cons(PropagationCheck::PropagateDown(address)).cons(PropagationCheck::PropagateUp(address));
        (error, log_info, (blackboard, instruction_list, propagate_list, result))
    }
}

/// `refine_value_before parameter handler log_info error blackboard address
/// value instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
fn refine_value_before(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    address: EventCaseAddress,
    value: PredicateValue,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> (Errors, LogInfo, Outcome) {
    let (error, log_info, pointer_previous) =
        b::follow_pointer_up(parameter, handler, log_info, error, &blackboard, &address);
    refine_value_after(
        parameter,
        handler,
        log_info,
        error,
        blackboard,
        pointer_previous,
        value,
        instruction_list,
        propagate_list,
    )
}

/// `discard_case parameter handler case (error, log_info, blackboard,
/// instruction_list, propagate_list)`
fn discard_case(
    parameter: &Parameter,
    handler: &Handler,
    case: &EventCaseAddress,
    x: State,
) -> Result<(State, AssignResult), Exn> {
    let (p, hd) = (parameter, handler);
    let (error, log_info, blackboard, instruction_list, propagate_list) = x;
    let (error, log_info, pointer_next) = b::follow_pointer_down(p, hd, log_info, error, &blackboard, case);
    let (error, log_info, pointer_previous) = b::follow_pointer_up(p, hd, log_info, error, &blackboard, case);
    // we remove the case
    let (error, log_info, (blackboard, result)) =
        b::refine(p, hd, log_info, error, &b::exist(case), &b::boolean(Some(false)), blackboard);
    if b::is_failed(result) {
        return Ok(((error, log_info, blackboard, PList::new(), PList::new()), result));
    }
    if b::is_ignored(result) {
        return Ok(((error, log_info, blackboard, instruction_list, propagate_list), result));
    }
    let ca = b::case_address_of_case_event_address(case);
    let (error, log_info, case_value) = b::get(p, hd, log_info, error, &ca, &blackboard);
    let (error, log_info, predicate_value) = b::predicate_value_of_case_value(p, hd, log_info, error, &case_value);
    // the returned propagation list is dropped, as in OCaml
    let (error, log_info, (blackboard, instruction_list, _, result_)) = refine_value_after(
        p,
        hd,
        log_info,
        error,
        blackboard,
        pointer_previous,
        predicate_value,
        instruction_list,
        propagate_list.clone(),
    );
    if b::is_failed(result_) {
        return Ok(((error, log_info, blackboard, PList::new(), PList::new()), result_));
    }
    let (error, log_info, blackboard) =
        b::dec(p, hd, log_info, error, &b::n_unresolved_events_in_column(case), blackboard);
    let (error, log_info, (_, event, _, _)) = b::get_static(p, hd, log_info, error, &blackboard, case);
    let (error, log_info, level) = b::level_of_event(p, hd, log_info, error, &blackboard, event);
    let (error, log_info, blackboard) =
        b::dec(p, hd, log_info, error, &b::n_unresolved_events_in_column_at_level(case, level), blackboard);
    // we plug pointer next of the previous event
    let (error, log_info, blackboard) = b::overwrite(
        p,
        hd,
        log_info,
        error,
        &b::pointer_to_next(&pointer_previous),
        &b::pointer(&pointer_next),
        blackboard,
    );
    // we plug pointer previous of the next event
    let (error, log_info, blackboard) = b::overwrite(
        p,
        hd,
        log_info,
        error,
        &b::pointer_to_previous(&pointer_next),
        &b::pointer(&pointer_previous),
        blackboard,
    );
    let propagate_list = propagate_list
        .cons(PropagationCheck::PropagateUp(pointer_previous))
        .cons(PropagationCheck::PropagateDown(pointer_previous))
        .cons(PropagationCheck::PropagateUp(pointer_next));
    let (error, log_info, propagate_list) = look_down(p, hd, log_info, error, &blackboard, propagate_list, case)?;
    Ok(((error, log_info, blackboard, instruction_list, propagate_list), result))
}

/// `keep_case parameter handler case (error, log_info, blackboard,
/// instruction_list, propagate_list)`
fn keep_case(parameter: &Parameter, handler: &Handler, case: &EventCaseAddress, x: State) -> (State, AssignResult) {
    let (p, hd) = (parameter, handler);
    let (error, log_info, blackboard, instruction_list, propagate_list) = x;
    // we keep the case
    let (error, log_info, (blackboard, result)) =
        b::refine(p, hd, log_info, error, &b::exist(case), &b::boolean(Some(true)), blackboard);
    if b::is_failed(result) {
        return ((error, log_info, blackboard, PList::new(), PList::new()), result);
    }
    if b::is_ignored(result) {
        return ((error, log_info, blackboard, instruction_list, propagate_list), result);
    }
    let (error, log_info, pointer_previous) = b::follow_pointer_up(p, hd, log_info, error, &blackboard, case);
    let (error, log_info, _pointer_next) = b::follow_pointer_down(p, hd, log_info, error, &blackboard, case);
    let (error, log_info, (_seid, eid, test, action)) = b::get_static(p, hd, log_info, error, &blackboard, case);
    let (error, log_info, (blackboard, instruction_list, _, result_)) = refine_value_before(
        p,
        hd,
        log_info,
        error,
        blackboard,
        *case,
        test,
        instruction_list,
        propagate_list.clone(),
    );
    let (error, log_info, (blackboard, instruction_list, _, result__)) = refine_value_after(
        p,
        hd,
        log_info,
        error,
        blackboard,
        *case,
        action,
        instruction_list,
        propagate_list.clone(),
    );
    if b::is_failed(result_) || b::is_failed(result__) {
        return ((error, log_info, blackboard, PList::new(), PList::new()), b::fail());
    }
    let (error, log_info, blackboard) =
        b::dec(p, hd, log_info, error, &b::n_unresolved_events_in_column(case), blackboard);
    let (error, log_info, level) = b::level_of_event(p, hd, log_info, error, &blackboard, eid);
    let (error, log_info, blackboard) =
        b::dec(p, hd, log_info, error, &b::n_unresolved_events_in_column_at_level(case, level), blackboard);
    let propagate_list = propagate_list
        .cons(PropagationCheck::PropagateUp(pointer_previous))
        .cons(PropagationCheck::PropagateDown(pointer_previous))
        .cons(PropagationCheck::PropagateDown(*case))
        .cons(PropagationCheck::PropagateUp(*case));
    ((error, log_info, blackboard, instruction_list, propagate_list), result)
}

/// The case loop of `keep_event`/`gen_event` (`aux`)
fn fold_cases(
    list: &PList<EventCaseAddress>,
    x: State,
    f: &mut dyn FnMut(&EventCaseAddress, State) -> CaseResult,
) -> Result<(State, AssignResult), Exn> {
    let (mut x, mut success) = (x, b::ignore());
    for t in list.iter() {
        let (y, success2) = f(t, x)?;
        x = y;
        if b::is_ignored(success2) {
        } else if b::is_succeeded(success2) {
            success = success2;
        } else {
            return Ok((x, success2));
        }
    }
    Ok((x, success))
}

/// `keep_event parameter handler log_info error blackboard step_id
/// instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
fn keep_event(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    step_id: StepId,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> R<Outcome> {
    let (p, hd) = (parameter, handler);
    let (error, log_info, (blackboard, success)) =
        b::refine(p, hd, log_info, error, &b::is_exist_event(step_id), &b::boolean(Some(true)), blackboard);
    if b::is_failed(success) {
        return Ok((error, log_info, (blackboard, PList::new(), PList::new(), success)));
    }
    if b::is_ignored(success) {
        return Ok((error, log_info, (blackboard, instruction_list, propagate_list, success)));
    }
    let log_info = sp::inc_selected_events(log_info);
    if DEBUG_MODE {
        let _ = debug(
            p,
            hd,
            log_info.clone(),
            error.clone(),
            &blackboard,
            &[D::N, D::S("***"), D::N, D::I("We keep event %i", step_id), D::N, D::S("***"), D::N],
        );
    }
    let (error, log_info, blackboard) = b::dec(p, hd, log_info, error, &b::n_unresolved_events(), blackboard);
    let (error, log_info, list) = b::case_list_of_eid(p, hd, log_info, error, &blackboard, step_id);
    let ((error, log_info, blackboard, instruction_list, propagate_list), success) = fold_cases(
        &list,
        (error, log_info, blackboard, instruction_list, propagate_list),
        &mut |t, x| Ok(keep_case(p, hd, t, x)),
    )?;
    Ok((error, log_info, (blackboard, instruction_list, propagate_list, success)))
}

/// `gen_event f_case g parameter handler log_info error blackboard step_id
/// instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
fn gen_event(
    f_case: fn(&Parameter, &Handler, &EventCaseAddress, State) -> CaseResult,
    g: fn(LogInfo) -> LogInfo,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    step_id: StepId,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> R<Outcome> {
    let (p, hd) = (parameter, handler);
    let (error, log_info, (blackboard, success)) =
        b::refine(p, hd, log_info, error, &b::is_exist_event(step_id), &b::boolean(Some(false)), blackboard);
    if b::is_failed(success) {
        return Ok((error, log_info, (blackboard, PList::new(), PList::new(), success)));
    }
    if b::is_ignored(success) {
        return Ok((error, log_info, (blackboard, instruction_list, propagate_list, success)));
    }
    if DEBUG_MODE {
        let _ = debug(
            p,
            hd,
            log_info.clone(),
            error.clone(),
            &blackboard,
            &[D::N, D::S("***"), D::N, D::I("We remove event %i", step_id), D::N, D::S("***"), D::N],
        );
    }
    let log_info = g(log_info);
    let (error, log_info, blackboard) = b::dec(p, hd, log_info, error, &b::n_unresolved_events(), blackboard);
    let (error, log_info, level) = b::level_of_event(p, hd, log_info, error, &blackboard, step_id);
    let (error, log_info, blackboard) =
        b::dec(p, hd, log_info, error, &b::n_unresolved_events_at_level(level), blackboard);
    let (error, log_info, list) = b::case_list_of_eid(p, hd, log_info, error, &blackboard, step_id);
    let ((error, log_info, blackboard, instruction_list, propagate_list), success) = fold_cases(
        &list,
        (error, log_info, blackboard, instruction_list, propagate_list),
        &mut |t, x| f_case(p, hd, t, x),
    )?;
    Ok((error, log_info, (blackboard, instruction_list, propagate_list, success)))
}

fn cut_case_r(p: &Parameter, hd: &Handler, case: &EventCaseAddress, x: State) -> Result<(State, AssignResult), Exn> {
    Ok(cut_case(p, hd, case, x))
}

/// `apply_instruction parameter handler log_info error blackboard
/// instruction instruction_list propagate_list`
#[allow(clippy::too_many_arguments)]
pub fn apply_instruction(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    instruction: UpdateOrder,
    instruction_list: UpdateOrderList,
    propagate_list: PropagationCheckList,
) -> R<Outcome> {
    let (p, hd) = (parameter, handler);
    match instruction {
        UpdateOrder::KeepEvent(step_id) => {
            keep_event(p, hd, log_info, error, blackboard, step_id, instruction_list, propagate_list)
        }
        UpdateOrder::CutEvent(step_id) => gen_event(
            cut_case_r,
            sp::inc_cut_events,
            p,
            hd,
            log_info,
            error,
            blackboard,
            step_id,
            instruction_list,
            propagate_list,
        ),
        UpdateOrder::DiscardEvent(step_id) => gen_event(
            discard_case,
            sp::inc_removed_events,
            p,
            hd,
            log_info,
            error,
            blackboard,
            step_id,
            instruction_list,
            propagate_list,
        ),
        UpdateOrder::RefineValueAfter(address, value) => Ok(refine_value_after(
            p,
            hd,
            log_info,
            error,
            blackboard,
            address,
            value,
            instruction_list,
            propagate_list,
        )),
        UpdateOrder::RefineValueBefore(address, value) => Ok(refine_value_before(
            p,
            hd,
            log_info,
            error,
            blackboard,
            address,
            value,
            instruction_list,
            propagate_list,
        )),
        UpdateOrder::Skip => Ok((error, log_info, (blackboard, instruction_list, propagate_list, b::ignore()))),
    }
}

/// `_keep x`
pub fn keep(x: StepId) -> UpdateOrder {
    UpdateOrder::KeepEvent(x)
}
