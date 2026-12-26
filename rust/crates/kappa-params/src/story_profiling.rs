//! Port of core/profiling/storyProfiling.ml (`StoryProfiling`, module
//! `StoryStats`).
//!
//! [`LogInfo`] is threaded by value as in OCaml. Faithfulness points:
//! * `propagation` is a mutable array *shared* by every copy of a
//!   `log_info` made with `{ log with ... }` (only [`copy`] makes a new
//!   one): `Rc<RefCell<..>>` here; `add_*_case` and `reset_log` mutate it.
//! * `Sys.time ()` ([`sys_time`], process CPU time; test hook in
//!   `kappa_logging::channel::set_time_hook`) is read exactly where OCaml
//!   reads it (twice in `set_time`).
//! * The profiler rows go to `Remanent_parameters.get_profiler` (the
//!   `HTML_Tabular` tasks-profiling logger in KaSim mode). Fixed upstream
//!   bug UB-34 (dev/oracle/known_diffs/UB-34.patch): when `close_event`
//!   closes an *interrupted* inner task, its "Interrupted" cell goes to the
//!   profiler too (OCaml printed it on `get_logger`, i.e. stdout).
//! * Warnings use the OCaml `__POS__` of storyProfiling.ml.

use crate::exception::warn;
use crate::exception_without_parameter::Errors;
use crate::plist::PList;
use crate::remanent_parameters::{get_compression_status_logger, get_profiler, save_current_phase_title};
use crate::remanent_parameters_sig::Parameters;
use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_logging::channel::sys_time;
use kappa_logging::exn::Exn;
use kappa_logging::loggers::{self, fprintf, print_newline};
use ocaml_compat::format::Arg;
use ocaml_compat::printf::string_of_float;
use std::cell::RefCell;
use std::rc::Rc;

const FILE: &str = "core/profiling/storyProfiling.ml";

/// `step_kind`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepKind {
    Dummy,
    Beginning,
    CollectTraces,
    CausalCompression,
    WeakCompression,
    StrongCompression,
    Iteration(i64),
    Story(i64),
    PartialOrderReduction,
    SiphonDetection,
    DecomposeInitialState,
    AgentIdsDisambiguation,
    PseudoInverseDeletion,
    RemoveEventsAfterLastObservable,
    Compression,
    BuildGrid,
    BuildConfiguration,
    TransitiveClosure,
    GraphReduction,
    GraphConversion,
    CannonicFormComputation,
    StoreTrace,
    RemovingBlacklistedEvents,
    BlacklistingEvents,
    GlobalInitialization,
    DomainsInitialization,
    DomainInitialization(String),
    ApplyRule(i64),
    InitialState(i64),
    ScanRuleStatic(i64),
    ScanRuleDynamic(i64),
    RegularInfluences,
    SideEffectsInfluences,
    MergeInfluences,
    KaSimCompilation,
    KaSaPrecompilation,
    KaSaLexing,
    KaSaLinking,
    InfluenceMap(String),
    InternalInfluenceMap(String),
    LKappaSignature,
}

/// `string_of_step_kind`
pub fn string_of_step_kind(x: &StepKind) -> String {
    use StepKind::*;
    match x {
        Dummy | Beginning => String::new(),
        BuildConfiguration => "Build configuration".into(),
        CollectTraces => "Collect traces".into(),
        CausalCompression => "Causal compression".into(),
        WeakCompression => "Weak compression".into(),
        StrongCompression => "Strong compression".into(),
        Iteration(i) => format!("Iteration {i}"),
        Story(i) => format!("Story {i}"),
        PartialOrderReduction => "Partial order reduction".into(),
        SiphonDetection => "Detection of siphons".into(),
        DecomposeInitialState => "Splitting initial states".into(),
        AgentIdsDisambiguation => "Renaming agents to avoid conflicts".into(),
        PseudoInverseDeletion => "Deletion of pseudo inverse events".into(),
        RemoveEventsAfterLastObservable => "Removing events after the last observables".into(),
        Compression => "Compression".into(),
        TransitiveClosure => "Transitive closure".into(),
        BuildGrid => "Grid computation".into(),
        GraphReduction => "Transitive reduction".into(),
        GraphConversion => "Graph conversion".into(),
        CannonicFormComputation => "Computing the cannonic form".into(),
        StoreTrace => "Store trace".into(),
        RemovingBlacklistedEvents => "Removing black-listed events".into(),
        BlacklistingEvents => "Blaklisting events".into(),
        GlobalInitialization => "Global initialization".into(),
        DomainsInitialization => "Domains initialization".into(),
        DomainInitialization(s) => format!("Domain initialization ({s})"),
        ApplyRule(i) => format!("Apply rule {i}"),
        InitialState(i) => format!("Initial state {i}"),
        ScanRuleStatic(i) => format!("Scan rule {i} (static)"),
        ScanRuleDynamic(i) => format!("Scan rule {i} (dynamic)"),
        RegularInfluences => "Regular influences computation".into(),
        SideEffectsInfluences => "Side-effects influences computation".into(),
        MergeInfluences => "Merging influences".into(),
        KaSimCompilation => "KaSim frontend".into(),
        KaSaPrecompilation => "KaSa precompilation".into(),
        KaSaLexing => "KaSa Lexing".into(),
        KaSaLinking => "KaSa Linking".into(),
        InfluenceMap(s) => format!("Influence map ({s})"),
        InternalInfluenceMap(s) => format!("Influence map (internal {s})"),
        LKappaSignature => "LKappa signature".into(),
    }
}

/// `print_step_kind parameters x` (a cell of the profiler)
pub fn print_step_kind(parameters: &Parameters, x: &StepKind) {
    loggers::print_cell(get_profiler(parameters), string_of_step_kind(x))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct StackHead {
    current_branch: i64,
    selected_events: i64,
    remaining_events: i64,
    removed_events: i64,
    stack_size: i64,
}

#[derive(Debug, Clone)]
struct Step {
    tag: StepKind,
    size_before: Option<i64>,
    size_after: Option<i64>,
    time_start: f64,
    duration: Option<f64>,
    #[allow(dead_code)]
    depth: i64,
}

/// `StoryStats.log_info`
#[derive(Debug, Clone)]
pub struct LogInfo {
    global_time: f64,
    story_time: f64,
    step_time: f64,
    current_task: PList<Step>,
    next_depth: i64,
    branch: i64,
    cut: i64,
    stack: PList<StackHead>,
    current_stack: StackHead,
    propagation: Rc<RefCell<Vec<i64>>>,
    last_tick: f64,
}

/// `print_task parameter (a, b)`: `b` = tags of the enclosing tasks,
/// innermost first
fn print_task(parameters: &Parameters, a: &Step, b: &[StepKind]) {
    let profiler = get_profiler(parameters);
    print_step_kind(parameters, &a.tag);
    let k = b.len().min(4);
    for t in &b[..k] {
        print_step_kind(parameters, t);
    }
    for _ in k..4 {
        loggers::print_cell(profiler, "");
    }
    loggers::print_cell(profiler, a.size_before.map(|i| i.to_string()).unwrap_or_default());
    loggers::print_cell(profiler, a.size_after.map(|i| i.to_string()).unwrap_or_default());
    loggers::print_cell(profiler, a.duration.map(string_of_float).unwrap_or_default());
}

/// `StoryStats.close_logger`
pub fn close_logger(parameters: &Parameters) {
    loggers::close_logger(get_profiler(parameters))
}

/// `StoryStats.flush_logger`
pub fn flush_logger(parameters: &Parameters) {
    loggers::flush_logger(get_profiler(parameters))
}

/// `is_dummy`
pub fn is_dummy(k: &StepKind) -> bool {
    matches!(k, StepKind::Dummy)
}

fn tags(l: &PList<Step>) -> Vec<StepKind> {
    l.iter().map(|s| s.tag.clone()).collect()
}

/// `add_event parameter error step_kind f log_info`
pub fn add_event(
    parameters: &Parameters,
    error: Errors,
    step_kind: StepKind,
    f: Option<&mut dyn FnMut() -> i64>,
    log_info: LogInfo,
) -> (Errors, LogInfo) {
    if is_dummy(&step_kind) {
        let (error, ()) = warn(
            parameters,
            error,
            (FILE, 304),
            "Inconsistent profiling information, add_event should not be called with a dummy event",
            Exn::Failure("Dummy event in add_event".into()),
            (),
        );
        return (error, log_info);
    }
    let next_depth = log_info.next_depth;
    // record fields right to left: depth, duration, time_start, size_after, size_before
    let time_start = sys_time();
    let size_before = f.map(|f| f());
    let task = Step { tag: step_kind.clone(), size_before, size_after: None, time_start, duration: None, depth: next_depth };
    let profiler = get_profiler(parameters);
    loggers::open_row(profiler);
    loggers::print_cell(profiler, "Start");
    print_task(parameters, &task, &tags(&log_info.current_task));
    loggers::close_row(profiler);
    flush_logger(parameters);
    save_current_phase_title(parameters, &string_of_step_kind(&step_kind));
    let current_task = log_info.current_task.cons(task);
    (error, LogInfo { next_depth: next_depth + 1, current_task, ..log_info })
}

/// `close_event parameter error step_kind f log_info`
pub fn close_event(
    parameters: &Parameters,
    error: Errors,
    step_kind: StepKind,
    mut f: Option<&mut dyn FnMut() -> i64>,
    log_info: LogInfo,
) -> (Errors, LogInfo) {
    if is_dummy(&step_kind) {
        let (error, ()) = warn(
            parameters,
            error,
            (FILE, 347),
            "Inconsistent profiling information, close_event should not be called with a dummy event",
            Exn::Failure("Dummy event in close_event".into()),
            (),
        );
        return (error, log_info);
    }
    let mut log_info = log_info;
    let mut error = error;
    let mut interrupted = false;
    loop {
        let next_depth = log_info.next_depth;
        if next_depth == 1 {
            error = warn(
                parameters,
                error,
                (FILE, 359),
                "Inconsistent profiling information, depth should not be equal to 1 when closing an event",
                Exn::Failure("Depth=1 in close_event".into()),
                (),
            )
            .0;
        }
        let Some(current_task) = log_info.current_task.head().cloned() else {
            return warn(
                parameters,
                error,
                (FILE, 369),
                "Inconsistent profiling information, no current task when closing an event",
                Exn::Failure("No current tasks in close_event".into()),
                log_info,
            );
        };
        let tail = log_info.current_task.tail().cloned().unwrap_or_default();
        let profiler = get_profiler(parameters);
        if current_task.tag == step_kind {
            let size_after = f.as_mut().map(|f| f());
            let time = sys_time() - current_task.time_start;
            let task = Step { size_after, duration: Some(time), ..current_task };
            loggers::open_row(profiler);
            loggers::print_cell(profiler, if interrupted { "Interrupted" } else { "End" });
            print_task(parameters, &task, &tags(&tail));
            loggers::close_row(profiler);
            flush_logger(parameters);
            return (error, LogInfo { next_depth: next_depth - 1, current_task: tail, ..log_info });
        }
        loggers::open_row(profiler);
        loggers::print_cell(profiler, "Interrupted");
        print_task(parameters, &current_task, &tags(&tail));
        loggers::close_row(profiler);
        flush_logger(parameters);
        log_info = LogInfo { next_depth: next_depth - 1, current_task: tail, ..log_info };
        interrupted = true;
    }
}

/// `add_event_opt`
pub fn add_event_opt(
    parameters: &Parameters,
    error: Errors,
    step_kind: Option<StepKind>,
    f: Option<&mut dyn FnMut() -> i64>,
    log_info: LogInfo,
) -> (Errors, LogInfo) {
    match step_kind {
        None => (error, log_info),
        Some(e) => add_event(parameters, error, e, f, log_info),
    }
}

/// `close_event_opt`
pub fn close_event_opt(
    parameters: &Parameters,
    error: Errors,
    step_kind: Option<StepKind>,
    f: Option<&mut dyn FnMut() -> i64>,
    log_info: LogInfo,
) -> (Errors, LogInfo) {
    match step_kind {
        None => (error, log_info),
        Some(e) => close_event(parameters, error, e, f, log_info),
    }
}

/// `propagation_labels`
pub const PROPAGATION_LABELS: [&str; 41] = [
    "None",
    "Up:        case 1 ",
    "Up:        case 2 ",
    "Up:        case 3 ",
    "Up:        case 4 ",
    "Up:        case 5 ",
    "Up:        case 6 ",
    "Up:        case 7 ",
    "Up:        case 8 ",
    "Up:        case 9 ",
    "Up:        case 10",
    "Up:        case 11",
    "Up:        case 12",
    "Up:        case 13",
    "Up:        case 14",
    "Up:        case 15",
    "Up:        case 16",
    "Down:      case 1 ",
    "Down:      case 2 ",
    "Down:      case 3 ",
    "Down:      case 4 ",
    "Down:      case 5 ",
    "Down:      case 6 ",
    "Down:      case 7 ",
    "Down:      case 8 ",
    "Down:      case 9 ",
    "Down:      case 10",
    "Down:      case 11",
    "Down:      case 12",
    "Down:      case 13",
    "Down:      case 14",
    "Down:      case 15",
    "Down:      case 16",
    "Look_up:   case  1",
    "Look_up:   case  2",
    "Look_up:   case  3",
    "Look_up:   case  4",
    "Look_down: case  1",
    "Look_down: case  2",
    "Look_down: case  3",
    "Look_down: case  4",
];

const PROPAGATION_CASES: usize = PROPAGATION_LABELS.len();

/// `copy log_info` (a new `propagation` array)
pub fn copy(log: &LogInfo) -> LogInfo {
    LogInfo { propagation: Rc::new(RefCell::new(log.propagation.borrow().clone())), ..log.clone() }
}

/// `init_log_info ()`
pub fn init_log_info() -> LogInfo {
    let time = sys_time();
    LogInfo {
        next_depth: 1,
        global_time: time,
        story_time: time,
        step_time: time,
        current_task: PList::new(),
        propagation: Rc::new(RefCell::new(vec![0; PROPAGATION_CASES])),
        branch: 0,
        cut: 0,
        current_stack: StackHead::default(),
        stack: PList::new(),
        last_tick: 0.,
    }
}

/// `log_info_to_json`
pub fn log_info_to_json(log: &LogInfo) -> Json {
    Json::assoc(vec![
        ("global_time", Json::Float(log.global_time)),
        ("story_time", Json::Float(log.story_time)),
        ("step_time", Json::Float(log.step_time)),
        ("next_depth", Json::Int(log.next_depth)),
        ("branch", Json::Int(log.branch)),
        ("cut", Json::Int(log.cut)),
    ])
}

fn float_of_json(j: &Json) -> JResult<f64> {
    match j {
        Json::Float(f) => Ok(*f),
        x => Err(type_error("Not a correct float", x)),
    }
}

/// `int_of_json` with the UB-36 fix (upstream said "Not a correct float")
fn int_of_json(j: &Json) -> JResult<i64> {
    match j {
        Json::Int(i) => Ok(*i),
        x => Err(type_error("Not a correct int", x)),
    }
}

/// `log_info_of_json` (a fresh `init_log_info ()` completed with the
/// fields; fields read right to left)
pub fn log_info_of_json(x: &Json) -> JResult<LogInfo> {
    let init = init_log_info();
    match x {
        Json::Assoc(l) if l.len() == 6 => {
            let nf = || type_error("Not a correct log_info", x);
            let get = |k: &str| kappa_ds::json_read::assoc(l, k).ok_or_else(nf);
            let cut = int_of_json(get("cut")?)?;
            let branch = int_of_json(get("branch")?)?;
            let next_depth = int_of_json(get("next_depth")?)?;
            let step_time = float_of_json(get("step_time")?)?;
            let story_time = float_of_json(get("story_time")?)?;
            let global_time = float_of_json(get("global_time")?)?;
            Ok(LogInfo { global_time, story_time, step_time, next_depth, branch, cut, ..init })
        }
        x => Err(type_error("Not a correct log_info", x)),
    }
}

/// `dump_short_log parameter log_info`
pub fn dump_short_log(parameters: &Parameters, log: &LogInfo) {
    let l = get_compression_status_logger(parameters);
    fprintf(
        l,
        "Remaining events: %i ; Stack size: %i ; ",
        &mut [Arg::I(log.current_stack.remaining_events), Arg::I(log.current_stack.stack_size)],
    );
    fprintf(
        l,
        "Total branch: %i ; Total cut: %i ; Current depth: %i @.",
        &mut [Arg::I(log.branch), Arg::I(log.cut), Arg::I(log.current_stack.current_branch)],
    );
}

/// `reset_log log` (clears the shared propagation array)
pub fn reset_log(log: LogInfo) -> LogInfo {
    log.propagation.borrow_mut().iter_mut().for_each(|x| *x = 0);
    let time = sys_time();
    LogInfo { step_time: time, story_time: time, ..log }
}

/// `ellapsed_time`
pub fn ellapsed_time(log: &LogInfo) -> f64 {
    sys_time() - log.story_time
}

/// `ellapsed_global_time`
pub fn ellapsed_global_time(log: &LogInfo) -> f64 {
    sys_time() - log.global_time
}

/// `set_time` (two clock readings: `step_time` first, record fields right
/// to left)
pub fn set_time(log: LogInfo) -> LogInfo {
    let step_time = sys_time();
    let story_time = sys_time();
    LogInfo { story_time, step_time, ..log }
}

/// `set_step_time`
pub fn set_step_time(log: LogInfo) -> LogInfo {
    LogInfo { step_time: sys_time(), ..log }
}

/// `set_start_compression` (= `set_time`)
pub fn set_start_compression(log: LogInfo) -> LogInfo {
    set_time(log)
}

/// `set_story_research_time`
pub fn set_story_research_time(log: LogInfo) -> LogInfo {
    let t = sys_time();
    let st = log.step_time;
    LogInfo { story_time: t - st, step_time: t, ..log }
}

pub fn set_concurrent_event_detection_time(log: LogInfo) -> LogInfo {
    log
}
pub fn set_concurrent_event_deletion_time(log: LogInfo) -> LogInfo {
    log
}
pub fn set_grid_generation(log: LogInfo) -> LogInfo {
    log
}
pub fn set_canonicalisation(log: LogInfo) -> LogInfo {
    log
}

/// `add_case i log` (OCaml raises `Invalid_argument "index out of
/// bounds"` outside 0..41)
fn add_case(i: i64, log: LogInfo) -> Result<LogInfo, Exn> {
    {
        let mut t = log.propagation.borrow_mut();
        match usize::try_from(i).ok().and_then(|i| t.get_mut(i)) {
            Some(x) => *x += 1,
            None => return Err(Exn::InvalidArgument("index out of bounds".into())),
        }
    }
    Ok(log)
}

/// `add_look_down_case i` (index `i + 36`)
pub fn add_look_down_case(i: i64, log: LogInfo) -> Result<LogInfo, Exn> {
    add_case(i + 36, log)
}
/// `add_look_up_case i` (index `i + 32`)
pub fn add_look_up_case(i: i64, log: LogInfo) -> Result<LogInfo, Exn> {
    add_case(i + 32, log)
}
/// `add_propagation_case_down i` (index `i + 16`)
pub fn add_propagation_case_down(i: i64, log: LogInfo) -> Result<LogInfo, Exn> {
    add_case(i + 16, log)
}
/// `add_propagation_case_up i` (index `i`)
pub fn add_propagation_case_up(i: i64, log: LogInfo) -> Result<LogInfo, Exn> {
    add_case(i, log)
}

/// `inc_cut`
pub fn inc_cut(log: LogInfo) -> LogInfo {
    match (log.stack.head().copied(), log.stack.tail().cloned()) {
        (Some(t), Some(q)) => LogInfo { current_stack: t, stack: q, cut: log.cut + 1, ..log },
        _ => log,
    }
}

/// `inc_branch`
pub fn inc_branch(log: LogInfo) -> LogInfo {
    let current_stack = StackHead { current_branch: log.current_stack.current_branch + 1, ..log.current_stack };
    LogInfo { stack: log.stack.cons(log.current_stack), branch: log.branch + 1, current_stack, ..log }
}

pub fn inc_n_kasim_events(log: LogInfo) -> LogInfo {
    log
}
pub fn inc_n_obs_events(log: LogInfo) -> LogInfo {
    log
}
pub fn inc_n_side_events(log: LogInfo) -> LogInfo {
    log
}
pub fn inc_n_init_events(log: LogInfo) -> LogInfo {
    log
}
pub fn inc_cut_events(log: LogInfo) -> LogInfo {
    log
}
pub fn inc_k_cut_events(_k: i64, log: LogInfo) -> LogInfo {
    log
}
pub fn reset_cut_events(log: LogInfo) -> LogInfo {
    log
}
pub fn inc_selected_events(log: LogInfo) -> LogInfo {
    log
}
pub fn inc_removed_events(log: LogInfo) -> LogInfo {
    log
}
pub fn set_global_cut(_n: i64, log: LogInfo) -> LogInfo {
    log
}
pub fn set_pseudo_inv(_n: i64, log: LogInfo) -> LogInfo {
    log
}

/// `dump_complete_log parameter log_info` (on the compression-status logger)
pub fn dump_complete_log(parameters: &Parameters, log: &LogInfo) {
    let l = get_compression_status_logger(parameters);
    let line = |fmt: &str, args: &mut [Arg<'_>]| {
        fprintf(l, fmt, args);
        print_newline(l);
    };
    line("/*", &mut []);
    line("Story profiling", &mut []);
    line("Ellapsed_time:                  %f", &mut [Arg::F(ellapsed_time(log))]);
    line("Story research time:            %f", &mut [Arg::F(log.story_time)]);
    line("Exploration depth:              %i", &mut [Arg::I(log.current_stack.current_branch)]);
    line("Exploration cuts:               %i", &mut [Arg::I(log.cut)]);
    line("***", &mut []);
    line("Propagation Hits:", &mut []);
    for (k, label) in PROPAGATION_LABELS.iter().enumerate().skip(1) {
        let v = log.propagation.borrow()[k];
        line("        %s %i", &mut [Arg::s(*label), Arg::I(v)]);
    }
    line("*/", &mut []);
}

/// `tick log_info`: true every 600 s of CPU time
pub fn tick(log: LogInfo) -> (bool, LogInfo) {
    let time = sys_time();
    if time - log.last_tick > 600. {
        (true, LogInfo { last_tick: time, ..log })
    } else {
        (false, log)
    }
}

/// Accessors for tests / callers
impl LogInfo {
    pub fn next_depth(&self) -> i64 {
        self.next_depth
    }
    pub fn branch(&self) -> i64 {
        self.branch
    }
    pub fn cut(&self) -> i64 {
        self.cut
    }
    pub fn story_time(&self) -> f64 {
        self.story_time
    }
    pub fn propagation(&self) -> Vec<i64> {
        self.propagation.borrow().clone()
    }
}
