//! Port of core/cflow/compression_main.ml (module `Compression_main`): the
//! main entry of the story machinery, `compress_and_print`.
//!
//! Faithfulness points:
//! - The constants of the OCaml module are kept (`log_step = true`,
//!   `debug_mode = false`, no iteration bound, first story per observable
//!   hit, bucket sort) and the dead `debug_mode` branches are ported.
//! - The weak/strong compressions reuse the parameter of the causal stage
//!   with its server channel shut down when that stage is off, as in OCaml
//!   (`parameter_causal`, `parameter_weak`, `parameter_strong`).
//! - `Sys.Break` during an iteration of the trace simplification stops the
//!   iterations ("iterations stopped by the end-user"); it is polled before
//!   each iteration (see `utilities::check_break`).
//! - `js_interface` (the JavaScript client's state) is `None` for KaStor;
//!   the tables are only cloned into it when it is given.

use crate::causal::FormatCflow;
use crate::cflow_handler::{self as h, Handler, Parameter, SendMessage};
use crate::cflow_js_interface::{self as js, Ptr};
use crate::graph_closure;
use crate::parameter;
use crate::stop::Stop;
use crate::story_json::{self, Message};
use crate::utilities::{self as u, BlackList, StoryTable, Trace, TraceRuntimeInfo, R};
use crate::utilities_expert as ue;
use crate::causal;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers;
use kappa_params::exception;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_params::story_profiling::{self as sp, LogInfo, StepKind};
use kappa_terms::model::Model;
use kappa_trace::{SimulationInfo, Step};
use std::rc::Rc;

/// `secret_log_info`
pub type SecretLogInfo = LogInfo;
/// `secret_parameter`
pub type SecretParameter = Parameter;
/// The JavaScript client's state
pub type JsInterface = Ptr<StoryTable, Errors>;

/// `init_secret_log_info ()`
pub fn init_secret_log_info() -> LogInfo {
    sp::init_log_info()
}

/// `build_parameter ~called_from ?send_message ~none ~weak ~strong ()`
pub fn build_parameter(
    called_from: CalledFrom,
    send_message: Option<SendMessage>,
    none: bool,
    weak: bool,
    strong: bool,
) -> Result<Parameter, Exn> {
    h::build_parameter(called_from, send_message, none, weak, strong)
}

/// `get_logger`
pub fn get_logger(p: &Parameter) -> &loggers::Logger {
    h::get_logger(p)
}

/// `log_step`
pub const LOG_STEP: bool = true;
/// `debug_mode`
pub const DEBUG_MODE: bool = false;
/// `bucket_sort`
pub const BUCKET_SORT: bool = true;
/// `get_all_stories`: false -> only the first story per observable hit
pub const GET_ALL_STORIES: bool = false;
/// `max_number_of_itterations`
pub const MAX_NUMBER_OF_ITTERATIONS: Option<i64> = None;

/// `we_shall_not`
fn we_shall_not(_: &Parameter) -> bool {
    false
}
/// `we_shall`
fn we_shall(_: &Parameter) -> bool {
    true
}
/// `do_not_log parameter`
fn do_not_log(parameter: &Parameter) -> Parameter {
    h::set_log_step(parameter, false)
}

fn save_tables(js_interface: Option<&JsInterface>, f: impl FnOnce(Option<&JsInterface>)) {
    if js_interface.is_some() {
        f(js_interface)
    }
}

/// The per-story reshaking: remove the pseudo inverse events, then cut
fn reshake(parameter: &Parameter, handler: &Handler, log_info: LogInfo, error: Errors, trace: Trace) -> R<Trace> {
    if h::is_server_mode(parameter) && h::is_server_channel_on(parameter) {
        h::push_json(parameter, Message::Phase(story_json::Phase::Inprogress, "Start collecting one new trace".to_string()));
    }
    let (error, log_info, trace) = u::remove_pseudo_inverse_events(&do_not_log(parameter), handler, log_info, error, trace)?;
    u::cut(&do_not_log(parameter), handler, log_info, error, trace)
}

/// The tables built by the compression: `(causal, trivial, weak, strong)`
type Tables = (StoryTable, StoryTable, StoryTable, StoryTable);

/// `compress_and_print parameter ~dotFormat ?js_interface env log_info
/// step_list`
pub fn compress_and_print(
    parameter: &Parameter,
    dot_format: FormatCflow,
    js_interface: Option<&JsInterface>,
    env: Rc<Model>,
    log_info: LogInfo,
    step_list: Vec<Step>,
) -> Result<(), Exn> {
    let parameter = h::set_log_step(parameter, LOG_STEP);
    let parameter = h::set_debugging_mode(&parameter, DEBUG_MODE);
    let parameter = match MAX_NUMBER_OF_ITTERATIONS {
        None => h::do_not_bound_itterations(&parameter),
        Some(i) => h::set_itteration_bound(&parameter, i),
    };
    let parameter = if GET_ALL_STORIES { h::set_all_stories_per_obs(&parameter) } else { parameter };
    let parameter = if BUCKET_SORT { h::use_bucket_sort(&parameter) } else { h::use_fusion_sort(&parameter) };
    let mode = parameter.compression_mode;
    let causal_trace_on = h::get_causal_trace(&mode);
    let weak_compression_on = h::get_weak_compression(&mode);
    let strong_compression_on = h::get_strong_compression(&mode);
    let error = u::error_init();
    let handler = h::init_handler(env.clone())?;
    let handler = &handler;
    h::push_json(&parameter, Message::Phase(story_json::Phase::Start, "Starting Compression".to_string()));
    let (error, log_info, table1) = u::create_story_table(&parameter, handler, log_info, error)?;
    let (error, log_info, table2) = u::create_story_table(&parameter, handler, log_info, error)?;
    let (error, log_info, table3) = u::create_story_table(&parameter, handler, log_info, error)?;
    let (error, log_info, table4) = u::create_story_table(&parameter, handler, log_info, error)?;
    save_tables(js_interface, |js| {
        js::save_causal_flow_table(js, table1.clone());
        js::save_trivial_compression_table(js, table2.clone());
        js::save_weak_compression_table(js, table3.clone());
        js::save_strong_compression_table(js, table4.clone());
    });
    js::redirect_std_buffer(js_interface, Some(h::get_logger(&parameter).clone()));
    js::redirect_err_buffer(js_interface, Some(h::get_debugging_channel(&parameter).clone()));
    js::redirect_profiling_buffer(js_interface, Some(h::get_profiling_logger(&parameter).clone()));
    js::redirect_branch_and_cut_buffer(
        js_interface,
        Some(remanent_parameters::get_compression_status_logger(h::get_kasa_parameters(&parameter)).clone()),
    );
    // `js_interface` is a reference for the lifetime of this call only: the
    // OCaml callbacks keeping it are not needed by KaStor (`None`)
    let parameter = h::set_compression_none(&parameter);
    let parameter_causal = if causal_trace_on { parameter.clone() } else { h::shut_down_server_channel(&parameter) };
    let parameter_weak = if weak_compression_on { parameter.clone() } else { h::shut_down_server_channel(&parameter) };
    let parameter_strong = if strong_compression_on { parameter.clone() } else { h::shut_down_server_channel(&parameter) };
    let step_list = u::trace_of_pretrace(step_list);
    let (error, log_info, (causal, _trivial, weak, strong)) = if !causal_trace_on && !weak_compression_on && !strong_compression_on {
        (error, log_info, (table1, table2, table3, table4))
    } else {
        let (error, log_info, step_list) = u::remove_events_after_last_obs(&parameter, handler, log_info, error, step_list)?;
        if !u::has_obs(&step_list) {
            lfprintf!(h::get_logger(&parameter), "+ No causal flow found@.");
            (error, log_info, (table1, table2, table3, table4))
        } else {
            compress_tables(
                &parameter,
                &parameter_causal,
                &parameter_weak,
                &parameter_strong,
                (causal_trace_on, weak_compression_on, strong_compression_on),
                js_interface,
                handler,
                log_info,
                error,
                step_list,
                (table1, table2, table3, table4),
            )?
        }
    };
    let kasa = h::get_kasa_parameters(&parameter);
    let (error, log_info) = if causal_trace_on {
        let (error, log_info, export) = u::export_story_table(&parameter, handler, log_info, error, &causal)?;
        causal::pretty_print(dot_format, kasa, handler, log_info, error, &env, &graph_closure::CONFIG_SMALL_GRAPH, "", "", &export)?
    } else {
        (error, log_info)
    };
    let (error, log_info) = if weak_compression_on {
        let (error, log_info, export) = u::export_story_table(&parameter, handler, log_info, error, &weak)?;
        causal::pretty_print(
            dot_format,
            kasa,
            handler,
            log_info,
            error,
            &env,
            &graph_closure::CONFIG_SMALL_GRAPH,
            "Weakly",
            "weakly ",
            &export,
        )?
    } else {
        (error, log_info)
    };
    let (error, _log_info) = if strong_compression_on {
        let (error, log_info, export) = u::export_story_table(&parameter, handler, log_info, error, &strong)?;
        causal::pretty_print(
            dot_format,
            kasa,
            handler,
            log_info,
            error,
            &env,
            &graph_closure::CONFIG_SMALL_GRAPH,
            "Strongly",
            "strongly ",
            &export,
        )?
    } else {
        (error, log_info)
    };
    h::push_json(&parameter, Message::Phase(story_json::Phase::Success, "Compression completed".to_string()));
    sp::close_logger(kasa);
    exception::print_for_KaSim(kasa, &error);
    Ok(())
}

/// The body of `compress_and_print` once the trace has observables:
/// `(error, log_info, causal_table, causal_story_table, weakly_story_table,
/// strongly_story_table)`
#[allow(clippy::too_many_arguments)]
fn compress_tables(
    parameter: &Parameter,
    parameter_causal: &Parameter,
    parameter_weak: &Parameter,
    parameter_strong: &Parameter,
    (causal_trace_on, weak_compression_on, strong_compression_on): (bool, bool, bool),
    js_interface: Option<&JsInterface>,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    step_list: Trace,
    (table1, table2, table3, table4): Tables,
) -> R<Tables> {
    let logger = h::get_logger(parameter);
    if weak_compression_on || strong_compression_on {
        lfprintf!(logger, "+ Producing causal compressions@.");
    } else {
        lfprintf!(logger, "+ Producing causal traces@.");
    }
    let last_eid = u::last_eid_in_pretrace(&step_list);
    let (error, log_info, step_list) = u::split_init(parameter, handler, log_info, error, step_list)?;
    // causal compression without any simplification (just partial order
    // compression): very costly, mainly for teaching purpose
    let (error, log_info, causal_table) = if causal_trace_on {
        let parameter = parameter_causal;
        let logger = h::get_logger(parameter);
        if LOG_STEP {
            lfprintf!(logger, "\t - blackboard generation@.");
        }
        let (error, log_info, step_list) = u::make_unambiguous(parameter, handler, log_info, error, step_list.clone())?;
        let (error, log_info, blackboard) = u::convert_trace_into_musical_notation(parameter, handler, log_info, error, &step_list)?;
        if DEBUG_MODE && LOG_STEP {
            lfprintf!(logger, "\t - pretty printing the grid@.");
        }
        let (log_info, error) = if DEBUG_MODE {
            let (error, log_info, ()) = u::export_musical_grid_to_xls(parameter, handler, log_info, error, "a", 0, 0, &blackboard)?;
            let (error, log_info, ()) = u::print_musical_grid(parameter, handler, log_info, error, &blackboard);
            (log_info, error)
        } else {
            (log_info, error)
        };
        let (error, log_info, list) = u::extract_observable_hits_from_musical_notation(parameter, handler, log_info, error, &blackboard);
        let n_stories = list.len() as i64;
        if LOG_STEP {
            lfprintf!(logger, "\t - computing causal past of each observed events (%i)@.", n_stories);
        }
        if DEBUG_MODE {
            lfprintf!(logger, "\t\t * causal compression @.");
        }
        // the grid gives the causal precedence (pred*) of each observable
        let grid = u::convert_trace_into_grid(&step_list, handler)?;
        let (error, log_info, enriched_grid) =
            u::enrich_grid_with_transitive_past_of_each_node_without_a_progress_bar(parameter, handler, log_info, error, &grid)?;
        if parameter::LOG_NUMBER_OF_CAUSAL_FLOWS {
            if let Some(fmt) = loggers::formatter_of_logger(logger) {
                fmt.with(|f| causal::print_stat(f, &enriched_grid));
            }
        }
        if LOG_STEP {
            lfprintf!(logger, "\t - causal flow compression (%i)@.", n_stories);
        }
        // fold the observable hits, and for each one collect the causal past
        let list: Vec<u::ObservableHit> = list.into_iter().rev().collect();
        let (error, log_info, causal_story_list) = u::fold_left_with_progress_bar(
            StepKind::CollectTraces,
            parameter,
            handler,
            log_info,
            error,
            &mut |parameter: &Parameter, handler: &Handler, log_info: LogInfo, error: Errors, story_list: StoryTable, observable_id: &u::ObservableHit| {
                if DEBUG_MODE {
                    lfprintf!(h::get_logger(parameter), "\t\t * causal compression @.");
                }
                if h::is_server_mode(parameter) && h::is_server_channel_on(parameter) {
                    h::push_json(parameter, Message::Phase(story_json::Phase::Inprogress, "Start one causal compression".to_string()));
                }
                let (error, log_info, trace_before_compression) = u::causal_prefix_of_an_observable_hit(
                    parameter,
                    handler,
                    log_info,
                    error,
                    "compression_main, line 2014",
                    &blackboard,
                    &enriched_grid,
                    observable_id,
                )?;
                let info: Vec<TraceRuntimeInfo> = match u::get_runtime_info_from_observable_hit(observable_id) {
                    None => Vec::new(),
                    Some(info) => {
                        let info = SimulationInfo { story_id: u::get_counter(&story_list), ..*info };
                        vec![info.update_profiling_info(log_info.clone())]
                    }
                };
                let (error, log_info, causal_story_array) =
                    u::store_trace(parameter, handler, log_info, error, trace_before_compression, info, story_list)?;
                Ok((error, log_info, causal_story_array, false))
            },
            table1,
            &list,
        )?;
        u::flatten_story_table(parameter, handler, log_info, error, causal_story_list)?
    } else {
        (error, log_info, table1)
    };
    // causal compression, with detection of siphons and pseudo inverse events
    let parameter_deeper = h::set_kasa_parameters(
        &remanent_parameters::update_prefix(h::get_kasa_parameters(parameter), "\t\t\t"),
        parameter_causal,
    );
    let one_iteration_of_compression = |(log_info, error, event_list): (LogInfo, Errors, Trace)| -> R<Trace> {
        let (error, log_info, event_list) = if graph_closure::IGNORE_FLOW_FROM_OUTGOING_SIPHON {
            u::fill_siphon(&parameter_deeper, handler, log_info, error, event_list)?
        } else {
            (error, log_info, event_list)
        };
        if DEBUG_MODE {
            u::print_trace(parameter, handler, &event_list)?;
        }
        let (error, log_info, event_list) = if parameter::DO_GLOBAL_CUT {
            u::cut(&parameter_deeper, handler, log_info, error, event_list)?
        } else {
            (error, log_info, event_list)
        };
        if parameter::CUT_PSEUDO_INVERSE_EVENT {
            u::remove_pseudo_inverse_events(&parameter_deeper, handler, log_info, error, event_list)
        } else {
            Ok((error, log_info, event_list))
        }
    };
    let prefix = remanent_parameters::get_prefix(h::get_kasa_parameters(parameter)).to_string();
    // iterates the causal compression until a fixpoint is reached
    let mut aux = |k: i64, (error, log_info, event_list): (Errors, LogInfo, Trace)| -> R<Trace> {
        lfprintf!(logger, "%s\t- simplify the trace, %i events @.", &prefix, u::size_of_pretrace(&event_list));
        let (mut k, mut error, mut log_info, mut event_list) = (k, error, log_info, event_list);
        loop {
            let size = u::size_of_pretrace(&event_list);
            match h::get_bound_on_itteration_number(parameter) {
                Some(k2) if k >= k2 => {
                    lfprintf!(logger, "%s\t- max number of iterations reached, %i events remaining @.", &prefix, size);
                    return Ok((error, log_info, event_list));
                }
                _ => {
                    lfprintf!(logger, "%s\t\t- start iteration %i, %i events remaining @.", &prefix, k + 1, size);
                    // `try Some (one_iteration ...) with Sys.Break -> None`:
                    // `Sys.Break` is polled before the iteration (nothing
                    // polls it inside)
                    if u::check_break().is_err() {
                        lfprintf!(logger, "%s\t- iterations stopped by the end-user, %i events remaining @.", &prefix, size);
                        return Ok((error, log_info, event_list));
                    }
                    let (e, l, event_list2) = one_iteration_of_compression((log_info, error, event_list))?;
                    if u::size_of_pretrace(&event_list2) < size {
                        k += 1;
                        error = e;
                        log_info = l;
                        event_list = event_list2;
                    } else {
                        lfprintf!(logger, "%s\t- a fixpoint has been reached, %i events remaining @.", &prefix, size);
                        return Ok((e, l, event_list2));
                    }
                }
            }
        }
    };
    let (error, log_info, causal_story_table, weakly_story_table) = if weak_compression_on || strong_compression_on {
        if h::get_blacklist_events(parameter) {
            let parameter = parameter_weak;
            let blacklist = u::create_black_list(last_eid + 1)?;
            let (error, log_info, (_bl, causal_story_table, weak_story_table)) =
                ue::fold_over_the_causal_past_of_observables_with_a_progress_bar_while_reshaking_the_trace(
                    parameter,
                    handler,
                    log_info,
                    error,
                    &we_shall,
                    &we_shall_not,
                    &ue::PARAMETERS,
                    &mut aux,
                    &mut reshake,
                    &mut |parameter: &Parameter,
                          handler: &Handler,
                          log_info: LogInfo,
                          error: Errors,
                          trace: Trace,
                          info: Vec<TraceRuntimeInfo>,
                          (blacklist, table2, table3): (BlackList, StoryTable, StoryTable)| {
                        let (error, log_info, table2) =
                            u::store_trace(parameter, handler, log_info, error, trace.clone(), info.clone(), table2)?;
                        let (error, log_info, trace) = u::remove_blacklisted_event(parameter, handler, log_info, error, &blacklist, trace)?;
                        let (error, log_info, list) = u::weakly_compress(None, parameter, handler, log_info, error, trace)?;
                        let (mut error, mut log_info, mut blacklist, mut table3) = (error, log_info, blacklist, table3);
                        for trace in list {
                            let (e, l, t3) = u::store_trace(parameter, handler, log_info, error, trace.clone(), info.clone(), table3)?;
                            let (e, l, bl) = u::black_list(parameter, handler, l, e, &trace, blacklist)?;
                            error = e;
                            log_info = l;
                            table3 = t3;
                            blacklist = bl;
                        }
                        save_tables(js_interface, |js| {
                            js::save_trivial_compression_table(js, table2.clone());
                            js::save_weak_compression_table(js, table3.clone());
                        });
                        Ok((error, log_info, (blacklist, table2, table3)))
                    },
                    step_list,
                    (blacklist, table2, table3),
                )?;
            let (error, log_info, causal_story_table) = u::flatten_story_table(parameter, handler, log_info, error, causal_story_table)?;
            let (error, log_info, weak_story_table) = u::flatten_story_table(parameter, handler, log_info, error, weak_story_table)?;
            save_tables(js_interface, |js| {
                js::save_trivial_compression_table(js, causal_story_table.clone());
                js::save_weak_compression_table(js, weak_story_table.clone());
            });
            (error, log_info, causal_story_table, weak_story_table)
        } else {
            let (error, log_info, causal_story_table) = {
                let parameter = parameter_causal;
                ue::fold_over_the_causal_past_of_observables_with_a_progress_bar_while_reshaking_the_trace(
                    parameter,
                    handler,
                    log_info,
                    error,
                    &we_shall,
                    &we_shall_not,
                    &ue::PARAMETERS,
                    &mut aux,
                    &mut reshake,
                    &mut |parameter: &Parameter,
                          handler: &Handler,
                          log_info: LogInfo,
                          error: Errors,
                          info: Trace,
                          trace: Vec<TraceRuntimeInfo>,
                          table: StoryTable| {
                        let (error, info, table) = u::store_trace(parameter, handler, log_info, error, info, trace, table)?;
                        save_tables(js_interface, |js| js::save_trivial_compression_table(js, table.clone()));
                        Ok((error, info, table))
                    },
                    step_list,
                    table2,
                )?
            };
            let (error, log_info, causal_story_table) = u::flatten_story_table(parameter, handler, log_info, error, causal_story_table)?;
            save_tables(js_interface, |js| js::save_trivial_compression_table(js, causal_story_table.clone()));
            loggers::print_newline(h::get_logger(parameter));
            loggers::print_newline(h::get_logger(parameter));
            let n_causal_stories = u::count_stories(&causal_story_table);
            let (error, log_info, weakly_story_table) = {
                let parameter = parameter_weak;
                lfprintf!(h::get_logger(parameter), "\t - weak flow compression (%i)@.", n_causal_stories);
                let blacklist = u::create_black_list(last_eid + 1)?;
                let parameter = &h::set_compression_weak(parameter);
                let (error, log_info, (_blacklist, weakly_story_table)) = u::fold_story_table_with_progress_bar(
                    parameter,
                    handler,
                    log_info,
                    error,
                    "weak compression",
                    &mut |parameter: &Parameter,
                          handler: &Handler,
                          log_info: LogInfo,
                          error: Errors,
                          trace: Trace,
                          list_info: Vec<TraceRuntimeInfo>,
                          (blacklist, story_list): (BlackList, StoryTable)| {
                        let (error, log_info, list) = u::weakly_compress(None, parameter, handler, log_info, error, trace)?;
                        let (mut error, mut log_info, mut story_list) = (error, log_info, story_list);
                        for trace in list {
                            let (e, l, s) = u::store_trace(parameter, handler, log_info, error, trace, list_info.clone(), story_list)?;
                            error = e;
                            log_info = l;
                            story_list = s;
                            save_tables(js_interface, |js| js::save_weak_compression_table(js, story_list.clone()));
                        }
                        // a fresh pair: never `==` to the input
                        Ok((error, log_info, (blacklist, story_list), false))
                    },
                    &causal_story_table,
                    (blacklist, table3),
                )?;
                u::flatten_story_table(parameter, handler, log_info, error, weakly_story_table)?
            };
            save_tables(js_interface, |js| js::save_weak_compression_table(js, weakly_story_table.clone()));
            (error, log_info, causal_story_table, weakly_story_table)
        }
    } else {
        (error, log_info, table2, table3)
    };
    let n_weak_stories = u::count_stories(&weakly_story_table);
    let (error, log_info, strongly_story_table) = if strong_compression_on {
        let parameter = &h::set_compression_strong(parameter_strong);
        lfprintf!(h::get_logger(parameter), "\t - strong flow compression (%i)@.", n_weak_stories);
        let (error, log_info, strongly_story_table) = u::fold_story_table_with_progress_bar(
            parameter,
            handler,
            log_info,
            error,
            "strong_compression",
            &mut |parameter: &Parameter,
                  handler: &Handler,
                  log_info: LogInfo,
                  error: Errors,
                  refined_event_list: Trace,
                  list_info: Vec<TraceRuntimeInfo>,
                  strongly_story_table: StoryTable| {
                let (error, log_info, list) = u::compress(None, parameter, handler, log_info, error, refined_event_list)?;
                if list.is_empty() {
                    // the table is returned as is (`a == a'`: a failure)
                    return Ok((error, log_info, strongly_story_table, true));
                }
                let (mut error, mut log_info, mut table) = (error, log_info, strongly_story_table);
                for list in list {
                    let (e, l, t) = u::store_trace(parameter, handler, log_info, error, list, list_info.clone(), table)?;
                    error = e;
                    log_info = l;
                    table = t;
                }
                Ok((error, log_info, table, false))
            },
            &weakly_story_table,
            table4,
        )?;
        u::flatten_story_table(parameter, handler, log_info, error, strongly_story_table)?
    } else {
        (error, log_info, table4)
    };
    Ok((error, log_info, (causal_table, causal_story_table, weakly_story_table, strongly_story_table)))
}

/// Silences "unused" for the `Stop` re-export used by the expert fold
#[allow(dead_code)]
fn _stop_type<A, B>(x: Stop<A, B>) -> Stop<A, B> {
    x
}
