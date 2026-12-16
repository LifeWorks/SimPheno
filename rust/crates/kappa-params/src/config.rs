//! Port of core/parameters/config.ml: the global, mutable configuration
//! (`ref`s set by the KaSa command line), with OCaml's defaults.
//!
//! Thread-local; read with [`get`] (a copy) and change with [`update`].
//! `Config.log` (= `stdout`) and `Config.formatter` (=
//! `Format.std_formatter`) are fixed here: [`log`] / [`formatter`].

use kappa_logging::channel::{Fmt, OutChannel};
use kappa_logging::graph_loggers_sig::{Color, Headkind, Shape};
use std::cell::RefCell;

pub const DATE: &str = "<2015.01.23";
pub const VERSION: &str = "4.01";

/// The `ref`s of config.ml
#[derive(Debug, Clone)]
pub struct Config {
    pub output_directory: String,
    pub output_cm_directory: String,
    pub output_im_directory: String,
    pub output_local_trace_directory: String,
    pub unsafe_: bool,
    pub trace: bool,
    pub syntax_version: String,
    pub dump_error_as_soon_as_they_occur: bool,
    pub file: Option<String>,
    pub link_mode: crate::remanent_parameters_sig::LinkMode,
    // influence map
    pub do_influence_map: bool,
    pub rule_shape: Shape,
    pub rule_color: Color,
    pub variable_shape: Shape,
    pub variable_color: Color,
    pub center_color: Color,
    pub wake_up_color: Color,
    pub inhibition_color: Color,
    pub wake_up_arrow: Headkind,
    pub inhibition_arrow: Headkind,
    pub influence_map_file: String,
    pub influence_map_format: String,
    pub prompt_full_var_def: bool,
    pub prompt_full_rule_def: bool,
    /// `(char, replacement chars)` in list order
    pub make_labels_compatible_with_dot: Vec<(u8, Vec<u8>)>,
    // contact map
    pub do_contact_map: bool,
    pub do_scc: bool,
    pub pure_contact: bool,
    pub contact_map_file: String,
    pub contact_map_format: String,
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
    // flow of information
    pub do_ode_flow_of_information: bool,
    pub do_stochastic_flow_of_information: bool,
    pub do_site_dependencies: bool,
    pub dump_site_dependencies: bool,
    // reachability
    pub do_reachability_analysis: bool,
    pub verbosity_level_for_reachability_analysis: String,
    pub dump_reachability_analysis_result: bool,
    pub dump_reachability_analysis_covering_classes: bool,
    pub dump_reachability_analysis_iteration: bool,
    pub dump_reachability_analysis_static: bool,
    pub dump_reachability_analysis_dynamic: bool,
    pub dump_reachability_analysis_diff: bool,
    pub dump_reachability_analysis_wl: bool,
    pub hide_reverse_rule_without_label_from_dead_rules: bool,
    pub hide_one_d_relations_from_cartesian_decomposition: bool,
    pub smash_relations: bool,
    pub use_natural_language: String,
    pub compute_local_traces: bool,
    pub show_rule_names_in_local_traces: bool,
    pub use_macrotransitions_in_local_traces: bool,
    pub add_singular_macrostates: bool,
    pub add_singular_microstates: bool,
    pub do_not_compress_trivial_losanges: bool,
    pub local_trace_prefix: String,
    pub local_trace_format: String,
    pub compute_separating_transitions: bool,
    // accuracy
    pub with_views_analysis: bool,
    pub with_site_across_bonds_analysis: bool,
    pub with_parallel_bonds_analysis: bool,
    pub with_dynamic_contact_map: String,
    pub with_counters_analysis: bool,
    pub counter_analysis_domain: String,
    pub view_accuracy_level: String,
    pub influence_map_accuracy_level: String,
    pub contact_map_accuracy_level: String,
    pub scc_accuracy_level: String,
    // symmetries
    pub do_symmetries: bool,
    pub rate_convention: String,
    // backdoors
    pub print_efficiency: bool,
    pub backdoor_nbr_of_scc: bool,
    pub backdoor_average_size_of_scc: bool,
    pub backdoor_nbr_of_constraints: bool,
    pub backdoor_nbr_of_nr_constraints: bool,
    pub backdoor_nbr_of_influences: bool,
    pub backdoor_nbr_of_rules: bool,
    pub backdoor_nbr_of_dead_rules: bool,
    pub backdoor_nbr_of_rules_with_non_weakly_reversible_transitions: bool,
    pub backdoor_nbr_of_non_weakly_reversible_transitions: bool,
    pub backdoor_timing: bool,
    pub backdoor_file: String,
    pub backdoor_directory: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            output_directory: "output".into(),
            output_cm_directory: "output".into(),
            output_im_directory: "output".into(),
            output_local_trace_directory: "output".into(),
            unsafe_: true,
            trace: false,
            syntax_version: "V4".into(),
            dump_error_as_soon_as_they_occur: false,
            file: None,
            link_mode: crate::remanent_parameters_sig::LinkMode::BoundIndices,
            do_influence_map: true,
            rule_shape: Shape::Rect,
            rule_color: Color::LightSkyBlue,
            variable_shape: Shape::Ellipse,
            variable_color: Color::PaleGreen,
            center_color: Color::Red,
            wake_up_color: Color::Green,
            inhibition_color: Color::Red,
            wake_up_arrow: Headkind::Normal,
            inhibition_arrow: Headkind::Tee,
            influence_map_file: "influence".into(),
            influence_map_format: "DOT".into(),
            prompt_full_var_def: false,
            prompt_full_rule_def: false,
            make_labels_compatible_with_dot: vec![(b'"', vec![b'\\', b'"']), (b'\\', vec![b'\\', b'\\'])],
            do_contact_map: true,
            do_scc: false,
            pure_contact: false,
            contact_map_file: "contact".into(),
            contact_map_format: "DOT".into(),
            binding_site_shape: Shape::Circle,
            binding_site_color: Color::Yellow,
            internal_site_shape: Shape::Ellipse,
            internal_site_color: Color::Green,
            counter_site_shape: Shape::House,
            counter_site_color: Color::Grey,
            agent_shape_array: Vec::new(),
            agent_color_array: Vec::new(),
            agent_shape_def: Shape::Rect,
            agent_color_def: Color::Blue,
            link_color: Color::Black,
            influence_color: Color::Red,
            influence_arrow: Headkind::Normal,
            do_ode_flow_of_information: false,
            do_stochastic_flow_of_information: false,
            do_site_dependencies: false,
            dump_site_dependencies: false,
            do_reachability_analysis: true,
            verbosity_level_for_reachability_analysis: "Low".into(),
            dump_reachability_analysis_result: true,
            dump_reachability_analysis_covering_classes: false,
            dump_reachability_analysis_iteration: false,
            dump_reachability_analysis_static: false,
            dump_reachability_analysis_dynamic: false,
            dump_reachability_analysis_diff: false,
            dump_reachability_analysis_wl: false,
            hide_reverse_rule_without_label_from_dead_rules: true,
            hide_one_d_relations_from_cartesian_decomposition: true,
            smash_relations: true,
            use_natural_language: "kappa".into(),
            compute_local_traces: false,
            show_rule_names_in_local_traces: true,
            use_macrotransitions_in_local_traces: false,
            add_singular_macrostates: false,
            add_singular_microstates: false,
            do_not_compress_trivial_losanges: false,
            local_trace_prefix: "Agent_trace_".into(),
            local_trace_format: "DOT".into(),
            compute_separating_transitions: false,
            with_views_analysis: true,
            with_site_across_bonds_analysis: true,
            with_parallel_bonds_analysis: true,
            with_dynamic_contact_map: "dynamic".into(),
            with_counters_analysis: true,
            counter_analysis_domain: "mi".into(),
            view_accuracy_level: "High".into(),
            influence_map_accuracy_level: "Direct".into(),
            contact_map_accuracy_level: "Low".into(),
            scc_accuracy_level: "High".into(),
            do_symmetries: false,
            rate_convention: "biochemist".into(),
            print_efficiency: false,
            backdoor_nbr_of_scc: false,
            backdoor_average_size_of_scc: false,
            backdoor_nbr_of_constraints: false,
            backdoor_nbr_of_nr_constraints: false,
            backdoor_nbr_of_influences: false,
            backdoor_nbr_of_rules: false,
            backdoor_nbr_of_dead_rules: false,
            backdoor_nbr_of_rules_with_non_weakly_reversible_transitions: false,
            backdoor_nbr_of_non_weakly_reversible_transitions: false,
            backdoor_timing: false,
            backdoor_file: "benchmark.tex".into(),
            backdoor_directory: String::new(),
        }
    }
}

thread_local! {
    static CONFIG: RefCell<Config> = RefCell::new(Config::default());
}

/// A copy of the current configuration
pub fn get() -> Config {
    CONFIG.with(|c| c.borrow().clone())
}

/// Change the configuration (`Config.x := v`)
pub fn update(f: impl FnOnce(&mut Config)) {
    CONFIG.with(|c| f(&mut c.borrow_mut()))
}

/// Tests: back to the defaults
pub fn reset() {
    CONFIG.with(|c| *c.borrow_mut() = Config::default());
}

/// `!Config.log` (= `stdout`)
pub fn log() -> OutChannel {
    OutChannel::stdout()
}

/// `!Config.formatter` (= `Format.std_formatter`)
pub fn formatter() -> Fmt {
    Fmt::Std
}
