//! Port of core/parameters/remanent_parameters_sig.ml (the parameter
//! records).
//!
//! Left out: `kasa_state` (`Remanent_state_signature.empty_engine_state`,
//! never read back through the parameters). Everything else of the OCaml
//! records is here.
//!
//! [`Parameters`] is cheap to clone (loggers and callbacks are shared
//! handles, the marshalisable part is behind an `Rc` and copied on
//! write), like OCaml's `{ p with ... }` record copies.

use crate::exception_without_parameter::Errors;
use crate::plist::PList;
use crate::symbol_table::SymbolTable;
use kappa_logging::graph_loggers_sig::{Color, Headkind, Shape};
use kappa_logging::loggers::Logger;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalledFrom {
    KaSa,
    KaSim,
    Internalised,
    Server,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccuracyLevel {
    None,
    Low,
    Medium,
    High,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkMode {
    BoundIndices,
    SiteAddress,
    BoundType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphFormat {
    Dot,
    Html,
    Dim,
    Gephi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReachabilityOutput {
    Raw,
    NaturalLanguage,
    Kappa,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountersDomain {
    Mi,
    NonRelational,
    AbstractMultiset,
    Octagons,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateConvention {
    NoCorrection,
    DivideByNbrOfAutosInLhs,
    Biochemist,
    Common,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxVersion {
    V3,
    V4,
}

#[derive(Debug, Clone)]
pub struct InfluenceMapOutput {
    pub im_directory: Option<String>,
    pub im_file: Option<String>,
    pub im_format: GraphFormat,
    pub rule_shape: Shape,
    pub rule_color: Color,
    pub variable_shape: Shape,
    pub variable_color: Color,
    pub wake_up_color: Color,
    pub inhibition_color: Color,
    pub wake_up_arrow: Headkind,
    pub inhibition_arrow: Headkind,
    pub prompt_full_var_def: bool,
    pub prompt_full_rule_def: bool,
    /// `char list CharMap.t`
    pub make_labels_compatible: BTreeMap<u8, Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct ContactMapOutput {
    pub cm_directory: Option<String>,
    pub cm_file: Option<String>,
    pub cm_format: GraphFormat,
    pub pure_contact: bool,
    pub binding_site_shape: Shape,
    pub binding_site_color: Color,
    pub internal_site_shape: Shape,
    pub internal_site_color: Color,
    pub counter_site_shape: Shape,
    pub counter_site_color: Color,
    pub agent_shape_array: Vec<Option<Shape>>,
    pub agent_color_array: Vec<Option<Color>>,
    pub agent_shape_def: Shape,
    pub agent_color_def: Color,
    pub link_color: Color,
    pub influence_color: Color,
    pub influence_arrow: Headkind,
}

#[derive(Debug, Clone)]
pub struct ReachabilityMapOutput {
    pub dump_reachability_analysis_result: bool,
    pub dump_reachability_analysis_covering_classes: bool,
    pub dump_reachability_analysis_iteration: bool,
    pub dump_reachability_analysis_static: bool,
    pub dump_reachability_analysis_dynamic: bool,
    pub dump_reachability_analysis_diff: bool,
    pub dump_reachability_analysis_wl: bool,
    pub hide_one_d_relations_from_cartesian_decomposition: bool,
    pub smash_relations: bool,
    pub compute_local_traces: bool,
    pub show_rule_names_in_local_traces: bool,
    pub format_for_local_traces: GraphFormat,
    pub use_macrotransitions_in_local_traces: bool,
    pub add_singular_macrostates: bool,
    pub add_singular_microstates: bool,
    pub ignore_trivial_losanges: bool,
    pub use_natural_language: ReachabilityOutput,
    pub trace_prefix: String,
    pub trace_directory: String,
    pub compute_separating_transitions: bool,
    pub hide_reverse_rule_without_label_from_dead_rules: bool,
}

#[derive(Debug, Clone)]
pub struct ReachabilityParameters {
    pub views: bool,
    pub site_across_bonds: bool,
    pub parallel_bonds: bool,
    pub dynamic_contact_map: bool,
    pub counters: bool,
    pub counter_domain: CountersDomain,
}

#[derive(Debug, Clone)]
pub struct Backdoors {
    pub backdoor_nbr_of_scc: bool,
    pub backdoor_average_size_of_scc: bool,
    pub backdoor_nbr_of_influences: bool,
    pub backdoor_nbr_of_constraints: bool,
    pub backdoor_nbr_of_nr_constraints: bool,
    pub backdoor_nbr_of_dead_rules: bool,
    pub backdoor_nbr_of_rules: bool,
    pub backdoor_nbr_of_non_weakly_reversible_transitions: bool,
    pub backdoor_nbr_of_rules_with_non_weakly_reversible_transitions: bool,
    pub backdoor_timing: bool,
    pub backdoor_file: String,
    pub backdoor_directory: String,
}

/// `marshalisable_parameters` (see the module doc for the missing fields)
#[derive(Debug, Clone)]
pub struct MarshalisableParameters {
    pub syntax_version: SyntaxVersion,
    pub unsafe_: bool,
    pub trace: bool,
    pub do_contact_map: bool,
    pub do_scc: bool,
    pub do_influence_map: bool,
    pub do_ode_flow_of_information: bool,
    pub do_stochastic_flow_of_information: bool,
    pub do_site_dependencies: bool,
    pub do_symmetries_analysis: bool,
    pub rate_convention: RateConvention,
    pub dump_site_dependencies: bool,
    pub do_reachability_analysis: bool,
    pub called_from: CalledFrom,
    pub dump_error_as_soon_as_they_occur: bool,
    pub file: Option<String>,
    pub prefix: String,
    pub call_stack: PList<String>,
    pub link_mode: LinkMode,
    pub influence_map_output: Rc<InfluenceMapOutput>,
    pub contact_map_output: Rc<ContactMapOutput>,
    pub reachability_analysis_parameters: Rc<ReachabilityParameters>,
    pub reachability_map_output: Rc<ReachabilityMapOutput>,
    pub influence_map_accuracy_level: AccuracyLevel,
    pub contact_map_accuracy_level: AccuracyLevel,
    pub scc_accuracy_level: AccuracyLevel,
    pub view_accuracy_level: AccuracyLevel,
    pub command_line: Rc<[String]>,
    pub html_mode: bool,
    pub empty_hashtbl_size: i64,
    pub backdoors: Rc<Backdoors>,
    /// `symbols`
    pub symbols: Rc<SymbolTable>,
    /// `launching_date` (`Unix.localtime (Unix.gettimeofday ())`)
    pub launching_date: Tm,
    /// `time_shift` (local hour - GMT hour)
    pub time_shift: i64,
    /// `hostname`
    pub hostname: String,
    /// `short_version` (`Version.version_string`)
    pub short_version: String,
    /// `version` (`Version.version_kasa_full_name`)
    pub version: String,
    /// `tk_interface`
    pub tk_interface: bool,
}

/// The fields of `Unix.tm` that are printed
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tm {
    pub tm_sec: i64,
    pub tm_min: i64,
    pub tm_hour: i64,
    pub tm_mday: i64,
    pub tm_mon: i64,
    pub tm_year: i64,
}

/// `save_progress_bar` argument: `bool * int * int * int`
pub type ProgressBar = (bool, i64, i64, i64);

/// `parameters`
#[derive(Clone)]
pub struct Parameters {
    pub logger_backdoor: Logger,
    pub logger: Logger,
    pub logger_err: Logger,
    pub profiler: Logger,
    pub compression_status: Logger,
    pub print_efficiency: bool,
    pub save_error_list: Rc<dyn Fn(&Errors)>,
    pub save_progress_bar: Rc<dyn Fn(ProgressBar)>,
    pub reset_progress_bar: Rc<dyn Fn()>,
    pub save_current_phase_title: Rc<dyn Fn(&str)>,
    pub reset_current_phase_title: Rc<dyn Fn()>,
    pub marshalisable_parameters: Rc<MarshalisableParameters>,
}

impl std::fmt::Debug for Parameters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parameters")
            .field("logger", &self.logger)
            .field("profiler", &self.profiler)
            .field("marshalisable_parameters", &self.marshalisable_parameters)
            .finish_non_exhaustive()
    }
}
