//! Port of core/cflow/cflow_js_interface.ml: the state the JavaScript
//! server keeps about a story computation. KaStor always passes
//! `js_interface = None`, for which every `save_*`/`reset_*`/`redirect_*`
//! function is a no-op; the `Some` case updates the shared state as in
//! OCaml. The story tables and the error log are generic (`S`: the
//! `Utilities.story_table` of the caller, `E`: its error log).

use kappa_logging::loggers::Logger;
use kappa_params::remanent_parameters_sig::ProgressBar;
use std::cell::RefCell;

/// `cflow_state`
#[derive(Clone)]
pub struct CflowState<S, E> {
    pub std_logger: Option<Logger>,
    pub err_logger: Option<Logger>,
    pub profiling_logger: Option<Logger>,
    pub status_logger: Option<Logger>,
    pub current_phase: Option<String>,
    pub progress_bar: Option<ProgressBar>,
    pub causal_flows: Option<S>,
    pub trivial_compression: Option<S>,
    pub weak_compression: Option<S>,
    pub strong_compression: Option<S>,
    pub error_list: Option<E>,
}

/// The `cflow_state ref` of the JS interface
pub type Ptr<S, E> = RefCell<CflowState<S, E>>;

/// `init ()`
pub fn init<S, E>() -> Ptr<S, E> {
    RefCell::new(CflowState {
        std_logger: None,
        err_logger: None,
        profiling_logger: None,
        status_logger: None,
        current_phase: None,
        progress_bar: None,
        causal_flows: None,
        trivial_compression: None,
        weak_compression: None,
        strong_compression: None,
        error_list: None,
    })
}

/// `lift f cflow_state_ptr_opt data`
fn lift<S, E>(p: Option<&Ptr<S, E>>, f: impl FnOnce(&mut CflowState<S, E>)) {
    if let Some(p) = p {
        f(&mut p.borrow_mut())
    }
}

/// `save_current_phase_title`
pub fn save_current_phase_title<S, E>(p: Option<&Ptr<S, E>>, s: &str) {
    lift(p, |c| c.current_phase = Some(s.to_string()))
}
/// `reset_current_phase_title`
pub fn reset_current_phase_title<S, E>(p: Option<&Ptr<S, E>>) {
    lift(p, |c| c.current_phase = None)
}
/// `save_progress_bar`
pub fn save_progress_bar<S, E>(p: Option<&Ptr<S, E>>, bar: ProgressBar) {
    lift(p, |c| c.progress_bar = Some(bar))
}
/// `reset_progress_bar`
pub fn reset_progress_bar<S, E>(p: Option<&Ptr<S, E>>) {
    lift(p, |c| c.progress_bar = None)
}
/// `save_causal_flow_table`
pub fn save_causal_flow_table<S, E>(p: Option<&Ptr<S, E>>, t: S) {
    lift(p, |c| c.causal_flows = Some(t))
}
/// `save_trivial_compression_table`
pub fn save_trivial_compression_table<S, E>(p: Option<&Ptr<S, E>>, t: S) {
    lift(p, |c| c.trivial_compression = Some(t))
}
/// `save_weak_compression_table`
pub fn save_weak_compression_table<S, E>(p: Option<&Ptr<S, E>>, t: S) {
    lift(p, |c| c.weak_compression = Some(t))
}
/// `save_strong_compression_table`
pub fn save_strong_compression_table<S, E>(p: Option<&Ptr<S, E>>, t: S) {
    lift(p, |c| c.strong_compression = Some(t))
}
/// `save_error_list`
pub fn save_error_list<S, E>(p: Option<&Ptr<S, E>>, e: E) {
    lift(p, |c| c.error_list = Some(e))
}
/// `redirect_std_buffer`
pub fn redirect_std_buffer<S, E>(p: Option<&Ptr<S, E>>, l: Option<Logger>) {
    lift(p, |c| c.std_logger = l)
}
/// `redirect_err_buffer`
pub fn redirect_err_buffer<S, E>(p: Option<&Ptr<S, E>>, l: Option<Logger>) {
    lift(p, |c| c.err_logger = l)
}
/// `redirect_profiling_buffer`
pub fn redirect_profiling_buffer<S, E>(p: Option<&Ptr<S, E>>, l: Option<Logger>) {
    lift(p, |c| c.profiling_logger = l)
}
/// `redirect_branch_and_cut_buffer`
pub fn redirect_branch_and_cut_buffer<S, E>(p: Option<&Ptr<S, E>>, l: Option<Logger>) {
    lift(p, |c| c.status_logger = l)
}

/// `get_std_buffer`
pub fn get_std_buffer<S, E>(c: &CflowState<S, E>) -> Option<&Logger> {
    c.std_logger.as_ref()
}
/// `get_err_buffer`
pub fn get_err_buffer<S, E>(c: &CflowState<S, E>) -> Option<&Logger> {
    c.err_logger.as_ref()
}
/// `get_profiling_buffer`
pub fn get_profiling_buffer<S, E>(c: &CflowState<S, E>) -> Option<&Logger> {
    c.profiling_logger.as_ref()
}
/// `get_branch_and_cut_status`
pub fn get_branch_and_cut_status<S, E>(c: &CflowState<S, E>) -> Option<&Logger> {
    c.status_logger.as_ref()
}
/// `get_progress_bar`
pub fn get_progress_bar<S, E>(c: &CflowState<S, E>) -> Option<ProgressBar> {
    c.progress_bar
}
/// `get_current_phase_title`
pub fn get_current_phase_title<S, E>(c: &CflowState<S, E>) -> Option<&str> {
    c.current_phase.as_deref()
}
/// `get_causal_flow_table`
pub fn get_causal_flow_table<S, E>(c: &CflowState<S, E>) -> Option<&S> {
    c.causal_flows.as_ref()
}
/// `get_trivial_compression_table`
pub fn get_trivial_compression_table<S, E>(c: &CflowState<S, E>) -> Option<&S> {
    c.trivial_compression.as_ref()
}
/// `get_weak_compression_table`
pub fn get_weak_compression_table<S, E>(c: &CflowState<S, E>) -> Option<&S> {
    c.weak_compression.as_ref()
}
/// `get_strong_compression_table`
pub fn get_strong_compression_table<S, E>(c: &CflowState<S, E>) -> Option<&S> {
    c.strong_compression.as_ref()
}
/// `get_error_list`
pub fn get_error_list<S, E>(c: &CflowState<S, E>) -> Option<&E> {
    c.error_list.as_ref()
}
