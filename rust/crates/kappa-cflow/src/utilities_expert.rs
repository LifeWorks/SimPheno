//! Port of core/cflow/utilities_expert.ml (module `Utilities_expert`): the
//! fold over the causal past of the observables that "reshakes" the trace,
//! i.e. after some stories simplifies the remaining trace again
//! (`global_trace_simplification`) and starts over from the first story
//! not yet processed.
//!
//! Faithfulness points:
//! - When a new round starts is decided by the CPU time (`Sys.time`, here
//!   `kappa_logging::channel::sys_time`) spent simplifying the trace and
//!   computing each story, unless the parameter is time independent
//!   (`--time-independent`): then only the trace lengths count. With time
//!   dependence the grouping (hence the output) varies from run to run, in
//!   OCaml as here.
//! - `cmp_opt` is `0` when either side is `None` (so a missing bound never
//!   triggers and never blocks).
//! - `Sys.Break` during the global simplification ends the fold with the
//!   table so far (polled, see `utilities::check_break`).

use crate::cflow_handler::{self as h, Handler, Parameter};
use crate::stop::Stop;
use crate::utilities::{self as u, Trace, TraceRuntimeInfo, R};
use kappa_logging::channel::sys_time;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::story_profiling::LogInfo;
use std::cmp::Ordering;

/// `debug_mode`
pub const DEBUG_MODE: bool = false;

/// `parameters`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parameters {
    pub iteration_before_calibrating: i64,
    pub global_time_factor_min: Option<f64>,
    pub global_time_factor_max: Option<f64>,
    pub trace_before_factor_min: Option<i64>,
    pub trace_after_factor_min: Option<i64>,
    pub trace_before_factor_max: Option<i64>,
    pub trace_after_factor_max: Option<i64>,
    pub computation_time_factor_min: Option<f64>,
    pub computation_time_factor_max: Option<f64>,
}

/// `parameters`
pub const PARAMETERS: Parameters = Parameters {
    iteration_before_calibrating: 10,
    global_time_factor_min: Some(5.),
    global_time_factor_max: Some(20.),
    trace_before_factor_min: Some(10),
    trace_after_factor_min: Some(10),
    trace_before_factor_max: Some(500),
    trace_after_factor_max: Some(500),
    computation_time_factor_min: Some(10.),
    computation_time_factor_max: Some(500.),
};

/// `status_global`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusGlobal {
    pub counter_min: i64,
    pub global_time_min: Option<f64>,
    pub global_time_max: Option<f64>,
    pub cpu_time_min: Option<f64>,
    pub cpu_time_max: Option<f64>,
    pub cpu_time_ref: Option<f64>,
    pub trace_length_before_min: Option<i64>,
    pub trace_length_after_min: Option<i64>,
    pub trace_length_before_max: Option<i64>,
    pub trace_length_after_max: Option<i64>,
    pub trace_length_before_ref: Option<i64>,
    pub trace_length_after_ref: Option<i64>,
}

/// `status`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Status {
    pub counter: i64,
    pub global_time: f64,
    pub trace_length_before: i64,
    pub trace_length_after: i64,
    pub cpu_time: f64,
}

/// `get_status_before counter trace` (record fields right to left: the
/// trace length, then the time)
pub fn get_status_before(counter: i64, trace: &Trace) -> Status {
    let trace_length_before = u::size_of_pretrace(trace);
    Status { counter, global_time: sys_time(), trace_length_before, trace_length_after: 0, cpu_time: 0. }
}

/// `get_status_after status_before trace`
pub fn get_status_after(status_before: Status, trace: &Trace) -> Status {
    let trace_length_after = u::size_of_pretrace(trace);
    let cpu_time = sys_time() - status_before.global_time;
    Status { cpu_time, trace_length_after, ..status_before }
}

/// OCaml `compare` as an int
fn compare_int<T: PartialOrd + Copy>(a: T, b: T) -> i64 {
    match a.partial_cmp(&b) {
        Some(Ordering::Less) => -1,
        Some(Ordering::Equal) => 0,
        Some(Ordering::Greater) => 1,
        // OCaml's float compare: nan is equal to itself and less than
        // anything else
        None => {
            #[allow(clippy::eq_op)]
            let a_nan = a != a;
            if a_nan {
                -1
            } else {
                1
            }
        }
    }
}

/// `cmp_opt cmp a b`
fn cmp_opt<T: PartialOrd + Copy>(a: Option<T>, b: Option<T>) -> i64 {
    match (a, b) {
        (None, _) | (_, None) => 0,
        (Some(a), Some(b)) => compare_int(a, b),
    }
}

/// `gen_bin_opt op a b`
fn gen_bin_opt<T>(op: impl FnOnce(T, T) -> T, a: Option<T>, b: Option<T>) -> Option<T> {
    match (a, b) {
        (None, _) | (_, None) => None,
        (Some(a), Some(b)) => Some(op(a, b)),
    }
}

/// `max_opt compare a b`
fn max_opt<T: PartialOrd + Copy>(a: Option<T>, b: T) -> Option<T> {
    match a {
        None => Some(b),
        Some(a) => Some(if compare_int(a, b) > 0 { a } else { b }),
    }
}

/// `stop_before global status`
pub fn stop_before(global: &StatusGlobal, status: &Status) -> bool {
    status.counter > global.counter_min
        && (cmp_opt(Some(status.global_time), global.global_time_max) > 0
            || cmp_opt(Some(status.trace_length_before), global.trace_length_before_max) > 0
            || cmp_opt(Some(status.global_time), global.global_time_min) >= 0
                && cmp_opt(Some(status.trace_length_before), global.trace_length_before_min) >= 0)
}

/// `stop_after global status`
pub fn stop_after(global: &StatusGlobal, status: &Status) -> bool {
    status.counter > global.counter_min
        && (cmp_opt(Some(status.global_time), global.global_time_max) > 0
            || cmp_opt(Some(status.cpu_time), global.cpu_time_max) > 0
            || cmp_opt(Some(status.trace_length_before), global.trace_length_before_max) > 0
            || cmp_opt(Some(status.trace_length_after), global.trace_length_after_max) > 0
            || cmp_opt(Some(status.global_time), global.global_time_min) >= 0
                && cmp_opt(Some(status.cpu_time), global.cpu_time_min) >= 0
                && cmp_opt(Some(status.trace_length_before), global.trace_length_before_min) >= 0
                && cmp_opt(Some(status.trace_length_after), global.trace_length_after_min) >= 0)
}

/// `set_status_init cflow_parameters parameters float1 float2 counter`
pub fn set_status_init(cflow_parameters: &Parameter, parameters: &Parameters, float1: f64, float2: f64, counter: i64) -> StatusGlobal {
    let ti = h::get_is_time_independent(cflow_parameters);
    let global_time = |factor: Option<f64>| {
        if ti {
            None
        } else {
            gen_bin_opt(|a, b| a + b, Some(float2), gen_bin_opt(|a, b| a * b, Some(float2 - float1), factor))
        }
    };
    StatusGlobal {
        counter_min: counter + parameters.iteration_before_calibrating,
        global_time_min: global_time(parameters.global_time_factor_min),
        global_time_max: global_time(parameters.global_time_factor_max),
        cpu_time_min: None,
        cpu_time_max: None,
        cpu_time_ref: None,
        trace_length_before_min: None,
        trace_length_after_min: None,
        trace_length_before_max: None,
        trace_length_after_max: None,
        trace_length_before_ref: None,
        trace_length_after_ref: None,
    }
}

/// `update_status_before global status`
pub fn update_status_before(global: StatusGlobal, status: &Status) -> StatusGlobal {
    if status.counter < global.counter_min {
        StatusGlobal {
            trace_length_before_ref: max_opt(global.trace_length_before_ref, status.trace_length_before),
            ..global
        }
    } else {
        global
    }
}

/// `update_status_after global status`
pub fn update_status_after(global: StatusGlobal, status: &Status) -> StatusGlobal {
    if status.counter < global.counter_min {
        StatusGlobal {
            trace_length_after_ref: max_opt(global.trace_length_after_ref, status.trace_length_after),
            cpu_time_ref: max_opt(global.cpu_time_ref, status.cpu_time),
            ..global
        }
    } else {
        global
    }
}

/// `compute_status_ranges cflow_parameters parameter global_status`
pub fn compute_status_ranges(cflow_parameters: &Parameter, parameter: &Parameters, global_status: StatusGlobal) -> StatusGlobal {
    let ti = h::get_is_time_independent(cflow_parameters);
    let mult_f = |a: Option<f64>, b: Option<f64>| gen_bin_opt(|a, b| a * b, a, b);
    let mult_i = |a: Option<i64>, b: Option<i64>| gen_bin_opt(|a: i64, b| a.wrapping_mul(b), a, b);
    StatusGlobal {
        cpu_time_min: if ti { None } else { mult_f(global_status.cpu_time_ref, parameter.computation_time_factor_min) },
        cpu_time_max: if ti { None } else { mult_f(global_status.cpu_time_ref, parameter.computation_time_factor_max) },
        trace_length_before_min: mult_i(global_status.trace_length_before_ref, parameter.trace_before_factor_min),
        trace_length_before_max: mult_i(global_status.trace_length_before_ref, parameter.trace_before_factor_max),
        trace_length_after_min: mult_i(global_status.trace_length_after_ref, parameter.trace_after_factor_min),
        trace_length_after_max: mult_i(global_status.trace_length_after_ref, parameter.trace_after_factor_max),
        ..global_status
    }
}

/// `global_trace_simplification k (error, log_info, trace)`
pub type GlobalSimplificationF<'f> = dyn FnMut(i64, (Errors, LogInfo, Trace)) -> R<Trace> + 'f;
/// The reshaking of each story: `parameter handler log_info error trace`
pub type ReshakeF<'f> = dyn FnMut(&Parameter, &Handler, LogInfo, Errors, Trace) -> R<Trace> + 'f;
/// `store_result parameter handler log_info error trace info table`
pub type StoreResultF<'f, T> = dyn FnMut(&Parameter, &Handler, LogInfo, Errors, Trace, Vec<TraceRuntimeInfo>, T) -> R<T> + 'f;

/// The accumulator of the inner fold: `(last_info, stop_next,
/// global_status, counter, table)`
type Acc<T> = (Option<Vec<TraceRuntimeInfo>>, bool, StatusGlobal, i64, T);

/// `fold_over_the_causal_past_of_observables_with_a_progress_bar_while_reshaking_the_trace
/// cflow_parameters handler log_info error we_shall never parameters
/// global_trace_simplification f store_result trace table`
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fold_over_the_causal_past_of_observables_with_a_progress_bar_while_reshaking_the_trace<T: Clone>(
    cflow_parameters: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    we_shall: &dyn Fn(&Parameter) -> bool,
    never: &dyn Fn(&Parameter) -> bool,
    parameters: &Parameters,
    global_trace_simplification: &mut GlobalSimplificationF<'_>,
    f: &mut ReshakeF<'_>,
    store_result: &mut StoreResultF<'_, T>,
    trace: Trace,
    table: T,
) -> R<T> {
    let mut g = |cflow_parameters: &Parameter,
                 handler: &Handler,
                 log_info: LogInfo,
                 error: Errors,
                 trace: Trace,
                 info: Vec<TraceRuntimeInfo>,
                 (last_info, stop_next, global_status, counter, table): Acc<T>|
     -> R<Stop<Acc<T>, (Option<Vec<TraceRuntimeInfo>>, T)>> {
        if stop_next {
            return Ok((error, log_info, Stop::Stop((last_info, table))));
        }
        let status_before = get_status_before(counter, &trace);
        let stop = stop_before(&global_status, &status_before);
        let global_status = update_status_before(global_status, &status_before);
        if stop {
            return Ok((error, log_info, Stop::Stop((last_info, table))));
        }
        let (error, log_info, trace) = f(cflow_parameters, handler, log_info, error, trace)?;
        let status_after = get_status_after(status_before, &trace);
        let stop = stop_after(&global_status, &status_after);
        let (error, log_info, table) = store_result(cflow_parameters, handler, log_info, error, trace, info.clone(), table)?;
        let last_info = Some(info);
        let global_status = update_status_after(global_status, &status_after);
        let global_status = if counter == global_status.counter_min {
            compute_status_ranges(cflow_parameters, parameters, global_status)
        } else {
            global_status
        };
        Ok((error, log_info, Stop::Success((last_info, stop, global_status, counter + 1, table))))
    };
    let (mut log_info, mut error, mut counter, mut trace, mut table) = (log_info, error, 1i64, trace, table);
    loop {
        if !u::has_obs(&trace) {
            return Ok((error, log_info, table));
        }
        let start_iteration = sys_time();
        // `try Some (global_trace_simplification ...) with Sys.Break ->
        // None`: polled before the call (the simplification catches its
        // own interruptions)
        if u::check_break().is_err() {
            return Ok((error, log_info, table));
        }
        let (e, l, t) = global_trace_simplification(0, (error, log_info, trace))?;
        let end_simplification = sys_time();
        let status = set_status_init(cflow_parameters, parameters, start_iteration, end_simplification, counter);
        let (e, l, output) = u::fold_over_the_causal_past_of_observables_with_a_progress_bar(
            cflow_parameters,
            handler,
            l,
            e,
            we_shall,
            never,
            counter,
            &mut g,
            &t,
            (None, false, status, counter, table),
        )?;
        match output {
            Stop::Success((_, _, _, _, output)) => return Ok((e, l, output)),
            Stop::Stop(((last_info, tbl), c)) => {
                let (e, l, t) = u::remove_obs_before(cflow_parameters, handler, l, e, last_info.as_deref(), t)?;
                log_info = l;
                error = e;
                counter = c;
                trace = t;
                table = tbl;
            }
        }
    }
}
