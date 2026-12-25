//! Port of core/cflow/blackboard.ml (module `Blackboard`, the `B` of
//! `S.PH.B`): the blackboard of the branch-and-cut engine (one column of
//! cases per wire of the pre-blackboard), its undo stack, and its
//! import/export functions.
//!
//! Mutation and backtracking (as in OCaml):
//! - [`Blackboard`] is a record whose mutable arrays are shared by every
//!   copy (`Rc`/`Rc<RefCell<..>>`): `{blackboard with ..}` = `clone` +
//!   field update, so the old copies see the in-place writes (cases,
//!   selected events, weights) exactly as in OCaml. The persistent fields
//!   (`current_stack`, `stack`, `n_unresolved_events`,
//!   `n_unresolved_events_by_level`) are per copy.
//! - The functions that return a blackboard take it by value.
//! - `refine`/`overwrite`/`dec` push `(address, old value)` onto
//!   `current_stack`; `branch` pushes `current_stack` onto `stack`;
//!   `reset_last_branching` writes back the old values of `current_stack`
//!   (most recent first) and pops `stack`.
//! - Every `A.t` is a [`DynArray`] (default past the end; the printers go
//!   over the whole capacity, e.g. `weigth_of_predicate_id` is created
//!   empty and grows by doubling). The inner columns of `blackboard` share
//!   the default column (one `Rc`) past `n_predicate_id`.
//! - `import` counts the unresolved events of each level for the event ids
//!   `0 .. n_events - 1` (fixed upstream bug UB-59, dev/oracle/known_diffs/
//!   UB-59.patch: OCaml counted `1 .. n_events`), and drops the error log
//!   of `get_level_of_event` in its column loop, as OCaml does.
//! - `print_blackboard` keeps the error log of the printing of the older
//!   stacks (fixed upstream bug UB-60, latent and output-neutral: OCaml
//!   dropped it).
//! - Negative indices (unchecked in OCaml, never used) read the default and
//!   writes to them are ignored.

use crate::blackboard_generation::{
    self as pb, aget, aset, Observable, PreBlackboard, PredicateId, PredicateInfo, PredicateValue, StepId, StepShortId,
};
use crate::cflow_handler::{self, Handler, Parameter};
use crate::kappa_instantiation::SideEffect;
use crate::parameter;
use crate::priority::{self, Level, LevelMap, Priorities};
use crate::story_json::CurrentCompressionMode;
use kappa_ds::dyn_array::DynArray;
use kappa_ds::error::KappaError;
use kappa_ds::map::Map;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Encoding, Logger};
use kappa_params::exception;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::kappa_files;
use kappa_params::plist::PList;
use kappa_params::story_profiling::{self as sp, LogInfo};
use kappa_trace::{self as trace, Step};
use std::cell::RefCell;
use std::rc::Rc;

/// `debug_mode`
pub const DEBUG_MODE: bool = false;

const FILE: &str = "core/cflow/blackboard.ml";

fn warn<T>(
    parameter: &Parameter,
    log_info: LogInfo,
    error: Errors,
    line: i64,
    message: &str,
    exn: Exn,
    default: T,
) -> (Errors, LogInfo, T) {
    let (error, a) =
        exception::warn(cflow_handler::get_kasa_parameters(parameter), error, (FILE, line), message, exn, default);
    (error, log_info, a)
}

fn incompatible() -> Exn {
    Exn::Failure("Incompatible address and value in function Blackboard.set".into())
}

// ---------------------------------------------------------------------------
// assign results, pointers, addresses, values
// ---------------------------------------------------------------------------

/// `assign_result`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignResult {
    Fail,
    Success,
    Ignore,
}

/// `pointer`
pub type Pointer = StepShortId;

/// `success`
pub fn success() -> AssignResult {
    AssignResult::Success
}
/// `ignore`
pub fn ignore() -> AssignResult {
    AssignResult::Ignore
}
/// `fail`
pub fn fail() -> AssignResult {
    AssignResult::Fail
}
/// `is_ignored`
pub fn is_ignored(x: AssignResult) -> bool {
    x == AssignResult::Ignore
}
/// `is_failed`
pub fn is_failed(x: AssignResult) -> bool {
    x == AssignResult::Fail
}
/// `is_succeeded`
pub fn is_succeeded(x: AssignResult) -> bool {
    x == AssignResult::Success
}

const NULL_POINTER: Pointer = pb::DUMMY_STEP_SHORT_ID;
fn is_null_pointer(x: Pointer) -> bool {
    x == NULL_POINTER
}
const POINTER_BEFORE_BLACKBOARD: Pointer = pb::ZERO_STEP_SHORT_ID;
fn is_null_pointer_step_id(x: StepId) -> bool {
    x == pb::DUMMY_STEP_ID
}
/// `is_before_blackboard`
pub fn is_before_blackboard(x: Pointer) -> bool {
    x == POINTER_BEFORE_BLACKBOARD
}
/// `build_pointer`
pub fn build_pointer(i: StepShortId) -> Pointer {
    i
}

/// `event_case_address`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventCaseAddress {
    pub column_predicate_id: PredicateId,
    pub row_short_event_id: Pointer,
}

/// `predicate_id_of_case_address`
pub fn predicate_id_of_case_address(x: &EventCaseAddress) -> PredicateId {
    x.column_predicate_id
}

/// `is_boundary`
pub fn is_boundary(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    _blackboard: &Blackboard,
    event_address: &EventCaseAddress,
) -> (Errors, LogInfo, bool) {
    (error, log_info, is_before_blackboard(event_address.row_short_event_id))
}

/// `build_event_case_address pid seid`
pub fn build_event_case_address(pid: PredicateId, seid: Pointer) -> EventCaseAddress {
    EventCaseAddress { column_predicate_id: pid, row_short_event_id: seid }
}

/// `case_address`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaseAddress {
    NUnresolvedEventsInColumnAtLevel(PredicateId, Level),
    NUnresolvedEventsInColumn(PredicateId),
    PointerToNext(EventCaseAddress),
    ValueAfter(EventCaseAddress),
    ValueBefore(EventCaseAddress),
    PointerToPrevious(EventCaseAddress),
    NUnresolvedEvents,
    NUnresolvedEventsAtLevel(Level),
    Exist(EventCaseAddress),
    KeepEvent(StepId),
}

/// `is_exist_event i`
pub fn is_exist_event(i: StepId) -> CaseAddress {
    CaseAddress::KeepEvent(i)
}
/// `n_unresolved_events_in_column i`
pub fn n_unresolved_events_in_column(i: &EventCaseAddress) -> CaseAddress {
    CaseAddress::NUnresolvedEventsInColumn(i.column_predicate_id)
}
/// `n_unresolved_events_in_column_at_level i j`
pub fn n_unresolved_events_in_column_at_level(i: &EventCaseAddress, j: Level) -> CaseAddress {
    CaseAddress::NUnresolvedEventsInColumnAtLevel(i.column_predicate_id, j)
}
/// `pointer_to_next e`
pub fn pointer_to_next(e: &EventCaseAddress) -> CaseAddress {
    CaseAddress::PointerToNext(*e)
}
/// `value_after e`
pub fn value_after(e: &EventCaseAddress) -> CaseAddress {
    CaseAddress::ValueAfter(*e)
}
/// `value_before e` (not in the OCaml signature)
pub fn value_before(e: &EventCaseAddress) -> CaseAddress {
    CaseAddress::ValueBefore(*e)
}
/// `pointer_to_previous e`
pub fn pointer_to_previous(e: &EventCaseAddress) -> CaseAddress {
    CaseAddress::PointerToPrevious(*e)
}
/// `n_unresolved_events`
pub fn n_unresolved_events() -> CaseAddress {
    CaseAddress::NUnresolvedEvents
}
/// `n_unresolved_events_at_level i`
pub fn n_unresolved_events_at_level(i: Level) -> CaseAddress {
    CaseAddress::NUnresolvedEventsAtLevel(i)
}
/// `exist e`
pub fn exist(e: &EventCaseAddress) -> CaseAddress {
    CaseAddress::Exist(*e)
}

/// `case_value`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaseValue {
    State(PredicateValue),
    Counter(i64),
    Pointer(Pointer),
    Boolean(Option<bool>),
}

/// `print_case_value parameter x`
pub fn print_case_value(parameter: &Parameter, x: &CaseValue) {
    let log = cflow_handler::get_debugging_channel(parameter);
    match *x {
        CaseValue::State(x) => {
            lfprintf!(log, "State! ");
            pb::print_predicate_value(log, x);
            loggers::print_newline(log);
        }
        CaseValue::Counter(i) => {
            lfprintf!(log, "Counter %i", i);
            loggers::print_newline(log);
        }
        CaseValue::Pointer(i) => {
            lfprintf!(log, "Pointer %i", pb::int_of_step_short_id(i));
            loggers::print_newline(log);
        }
        CaseValue::Boolean(b) => {
            lfprintf!(
                log,
                "Boolean %s",
                match b {
                    None => "?",
                    Some(true) => "true",
                    _ => "false",
                }
            );
            loggers::print_newline(log);
        }
    }
}

/// `string_of_pointer seid`
pub fn string_of_pointer(seid: Pointer) -> String {
    format!("event seid {}", pb::int_of_step_short_id(seid))
}

/// `print_pointer log seid`
pub fn print_pointer(log: &Logger, seid: Pointer) {
    lfprintf!(log, "%s", string_of_pointer(seid))
}

/// `state predicate_value`
pub fn state(predicate_value: PredicateValue) -> CaseValue {
    CaseValue::State(predicate_value)
}
/// `pointer p`
pub fn pointer(p: &EventCaseAddress) -> CaseValue {
    CaseValue::Pointer(p.row_short_event_id)
}
/// `boolean b`
pub fn boolean(b: Option<bool>) -> CaseValue {
    CaseValue::Boolean(b)
}

/// `case_address_of_case_event_address event_address`
pub fn case_address_of_case_event_address(event_address: &EventCaseAddress) -> CaseAddress {
    CaseAddress::ValueAfter(*event_address)
}

/// `predicate_value_of_case_value parameter handler log_info error case_value`
pub fn predicate_value_of_case_value(
    parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    case_value: &CaseValue,
) -> (Errors, LogInfo, PredicateValue) {
    match *case_value {
        CaseValue::State(x) => (error, log_info, x),
        CaseValue::Counter(_) | CaseValue::Pointer(_) | CaseValue::Boolean(_) => {
            print_case_value(parameter, case_value);
            warn(
                parameter,
                log_info,
                error,
                336,
                "wrong kind of case_value in predicate_value_of_case_value",
                Exn::Failure("predicate_value_of_case_value".into()),
                pb::unknown(),
            )
        }
    }
}

/// `assignment`
pub type Assignment = (CaseAddress, CaseValue);

fn bool_strictly_more_refined(x: Option<bool>, y: Option<bool>) -> bool {
    matches!((x, y), (Some(_), None))
}

/// `strictly_more_refined` on case values (`g PB.strictly_more_refined
/// bool_strictly_more_refined __POS__`)
fn strictly_more_refined(
    parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    x: &CaseValue,
    y: &CaseValue,
) -> (Errors, LogInfo, bool) {
    match (*x, *y) {
        (CaseValue::State(x), CaseValue::State(y)) => (error, log_info, pb::strictly_more_refined(x, y)),
        (CaseValue::Boolean(x), CaseValue::Boolean(y)) => (error, log_info, bool_strictly_more_refined(x, y)),
        _ => {
            let string = format!("{FILE}, line: 360");
            warn(
                parameter,
                log_info,
                error,
                360,
                "Counters and/or Pointers should not be compared",
                Exn::Failure(format!("{string} Comparison between pointers and counters")),
                false,
            )
        }
    }
}

/// `case_info_static`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaseInfoStatic {
    pub row_short_id: StepShortId,
    pub event_id: StepId,
    pub test: PredicateValue,
    pub action: PredicateValue,
}

/// `case_info_dynamic`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaseInfoDynamic {
    pub pointer_previous: Pointer,
    pub pointer_next: Pointer,
    pub state_after: PredicateValue,
    pub selected: Option<bool>,
}

/// `case_info`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaseInfo {
    pub static_: CaseInfoStatic,
    pub dynamic: CaseInfoDynamic,
}

const DUMMY_CASE_INFO_STATIC: CaseInfoStatic = CaseInfoStatic {
    row_short_id: pb::DUMMY_STEP_SHORT_ID,
    event_id: pb::DUMMY_STEP_ID,
    test: pb::UNKNOWN,
    action: pb::UNKNOWN,
};

const DUMMY_CASE_INFO_DYNAMIC: CaseInfoDynamic =
    CaseInfoDynamic { pointer_previous: NULL_POINTER, pointer_next: NULL_POINTER, state_after: pb::UNKNOWN, selected: None };

/// `dummy_case_info`
pub const DUMMY_CASE_INFO: CaseInfo = CaseInfo { static_: DUMMY_CASE_INFO_STATIC, dynamic: DUMMY_CASE_INFO_DYNAMIC };

fn correct_pointer(seid: StepShortId, size: i64) -> Pointer {
    let int_seid = pb::int_of_step_short_id(seid);
    if int_seid < 0 {
        POINTER_BEFORE_BLACKBOARD
    } else if int_seid >= size {
        pb::step_short_id_of_int(size)
    } else {
        seid
    }
}

fn init_info_dynamic(seid: StepShortId, size: i64) -> CaseInfoDynamic {
    CaseInfoDynamic {
        pointer_previous: correct_pointer(pb::dec_step_short_id(seid), size),
        pointer_next: correct_pointer(pb::inc_step_short_id(seid), size),
        state_after: pb::UNKNOWN,
        selected: None,
    }
}

fn init_info_static(seid: StepShortId, (eid, _, test, action): pb::WireEvent) -> CaseInfoStatic {
    CaseInfoStatic { row_short_id: seid, event_id: eid, test, action }
}

fn init_info(seid: StepShortId, size: i64, triple: pb::WireEvent) -> CaseInfo {
    CaseInfo { static_: init_info_static(seid, triple), dynamic: init_info_dynamic(seid, size) }
}

/// `stack`: assignments, the last one first
pub type Stack = PList<Assignment>;

/// a column of the blackboard (mutable, shared)
pub type Column = Rc<RefCell<DynArray<CaseInfo>>>;

/// a mutable array of counters shared by the copies of a blackboard
pub type Counters = Rc<RefCell<DynArray<i64>>>;

/// `blackboard`
#[derive(Debug, Clone)]
pub struct Blackboard {
    pub event: Rc<DynArray<Step>>,
    /// maps each wire id to its wire label
    pub pre_column_map_inv: Rc<DynArray<PredicateInfo>>,
    /// OCaml list order
    pub forced_events: Rc<Vec<Observable>>,
    pub n_predicate_id: i64,
    pub n_eid: i64,
    pub n_seid: Rc<DynArray<i64>>,
    pub current_stack: Stack,
    pub stack: PList<Stack>,
    pub blackboard: Rc<DynArray<Column>>,
    pub selected_events: Rc<RefCell<DynArray<Option<bool>>>>,
    pub weigth_of_predicate_id: Counters,
    pub weigth_of_predicate_id_by_level: LevelMap<Counters>,
    pub used_predicate_id: Rc<DynArray<bool>>,
    pub n_unresolved_events: i64,
    pub n_unresolved_events_by_level: LevelMap<i64>,
    pub last_linked_event_of_predicate_id: Rc<DynArray<StepShortId>>,
    /// the cases of each event (the last one added first)
    pub event_case_list: Rc<DynArray<PList<EventCaseAddress>>>,
    pub side_effect_of_event: Rc<DynArray<SideEffect>>,
    pub fictitious_observable: Option<StepId>,
    pub level_of_event: Rc<DynArray<Level>>,
}

/// `tick profiling_info`
pub fn tick(profiling_info: LogInfo) -> (bool, LogInfo) {
    sp::tick(profiling_info)
}

/// `level_of_event parameter handler log_info error blackboard eid`
pub fn level_of_event(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    eid: StepId,
) -> (Errors, LogInfo, Level) {
    (error, log_info, *aget(&blackboard.level_of_event, pb::int_of_step_id(eid)))
}

/// `get_event blackboard k`
pub fn get_event(blackboard: &Blackboard, k: StepId) -> Step {
    aget(&blackboard.event, pb::int_of_step_id(k)).clone()
}

/// `get_n_eid`
pub fn get_n_eid(blackboard: &Blackboard) -> i64 {
    blackboard.n_eid
}

/// `get_stack_depth`
pub fn get_stack_depth(blackboard: &Blackboard) -> i64 {
    blackboard.stack.len() as i64
}

/// `forced_events` (OCaml list order)
pub fn forced_events(blackboard: &Blackboard) -> Vec<Observable> {
    (*blackboard.forced_events).clone()
}

/// `side_effect_of_event blackboard i`
pub fn side_effect_of_event(blackboard: &Blackboard, i: StepId) -> SideEffect {
    aget(&blackboard.side_effect_of_event, pb::int_of_step_id(i)).clone()
}

/// `case_list_of_eid parameter handler log_info error blackboard eid` (the
/// list in OCaml order)
pub fn case_list_of_eid(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    eid: StepId,
) -> (Errors, LogInfo, PList<EventCaseAddress>) {
    (error, log_info, aget(&blackboard.event_case_list, pb::int_of_step_id(eid)).clone())
}

fn get_case_raw(blackboard: &Blackboard, case_address: &EventCaseAddress) -> CaseInfo {
    let column = aget(&blackboard.blackboard, case_address.column_predicate_id);
    let c = *aget(&column.borrow(), pb::int_of_step_short_id(case_address.row_short_event_id));
    c
}

fn get_case(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    case_address: &EventCaseAddress,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, CaseInfo) {
    (error, log_info, get_case_raw(blackboard, case_address))
}

/// `get_static parameter handler log_info error blackboard address`:
/// (row short id, event id, test, action)
pub fn get_static(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    address: &EventCaseAddress,
) -> (Errors, LogInfo, (StepShortId, StepId, PredicateValue, PredicateValue)) {
    let (error, log_info, case) = get_case(parameter, handler, log_info, error, address, blackboard);
    let s = case.static_;
    (error, log_info, (s.row_short_id, s.event_id, s.test, s.action))
}

/// `print_event_case_address parameter handler log_info error blackboard case`
pub fn print_event_case_address(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    case: &EventCaseAddress,
) -> (Errors, LogInfo, ()) {
    let (error, log_info, (_, eid, _, _)) = get_static(parameter, handler, log_info, error, blackboard, case);
    lfprintf!(
        cflow_handler::get_logger(parameter),
        "Event: %i, Predicate: %i@.",
        pb::int_of_step_id(eid),
        predicate_id_of_case_address(case)
    );
    (error, log_info, ())
}

/// `print_case_address` (debugging)
pub fn print_case_address(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    x: &CaseAddress,
) -> (Errors, LogInfo, ()) {
    let logger = cflow_handler::get_logger(parameter);
    match x {
        CaseAddress::NUnresolvedEventsInColumnAtLevel(i, j) => {
            lfprintf!(logger, "n_unresolved_events_in_pred %i %s@.", *i, priority::string_of_level(*j));
            (error, log_info, ())
        }
        CaseAddress::NUnresolvedEventsInColumn(i) => {
            lfprintf!(logger, "n_unresolved_events_in_pred %i @.", *i);
            (error, log_info, ())
        }
        CaseAddress::PointerToNext(e) => {
            lfprintf!(logger, "Pointer");
            print_event_case_address(parameter, handler, log_info, error, blackboard, e)
        }
        CaseAddress::ValueAfter(e) => {
            lfprintf!(logger, "Value_after  ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, e)
        }
        CaseAddress::ValueBefore(e) => {
            lfprintf!(logger, "Value_before ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, e)
        }
        CaseAddress::PointerToPrevious(e) => {
            lfprintf!(logger, "Pointer_before ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, e)
        }
        CaseAddress::NUnresolvedEventsAtLevel(i) => {
            lfprintf!(
                cflow_handler::get_debugging_channel(parameter),
                "Unresolved_events_at_level %s",
                priority::string_of_level(*i)
            );
            (error, log_info, ())
        }
        CaseAddress::NUnresolvedEvents => {
            lfprintf!(logger, "Unresolved_events");
            (error, log_info, ())
        }
        CaseAddress::Exist(e) => {
            lfprintf!(logger, "Exist ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, e)
        }
        CaseAddress::KeepEvent(i) => {
            lfprintf!(logger, "Keep %i", pb::int_of_step_id(*i));
            (error, log_info, ())
        }
    }
}

/// `get_npredicate_id`
pub fn get_npredicate_id(blackboard: &Blackboard) -> i64 {
    blackboard.n_predicate_id
}

/// `get_n_unresolved_events_of_pid_by_level blackboard pid level`
pub fn get_n_unresolved_events_of_pid_by_level(blackboard: &Blackboard, pid: PredicateId, level: Level) -> i64 {
    match blackboard.weigth_of_predicate_id_by_level.find_option(&level) {
        Some(x) => *aget(&x.borrow(), pid),
        None => 0,
    }
}

/// `get_n_unresolved_events_of_pid blackboard pid`
pub fn get_n_unresolved_events_of_pid(blackboard: &Blackboard, pid: PredicateId) -> i64 {
    *aget(&blackboard.weigth_of_predicate_id.borrow(), pid)
}

/// `get_n_unresolved_events`
pub fn get_n_unresolved_events(blackboard: &Blackboard) -> i64 {
    blackboard.n_unresolved_events
}

fn get_pointer_next(case: &CaseInfo) -> Pointer {
    case.dynamic.pointer_next
}

/// `follow_pointer_down parameter handler log_info error blackboard address`
pub fn follow_pointer_down(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    address: &EventCaseAddress,
) -> (Errors, LogInfo, EventCaseAddress) {
    let (error, log_info, case) = get_case(parameter, handler, log_info, error, address, blackboard);
    (error, log_info, EventCaseAddress { row_short_event_id: case.dynamic.pointer_next, ..*address })
}

/// `follow_pointer_up parameter handler log_info error blackboard address`
pub fn follow_pointer_up(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    address: &EventCaseAddress,
) -> (Errors, LogInfo, EventCaseAddress) {
    let (error, log_info, case) = get_case(parameter, handler, log_info, error, address, blackboard);
    (error, log_info, EventCaseAddress { row_short_event_id: case.dynamic.pointer_previous, ..*address })
}

/// `get_first_linked_event blackboard pid`
pub fn get_first_linked_event(blackboard: &Blackboard, pid: PredicateId) -> Option<StepShortId> {
    if pid < 0 || pid >= blackboard.n_predicate_id {
        None
    } else {
        Some(pb::ZERO_STEP_SHORT_ID)
    }
}

/// `get_last_linked_event blackboard pid`
pub fn get_last_linked_event(blackboard: &Blackboard, pid: PredicateId) -> Option<StepShortId> {
    if pid < 0 || pid >= blackboard.n_predicate_id {
        None
    } else {
        Some(*aget(&blackboard.last_linked_event_of_predicate_id, pid))
    }
}

// ---------------------------------------------------------------------------
// pretty printing
// ---------------------------------------------------------------------------

fn print_known_case(log: &Logger, pref: &str, inf: &str, suf: &str, case: &CaseInfo) {
    lfprintf!(log, "%stest:", pref);
    pb::print_predicate_value(log, case.static_.test);
    lfprintf!(log, "/eid:%i/action:", pb::int_of_step_id(case.static_.event_id));
    pb::print_predicate_value(log, case.static_.action);
    lfprintf!(log, "%s", inf);
    pb::print_predicate_value(log, case.dynamic.state_after);
    lfprintf!(log, "%s", suf);
}

fn print_case(log: &Logger, case: &CaseInfo) {
    match case.dynamic.selected {
        Some(false) => {}
        Some(true) => print_known_case(log, "", " ", " ", case),
        None => print_known_case(log, "?(", ") ", " ", case),
    }
}

fn print_address(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    address: &CaseAddress,
) -> (Errors, LogInfo, ()) {
    let log = cflow_handler::get_debugging_channel(parameter);
    match address {
        CaseAddress::KeepEvent(i) => {
            lfprintf!(log, "Is the event %i selected ? ", pb::int_of_step_id(*i));
            (error, log_info, ())
        }
        CaseAddress::Exist(i) => {
            lfprintf!(log, "Is the case ");
            let (error, log_info, ()) = print_event_case_address(parameter, handler, log_info, error, blackboard, i);
            lfprintf!(log, "selected ? ");
            (error, log_info, ())
        }
        CaseAddress::NUnresolvedEventsInColumnAtLevel(i, j) => {
            lfprintf!(
                log,
                "Number of unresolved events for the predicate %i at level %s",
                *i,
                priority::string_of_level(*j)
            );
            (error, log_info, ())
        }
        CaseAddress::NUnresolvedEventsInColumn(i) => {
            lfprintf!(log, "Number of unresolved events for the predicate %i", *i);
            (error, log_info, ())
        }
        CaseAddress::PointerToNext(i) => {
            lfprintf!(log, "Prochain \u{c3}\u{a9}v\u{c3}\u{a9}nement agissant sur ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, i)
        }
        CaseAddress::ValueAfter(i) => {
            lfprintf!(log, "Valeur apr\u{c3}\u{a8}s ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, i)
        }
        CaseAddress::ValueBefore(i) => {
            lfprintf!(log, "Valeur avant ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, i)
        }
        CaseAddress::PointerToPrevious(i) => {
            lfprintf!(log, "Evenement pr\u{c3}\u{a9}c\u{c3}\u{a9}sent agissant sur ");
            print_event_case_address(parameter, handler, log_info, error, blackboard, i)
        }
        CaseAddress::NUnresolvedEvents => {
            lfprintf!(log, "Nombre d'\u{c3}\u{a9}v\u{c3}\u{a9}nements non r\u{c3}\u{a9}solu");
            (error, log_info, ())
        }
        CaseAddress::NUnresolvedEventsAtLevel(i) => {
            lfprintf!(
                log,
                "Nombre d'\u{c3}\u{a9}v\u{c3}\u{a9}nements non r\u{c3}\u{a9}solu at level %s",
                priority::string_of_level(*i)
            );
            (error, log_info, ())
        }
    }
}

/// `string_of_value value`
pub fn string_of_value(value: &CaseValue) -> String {
    match *value {
        CaseValue::State(pb) => pb::string_of_predicate_value(pb),
        CaseValue::Counter(i) => format!("Counter {i}"),
        CaseValue::Pointer(i) => string_of_pointer(i),
        CaseValue::Boolean(b) => match b {
            None => "?".into(),
            Some(true) => "Yes".into(),
            Some(false) => "No".into(),
        },
    }
}

/// `print_value log value`
pub fn print_value(log: &Logger, value: &CaseValue) {
    match *value {
        CaseValue::State(pb) => pb::print_predicate_value(log, pb),
        CaseValue::Counter(i) => lfprintf!(log, "Counter %i", i),
        CaseValue::Pointer(i) => print_pointer(log, i),
        CaseValue::Boolean(b) => lfprintf!(
            log,
            "%s",
            match b {
                None => "?",
                Some(true) => "Yes",
                Some(false) => "No",
            }
        ),
    }
}

fn print_assignment(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    (address, value): &Assignment,
) -> (Errors, LogInfo) {
    let (error, log_info, ()) = print_address(parameter, handler, log_info, error, blackboard, address);
    print_value(cflow_handler::get_debugging_channel(parameter), value);
    (error, log_info)
}

/// `print_blackboard parameter handler log_info error blackboard`
pub fn print_blackboard(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, ()) {
    let log = cflow_handler::get_debugging_channel(parameter);
    lfprintf!(log, "**BLACKBOARD**");
    loggers::print_newline(log);
    lfprintf!(log, "%i wires, %i events", blackboard.n_predicate_id, blackboard.n_eid);
    loggers::print_newline(log);
    lfprintf!(log, "*wires:*");
    loggers::print_newline(log);
    for (i, array) in blackboard.blackboard.as_slice().iter().enumerate() {
        lfprintf!(log, "%i", i as i64);
        loggers::print_newline(log);
        if *aget(&blackboard.used_predicate_id, i as i64) {
            lfprintf!(log, "*wires %i: ", i as i64);
            loggers::print_newline(log);
            let mut j = pb::int_of_step_short_id(POINTER_BEFORE_BLACKBOARD);
            loop {
                lfprintf!(log, "* %i:", j);
                loggers::print_newline(log);
                let case = *aget(&array.borrow(), j);
                print_case(log, &case);
                let j2 = pb::int_of_step_short_id(get_pointer_next(&case));
                if j == j2 {
                    break;
                }
                j = j2;
            }
        }
        loggers::print_newline(log);
    }
    lfprintf!(log, "*stacks*");
    loggers::print_newline(log);
    let (mut error, mut log_info) = (error, log_info);
    let current: Vec<Assignment> = blackboard.current_stack.to_vec();
    for a in current.iter().rev() {
        let (e, l) = print_assignment(parameter, handler, log_info, error, blackboard, a);
        error = e;
        log_info = l;
    }
    loggers::print_newline(log);
    // UB-60: the errors of the older stack levels are kept
    for stack in blackboard.stack.iter() {
        for a in stack.iter() {
            let (e, l) = print_assignment(parameter, handler, log_info, error, blackboard, a);
            error = e;
            log_info = l;
        }
        loggers::print_newline(log);
    }
    lfprintf!(log, "*selected_events*");
    loggers::print_newline(log);
    for (i, b) in blackboard.selected_events.borrow().as_slice().iter().enumerate() {
        if let Some(b) = b {
            lfprintf!(log, "  Event:%i (%s)", i as i64, if *b { "KEPT" } else { "REMOVED" });
            loggers::print_newline(log);
        }
    }
    lfprintf!(log, "*unsolved_events*");
    loggers::print_newline(log);
    lfprintf!(log, " %i", blackboard.n_unresolved_events);
    loggers::print_newline(log);
    lfprintf!(log, "*weight of predicate_id*");
    loggers::print_newline(log);
    for (a, b) in blackboard.weigth_of_predicate_id.borrow().as_slice().iter().enumerate() {
        lfprintf!(log, " %i:%i", a as i64, *b);
        loggers::print_newline(log);
    }
    lfprintf!(log, "*weight of predicate_id_by_level*");
    blackboard.weigth_of_predicate_id_by_level.iter(&mut |l, arr| {
        lfprintf!(log, " Level:%s", priority::string_of_level(*l));
        loggers::print_newline(log);
        for (a, b) in arr.borrow().as_slice().iter().enumerate() {
            lfprintf!(log, " %i:%i", a as i64, *b);
            loggers::print_newline(log);
        }
    });
    lfprintf!(log, "**");
    loggers::print_newline(log);
    (error, log_info, ())
}

// ---------------------------------------------------------------------------
// import
// ---------------------------------------------------------------------------

fn add_event(eid: StepId, (pid, seid): (PredicateId, StepShortId), array: &mut DynArray<PList<EventCaseAddress>>) {
    let event_case_address = build_event_case_address(pid, seid);
    let old = aget(array, pb::int_of_step_id(eid)).clone();
    aset(array, pb::int_of_step_id(eid), old.cons(event_case_address));
}

/// the inner `import parameter handler log_info error pre_blackboard`
pub fn import_preblackboard(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    pre_blackboard: PreBlackboard,
) -> (Errors, LogInfo, Blackboard) {
    let (error, log_info, n_predicates) = pb::n_predicates(parameter, handler, log_info, error, &pre_blackboard);
    let (error, log_info, n_events) = pb::n_events(parameter, handler, log_info, error, &pre_blackboard);
    let n = |x: i64| usize::try_from(x).unwrap_or(0);
    let mut event_case_list: DynArray<PList<EventCaseAddress>> = DynArray::make(n(n_events), PList::new());
    let mut n_seid = DynArray::make(n(n_predicates), 0i64);
    let mut blackboard: DynArray<Column> =
        DynArray::make(n(n_predicates), Rc::new(RefCell::new(DynArray::make(1, DUMMY_CASE_INFO))));
    let weigth_of_predicate_id_by_level = {
        let mut map: LevelMap<Counters> = Map::empty();
        let mut level_opt = Some(priority::LOWEST);
        while let Some(level) = level_opt {
            map = map.add(level, Rc::new(RefCell::new(DynArray::make(0, 0))));
            level_opt = priority::higher(level);
        }
        map
    };
    let inc_depth = |level: Level, p_id: PredicateId| {
        if let Some(a) = weigth_of_predicate_id_by_level.find_option(&level) {
            let mut a = a.borrow_mut();
            let old = *aget(&a, p_id);
            aset(&mut a, p_id, old + 1);
        }
    };
    let mut weigth_of_predicate_id = DynArray::make(0, 0i64);
    let mut last_linked_event_of_predicate_id = DynArray::make(n(n_predicates), pb::ZERO_STEP_SHORT_ID);
    let (error, log_info) = {
        let mut log_info = log_info;
        let mut error = error;
        let mut p_id = n_predicates - 1;
        while p_id >= 0 {
            let (e, l, size) = pb::n_events_per_predicate(parameter, handler, log_info, error, &pre_blackboard, p_id);
            let size = size + 1;
            aset(&mut last_linked_event_of_predicate_id, p_id, pb::step_short_id_of_int(size - 1));
            aset(&mut weigth_of_predicate_id, p_id, size - 2);
            aset(&mut n_seid, p_id, size);
            let (e, l, list) = pb::event_list_of_predicate(parameter, handler, l, e, &pre_blackboard, p_id);
            error = e;
            let array: Column = Rc::new(RefCell::new(DynArray::make(n(size), DUMMY_CASE_INFO)));
            aset(&mut blackboard, p_id, array.clone());
            let mut log_info2 = l;
            let mut seid = pb::step_short_id_of_int(size - 2);
            for triple in list {
                let info = init_info(seid, size - 1, triple);
                let eid = triple.0;
                let (_, l, level) =
                    pb::get_level_of_event(parameter, handler, log_info2, error.clone(), &pre_blackboard, eid);
                log_info2 = l;
                inc_depth(level, p_id);
                add_event(eid, (p_id, seid), &mut event_case_list);
                aset(&mut array.borrow_mut(), pb::int_of_step_short_id(seid), info);
                seid = pb::dec_step_short_id(seid);
            }
            let info = CaseInfo {
                dynamic: CaseInfoDynamic {
                    pointer_previous: pb::ZERO_STEP_SHORT_ID,
                    pointer_next: pb::inc_step_short_id(pb::ZERO_STEP_SHORT_ID),
                    state_after: pb::UNDEFINED,
                    selected: Some(true),
                },
                static_: CaseInfoStatic {
                    row_short_id: pb::ZERO_STEP_SHORT_ID,
                    event_id: pb::DUMMY_STEP_ID,
                    test: pb::UNKNOWN,
                    action: pb::UNKNOWN,
                },
            };
            aset(&mut array.borrow_mut(), 0, info);
            let pred_size = pb::dec_step_short_id(pb::step_short_id_of_int(size));
            let info = CaseInfo {
                dynamic: CaseInfoDynamic {
                    pointer_previous: pred_size,
                    pointer_next: pred_size,
                    state_after: pb::UNKNOWN,
                    selected: Some(true),
                },
                static_: CaseInfoStatic {
                    row_short_id: pred_size,
                    event_id: pb::DUMMY_STEP_ID,
                    test: pb::UNKNOWN,
                    action: pb::UNKNOWN,
                },
            };
            aset(&mut array.borrow_mut(), size - 1, info);
            log_info = log_info2;
            p_id -= 1;
        }
        (error, log_info)
    };
    let (error, log_info, forced_events) = pb::mandatory_events(parameter, handler, log_info, error, &pre_blackboard);
    let (error, log_info, unsolved_by_level) = {
        let (mut error, mut log_info) = (error, log_info);
        let mut map: LevelMap<i64> = Map::empty();
        // UB-59: the events 0 .. n_events - 1 (OCaml counted 1 .. n_events)
        for k in (0..n_events).rev() {
            let (e, l, level) =
                pb::get_level_of_event(parameter, handler, log_info, error, &pre_blackboard, pb::step_id_of_int(k));
            error = e;
            log_info = l;
            map = map.add(level, map.find_default(0, &level) + 1);
        }
        (error, log_info, map)
    };
    let (error, log_info, fictitious_obs) =
        pb::get_fictitious_observable(parameter, handler, log_info, error, &pre_blackboard);
    let PreBlackboard { pre_event, pre_side_effect_of_event, pre_column_map_inv, pre_level_of_event, .. } =
        pre_blackboard;
    let b = Blackboard {
        event: Rc::new(pre_event),
        side_effect_of_event: Rc::new(pre_side_effect_of_event),
        pre_column_map_inv: Rc::new(pre_column_map_inv),
        level_of_event: Rc::new(pre_level_of_event),
        forced_events: Rc::new(forced_events),
        n_eid: n_events,
        n_seid: Rc::new(n_seid),
        event_case_list: Rc::new(event_case_list),
        last_linked_event_of_predicate_id: Rc::new(last_linked_event_of_predicate_id),
        n_predicate_id: n_predicates,
        current_stack: PList::new(),
        stack: PList::new(),
        blackboard: Rc::new(blackboard),
        selected_events: Rc::new(RefCell::new(DynArray::make(n(n_events), None))),
        weigth_of_predicate_id: Rc::new(RefCell::new(weigth_of_predicate_id)),
        weigth_of_predicate_id_by_level,
        used_predicate_id: Rc::new(DynArray::make(n(n_predicates), true)),
        n_unresolved_events: n_events,
        n_unresolved_events_by_level: unsolved_by_level,
        fictitious_observable: fictitious_obs,
    };
    (error, log_info, b)
}

/// `exist_case parameter handler log_info error blackboard case_address`
pub fn exist_case(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    case_address: &EventCaseAddress,
) -> (Errors, LogInfo, Option<bool>) {
    let (error, log_info, info) = get_case(parameter, handler, log_info, error, case_address, blackboard);
    (error, log_info, info.dynamic.selected)
}

fn set_case(case_address: &EventCaseAddress, case_value: CaseInfo, blackboard: &Blackboard) {
    let column = aget(&blackboard.blackboard, case_address.column_predicate_id);
    aset(&mut column.borrow_mut(), pb::int_of_step_short_id(case_address.row_short_event_id), case_value);
}

fn update_case(blackboard: &Blackboard, case_address: &EventCaseAddress, f: impl FnOnce(&mut CaseInfoDynamic)) {
    let mut old = get_case_raw(blackboard, case_address);
    f(&mut old.dynamic);
    set_case(case_address, old, blackboard)
}

/// `set parameter handler log_info error case_address case_value blackboard`
pub fn set(
    parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    case_address: &CaseAddress,
    case_value: &CaseValue,
    blackboard: Blackboard,
) -> (Errors, LogInfo, Blackboard) {
    let msg = "Incompatible address and value in function set";
    match (*case_address, *case_value) {
        (CaseAddress::NUnresolvedEventsInColumnAtLevel(int, level), v) => match v {
            CaseValue::Counter(int2) => match blackboard.weigth_of_predicate_id_by_level.find_option(&level) {
                Some(a) => {
                    aset(&mut a.borrow_mut(), int, int2);
                    (error, log_info, blackboard)
                }
                None => warn(parameter, log_info, error, 1071, msg, incompatible(), blackboard),
            },
            CaseValue::Pointer(_) | CaseValue::State(_) | CaseValue::Boolean(_) => {
                warn(parameter, log_info, error, 1076, msg, incompatible(), blackboard)
            }
        },
        (CaseAddress::NUnresolvedEventsInColumn(int), v) => match v {
            CaseValue::Counter(int2) => {
                aset(&mut blackboard.weigth_of_predicate_id.borrow_mut(), int, int2);
                (error, log_info, blackboard)
            }
            _ => warn(parameter, log_info, error, 1086, msg, incompatible(), blackboard),
        },
        (CaseAddress::PointerToNext(ca), v) => match v {
            CaseValue::Pointer(int2) => {
                update_case(&blackboard, &ca, |d| d.pointer_next = int2);
                (error, log_info, blackboard)
            }
            _ => warn(parameter, log_info, error, 1105, msg, incompatible(), blackboard),
        },
        (CaseAddress::ValueAfter(ca), v) => match v {
            CaseValue::State(state) => {
                update_case(&blackboard, &ca, |d| d.state_after = state);
                (error, log_info, blackboard)
            }
            _ => warn(parameter, log_info, error, 1124, "set should not be called with value_after", incompatible(), blackboard),
        },
        (CaseAddress::ValueBefore(_), _) => {
            warn(parameter, log_info, error, 1129, "set should not be called with value_before", incompatible(), blackboard)
        }
        (CaseAddress::PointerToPrevious(ca), v) => match v {
            CaseValue::Pointer(int2) => {
                update_case(&blackboard, &ca, |d| d.pointer_previous = int2);
                (error, log_info, blackboard)
            }
            _ => warn(
                parameter,
                log_info,
                error,
                1148,
                "set, line 896, Incompatible address and value in function set",
                incompatible(),
                blackboard,
            ),
        },
        (CaseAddress::NUnresolvedEvents, v) => match v {
            CaseValue::Counter(int) => (error, log_info, Blackboard { n_unresolved_events: int, ..blackboard }),
            _ => warn(
                parameter,
                log_info,
                error,
                1158,
                "set, line 905, Incompatible address and value in function set",
                incompatible(),
                blackboard,
            ),
        },
        (CaseAddress::NUnresolvedEventsAtLevel(level), v) => match v {
            CaseValue::Counter(int) => {
                let m = blackboard.n_unresolved_events_by_level.add(level, int);
                (error, log_info, Blackboard { n_unresolved_events_by_level: m, ..blackboard })
            }
            _ => warn(parameter, log_info, error, 1175, msg, incompatible(), blackboard),
        },
        (CaseAddress::KeepEvent(step_id), v) => match v {
            CaseValue::Boolean(b) => {
                aset(&mut blackboard.selected_events.borrow_mut(), pb::int_of_step_id(step_id), b);
                (error, log_info, blackboard)
            }
            _ => warn(parameter, log_info, error, 1187, msg, incompatible(), blackboard),
        },
        (CaseAddress::Exist(ca), v) => match v {
            CaseValue::Boolean(b) => {
                update_case(&blackboard, &ca, |d| d.selected = b);
                (error, log_info, blackboard)
            }
            _ => warn(parameter, log_info, error, 1206, msg, incompatible(), blackboard),
        },
    }
}

/// `is_selected_event parameter handler log_info error step_id blackboard`
pub fn is_selected_event(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    step_id: StepId,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, Option<bool>) {
    (error, log_info, *aget(&blackboard.selected_events.borrow(), pb::int_of_step_id(step_id)))
}

/// `get parameter handler log_info error case_address blackboard`
pub fn get(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    case_address: &CaseAddress,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, CaseValue) {
    match *case_address {
        CaseAddress::KeepEvent(step_id) => (
            error,
            log_info,
            CaseValue::Boolean(*aget(&blackboard.selected_events.borrow(), pb::int_of_step_id(step_id))),
        ),
        CaseAddress::NUnresolvedEventsInColumnAtLevel(int, level) => {
            let n = match blackboard.weigth_of_predicate_id_by_level.find_option(&level) {
                Some(a) => *aget(&a.borrow(), int),
                None => 0,
            };
            (error, log_info, CaseValue::Counter(n))
        }
        CaseAddress::NUnresolvedEventsInColumn(int) => {
            (error, log_info, CaseValue::Counter(*aget(&blackboard.weigth_of_predicate_id.borrow(), int)))
        }
        CaseAddress::Exist(ca) => {
            let (error, log_info, case) = get_case(parameter, handler, log_info, error, &ca, blackboard);
            (error, log_info, CaseValue::Boolean(case.dynamic.selected))
        }
        CaseAddress::PointerToNext(ca) => {
            let (error, log_info, case) = get_case(parameter, handler, log_info, error, &ca, blackboard);
            (error, log_info, CaseValue::Pointer(case.dynamic.pointer_next))
        }
        CaseAddress::ValueAfter(ca) => {
            let (error, log_info, case) = get_case(parameter, handler, log_info, error, &ca, blackboard);
            (error, log_info, CaseValue::State(case.dynamic.state_after))
        }
        CaseAddress::ValueBefore(ca) => {
            let (error, log_info, case) = get_case(parameter, handler, log_info, error, &ca, blackboard);
            let pointer = case.dynamic.pointer_previous;
            if is_null_pointer(pointer) {
                warn(
                    parameter,
                    log_info,
                    error,
                    1256,
                    "Value before an unexisting element requested",
                    Exn::Failure("Value before an unexisting element requested".into()),
                    CaseValue::State(pb::UNDEFINED),
                )
            } else {
                get(
                    parameter,
                    handler,
                    log_info,
                    error,
                    &CaseAddress::ValueAfter(EventCaseAddress { row_short_event_id: pointer, ..ca }),
                    blackboard,
                )
            }
        }
        CaseAddress::PointerToPrevious(ca) => {
            let (error, log_info, case) = get_case(parameter, handler, log_info, error, &ca, blackboard);
            (error, log_info, CaseValue::Pointer(case.dynamic.pointer_previous))
        }
        CaseAddress::NUnresolvedEvents => (error, log_info, CaseValue::Counter(blackboard.n_unresolved_events)),
        CaseAddress::NUnresolvedEventsAtLevel(lvl) => {
            (error, log_info, CaseValue::Counter(blackboard.n_unresolved_events_by_level.find_default(0, &lvl)))
        }
    }
}

/// `Color.color` (the colors used here) and `Color.triple_of_color`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Color {
    Red,
    Grey,
    Lightblue,
    Black,
}

fn triple_of_color(c: Color) -> (i64, i64, i64) {
    match c {
        Color::Red => (255, 0, 0),
        Color::Grey => (128, 128, 128),
        Color::Lightblue => (0, 0, 128),
        Color::Black => (0, 0, 0),
    }
}

/// `export_blackboard_to_xls parameter handler log_info error prefix int
/// int2 blackboard` (writes `prefix_int_int2.sxw`; `Err` = the exceptions
/// of `Kappa_files.open_out` and of the step printer other than
/// `Not_found`)
#[allow(clippy::too_many_arguments)]
pub fn export_blackboard_to_xls(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    prefix: &str,
    int: i64,
    int2: i64,
    blackboard: &Blackboard,
) -> Result<(Errors, LogInfo, ()), Exn> {
    let file_name = format!("{prefix}_{int}_{int2}.sxw");
    let desc_chan = kappa_files::open_out(&file_name)?;
    let desc = loggers::open_logger_from_channel(Some(Encoding::Xls), &desc_chan);
    let parameter = cflow_handler::set_logger(parameter, desc.clone());
    let parameter = &parameter;
    let ncolumns_left = 3;
    let nrows_head = 2;
    let row_of_precondition = |eid: i64| nrows_head + 3 * eid;
    let row_of_postcondition = |eid: i64| 1 + row_of_precondition(eid);
    let column_of_pid = |pid: i64| pid + ncolumns_left;
    lfprintf!(&desc, "REM  *****  BASIC  *****");
    loggers::print_newline(&desc);
    let mut colors: DynArray<Option<Color>> = DynArray::make(usize::try_from(blackboard.n_eid).unwrap_or(0), None);
    let backcolor = |log: &Logger, color: Option<Color>| {
        if let Some(color) = color {
            let (r, g, b) = triple_of_color(color);
            lfprintf!(log, "C.CellBackColor = RGB(%i,%i,%i)", r, g, b);
            loggers::print_newline(log);
        }
    };
    let textcolor = |log: &Logger, color: Option<Color>| {
        if let Some(color) = color {
            let (r, g, b) = triple_of_color(color);
            lfprintf!(log, "C.CharColor = RGB(%i,%i,%i)", r, g, b);
            loggers::print_newline(log);
        }
    };
    let getcell = |log: &Logger, row: i64, col: i64| {
        lfprintf!(log, "C = S.getCellByPosition(%i,%i)", col, row);
        loggers::print_newline(log);
    };
    let overline_case = |log: &Logger, row: i64| {
        lfprintf!(log, "R=S.Rows(%i)", row);
        loggers::print_newline(log);
        lfprintf!(log, "R.TopBorder = withBord");
        loggers::print_newline(log);
    };
    let print_case = |log: &Logger, row: i64, col: i64, color_font: Option<Color>, color_back: Option<Color>, string: &str| {
        if !string.is_empty() {
            getcell(log, row, col);
            textcolor(log, color_font);
            backcolor(log, color_back);
            lfprintf!(log, "C.setFormula(\"%s\")", string);
            loggers::print_newline(log);
        }
    };
    let print_case_fun = |log: &Logger,
                          row: i64,
                          col: i64,
                          color_font: Option<Color>,
                          color_back: Option<Color>,
                          f: &mut dyn FnMut() -> Result<(), Exn>|
     -> Result<(), Exn> {
        getcell(log, row, col);
        textcolor(log, color_font);
        backcolor(log, color_back);
        lfprintf!(log, "C.setFormula(\"");
        f()?;
        lfprintf!(log, "\")");
        loggers::print_newline(log);
        Ok(())
    };
    lfprintf!(&desc, "Sub Main");
    loggers::print_newline(&desc);
    loggers::print_newline(&desc);
    let (r, g, b) = triple_of_color(Color::Black);
    lfprintf!(&desc, "Dim withBord As New com.sun.star.table.BorderLine");
    loggers::print_newline(&desc);
    lfprintf!(&desc, "With withBord withBord.Color = RGB(%i,%i,%i)", r, g, b);
    loggers::print_newline(&desc);
    lfprintf!(&desc, "withBord.OuterLineWidth = 60");
    loggers::print_newline(&desc);
    lfprintf!(&desc, "End With");
    loggers::print_newline(&desc);
    lfprintf!(&desc, "S = ThisComponent.Sheets(0)");
    loggers::print_newline(&desc);
    let forced = forced_events(blackboard);
    if forced.len() == 1 {
        for &eid in &forced[0].0 {
            aset(&mut colors, pb::int_of_step_id(eid), Some(Color::Red));
        }
    }
    for (pid, p_info) in blackboard.pre_column_map_inv.as_slice().iter().enumerate() {
        print_case_fun(&desc, 0, column_of_pid(pid as i64), None, None, &mut || {
            pb::print_predicate_info(&desc, p_info);
            Ok(())
        })?;
    }
    let (mut error, mut log_info) = (error, log_info);
    let mut stack: Vec<i64> = Vec::new(); // OCaml list order
    let mut eid: i64 = 0;
    while eid < blackboard.n_eid {
        let (e, l, list) = case_list_of_eid(parameter, handler, log_info, error, blackboard, pb::step_id_of_int(eid));
        error = e;
        log_info = l;
        let row_precondition = row_of_precondition(eid);
        let row_postcondition = row_of_postcondition(eid);
        let (color, maybekept) = match *aget(&blackboard.selected_events.borrow(), eid) {
            None => (*aget(&colors, eid), true),
            Some(true) => (Some(Color::Red), true),
            Some(false) => (Some(Color::Grey), false),
        };
        let print_test = |t: &EventCaseAddress| {
            let case = get_case_raw(blackboard, t);
            pb::string_of_predicate_value(case.static_.test)
        };
        let print_action = |t: &EventCaseAddress| {
            let case = get_case_raw(blackboard, t);
            pb::string_of_predicate_value(case.static_.action)
        };
        let mut string_eid = || -> Result<(), Exn> {
            let step = aget(&blackboard.event, eid);
            let mut res: Result<(), KappaError> = Ok(());
            loggers::print_as_logger(&desc, &mut |f| {
                res = trace::print_step(f, true, Some(&handler.env), step);
            });
            match res {
                Ok(()) => Ok(()),
                Err(KappaError::NotFound) => {
                    lfprintf!(&desc, "Event:%i", eid);
                    Ok(())
                }
                Err(e) => Err(crate::exn_of_kappa_error(e)),
            }
        };
        print_case_fun(&desc, row_precondition, 1, None, color, &mut string_eid)?;
        print_case_fun(&desc, row_postcondition, 1, None, color, &mut string_eid)?;
        print_case(&desc, row_precondition, 2, None, color, "PRECONDITION");
        print_case(&desc, row_postcondition, 2, None, color, "POSTCONDITION");
        for t in list.iter() {
            overline_case(&desc, row_postcondition);
            print_case(&desc, row_precondition, column_of_pid(t.column_predicate_id), None, color, &print_test(t));
            print_case(&desc, row_postcondition, column_of_pid(t.column_predicate_id), None, color, &print_action(t));
            if maybekept {
                let (e, l, case_value) = get(parameter, handler, log_info, error, &value_before(t), blackboard);
                let value_before = string_of_value(&case_value);
                print_case(
                    &desc,
                    row_precondition - 1,
                    column_of_pid(t.column_predicate_id),
                    Some(Color::Lightblue),
                    None,
                    &value_before,
                );
                let (e, l, case_value) = get(parameter, handler, l, e, &value_after(t), blackboard);
                let value_after = string_of_value(&case_value);
                print_case(
                    &desc,
                    row_postcondition + 1,
                    column_of_pid(t.column_predicate_id),
                    Some(Color::Lightblue),
                    None,
                    &value_after,
                );
                error = e;
                log_info = l;
            }
        }
        let bool = {
            let cand = aget(&blackboard.event, eid);
            trace::step_is_rule(cand) || trace::step_is_pert(cand) || trace::step_is_obs(cand) || trace::step_is_init(cand)
        };
        if bool {
            for &row in stack.iter().rev() {
                print_case_fun(&desc, row, 0, None, color, &mut string_eid)?;
            }
            stack.clear();
        } else {
            stack.insert(0, row_postcondition);
            stack.insert(0, row_precondition);
        }
        eid += 1;
    }
    lfprintf!(&desc, "End Sub");
    loggers::print_newline(&desc);
    desc_chan.close_out();
    Ok((error, log_info, ()))
}

fn record_modif(case_address: &CaseAddress, case_value: &CaseValue, blackboard: Blackboard) -> Blackboard {
    let current_stack = blackboard.current_stack.cons((*case_address, *case_value));
    Blackboard { current_stack, ..blackboard }
}

#[allow(clippy::too_many_arguments)]
fn debug_refine(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    case_address: &CaseAddress,
    old: &CaseValue,
    case_value: &CaseValue,
    outcome: &str,
) -> (Errors, LogInfo) {
    if DEBUG_MODE {
        let log = cflow_handler::get_debugging_channel(parameter);
        lfprintf!(log, "@.***@.REFINE_VALUE@.Value before: ");
        let (error, log_info, ()) = print_case_address(parameter, handler, log_info, error, blackboard, case_address);
        print_case_value(parameter, old);
        lfprintf!(log, "@.New value: ");
        print_case_value(parameter, case_value);
        lfprintf!(log, outcome);
        (error, log_info)
    } else {
        (error, log_info)
    }
}

/// `refine parameter handler log_info error case_address case_value
/// blackboard`
pub fn refine(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    case_address: &CaseAddress,
    case_value: &CaseValue,
    blackboard: Blackboard,
) -> (Errors, LogInfo, (Blackboard, AssignResult)) {
    let (error, log_info, old) = get(parameter, handler, log_info, error, case_address, &blackboard);
    if *case_value == old {
        let (error, log_info) =
            debug_refine(parameter, handler, log_info, error, &blackboard, case_address, &old, case_value, "@.IGNORED***@.");
        return (error, log_info, (blackboard, AssignResult::Ignore));
    }
    let (error, log_info, bool) = strictly_more_refined(parameter, handler, log_info, error, &old, case_value);
    if bool {
        let (error, log_info) =
            debug_refine(parameter, handler, log_info, error, &blackboard, case_address, &old, case_value, "@.IGNORED***@.");
        return (error, log_info, (blackboard, AssignResult::Ignore));
    }
    let (error, log_info, bool) = strictly_more_refined(parameter, handler, log_info, error, case_value, &old);
    if bool {
        let (error, log_info, blackboard) = set(parameter, handler, log_info, error, case_address, case_value, blackboard);
        let blackboard = record_modif(case_address, &old, blackboard);
        let (error, log_info) =
            debug_refine(parameter, handler, log_info, error, &blackboard, case_address, &old, case_value, "@.SUCCESS***@.");
        (error, log_info, (blackboard, AssignResult::Success))
    } else {
        let (error, log_info) =
            debug_refine(parameter, handler, log_info, error, &blackboard, case_address, &old, case_value, "@.FAIL***@.");
        (error, log_info, (blackboard, AssignResult::Fail))
    }
}

/// `overwrite parameter handler log_info error case_address case_value
/// blackboard`
pub fn overwrite(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    case_address: &CaseAddress,
    case_value: &CaseValue,
    blackboard: Blackboard,
) -> (Errors, LogInfo, Blackboard) {
    let (error, log_info, old) = get(parameter, handler, log_info, error, case_address, &blackboard);
    if *case_value == old {
        (error, log_info, blackboard)
    } else {
        let (error, log_info, blackboard) = set(parameter, handler, log_info, error, case_address, case_value, blackboard);
        let blackboard = record_modif(case_address, &old, blackboard);
        (error, log_info, blackboard)
    }
}

/// `dec parameter handler log_info error case_address blackboard`
pub fn dec(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    case_address: &CaseAddress,
    blackboard: Blackboard,
) -> (Errors, LogInfo, Blackboard) {
    let (error, log_info, old) = get(parameter, handler, log_info, error, case_address, &blackboard);
    match old {
        CaseValue::Counter(k) => {
            if k == 0 {
                (error, log_info, blackboard)
            } else {
                let (error, log_info, blackboard) =
                    set(parameter, handler, log_info, error, case_address, &CaseValue::Counter(k - 1), blackboard);
                let blackboard = record_modif(case_address, &old, blackboard);
                (error, log_info, blackboard)
            }
        }
        CaseValue::Pointer(_) | CaseValue::Boolean(_) | CaseValue::State(_) => warn(
            parameter,
            log_info,
            error,
            1695,
            "Wrong type of case value",
            Exn::Failure("Wrong type of case value".into()),
            blackboard,
        ),
    }
}

/// `branch parameter handler log_info error blackboard`
pub fn branch(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
) -> (Errors, LogInfo, Blackboard) {
    let (error, log_info) = if DEBUG_MODE {
        lfprintf!(cflow_handler::get_debugging_channel(parameter), "*******@. * BRANCH *@.*******@.");
        let (error, log_info, ()) = print_blackboard(parameter, handler, log_info, error, &blackboard);
        (error, log_info)
    } else {
        (error, log_info)
    };
    let log_info = sp::inc_branch(log_info);
    let stack = blackboard.stack.cons(blackboard.current_stack.clone());
    (error, log_info, Blackboard { stack, current_stack: PList::new(), ..blackboard })
}

/// `reset_last_branching parameter handler log_info error blackboard`
pub fn reset_last_branching(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
) -> (Errors, LogInfo, Blackboard) {
    let (error, log_info) = if DEBUG_MODE {
        lfprintf!(cflow_handler::get_debugging_channel(parameter), "*******@.* Cut *@.*******");
        let (error, log_info, ()) = print_blackboard(parameter, handler, log_info, error, &blackboard);
        (error, log_info)
    } else {
        (error, log_info)
    };
    let stack = blackboard.current_stack.clone();
    let (mut error, mut log_info, mut blackboard) = (error, log_info, blackboard);
    for (case_address, case_value) in stack.iter() {
        let (e, l, b) = set(parameter, handler, log_info, error, case_address, case_value, blackboard);
        error = e;
        log_info = l;
        blackboard = b;
    }
    let (error, log_info) = if DEBUG_MODE {
        lfprintf!(cflow_handler::get_debugging_channel(parameter), "*******@.* After_Cut *@.*******");
        let (error, log_info, ()) = print_blackboard(parameter, handler, log_info, error, &blackboard);
        (error, log_info)
    } else {
        (error, log_info)
    };
    let log_info = sp::inc_cut(log_info);
    match (blackboard.stack.head().cloned(), blackboard.stack.tail().cloned()) {
        (Some(t), Some(q)) => (error, log_info, Blackboard { current_stack: t, stack: q, ..blackboard }),
        _ => (error, log_info, Blackboard { current_stack: PList::new(), ..blackboard }),
    }
}

/// `reset_init parameter handler log_info error blackboard`
pub fn reset_init(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
) -> (Errors, LogInfo, Blackboard) {
    let (mut error, mut log_info, mut blackboard) = (error, log_info, blackboard);
    while !blackboard.current_stack.is_empty() {
        let (e, l, b) = reset_last_branching(parameter, handler, log_info, error, blackboard);
        error = e;
        log_info = l;
        blackboard = b;
    }
    let log_info = sp::reset_log(log_info);
    (error, log_info, blackboard)
}

/// `result`: the selected steps with their side effects
pub type BResult = Vec<(Step, SideEffect)>;

/// `is_maximal_solution`
pub fn is_maximal_solution(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, bool) {
    (error, log_info, blackboard.n_unresolved_events == 0)
}

/// `translate_blackboard`
pub fn translate_blackboard(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, BResult) {
    let array = blackboard.selected_events.borrow();
    let mut list = Vec::new();
    for (k, b) in array.as_slice().iter().enumerate() {
        if *b == Some(true) {
            let step = aget(&blackboard.event, k as i64).clone();
            let side = aget(&blackboard.side_effect_of_event, k as i64).clone();
            list.push((step, side));
        }
    }
    (error, log_info, list)
}

/// `print_stack parameter handler log_info error blackboard`
pub fn print_stack(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
) -> (Errors, LogInfo, ()) {
    let stack = &blackboard.current_stack;
    let log = cflow_handler::get_debugging_channel(parameter);
    lfprintf!(log, "Current_stack_level %i ", stack.len() as i64);
    let (mut error, mut log_info) = (error, log_info);
    for i in stack.to_vec().iter().rev() {
        let (e, l) = print_assignment(parameter, handler, log_info, error, blackboard, i);
        error = e;
        log_info = l;
        lfprintf!(log, "@.");
    }
    for x in blackboard.stack.to_vec().iter().rev() {
        lfprintf!(log, "Other level %i ", x.len() as i64);
        for i in x.to_vec().iter().rev() {
            let (e, l) = print_assignment(parameter, handler, log_info, error, blackboard, i);
            error = e;
            log_info = l;
        }
    }
    (error, log_info, ())
}

fn is_fictitious_obs(blackboard: &Blackboard, eid: StepId) -> bool {
    Some(eid) == blackboard.fictitious_observable
}

fn useless_predicate_id(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &Blackboard,
    list: &[StepId],
) -> (Errors, LogInfo, Vec<StepId>, i64) {
    let n_events = blackboard.n_eid;
    if parameter::DO_LOCAL_CUT {
        let mut event_array = DynArray::make(usize::try_from(n_events).unwrap_or(0), false);
        // kept_events and the work list, OCaml list order
        let mut kept_events: Vec<StepId> = Vec::new();
        for &i in list {
            aset(&mut event_array, pb::int_of_step_id(i), true);
            kept_events.insert(0, i);
        }
        let (mut error, mut log_info) = (error, log_info);
        // the work list as a stack (top = last element)
        let mut work: Vec<StepId> = list.iter().rev().copied().collect();
        while let Some(eid) = work.pop() {
            if is_fictitious_obs(blackboard, eid) {
                continue;
            }
            let cases = aget(&blackboard.event_case_list, pb::int_of_step_id(eid)).clone();
            for event_case_address in cases.iter() {
                let (e, l, case) = get_case(parameter, handler, log_info, error, event_case_address, blackboard);
                error = e;
                log_info = l;
                if pb::is_undefined(case.static_.test) {
                    continue;
                }
                let mut pointer = case.dynamic.pointer_previous;
                let eid = loop {
                    let prev = EventCaseAddress { row_short_event_id: pointer, ..*event_case_address };
                    let prev_case = get_case_raw(blackboard, &prev);
                    let prev_eid = prev_case.static_.event_id;
                    if is_null_pointer_step_id(prev_eid) {
                        break None;
                    } else if pb::is_unknown(prev_case.static_.action) {
                        pointer = prev_case.dynamic.pointer_previous;
                    } else {
                        break Some(prev_eid);
                    }
                };
                if let Some(prev_eid) = eid {
                    let bool = *aget(&event_array, pb::int_of_step_id(prev_eid));
                    if !bool {
                        aset(&mut event_array, pb::int_of_step_id(prev_eid), true);
                        work.push(prev_eid);
                        kept_events.insert(0, prev_eid);
                    }
                }
            }
        }
        let n = kept_events.len() as i64;
        kept_events.sort();
        (error, log_info, kept_events, n_events - n)
    } else {
        let events_to_keep = (0..n_events).map(pb::step_id_of_int).collect();
        (error, log_info, events_to_keep, 0)
    }
}

/// `cut parameter handler log_info error blackboard list`
pub fn cut(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: Blackboard,
    list: &[StepId],
) -> (Errors, LogInfo, (Blackboard, Vec<StepId>)) {
    let (error, log_info, cut_causal_flow, n_events_removed) =
        useless_predicate_id(parameter, handler, log_info, error, &blackboard, list);
    let log_info = sp::set_concurrent_event_detection_time(log_info);
    let log_info = sp::set_step_time(log_info);
    let log_info = sp::inc_k_cut_events(n_events_removed, log_info);
    (error, log_info, (blackboard, cut_causal_flow))
}

/// `import ?heuristic parameter handler log_info error list` (`Err`: the
/// exceptions escaping `add_step*`, and those of `export_blackboard_to_xls`
/// when the grid dumps are on)
pub fn import(
    heuristic: Option<&Priorities>,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    list: &[Step],
) -> Result<(Errors, LogInfo, Blackboard), Exn> {
    let (error, log_info, preblackboard) = pb::init(parameter, handler, log_info, error);
    let (error, log_info, (preblackboard, _step_id, string, to_xls)) = match parameter.current_compression_mode {
        None => warn(
            parameter,
            log_info,
            error,
            1958,
            "Compression mode has not been set up",
            Exn::Failure("Compression mode has not been set up.".into()),
            (preblackboard, pb::ZERO_STEP_ID, "None", false),
        ),
        Some(CurrentCompressionMode::Strong) => {
            let (mut error, mut log_info, mut acc) = (error, log_info, (preblackboard, pb::ZERO_STEP_ID));
            for refined_event in list {
                let (e, l, a) =
                    pb::add_step_up_to_iso(parameter, handler, log_info, error, refined_event, acc.0, acc.1)?;
                error = e;
                log_info = l;
                acc = a;
            }
            (
                error,
                log_info,
                (acc.0, acc.1, parameter::XLS_STRONG_FILE_NAME, parameter::DUMP_GRID_BEFORE_STRONG_COMPRESSION),
            )
        }
        Some(CurrentCompressionMode::Weak) | Some(CurrentCompressionMode::Causal) => {
            let (mut error, mut log_info, mut acc) = (error, log_info, (preblackboard, pb::ZERO_STEP_ID));
            for refined_event in list {
                let (e, l, a) = pb::add_step(parameter, handler, log_info, error, refined_event, acc.0, acc.1)?;
                error = e;
                log_info = l;
                acc = a;
            }
            (error, log_info, (acc.0, acc.1, parameter::XLS_WEAK_FILE_NAME, parameter::DUMP_GRID_BEFORE_WEAK_COMPRESSION))
        }
    };
    let (error, log_info, preblackboard) = pb::finalize(heuristic, parameter, handler, log_info, error, preblackboard);
    let (error, log_info, blackboard) = import_preblackboard(parameter, handler, log_info, error, preblackboard);
    priority::set_n_story(priority::n_story() + 1);
    priority::set_n_branch(1);
    let (error, log_info, ()) = if to_xls {
        export_blackboard_to_xls(parameter, handler, log_info, error, string, priority::n_story(), 0, &blackboard)?
    } else {
        (error, log_info, ())
    };
    Ok((error, log_info, blackboard))
}
