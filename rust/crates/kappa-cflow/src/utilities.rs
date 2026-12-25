//! Port of core/cflow/utilities.ml (module `Utilities`): the API of the
//! causal compression used by `Compression_main` -- the trace type, the
//! stage wrappers (`transform_trace_gen`, `lift_to_care_about_ambiguities`
//! and the stages built with them), the musical notation (blackboard)
//! helpers, the story tables, the folds with progress bars, `compress`,
//! the black list of events.
//!
//! Conventions as in [`crate::cflow_handler`]. The OCaml optional
//! arguments `?shall_we_compute` / `?shall_we_compute_profiling_information`
//! / `?print_if_zero` are dropped where every caller of KaStor gives (or
//! defaults to) the same value: `shall_we_compute` is always `we_shall`
//! (the only `false` case is `make_unambiguous` on an unambiguous trace,
//! handled by its `if`), `print_if_zero` is `we_shall` for the stages
//! wrapped by `lift_to_care_about_ambiguities` and `we_shall_not` for
//! `make_unambiguous`.
//!
//! Faithfulness points:
//! - `transform_trace_gen` compares `trace == trace'` physically: `trace'`
//!   is a fresh record, so the result is always the new pretrace with the
//!   input's ambiguity flag (and no compressed trace).
//! - `lift_to_care_about_ambiguities` ends with the ambiguity flag set
//!   after a `May_add_ambiguities` stage and keeps the stage's input flag
//!   after a `Neutral` one: fixed upstream bug UB-75 (OCaml used
//!   `handle_ambiguities effect true`, i.e. always set, so every iteration
//!   re-ran the alpha-conversion).
//! - The folds count the "failed" calls with `inc_fails a a'`, a physical
//!   comparison of the accumulators: the callbacks return a flag saying
//!   whether they returned their input unchanged (OCaml's `a == a'`).
//! - The progress bars: `fold_story_table_gen` ticks with
//!   `H.save_progress_bar` (which dumps a JSON progress message in server
//!   mode), `fold_left_with_progress_bar` with
//!   `Remanent_parameters.save_progress_bar` (no JSON).
//! - `Sys.Break` (`SIGINT` under `Sys.catch_break true`): the binary sets
//!   [`set_break`] from its signal handler; it is polled ([`check_break`])
//!   where OCaml catches it (`fold_left_with_progress_bar`, the iterations of
//!   `Compression_main`, `Utilities_expert`) and at the start of each
//!   callback of the causal fold (whose `fold_with_interruption` catches it).
//!   OCaml raises it asynchronously; only the polling points differ.
//! - `remove_obs_before` compares the trace's observable story ids with the
//!   story counters of the last stories (as in OCaml).

use crate::blackboard::{self as b, Blackboard};
use crate::blackboard_generation as pb;
use crate::causal::{self, EnrichedGrid, Grid};
use crate::cflow_handler::{self as h, Handler, Parameter};
use crate::dag;
use crate::generic_branch_and_cut_solver as s;
use crate::graph_closure;
use crate::kappa_instantiation as k;
use crate::po_cut;
use crate::priority::Priorities;
use crate::propagation_heuristics as ph;
use crate::pseudo_inverse;
use crate::stop::Stop;
use crate::story_json::{self, CurrentCompressionMode, Message};
use crate::tick_stories;
use kappa_grammar::configuration::Configuration;
use kappa_ds::json::Json;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::remanent_parameters;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_params::story_profiling::{self as sp, LogInfo, StepKind};
use kappa_trace::{SimulationInfo, Step};
use ocaml_compat::format::Arg;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// `debug_mode`
pub const DEBUG_MODE: bool = false;

/// `error_log`
pub type ErrorLog = Errors;
/// `profiling_info`
pub type ProfilingInfo = LogInfo;
/// `shall_we`
pub type ShallWe = fn(&Parameter) -> bool;
/// `step_with_side_effects`
pub type StepWithSideEffects = (Step, k::SideEffect);
/// `step_id`
pub type StepId = pb::StepId;
/// `trace_runtime_info`
pub type TraceRuntimeInfo = SimulationInfo<LogInfo>;

/// The result of a handler-style function that may raise
pub type R<T> = Result<(Errors, LogInfo, T), Exn>;

// ---------------------------------------------------------------------------
// Sys.Break

/// `SIGINT` received since the last poll
static BREAK: AtomicBool = AtomicBool::new(false);

/// A `SIGINT` arrived (called from the binary's signal handler:
/// async-signal-safe)
pub fn set_break() {
    BREAK.store(true, Ordering::SeqCst)
}

/// `Err(Sys.Break)` if a `SIGINT` arrived since the last poll
pub fn check_break() -> Result<(), Exn> {
    if BREAK.swap(false, Ordering::SeqCst) {
        Err(Exn::SysBreak)
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// traces

/// `trace`
#[derive(Debug, Clone)]
pub struct Trace {
    pub compressed_trace: Option<Vec<StepWithSideEffects>>,
    pub pretrace: Vec<Step>,
    pub with_potential_ambiguity: bool,
}

/// `we_shall`
pub fn we_shall(_: &Parameter) -> bool {
    true
}
/// `we_shall_not`
pub fn we_shall_not(_: &Parameter) -> bool {
    false
}
/// `get_pretrace_of_trace`
pub fn get_pretrace_of_trace(trace: &Trace) -> &Vec<Step> {
    &trace.pretrace
}
/// `size_of_pretrace`
pub fn size_of_pretrace(trace: &Trace) -> i64 {
    trace.pretrace.len() as i64
}
/// `may_initial_sites_be_ambiguous`
pub fn may_initial_sites_be_ambiguous(trace: &Trace) -> bool {
    trace.with_potential_ambiguity
}
/// `set_ambiguity_level`
pub fn set_ambiguity_level(trace: Trace, x: bool) -> Trace {
    Trace { with_potential_ambiguity: x, ..trace }
}

/// `get_compressed_trace`
pub fn get_compressed_trace(trace: &Trace) -> Vec<StepWithSideEffects> {
    match &trace.compressed_trace {
        Some(x) => x.clone(),
        None => trace.pretrace.iter().map(|x| (x.clone(), k::empty_side_effect())).collect(),
    }
}

/// `is_compressed_trace`
pub fn is_compressed_trace(trace: &Trace) -> bool {
    trace.compressed_trace.is_some()
}

/// `trace_of_pretrace_with_ambiguity`
pub fn trace_of_pretrace_with_ambiguity(with_ambiguity: bool, pretrace: Vec<Step>) -> Trace {
    Trace { pretrace, compressed_trace: None, with_potential_ambiguity: with_ambiguity }
}

/// `trace_of_pretrace`
pub fn trace_of_pretrace(pretrace: Vec<Step>) -> Trace {
    trace_of_pretrace_with_ambiguity(true, pretrace)
}

/// `build_compressed_trace x y`
pub fn build_compressed_trace(x: Vec<Step>, y: Vec<StepWithSideEffects>) -> Trace {
    Trace { compressed_trace: Some(y), pretrace: x, with_potential_ambiguity: false }
}

/// `get_id_of_event`
pub fn get_id_of_event(s: &Step) -> Option<i64> {
    k::get_id_of_refined_step(s)
}
/// `get_simulation_time_of_event`
pub fn get_simulation_time_of_event(s: &Step) -> Option<f64> {
    k::get_time_of_refined_step(s)
}

/// `print_pretrace parameter handler`: `"@[<v>%a@]@."` of the steps
/// (`Pp.list Pp.space (Trace.print_step ~compact:true ?env:None)`) on the
/// out channel. A printer exception escapes.
pub fn print_pretrace(parameter: &Parameter, _handler: &Handler, l: &[Step]) -> Result<(), Exn> {
    let mut res = Ok(());
    loggers::fprintf(
        h::get_out_channel(parameter),
        "@[<v>%a@]@.",
        &mut [Arg::A(&mut |f| {
            for (i, x) in l.iter().enumerate() {
                if res.is_err() {
                    return;
                }
                if i > 0 {
                    f.print_space();
                }
                res = kappa_trace::print_step(f, true, None, x).map_err(crate::exn_of_kappa_error);
            }
        })],
    );
    res
}

/// `print_trace parameter handler trace`
pub fn print_trace(parameter: &Parameter, handler: &Handler, trace: &Trace) -> Result<(), Exn> {
    print_pretrace(parameter, handler, get_pretrace_of_trace(trace))
}

/// A trace transformation: `parameter handler log_info error pretrace ->
/// (error, log_info, (pretrace', number of removed events))`
pub type StageFn<'f> = dyn FnMut(&Parameter, &Handler, LogInfo, Errors, Vec<Step>) -> R<(Vec<Step>, i64)> + 'f;

/// `transform_trace_gen f log_message debug_message profiling_event
/// parameters ~print_if_zero kappa_handler profiling_info error trace`
/// (`shall_we_compute` = `we_shall`)
#[allow(clippy::too_many_arguments)]
pub fn transform_trace_gen(
    f: &mut StageFn<'_>,
    log_message: Option<&str>,
    debug_message: &str,
    profiling_event: StepKind,
    parameters: &Parameter,
    print_if_zero: ShallWe,
    kappa_handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Trace> {
    let kasa = h::get_kasa_parameters(parameters);
    let size = size_of_pretrace(&trace);
    let (error, profiling_info) =
        sp::add_event(kasa, error, profiling_event.clone(), Some(&mut || size), profiling_info);
    let bool = if h::get_log_step(parameters) {
        match log_message {
            Some(log_message) => {
                lfprintf!(h::get_logger(parameters), "%s%s", remanent_parameters::get_prefix(kasa), log_message);
                loggers::flush_logger(h::get_logger(parameters));
                true
            }
            None => false,
        }
    } else {
        false
    };
    let ambiguity = may_initial_sites_be_ambiguous(&trace);
    let (error, profiling_info, (pretrace, n)) = f(parameters, kappa_handler, profiling_info, error, trace.pretrace)?;
    // `trace == trace'` never holds: `trace'` is a fresh record
    let trace = Trace { pretrace, compressed_trace: None, with_potential_ambiguity: ambiguity };
    if bool {
        let logger = h::get_logger(parameters);
        if n == 0 {
            if print_if_zero(parameters) {
                lfprintf!(logger, ": nothing has changed @.");
            } else {
                lfprintf!(logger, "@.");
            }
        } else if n > 0 {
            lfprintf!(logger, ": -%i events @.", n);
        } else {
            lfprintf!(logger, ": +%i events @.", -n);
        }
    }
    if h::get_debugging_mode(parameters) {
        if let Some(fmt) = loggers::formatter_of_logger(h::get_debugging_channel(parameters)) {
            fmt.printf(debug_message, &mut []);
        }
        print_trace(parameters, kappa_handler, &trace)?;
    }
    let size = size_of_pretrace(&trace);
    let (error, profiling_info) = sp::close_event(kasa, error, profiling_event, Some(&mut || size), profiling_info);
    Ok((error, profiling_info, trace))
}

/// `kind`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    MayAddAmbiguities,
    Neutral,
}

/// `handle_ambiguities kind b`
pub fn handle_ambiguities(kind: Kind, b: bool) -> bool {
    match kind {
        Kind::Neutral => b,
        Kind::MayAddAmbiguities => true,
    }
}

/// `ambiquities_precondition`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbiquitiesPrecondition {
    DoNotCare,
    RequireTheAbscenceOfAmbiguity,
}

/// `must_we_solve_ambiguity`
pub fn must_we_solve_ambiguity(_parameters: &Parameter, x: AmbiquitiesPrecondition) -> bool {
    match x {
        AmbiquitiesPrecondition::DoNotCare => false,
        AmbiquitiesPrecondition::RequireTheAbscenceOfAmbiguity => true,
    }
}

/// `monadic_lift f`: a total trace transformation as a stage
pub fn monadic_lift<'f>(f: impl Fn(Vec<Step>) -> Result<Vec<Step>, Exn> + 'f) -> Box<StageFn<'f>> {
    Box::new(move |_, _, log_info, error, t: Vec<Step>| {
        let n = t.len() as i64;
        let t2 = f(t)?;
        let d = n - t2.len() as i64;
        Ok((error, log_info, (t2, d)))
    })
}

/// `disambiguate` (= `transform_trace_gen (monadic_lift K.disambiguate)
/// ...`)
fn disambiguate(
    parameters: &Parameter,
    print_if_zero: ShallWe,
    kappa_handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Trace> {
    transform_trace_gen(
        &mut *monadic_lift(|t| Ok(k::disambiguate(t))),
        Some("\t- alpha-conversion"),
        "Trace after having renames agents:\n",
        StepKind::AgentIdsDisambiguation,
        parameters,
        print_if_zero,
        kappa_handler,
        profiling_info,
        error,
        trace,
    )
}

/// `make_unambiguous parameters kappa_handler profiling_info error trace`
/// (`print_if_zero` = `we_shall_not`)
pub fn make_unambiguous(
    parameters: &Parameter,
    kappa_handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Trace> {
    if may_initial_sites_be_ambiguous(&trace) {
        let (error, profiling_info, trace) =
            disambiguate(parameters, we_shall_not, kappa_handler, profiling_info, error, trace)?;
        Ok((error, profiling_info, set_ambiguity_level(trace, false)))
    } else {
        Ok((error, profiling_info, trace))
    }
}

/// A stage of `lift_to_care_about_ambiguities (transform_trace_gen f
/// log_message debug_message event) requirement effect`
pub struct Lifted<'a> {
    pub log_message: Option<&'a str>,
    pub debug_message: &'a str,
    pub event: StepKind,
    pub requirement: AmbiquitiesPrecondition,
    pub effect: Kind,
}

/// `lift_to_care_about_ambiguities (transform_trace_gen f ...) requirement
/// effect parameters kappa_handler profiling_info error trace`
pub fn lift_to_care_about_ambiguities(
    f: &mut StageFn<'_>,
    stage: Lifted<'_>,
    parameters: &Parameter,
    kappa_handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Trace> {
    let (error, profiling_info, trace) = if must_we_solve_ambiguity(parameters, stage.requirement) {
        make_unambiguous(parameters, kappa_handler, profiling_info, error, trace)?
    } else {
        (error, profiling_info, trace)
    };
    let (error, log_info, trace) = transform_trace_gen(
        f,
        stage.log_message,
        stage.debug_message,
        stage.event,
        parameters,
        we_shall,
        kappa_handler,
        profiling_info,
        error,
        trace,
    )?;
    // UB-75 (fixed; dev/oracle/known_diffs/UB-75.patch): `trace` carries the
    // stage's input flag (`transform_trace_gen`); a Neutral stage keeps it
    let b = may_initial_sites_be_ambiguous(&trace);
    let trace = set_ambiguity_level(trace, handle_ambiguities(stage.effect, b));
    Ok((error, log_info, trace))
}

/// `split_init`
pub fn split_init(parameters: &Parameter, kappa_handler: &Handler, log_info: LogInfo, error: Errors, trace: Trace) -> R<Trace> {
    lift_to_care_about_ambiguities(
        &mut *monadic_lift(k::split_init),
        Lifted {
            log_message: Some("\t- splitting initial events"),
            debug_message: "Trace after having split initial events:\n",
            event: StepKind::DecomposeInitialState,
            requirement: AmbiquitiesPrecondition::DoNotCare,
            effect: Kind::Neutral,
        },
        parameters,
        kappa_handler,
        log_info,
        error,
        trace,
    )
}

/// `cut`
pub fn cut(parameters: &Parameter, kappa_handler: &Handler, log_info: LogInfo, error: Errors, trace: Trace) -> R<Trace> {
    lift_to_care_about_ambiguities(
        &mut |p, hd, l, e, t| Ok(po_cut::cut(p, hd, l, e, t)),
        Lifted {
            log_message: Some("\t- cutting concurrent events"),
            debug_message: "Trace after having removed concurrent events:\n",
            event: StepKind::PartialOrderReduction,
            requirement: AmbiquitiesPrecondition::RequireTheAbscenceOfAmbiguity,
            effect: Kind::Neutral,
        },
        parameters,
        kappa_handler,
        log_info,
        error,
        trace,
    )
}

/// `on_the_fly_cut_state`
pub type OnTheFlyCutState = po_cut::OnTheFlyState;

/// `on_the_fly_cut_init`
pub fn on_the_fly_cut_init() -> OnTheFlyCutState {
    po_cut::init_cut()
}
/// `on_the_fly_cut_step`
pub fn on_the_fly_cut_step(state: OnTheFlyCutState, step: Step) -> OnTheFlyCutState {
    po_cut::cut_step(state, step)
}
/// `on_the_fly_cut_finalize`
pub fn on_the_fly_cut_finalize(cut_state: OnTheFlyCutState) -> Vec<Step> {
    po_cut::finalize_cut(cut_state).0
}
/// `cut_rev_trace`
pub fn cut_rev_trace(rev_trace: Vec<Step>) -> Vec<Step> {
    let mut state = on_the_fly_cut_init();
    for x in rev_trace {
        state = on_the_fly_cut_step(state, x);
    }
    on_the_fly_cut_finalize(state)
}

/// The first `remove_obs_before`: drop the observable hits of story id
/// `< last_eid` up to the first one `>= last_eid`
fn remove_obs_before_aux(last_eid: i64, trace: Vec<Step>) -> (Vec<Step>, i64) {
    let mut score = 0;
    let mut output = Vec::with_capacity(trace.len());
    let mut it = trace.into_iter();
    while let Some(t) = it.next() {
        if kappa_trace::step_is_obs(&t) {
            match kappa_trace::simulation_info_of_step(&t) {
                None => output.push(t),
                Some(x) => {
                    if x.story_id() >= last_eid {
                        output.push(t);
                        output.extend(it);
                        return (output, score);
                    } else {
                        score += 1;
                    }
                }
            }
        } else {
            output.push(t)
        }
    }
    (output, score)
}

/// `remove_obs_before parameter handler log_info error last_info trace`
pub fn remove_obs_before(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    last_info: Option<&[TraceRuntimeInfo]>,
    trace: Trace,
) -> R<Trace> {
    match last_info {
        None => Ok((error, log_info, trace)),
        Some(l) => {
            let last = l.iter().fold(0, |result, x| result.max(x.story_id()));
            lift_to_care_about_ambiguities(
                &mut |_, _, log_info, error, t| Ok((error, log_info, remove_obs_before_aux(last, t))),
                Lifted {
                    log_message: Some("\t- Removing already visited observable hits"),
                    debug_message: "Trace after having removed seen observable hits\n",
                    event: StepKind::PartialOrderReduction,
                    requirement: AmbiquitiesPrecondition::DoNotCare,
                    effect: Kind::Neutral,
                },
                parameter,
                handler,
                log_info,
                error,
                trace,
            )
        }
    }
}

/// `fill_siphon`
pub fn fill_siphon(parameters: &Parameter, kappa_handler: &Handler, log_info: LogInfo, error: Errors, trace: Trace) -> R<Trace> {
    lift_to_care_about_ambiguities(
        &mut *monadic_lift(k::fill_siphon),
        Lifted {
            log_message: Some("\t- detecting siphons"),
            debug_message: "Trace after having detected siphons:\n",
            event: StepKind::SiphonDetection,
            requirement: AmbiquitiesPrecondition::RequireTheAbscenceOfAmbiguity,
            effect: Kind::MayAddAmbiguities,
        },
        parameters,
        kappa_handler,
        log_info,
        error,
        trace,
    )
}

/// `List_util.remove_suffix_after_last_occurrence Trace.step_is_obs`
pub fn remove_suffix_after_last_obs(mut t: Vec<Step>) -> Vec<Step> {
    let last = t.iter().rposition(kappa_trace::step_is_obs);
    t.truncate(last.map_or(0, |i| i + 1));
    t
}

/// `remove_events_after_last_obs`
pub fn remove_events_after_last_obs(
    parameters: &Parameter,
    kappa_handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Trace> {
    lift_to_care_about_ambiguities(
        &mut *monadic_lift(|t| Ok(remove_suffix_after_last_obs(t))),
        Lifted {
            log_message: Some("\t- removing events occurring after the last observable"),
            debug_message: "Trace after having removed the events after the last observable",
            event: StepKind::RemoveEventsAfterLastObservable,
            requirement: AmbiquitiesPrecondition::DoNotCare,
            effect: Kind::Neutral,
        },
        parameters,
        kappa_handler,
        log_info,
        error,
        trace,
    )
}

/// `remove_pseudo_inverse_events`
pub fn remove_pseudo_inverse_events(
    parameters: &Parameter,
    kappa_handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Trace> {
    lift_to_care_about_ambiguities(
        &mut pseudo_inverse::cut,
        Lifted {
            log_message: Some("\t- detecting pseudo inverse events"),
            debug_message: "Trace after having removed pseudo inverse events:\n",
            event: StepKind::PseudoInverseDeletion,
            requirement: AmbiquitiesPrecondition::DoNotCare,
            effect: Kind::Neutral,
        },
        parameters,
        kappa_handler,
        log_info,
        error,
        trace,
    )
}

// ---------------------------------------------------------------------------
// grids, musical notation

/// `cflow_grid`
pub type CflowGrid = Grid;
/// `enriched_cflow_grid`
pub type EnrichedCflowGrid = EnrichedGrid;
/// `musical_grid`
pub type MusicalGrid = Blackboard;

/// `story_table`
#[derive(Debug, Clone)]
pub struct StoryTable {
    pub story_counter: i64,
    pub story_list: dag::StoryTable,
}

/// `count_stories`
pub fn count_stories(story_table: &StoryTable) -> i64 {
    dag::count_stories(&story_table.story_list)
}

/// `observable_hit`
#[derive(Debug, Clone)]
pub struct ObservableHit {
    pub list_of_actions: ph::UpdateOrderList,
    pub list_of_events: Vec<StepId>,
    pub runtime_info: Option<SimulationInfo<()>>,
}

/// `get_event_list_from_observable_hit`
pub fn get_event_list_from_observable_hit(a: &ObservableHit) -> &[StepId] {
    &a.list_of_events
}
/// `get_runtime_info_from_observable_hit`
pub fn get_runtime_info_from_observable_hit(a: &ObservableHit) -> Option<&SimulationInfo<()>> {
    a.runtime_info.as_ref()
}
/// `error_init`
pub fn error_init() -> Errors {
    ewp::empty_exceptions_caught_and_uncaught()
}

/// `extract_observable_hits_from_musical_notation`
pub fn extract_observable_hits_from_musical_notation(
    a: &Parameter,
    b_: &Handler,
    profiling_info: LogInfo,
    c: Errors,
    d: &Blackboard,
) -> (Errors, LogInfo, Vec<ObservableHit>) {
    let (error, profiling_info, l) = ph::forced_events(a, b_, profiling_info, c, d);
    let l = l
        .into_iter()
        .map(|(a, b, c)| ObservableHit { list_of_actions: a, list_of_events: b, runtime_info: c })
        .collect();
    (error, profiling_info, l)
}

/// `extract_observable_hit_from_musical_notation` (`Failure` unless there
/// is exactly one story)
pub fn extract_observable_hit_from_musical_notation(
    a: &Parameter,
    b_: &Handler,
    profiling_info: LogInfo,
    c: Errors,
    string: &str,
    d: &Blackboard,
) -> R<ObservableHit> {
    let (error, profiling_info, mut l) = ph::forced_events(a, b_, profiling_info, c, d);
    match l.len() {
        1 => match l.pop() {
            Some((a, b, c)) => {
                Ok((error, profiling_info, ObservableHit { list_of_actions: a, list_of_events: b, runtime_info: c }))
            }
            None => Err(Exn::Failure(format!("{string} no story"))),
        },
        0 => Err(Exn::Failure(format!("{string} no story"))),
        _ => Err(Exn::Failure(format!("{string} several stories"))),
    }
}

/// `translate p h profiling_info e b list`
pub fn translate(
    p: &Parameter,
    hd: &Handler,
    profiling_info: LogInfo,
    e: Errors,
    b_: &Blackboard,
    list: &[StepId],
) -> (Errors, LogInfo, Trace) {
    let (error, profiling_info, (list, _)) = s::translate(p, hd, profiling_info, e, b_, list);
    (error, profiling_info, trace_of_pretrace(list))
}

/// `causal_prefix_of_an_observable_hit parameter handler profiling_info
/// error string blackboard enriched_grid observable_id`
#[allow(clippy::too_many_arguments)]
pub fn causal_prefix_of_an_observable_hit(
    parameter: &Parameter,
    handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    string: &str,
    blackboard: &Blackboard,
    enriched_grid: &EnrichedGrid,
    observable_id: &ObservableHit,
) -> R<Trace> {
    let eid = match get_event_list_from_observable_hit(observable_id) {
        [a] => *a,
        [] => return Err(Exn::Failure(format!("no observable in that story{string}"))),
        _ => return Err(Exn::Failure(format!("several observables in that story{string}"))),
    };
    let event_id_list = graph_closure::get_list_in_increasing_order_with_last_event(
        pb::int_of_step_id(pb::inc_step_id(eid)),
        &enriched_grid.prec_star,
    )?;
    let list: Vec<StepId> = event_id_list.into_iter().map(pb::step_id_of_int).collect();
    Ok(translate(parameter, handler, profiling_info, error, blackboard, &list))
}

/// `export_musical_grid_to_xls`
#[allow(clippy::too_many_arguments)]
pub fn export_musical_grid_to_xls(
    a: &Parameter,
    b_: &Handler,
    p: LogInfo,
    c: Errors,
    d: &str,
    e: i64,
    f: i64,
    g: &Blackboard,
) -> R<()> {
    b::export_blackboard_to_xls(a, b_, p, c, d, e, f, g)
}

/// `print_musical_grid`
pub fn print_musical_grid(a: &Parameter, b_: &Handler, p: LogInfo, c: Errors, d: &Blackboard) -> (Errors, LogInfo, ()) {
    b::print_blackboard(a, b_, p, c, d)
}

/// `create_story_table parameters handler profiling_info error`
pub fn create_story_table(parameters: &Parameter, handler: &Handler, profiling_info: LogInfo, error: Errors) -> R<StoryTable> {
    let (error, profiling_info, init) = dag::init_table(parameters, handler, profiling_info, error)?;
    Ok((error, profiling_info, StoryTable { story_counter: 1, story_list: init }))
}

/// `tick_opt parameter bar`
fn tick_opt(parameter: &Parameter, bar: Option<(Logger, kappa_params::remanent_parameters_sig::ProgressBar)>) -> Result<Option<(Logger, kappa_params::remanent_parameters_sig::ProgressBar)>, Exn> {
    match bar {
        None => Ok(None),
        Some((logger, bar)) => {
            let bar = tick_stories::tick_stories(&logger, &Configuration::default(), &|x| h::save_progress_bar(parameter, x), bar)?;
            Ok(Some((logger, bar)))
        }
    }
}

/// `close_progress_bar_opt logger`
fn close_progress_bar_opt(logger: &Logger) {
    loggers::print_newline(logger)
}

/// `print_fails logger s n`
fn print_fails(logger: &Logger, s: &str, n: i64) {
    match n {
        0 => {}
        1 => lfprintf!(logger, "@.\t 1 %s has failed@.", s),
        _ => lfprintf!(logger, "@.\t %i %ss have failed@.", n, s),
    }
}

/// `inc_fails a a' b` (`same` = OCaml's `a == a'`)
fn inc_fails(same: bool, b: i64) -> i64 {
    if same {
        b + 1
    } else {
        b
    }
}

/// The callback of the story-table folds: `parameter handler log_info
/// error trace info a -> (error, log_info, a', a' == a)`
pub type StoryFoldF<'f, A> =
    dyn FnMut(&Parameter, &Handler, LogInfo, Errors, Trace, Vec<TraceRuntimeInfo>, A) -> Result<(Errors, LogInfo, A, bool), Exn> + 'f;

/// `fold_story_table_gen logger parameter handler profiling_info error s f
/// l a`
#[allow(clippy::too_many_arguments)]
pub fn fold_story_table_gen<A: Clone>(
    logger: &Logger,
    parameter: &Parameter,
    handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    s_: &str,
    f: &mut StoryFoldF<'_, A>,
    l: &StoryTable,
    a: A,
) -> R<A> {
    let n_stories_input = count_stories(l);
    let bar = tick_stories::tick_stories(
        logger,
        &Configuration::default(),
        &|x| h::save_progress_bar(parameter, x),
        (false, 0, 0, n_stories_input),
    )?;
    let progress_bar = Some((logger.clone(), bar));
    type Acc<A> = (i64, Option<(Logger, kappa_params::remanent_parameters_sig::ProgressBar)>, A, i64);
    let mut g = |parameter: &Parameter,
                 handler: &Handler,
                 profiling_info: LogInfo,
                 error: Errors,
                 story: &Rc<Vec<Step>>,
                 info: &dag::StoryInfo,
                 (k, progress_bar, a, n_fails): Acc<A>|
     -> R<Acc<A>> {
        let kasa = h::get_kasa_parameters(parameter);
        let event = StepKind::Story(k);
        let (error, profiling_info) = sp::add_event(kasa, error, event.clone(), None, profiling_info);
        let (error, profiling_info, a2, same) = f(
            parameter,
            handler,
            profiling_info,
            error,
            trace_of_pretrace_with_ambiguity(false, story.as_ref().clone()),
            info.clone(),
            a,
        )?;
        let progress_bar = tick_opt(parameter, progress_bar)?;
        let n_fails = inc_fails(same, n_fails);
        let (error, profiling_info) = sp::close_event(kasa, error, event, None, profiling_info);
        Ok((error, profiling_info, (k + 1, progress_bar, a2, n_fails)))
    };
    let (error, profiling_info, (_, _, a, n_fails)) =
        dag::fold_table(parameter, handler, profiling_info, error, &mut g, &l.story_list, (1, progress_bar, a, 0))?;
    close_progress_bar_opt(logger);
    print_fails(&parameter.logger_err, s_, n_fails);
    Ok((error, profiling_info, a))
}

/// `fold_story_table_with_progress_bar parameter handler profiling_info
/// error s f l a`
#[allow(clippy::too_many_arguments)]
pub fn fold_story_table_with_progress_bar<A: Clone>(
    parameter: &Parameter,
    handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    s_: &str,
    f: &mut StoryFoldF<'_, A>,
    l: &StoryTable,
    a: A,
) -> R<A> {
    let logger = h::get_logger(parameter).clone();
    fold_story_table_gen(&logger, parameter, handler, profiling_info, error, s_, f, l, a)
}

/// `fold_story_table_without_progress_bar`
#[allow(clippy::too_many_arguments)]
pub fn fold_story_table_without_progress_bar<A: Clone>(
    parameter: &Parameter,
    handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    s_: &str,
    f: &mut StoryFoldF<'_, A>,
    l: &StoryTable,
    a: A,
) -> R<A> {
    fold_story_table_gen(&loggers::dummy_txt_logger(), parameter, handler, profiling_info, error, s_, f, l, a)
}

/// `get_counter`
pub fn get_counter(story_list: &StoryTable) -> i64 {
    story_list.story_counter
}
/// `get_stories`
pub fn get_stories(story_list: &StoryTable) -> &dag::StoryTable {
    &story_list.story_list
}

/// `build_grid parameter handler computation_info error trace bool`
fn build_grid(
    parameter: &Parameter,
    handler: &Handler,
    computation_info: LogInfo,
    error: Errors,
    trace: &[StepWithSideEffects],
    bool: bool,
) -> R<Grid> {
    let kasa = h::get_kasa_parameters(parameter);
    let (error, computation_info) = sp::add_event(kasa, error, StepKind::BuildGrid, None, computation_info);
    let grid = k::build_grid(trace, bool, handler)?;
    let (error, computation_info) = sp::close_event(kasa, error, StepKind::BuildGrid, None, computation_info);
    Ok((error, computation_info, grid))
}

/// `store_trace parameter handler computation_info error trace obs_info
/// story_table`
pub fn store_trace(
    parameter: &Parameter,
    handler: &Handler,
    computation_info: LogInfo,
    error: Errors,
    trace: Trace,
    obs_info: Vec<TraceRuntimeInfo>,
    story_table: StoryTable,
) -> R<StoryTable> {
    let kasa = h::get_kasa_parameters(parameter);
    let (error, computation_info) = sp::add_event(kasa, error, StepKind::StoreTrace, None, computation_info);
    let trace2 = get_compressed_trace(&trace);
    let bool = !is_compressed_trace(&trace);
    let pretrace = trace.pretrace;
    let (error, computation_info, grid) = build_grid(parameter, handler, computation_info, error, &trace2, bool)?;
    let computation_info = sp::set_grid_generation(computation_info);
    let copy = sp::copy(&computation_info);
    let story_info: dag::StoryInfo = obs_info.iter().map(|x| x.update_profiling_info(copy.clone())).collect();
    let (error, computation_info, story_list) = dag::add_story(
        parameter,
        handler,
        computation_info,
        error,
        Rc::new(grid),
        Rc::new(pretrace),
        story_info,
        story_table.story_list,
    )?;
    let story_table = StoryTable { story_list, story_counter: story_table.story_counter + 1 };
    let (error, computation_info) = sp::close_event(kasa, error, StepKind::StoreTrace, None, computation_info);
    Ok((error, computation_info, story_table))
}

/// `flatten_story_table parameter handler log_info error story_table`
pub fn flatten_story_table(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    story_table: StoryTable,
) -> R<StoryTable> {
    let (error, log_info, list) = dag::hash_list(parameter, handler, log_info, error, story_table.story_list)?;
    Ok((error, log_info, StoryTable { story_list: list, story_counter: story_table.story_counter }))
}

/// `compress ?heuristic parameter handler log_info error trace`
pub fn compress(
    heuristic: Option<&Priorities>,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Vec<Trace>> {
    match parameter.current_compression_mode {
        None => Ok((error, log_info, vec![trace])),
        Some(CurrentCompressionMode::Causal) => {
            if h::is_server_mode(parameter) && h::is_server_channel_on(parameter) {
                h::push_json(
                    parameter,
                    Message::Phase(story_json::Phase::Inprogress, "Start one causal compression".to_string()),
                );
            }
            let (error, log_info, trace) = cut(parameter, handler, log_info, error, trace)?;
            Ok((error, log_info, vec![trace]))
        }
        Some(mode @ (CurrentCompressionMode::Weak | CurrentCompressionMode::Strong)) => {
            let (event, s_) = match mode {
                CurrentCompressionMode::Weak => (StepKind::WeakCompression, "Start one weak compression"),
                _ => (StepKind::StrongCompression, "Start one strong compression"),
            };
            if h::is_server_mode(parameter) && h::is_server_channel_on(parameter) {
                h::push_json(parameter, Message::Phase(story_json::Phase::Inprogress, s_.to_string()));
            }
            let kasa = h::get_kasa_parameters(parameter);
            let size = size_of_pretrace(&trace);
            let (error, log_info) = sp::add_event(kasa, error, event.clone(), Some(&mut || size), log_info);
            let event_list = get_pretrace_of_trace(&trace);
            let (error, log_info, blackboard) = b::import(heuristic, parameter, handler, log_info, error, event_list)?;
            let (error, log_info, list) = ph::forced_events(parameter, handler, log_info, error, &blackboard);
            let list_order = match list.first() {
                Some((list_order, _, _)) => list_order.clone(),
                None => Default::default(),
            };
            let (error, log_info, (blackboard, output, list)) =
                s::compress(parameter, handler, log_info, error, blackboard, list_order)?;
            // List.rev_map
            let list: Vec<Trace> = list
                .into_iter()
                .rev()
                .map(|pretrace| {
                    let event_list = s::translate_result(&pretrace);
                    let event_list = k::clean_events(event_list);
                    build_compressed_trace(event_list, pretrace)
                })
                .collect();
            let log_info = sp::set_story_research_time(log_info);
            let (error, log_info) = sp::close_event(kasa, error, event, Some(&mut || size), log_info);
            let (error, ()) = if b::is_failed(output) {
                exception::warn(kasa, error, ("core/cflow/utilities.ml", 692), "One compression has failed", Exn::Exit, ())
            } else {
                (error, ())
            };
            let error = if DEBUG_MODE {
                lfprintf!(&parameter.logger_err, "\t\t * result");
                if b::is_failed(output) {
                    let (error, _log_info, ()) =
                        b::export_blackboard_to_xls(parameter, handler, log_info.clone(), error, "FAIL", 0, 0, &blackboard)?;
                    lfprintf!(&parameter.logger_err, "Fail_to_compress");
                    error
                } else {
                    lfprintf!(&parameter.logger_err, "Succeed_to_compress");
                    error
                }
            } else {
                error
            };
            Ok((error, log_info, list))
        }
    }
}

/// `strongly_compress ?heuristic parameter handler log_info error trace`
pub fn strongly_compress(
    heuristic: Option<&Priorities>,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Vec<Trace>> {
    compress(heuristic, &h::set_compression_strong(parameter), handler, log_info, error, trace)
}

/// `weakly_compress ?heuristic parameter handler log_info error trace`
pub fn weakly_compress(
    heuristic: Option<&Priorities>,
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    trace: Trace,
) -> R<Vec<Trace>> {
    compress(heuristic, &h::set_compression_weak(parameter), handler, log_info, error, trace)
}

/// `convert_trace_into_grid trace handler`
pub fn convert_trace_into_grid(trace: &Trace, handler: &Handler) -> Result<Grid, Exn> {
    let event_list = get_compressed_trace(trace);
    k::build_grid(&event_list, !is_compressed_trace(trace), handler)
}

/// `convert_trace_into_musical_notation parameters kappa_handler
/// profiling_info error trace`
pub fn convert_trace_into_musical_notation(
    parameters: &Parameter,
    kappa_handler: &Handler,
    profiling_info: LogInfo,
    error: Errors,
    trace: &Trace,
) -> R<Blackboard> {
    b::import(None, parameters, kappa_handler, profiling_info, error, get_pretrace_of_trace(trace))
}

/// `enrich_grid_with_transitive_closure config logger handler log_info
/// error grid`
fn enrich_grid_with_transitive_closure(
    config: &graph_closure::Config,
    logger: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    grid: &Grid,
) -> R<EnrichedGrid> {
    causal::enrich_grid(h::get_kasa_parameters(logger), handler, log_info, error, config, grid)
}

/// `enrich_grid_with_transitive_past_of_observables_with_a_progress_bar`
pub fn enrich_grid_with_transitive_past_of_observables_with_a_progress_bar(
    logger: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    grid: &Grid,
) -> R<EnrichedGrid> {
    enrich_grid_with_transitive_closure(&graph_closure::CONFIG_BIG_GRAPH_WITH_PROGRESS_BAR, logger, handler, log_info, error, grid)
}

/// `enrich_grid_with_transitive_past_of_observables_without_a_progress_bar`
pub fn enrich_grid_with_transitive_past_of_observables_without_a_progress_bar(
    logger: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    grid: &Grid,
) -> R<EnrichedGrid> {
    enrich_grid_with_transitive_closure(
        &graph_closure::CONFIG_BIG_GRAPH_WITHOUT_PROGRESS_BAR,
        logger,
        handler,
        log_info,
        error,
        grid,
    )
}

/// `enrich_grid_with_transitive_past_of_each_node_without_a_progress_bar`
/// (the small-graph configuration)
pub fn enrich_grid_with_transitive_past_of_each_node_without_a_progress_bar(
    logger: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    grid: &Grid,
) -> R<EnrichedGrid> {
    enrich_grid_with_transitive_closure(&graph_closure::CONFIG_SMALL_GRAPH, logger, handler, log_info, error, grid)
}

/// `sort_story_list`
pub fn sort_story_list(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    table: &dag::StoryTable,
) -> R<Vec<dag::SortedStory>> {
    dag::sort_list(parameter, handler, log_info, error, table)
}

/// `export_story_table parameter handler log_info error x`
pub fn export_story_table(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    x: &StoryTable,
) -> R<Vec<dag::SortedStory>> {
    sort_story_list(parameter, handler, log_info, error, get_stories(x))
}

/// `has_obs`
pub fn has_obs(x: &Trace) -> bool {
    get_pretrace_of_trace(x).iter().any(kappa_trace::step_is_obs)
}

/// The callback of `fold_left_with_progress_bar`: `parameter handler
/// log_info error a x -> (error, log_info, a', a' == a)`
pub type FoldLeftF<'f, A, B> =
    dyn FnMut(&Parameter, &Handler, LogInfo, Errors, A, &B) -> Result<(Errors, LogInfo, A, bool), Exn> + 'f;

/// `fold_left_with_progress_bar ?event parameter handler
/// profiling_information error f a list`. `Sys.Break` is polled before
/// each call of `f`: it stops the fold with the accumulator so far.
#[allow(clippy::too_many_arguments)]
pub fn fold_left_with_progress_bar<A, B>(
    event: StepKind,
    parameter: &Parameter,
    handler: &Handler,
    profiling_information: LogInfo,
    error: Errors,
    f: &mut FoldLeftF<'_, A, B>,
    a: A,
    list: &[B],
) -> R<A> {
    let kasa = h::get_kasa_parameters(parameter);
    let n = list.len() as i64;
    let (string, (error, profiling_information)) = if sp::is_dummy(&event) {
        (String::new(), (error, profiling_information))
    } else {
        (
            sp::string_of_step_kind(&event),
            sp::add_event(kasa, error, event.clone(), Some(&mut || n), profiling_information),
        )
    };
    let save = |x| remanent_parameters::save_progress_bar(kasa, x);
    let mut bar = tick_stories::tick_stories(h::get_logger(parameter), &Configuration::default(), &save, (false, 0, 0, n))?;
    let (mut error, mut profiling_information, mut k, mut a, mut n_fail) = (error, profiling_information, 1i64, a, 0i64);
    for x in list {
        let ev = StepKind::Story(k);
        let (e, l) = sp::add_event(kasa, error, ev.clone(), None, profiling_information);
        if check_break().is_err() {
            // `with Sys.Break -> None`
            let (e, l) = sp::close_event(kasa, e, ev, None, l);
            error = e;
            profiling_information = l;
            break;
        }
        let (e, l, a2, same) = f(parameter, handler, l, e, a, x)?;
        bar = tick_stories::tick_stories(h::get_logger(parameter), &Configuration::default(), &save, bar)?;
        n_fail = inc_fails(same, n_fail);
        let (e, l) = sp::close_event(kasa, e, ev, None, l);
        error = e;
        profiling_information = l;
        a = a2;
        k += 1;
    }
    close_progress_bar_opt(h::get_logger(parameter));
    let (error, profiling_information) = if sp::is_dummy(&event) {
        (error, profiling_information)
    } else {
        sp::close_event(kasa, error, event, None, profiling_information)
    };
    print_fails(&parameter.logger_err, &string, n_fail);
    Ok((error, profiling_information, a))
}

/// The callback of the causal fold: `parameter handler log_info error
/// trace info a -> (error, log_info, Stop.success a' | Stop.stop b)`
pub type CausalFoldF<'f, A, B> =
    dyn FnMut(&Parameter, &Handler, LogInfo, Errors, Trace, Vec<TraceRuntimeInfo>, A) -> R<Stop<A, B>> + 'f;

/// `fold_over_the_causal_past_of_observables_with_a_progress_bar parameter
/// handler log_info error log_step debug_mode counter f t a`: the stop
/// value carries the story counter it stopped at.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fold_over_the_causal_past_of_observables_with_a_progress_bar<A: Clone, B>(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    log_step: &dyn Fn(&Parameter) -> bool,
    debug_mode: &dyn Fn(&Parameter) -> bool,
    counter: i64,
    f: &mut CausalFoldF<'_, A, B>,
    t: &Trace,
    a: A,
) -> R<Stop<A, (B, i64)>> {
    let kasa = h::get_kasa_parameters(parameter);
    if log_step(parameter) {
        lfprintf!(h::get_logger(parameter), "%s\t- blackboard generation @.", remanent_parameters::get_prefix(kasa));
    }
    let (error, log_info, blackboard) = convert_trace_into_musical_notation(parameter, handler, log_info, error, t)?;
    let (error, log_info, list) =
        extract_observable_hits_from_musical_notation(parameter, handler, log_info, error, &blackboard);
    let n_stories = list.len() as i64;
    if log_step(parameter) {
        lfprintf!(
            h::get_logger(parameter),
            "%s\t- computing causal past of each observed events (%i)@.",
            remanent_parameters::get_prefix(kasa),
            n_stories
        );
    }
    if debug_mode(parameter) {
        lfprintf!(h::get_logger(parameter), "%s\t\t* causal compression ", remanent_parameters::get_prefix(kasa));
    }
    let log_info = sp::set_start_compression(log_info);
    let grid = convert_trace_into_grid(t, handler)?;
    // `List.rev list`, walked through by index
    let list: Vec<ObservableHit> = list.into_iter().rev().collect();
    let mut cb = |parameter2: &Parameters,
                  handler: &Handler,
                  log_info: LogInfo,
                  error: Errors,
                  observable_hit: i64,
                  causal_past: &kappa_params::plist::PList<i64>,
                  (counter, idx, a): (i64, usize, A)|
     -> R<Stop<(i64, usize, A), (B, i64)>> {
        let Some(head) = list.get(idx) else {
            return Ok((error, log_info, Stop::Success((counter, idx, a))));
        };
        check_break()?;
        let (error, log_info) = sp::add_event(parameter2, error, StepKind::Story(counter), None, log_info);
        let observable_id = head;
        let log_info = sp::reset_log(log_info);
        if debug_mode(parameter) {
            lfprintf!(h::get_logger(parameter), "%s\t\t* causal compression ", remanent_parameters::get_prefix(kasa));
        }
        // List.rev_map step_id_of_int (observable_hit :: causal_past)
        let mut ids: Vec<StepId> = causal_past.iter().map(|x| pb::step_id_of_int(*x)).collect();
        ids.reverse();
        ids.push(pb::step_id_of_int(observable_hit));
        let (error, log_info, trace) = translate(parameter, handler, log_info, error, &blackboard, &ids);
        let info = match get_runtime_info_from_observable_hit(observable_id) {
            None => Vec::new(),
            Some(info) => {
                let info = SimulationInfo { story_id: counter, ..*info };
                vec![info.update_profiling_info(log_info.clone())]
            }
        };
        let (error, log_info, a) = f(parameter, handler, log_info, error, trace, info, a)?;
        let (error, log_info) = sp::close_event(parameter2, error, StepKind::Story(counter), None, log_info);
        let next = match a {
            Stop::Success(a) => Stop::Success((counter + 1, idx + 1, a)),
            Stop::Stop(b) => Stop::Stop((b, counter)),
        };
        Ok((error, log_info, next))
    };
    let output = causal::fold_over_causal_past_of_obs(
        kasa,
        handler,
        log_info,
        error,
        &graph_closure::CONFIG_BIG_GRAPH_WITH_PROGRESS_BAR,
        &grid,
        &mut cb,
        (counter, 0, a),
    )?;
    Ok(match output {
        Stop::Success((error, log_info, (_, _, a))) => (error, log_info, Stop::Success(a)),
        Stop::Stop((error, log_info, (a, counter))) => (error, log_info, Stop::Stop((a, counter))),
    })
}

/// `copy_log_info`
pub fn copy_log_info(l: &LogInfo) -> LogInfo {
    sp::copy(l)
}

/// `canonical_form`
pub type CanonicalForm = dag::CanonicalForm;

/// `compare_canonical_form`
pub fn compare_canonical_form(x: &CanonicalForm, y: &CanonicalForm) -> std::cmp::Ordering {
    dag::compare_canonic(x, y)
}

/// `compute_canonical_form parameter handler log_info error trace`
pub fn compute_canonical_form(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    trace: &Trace,
) -> R<CanonicalForm> {
    let grid = convert_trace_into_grid(trace, handler)?;
    let (error, log_info, graph) = dag::graph_of_grid(parameter, handler, log_info, error, &grid)?;
    let (error, log_info, canonic) = dag::canonicalize(parameter, handler, log_info, error, &graph);
    Ok((error, log_info, canonic))
}

// ---------------------------------------------------------------------------
// black lists

/// `Event`: the events of a trace keyed by their event id (`'a t = 'a
/// array`; shared by `Rc`, copied on write)
pub struct Event;

impl crate::black_list::Event for Event {
    type Event = Step;
    type Eid = i64;
    type T<A: Clone> = Rc<Vec<A>>;

    fn key_of_event(event: &Step) -> Option<i64> {
        if (kappa_trace::step_is_rule(event) || kappa_trace::step_is_pert(event)) && !kappa_trace::has_creation_of_step(event)
        {
            get_id_of_event(event)
        } else {
            None
        }
    }

    fn init<A: Clone>(n: usize, a: A) -> Rc<Vec<A>> {
        Rc::new(vec![a; n])
    }

    fn set<A: Clone>(mut t: Rc<Vec<A>>, eid: i64, a: A) -> Result<Rc<Vec<A>>, Exn> {
        let v = Rc::make_mut(&mut t);
        match usize::try_from(eid).ok().and_then(|i| v.get_mut(i)) {
            Some(x) => {
                *x = a;
                Ok(t)
            }
            None => Err(Exn::InvalidArgument("index out of bounds".into())),
        }
    }

    fn get<A: Clone>(t: &Rc<Vec<A>>, eid: i64) -> Result<A, Exn> {
        match usize::try_from(eid).ok().and_then(|i| t.get(i)) {
            Some(x) => Ok(x.clone()),
            None => Err(Exn::InvalidArgument("index out of bounds".into())),
        }
    }
}

/// `black_list` (`BlackList.t`)
pub type BlackList = crate::black_list::Make<Event>;

impl Clone for BlackList {
    fn clone(&self) -> Self {
        crate::black_list::Make(self.0.clone())
    }
}

/// `create_black_list n` (`Array.make`: `Invalid_argument` if negative)
pub fn create_black_list(n: i64) -> Result<BlackList, Exn> {
    match usize::try_from(n) {
        Ok(n) => Ok(BlackList::init(n)),
        Err(_) => Err(Exn::InvalidArgument("Array.make".into())),
    }
}

/// `black_list parameter handler log_info error trace blacklist`
pub fn black_list(
    _parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    trace: &Trace,
    blacklist: BlackList,
) -> R<BlackList> {
    let mut blacklist = blacklist;
    for (event, _) in get_compressed_trace(trace) {
        blacklist = BlackList::black_list(&event, blacklist)?;
    }
    Ok((error, log_info, blacklist))
}

/// `remove_blacklisted_event parameter handler log_info error blacklist
/// trace`
pub fn remove_blacklisted_event(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    blacklist: &BlackList,
    trace: Trace,
) -> R<Trace> {
    lift_to_care_about_ambiguities(
        &mut |_, _, log_info, error, trace: Vec<Step>| {
            let mut list = Vec::with_capacity(trace.len());
            let mut int = 0;
            for event in trace {
                if BlackList::is_black_listed(&event, blacklist)? {
                    int += 1
                } else {
                    list.push(event)
                }
            }
            Ok((error, log_info, (list, int)))
        },
        Lifted {
            log_message: None,
            debug_message: "",
            event: StepKind::RemovingBlacklistedEvents,
            requirement: AmbiquitiesPrecondition::DoNotCare,
            effect: Kind::Neutral,
        },
        parameter,
        handler,
        log_info,
        error,
        trace,
    )
}

/// `last_eid_in_pretrace trace`
pub fn last_eid_in_pretrace(trace: &Trace) -> i64 {
    get_pretrace_of_trace(trace).iter().rev().find_map(get_id_of_event).unwrap_or(0)
}

/// `pop_json`
pub fn pop_json(p: &Parameter) -> Option<Message<LogInfo>> {
    h::pop_json(p)
}

/// `profiling_state_to_json parameters`
pub fn profiling_state_to_json(parameters: &Parameter) -> Json {
    Json::Assoc(vec![("profiling information".to_string(), loggers::to_json(h::get_profiling_logger(parameters)))])
}

/// `error_list_to_json parameters`
pub fn error_list_to_json(parameters: &Parameter) -> Json {
    Json::Assoc(vec![("errors".to_string(), loggers::to_json(h::get_debugging_channel(parameters)))])
}

/// `computation_steps_to_json parameters`
pub fn computation_steps_to_json(parameters: &Parameter) -> Json {
    Json::Assoc(vec![("computation steps".to_string(), loggers::to_json(h::get_logger(parameters)))])
}
