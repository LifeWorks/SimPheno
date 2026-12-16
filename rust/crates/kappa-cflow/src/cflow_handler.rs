//! Port of core/cflow/cflow_handler.ml (module `Cflow_handler`, the `H` of
//! the OCaml functor stack `S.PH.B.PB.CI.Po.K.H`): the parameter record of
//! the story engine, the handler (model, name caches, the shared predicate
//! map of `Pseudo_inverse`), their getters/setters, and the JSON message
//! buffer.
//!
//! Conventions (all cflow modules):
//! - `parameter` and `handler` are passed as `&Parameter` / `&Handler`;
//!   OCaml's functional updates `{ p with ... }` are setters returning a new
//!   `Parameter` (cheap: loggers and callbacks are `Rc` handles).
//! - The OCaml `zeroary`/`unary`/`binary`/... handler function types
//!   `parameter -> handler -> log_info -> error -> 'a.. -> error * log_info * 'b`
//!   become `fn f(parameter: &Parameter, handler: &Handler, log_info: LogInfo,
//!   error: Errors, a: ..) -> (Errors, LogInfo, B)` (the error log and the
//!   profiling information are threaded by value); when an OCaml exception
//!   can escape, the result is `Result<(Errors, LogInfo, B), Exn>`.
//!
//! Faithfulness points:
//! - `build_parameter` evaluates as OCaml does: for `KaSa`/`KaSim`/
//!   `Internalised` it first opens the branch-and-cut profiling file
//!   (`Kappa_files.open_branch_and_cut_engine_profiling`), then
//!   `Remanent_parameters.get_parameters` (the tasks profiling file); the
//!   `Server` loggers are created right to left (OCaml tuple order).
//! - `handler.steps_by_column` is the mutable `QPredicateMap` that
//!   `Pseudo_inverse.cut` updates in place and only partially recycles: it
//!   is shared by every copy of the handler (`Rc<RefCell<..>>`) and its
//!   leftovers carry over from one call to the next, as in OCaml.
//! - `json_buffer` is an OCaml `Fifo.t ref`: shared and mutated in place.

use crate::predicate_maps::{PredicateValue, QPredicateMap};
use crate::priority::{self, Priorities};
use crate::story_json::{self, CurrentCompressionMode, Message, ProgressBar as JsonProgressBar};
use kappa_logging::channel::Fmt;
use kappa_logging::exn::Exn;
use kappa_logging::loggers::{self, Encoding, Logger};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::kappa_files;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters, ProgressBar};
use kappa_params::story_profiling::LogInfo;
use kappa_terms::model::{self, Model};
use ocaml_compat::format::asprint;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// `sort_algo_for_stories`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortAlgoForStories {
    Bucket,
    Fusion,
}

/// `compression_mode`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompressionMode {
    pub causal_trace: bool,
    pub weak_compression: bool,
    pub strong_compression: bool,
}

/// `get_causal_trace`
pub fn get_causal_trace(x: &CompressionMode) -> bool {
    x.causal_trace
}
/// `get_causal_trace_only`
pub fn get_causal_trace_only(x: &CompressionMode) -> bool {
    !(x.weak_compression || x.strong_compression)
}
/// `get_weak_compression`
pub fn get_weak_compression(x: &CompressionMode) -> bool {
    x.weak_compression
}
/// `get_strong_compression`
pub fn get_strong_compression(x: &CompressionMode) -> bool {
    x.strong_compression
}

/// A step id with the value of a predicate after the step and whether the
/// step modifies it (`int * Predicate_maps.predicate_value * bool`)
pub type ColumnEntry = (i64, PredicateValue, bool);

/// A column of the predicate map: the steps acting on a predicate, the most
/// recent first (an OCaml list)
pub type Column = PList<ColumnEntry>;

/// `(int * predicate_value * bool) list QPredicateMap.t`, shared and mutable
pub type StepsByColumn = Rc<RefCell<QPredicateMap<Column>>>;

/// The JSON message buffer (`log_info Story_json.message Fifo.t ref`)
pub type JsonBuffer = Rc<RefCell<VecDeque<Message<LogInfo>>>>;

/// `send_message`/`dump`: `string -> unit`
pub type SendMessage = Rc<dyn Fn(&str)>;

/// `parameter`: a struct which contains parameterizable options
#[derive(Clone)]
pub struct Parameter {
    pub cache_size: Option<i64>,
    pub current_compression_mode: Option<CurrentCompressionMode>,
    pub compression_mode: CompressionMode,
    pub priorities_weak: Priorities,
    pub priorities_strong: Priorities,
    pub priorities_causal: Priorities,
    pub compute_all_stories: bool,
    pub sort_algo_for_stories: SortAlgoForStories,
    pub logger_err: Logger,
    pub logger_profiling: Logger,
    pub logger_out: Logger,
    pub logger_server: Logger,
    pub json_buffer: Option<JsonBuffer>,
    pub log_step: bool,
    pub debug_mode: bool,
    pub logger_step: Logger,
    pub kasa: Parameters,
    pub always_disambiguate_initial_states: bool,
    pub bound_on_itteration_number: Option<i64>,
    pub time_independent: bool,
    pub blacklist_events: bool,
    pub server: bool,
    pub is_server_channel_on: bool,
    pub dump: SendMessage,
}

impl std::fmt::Debug for Parameter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parameter")
            .field("current_compression_mode", &self.current_compression_mode)
            .field("compression_mode", &self.compression_mode)
            .field("log_step", &self.log_step)
            .field("debug_mode", &self.debug_mode)
            .finish_non_exhaustive()
    }
}

/// `get_current_compression_mode`
pub fn get_current_compression_mode(parameter: &Parameter) -> Option<CurrentCompressionMode> {
    parameter.current_compression_mode
}

/// The default `send_message` of `build_parameter`: prints on
/// `Loggers.dummy_txt_logger` (i.e. nothing)
pub fn default_send_message() -> SendMessage {
    Rc::new(|x: &str| {
        let l = loggers::dummy_txt_logger();
        loggers::print_string(&l, x);
        loggers::print_newline(&l);
    })
}

/// `build_parameter ~called_from ?send_message ~none ~weak ~strong ()`
pub fn build_parameter(
    called_from: CalledFrom,
    send_message: Option<SendMessage>,
    none: bool,
    weak: bool,
    strong: bool,
) -> Result<Parameter, Exn> {
    let dump = send_message.unwrap_or_else(default_send_message);
    let (server, out_server, out_channel, out_channel_err, out_channel_profiling, log_step_channel) =
        match called_from {
            CalledFrom::Server => {
                // tuple components are evaluated right to left
                let log_step_channel = loggers::open_circular_buffer(Some(Encoding::HtmlTabular), None);
                let out_channel_profiling = loggers::open_circular_buffer(Some(Encoding::Html), None);
                let out_channel_err = loggers::open_infinite_buffer(Some(Encoding::Html));
                let out_channel = loggers::open_infinite_buffer(Some(Encoding::Html));
                let out_server = loggers::open_logger_from_channel(
                    Some(Encoding::Json),
                    &kappa_logging::channel::OutChannel::stdout(),
                );
                (true, out_server, out_channel, out_channel_err, out_channel_profiling, log_step_channel)
            }
            CalledFrom::KaSa | CalledFrom::KaSim | CalledFrom::Internalised => {
                let channel = kappa_files::open_branch_and_cut_engine_profiling()?;
                let log_step_channel = loggers::open_logger_from_formatter(None, &Fmt::Std);
                let out_channel_profiling = loggers::open_logger_from_formatter(None, &Fmt::of_channel(&channel));
                let out_channel_err = loggers::open_logger_from_formatter(None, &Fmt::Err);
                let out_channel = loggers::open_logger_from_formatter(None, &Fmt::Err);
                (false, loggers::dummy_txt_logger(), out_channel, out_channel_err, out_channel_profiling, log_step_channel)
            }
        };
    let kasa = remanent_parameters::get_parameters(None, called_from)?;
    Ok(Parameter {
        server,
        is_server_channel_on: server,
        current_compression_mode: None,
        priorities_weak: priority::WEAK,
        priorities_strong: priority::STRONG,
        priorities_causal: priority::CAUSAL,
        compute_all_stories: false,
        sort_algo_for_stories: SortAlgoForStories::Bucket,
        logger_server: out_server,
        logger_out: out_channel,
        logger_err: out_channel_err,
        logger_profiling: out_channel_profiling,
        json_buffer: None,
        compression_mode: CompressionMode { causal_trace: none, weak_compression: weak, strong_compression: strong },
        cache_size: crate::parameter::get_cache_size(),
        debug_mode: false,
        log_step: true,
        logger_step: log_step_channel,
        kasa,
        always_disambiguate_initial_states: true,
        bound_on_itteration_number: None,
        time_independent: crate::parameter::time_independent(),
        blacklist_events: crate::parameter::blacklist_events(),
        dump,
    })
}

/// `set_compression_weak`
pub fn set_compression_weak(p: &Parameter) -> Parameter {
    Parameter { current_compression_mode: Some(CurrentCompressionMode::Weak), ..p.clone() }
}
/// `set_compression_strong`
pub fn set_compression_strong(p: &Parameter) -> Parameter {
    Parameter { current_compression_mode: Some(CurrentCompressionMode::Strong), ..p.clone() }
}
/// `set_compression_none`
pub fn set_compression_none(p: &Parameter) -> Parameter {
    Parameter { current_compression_mode: Some(CurrentCompressionMode::Causal), ..p.clone() }
}

/// `handler`: the handler to interpret abstract values
#[derive(Clone)]
pub struct Handler {
    pub env: Rc<Model>,
    pub rule_name_cache: Rc<[String]>,
    pub agent_name_cache: Rc<[String]>,
    pub steps_by_column: StepsByColumn,
}

impl std::fmt::Debug for Handler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handler")
            .field("rule_name_cache", &self.rule_name_cache)
            .field("agent_name_cache", &self.agent_name_cache)
            .finish_non_exhaustive()
    }
}

/// `init_handler env`: the rule names (`Model.print_ast_rule
/// ~noCounters:false` of each rule's syntactic rule), the agent names, and
/// an empty predicate map. A printer exception escapes (as in OCaml).
pub fn init_handler(env: Rc<Model>) -> Result<Handler, Exn> {
    let mut rule_name_cache = Vec::with_capacity(env.nb_rules());
    for r in &env.rules {
        let mut res = Ok(());
        let b = asprint(|f| res = model::print_ast_rule(f, false, Some(&env), r.syntactic_rule));
        res.map_err(crate::exn_of_kappa_error)?;
        rule_name_cache.push(ocaml_compat::ostr::of_bytes(&b));
    }
    let n_agents = env.signatures().size();
    let mut agent_name_cache = Vec::with_capacity(n_agents);
    for x in 0..n_agents {
        let mut res = Ok(());
        let b = asprint(|f| res = model::print_agent(f, Some(&env), x));
        res.map_err(crate::exn_of_kappa_error)?;
        agent_name_cache.push(ocaml_compat::ostr::of_bytes(&b));
    }
    Ok(Handler {
        env,
        rule_name_cache: rule_name_cache.into(),
        agent_name_cache: agent_name_cache.into(),
        steps_by_column: Rc::new(RefCell::new(QPredicateMap::empty(0))),
    })
}

/// `string_of_exn _ = Some ""`
pub fn string_of_exn(_x: &Exn) -> Option<String> {
    Some(String::new())
}

/// `get_priorities`
pub fn get_priorities(parameter: &Parameter) -> Option<Priorities> {
    match parameter.current_compression_mode {
        None => None,
        Some(CurrentCompressionMode::Weak) => Some(parameter.priorities_weak),
        Some(CurrentCompressionMode::Strong) => Some(parameter.priorities_strong),
        Some(CurrentCompressionMode::Causal) => Some(parameter.priorities_causal),
    }
}

/// `set_first_story_per_obs`
pub fn set_first_story_per_obs(p: &Parameter) -> Parameter {
    Parameter { compute_all_stories: false, ..p.clone() }
}
/// `set_all_stories_per_obs`
pub fn set_all_stories_per_obs(p: &Parameter) -> Parameter {
    Parameter { compute_all_stories: true, ..p.clone() }
}
/// `get_all_stories_per_obs`
pub fn get_all_stories_per_obs(p: &Parameter) -> bool {
    p.compute_all_stories
}
/// `get_debugging_mode`
pub fn get_debugging_mode(p: &Parameter) -> bool {
    p.debug_mode
}
/// `set_debugging_mode`
pub fn set_debugging_mode(p: &Parameter, b: bool) -> Parameter {
    Parameter { debug_mode: b, ..p.clone() }
}
/// `get_log_step`
pub fn get_log_step(p: &Parameter) -> bool {
    p.log_step
}
/// `set_log_step`
pub fn set_log_step(p: &Parameter, b: bool) -> Parameter {
    Parameter { log_step: b, ..p.clone() }
}
/// `get_logger` (the step logger)
pub fn get_logger(p: &Parameter) -> &Logger {
    &p.logger_step
}
/// `set_logger`
pub fn set_logger(p: &Parameter, fmt: Logger) -> Parameter {
    Parameter { logger_step: fmt, ..p.clone() }
}
/// `get_out_channel`
pub fn get_out_channel(p: &Parameter) -> &Logger {
    &p.logger_out
}
/// `set_out_channel`
pub fn set_out_channel(p: &Parameter, fmt: Logger) -> Parameter {
    Parameter { logger_out: fmt, ..p.clone() }
}
/// `get_debugging_channel`
pub fn get_debugging_channel(p: &Parameter) -> &Logger {
    &p.logger_err
}
/// `set_debugging_channel`
pub fn set_debugging_channel(p: &Parameter, fmt: Logger) -> Parameter {
    Parameter { logger_err: fmt, ..p.clone() }
}
/// `get_kasa_parameters`
pub fn get_kasa_parameters(p: &Parameter) -> &Parameters {
    &p.kasa
}
/// `set_kasa_parameters kasa parameter'`
pub fn set_kasa_parameters(kasa: &Parameters, p: &Parameter) -> Parameter {
    Parameter { kasa: kasa.clone(), ..p.clone() }
}
/// `do_we_use_bucket_sort`
pub fn do_we_use_bucket_sort(p: &Parameter) -> bool {
    p.sort_algo_for_stories == SortAlgoForStories::Bucket
}
/// `use_bucket_sort`
pub fn use_bucket_sort(p: &Parameter) -> Parameter {
    Parameter { sort_algo_for_stories: SortAlgoForStories::Bucket, ..p.clone() }
}
/// `use_fusion_sort`
pub fn use_fusion_sort(p: &Parameter) -> Parameter {
    Parameter { sort_algo_for_stories: SortAlgoForStories::Fusion, ..p.clone() }
}
/// `always_disambiguate`
pub fn always_disambiguate(p: &Parameter) -> bool {
    p.always_disambiguate_initial_states
}
/// `set_always_disambiguate`
pub fn set_always_disambiguate(p: &Parameter, b: bool) -> Parameter {
    Parameter { always_disambiguate_initial_states: b, ..p.clone() }
}
/// `do_not_bound_itterations`
pub fn do_not_bound_itterations(p: &Parameter) -> Parameter {
    Parameter { bound_on_itteration_number: None, ..p.clone() }
}
/// `set_itteration_bound`
pub fn set_itteration_bound(p: &Parameter, n: i64) -> Parameter {
    Parameter { bound_on_itteration_number: Some(n), ..p.clone() }
}
/// `get_bound_on_itteration_number`
pub fn get_bound_on_itteration_number(p: &Parameter) -> Option<i64> {
    p.bound_on_itteration_number
}
/// `get_profiling_logger`
pub fn get_profiling_logger(p: &Parameter) -> &Logger {
    &p.logger_profiling
}

/// `string_of_rule_id handler i` (`Invalid_argument "index out of bounds"`
/// out of range)
pub fn string_of_rule_id(handler: &Handler, i: usize) -> Result<&str, Exn> {
    handler
        .rule_name_cache
        .get(i)
        .map(String::as_str)
        .ok_or_else(|| Exn::InvalidArgument("index out of bounds".into()))
}

/// `string_of_agent_id handler i` (`Invalid_argument "index out of
/// bounds"` out of range)
pub fn string_of_agent_id(handler: &Handler, i: usize) -> Result<&str, Exn> {
    handler
        .agent_name_cache
        .get(i)
        .map(String::as_str)
        .ok_or_else(|| Exn::InvalidArgument("index out of bounds".into()))
}

/// `get_predicate_map` (the shared mutable map)
pub fn get_predicate_map(handler: &Handler) -> &StepsByColumn {
    &handler.steps_by_column
}
/// `get_is_time_independent`
pub fn get_is_time_independent(p: &Parameter) -> bool {
    p.time_independent
}
/// `get_blacklist_events`
pub fn get_blacklist_events(p: &Parameter) -> bool {
    p.blacklist_events
}
/// `is_server_mode`
pub fn is_server_mode(p: &Parameter) -> bool {
    p.server
}
/// `get_server_channel`
pub fn get_server_channel(p: &Parameter) -> &Logger {
    &p.logger_server
}
/// `shut_down_server_channel`
pub fn shut_down_server_channel(p: &Parameter) -> Parameter {
    Parameter { logger_server: loggers::dummy_txt_logger(), is_server_channel_on: false, ..p.clone() }
}
/// `is_server_channel_on`
pub fn is_server_channel_on(p: &Parameter) -> bool {
    p.is_server_channel_on
}

/// `save_current_phase_title`
pub fn save_current_phase_title(p: &Parameter, x: &str) {
    (p.kasa.save_current_phase_title)(x)
}

/// `dump_json` (server mode only: `dump (Yojson.Basic.to_string json)`)
pub fn dump_json(p: &Parameter, message: &Message<LogInfo>) {
    if is_server_mode(p) {
        (p.dump)(&story_json::message_to_json(message).to_compact_string())
    }
}

/// `save_progress_bar parameter (b, i, j, n_stories)`
pub fn save_progress_bar(p: &Parameter, x: ProgressBar) {
    let (b, i, _j, n_stories) = x;
    dump_json(
        p,
        &Message::Progress(JsonProgressBar {
            bool: if b { "true" } else { "false" }.to_string(),
            current: i,
            total: n_stories,
        }),
    );
    (p.kasa.save_progress_bar)(x)
}

/// `reset_progress_bar`
pub fn reset_progress_bar(p: &Parameter) {
    (p.kasa.reset_progress_bar)()
}
/// `reset_current_phase_title`
pub fn reset_current_phase_title(p: &Parameter) {
    (p.kasa.reset_current_phase_title)()
}
/// `set_save_current_phase_title`
pub fn set_save_current_phase_title(p: &Parameter, f: Rc<dyn Fn(&str)>) -> Parameter {
    Parameter { kasa: Parameters { save_current_phase_title: f, ..p.kasa.clone() }, ..p.clone() }
}
/// `set_reset_current_phase_title`
pub fn set_reset_current_phase_title(p: &Parameter, f: Rc<dyn Fn()>) -> Parameter {
    Parameter { kasa: Parameters { reset_current_phase_title: f, ..p.kasa.clone() }, ..p.clone() }
}
/// `set_save_progress_bar`
pub fn set_save_progress_bar(p: &Parameter, f: Rc<dyn Fn(ProgressBar)>) -> Parameter {
    Parameter { kasa: Parameters { save_progress_bar: f, ..p.kasa.clone() }, ..p.clone() }
}
/// `set_reset_progress_bar`
pub fn set_reset_progress_bar(p: &Parameter, f: Rc<dyn Fn()>) -> Parameter {
    Parameter { kasa: Parameters { reset_progress_bar: f, ..p.kasa.clone() }, ..p.clone() }
}
/// `save_error_log`
pub fn save_error_log(p: &Parameter, x: &Errors) {
    (p.kasa.save_error_list)(x)
}
/// `set_save_error_log`
pub fn set_save_error_log(p: &Parameter, f: Rc<dyn Fn(&Errors)>) -> Parameter {
    Parameter { kasa: Parameters { save_error_list: f, ..p.kasa.clone() }, ..p.clone() }
}

/// `push_json` (no buffer: `dump_json`)
pub fn push_json(p: &Parameter, json: Message<LogInfo>) {
    match &p.json_buffer {
        None => dump_json(p, &json),
        Some(r) => r.borrow_mut().push_back(json),
    }
}

/// `pop_json`
pub fn pop_json(p: &Parameter) -> Option<Message<LogInfo>> {
    match &p.json_buffer {
        None => None,
        Some(r) => r.borrow_mut().pop_front(),
    }
}
