//! Port of core/parameters/remanent_parameters.ml (the parts used by
//! core/cflow, core/KaSa_rep/more_datastructures, core/error_handlers,
//! core/profiling and KaStor; laid out so that Phase 8 adds the KaSa
//! getters: symbol tables, influence/contact-map files, ...).
//!
//! Faithfulness points:
//! * [`get_parameters`] evaluates like OCaml: first the channels of the
//!   `called_from` mode (`KaSim`: the tasks profiling file
//!   `profiling.html`, opened once per process by `open_tasks_profiling`'s
//!   cache; `KaSa`: `output/profiling.html`, `Server`: none), then the
//!   record fields right to left in declaration order: the marshalisable
//!   part (where an invalid `Config` string prints on `stderr` and raises
//!   `Exit`, or `Failure` for the syntax version), ..., the `profiler`
//!   (`HTML_Tabular` on the channel: its preamble is printed then), then
//!   `logger_err`, `logger` (`TXT` on `std_formatter`), `logger_backdoor`.
//! * `dummy_parameters ~called_from` caches its value per closure; here
//!   per [`DummyParameters`] value.
//! * Every `open_logger_from_channel` makes a new formatter on the channel.

use crate::config::{self, Config};
use crate::exception_without_parameter::Errors;
use crate::kappa_files;
use crate::plist::PList;
use crate::remanent_parameters_sig::*;
use kappa_logging::channel::{self, Fmt, OpenFlags, OutChannel};
use kappa_logging::exn::Exn;
use kappa_logging::loggers::{self, Encoding, Logger};
use crate::symbol_table::{SymbolTable, SYMBOL_TABLE_V3, SYMBOL_TABLE_V4};
use std::cell::RefCell;
use std::rc::Rc;

fn eprint(s: &str) {
    ocaml_compat::stdio::print_err(s);
}

/// `add_extension_if_not_already_mentioned a ext`
pub fn add_extension_if_not_already_mentioned(a: &str, ext: &str) -> String {
    if a.len() < ext.len() || a.ends_with(ext) {
        a.to_string()
    } else {
        format!("{a}{ext}")
    }
}

fn check_dir(d: &str) {
    match std::fs::metadata(ocaml_compat::ostr::path(d)) {
        Ok(m) => {
            if !m.is_dir() {
                Fmt::Err.printf("'%s' is not a directory@.", &mut [ocaml_compat::format::Arg::s(d)]);
                channel::exit(1)
            }
        }
        Err(_) => kappa_files::mk_dir_r(d),
    }
}

/// `Remanent_parameters.open_out a ext` (adds `ext` if needed; exits 1 if
/// the directory is a file)
pub fn open_out(a: &str, ext: &str) -> Result<OutChannel, Exn> {
    let a = add_extension_if_not_already_mentioned(a, ext);
    check_dir(&crate::filename::dirname(&a));
    OutChannel::open_out(&a)
}

/// `Remanent_parameters.open_append a ext`
pub fn open_append(a: &str, ext: &str) -> Result<OutChannel, Exn> {
    let a2 = add_extension_if_not_already_mentioned(a, ext);
    check_dir(&crate::filename::dirname(&a2));
    match OutChannel::open_out_gen(OpenFlags { append: true, ..Default::default() }, 511, &a2) {
        Ok(c) => Ok(c),
        Err(_) => open_out(&a2, ext),
    }
}

/// `ext_format`
pub fn ext_format(x: GraphFormat) -> &'static str {
    match x {
        GraphFormat::Dot => ".dot",
        GraphFormat::Html => ".html",
        GraphFormat::Dim => ".dim.json",
        GraphFormat::Gephi => ".gexf",
    }
}

fn fetch_level_gen(s: &str, r: &str) -> Result<AccuracyLevel, Exn> {
    match r.to_ascii_lowercase().as_str() {
        "mute" | "none" => Ok(AccuracyLevel::None),
        "low" => Ok(AccuracyLevel::Low),
        "medium" => Ok(AccuracyLevel::Medium),
        "high" => Ok(AccuracyLevel::High),
        "complete" | "full" => Ok(AccuracyLevel::Full),
        x => {
            eprint(&format!("{s}: {x} is not a valid level !!!"));
            Err(Exn::Exit)
        }
    }
}

/// `fetch_graph_format`
pub fn fetch_graph_format(f: &str) -> Result<GraphFormat, Exn> {
    match f.to_ascii_lowercase().as_str() {
        "dot" => Ok(GraphFormat::Dot),
        "html" => Ok(GraphFormat::Html),
        "dim" => Ok(GraphFormat::Dim),
        "gephi" => Ok(GraphFormat::Gephi),
        x => {
            eprint(&format!("{x} is not a valid graph format !!!"));
            Err(Exn::Exit)
        }
    }
}

/// `fetch_accuracy_level`
pub fn fetch_accuracy_level(r: &str) -> Result<AccuracyLevel, Exn> {
    fetch_level_gen("an accuracy", r)
}

/// `fetch_verbosity_level`
pub fn fetch_verbosity_level(r: &str) -> Result<AccuracyLevel, Exn> {
    fetch_level_gen("a verbosity", r)
}

/// `fetch_rate_convention`
pub fn fetch_rate_convention(f: &str) -> Result<RateConvention, Exn> {
    match f.to_ascii_lowercase().as_str() {
        "kasim" => Ok(RateConvention::NoCorrection),
        "divide_by_nbr_of_autos_in_lhs" => Ok(RateConvention::DivideByNbrOfAutosInLhs),
        "biochemist" => Ok(RateConvention::Biochemist),
        x => {
            eprint(&format!("{x} is not a valid rate convention !!!"));
            Err(Exn::Exit)
        }
    }
}

/// `get_syntax_version ()`
pub fn get_syntax_version_config(c: &Config) -> Result<SyntaxVersion, Exn> {
    match c.syntax_version.as_str() {
        "4" | "v4" | "V4" => Ok(SyntaxVersion::V4),
        "3" | "v3" | "V3" => Ok(SyntaxVersion::V3),
        _ => Err(Exn::Failure("Syntax version should be either V3 or V4".into())),
    }
}

fn dir_slash(d: &str) -> String {
    if d.is_empty() {
        String::new()
    } else {
        format!("{d}/")
    }
}

/// `get_influence_map ()` (fields right to left: only `im_format` can fail)
fn get_influence_map_of_config(c: &Config) -> Result<InfluenceMapOutput, Exn> {
    let mut make_labels_compatible = std::collections::BTreeMap::new();
    for (a, l) in &c.make_labels_compatible_with_dot {
        make_labels_compatible.insert(*a, l.clone());
    }
    Ok(InfluenceMapOutput {
        im_format: fetch_graph_format(&c.influence_map_format)?,
        im_file: if c.influence_map_file.is_empty() { None } else { Some(c.influence_map_file.clone()) },
        im_directory: Some(dir_slash(&c.output_im_directory)),
        rule_shape: c.rule_shape,
        rule_color: c.rule_color,
        variable_shape: c.variable_shape,
        variable_color: c.variable_color,
        wake_up_color: c.wake_up_color,
        inhibition_color: c.inhibition_color,
        wake_up_arrow: c.wake_up_arrow,
        inhibition_arrow: c.inhibition_arrow,
        prompt_full_var_def: c.prompt_full_var_def,
        prompt_full_rule_def: c.prompt_full_rule_def,
        make_labels_compatible,
    })
}

fn get_contact_map_of_config(c: &Config) -> Result<ContactMapOutput, Exn> {
    Ok(ContactMapOutput {
        cm_format: fetch_graph_format(&c.contact_map_format)?,
        cm_file: if c.contact_map_file.is_empty() { None } else { Some(c.contact_map_file.clone()) },
        cm_directory: Some(dir_slash(&c.output_cm_directory)),
        pure_contact: c.pure_contact,
        binding_site_shape: c.binding_site_shape,
        binding_site_color: c.binding_site_color,
        internal_site_shape: c.internal_site_shape,
        internal_site_color: c.internal_site_color,
        counter_site_shape: c.counter_site_shape,
        counter_site_color: c.counter_site_color,
        agent_shape_array: c.agent_shape_array.clone(),
        agent_color_array: c.agent_color_array.clone(),
        agent_shape_def: c.agent_shape_def,
        agent_color_def: c.agent_color_def,
        link_color: c.link_color,
        influence_color: c.influence_color,
        influence_arrow: c.influence_arrow,
    })
}

fn reachability_map_0(c: &Config) -> ReachabilityMapOutput {
    ReachabilityMapOutput {
        dump_reachability_analysis_result: false,
        dump_reachability_analysis_iteration: false,
        dump_reachability_analysis_diff: false,
        dump_reachability_analysis_wl: false,
        dump_reachability_analysis_covering_classes: false,
        dump_reachability_analysis_static: false,
        dump_reachability_analysis_dynamic: false,
        hide_one_d_relations_from_cartesian_decomposition: false,
        compute_local_traces: false,
        compute_separating_transitions: false,
        show_rule_names_in_local_traces: false,
        use_macrotransitions_in_local_traces: false,
        ignore_trivial_losanges: false,
        add_singular_macrostates: false,
        add_singular_microstates: false,
        smash_relations: false,
        hide_reverse_rule_without_label_from_dead_rules: true,
        use_natural_language: ReachabilityOutput::Kappa,
        format_for_local_traces: GraphFormat::Dot,
        trace_prefix: "Agent_trace_".into(),
        trace_directory: dir_slash(&c.output_local_trace_directory),
    }
}

fn get_reachability_map_of_config(c: &Config) -> Result<ReachabilityMapOutput, Exn> {
    let level = fetch_verbosity_level(&c.verbosity_level_for_reachability_analysis)?;
    let mut r = reachability_map_0(c);
    if level >= AccuracyLevel::Low {
        r.dump_reachability_analysis_result = true;
    }
    if level >= AccuracyLevel::Medium {
        r.dump_reachability_analysis_iteration = true;
    }
    if level >= AccuracyLevel::High {
        r.dump_reachability_analysis_diff = true;
    }
    if level >= AccuracyLevel::Full {
        r.dump_reachability_analysis_wl = true;
    }
    // add_debugging_parameters_to_reachability_map: record fields right
    // to left; only format_for_local_traces can fail
    let trace_directory = dir_slash(&c.output_local_trace_directory);
    let trace_prefix = c.local_trace_prefix.clone();
    let format_for_local_traces = fetch_graph_format(&c.local_trace_format)?;
    r.hide_reverse_rule_without_label_from_dead_rules = c.hide_reverse_rule_without_label_from_dead_rules;
    r.hide_one_d_relations_from_cartesian_decomposition = c.hide_one_d_relations_from_cartesian_decomposition;
    r.smash_relations = c.smash_relations;
    r.use_natural_language = match c.use_natural_language.as_str() {
        "raw" | "RAW" | "Raw" => ReachabilityOutput::Raw,
        "English" | "ENGLISH" | "english" => ReachabilityOutput::NaturalLanguage,
        _ => ReachabilityOutput::Kappa,
    };
    r.compute_local_traces = c.compute_local_traces;
    r.compute_separating_transitions = c.compute_separating_transitions;
    r.ignore_trivial_losanges = c.do_not_compress_trivial_losanges;
    r.add_singular_macrostates = c.add_singular_macrostates;
    r.add_singular_microstates = c.add_singular_microstates;
    r.show_rule_names_in_local_traces = c.show_rule_names_in_local_traces;
    r.use_macrotransitions_in_local_traces = c.use_macrotransitions_in_local_traces;
    r.format_for_local_traces = format_for_local_traces;
    r.trace_prefix = trace_prefix;
    r.trace_directory = trace_directory;
    if c.trace {
        r.dump_reachability_analysis_covering_classes = c.dump_reachability_analysis_covering_classes;
        r.dump_reachability_analysis_static = c.dump_reachability_analysis_static;
        r.dump_reachability_analysis_dynamic = c.dump_reachability_analysis_dynamic;
    }
    Ok(r)
}

fn get_reachability_parameters(c: &Config) -> ReachabilityParameters {
    ReachabilityParameters {
        views: c.with_views_analysis,
        site_across_bonds: c.with_site_across_bonds_analysis,
        parallel_bonds: c.with_parallel_bonds_analysis,
        counters: c.with_counters_analysis,
        dynamic_contact_map: !matches!(c.with_dynamic_contact_map.to_ascii_lowercase().as_str(), "static"),
        counter_domain: match c.counter_analysis_domain.to_ascii_lowercase().as_str() {
            // UB-141 fixed: `octagons` (the documented key of --counters-accuracy) selects the octagons
            // domain; OCaml maps it to the `_ -> Mi` fallback.
            "octagon" | "octagons" | "oct" | "octo" => CountersDomain::Octagons,
            "abstract-multiset" | "am" | "abstract_multiset" => CountersDomain::AbstractMultiset,
            "non-relational" | "nr" | "non-rel" | "non_rel" | "non_relational" => CountersDomain::NonRelational,
            _ => CountersDomain::Mi,
        },
    }
}

thread_local! {
    static TASKS_PROFILING: RefCell<Option<OutChannel>> = const { RefCell::new(None) };
}

/// `open_tasks_profiling ()`: `Kappa_files.open_tasks_profiling`, cached
/// for the whole process
pub fn open_tasks_profiling() -> Result<OutChannel, Exn> {
    if let Some(c) = TASKS_PROFILING.with(|c| c.borrow().clone()) {
        return Ok(c);
    }
    let c = kappa_files::open_tasks_profiling()?;
    TASKS_PROFILING.with(|t| *t.borrow_mut() = Some(c.clone()));
    Ok(c)
}

/// Tests: forget the cached tasks-profiling channel
pub fn reset_tasks_profiling_cache() {
    TASKS_PROFILING.with(|t| *t.borrow_mut() = None);
}

fn fetch_backdoors(c: &Config) -> Backdoors {
    Backdoors {
        backdoor_nbr_of_scc: c.backdoor_nbr_of_scc,
        backdoor_average_size_of_scc: c.backdoor_average_size_of_scc,
        backdoor_nbr_of_constraints: c.backdoor_nbr_of_constraints,
        backdoor_nbr_of_nr_constraints: c.backdoor_nbr_of_nr_constraints,
        backdoor_nbr_of_influences: c.backdoor_nbr_of_influences,
        backdoor_nbr_of_dead_rules: c.backdoor_nbr_of_dead_rules,
        backdoor_nbr_of_rules: c.backdoor_nbr_of_rules,
        backdoor_nbr_of_non_weakly_reversible_transitions: c.backdoor_nbr_of_non_weakly_reversible_transitions,
        backdoor_nbr_of_rules_with_non_weakly_reversible_transitions: c
            .backdoor_nbr_of_rules_with_non_weakly_reversible_transitions,
        backdoor_timing: c.backdoor_timing,
        backdoor_file: c.backdoor_file.clone(),
        backdoor_directory: c.backdoor_directory.clone(),
    }
}

fn argv() -> Rc<[String]> {
    std::env::args_os().map(|a| ocaml_compat::ostr::of_os(&a)).collect()
}

/// `get_parameters ?html_mode ~called_from ()` (`html_mode` defaults to
/// true)
pub fn get_parameters(html_mode: Option<bool>, called_from: CalledFrom) -> Result<Parameters, Exn> {
    let html_mode = html_mode.unwrap_or(true);
    let c = config::get();
    // channel, channel_err, channel_backdoor, command
    let (channel, channel_err, channel_backdoor, command): (Option<OutChannel>, Option<Fmt>, Option<OutChannel>, Rc<[String]>) =
        match called_from {
            CalledFrom::Server => {
                (None, None, None, Rc::from(vec!["KaSa".to_string(), "(Interractive mode)".to_string()]))
            }
            CalledFrom::Internalised => (Some(OutChannel::stdout()), Some(Fmt::Err), Some(OutChannel::stdout()), argv()),
            CalledFrom::KaSim => (Some(open_tasks_profiling()?), None, None, argv()),
            CalledFrom::KaSa => {
                // the tuple is evaluated right to left: backdoor first
                let backdoor = if c.backdoor_nbr_of_rules
                    || c.backdoor_nbr_of_scc
                    || c.backdoor_average_size_of_scc
                    || c.backdoor_nbr_of_dead_rules
                    || c.backdoor_nbr_of_non_weakly_reversible_transitions
                    || c.backdoor_nbr_of_rules_with_non_weakly_reversible_transitions
                    || c.backdoor_nbr_of_constraints
                    || c.backdoor_nbr_of_nr_constraints
                    || c.backdoor_timing
                    || c.backdoor_nbr_of_influences
                {
                    match (c.backdoor_directory.as_str(), c.backdoor_file.as_str()) {
                        (_, "") => Some(OutChannel::stdout()),
                        ("", a) => Some(open_append(a, ".tex")?),
                        (a, b) => Some(open_append(&format!("{a}/{b}"), ".tex")?),
                    }
                } else {
                    None
                };
                let ch = match c.output_directory.as_str() {
                    "" => open_out("profiling", ".html")?,
                    a => open_out(&format!("{a}/profiling"), ".html")?,
                };
                (Some(ch), Some(Fmt::Err), backdoor, argv())
            }
        };
    // marshalisable_parameters: fields right to left
    let backdoors = Rc::new(fetch_backdoors(&c));
    let view_accuracy_level = fetch_accuracy_level(&c.view_accuracy_level)?;
    let scc_accuracy_level = fetch_accuracy_level(&c.scc_accuracy_level)?;
    let contact_map_accuracy_level = fetch_accuracy_level(&c.contact_map_accuracy_level)?;
    let influence_map_accuracy_level = match c.influence_map_accuracy_level.to_ascii_lowercase().as_str() {
        "indirect" => AccuracyLevel::Low,
        "direct" => AccuracyLevel::Medium,
        "realisable" | "realizable" => AccuracyLevel::High,
        _ => fetch_accuracy_level(&c.influence_map_accuracy_level)?,
    };
    let reachability_map_output = Rc::new(get_reachability_map_of_config(&c)?);
    let reachability_analysis_parameters = Rc::new(get_reachability_parameters(&c));
    let contact_map_output = Rc::new(get_contact_map_of_config(&c)?);
    let influence_map_output = Rc::new(get_influence_map_of_config(&c)?);
    let (hostname, time_shift, launching_date) = (gethostname(), time_shift(), localtime_now());
    let symbols = Rc::new(match get_syntax_version_config(&c)? {
        SyntaxVersion::V3 => SYMBOL_TABLE_V3,
        SyntaxVersion::V4 => SYMBOL_TABLE_V4,
    });
    let rate_convention = fetch_rate_convention(&c.rate_convention)?;
    let syntax_version = get_syntax_version_config(&c)?;
    let marshalisable_parameters = Rc::new(MarshalisableParameters {
        syntax_version,
        unsafe_: c.unsafe_,
        trace: c.trace,
        do_contact_map: c.do_contact_map,
        do_scc: c.do_scc,
        do_influence_map: c.do_influence_map,
        do_ode_flow_of_information: c.do_ode_flow_of_information,
        do_stochastic_flow_of_information: c.do_stochastic_flow_of_information,
        do_site_dependencies: c.do_site_dependencies,
        do_symmetries_analysis: c.do_symmetries,
        rate_convention,
        dump_site_dependencies: c.dump_site_dependencies,
        do_reachability_analysis: c.do_reachability_analysis,
        called_from,
        dump_error_as_soon_as_they_occur: c.dump_error_as_soon_as_they_occur,
        file: c.file.clone(),
        prefix: String::new(),
        call_stack: PList::new(),
        link_mode: c.link_mode,
        influence_map_output,
        contact_map_output,
        reachability_analysis_parameters,
        reachability_map_output,
        influence_map_accuracy_level,
        contact_map_accuracy_level,
        scc_accuracy_level,
        view_accuracy_level,
        command_line: command,
        html_mode,
        empty_hashtbl_size: 1,
        backdoors,
        symbols,
        launching_date,
        time_shift,
        hostname,
        short_version: VERSION_STRING.to_string(),
        version: version_kasa_full_name(),
        tk_interface: false,
    });
    // the other fields, right to left
    let compression_status = loggers::dummy_txt_logger();
    let profiler = match &channel {
        None => loggers::dummy_txt_logger(),
        Some(a) => loggers::open_logger_from_channel(Some(Encoding::HtmlTabular), a),
    };
    let logger_err = match &channel_err {
        None => loggers::dummy_txt_logger(),
        Some(f) => loggers::open_logger_from_formatter(None, f),
    };
    let logger = match &channel {
        None => loggers::dummy_txt_logger(),
        Some(_) => loggers::open_logger_from_formatter(None, &config::formatter()),
    };
    let logger_backdoor = match &channel_backdoor {
        None => loggers::dummy_txt_logger(),
        Some(ch) => loggers::open_logger_from_channel(None, ch),
    };
    Ok(Parameters {
        logger_backdoor,
        logger,
        logger_err,
        profiler,
        compression_status,
        print_efficiency: c.print_efficiency,
        save_error_list: Rc::new(|_| ()),
        save_progress_bar: Rc::new(|_| ()),
        reset_progress_bar: Rc::new(|| ()),
        save_current_phase_title: Rc::new(|_| ()),
        reset_current_phase_title: Rc::new(|| ()),
        marshalisable_parameters,
    })
}

/// `dummy_parameters ~called_from`: a closure computing `get_parameters`
/// once
#[derive(Debug)]
pub struct DummyParameters {
    called_from: CalledFrom,
    cache: RefCell<Option<Parameters>>,
}

/// `dummy_parameters ~called_from`
pub fn dummy_parameters(called_from: CalledFrom) -> DummyParameters {
    DummyParameters { called_from, cache: RefCell::new(None) }
}

impl DummyParameters {
    /// Apply the closure (`dummy_parameters ~called_from ()`)
    pub fn get(&self) -> Result<Parameters, Exn> {
        if let Some(p) = self.cache.borrow().clone() {
            return Ok(p);
        }
        let p = get_parameters(None, self.called_from)?;
        *self.cache.borrow_mut() = Some(p.clone());
        Ok(p)
    }
}

// ---- getters ----

pub fn get_marshalisable(p: &Parameters) -> &MarshalisableParameters {
    &p.marshalisable_parameters
}
pub fn get_logger(p: &Parameters) -> &Logger {
    &p.logger
}
pub fn get_logger_err(p: &Parameters) -> &Logger {
    &p.logger_err
}
pub fn get_logger_backdoor(p: &Parameters) -> &Logger {
    &p.logger_backdoor
}
pub fn get_profiler(p: &Parameters) -> &Logger {
    &p.profiler
}
pub fn get_compression_status_logger(p: &Parameters) -> &Logger {
    &p.compression_status
}
/// `get_log` (`!Config.log` = `stdout`)
pub fn get_log(_p: &Parameters) -> OutChannel {
    config::log()
}
pub fn get_prefix(p: &Parameters) -> &str {
    &p.marshalisable_parameters.prefix
}
pub fn get_call_stack(p: &Parameters) -> &PList<String> {
    &p.marshalisable_parameters.call_stack
}
pub fn get_trace(p: &Parameters) -> bool {
    p.marshalisable_parameters.trace
}
pub fn get_unsafe(p: &Parameters) -> bool {
    p.marshalisable_parameters.unsafe_
}
pub fn get_dump_error_as_soon_as_they_occur(p: &Parameters) -> bool {
    p.marshalisable_parameters.dump_error_as_soon_as_they_occur
}
pub fn get_link_mode(p: &Parameters) -> LinkMode {
    p.marshalisable_parameters.link_mode
}
pub fn get_called_from(p: &Parameters) -> CalledFrom {
    p.marshalisable_parameters.called_from
}
pub fn get_syntax_version(p: &Parameters) -> SyntaxVersion {
    p.marshalisable_parameters.syntax_version
}
pub fn get_file(p: &Parameters) -> Option<&str> {
    p.marshalisable_parameters.file.as_deref()
}
pub fn get_command_line(p: &Parameters) -> &[String] {
    &p.marshalisable_parameters.command_line
}
pub fn get_empty_hashtbl_size(p: &Parameters) -> i64 {
    p.marshalisable_parameters.empty_hashtbl_size
}
pub fn get_html_mode(p: &Parameters) -> bool {
    p.marshalisable_parameters.html_mode
}
pub fn get_print_efficiency(p: &Parameters) -> bool {
    p.print_efficiency
}
pub fn get_influence_map(p: &Parameters) -> &InfluenceMapOutput {
    &p.marshalisable_parameters.influence_map_output
}
pub fn get_contact_map(p: &Parameters) -> &ContactMapOutput {
    &p.marshalisable_parameters.contact_map_output
}
pub fn get_reachability_map(p: &Parameters) -> &ReachabilityMapOutput {
    &p.marshalisable_parameters.reachability_map_output
}
pub fn get_reachability_analysis_parameters(p: &Parameters) -> &ReachabilityParameters {
    &p.marshalisable_parameters.reachability_analysis_parameters
}
pub fn get_backdoors(p: &Parameters) -> &Backdoors {
    &p.marshalisable_parameters.backdoors
}
/// `get_make_labels_compatible_with_dot`
pub fn get_make_labels_compatible_with_dot(p: &Parameters) -> &std::collections::BTreeMap<u8, Vec<u8>> {
    &get_influence_map(p).make_labels_compatible
}
pub fn get_compute_local_traces(p: &Parameters) -> bool {
    get_reachability_map(p).compute_local_traces
}
/// `get_do_reachability_analysis`
pub fn get_do_reachability_analysis(p: &Parameters) -> bool {
    p.marshalisable_parameters.do_reachability_analysis || get_compute_local_traces(p)
}

/// `get_do_ODE_flow_of_information`
pub fn get_do_ode_flow_of_information(p: &Parameters) -> bool {
    p.marshalisable_parameters.do_ode_flow_of_information
}

/// `get_do_stochastic_flow_of_information`
pub fn get_do_stochastic_flow_of_information(p: &Parameters) -> bool {
    p.marshalisable_parameters.do_stochastic_flow_of_information
}

// ---- setters (new records, as OCaml's `{ p with ... }`) ----

fn upgrade(p: &Parameters, f: impl FnOnce(&mut MarshalisableParameters)) -> Parameters {
    let mut m = (*p.marshalisable_parameters).clone();
    f(&mut m);
    Parameters { marshalisable_parameters: Rc::new(m), ..p.clone() }
}

/// `set_prefix`
pub fn set_prefix(p: &Parameters, prefix: &str) -> Parameters {
    upgrade(p, |m| m.prefix = prefix.to_string())
}

/// `set_call_stack`
pub fn set_call_stack(p: &Parameters, call_stack: PList<String>) -> Parameters {
    upgrade(p, |m| m.call_stack = call_stack)
}

/// `set_trace`
pub fn set_trace(p: &Parameters, b: bool) -> Parameters {
    upgrade(p, |m| m.trace = b)
}

/// `update_prefix parameters suffix`
pub fn update_prefix(p: &Parameters, suffix: &str) -> Parameters {
    let s = format!("{}{suffix}", get_prefix(p));
    set_prefix(p, &s)
}

/// `update_call_stack parameters bool name`
pub fn update_call_stack(p: &Parameters, b: bool, name: Option<&str>) -> Parameters {
    let rep_bool = get_trace(p) || b;
    match (name, get_trace(p) == b) {
        (None, true) => p.clone(),
        (None, false) => set_trace(p, rep_bool),
        (Some(x), true) => set_call_stack(p, get_call_stack(p).cons(x.to_string())),
        (Some(x), false) => {
            let p2 = set_trace(p, rep_bool);
            set_call_stack(&p2, get_call_stack(p).cons(x.to_string()))
        }
    }
}

/// `set_print_efficiency`
pub fn set_print_efficiency(p: &Parameters, b: bool) -> Parameters {
    Parameters { print_efficiency: b, ..p.clone() }
}

/// `set_logger`
pub fn set_logger(p: &Parameters, logger: Logger) -> Parameters {
    Parameters { logger, ..p.clone() }
}

/// `save_error_list parameter error`
pub fn save_error_list(p: &Parameters, error: &Errors) {
    (p.save_error_list)(error)
}

/// `save_progress_bar parameter bar`
pub fn save_progress_bar(p: &Parameters, bar: ProgressBar) {
    (p.save_progress_bar)(bar)
}

/// `reset_progress_bar parameter ()`
pub fn reset_progress_bar(p: &Parameters) {
    (p.reset_progress_bar)()
}

/// `save_current_phase_title parameter s`
pub fn save_current_phase_title(p: &Parameters, s: &str) {
    (p.save_current_phase_title)(s)
}

/// `reset_current_phase_title parameter ()`
pub fn reset_current_phase_title(p: &Parameters) {
    (p.reset_current_phase_title)()
}

/// `Version.version_string` (see build.rs)
pub const VERSION_STRING: &str = env!("KAPPA_VERSION_STRING");

/// `Version.version_kasa_full_name`
pub fn version_kasa_full_name() -> String {
    format!("Kappa Static Analyzer ({VERSION_STRING})")
}

fn tm_of(t: libc::time_t, local: bool) -> Tm {
    // SAFETY: localtime_r/gmtime_r only write into the struct we pass
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        if local {
            libc::localtime_r(&t, &mut tm);
        } else {
            libc::gmtime_r(&t, &mut tm);
        }
    }
    Tm {
        tm_sec: i64::from(tm.tm_sec),
        tm_min: i64::from(tm.tm_min),
        tm_hour: i64::from(tm.tm_hour),
        tm_mday: i64::from(tm.tm_mday),
        tm_mon: i64::from(tm.tm_mon),
        tm_year: i64::from(tm.tm_year),
    }
}

fn now() -> libc::time_t {
    // SAFETY: time(NULL)
    unsafe { libc::time(std::ptr::null_mut()) }
}

/// `Unix.localtime (Unix.gettimeofday ())`
fn localtime_now() -> Tm {
    tm_of(now(), true)
}

/// `(Unix.localtime x).tm_hour - (Unix.gmtime x).tm_hour`
fn time_shift() -> i64 {
    let x = now();
    tm_of(x, true).tm_hour - tm_of(x, false).tm_hour
}

/// `try Unix.gethostname () with _ -> "javascript"`
fn gethostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer and its length
    let r = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if r != 0 {
        return "javascript".into();
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    ocaml_compat::ostr::of_bytes(&buf[..n])
}

/// `get_symbols`
pub fn get_symbols(p: &Parameters) -> &SymbolTable {
    &p.marshalisable_parameters.symbols
}

/// `get_launching_date`
pub fn get_launching_date(p: &Parameters) -> String {
    let m = &p.marshalisable_parameters;
    let t = m.launching_date;
    format!(
        "Analysis launched at {:04}/{:02}/{:02} {:02}:{:02}:{:02} (GMT{:+})",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec,
        m.time_shift
    )
}

/// `get_short_version` (the `version` field, as OCaml)
pub fn get_short_version(p: &Parameters) -> &str {
    &p.marshalisable_parameters.version
}

/// `get_full_version`
pub fn get_full_version(p: &Parameters) -> String {
    let m = &p.marshalisable_parameters;
    format!("{} (with{} Tk interface)", m.version, if m.tk_interface { "" } else { "out" })
}

/// `get_launched_where`
pub fn get_launched_where(p: &Parameters) -> &str {
    &p.marshalisable_parameters.hostname
}

/// `get_launched_when_and_where`
pub fn get_launched_when_and_where(p: &Parameters) -> String {
    format!("{} on {}", get_launching_date(p), get_launched_where(p))
}

// ---------------------------------------------------------------------------
// KaSa getters (Phase 8)

/// `open_contact_map_file parameters` (`Err`: the `Sys_error` of `open_out`)
pub fn open_contact_map_file(parameters: &Parameters) -> Result<Parameters, Exn> {
    let cm = get_contact_map(parameters);
    let channel = match (&cm.cm_file, &cm.cm_directory, ext_format(cm.cm_format)) {
        (None, _, _) => OutChannel::stdout(),
        (Some(a), None, ext) => open_out(a, ext)?,
        (Some(a), Some(d), ext) => open_out(&format!("{d}{a}"), ext)?,
    };
    Ok(set_logger(parameters, loggers::open_logger_from_channel(None, &channel)))
}

/// `get_rule_shape`
pub fn get_rule_shape(p: &Parameters) -> kappa_logging::graph_loggers_sig::Shape {
    get_influence_map(p).rule_shape
}
/// `get_rule_color`
pub fn get_rule_color(p: &Parameters) -> kappa_logging::graph_loggers_sig::Color {
    get_influence_map(p).rule_color
}
/// `get_variable_shape`
pub fn get_variable_shape(p: &Parameters) -> kappa_logging::graph_loggers_sig::Shape {
    get_influence_map(p).variable_shape
}
/// `get_variable_color`
pub fn get_variable_color(p: &Parameters) -> kappa_logging::graph_loggers_sig::Color {
    get_influence_map(p).variable_color
}
/// `get_wake_up_color`
pub fn get_wake_up_color(p: &Parameters) -> kappa_logging::graph_loggers_sig::Color {
    get_influence_map(p).wake_up_color
}
/// `get_inhibition_color`
pub fn get_inhibition_color(p: &Parameters) -> kappa_logging::graph_loggers_sig::Color {
    get_influence_map(p).inhibition_color
}
/// `get_wake_up_arrow`
pub fn get_wake_up_arrow(p: &Parameters) -> kappa_logging::graph_loggers_sig::Headkind {
    get_influence_map(p).wake_up_arrow
}
/// `get_inhibition_arrow`
pub fn get_inhibition_arrow(p: &Parameters) -> kappa_logging::graph_loggers_sig::Headkind {
    get_influence_map(p).inhibition_arrow
}

/// `open_influence_map_file parameters` (`Err`: the `Sys_error` of
/// `open_out`): a logger in the mode of the format (DOT, HTML_Graph,
/// Matrix, GEPHI)
pub fn open_influence_map_file(parameters: &Parameters) -> Result<Parameters, Exn> {
    let im = get_influence_map(parameters);
    let channel = match (&im.im_file, &im.im_directory, ext_format(im.im_format)) {
        (None, _, _) => OutChannel::stdout(),
        (Some(a), None, ext) => open_out(a, ext)?,
        (Some(a), Some(d), ext) => open_out(&format!("{d}{a}"), ext)?,
    };
    let mode = match im.im_format {
        GraphFormat::Dot => Encoding::Dot,
        GraphFormat::Html => Encoding::HtmlGraph,
        GraphFormat::Dim => Encoding::Matrix,
        GraphFormat::Gephi => Encoding::Gephi,
    };
    Ok(set_logger(parameters, loggers::open_logger_from_channel(Some(mode), &channel)))
}

/// `persistent_mode`
pub const PERSISTENT_MODE: bool = false;

/// `get_influence_map_accuracy_level`
pub fn get_influence_map_accuracy_level(p: &Parameters) -> AccuracyLevel {
    p.marshalisable_parameters.influence_map_accuracy_level
}

/// `get_contact_map_accuracy_level`
pub fn get_contact_map_accuracy_level(p: &Parameters) -> AccuracyLevel {
    p.marshalisable_parameters.contact_map_accuracy_level
}

/// `get_do_influence_map`
pub fn get_do_influence_map(p: &Parameters) -> bool {
    p.marshalisable_parameters.do_influence_map
}

/// `get_do_contact_map`
pub fn get_do_contact_map(p: &Parameters) -> bool {
    p.marshalisable_parameters.do_contact_map
}

/// `lexical_analysis_of_tested_only_patterns_is_required_by_the_influence_map`
pub fn lexical_analysis_of_tested_only_patterns_is_required_by_the_influence_map(p: &Parameters) -> bool {
    !matches!(get_influence_map_accuracy_level(p), AccuracyLevel::None) && get_do_influence_map(p)
}

/// `lexical_analysis_of_tested_only_patterns_is_required_by_the_contact_map`
pub fn lexical_analysis_of_tested_only_patterns_is_required_by_the_contact_map(p: &Parameters) -> bool {
    get_do_contact_map(p) && matches!(get_contact_map_accuracy_level(p), AccuracyLevel::Medium | AccuracyLevel::Low)
}

/// `lexical_analysis_of_tested_only_patterns`
pub fn lexical_analysis_of_tested_only_patterns(p: &Parameters) -> bool {
    PERSISTENT_MODE
        || lexical_analysis_of_tested_only_patterns_is_required_by_the_contact_map(p)
        || lexical_analysis_of_tested_only_patterns_is_required_by_the_influence_map(p)
}

// ---- KaSa contact map output (Phase 8) ----

/// `get_pure_contact`
pub fn get_pure_contact(p: &Parameters) -> bool {
    get_contact_map(p).pure_contact
}

// ---- Phase 8c: the reachability analysis getters (remanent_parameters.ml
// lines 638-712 and 1074-1200) ----

pub fn get_dump_reachability_analysis_result(p: &Parameters) -> bool {
    get_reachability_map(p).dump_reachability_analysis_result
}
pub fn get_dump_reachability_analysis_covering_classes(p: &Parameters) -> bool {
    get_reachability_map(p).dump_reachability_analysis_covering_classes
}
pub fn get_dump_reachability_analysis_iteration(p: &Parameters) -> bool {
    get_reachability_map(p).dump_reachability_analysis_iteration
}
pub fn get_dump_reachability_analysis_static(p: &Parameters) -> bool {
    get_reachability_map(p).dump_reachability_analysis_static
}
pub fn get_dump_reachability_analysis_dynamic(p: &Parameters) -> bool {
    get_reachability_map(p).dump_reachability_analysis_dynamic
}
pub fn get_dump_reachability_analysis_diff(p: &Parameters) -> bool {
    get_reachability_map(p).dump_reachability_analysis_diff
}
pub fn get_dump_reachability_analysis_wl(p: &Parameters) -> bool {
    get_reachability_map(p).dump_reachability_analysis_wl
}
/// `get_post_processing` (`use_natural_language` is not `Raw`)
pub fn get_post_processing(p: &Parameters) -> bool {
    !matches!(
        get_reachability_map(p).use_natural_language,
        crate::remanent_parameters_sig::ReachabilityOutput::Raw
    )
}
/// `get_backend_mode`
pub fn get_backend_mode(p: &Parameters) -> crate::remanent_parameters_sig::ReachabilityOutput {
    get_reachability_map(p).use_natural_language
}
pub fn get_hide_one_d_relations_from_cartesian_decomposition(p: &Parameters) -> bool {
    get_reachability_map(p).hide_one_d_relations_from_cartesian_decomposition
}
pub fn get_hide_reverse_rule_without_label_from_dead_rules(p: &Parameters) -> bool {
    get_reachability_map(p).hide_reverse_rule_without_label_from_dead_rules
}
pub fn get_smash_relations(p: &Parameters) -> bool {
    get_reachability_map(p).smash_relations
}
pub fn get_local_trace_format(p: &Parameters) -> crate::remanent_parameters_sig::GraphFormat {
    get_reachability_map(p).format_for_local_traces
}
pub fn get_compute_separating_transitions(p: &Parameters) -> bool {
    get_reachability_map(p).compute_separating_transitions
}
/// `set_compute_separating_transitions`
pub fn set_compute_separating_transitions(p: &Parameters, b: bool) -> Parameters {
    upgrade(p, |m| Rc::make_mut(&mut m.reachability_map_output).compute_separating_transitions = b)
}
/// `set_use_macrotransitions_in_local_traces`
pub fn set_use_macrotransitions_in_local_traces(p: &Parameters, b: bool) -> Parameters {
    upgrade(p, |m| Rc::make_mut(&mut m.reachability_map_output).use_macrotransitions_in_local_traces = b)
}
pub fn get_show_rule_names_in_local_traces(p: &Parameters) -> bool {
    get_reachability_map(p).show_rule_names_in_local_traces
}
pub fn get_use_macrotransitions_in_local_traces(p: &Parameters) -> bool {
    get_reachability_map(p).use_macrotransitions_in_local_traces
}
/// `get_ignore_local_losanges`
pub fn get_ignore_local_losanges(p: &Parameters) -> bool {
    get_reachability_map(p).ignore_trivial_losanges
}
pub fn get_add_singular_macrostates(p: &Parameters) -> bool {
    get_reachability_map(p).add_singular_macrostates
}
pub fn get_add_singular_microstates(p: &Parameters) -> bool {
    get_reachability_map(p).add_singular_microstates
}
pub fn get_local_trace_prefix(p: &Parameters) -> &str {
    &get_reachability_map(p).trace_prefix
}
pub fn get_local_trace_directory(p: &Parameters) -> &str {
    &get_reachability_map(p).trace_directory
}
pub fn get_view_analysis(p: &Parameters) -> bool {
    get_reachability_analysis_parameters(p).views
}
pub fn get_parallel_bonds_analysis(p: &Parameters) -> bool {
    get_reachability_analysis_parameters(p).parallel_bonds
}
pub fn get_site_across_bonds_analysis(p: &Parameters) -> bool {
    get_reachability_analysis_parameters(p).site_across_bonds
}
pub fn get_dynamic_contact_map(p: &Parameters) -> bool {
    get_reachability_analysis_parameters(p).dynamic_contact_map
}
pub fn get_counters_analysis(p: &Parameters) -> bool {
    get_reachability_analysis_parameters(p).counters
}
pub fn get_counters_domain(p: &Parameters) -> crate::remanent_parameters_sig::CountersDomain {
    get_reachability_analysis_parameters(p).counter_domain
}
pub fn get_scc_accuracy_level(p: &Parameters) -> crate::remanent_parameters_sig::AccuracyLevel {
    p.marshalisable_parameters.scc_accuracy_level
}
pub fn get_view_accuracy_level(p: &Parameters) -> crate::remanent_parameters_sig::AccuracyLevel {
    p.marshalisable_parameters.view_accuracy_level
}
pub fn get_do_scc(p: &Parameters) -> bool {
    p.marshalisable_parameters.do_scc
}

/// `get_compute_symmetries`
pub fn get_compute_symmetries(p: &Parameters) -> bool {
    p.marshalisable_parameters.do_symmetries_analysis
}

/// `get_rate_convention`
pub fn get_rate_convention(p: &Parameters) -> crate::remanent_parameters_sig::RateConvention {
    p.marshalisable_parameters.rate_convention
}

/// the reachability parameters the options give (Phase 8c: lets KaSa
/// decide which domains are selected before the parameters are built)
pub fn reachability_parameters_of_config(c: &Config) -> ReachabilityParameters {
    get_reachability_parameters(c)
}

#[cfg(test)]
mod ub141_tests {
    use super::*;

    fn domain(key: &str) -> CountersDomain {
        let c = Config { counter_analysis_domain: key.to_string(), ..Config::default() };
        get_reachability_parameters(&c).counter_domain
    }

    #[test]
    fn ub141_counters_accuracy_keys() {
        for k in ["octagons", "Octagons", "octagon", "Octagon", "oct", "Oct", "octo", "Octo"] {
            assert_eq!(domain(k), CountersDomain::Octagons, "{k}");
        }
        for k in ["mi", "MI", "Mi"] {
            assert_eq!(domain(k), CountersDomain::Mi, "{k}");
        }
        for k in ["non-relational", "Non-relational", "nr", "Nr", "non-rel", "non_rel", "non_relational"] {
            assert_eq!(domain(k), CountersDomain::NonRelational, "{k}");
        }
    }
}
