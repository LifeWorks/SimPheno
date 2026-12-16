//! Port of core/cflow/blackboard_generation.ml (module `Preblackboard`, the
//! `PB` of `S.PH.B.PB`): the blackboard during its construction (one wire
//! per predicate, the events listed on each wire), the information lattice
//! of the predicate values and the generation of the wires from a trace
//! (`add_step` for weak compression, `add_step_up_to_iso` = `add_step_strong`
//! for strong compression, with substitution events and mutexes).
//!
//! Faithfulness points:
//! - Every `A.t` (`Mods.DynArray`) is a [`DynArray`]: reads past the end
//!   give the default, writes grow the array to `max (n+1) (2n)`; the
//!   printers iterate over the whole capacity (default slots included).
//!   The arrays of a pre-blackboard are mutated in place and every record
//!   copy shares them; since OCaml always threads the newest record, the
//!   Rust functions take `&mut PreBlackboard` (or the value) instead.
//!   Negative indices (unchecked `Array.unsafe_get` in OCaml, never used)
//!   read the default and writes to them are ignored.
//! - The OCaml lists that are consed (`pre_steps_by_column` wires,
//!   `pre_fictitious_list`, `pre_observable_list`, the local lists of
//!   `add_step*`) are kept as `Vec`s in *push* order, i.e. reversed with
//!   respect to the OCaml list; the accessors give them back in OCaml order.
//!   The agent histories are shared cons lists ([`PList`]).
//! - `predicate_info`/`predicate_value` are ordered as OCaml's polymorphic
//!   `compare` orders them (constant constructors first, then the others,
//!   each in declaration order): this is the order of `PredicateMap` and of
//!   the value caches.
//! - `PredicateidMap.monadic_fold2` = a merge in increasing key order.
//! - `add_step_strong` reproduces the upstream code exactly, including:
//!   the event of the created agents does not record its step, and resets
//!   `pre_fictitious_list` to its own mutexes and `pre_nsteps` to the id of
//!   its opening event; `step_id` (used in the mutex labels) is rebound to
//!   that id + 1 afterwards; every substitution event restarts from the
//!   fictitious list computed before the created agents and conses its own
//!   side-effect mutexes twice; `raise Not_found` when a link has no mutex
//!   (cannot happen).
//! - `finalize` only computes the levels when there are fictitious wires
//!   (otherwise every level is the default `Highest`); the levels of the
//!   default slots of `pre_event` (dummy steps) are computed too.

use crate::cache::Cache;
use crate::cflow_handler::{self, Handler, Parameter};
use crate::kappa_instantiation::{self as k, AgentId, AgentIdSet, SideEffect};
use crate::priority::{self, Level, Priorities};
use crate::story_json::CurrentCompressionMode;
use kappa_ds::dyn_array::DynArray;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters;
use kappa_params::story_profiling::{self as sp, LogInfo};
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::{Action, BindingState, Site, Test};
use kappa_trace::{self as trace, SimulationInfo, Step};

/// `debug_mode`
pub const DEBUG_MODE: bool = false;

const FILE: &str = "core/cflow/blackboard_generation.ml";

fn warn<T>(
    parameter: &Parameter,
    log_info: LogInfo,
    error: Errors,
    line: i64,
    message: &str,
    exn: Exn,
    default: T,
) -> (Errors, LogInfo, T) {
    let (error, x) =
        exception::warn(cflow_handler::get_kasa_parameters(parameter), error, (FILE, line), message, exn, default);
    (error, log_info, x)
}

// ---------------------------------------------------------------------------
// DynArray helpers with OCaml (int) indices
// ---------------------------------------------------------------------------

pub(crate) fn ix(i: i64) -> usize {
    usize::try_from(i).unwrap_or(usize::MAX)
}

/// `A.get a i`
pub(crate) fn aget<T: Clone>(a: &DynArray<T>, i: i64) -> &T {
    a.get(ix(i))
}

/// `A.set a i v`
pub(crate) fn aset<T: Clone>(a: &mut DynArray<T>, i: i64, v: T) {
    if let Ok(i) = usize::try_from(i) {
        a.set(i, v)
    }
}

/// `A.set a i (f (A.get a i))`, in place
pub(crate) fn amodify<T: Clone>(a: &mut DynArray<T>, i: i64, f: impl FnOnce(&mut T)) {
    if let Ok(i) = usize::try_from(i) {
        if i >= a.length() {
            let d = a.get(i).clone();
            a.set(i, d)
        }
        if let Some(x) = a.get_mut(i) {
            f(x)
        }
    }
}

// ---------------------------------------------------------------------------
// ids
// ---------------------------------------------------------------------------

/// `step_id`: global id of an event
pub type StepId = i64;
/// `step_short_id`: position of an event on a wire
pub type StepShortId = i64;
/// `predicate_id`: wire identifiers
pub type PredicateId = i64;

pub const ZERO_STEP_ID: StepId = 0;
pub const DUMMY_STEP_ID: StepId = -1;
pub fn int_of_step_id(i: StepId) -> i64 {
    i
}
pub fn step_id_of_int(i: i64) -> StepId {
    i
}
pub fn dec_step_id(i: StepId) -> StepId {
    i - 1
}
pub fn inc_step_id(i: StepId) -> StepId {
    i + 1
}
pub const ZERO_STEP_SHORT_ID: StepShortId = 0;
pub const DUMMY_STEP_SHORT_ID: StepShortId = -1;
pub fn int_of_step_short_id(i: StepShortId) -> i64 {
    i
}
pub fn step_short_id_of_int(i: i64) -> StepShortId {
    i
}
pub fn inc_step_short_id(i: StepShortId) -> StepShortId {
    i + 1
}
pub fn dec_step_short_id(i: StepShortId) -> StepShortId {
    i - 1
}

// ---------------------------------------------------------------------------
// types
// ---------------------------------------------------------------------------

/// `rule_type`: kind of events
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleType {
    Subs,
    Dummy,
    Init,
    Observable,
    Rule,
    SideEffectOf(StepId, Vec<(AgentId, usize)>),
}

/// `mutex`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mutex {
    LockSideEffect(StepId, AgentId, AgentId, usize),
    LockAgent(StepId, AgentId),
    LockRectangular(StepId, AgentId),
    LockLinks(StepId, (AgentId, AgentId)),
}

/// `predicate_info`: wire labels (variant order = OCaml `compare` order)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PredicateInfo {
    /// to handle with ambiguous site effects
    Fictitious,
    Here(AgentId),
    BoundSite(AgentId, usize),
    InternalState(AgentId, usize),
    Pointer(StepId, AgentId),
    Mutex(Mutex),
    Link(StepId, AgentId, AgentId),
}

/// `predicate_value` (variant order = OCaml `compare` order: the constant
/// constructors, then the others)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PredicateValue {
    /// the wire does exist, but we do not know what the value is
    Defined,
    /// the wire does not exist yet
    Undefined,
    /// for agent presence
    Present,
    /// for binding sites
    Free,
    /// for binding sites (partial information)
    Bound,
    /// for agent presence, internal states, binding states (partial information)
    Unknown,
    Counter(i64),
    PointerToAgent(usize),
    InternalStateIs(usize),
    /// for binding sites (complete information): wire, agent id, agent name, site
    BoundTo(PredicateId, AgentId, usize, usize),
    /// for binding sites (partial information)
    BoundToType(usize, usize),
}

use PredicateValue as PV;

/// `C` = `Cache.Cache (predicate_value)`
pub type C = Cache<PredicateValue>;

/// `PredicateMap` (`SetMap.Make (predicate_info)`)
pub type PredicateMap<V> = Map<PredicateInfo, V>;
/// `PredicateidSet` (`Mods.IntSet`)
pub type PredicateidSet = Set<PredicateId>;
/// `PredicateidMap` (`Mods.IntMap`)
pub type PredicateidMap<V> = Map<PredicateId, V>;

/// `(step_id * step_short_id * predicate_value * predicate_value)`: an event
/// on a wire (event id, position, test, action)
pub type WireEvent = (StepId, StepShortId, PredicateValue, PredicateValue);

/// `(step_id list * unit Trace.Simulation_info.t option)`: an observable
/// hit (the events to keep, OCaml list order)
pub type Observable = (Vec<StepId>, Option<SimulationInfo<()>>);

/// `weakening p`
pub fn weakening(p: PredicateValue) -> Vec<PredicateValue> {
    match p {
        PV::PointerToAgent(_) | PV::Counter(_) | PV::InternalStateIs(_) | PV::Present | PV::Free | PV::Bound => {
            vec![p, PV::Defined]
        }
        PV::BoundTo(_, _, ag, site) => vec![p, PV::BoundToType(ag, site), PV::Bound, PV::Defined],
        PV::BoundToType(..) => vec![p, PV::Bound, PV::Defined],
        PV::Defined | PV::Undefined => vec![p],
        PV::Unknown => vec![],
    }
}

pub const DEFINED: PredicateValue = PV::Defined;
pub const UNDEFINED: PredicateValue = PV::Undefined;
pub const UNKNOWN: PredicateValue = PV::Unknown;

/// `defined`
pub fn defined() -> PredicateValue {
    PV::Defined
}
/// `undefined`
pub fn undefined() -> PredicateValue {
    PV::Undefined
}
/// `unknown`
pub fn unknown() -> PredicateValue {
    PV::Unknown
}
/// `is_unknown`
pub fn is_unknown(x: PredicateValue) -> bool {
    x == PV::Unknown
}
/// `is_undefined`
pub fn is_undefined(x: PredicateValue) -> bool {
    x == PV::Undefined
}

/// `pre_blackboard`: the blackboard during its construction
#[derive(Debug, Clone)]
pub struct PreBlackboard {
    /// list of wires for mutual exclusions, the state must be undefined at
    /// the end of the trace (push order: reversed OCaml list)
    pub pre_fictitious_list: Vec<PredicateId>,
    /// maps each wire to the number of its events + 1 and the list of its
    /// events (push order: chronological, i.e. reversed OCaml list)
    pub pre_steps_by_column: DynArray<(StepShortId, Vec<WireEvent>)>,
    /// maps each event id to the kind of event
    pub pre_kind_of_event: DynArray<RuleType>,
    /// maps each event to the step
    pub pre_event: DynArray<Step>,
    /// id of the last event
    pub pre_nsteps: StepId,
    /// id of the last wire
    pub pre_ncolumn: PredicateId,
    /// maps each wire label to its wire id
    pub pre_column_map: PredicateMap<PredicateId>,
    /// maps each wire id to its wire label
    pub pre_column_map_inv: DynArray<PredicateInfo>,
    /// maps each wire id for the presence of an agent to the set of wires
    /// for its attributes
    pub predicate_id_list_related_to_predicate_id: DynArray<PredicateidSet>,
    /// maps each wire to the set of its previous states
    pub history_of_predicate_values_to_predicate_id: DynArray<C>,
    pub history_of_agent_ids_of_type: DynArray<PList<AgentId>>,
    /// push order (reversed OCaml list)
    pub pre_observable_list: Vec<Observable>,
    pub pre_side_effect_of_event: DynArray<SideEffect>,
    /// id of the step that closes all the side-effect mutex
    pub pre_fictitious_observable: Option<StepId>,
    pub pre_level_of_event: DynArray<Level>,
}

/// `levels b`
pub fn levels(b: &PreBlackboard) -> &DynArray<Level> {
    &b.pre_level_of_event
}

/// `get_pre_column_map_inv x`
pub fn get_pre_column_map_inv(x: &PreBlackboard) -> &DynArray<PredicateInfo> {
    &x.pre_column_map_inv
}

/// `get_pre_event`
pub fn get_pre_event<'a>(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    x: &'a PreBlackboard,
) -> (Errors, LogInfo, &'a DynArray<Step>) {
    (error, log_info, &x.pre_event)
}

// ---------------------------------------------------------------------------
// pretty printing
// ---------------------------------------------------------------------------

/// `print_predicate_info log x`
pub fn print_predicate_info(log: &Logger, x: &PredicateInfo) {
    match *x {
        PredicateInfo::Here(i) => lfprintf!(log, "Agent_Here %i", i as i64),
        PredicateInfo::BoundSite(i, s) => lfprintf!(log, "Binding_state (%i,%i)", i as i64, s as i64),
        PredicateInfo::InternalState(i, s) => lfprintf!(log, "Internal_state (%i,%i)", i as i64, s as i64),
        PredicateInfo::Pointer(eid, id) => lfprintf!(log, "Pointer(eid:%i,ag_id:%i)", eid, id as i64),
        PredicateInfo::Link(eid, id1, id2) => lfprintf!(log, "Link(eid:%i,%i-%i)", eid, id1 as i64, id2 as i64),
        PredicateInfo::Mutex(Mutex::LockAgent(a, b)) => {
            lfprintf!(log, "Mutex (Step-id:%i,Agent_id:%i)", a, b as i64)
        }
        PredicateInfo::Mutex(Mutex::LockRectangular(a, b)) => {
            lfprintf!(log, "Mutex_inv (Step-id:%i,Agent_id:%i)", a, b as i64)
        }
        PredicateInfo::Mutex(Mutex::LockLinks(a, (b, c))) => {
            lfprintf!(log, "Mutex_links (Step-id:%i,%i-%i)", a, b as i64, c as i64)
        }
        PredicateInfo::Mutex(Mutex::LockSideEffect(a, b, c, d)) => {
            lfprintf!(log, "Mutex_side_effect (Step-id:%i,%i/%i.%i)", a, b as i64, c as i64, d as i64)
        }
        PredicateInfo::Fictitious => lfprintf!(log, "Fictitious"),
    }
}

fn print_known(log: &Logger, t: PredicateValue, x: &str) {
    match t {
        PV::Unknown => {}
        _ => lfprintf!(log, "%s", x),
    }
}

/// `string_of_predicate_value x`
pub fn string_of_predicate_value(x: PredicateValue) -> String {
    match x {
        PV::Counter(int) => format!("Counter {int}"),
        PV::Defined => "Defined".into(),
        PV::InternalStateIs(i) => i.to_string(),
        PV::Undefined => "Undefined".into(),
        PV::Present => "Present".into(),
        PV::Free => "Free".into(),
        PV::Bound => "Bound".into(),
        PV::BoundTo(id, agent_id, agent_name, site) => format!("Bound({id},{agent_id}({agent_name})@{site})"),
        PV::BoundToType(agent, site) => format!("Bound({agent}@{site})"),
        PV::PointerToAgent(agent_id) => format!("Pointer({agent_id})"),
        PV::Unknown => String::new(),
    }
}

/// `print_predicate_value log x`
pub fn print_predicate_value(log: &Logger, x: PredicateValue) {
    lfprintf!(log, "%s", string_of_predicate_value(x))
}

fn print_predicate_id(log: &Logger, blackboard: &PreBlackboard, i: i64) {
    let predicate_info = *aget(&blackboard.pre_column_map_inv, i);
    lfprintf!(log, "Predicate: %i ", i);
    print_predicate_info(log, &predicate_info);
    loggers::print_newline(log);
}

/// `print_preblackboard parameter handler log_info error blackboard`
pub fn print_preblackboard(
    parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
) -> (Errors, LogInfo, ()) {
    let log = cflow_handler::get_debugging_channel(parameter);
    lfprintf!(log, "**PREBLACKBOARD**");
    loggers::print_newline(log);
    lfprintf!(log, "*  agent types *");
    loggers::print_newline(log);
    for (name, l) in blackboard.history_of_agent_ids_of_type.as_slice().iter().enumerate() {
        lfprintf!(log, "Agent name: %i ", name as i64);
        loggers::print_newline(log);
        for x in l.iter() {
            lfprintf!(log, " id: %i ", *x as i64);
            loggers::print_newline(log);
        }
    }
    loggers::print_newline(log);
    lfprintf!(log, "* steps by column *");
    loggers::print_newline(log);
    for (id, (nevents, list)) in blackboard.pre_steps_by_column.as_slice().iter().enumerate() {
        print_predicate_id(log, blackboard, id as i64);
        lfprintf!(log, "nevents: %i ", *nevents);
        loggers::print_newline(log);
        for &(eid, seid, test, action) in list.iter() {
            lfprintf!(log, "Event id: %i ", eid);
            loggers::print_newline(log);
            lfprintf!(log, "Short id: %i ", seid);
            loggers::print_newline(log);
            print_known(log, test, "TEST:   ");
            print_predicate_value(log, test);
            loggers::print_newline(log);
            print_known(log, action, "ACTION: ");
            print_predicate_value(log, action);
            loggers::print_newline(log);
        }
        lfprintf!(log, "---");
        loggers::print_newline(log);
    }
    lfprintf!(log, "* Side effects *");
    loggers::print_newline(log);
    for (i, list) in blackboard.pre_side_effect_of_event.as_slice().iter().enumerate() {
        lfprintf!(log, "event %i:, ", i as i64);
        k::print_side_effect(log, list);
    }
    lfprintf!(log, "*Predicate_id related to the predicate *");
    loggers::print_newline(log);
    for (i, s) in blackboard.predicate_id_list_related_to_predicate_id.as_slice().iter().enumerate() {
        print_predicate_id(log, blackboard, i as i64);
        s.iter_in_order(&mut |s: &i64| {
            lfprintf!(log, "%i", *s);
            loggers::print_newline(log)
        });
        lfprintf!(log, "---");
        loggers::print_newline(log);
    }
    lfprintf!(log, "*Past values of a predicate*");
    loggers::print_newline(log);
    for (i, s) in blackboard.history_of_predicate_values_to_predicate_id.as_slice().iter().enumerate() {
        print_predicate_id(log, blackboard, i as i64);
        s.iter(|s| print_predicate_value(log, *s));
        lfprintf!(log, "---");
        loggers::print_newline(log);
    }
    lfprintf!(log, "*Observables*");
    for (l, _) in blackboard.pre_observable_list.iter().rev() {
        for x in l {
            lfprintf!(log, "%i,", *x);
        }
        loggers::print_newline(log);
    }
    lfprintf!(log, "**");
    loggers::print_newline(log);
    (error, log_info, ())
}

// ---------------------------------------------------------------------------
// information lattice
// ---------------------------------------------------------------------------

/// `strictly_more_refined x y`
pub fn strictly_more_refined(x: PredicateValue, y: PredicateValue) -> bool {
    match y {
        PV::Undefined
        | PV::PointerToAgent(_)
        | PV::Counter(_)
        | PV::InternalStateIs(_)
        | PV::Present
        | PV::Free
        | PV::BoundTo(..) => false,
        PV::BoundToType(ag, s) => matches!(x, PV::BoundTo(_, _, ag2, s2) if ag == ag2 && s == s2),
        PV::Bound => matches!(x, PV::BoundTo(..) | PV::BoundToType(..)),
        PV::Defined => !matches!(x, PV::Unknown | PV::Defined | PV::Undefined),
        PV::Unknown => !matches!(x, PV::Unknown),
    }
}

/// `more_refined x y`
pub fn more_refined(x: PredicateValue, y: PredicateValue) -> bool {
    x == y || strictly_more_refined(x, y)
}

/// `conj parameter handler log_info error x y`
pub fn conj(
    parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    x: PredicateValue,
    y: PredicateValue,
) -> (Errors, LogInfo, PredicateValue) {
    if more_refined(x, y) {
        (error, log_info, x)
    } else if strictly_more_refined(y, x) {
        (error, log_info, y)
    } else {
        warn(
            parameter,
            log_info,
            error,
            503,
            "conj,  Arguments have no greatest lower bound",
            Exn::Failure("Arguments have no greatest lower bound".into()),
            PV::Undefined,
        )
    }
}

/// `compatible x y`
pub fn compatible(x: PredicateValue, y: PredicateValue) -> bool {
    x == y || more_refined(x, y) || more_refined(y, x)
}

/// `disjunction parameter handler log_info error x y`
pub fn disjunction(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    x: PredicateValue,
    y: PredicateValue,
) -> (Errors, LogInfo, PredicateValue) {
    let r = if x == y {
        x
    } else {
        match (x, y) {
            (PV::Unknown, _) | (_, PV::Unknown) | (PV::Undefined, _) | (_, PV::Undefined) => PV::Unknown,
            (PV::Defined, _) | (_, PV::Defined) => PV::Defined,
            (PV::Counter(_), _)
            | (_, PV::Counter(_))
            | (PV::Free, _)
            | (_, PV::Free)
            | (PV::Present, _)
            | (_, PV::Present)
            | (PV::InternalStateIs(_), _)
            | (_, PV::InternalStateIs(_)) => PV::Defined,
            (PV::Bound, _) | (_, PV::Bound) => PV::Bound,
            (PV::BoundToType(a, b), PV::BoundTo(_, _, c, d))
            | (PV::BoundTo(_, _, a, b), PV::BoundTo(_, _, c, d))
            | (PV::BoundTo(_, _, a, b), PV::BoundToType(c, d))
                if a == c && b == d =>
            {
                PV::BoundToType(a, b)
            }
            _ => PV::Bound,
        }
    };
    (error, log_info, r)
}

// ---------------------------------------------------------------------------
// predicate id allocation
// ---------------------------------------------------------------------------

/// if a wire concerns an agent, which one it is
fn agent_id_of_predicate(x: &PredicateInfo) -> Option<AgentId> {
    match *x {
        PredicateInfo::Here(x) | PredicateInfo::BoundSite(x, _) | PredicateInfo::InternalState(x, _) => Some(x),
        PredicateInfo::Pointer(..) | PredicateInfo::Mutex(_) | PredicateInfo::Link(..) | PredicateInfo::Fictitious => None,
    }
}

type R<T> = Result<(Errors, LogInfo, T), Exn>;

fn bind(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &mut PreBlackboard,
    predicate_id: PredicateId,
    ag_id: AgentId,
) -> R<()> {
    let (error, log_info, sid) = allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::Here(ag_id))?;
    let old_set = aget(&blackboard.predicate_id_list_related_to_predicate_id, sid).clone();
    let new_set = old_set.add(predicate_id);
    aset(&mut blackboard.predicate_id_list_related_to_predicate_id, sid, new_set);
    Ok((error, log_info, ()))
}

fn allocate(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &mut PreBlackboard,
    predicate: PredicateInfo,
) -> R<PredicateId> {
    let ag_id = agent_id_of_predicate(&predicate);
    if let Some(sid) = blackboard.pre_column_map.find_option(&predicate) {
        return Ok((error, log_info, *sid));
    }
    let sid2 = blackboard.pre_ncolumn + 1;
    let map2 = blackboard.pre_column_map.add(predicate, sid2);
    aset(&mut blackboard.pre_column_map_inv, sid2, predicate);
    let c = C::create(parameter.cache_size)?;
    aset(&mut blackboard.history_of_predicate_values_to_predicate_id, sid2, c);
    blackboard.pre_ncolumn = sid2;
    blackboard.pre_column_map = map2;
    let (error, log_info) = match ag_id {
        None => (error, log_info),
        Some(ag_id) => {
            let (e, l, ()) = bind(parameter, handler, log_info, error, blackboard, sid2, ag_id)?;
            (e, l)
        }
    };
    Ok((error, log_info, sid2))
}

fn create_agent(blackboard: &mut PreBlackboard, agent_name: usize, agent_id: AgentId) {
    let old_list = aget(&blackboard.history_of_agent_ids_of_type, agent_name as i64).clone();
    let new_list = old_list.cons(agent_id);
    aset(&mut blackboard.history_of_agent_ids_of_type, agent_name as i64, new_list);
}

fn free_agent(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &mut PreBlackboard,
    agent_id: AgentId,
) -> R<()> {
    let (error, log_info, predicate_id) =
        allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::Here(agent_id))?;
    let set = aget(&blackboard.predicate_id_list_related_to_predicate_id, predicate_id).clone();
    let inv = &blackboard.pre_column_map_inv;
    let map = set.fold(|predicate_id, map: PredicateMap<PredicateId>| map.remove(aget(inv, *predicate_id)), blackboard.pre_column_map.clone());
    blackboard.pre_column_map = map;
    Ok((error, log_info, ()))
}

fn free_agent_if_it_exists(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &mut PreBlackboard,
    agent_id: AgentId,
) -> R<()> {
    if blackboard.pre_column_map.mem(&PredicateInfo::Here(agent_id)) {
        free_agent(parameter, handler, log_info, error, blackboard, agent_id)
    } else {
        Ok((error, log_info, ()))
    }
}

/// a list of (wire, value), OCaml list order
type PList2 = Vec<(PredicateId, PredicateValue)>;

/// `predicates_of_action_no_subs` (`subs = false`) and
/// `predicates_of_action_subs` (`subs = true`, which does not free the
/// removed agent)
#[allow(clippy::too_many_arguments)]
fn predicates_of_action(
    subs: bool,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &mut PreBlackboard,
    init: bool,
    action: &Action<Agent>,
) -> R<(PList2, PList2)> {
    match action {
        Action::Create(ag, interface) => {
            let ag_id = k::agent_id_of_agent(ag);
            let agent_name = k::agent_name_of_agent(ag);
            create_agent(blackboard, agent_name, ag_id);
            let (error, log_info) = if init {
                (error, log_info)
            } else {
                let (e, l, ()) = free_agent_if_it_exists(parameter, handler, log_info, error, blackboard, ag_id)?;
                (e, l)
            };
            let (mut error, mut log_info, predicate_id) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::Here(ag_id))?;
            // built in push order, reversed at the end
            let mut list1 = vec![(predicate_id, PV::Present)];
            let mut list2 = vec![(predicate_id, PV::Undefined)];
            for &(s_id, opt) in interface {
                let (e, l, predicate_id) =
                    allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id, s_id))?;
                list1.push((predicate_id, PV::Free));
                list2.push((predicate_id, PV::Undefined));
                match opt {
                    None => {
                        error = e;
                        log_info = l;
                    }
                    Some(x) => {
                        let (e, l, predicate_id) =
                            allocate(parameter, handler, l, e, blackboard, PredicateInfo::InternalState(ag_id, s_id))?;
                        error = e;
                        log_info = l;
                        list1.push((predicate_id, PV::InternalStateIs(x)));
                        list2.push((predicate_id, PV::Undefined));
                    }
                }
            }
            list1.reverse();
            list2.reverse();
            Ok((error, log_info, (list1, list2)))
        }
        Action::ModInternal(site, int) => {
            let (error, log_info, predicate_id) = allocate(
                parameter,
                handler,
                log_info,
                error,
                blackboard,
                PredicateInfo::InternalState(k::agent_id_of_site(site), k::site_name_of_site(site)),
            )?;
            Ok((error, log_info, (vec![(predicate_id, PV::InternalStateIs(*int))], vec![])))
        }
        Action::BindTo(s1, s2) => {
            let ag_id1 = k::agent_id_of_site(s1);
            let ag_id2 = k::agent_id_of_site(s2);
            let agent_name2 = k::agent_name_of_site(s2);
            let site_id1 = k::site_name_of_site(s1);
            let site_id2 = k::site_name_of_site(s2);
            let (error, log_info, predicate_id1) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id1, site_id1))?;
            let (error, log_info, predicate_id2) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id2, site_id2))?;
            Ok((error, log_info, (vec![(predicate_id1, PV::BoundTo(predicate_id2, ag_id2, agent_name2, site_id2))], vec![])))
        }
        Action::Bind(s1, s2) => {
            let ag_id1 = k::agent_id_of_site(s1);
            let ag_id2 = k::agent_id_of_site(s2);
            let agent_name1 = k::agent_name_of_site(s1);
            let agent_name2 = k::agent_name_of_site(s2);
            let site_id1 = k::site_name_of_site(s1);
            let site_id2 = k::site_name_of_site(s2);
            let (error, log_info, predicate_id1) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id1, site_id1))?;
            let (error, log_info, predicate_id2) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id2, site_id2))?;
            Ok((
                error,
                log_info,
                (
                    vec![
                        (predicate_id1, PV::BoundTo(predicate_id2, ag_id2, agent_name2, site_id2)),
                        (predicate_id2, PV::BoundTo(predicate_id1, ag_id1, agent_name1, site_id1)),
                    ],
                    vec![],
                ),
            ))
        }
        Action::Free(s) => {
            let ag_id = k::agent_id_of_site(s);
            let site_id = k::site_name_of_site(s);
            let (error, log_info, predicate_id) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id, site_id))?;
            Ok((error, log_info, (vec![(predicate_id, PV::Free)], vec![])))
        }
        Action::Remove(ag) => {
            let ag_id = k::agent_id_of_agent(ag);
            let (error, log_info, predicate_id) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::Here(ag_id))?;
            let (error, log_info) = if subs {
                (error, log_info)
            } else {
                let (e, l, ()) = free_agent(parameter, handler, log_info, error, blackboard, ag_id)?;
                (e, l)
            };
            let set = aget(&blackboard.predicate_id_list_related_to_predicate_id, predicate_id);
            let mut list = vec![(predicate_id, PV::Undefined)];
            set.iter_in_order(&mut |p: &i64| list.push((*p, PV::Undefined)));
            list.reverse();
            Ok((error, log_info, (list, vec![])))
        }
    }
}

fn predicates_of_test(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &mut PreBlackboard,
    test: &Test<Agent>,
) -> R<PList2> {
    match test {
        Test::IsHere(agent) => {
            let ag_id = k::agent_id_of_agent(agent);
            let (error, log_info, predicate_id) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::Here(ag_id))?;
            Ok((error, log_info, vec![(predicate_id, PV::Present)]))
        }
        Test::HasInternal(site, int) => {
            let (error, log_info, predicate_id) = allocate(
                parameter,
                handler,
                log_info,
                error,
                blackboard,
                PredicateInfo::InternalState(k::agent_id_of_site(site), k::site_name_of_site(site)),
            )?;
            Ok((error, log_info, vec![(predicate_id, PV::InternalStateIs(*int))]))
        }
        Test::IsFree(s) => {
            let (error, log_info, predicate_id) = allocate(
                parameter,
                handler,
                log_info,
                error,
                blackboard,
                PredicateInfo::BoundSite(k::agent_id_of_site(s), k::site_name_of_site(s)),
            )?;
            Ok((error, log_info, vec![(predicate_id, PV::Free)]))
        }
        Test::IsBoundTo(s1, s2) => {
            let ag_id1 = k::agent_id_of_site(s1);
            let ag_id2 = k::agent_id_of_site(s2);
            let agent_name1 = k::agent_name_of_site(s1);
            let agent_name2 = k::agent_name_of_site(s2);
            let site_id1 = k::site_name_of_site(s1);
            let site_id2 = k::site_name_of_site(s2);
            let (error, log_info, predicate_id1) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id1, site_id1))?;
            let (error, log_info, predicate_id2) =
                allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(ag_id2, site_id2))?;
            Ok((
                error,
                log_info,
                vec![
                    (predicate_id1, PV::BoundTo(predicate_id2, ag_id2, agent_name2, site_id2)),
                    (predicate_id2, PV::BoundTo(predicate_id1, ag_id1, agent_name1, site_id1)),
                ],
            ))
        }
        Test::IsBound(s) => {
            let (error, log_info, predicate_id) = allocate(
                parameter,
                handler,
                log_info,
                error,
                blackboard,
                PredicateInfo::BoundSite(k::agent_id_of_site(s), k::site_name_of_site(s)),
            )?;
            Ok((error, log_info, vec![(predicate_id, PV::Bound)]))
        }
        Test::HasBindingType(s, (agent_name, site_name)) => {
            let (error, log_info, predicate_id) = allocate(
                parameter,
                handler,
                log_info,
                error,
                blackboard,
                PredicateInfo::BoundSite(k::agent_id_of_site(s), k::site_name_of_site(s)),
            )?;
            Ok((error, log_info, vec![(predicate_id, PV::BoundToType(*agent_name, *site_name))]))
        }
    }
}

fn type_of_step(x: &Step) -> RuleType {
    if trace::step_is_obs(x) {
        RuleType::Observable
    } else if trace::step_is_init(x) {
        RuleType::Init
    } else if trace::step_is_rule(x) {
        RuleType::Rule
    } else if trace::step_is_subs(x) {
        RuleType::Subs
    } else {
        RuleType::Dummy
    }
}

// ---------------------------------------------------------------------------
// initialisation
// ---------------------------------------------------------------------------

/// `init parameter handler log_info error`
pub fn init(_parameter: &Parameter, _handler: &Handler, log_info: LogInfo, error: Errors) -> (Errors, LogInfo, PreBlackboard) {
    (
        error,
        log_info,
        PreBlackboard {
            pre_side_effect_of_event: DynArray::make(1, k::empty_side_effect()),
            pre_event: DynArray::make(1, trace::dummy_step("")),
            pre_fictitious_list: Vec::new(),
            pre_steps_by_column: DynArray::make(1, (1, Vec::new())),
            pre_nsteps: -1,
            pre_ncolumn: -1,
            pre_column_map: Map::empty(),
            pre_column_map_inv: DynArray::make(1, PredicateInfo::Fictitious),
            pre_kind_of_event: DynArray::make(1, RuleType::SideEffectOf(-1, Vec::new())),
            history_of_predicate_values_to_predicate_id: DynArray::make(1, C::Infinite { inf_bag: Set::empty(), last: None }),
            history_of_agent_ids_of_type: DynArray::make(1, PList::new()),
            predicate_id_list_related_to_predicate_id: DynArray::make(1, Set::empty()),
            pre_observable_list: Vec::new(),
            pre_fictitious_observable: None,
            pre_level_of_event: DynArray::make(1, priority::HIGHEST),
        },
    )
}

/// `get_level_of_event parameter handler log_info error blackboard eid`
pub fn get_level_of_event(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
    eid: StepId,
) -> (Errors, LogInfo, Level) {
    (error, log_info, *aget(&blackboard.pre_level_of_event, eid))
}

fn init_fictitious_action_new(log_info: LogInfo, predicate_id: PredicateId, blackboard: &mut PreBlackboard) -> LogInfo {
    let nsid = blackboard.pre_nsteps + 1;
    let log_info = sp::inc_n_side_events(log_info);
    aset(&mut blackboard.pre_steps_by_column, predicate_id, (2, vec![(nsid, 1, PV::Undefined, PV::Counter(0))]));
    blackboard.pre_nsteps = nsid;
    log_info
}

fn init_fictitious_action_at_nsid(predicate_id: PredicateId, blackboard: &mut PreBlackboard, nsid: StepId) {
    aset(&mut blackboard.pre_steps_by_column, predicate_id, (2, vec![(nsid, 1, PV::Undefined, PV::Counter(0))]));
}

/// `init_fictitious_action log_info error predicate_id blackboard init_step`
fn init_fictitious_action(
    log_info: LogInfo,
    predicate_id: PredicateId,
    blackboard: &mut PreBlackboard,
    init_step: Option<StepId>,
) -> (LogInfo, Option<StepId>) {
    match init_step {
        None => {
            let log_info = init_fictitious_action_new(log_info, predicate_id, blackboard);
            (log_info, Some(blackboard.pre_nsteps))
        }
        Some(nsid) => {
            init_fictitious_action_at_nsid(predicate_id, blackboard, nsid);
            (log_info, init_step)
        }
    }
}

fn add_fictitious_action(test: PredicateValue, action: PredicateValue, predicate_id: PredicateId, blackboard: &mut PreBlackboard) {
    let nsid = blackboard.pre_nsteps;
    amodify(&mut blackboard.pre_steps_by_column, predicate_id, |(value, list)| {
        list.push((nsid, *value, test, action));
        *value += 1;
    });
}

/// a potential side effect on a wire: (wire, the site whose binding is
/// released, (test, action))
type SideTriple = (PredicateId, Option<Site<Agent>>, (PredicateValue, PredicateValue));

fn side_effect(
    parameter: &Parameter,
    log_info: LogInfo,
    error: Errors,
    predicate_target_id: PredicateId,
    s: PredicateValue,
    site: &Site<Agent>,
) -> (Errors, LogInfo, Vec<SideTriple>) {
    match s {
        PV::Defined
        | PV::Counter(_)
        | PV::InternalStateIs(_)
        | PV::Undefined
        | PV::PointerToAgent(_)
        | PV::Present
        | PV::Bound
        | PV::BoundToType(..)
        | PV::Unknown => warn(
            parameter,
            log_info,
            error,
            1043,
            "Illegal state for a side-effects",
            Exn::Failure("Blackboard_generation.side_effect".into()),
            Vec::new(),
        ),
        PV::Free => (error, log_info, vec![(predicate_target_id, None, (PV::Free, PV::Unknown))]),
        PV::BoundTo(pid, ag, agent_name, sname) => (
            error,
            log_info,
            vec![
                (predicate_target_id, None, (s, PV::Unknown)),
                (
                    pid,
                    Some(((ag, agent_name), sname)),
                    (
                        PV::BoundTo(
                            predicate_target_id,
                            k::agent_id_of_site(site),
                            k::agent_name_of_site(site),
                            k::site_name_of_site(site),
                        ),
                        PV::Free,
                    ),
                ),
            ],
        ),
    }
}

fn predicate_value_of_binding_state(
    parameter: &Parameter,
    log_info: LogInfo,
    error: Errors,
    b: &BindingState<Agent>,
) -> (Errors, LogInfo, PredicateValue) {
    match b {
        BindingState::Any => (error, log_info, PV::Unknown),
        BindingState::Free => (error, log_info, PV::Free),
        BindingState::Bound => (error, log_info, PV::Bound),
        BindingState::BoundType(bt) => {
            (error, log_info, PV::BoundToType(k::agent_name_of_binding_type(*bt), k::site_name_of_binding_type(*bt)))
        }
        BindingState::BoundTo(_) => warn(
            parameter,
            log_info,
            error,
            1074,
            "Illegal binding state in predicate_value_of_binding_state",
            Exn::Failure("predicate_value_of_binding_state".into()),
            PV::Unknown,
        ),
    }
}

/// the potential targets of a side effect (OCaml list order)
fn potential_target(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &mut PreBlackboard,
    site: &Site<Agent>,
    binding_state: &BindingState<Agent>,
) -> R<Vec<Vec<SideTriple>>> {
    let agent_id = k::agent_id_of_site(site);
    let site_name = k::site_name_of_site(site);
    let (error, log_info, predicate_target_id) =
        allocate(parameter, handler, log_info, error, blackboard, PredicateInfo::BoundSite(agent_id, site_name))?;
    let former_states = aget(&blackboard.history_of_predicate_values_to_predicate_id, predicate_target_id).clone();
    match parameter.current_compression_mode {
        None | Some(CurrentCompressionMode::Causal) => match former_states.last() {
            None => Ok((error, log_info, Vec::new())),
            Some(&s) => {
                let (error, log_info, bt) = predicate_value_of_binding_state(parameter, log_info, error, binding_state);
                if more_refined(s, bt) {
                    let (error, log_info, l) = side_effect(parameter, log_info, error, predicate_target_id, s, site);
                    Ok((error, log_info, vec![l]))
                } else {
                    Ok((error, log_info, Vec::new()))
                }
            }
        },
        Some(CurrentCompressionMode::Strong) | Some(CurrentCompressionMode::Weak) => {
            let (error, log_info, bt) = predicate_value_of_binding_state(parameter, log_info, error, binding_state);
            let (error, log_info, mut list) = former_states.fold(
                |&s, (error, log_info, mut list): (Errors, LogInfo, Vec<Vec<SideTriple>>)| {
                    if more_refined(s, bt) {
                        let (error, log_info, l) = side_effect(parameter, log_info, error, predicate_target_id, s, site);
                        list.push(l);
                        (error, log_info, list)
                    } else {
                        (error, log_info, list)
                    }
                },
                (error, log_info, Vec::new()),
            );
            list.reverse();
            Ok((error, log_info, list))
        }
    }
}

// ---------------------------------------------------------------------------
// shared pieces of add_step / add_step_strong
// ---------------------------------------------------------------------------

/// `build_map list map`
fn build_map(list: &[(PredicateId, PredicateValue)], map: PredicateidMap<PredicateValue>) -> PredicateidMap<PredicateValue> {
    list.iter().fold(map, |map, &(id, value)| map.add(id, value))
}

type Merged = PredicateidMap<(PredicateValue, PredicateValue)>;

/// `add_state pid (test, action) map`
fn add_state(pid: PredicateId, (test, action): (PredicateValue, PredicateValue), map: Merged) -> Merged {
    let (test2, action2) = map.find_default((PV::Unknown, PV::Unknown), &pid);
    let test = if strictly_more_refined(test, test2) { test } else { test2 };
    let action = if strictly_more_refined(action, action2) { action } else { action2 };
    map.add(pid, (test, action))
}

/// `fadd pid p map`
fn fadd(pid: PredicateId, p: PredicateValue, map: &mut DynArray<C>) -> Result<(), Exn> {
    match p {
        PV::Counter(_)
        | PV::InternalStateIs(_)
        | PV::Undefined
        | PV::Defined
        | PV::Present
        | PV::Bound
        | PV::BoundToType(..)
        | PV::Unknown => Ok(()),
        PV::Free | PV::PointerToAgent(_) | PV::BoundTo(..) => {
            let old = aget(map, pid);
            let new = old.add(p)?;
            aset(map, pid, new);
            Ok(())
        }
    }
}

/// `PredicateidMap.monadic_fold2` merging the tests and the actions
fn merge(test_map: &PredicateidMap<PredicateValue>, action_map: &PredicateidMap<PredicateValue>) -> Merged {
    let t = test_map.bindings();
    let a = action_map.bindings();
    let mut acc = Map::empty();
    let (mut i, mut j) = (0, 0);
    while i < t.len() || j < a.len() {
        match (t.get(i), a.get(j)) {
            (Some(&(kt, vt)), Some(&(ka, va))) => {
                if kt == ka {
                    acc = acc.add(kt, (vt, va));
                    i += 1;
                    j += 1;
                } else if kt < ka {
                    acc = acc.add(kt, (vt, PV::Unknown));
                    i += 1;
                } else {
                    acc = acc.add(ka, (PV::Unknown, va));
                    j += 1;
                }
            }
            (Some(&(kt, vt)), None) => {
                acc = acc.add(kt, (vt, PV::Unknown));
                i += 1;
            }
            (None, Some(&(ka, va))) => {
                acc = acc.add(ka, (PV::Unknown, va));
                j += 1;
            }
            (None, None) => break,
        }
    }
    acc
}

/// `side_effect` of a list of potential side effects: the released sites,
/// `List.fold_left (fun list (_,a,_) -> a :: list) []` over the OCaml list
/// `l` (so: reverse OCaml order)
fn released_sites<'a>(l: impl DoubleEndedIterator<Item = &'a SideTriple>) -> Vec<Site<Agent>> {
    l.rev().filter_map(|(_, a, _)| *a).collect()
}

/// The side effects of a step: the unambiguous ones are accumulated
/// (`unamb`, push order); the ambiguous ones get a mutex wire and one
/// fictitious event per potential target. Returns the mutex wires (pushed
/// onto `fictitious_list` and `fictitious_local_list`).
#[allow(clippy::too_many_arguments)]
fn handle_side_effects(
    parameter: &Parameter,
    handler: &Handler,
    mut log_info: LogInfo,
    mut error: Errors,
    blackboard: &mut PreBlackboard,
    side_effects: &[(Site<Agent>, BindingState<Agent>)],
    mutex_of: &dyn Fn(&Site<Agent>) -> PredicateInfo,
    fictitious_list: &mut Vec<PredicateId>,
    fictitious_local_list: &mut Vec<PredicateId>,
    unamb: &mut Vec<SideTriple>,
    mut init_step: Option<StepId>,
    // `true` when the step returned by init_fictitious_action is kept
    thread_init_step: bool,
    // `true` when the mutex is consed twice onto fictitious_list
    double_cons: bool,
) -> R<Option<StepId>> {
    for (site, binding_state) in side_effects {
        let (e, l, potential_target) =
            potential_target(parameter, handler, log_info, error, blackboard, site, binding_state)?;
        error = e;
        log_info = l;
        if potential_target.len() == 1 {
            for t in &potential_target[0] {
                unamb.push(*t);
            }
        } else {
            let predicate_info = mutex_of(site);
            let (e, l, predicate_id) = allocate(parameter, handler, log_info, error, blackboard, predicate_info)?;
            error = e;
            if double_cons {
                fictitious_list.push(predicate_id);
            }
            let (l, step) = init_fictitious_action(l, predicate_id, blackboard, init_step);
            log_info = l;
            if thread_init_step {
                init_step = step
            }
            for list in &potential_target {
                blackboard.pre_nsteps += 1;
                log_info = sp::inc_n_side_events(log_info);
                let side_effect = k::side_effect_of_list(released_sites(list.iter()));
                let nsteps = blackboard.pre_nsteps;
                aset(&mut blackboard.pre_side_effect_of_event, nsteps, side_effect);
                add_fictitious_action(PV::Counter(0), PV::Counter(1), predicate_id, blackboard);
                for &(predicate_id, _, (test, action)) in list {
                    add_fictitious_action(test, action, predicate_id, blackboard);
                }
            }
            fictitious_list.push(predicate_id);
            fictitious_local_list.push(predicate_id);
        }
    }
    Ok((error, log_info, init_step))
}

/// The wires of the tests and actions of a step, merged
#[allow(clippy::too_many_arguments)]
fn tests_and_actions(
    parameter: &Parameter,
    handler: &Handler,
    mut log_info: LogInfo,
    mut error: Errors,
    blackboard: &mut PreBlackboard,
    subs: bool,
    init: bool,
    test_list: &[Test<Agent>],
    action_list: &[Action<Agent>],
    extra_test: &dyn Fn(PredicateidMap<PredicateValue>) -> PredicateidMap<PredicateValue>,
    rewrite_actions: &dyn Fn(&PreBlackboard, PList2) -> PList2,
) -> R<(PredicateidMap<PredicateValue>, PredicateidMap<PredicateValue>)> {
    let mut test_map = Map::empty();
    for test in test_list {
        let (e, l, list) = predicates_of_test(parameter, handler, log_info, error, blackboard, test)?;
        error = e;
        log_info = l;
        test_map = build_map(&list, test_map);
    }
    let mut test_map = extra_test(test_map);
    let mut action_map = Map::empty();
    for action in action_list {
        let (e, l, (alist, tlist)) =
            predicates_of_action(subs, parameter, handler, log_info, error, blackboard, init, action)?;
        error = e;
        log_info = l;
        let alist = rewrite_actions(blackboard, alist);
        action_map = build_map(&alist, action_map);
        test_map = build_map(&tlist, test_map);
    }
    Ok((error, log_info, (test_map, action_map)))
}

/// records the event `nsid` on the wires of `merged_map`
fn record_on_wires(blackboard: &mut PreBlackboard, merged_map: &Merged, nsid: StepId) -> Result<(), Exn> {
    for (id, (test, action)) in merged_map.bindings() {
        fadd(id, action, &mut blackboard.history_of_predicate_values_to_predicate_id)?;
        amodify(&mut blackboard.pre_steps_by_column, id, |(value, list)| {
            list.push((nsid, *value, test, action));
            *value += 1;
        });
    }
    Ok(())
}

fn trace_on(parameter: &Parameter) -> bool {
    remanent_parameters::get_trace(cflow_handler::get_kasa_parameters(parameter)) || DEBUG_MODE
}

fn log_line(parameter: &Parameter, s: &str) {
    let log = remanent_parameters::get_logger(cflow_handler::get_kasa_parameters(parameter));
    lfprintf!(log, "%s", s);
    loggers::print_newline(log);
}

// ---------------------------------------------------------------------------
// add_step_strong
// ---------------------------------------------------------------------------

/// a side effect of a rule: (site, binding state)
type SideEffectSrc = (Site<Agent>, BindingState<Agent>);

#[derive(Clone, Default)]
struct DataStructureStrong {
    new_agents: AgentIdSet,
    old_agents: Map<AgentId, usize>,
    old_agents_potential_substitution: Map<AgentId, PList<AgentId>>,
    sure_agents: AgentIdSet,
    other_links: Set<(AgentId, AgentId)>,
    sites_in_other_links: Set<(AgentId, usize)>,
    sites_in_other_action_links: Set<(AgentId, usize)>,
    other_links_test_sites: Map<(AgentId, usize), AgentId>,
    other_links_action_sites: Map<(AgentId, usize), AgentId>,
    /// push order (reversed OCaml lists)
    sure_tests: Vec<Test<Agent>>,
    sure_actions: Vec<Action<Agent>>,
    create_actions: Vec<Action<Agent>>,
    sure_side_effects: Vec<(Site<Agent>, BindingState<Agent>)>,
    other_agents_tests: Map<AgentId, Vec<Test<Agent>>>,
    other_agents_actions: Map<AgentId, Vec<Action<Agent>>>,
    other_links_tests: Map<(AgentId, AgentId), Vec<Test<Agent>>>,
    other_links_actions: Map<(AgentId, AgentId), Vec<Action<Agent>>>,
    other_links_priority: Set<(AgentId, AgentId)>,
    other_agents_side_effects: Map<AgentId, Vec<SideEffectSrc>>,
    subs_agents_involved_in_links: AgentIdSet,
    rule_agent_id_mutex: Map<AgentId, PredicateId>,
    rule_agent_id_subs: Map<AgentId, PredicateId>,
    mixture_agent_id_mutex: Map<AgentId, PredicateId>,
    links_mutex: Map<(AgentId, AgentId), PredicateId>,
    removed_agents: AgentIdSet,
    removed_sites_in_other_links: Set<(AgentId, usize)>,
}

impl DataStructureStrong {
    fn add_site_in_other_test_links(&mut self, site: (AgentId, usize)) {
        self.sites_in_other_links = self.sites_in_other_links.add(site);
    }
    fn add_site_in_other_action_links(&mut self, site: (AgentId, usize)) {
        self.add_site_in_other_test_links(site);
        self.sites_in_other_action_links = self.sites_in_other_action_links.add(site);
    }
    fn mem_site_in_other_action_links(&self, site: &(AgentId, usize)) -> bool {
        self.sites_in_other_action_links.mem(site)
    }
    fn add_sure_test(&mut self, test: Test<Agent>) {
        self.sure_tests.push(test)
    }
    fn add_subs_test(&mut self, test: Test<Agent>, ag_id: AgentId) {
        let mut old = self.other_agents_tests.find_default(Vec::new(), &ag_id);
        old.push(test);
        self.other_agents_tests = self.other_agents_tests.add(ag_id, old);
    }
    fn order(link: (AgentId, AgentId)) -> (AgentId, AgentId) {
        let (a, b) = link;
        if a < b {
            link
        } else {
            (b, a)
        }
    }
    fn add_subs_test_link(&mut self, test: Test<Agent>, link: (AgentId, AgentId)) {
        let link = Self::order(link);
        let mut old = match self.other_links_tests.find_option(&link) {
            Some(x) => x.clone(),
            None => {
                self.other_links = self.other_links.add(link);
                Vec::new()
            }
        };
        old.push(test);
        self.other_links_tests = self.other_links_tests.add(link, old);
    }
    fn add_sure_action(&mut self, action: Action<Agent>) {
        self.sure_actions.push(action)
    }
    fn add_create_action(&mut self, action: Action<Agent>) {
        self.create_actions.push(action)
    }
    fn add_subs_action(&mut self, action: Action<Agent>, ag_id: AgentId) {
        let mut old = self.other_agents_actions.find_default(Vec::new(), &ag_id);
        old.push(action);
        self.other_agents_actions = self.other_agents_actions.add(ag_id, old);
    }
    fn add_subs_action_link(&mut self, action: Action<Agent>, link: (AgentId, AgentId)) {
        let link = Self::order(link);
        let mut old = match self.other_links_actions.find_option(&link) {
            Some(x) => x.clone(),
            None => {
                self.other_links = self.other_links.add(link);
                Vec::new()
            }
        };
        old.push(action);
        self.other_links_actions = self.other_links_actions.add(link, old);
    }
    fn add_sure_side_effect(&mut self, side_effect: (Site<Agent>, BindingState<Agent>)) {
        self.sure_side_effects.push(side_effect)
    }
    fn add_subs_side_effect(&mut self, side_effect: (Site<Agent>, BindingState<Agent>), ag_id: AgentId) {
        let site = side_effect.0;
        let agent = k::agent_of_site(&site);
        let agent_id = k::agent_id_of_agent(&agent);
        let mut old = self.other_agents_side_effects.find_default(Vec::new(), &agent_id);
        old.push(side_effect);
        self.other_agents_side_effects = self.other_agents_side_effects.add(ag_id, old);
    }
}

fn subst_agent(f: &dyn Fn(usize) -> usize, a: &Agent) -> Agent {
    (f(a.0), a.1)
}
fn subst_site(f: &dyn Fn(usize) -> usize, s: &Site<Agent>) -> Site<Agent> {
    (subst_agent(f, &s.0), s.1)
}
fn subst_map_agent_in_concrete_test(f: &dyn Fn(usize) -> usize, t: &Test<Agent>) -> Test<Agent> {
    match t {
        Test::IsHere(a) => Test::IsHere(subst_agent(f, a)),
        Test::HasInternal(s, i) => Test::HasInternal(subst_site(f, s), *i),
        Test::IsFree(s) => Test::IsFree(subst_site(f, s)),
        Test::IsBound(s) => Test::IsBound(subst_site(f, s)),
        Test::HasBindingType(s, b) => Test::HasBindingType(subst_site(f, s), *b),
        Test::IsBoundTo(s1, s2) => Test::IsBoundTo(subst_site(f, s1), subst_site(f, s2)),
    }
}
fn subst_map_agent_in_concrete_action(f: &dyn Fn(usize) -> usize, a: &Action<Agent>) -> Action<Agent> {
    match a {
        Action::Create(ag, l) => Action::Create(subst_agent(f, ag), l.clone()),
        Action::ModInternal(s, i) => Action::ModInternal(subst_site(f, s), *i),
        Action::Bind(s1, s2) => Action::Bind(subst_site(f, s1), subst_site(f, s2)),
        Action::BindTo(s1, s2) => Action::BindTo(subst_site(f, s1), subst_site(f, s2)),
        Action::Free(s) => Action::Free(subst_site(f, s)),
        Action::Remove(ag) => Action::Remove(subst_agent(f, ag)),
    }
}
fn subst_map_agent_in_concrete_side_effect(
    f: &dyn Fn(usize) -> usize,
    x: &(Site<Agent>, BindingState<Agent>),
) -> (Site<Agent>, BindingState<Agent>) {
    let b = match x.1 {
        BindingState::BoundTo(s) => BindingState::BoundTo(subst_site(f, &s)),
        b => b,
    };
    (subst_site(f, &x.0), b)
}

/// `add_step_strong parameter handler log_info error step blackboard
/// step_id` (= `add_step_up_to_iso`)
pub fn add_step_strong(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    step: &Step,
    mut blackboard: PreBlackboard,
    step_id: StepId,
) -> R<(PreBlackboard, StepId)> {
    let bb = &mut blackboard;
    let mut step_id = step_id;
    let init = trace::step_is_init(step);
    let test_list = trace::tests_of_step(step);
    let (action_list, side_effect) = trace::actions_of_step(step);
    let mut ds = DataStructureStrong::default();
    for action in action_list {
        match action {
            Action::Create(ag, _) => ds.new_agents = ds.new_agents.add(k::agent_id_of_agent(ag)),
            Action::Bind(site1, site2) => {
                let ag1_id = k::agent_id_of_site(site1);
                let ag2_id = k::agent_id_of_site(site2);
                let site1_id = (ag1_id, k::site_name_of_site(site1));
                let site2_id = (ag2_id, k::site_name_of_site(site2));
                ds.other_links_action_sites = ds.other_links_action_sites.add(site2_id, ag1_id).add(site1_id, ag2_id);
            }
            Action::Remove(agent) => ds.removed_agents = ds.removed_agents.add(k::agent_id_of_agent(agent)),
            Action::BindTo(..) | Action::Free(_) | Action::ModInternal(..) => {}
        }
    }
    for test in &test_list {
        match test {
            Test::IsHere(ag) => ds.old_agents = ds.old_agents.add(k::agent_id_of_agent(ag), k::agent_name_of_agent(ag)),
            Test::IsBoundTo(site1, site2) => {
                let ag1_id = k::agent_id_of_site(site1);
                let ag2_id = k::agent_id_of_site(site2);
                let site1_id = (ag1_id, k::site_name_of_site(site1));
                let site2_id = (ag2_id, k::site_name_of_site(site2));
                if ds.removed_agents.mem(&ag1_id) {
                    ds.removed_sites_in_other_links = ds.removed_sites_in_other_links.add(site1_id)
                }
                if ds.removed_agents.mem(&ag2_id) {
                    ds.removed_sites_in_other_links = ds.removed_sites_in_other_links.add(site2_id)
                }
                ds.other_links_test_sites = ds.other_links_test_sites.add(site2_id, ag1_id).add(site1_id, ag2_id);
            }
            Test::IsFree(_) | Test::HasBindingType(..) | Test::HasInternal(..) | Test::IsBound(_) => {}
        }
    }
    let tested_sites = ds.other_links_test_sites.fold(Set::empty(), &mut |a, _, s: Set<(AgentId, usize)>| s.add(*a));
    let mod_sites = ds.other_links_action_sites.fold(Set::empty(), &mut |a, _, s: Set<(AgentId, usize)>| s.add(*a));
    let priority_sites = tested_sites.filter(&mut |x| mod_sites.mem(x));
    {
        let hist = &bb.history_of_agent_ids_of_type;
        ds.old_agents_potential_substitution = ds.old_agents.map(&mut |name| aget(hist, *name as i64).clone());
    }
    ds.sure_agents = ds.new_agents.clone();
    ds.sure_agents = ds.old_agents_potential_substitution.fold(ds.sure_agents.clone(), &mut |id, l, sure_agents| {
        if l.len() == 1 {
            sure_agents.add(*id)
        } else {
            sure_agents
        }
    });
    let sure_agents_set = ds.sure_agents.clone();
    let sure_agent = |x: AgentId| init || sure_agents_set.mem(&x);
    ds.old_agents_potential_substitution =
        ds.sure_agents.fold(|x, m: Map<AgentId, PList<AgentId>>| m.remove(x), ds.old_agents_potential_substitution.clone());

    for test in test_list.iter().rev() {
        if let Test::IsBoundTo(site1, site2) = test {
            let ag_id1 = k::agent_id_of_agent(&k::agent_of_site(site1));
            let ag_id2 = k::agent_id_of_agent(&k::agent_of_site(site2));
            let site_id1 = k::site_name_of_site(site1);
            let site_id2 = k::site_name_of_site(site2);
            if sure_agent(ag_id1)
                && !priority_sites.mem(&(ag_id1, site_id1))
                && sure_agent(ag_id2)
                && !priority_sites.mem(&(ag_id2, site_id2))
            {
            } else {
                let mix_site1 = (ag_id1, k::site_name_of_site(site1));
                let mix_site2 = (ag_id2, k::site_name_of_site(site2));
                ds.add_site_in_other_test_links(mix_site2);
                ds.add_site_in_other_test_links(mix_site1);
                if priority_sites.mem(&mix_site1) || priority_sites.mem(&mix_site2) {
                    let (a1, a2) = if ag_id1 < ag_id2 { (ag_id1, ag_id2) } else { (ag_id2, ag_id1) };
                    ds.other_links_priority = ds.other_links_priority.add((a1, a2));
                }
            }
        }
    }
    for action in action_list.iter().rev() {
        if let Action::Bind(site1, site2) | Action::BindTo(site1, site2) = action {
            let ag_id1 = k::agent_id_of_agent(&k::agent_of_site(site1));
            let ag_id2 = k::agent_id_of_agent(&k::agent_of_site(site2));
            if !(sure_agent(ag_id1) && sure_agent(ag_id2)) {
                ds.add_site_in_other_action_links((ag_id2, k::site_name_of_site(site2)));
                ds.add_site_in_other_action_links((ag_id1, k::site_name_of_site(site1)));
            }
        }
    }
    for test in test_list.iter().rev() {
        match test {
            Test::IsHere(agent) => {
                let ag_id = k::agent_id_of_agent(agent);
                if sure_agent(ag_id) {
                    ds.add_sure_test(*test)
                } else {
                    ds.add_subs_test(*test, ag_id)
                }
            }
            Test::HasInternal(site, _) => {
                let ag_id = k::agent_id_of_agent(&k::agent_of_site(site));
                if sure_agent(ag_id) {
                    ds.add_sure_test(*test)
                } else {
                    ds.add_subs_test(*test, ag_id)
                }
            }
            Test::IsFree(site) | Test::IsBound(site) | Test::HasBindingType(site, _) => {
                let ag_id = k::agent_id_of_agent(&k::agent_of_site(site));
                if sure_agent(ag_id) && !ds.sites_in_other_links.mem(&(ag_id, k::site_name_of_site(site))) {
                    ds.add_sure_test(*test)
                } else {
                    let site_id1 = (ag_id, k::site_name_of_site(site));
                    match ds.other_links_action_sites.find_option(&site_id1).copied() {
                        Some(ag_id2) => ds.add_subs_test_link(*test, (ag_id, ag_id2)),
                        None => ds.add_subs_test(*test, ag_id),
                    }
                }
            }
            Test::IsBoundTo(site1, site2) => {
                let agent1 = k::agent_of_site(site1);
                let ag_id1 = k::agent_id_of_agent(&agent1);
                let agent_name1 = k::agent_name_of_agent(&agent1);
                let site_name1 = k::site_name_of_site(site1);
                let agent2 = k::agent_of_site(site2);
                let ag_id2 = k::agent_id_of_agent(&agent2);
                let agent_name2 = k::agent_name_of_agent(&agent2);
                let site_name2 = k::site_name_of_site(site2);
                let weak1 = Test::HasBindingType(*site1, (agent_name2, site_name2));
                let weak2 = Test::HasBindingType(*site2, (agent_name1, site_name1));
                match (
                    sure_agent(ag_id1) && !priority_sites.mem(&(ag_id1, site_name1)),
                    sure_agent(ag_id2) && !priority_sites.mem(&(ag_id2, site_name2)),
                ) {
                    (true, true) => ds.add_sure_test(*test),
                    (true, false) => {
                        ds.add_subs_test_link(*test, (ag_id1, ag_id2));
                        ds.add_subs_test(weak2, ag_id2);
                        ds.add_sure_test(weak1);
                    }
                    (false, true) => {
                        ds.add_subs_test_link(*test, (ag_id1, ag_id2));
                        ds.add_sure_test(weak2);
                        ds.add_subs_test(weak1, ag_id1);
                    }
                    (false, false) => {
                        ds.add_subs_test_link(*test, (ag_id1, ag_id2));
                        ds.add_subs_test(weak2, ag_id2);
                        ds.add_subs_test(weak1, ag_id1);
                    }
                }
            }
        }
    }
    for action in action_list.iter().rev() {
        match action {
            Action::Create(..) => ds.add_create_action(action.clone()),
            Action::Remove(agent) => {
                let ag_id = k::agent_id_of_agent(agent);
                if sure_agent(ag_id) {
                    ds.add_sure_action(action.clone())
                } else {
                    ds.add_subs_action(action.clone(), ag_id)
                }
            }
            Action::ModInternal(site, _) => {
                let ag_id = k::agent_id_of_agent(&k::agent_of_site(site));
                if sure_agent(ag_id) {
                    ds.add_sure_action(action.clone())
                } else {
                    ds.add_subs_action(action.clone(), ag_id)
                }
            }
            Action::Free(site) => {
                let ag_id = k::agent_id_of_agent(&k::agent_of_site(site));
                let site_id1 = (ag_id, k::site_name_of_site(site));
                if ds.mem_site_in_other_action_links(&site_id1) {
                } else if sure_agent(ag_id) {
                    ds.add_sure_action(action.clone())
                } else {
                    match ds.other_links_test_sites.find_option(&site_id1).copied() {
                        Some(ag_id2) => ds.add_subs_action_link(action.clone(), (ag_id, ag_id2)),
                        None => ds.add_subs_action(action.clone(), ag_id),
                    }
                }
            }
            Action::Bind(site1, site2) | Action::BindTo(site1, site2) => {
                let ag_id1 = k::agent_id_of_agent(&k::agent_of_site(site1));
                let ag_id2 = k::agent_id_of_agent(&k::agent_of_site(site2));
                if sure_agent(ag_id1) && sure_agent(ag_id2) {
                    ds.add_sure_action(action.clone())
                } else {
                    ds.add_subs_action_link(action.clone(), (ag_id1, ag_id2))
                }
            }
        }
    }
    for side_effect in side_effect {
        let site = side_effect.0;
        let ag_id = k::agent_id_of_agent(&k::agent_of_site(&site));
        if sure_agent(ag_id) {
            ds.add_sure_side_effect(*side_effect)
        } else {
            ds.add_subs_side_effect(*side_effect, ag_id)
        }
    }
    {
        fn f<V: Clone>(x: &Map<(AgentId, AgentId), V>, set: AgentIdSet) -> AgentIdSet {
            x.fold(set, &mut |(a1, a2), _, set: AgentIdSet| set.add(*a2).add(*a1))
        }
        let s = f(&ds.other_links_actions, Set::empty());
        ds.subs_agents_involved_in_links = f(&ds.other_links_tests, s);
    }

    // mutexes of the agents to be substituted
    let mut error = error;
    let mut log_info = log_info;
    let mut init_step: Option<StepId> = None;
    let mut rule_agent_id_mutex = Map::empty();
    let mut rule_agent_id_subs = Map::empty();
    let mut mixture_agent_id_mutex: Map<AgentId, PredicateId> = Map::empty();
    let mut fictitious_list = bb.pre_fictitious_list.clone();
    let mut fictitious_local_list: Vec<PredicateId> = Vec::new();
    let mut set: AgentIdSet = Set::empty();
    for (x, l) in ds.old_agents_potential_substitution.bindings() {
        let predicate_info = PredicateInfo::Mutex(Mutex::LockAgent(step_id, x));
        let (e, li, predicate_id) = allocate(parameter, handler, log_info, error, bb, predicate_info)?;
        let (li, st) = init_fictitious_action(li, predicate_id, bb, init_step);
        error = e;
        log_info = li;
        init_step = st;
        rule_agent_id_mutex = rule_agent_id_mutex.add(x, predicate_id);
        fictitious_local_list.push(predicate_id);
        fictitious_list.push(predicate_id);
        if ds.subs_agents_involved_in_links.mem(&x) {
            let predicate_info = PredicateInfo::Pointer(step_id, x);
            let (e, li, predicate_id) = allocate(parameter, handler, log_info, error, bb, predicate_info)?;
            rule_agent_id_subs = rule_agent_id_subs.add(x, predicate_id);
            let (li, st) = init_fictitious_action(li, predicate_id, bb, init_step);
            error = e;
            log_info = li;
            init_step = st;
        }
        for &id in l.iter() {
            if trace_on(parameter) {
                let log = remanent_parameters::get_logger(cflow_handler::get_kasa_parameters(parameter));
                lfprintf!(log, "ID of agent in the rule: %i, ID of the agent in the mixture: %i", x as i64, id as i64);
                loggers::print_newline(log);
            }
            let set2 = set.add(id);
            if set.ptr_eq(&set2) {
                if mixture_agent_id_mutex.mem(&id) {
                    if trace_on(parameter) {
                        log_line(parameter, "Mutex already exists")
                    }
                } else {
                    if trace_on(parameter) {
                        log_line(parameter, "Create Mutex")
                    }
                    let predicate_info = PredicateInfo::Mutex(Mutex::LockRectangular(step_id, id));
                    let (e, li, predicate_id) = allocate(parameter, handler, log_info, error, bb, predicate_info)?;
                    mixture_agent_id_mutex = mixture_agent_id_mutex.add(id, predicate_id);
                    let (li, st) = init_fictitious_action(li, predicate_id, bb, init_step);
                    error = e;
                    log_info = li;
                    init_step = st;
                    set = set2;
                }
            } else {
                if trace_on(parameter) {
                    log_line(parameter, "This agent is seen for the first time, no need for mutex yet")
                }
                set = set2;
            }
        }
    }
    let mut links_mutex = Map::empty();
    for x in ds.other_links.elements() {
        let predicate_info = PredicateInfo::Mutex(Mutex::LockLinks(step_id, x));
        let (e, li, predicate_id) = allocate(parameter, handler, log_info, error, bb, predicate_info)?;
        let (li, st) = init_fictitious_action(li, predicate_id, bb, init_step);
        error = e;
        log_info = li;
        init_step = st;
        links_mutex = links_mutex.add(x, predicate_id);
        fictitious_local_list.push(predicate_id);
        fictitious_list.push(predicate_id);
    }
    ds.links_mutex = links_mutex;
    ds.rule_agent_id_mutex = rule_agent_id_mutex;
    ds.rule_agent_id_subs = rule_agent_id_subs;
    ds.mixture_agent_id_mutex = mixture_agent_id_mutex;
    bb.pre_fictitious_list = fictitious_list;
    // the fictitious list before the created agents (used by every
    // substitution event)
    let fictitious_list_2076 = bb.pre_fictitious_list.clone();

    // deal with created agents
    if let Some(nsid) = init_step {
        let nsid_void = nsid + 1;
        let nsid_next = nsid + 1;
        let mut fictitious_list: Vec<PredicateId> = Vec::new();
        let mut local = fictitious_local_list.clone();
        let mut unamb: Vec<SideTriple> = Vec::new();
        let action_list: Vec<Action<Agent>> = ds.create_actions.iter().rev().cloned().collect();
        let (e, l, _init_step) = handle_side_effects(
            parameter,
            handler,
            log_info,
            error,
            bb,
            &[],
            &|site| {
                let rule_ag_id = k::agent_id_of_agent(&k::agent_of_site(site));
                PredicateInfo::Mutex(Mutex::LockSideEffect(step_id, rule_ag_id, rule_ag_id, k::site_name_of_site(site)))
            },
            &mut fictitious_list,
            &mut local,
            &mut unamb,
            init_step,
            false,
            false,
        )?;
        let (e, l, (test_map, action_map)) =
            tests_and_actions(parameter, handler, l, e, bb, true, init, &[], &action_list, &|m| m, &|_, a| a)?;
        error = e;
        log_info = l;
        let mut merged_map = merge(&test_map, &action_map);
        for &(pid, _, ta) in unamb.iter().rev() {
            merged_map = add_state(pid, ta, merged_map);
        }
        let side_effect = released_sites(unamb.iter().rev());
        if side_effect.is_empty() && merged_map.is_empty() {
            step_id = nsid_void;
        } else {
            aset(&mut bb.pre_side_effect_of_event, nsid, k::side_effect_of_list(side_effect));
            record_on_wires(bb, &merged_map, nsid)?;
            if trace::step_is_obs(step) {
                bb.pre_observable_list.push((vec![nsid], trace::simulation_info_of_step(step)));
            }
            bb.pre_fictitious_list = fictitious_list;
            bb.pre_nsteps = nsid;
            step_id = nsid_next;
        }
    }

    // deal with substitutable agents
    let mut nlist: Vec<PredicateId> = Vec::new();
    for (rule_ag_id, l) in ds.old_agents_potential_substitution.bindings() {
        let test_list0: Vec<Test<Agent>> =
            ds.other_agents_tests.find_default(Vec::new(), &rule_ag_id).into_iter().rev().collect();
        let action_list0: Vec<Action<Agent>> =
            ds.other_agents_actions.find_default(Vec::new(), &rule_ag_id).into_iter().rev().collect();
        let side_effect0: Vec<(Site<Agent>, BindingState<Agent>)> =
            ds.other_agents_side_effects.find_default(Vec::new(), &rule_ag_id).into_iter().rev().collect();
        for &mixture_ag_id in l.iter() {
            let sub_step = trace::subs_step(rule_ag_id, mixture_ag_id);
            let f = |j: usize| if j == rule_ag_id { mixture_ag_id } else { j };
            let test_list: Vec<Test<Agent>> = test_list0.iter().map(|t| subst_map_agent_in_concrete_test(&f, t)).collect();
            let action_list: Vec<Action<Agent>> =
                action_list0.iter().map(|a| subst_map_agent_in_concrete_action(&f, a)).collect();
            let side_effect: Vec<(Site<Agent>, BindingState<Agent>)> =
                side_effect0.iter().map(|x| subst_map_agent_in_concrete_side_effect(&f, x)).collect();
            let mut fictitious_list = fictitious_list_2076.clone();
            let mut fictitious_local_list: Vec<PredicateId> = Vec::new();
            let mut unamb: Vec<SideTriple> = Vec::new();
            let (e, l, st) = handle_side_effects(
                parameter,
                handler,
                log_info,
                error,
                bb,
                &side_effect,
                &|site| {
                    PredicateInfo::Mutex(Mutex::LockSideEffect(
                        step_id,
                        rule_ag_id,
                        mixture_ag_id,
                        k::site_name_of_site(site),
                    ))
                },
                &mut fictitious_list,
                &mut fictitious_local_list,
                &mut unamb,
                init_step,
                true,
                true,
            )?;
            init_step = st;
            let (e, l, pid_rule_agent_mutex) = match ds.rule_agent_id_mutex.find_option(&rule_ag_id) {
                Some(x) => (e, l, *x),
                None => warn(parameter, l, e, 2476, "", Exn::Failure("Unknown agent id".into()), 0),
            };
            let (e, l, (test_map, action_map)) = tests_and_actions(
                parameter,
                handler,
                l,
                e,
                bb,
                true,
                init,
                &test_list,
                &action_list,
                &|m| m.add(pid_rule_agent_mutex, PV::Counter(0)),
                &|_, a| a,
            )?;
            error = e;
            log_info = l;
            let action_map = action_map.add(pid_rule_agent_mutex, PV::Counter(1));
            let (test_map, action_map) = match ds.rule_agent_id_subs.find_option(&rule_ag_id) {
                Some(&m_id) => (test_map.add(m_id, PV::Counter(0)), action_map.add(m_id, PV::PointerToAgent(mixture_ag_id))),
                None => (test_map, action_map),
            };
            let mut merged_map = merge(&test_map, &action_map);
            for &pid in fictitious_local_list.iter().rev() {
                merged_map = merged_map.add(pid, (PV::Counter(1), PV::Counter(0)));
                nlist.push(pid);
            }
            for &(pid, _, ta) in unamb.iter().rev() {
                merged_map = add_state(pid, ta, merged_map);
            }
            let side_effect = released_sites(unamb.iter().rev());
            let merged_map = {
                let inv = &bb.pre_column_map_inv;
                let removed = &ds.removed_sites_in_other_links;
                merged_map.mapi(&mut |pid, &(test, action)| {
                    if action == PV::Undefined
                        && match *aget(inv, *pid) {
                            PredicateInfo::BoundSite(ag_id, site_id) => {
                                ag_id == mixture_ag_id && removed.mem(&(rule_ag_id, site_id))
                            }
                            PredicateInfo::Here(_)
                            | PredicateInfo::Pointer(..)
                            | PredicateInfo::Mutex(_)
                            | PredicateInfo::Link(..)
                            | PredicateInfo::InternalState(..)
                            | PredicateInfo::Fictitious => false,
                        }
                    {
                        (test, PV::Unknown)
                    } else {
                        (test, action)
                    }
                })
            };
            if side_effect.is_empty() && merged_map.is_empty() {
            } else {
                let nsid = bb.pre_nsteps + 1;
                aset(&mut bb.pre_side_effect_of_event, nsid, k::side_effect_of_list(side_effect));
                aset(&mut bb.pre_event, nsid, sub_step.clone());
                record_on_wires(bb, &merged_map, nsid)?;
                aset(&mut bb.pre_kind_of_event, nsid, type_of_step(&sub_step));
                bb.pre_fictitious_list = fictitious_list;
                bb.pre_nsteps = nsid;
            }
        }
    }

    // deal with substitutable agents in links
    let other_links_rest = ds.other_links.filter(&mut |x| !ds.other_links_priority.mem(x));
    for set in [&ds.other_links_priority, &other_links_rest] {
        for link in set.elements() {
            let link_mutex = match ds.links_mutex.find_option(&link) {
                Some(x) => *x,
                None => return Err(Exn::NotFound),
            };
            let (rule_ag_id1, rule_ag_id2) = link;
            let l_ag_1 = ds
                .old_agents_potential_substitution
                .find_default(PList::new().cons(rule_ag_id1), &rule_ag_id1);
            let l_ag_2 = ds
                .old_agents_potential_substitution
                .find_default(PList::new().cons(rule_ag_id2), &rule_ag_id2);
            let test_list0: Vec<Test<Agent>> =
                ds.other_links_tests.find_default(Vec::new(), &link).into_iter().rev().collect();
            let action_list0: Vec<Action<Agent>> =
                ds.other_links_actions.find_default(Vec::new(), &link).into_iter().rev().collect();
            for &mixture_ag_1 in l_ag_1.iter() {
                let subs = Map::empty().add(rule_ag_id1, mixture_ag_1);
                for &mixture_ag_2 in l_ag_2.iter() {
                    if (rule_ag_id1 == rule_ag_id2) == (mixture_ag_1 == mixture_ag_2) {
                        let link_step = trace::dummy_step(format!(
                            "LINK {mixture_ag_1}/{rule_ag_id1},{mixture_ag_2}/{rule_ag_id2})"
                        ));
                        let subs = subs.add(rule_ag_id2, mixture_ag_2);
                        let f = |x: usize| subs.find_default(x, &x);
                        let test_list: Vec<Test<Agent>> =
                            test_list0.iter().map(|t| subst_map_agent_in_concrete_test(&f, t)).collect();
                        let action_list: Vec<Action<Agent>> =
                            action_list0.iter().map(|a| subst_map_agent_in_concrete_action(&f, a)).collect();
                        let removed = &ds.removed_sites_in_other_links;
                        let rewrite = |bb: &PreBlackboard, alist: PList2| -> PList2 {
                            alist
                                .into_iter()
                                .map(|(pid, x)| match x {
                                    PV::Free => match *aget(&bb.pre_column_map_inv, pid) {
                                        PredicateInfo::BoundSite(ag_id, site_id) => {
                                            if ag_id == mixture_ag_1 && removed.mem(&(rule_ag_id1, site_id))
                                                || ag_id == mixture_ag_2 && removed.mem(&(rule_ag_id2, site_id))
                                            {
                                                (pid, PV::Undefined)
                                            } else {
                                                (pid, x)
                                            }
                                        }
                                        _ => (pid, x),
                                    },
                                    _ => (pid, x),
                                })
                                .collect()
                        };
                        let (e, l, (test_map, action_map)) = tests_and_actions(
                            parameter,
                            handler,
                            log_info,
                            error,
                            bb,
                            true,
                            init,
                            &test_list,
                            &action_list,
                            &|m| m,
                            &rewrite,
                        )?;
                        error = e;
                        log_info = l;
                        let mut merged_map = merge(&test_map, &action_map);
                        merged_map = merged_map.add(link_mutex, (PV::Counter(0), PV::Counter(1)));
                        if let Some(&m_id) = ds.rule_agent_id_subs.find_option(&rule_ag_id1) {
                            merged_map = merged_map.add(m_id, (PV::PointerToAgent(mixture_ag_1), PV::Unknown));
                        }
                        if let Some(&m_id) = ds.rule_agent_id_subs.find_option(&rule_ag_id2) {
                            merged_map = merged_map.add(m_id, (PV::PointerToAgent(mixture_ag_2), PV::Unknown));
                        }
                        if !merged_map.is_empty() {
                            let nsid = bb.pre_nsteps + 1;
                            aset(&mut bb.pre_event, nsid, link_step.clone());
                            record_on_wires(bb, &merged_map, nsid)?;
                            aset(&mut bb.pre_kind_of_event, nsid, type_of_step(&link_step));
                            bb.pre_nsteps = nsid;
                        }
                    }
                }
            }
        }
    }

    // deal with rigid elements
    let side_effect: Vec<(Site<Agent>, BindingState<Agent>)> = ds.sure_side_effects.iter().rev().copied().collect();
    let action_list: Vec<Action<Agent>> = match init_step {
        None => ds.create_actions.iter().rev().chain(ds.sure_actions.iter().rev()).cloned().collect(),
        Some(_) => ds.sure_actions.iter().rev().cloned().collect(),
    };
    let test_list: Vec<Test<Agent>> = ds.sure_tests.iter().rev().copied().collect();
    let mut fictitious_list = bb.pre_fictitious_list.clone();
    let mut unamb: Vec<SideTriple> = Vec::new();
    let (e, l, _init_step) = handle_side_effects(
        parameter,
        handler,
        log_info,
        error,
        bb,
        &side_effect,
        &|site| {
            let rule_ag_id = k::agent_id_of_agent(&k::agent_of_site(site));
            PredicateInfo::Mutex(Mutex::LockSideEffect(step_id, rule_ag_id, rule_ag_id, k::site_name_of_site(site)))
        },
        &mut fictitious_list,
        &mut fictitious_local_list,
        &mut unamb,
        init_step,
        false,
        false,
    )?;
    let (error, log_info, (test_map, action_map)) =
        tests_and_actions(parameter, handler, l, e, bb, true, init, &test_list, &action_list, &|m| m, &|_, a| a)?;
    let mut merged_map = merge(&test_map, &action_map);
    for &pid in fictitious_local_list.iter().rev() {
        merged_map = merged_map.add(pid, (PV::Counter(1), PV::Undefined));
    }
    for &(pid, _, ta) in unamb.iter().rev() {
        merged_map = add_state(pid, ta, merged_map);
    }
    for &pid in nlist.iter().rev() {
        merged_map = add_state(pid, (PV::Counter(0), PV::Undefined), merged_map);
    }
    let side_effect = released_sites(unamb.iter().rev());
    if side_effect.is_empty() && merged_map.is_empty() {
        return Ok((error, log_info, (blackboard, step_id + 1)));
    }
    let nsid = bb.pre_nsteps + 1;
    aset(&mut bb.pre_side_effect_of_event, nsid, k::side_effect_of_list(side_effect));
    aset(&mut bb.pre_event, nsid, step.clone());
    record_on_wires(bb, &merged_map, nsid)?;
    aset(&mut bb.pre_kind_of_event, nsid, type_of_step(step));
    if trace::step_is_obs(step) {
        bb.pre_observable_list.push((vec![nsid], trace::simulation_info_of_step(step)));
    }
    bb.pre_fictitious_list = fictitious_list;
    bb.pre_nsteps = nsid;
    Ok((error, log_info, (blackboard, step_id + 1)))
}

/// `add_step parameter handler log_info error step blackboard step_id`
pub fn add_step(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    step: &Step,
    mut blackboard: PreBlackboard,
    step_id: StepId,
) -> R<(PreBlackboard, StepId)> {
    let bb = &mut blackboard;
    let init = trace::step_is_init(step);
    let test_list = trace::tests_of_step(step);
    let (action_list, side_effect) = trace::actions_of_step(step);
    let mut fictitious_local_list: Vec<PredicateId> = Vec::new();
    let mut fictitious_list = bb.pre_fictitious_list.clone();
    let mut unamb: Vec<SideTriple> = Vec::new();
    let (e, l, _init_step) = handle_side_effects(
        parameter,
        handler,
        log_info,
        error,
        bb,
        side_effect,
        &|site| {
            let rule_ag_id = k::agent_id_of_agent(&k::agent_of_site(site));
            PredicateInfo::Mutex(Mutex::LockSideEffect(step_id, rule_ag_id, rule_ag_id, k::site_name_of_site(site)))
        },
        &mut fictitious_list,
        &mut fictitious_local_list,
        &mut unamb,
        None,
        true,
        false,
    )?;
    let (error, log_info, (test_map, action_map)) =
        tests_and_actions(parameter, handler, l, e, bb, false, init, &test_list, action_list, &|m| m, &|_, a| a)?;
    let mut merged_map = merge(&test_map, &action_map);
    for &pid in fictitious_local_list.iter().rev() {
        merged_map = merged_map.add(pid, (PV::Counter(1), PV::Undefined));
    }
    for &(pid, _, ta) in unamb.iter().rev() {
        merged_map = add_state(pid, ta, merged_map);
    }
    let side_effect = released_sites(unamb.iter().rev());
    if side_effect.is_empty() && merged_map.is_empty() {
        return Ok((error, log_info, (blackboard, step_id + 1)));
    }
    let nsid = bb.pre_nsteps + 1;
    aset(&mut bb.pre_side_effect_of_event, nsid, k::side_effect_of_list(side_effect));
    aset(&mut bb.pre_event, nsid, step.clone());
    record_on_wires(bb, &merged_map, nsid)?;
    aset(&mut bb.pre_kind_of_event, nsid, type_of_step(step));
    if trace::step_is_obs(step) {
        bb.pre_observable_list.push((vec![nsid], trace::simulation_info_of_step(step)));
    }
    bb.pre_fictitious_list = fictitious_list;
    bb.pre_nsteps = nsid;
    Ok((error, log_info, (blackboard, step_id + 1)))
}

/// `add_step_up_to_iso` (= `add_step_strong`)
pub fn add_step_up_to_iso(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    step: &Step,
    blackboard: PreBlackboard,
    step_id: StepId,
) -> R<(PreBlackboard, StepId)> {
    add_step_strong(parameter, handler, log_info, error, step, blackboard, step_id)
}

/// `finalize heuristic parameter handler log_info error blackboard`
pub fn finalize(
    heuristic: Option<&Priorities>,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    mut blackboard: PreBlackboard,
) -> (Errors, LogInfo, PreBlackboard) {
    if blackboard.pre_fictitious_list.is_empty() {
        return (error, log_info, blackboard);
    }
    let nsid = blackboard.pre_nsteps + 1;
    let log_info = sp::inc_n_side_events(log_info);
    for (x, _) in blackboard.pre_observable_list.iter_mut() {
        x.insert(0, nsid);
    }
    blackboard.pre_nsteps = nsid;
    blackboard.pre_fictitious_observable = Some(nsid);
    let l = blackboard.pre_fictitious_list.clone();
    for &predicate_id in l.iter().rev() {
        add_fictitious_action(PV::Undefined, PV::Unknown, predicate_id, &mut blackboard);
    }
    let mut error = error;
    let mut log_info = log_info;
    let mut set: AgentIdSet = Set::empty();
    for (steps, _) in blackboard.pre_observable_list.iter().rev() {
        for &eid in steps {
            let step = aget(&blackboard.pre_event, eid);
            let (e, l, agents_in_obs) = k::agent_id_in_obs(parameter, handler, log_info, error, step);
            error = e;
            log_info = l;
            set = Set::union(&set, &agents_in_obs);
        }
    }
    let setf = |x: AgentId| set.mem(&x);
    let PreBlackboard { pre_event, pre_level_of_event, .. } = &mut blackboard;
    for (i, step) in pre_event.as_slice().iter().enumerate() {
        let (_, _, level) = k::level_of_event(heuristic, parameter, handler, log_info.clone(), error.clone(), step, &setf);
        pre_level_of_event.set(i, level);
    }
    (error, log_info, blackboard)
}

// ---------------------------------------------------------------------------
// interface
// ---------------------------------------------------------------------------

/// `n_predicates`
pub fn n_predicates(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
) -> (Errors, LogInfo, i64) {
    (error, log_info, blackboard.pre_ncolumn + 1)
}

/// `event_list_of_predicate` (OCaml list order: the last event first)
pub fn event_list_of_predicate(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
    predicate_id: PredicateId,
) -> (Errors, LogInfo, Vec<WireEvent>) {
    let l = &aget(&blackboard.pre_steps_by_column, predicate_id).1;
    (error, log_info, l.iter().rev().copied().collect())
}

/// `n_events_per_predicate`
pub fn n_events_per_predicate(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
    predicate_id: PredicateId,
) -> (Errors, LogInfo, i64) {
    (error, log_info, aget(&blackboard.pre_steps_by_column, predicate_id).0)
}

/// `n_events`
pub fn n_events(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
) -> (Errors, LogInfo, i64) {
    (error, log_info, blackboard.pre_nsteps + 1)
}

/// `mandatory_events` (OCaml list order)
pub fn mandatory_events(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
) -> (Errors, LogInfo, Vec<Observable>) {
    (error, log_info, blackboard.pre_observable_list.iter().rev().cloned().collect())
}

/// `get_fictitious_observable`
pub fn get_fictitious_observable(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &PreBlackboard,
) -> (Errors, LogInfo, Option<StepId>) {
    (error, log_info, blackboard.pre_fictitious_observable)
}

/// `get_side_effect`
pub fn get_side_effect<'a>(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blackboard: &'a PreBlackboard,
) -> (Errors, LogInfo, &'a DynArray<SideEffect>) {
    (error, log_info, &blackboard.pre_side_effect_of_event)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn value_order_is_ocaml_compare() {
        let v = [
            PV::Defined,
            PV::Undefined,
            PV::Present,
            PV::Free,
            PV::Bound,
            PV::Unknown,
            PV::Counter(-3),
            PV::PointerToAgent(0),
            PV::InternalStateIs(0),
            PV::BoundTo(0, 0, 0, 0),
            PV::BoundToType(0, 0),
        ];
        for w in v.windows(2) {
            assert!(w[0] < w[1]);
        }
        assert!(PredicateInfo::Fictitious < PredicateInfo::Here(0));
        assert!(PredicateInfo::Here(9) < PredicateInfo::BoundSite(0, 0));
        assert!(PredicateInfo::Pointer(5, 5) < PredicateInfo::Mutex(Mutex::LockSideEffect(0, 0, 0, 0)));
    }

    #[test]
    fn lattice() {
        assert!(strictly_more_refined(PV::BoundTo(1, 2, 3, 4), PV::BoundToType(3, 4)));
        assert!(!strictly_more_refined(PV::BoundTo(1, 2, 3, 4), PV::BoundToType(3, 5)));
        assert!(strictly_more_refined(PV::Free, PV::Defined));
        assert!(strictly_more_refined(PV::Undefined, PV::Unknown));
        assert!(!strictly_more_refined(PV::Unknown, PV::Unknown));
        assert_eq!(weakening(PV::BoundToType(1, 2)), vec![PV::BoundToType(1, 2), PV::Bound, PV::Defined]);
    }
}
