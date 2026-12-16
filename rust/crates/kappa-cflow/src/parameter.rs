//! The global settings of `Parameter` (core/cli/parameter.ml) that the
//! causal-flow code reads: OCaml `ref`s become thread-local cells (KaStor
//! runs on one thread), the immutable expert values become constants.
//!
//! KaStor's command line sets `time_independent` (`--time-independent`);
//! `build_parameter` (cflow_handler) copies `cache_size`,
//! `time_independent` and `blacklist_events` into the parameter record when
//! it is built.

use std::cell::Cell;

thread_local! {
    static DEFAULT_EXT_ARRAY_SIZE: Cell<i64> = const { Cell::new(5) };
    static DEFAULT_GRAPH_SIZE: Cell<i64> = const { Cell::new(5) };
    static DEFAULT_LIFT_SET_SIZE: Cell<i64> = const { Cell::new(5) };
    static DEFAULT_HEAP_SIZE: Cell<i64> = const { Cell::new(5) };
    static DEBUG_MODE_ON: Cell<bool> = const { Cell::new(false) };
    static CACHE_SIZE: Cell<Option<i64>> = const { Cell::new(None) };
    static TIME_INDEPENDENT: Cell<bool> = const { Cell::new(false) };
    static BLACKLIST_EVENTS: Cell<bool> = const { Cell::new(false) };
}

/// `!defaultExtArraySize` (5)
pub fn default_ext_array_size() -> i64 {
    DEFAULT_EXT_ARRAY_SIZE.with(|c| c.get())
}
/// `defaultExtArraySize := n`
pub fn set_default_ext_array_size(n: i64) {
    DEFAULT_EXT_ARRAY_SIZE.with(|c| c.set(n))
}
/// `!defaultGraphSize`
pub fn default_graph_size() -> i64 {
    DEFAULT_GRAPH_SIZE.with(|c| c.get())
}
/// `!defaultLiftSetSize`
pub fn default_lift_set_size() -> i64 {
    DEFAULT_LIFT_SET_SIZE.with(|c| c.get())
}
/// `!defaultHeapSize`
pub fn default_heap_size() -> i64 {
    DEFAULT_HEAP_SIZE.with(|c| c.get())
}
/// `!debug_modeOn`
pub fn debug_mode_on() -> bool {
    DEBUG_MODE_ON.with(|c| c.get())
}
/// `debug_modeOn := b`
pub fn set_debug_mode_on(b: bool) {
    DEBUG_MODE_ON.with(|c| c.set(b))
}
/// `get_cache_size ()` (`!cache_size`)
pub fn get_cache_size() -> Option<i64> {
    CACHE_SIZE.with(|c| c.get())
}
/// `cache_size := x`
pub fn set_cache_size(x: Option<i64>) {
    CACHE_SIZE.with(|c| c.set(x))
}
/// `!time_independent`
pub fn time_independent() -> bool {
    TIME_INDEPENDENT.with(|c| c.get())
}
/// `time_independent := b`
pub fn set_time_independent(b: bool) {
    TIME_INDEPENDENT.with(|c| c.set(b))
}
/// `!blacklist_events`
pub fn blacklist_events() -> bool {
    BLACKLIST_EVENTS.with(|c| c.get())
}
/// `blacklist_events := b`
pub fn set_blacklist_events(b: bool) {
    BLACKLIST_EVENTS.with(|c| c.set(b))
}

/// `do_global_cut`
pub const DO_GLOBAL_CUT: bool = true;
/// `cut_pseudo_inverse_event`
pub const CUT_PSEUDO_INVERSE_EVENT: bool = true;
/// `do_local_cut`
pub const DO_LOCAL_CUT: bool = true;
/// `do_detect_separable_components`
pub const DO_DETECT_SEPARABLE_COMPONENTS: bool = true;
/// `look_up_for_better_cut`
pub const LOOK_UP_FOR_BETTER_CUT: bool = true;
/// `look_down_for_better_cut`
pub const LOOK_DOWN_FOR_BETTER_CUT: bool = true;
/// `log_number_of_causal_flows`
pub const LOG_NUMBER_OF_CAUSAL_FLOWS: bool = true;
/// `dump_grid_before_weak_compression`
pub const DUMP_GRID_BEFORE_WEAK_COMPRESSION: bool = false;
/// `dump_grid_before_strong_compression`
pub const DUMP_GRID_BEFORE_STRONG_COMPRESSION: bool = false;
/// `dump_grid_after_branching_during_weak_compression`
pub const DUMP_GRID_AFTER_BRANCHING_DURING_WEAK_COMPRESSION: bool = false;
/// `dump_grid_after_branching_during_strong_compression`
pub const DUMP_GRID_AFTER_BRANCHING_DURING_STRONG_COMPRESSION: bool = false;
/// `xlsweakFileName`
pub const XLS_WEAK_FILE_NAME: &str = "grid_weak_compression";
/// `xlsstrongFileName`
pub const XLS_STRONG_FILE_NAME: &str = "grid_strong_compression";

/// Tests: back to the OCaml initial values
pub fn reset() {
    set_default_ext_array_size(5);
    DEFAULT_GRAPH_SIZE.with(|c| c.set(5));
    DEFAULT_LIFT_SET_SIZE.with(|c| c.set(5));
    DEFAULT_HEAP_SIZE.with(|c| c.set(5));
    set_debug_mode_on(false);
    set_cache_size(None);
    set_time_independent(false);
    set_blacklist_events(false);
}
