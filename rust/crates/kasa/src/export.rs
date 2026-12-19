//! Port of the parts of core/KaSa_rep/export/export.ml (the `Export`
//! functor, as instantiated by export_to_KaSa.ml) that Phase 8a needs:
//! `init`, `get_gen`, the compilation chain (`get_compilation`,
//! `get_refined_compil`, `get_prehandler`, `get_c_compilation`,
//! `get_handler`), `dump_c_compil` and the raw (Low accuracy) contact map;
//! Phase 8b: the quarks, the influence map at Low and Medium accuracy
//! (`output_internal_influence_map`) and the flows of information.

use crate::fe;
use crate::get_option::{get_option, GetOption};
use crate::Fatal;
use kappa_grammar::ast::ParsingCompil;
use std::rc::Rc;
use kappa_grammar::driver::{self, ParseOutcome, Syntax};
use kappa_kasa::frontend::cckappa_sig::{Compil, KappaHandler};
use kappa_kasa::frontend::ckappa_sig::CkCompil;
use kappa_kasa::public_data::AccuracyLevel;
use kappa_kasa::flow::ode_fragmentation;
use kappa_kasa::flow::ode_fragmentation_type::OdeFrag;
use kappa_kasa::frontend::handler;
use kappa_kasa::frontend::quark_type::Quarks;
use kappa_kasa::influence_map::{algebraic_construction, influence_map, print_quarks, quark};
use kappa_kasa::reachability_analysis::stochastic_classes;
use kappa_kasa::remanent_state::{self as rs, Init, InternalContactMap, InternalInfluenceMap, State};
use kappa_logging::loggers::{fprintf, print_newline};
use kappa_params::exception::warn;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    self as rp, get_called_from, get_full_version, get_launched_when_and_where, get_logger, get_trace,
};
use kappa_params::remanent_parameters_sig::{CalledFrom, GraphFormat, Parameters, SyntaxVersion};
use kappa_params::story_profiling::StepKind;
use ocaml_compat::format::Arg;

const FILE: &str = "core/KaSa_rep/export/export.ml";

/// `init ~called_from:KaSa ()` (no `?compil`): the second `get_option`,
/// the two header lines, `create_state`
pub fn init(args: &[String], input: &mut Vec<String>) -> Result<State, Fatal> {
    let (parameters, files) = match get_option(args, input) {
        GetOption::Ok(p, f) => (*p, f),
        GetOption::Exit0 => return Err(Fatal::Exit(0)),
        GetOption::BadOption => return Err(Fatal::Exn(Exn::Failure("bad option".into()))),
        GetOption::Exn(e) => return Err(Fatal::Exn(e)),
    };
    let log = get_logger(&parameters);
    fprintf(log, "%s", &mut [Arg::s(get_full_version(&parameters).as_str())]);
    print_newline(log);
    fprintf(log, "%s", &mut [Arg::s(get_launched_when_and_where(&parameters).as_str())]);
    print_newline(log);
    Ok(rs::create_state(None, parameters, Init::Files(files)))
}

/// `title_only_in_kasa`
pub(crate) fn title_only_in_kasa(parameters: &Parameters) -> bool {
    match get_called_from(parameters) {
        CalledFrom::Server | CalledFrom::Internalised | CalledFrom::KaSim => false,
        CalledFrom::KaSa => true,
    }
}

fn always(_: &Parameters) -> bool {
    true
}

/// The optional arguments of `get_gen`
pub(crate) struct Gen {
    pub(crate) debug_mode: bool,
    pub(crate) dump_result: bool,
    pub(crate) stack_title: Option<&'static str>,
    pub(crate) do_we_show_title: fn(&Parameters) -> bool,
    pub(crate) log_title: Option<&'static str>,
    pub(crate) log_main_title: Option<&'static str>,
    pub(crate) log_prefix: Option<&'static str>,
    pub(crate) phase: Option<StepKind>,
}

impl Default for Gen {
    fn default() -> Self {
        Gen {
            debug_mode: false,
            dump_result: false,
            stack_title: None,
            do_we_show_title: always,
            log_title: None,
            log_main_title: None,
            log_prefix: None,
            phase: None,
        }
    }
}

/// `compute_show_title do_we_show_title log_title state`
pub(crate) fn show_title(g: &Gen, state: &State) {
    let parameters = &state.parameters;
    if (g.do_we_show_title)(parameters) {
        if let Some(title) = g.log_title {
            let title = if title_only_in_kasa(parameters) { format!("{title}...") } else { format!("+ {title}") };
            fprintf(get_logger(parameters), "%s", &mut [Arg::s(title.as_str())]);
            print_newline(get_logger(parameters));
        }
    }
}

pub(crate) type Show<'a> = &'a dyn Fn(&State);
type Dump<'a, T> = &'a dyn Fn(State, &T) -> State;

/// `get_gen ... get compute state`
pub(crate) fn get_gen<T: Clone>(
    g: Gen,
    get: impl Fn(&State) -> Option<T>,
    compute: impl FnOnce(Show<'_>, State) -> Result<(State, T), Fatal>,
    dump: Option<Dump<'_, T>>,
    state: State,
) -> Result<(State, T), Fatal> {
    if let Some(a) = get(&state) {
        return Ok((state, a));
    }
    let parameters = state.parameters.clone();
    let parameters2 = rp::update_call_stack(&parameters, g.debug_mode, g.stack_title);
    let parameters2 = match g.log_prefix {
        None => parameters2,
        Some(prefix) => rp::set_prefix(&parameters2, prefix),
    };
    let state = State { parameters: parameters2.clone(), ..state };
    if let Some(title) = g.log_main_title {
        // printed on the logger of the old parameters, the newline on the
        // new one's (both are the same logger)
        fprintf(get_logger(&parameters), "%s", &mut [Arg::s(title)]);
        print_newline(get_logger(&parameters2));
    }
    let state = match &g.phase {
        None => state,
        Some(phase) => rs::add_event(phase.clone(), state),
    };
    let show = |s: &State| show_title(&g, s);
    let (state, output) = compute(&show, state)?;
    let state = match &g.phase {
        None => state,
        Some(phase) => rs::close_event(phase.clone(), state),
    };
    let state = if get_trace(&parameters2) || g.dump_result {
        match dump {
            None => state,
            Some(d) => d(state, &output),
        }
    } else {
        state
    };
    Ok((State { parameters, ..state }, output))
}

/// `Cli_init.get_ast_from_list_of_files syntax_version files`
fn get_ast_from_list_of_files(syntax: SyntaxVersion, files: &[String]) -> Result<ParsingCompil, Fatal> {
    let syntax = match syntax {
        SyntaxVersion::V3 => Syntax::V3,
        SyntaxVersion::V4 => Syntax::V4,
    };
    let read = |f: &str| -> Result<Vec<u8>, String> {
        std::fs::read(ocaml_compat::ostr::path(f)).map_err(|e| format!("Sys_error\u{0}{}: {}", f, crate::strerror(&e)))
    };
    let log = |l: &str| {
        ocaml_compat::stdio::with_out(|f| {
            f.print_string(l);
            f.print_newline();
        })
    };
    driver::parse_files_logged(syntax, files, read, &mut |l| log(l)).map_err(|o| match o {
        ParseOutcome::Errors(l) => {
            // Klexer4.compile / KappaLexer.compile: the first error, exit 3
            if let Some((m, loc)) = l.first() {
                ocaml_compat::stdio::with_err(|f| {
                    f.print_string(loc.to_ocaml_string());
                    f.print_space();
                    f.print_string(m);
                    f.print_newline();
                });
            }
            Fatal::Exit(3)
        }
        ParseOutcome::InternalError(..) => Fatal::Text("ExceptionDefn.Internal_Error(_)".into()),
        ParseOutcome::Escaped(s) => match s.split_once('\u{0}') {
            Some(("Sys_error", m)) => Fatal::Exn(Exn::SysError(m.to_string())),
            _ if s.starts_with("Sys_error") => Fatal::Text(s),
            _ if s == "Parse_error" => Fatal::Exn(Exn::ParseError),
            _ => Fatal::Exn(Exn::Failure(s)),
        },
        ParseOutcome::Diverges => Fatal::Diverges,
        ParseOutcome::Ok(_) => Fatal::Text("unexpected parse outcome".into()),
    })
}

/// `get_compilation`
pub fn get_compilation(state: State) -> Result<(State, Rc<ParsingCompil>), Fatal> {
    get_gen(
        Gen { phase: Some(StepKind::KaSaLexing), ..Gen::default() },
        |s| s.compilation.clone(),
        |show, state| {
            let syntax = rp::get_syntax_version(&state.parameters);
            let compil = match &state.init {
                Init::Compil(c) => Rc::new((**c).clone()),
                Init::Files(files) => {
                    show(&state);
                    Rc::new(get_ast_from_list_of_files(syntax, files)?)
                }
            };
            Ok((State { compilation: Some(compil.clone()), ..state }, compil))
        },
        None,
        state,
    )
}

/// `get_refined_compil`
pub fn get_refined_compil(state: State) -> Result<(State, Rc<CkCompil>), Fatal> {
    get_gen(
        Gen {
            stack_title: Some("Prepreprocess.translate_compil"),
            phase: Some(StepKind::KaSimCompilation),
            ..Gen::default()
        },
        |s| s.refined_compilation.clone(),
        |show, state| {
            let (state, compil) = get_compilation(state)?;
            let errors = state.errors.clone();
            let parameters = state.parameters.clone();
            show(&state);
            let (errors, refined) = fe::translate_compil(&parameters, errors, &compil);
            let refined = Rc::new(refined);
            Ok((State { errors, refined_compilation: Some(refined.clone()), ..state }, refined))
        },
        None,
        state,
    )
}

/// `get_prehandler`
pub fn get_prehandler(state: State) -> Result<(State, Rc<KappaHandler>), Fatal> {
    let dump = |state: State, handler: &Rc<KappaHandler>| {
        let errors = fe::print_handler(&state.parameters, state.errors.clone(), handler);
        State { errors, ..state }
    };
    get_gen(
        Gen {
            stack_title: Some("List_tokens.scan_compil"),
            log_prefix: Some("Signature:"),
            phase: Some(StepKind::KaSaLexing),
            ..Gen::default()
        },
        |s| s.handler.clone(),
        |show, state| {
            let (state, refined) = get_refined_compil(state)?;
            let parameters = state.parameters.clone();
            let errors = state.errors.clone();
            show(&state);
            let (errors, handler) = fe::scan_compil(&parameters, errors, &refined);
            let handler = Rc::new(handler);
            Ok((State { errors, handler: Some(handler.clone()), ..state }, handler))
        },
        Some(&dump),
        state,
    )
}

/// `compute_c_compilation_handler`
/// the c_compil and the handler
type CompilAndHandler = (Rc<Compil>, Rc<KappaHandler>);

fn compute_c_compilation_handler(show: Show<'_>, state: State) -> Result<(State, CompilAndHandler), Fatal> {
    let parameters = state.parameters.clone();
    let (state, refined) = get_refined_compil(state)?;
    let (state, handler) = get_prehandler(state)?;
    let error = state.errors.clone();
    show(&state);
    let (error, handler, c_compil) = fe::translate_c_compil(&parameters, error, &handler, &refined);
    let (handler, c_compil) = (Rc::new(handler), Rc::new(c_compil));
    Ok((
        State { errors: error, handler: Some(handler.clone()), c_compil: Some(c_compil.clone()), ..state },
        (c_compil, handler),
    ))
}

/// `get_c_compilation`
pub fn get_c_compilation(state: State) -> Result<(State, Rc<Compil>), Fatal> {
    get_gen(
        Gen {
            stack_title: Some("Preprocess.translate_c_compil"),
            log_prefix: Some("Compilation:"),
            do_we_show_title: title_only_in_kasa,
            log_title: Some("Compiling"),
            phase: Some(StepKind::KaSaLinking),
            ..Gen::default()
        },
        |s| s.c_compil.clone(),
        |show, state| compute_c_compilation_handler(show, state).map(|(s, (c, _))| (s, c)),
        None,
        state,
    )
}

/// `get_handler`
pub fn get_handler(state: State) -> Result<(State, Rc<KappaHandler>), Fatal> {
    get_gen(
        Gen {
            stack_title: Some("Preprocess.translate_c_compil"),
            do_we_show_title: title_only_in_kasa,
            log_title: Some("Compiling"),
            phase: Some(StepKind::KaSaLinking),
            ..Gen::default()
        },
        |s| s.handler.clone(),
        |show, state| compute_c_compilation_handler(show, state).map(|(s, (_, h))| (s, h)),
        None,
        state,
    )
}

/// `dump_c_compil state c_compil`
pub fn dump_c_compil(state: State, c_compil: &Compil) -> Result<State, Fatal> {
    let (state, handler) = get_handler(state)?;
    let errors = fe::print_compil(&state.parameters, state.errors.clone(), &handler, c_compil);
    Ok(State { errors, ..state })
}

/// `get_raw_internal_contact_map`
fn get_raw_internal_contact_map(state: State) -> Result<(State, InternalContactMap), Fatal> {
    get_gen(
        Gen {
            do_we_show_title: title_only_in_kasa,
            log_title: Some("Generating the raw contact map"),
            ..Gen::default()
        },
        |s| rs::get_internal_contact_map(AccuracyLevel::Low, s),
        |show, state| {
            let (state, _) = get_compilation(state)?;
            let (state, handler) = get_handler(state)?;
            show(&state);
            let (state, c_compil) = get_c_compilation(state)?;
            let parameters = rp::update_prefix(&state.parameters, "Compilation:");
            let error = state.errors.clone();
            let error = if get_trace(&parameters) { fe::print_compil(&parameters, error, &handler, &c_compil) } else { error };
            let (error, contact_map) = fe::export_contact_map(&parameters, error, &handler);
            let state = State { errors: error, ..state };
            Ok((rs::set_internal_contact_map(AccuracyLevel::Low, contact_map.clone(), state), contact_map))
        },
        None,
        state,
    )
}

/// `output_internal_contact_map ~accuracy_level:Low state` (the other
/// accuracy levels need the reachability analysis: Phase 8c)
pub fn output_internal_contact_map_low(state: State) -> Result<State, Fatal> {
    output_internal_contact_map(AccuracyLevel::Low, state)
}

/// `output_internal_contact_map ~accuracy_level state`
pub fn output_internal_contact_map(level: AccuracyLevel, state: State) -> Result<State, Fatal> {
    let parameters = state.parameters.clone();
    let (state, contact_map) = get_internal_contact_map(level, state)?;
    let (state, handler) = get_handler(state)?;
    let error = state.errors.clone();
    let scc = state.internal_scc_decomposition.clone();
    let error = match rp::get_contact_map(&parameters).cm_format {
        GraphFormat::Dot => fe::dot_of_contact_map(&parameters, error, &handler, &scc, &contact_map),
        GraphFormat::Gephi => fe::gexf_of_contact_map(&parameters, error, &handler, &scc, &contact_map),
        GraphFormat::Html | GraphFormat::Dim => warn(&parameters, error, (FILE, 1619), "", Exn::Exit, ()).0,
    };
    Ok(State { errors: error, ..state })
}

// ---------------------------------------------------------------------------
// Phase 8b: quarks, influence map (Low and Medium accuracy), flows

/// `Quark.local_trace` and `Print_quarks.trace` (both `false`)
const QUARK_LOCAL_TRACE: bool = false;
const PRINT_QUARKS_TRACE: bool = false;

/// `get_quark_map`
pub fn get_quark_map(state: State) -> Result<(State, Rc<Quarks>), Fatal> {
    get_gen(
        Gen {
            debug_mode: QUARK_LOCAL_TRACE,
            stack_title: Some("Quark.quarkify"),
            log_prefix: Some("Quarks:"),
            ..Gen::default()
        },
        |s| s.quark_map.clone(),
        |show, state| {
            let parameters = state.parameters.clone();
            let error = state.errors.clone();
            let (state, c_compil) = get_c_compilation(state)?;
            let (state, handler) = get_handler(state)?;
            show(&state);
            let (error, quark_map) = quark::quarkify(&parameters, error, &handler, &c_compil);
            let error = if get_trace(&parameters) || PRINT_QUARKS_TRACE {
                print_quarks::print_quarks(&parameters, error, &handler, &quark_map)
            } else {
                error
            };
            let quark_map = Rc::new(quark_map);
            Ok((State { errors: error, quark_map: Some(quark_map.clone()), ..state }, quark_map))
        },
        None,
        state,
    )
}

fn im_accuracy(parameters: &Parameters) -> AccuracyLevel {
    use kappa_params::remanent_parameters_sig::AccuracyLevel as A;
    match rp::get_influence_map_accuracy_level(parameters) {
        A::None | A::Low => AccuracyLevel::Low,
        A::Medium => AccuracyLevel::Medium,
        A::High | A::Full => AccuracyLevel::High,
    }
}

fn get_cached_im(level: AccuracyLevel) -> impl Fn(&State) -> Option<Rc<InternalInfluenceMap>> {
    move |s: &State| s.internal_influence_map.find_option(&level).cloned()
}

/// `compute_raw_internal_influence_map`
fn compute_raw_internal_influence_map(show: Show<'_>, state: State) -> Result<(State, Rc<InternalInfluenceMap>), Fatal> {
    let parameters = state.parameters.clone();
    let (state, compil) = get_c_compilation(state)?;
    let (state, quark_map) = get_quark_map(state)?;
    let (state, handler) = get_handler(state)?;
    let error = state.errors.clone();
    let nrules = handler::nrules(&parameters, &error, &handler);
    let nvars = handler::nvars(&parameters, &error, &handler);
    let nodes: Vec<i64> = kappa_toolset::misc_sa::list_0_n(nrules + nvars - 1);
    show(&state);
    let (error, wake_up_map, inhibition_map) =
        influence_map::compute_influence_map(&parameters, error, &handler, &quark_map, nrules);
    let low = (get_trace(&parameters) || PRINT_QUARKS_TRACE)
        && rp::get_influence_map_accuracy_level(&parameters) == kappa_params::remanent_parameters_sig::AccuracyLevel::Low;
    let error = if low { print_quarks::print_wake_up_map(&parameters, error, &handler, &compil, &wake_up_map) } else { error };
    let error =
        if low { print_quarks::print_inhibition_map(&parameters, error, &handler, &compil, &inhibition_map) } else { error };
    let im = Rc::new((nodes, wake_up_map, inhibition_map));
    let internal_influence_map = state.internal_influence_map.add(AccuracyLevel::Low, im.clone());
    Ok((State { errors: error, internal_influence_map, ..state }, im))
}

/// `get_raw_internal_influence_map`
fn get_raw_internal_influence_map(state: State) -> Result<(State, Rc<InternalInfluenceMap>), Fatal> {
    get_gen(
        Gen {
            do_we_show_title: title_only_in_kasa,
            log_prefix: Some("Influence_map:"),
            log_main_title: Some("Generating the raw influence map..."),
            phase: Some(StepKind::InternalInfluenceMap("raw".into())),
            ..Gen::default()
        },
        get_cached_im(AccuracyLevel::Low),
        compute_raw_internal_influence_map,
        None,
        state,
    )
}

/// `compute_intermediary_internal_influence_map`. The OCaml function also
/// runs `compute_pos_of_rules_and_vars` and `convert_influence_map` (the
/// `Public_data` views of the map, for the API): KaSa never reads them and
/// their error logs are overwritten by the `error` taken before them
/// (export.ml lines 409-454), so they have no observable effect on KaSa
/// and are only run for the API views (`export_api::api_views`, Phase 8d:
/// they fill the caches the API reads).
fn compute_intermediary_internal_influence_map(
    show: Show<'_>,
    state: State,
) -> Result<(State, Rc<InternalInfluenceMap>), Fatal> {
    let (state, handler) = get_handler(state)?;
    let (state, compil) = get_c_compilation(state)?;
    let (state, raw) = get_raw_internal_influence_map(state)?;
    let parameters = state.parameters.clone();
    let error = state.errors.clone();
    // the API views (Phase 8d): computed for their caches only, their
    // errors are dropped (`error` was read before)
    let state = if crate::export_api::api_views() {
        crate::export_api::compute_pos_of_rules_and_vars(&|_: &State| (), state)?.0
    } else {
        state
    };
    show(&state);
    let (error, wake_up_map) =
        algebraic_construction::filter_influence(&parameters, error, &handler, &compil, &raw.1, true);
    let (error, inhibition_map) =
        algebraic_construction::filter_influence(&parameters, error, &handler, &compil, &raw.2, false);
    let im = Rc::new((raw.0.clone(), wake_up_map, inhibition_map));
    let internal_influence_map = state.internal_influence_map.add(AccuracyLevel::Medium, im.clone());
    let state = if crate::export_api::api_views() {
        let state = State { internal_influence_map: internal_influence_map.clone(), ..state };
        let (state, output) = crate::export_api::convert_influence_map(state, &im)?;
        State { influence_map: state.influence_map.add(AccuracyLevel::Medium, output), ..state }
    } else {
        state
    };
    let trace = get_trace(&parameters) || PRINT_QUARKS_TRACE;
    let error = if trace { print_quarks::print_wake_up_map(&parameters, error, &handler, &compil, &im.1) } else { error };
    let error = if trace { print_quarks::print_inhibition_map(&parameters, error, &handler, &compil, &im.2) } else { error };
    Ok((State { errors: error, internal_influence_map, ..state }, im))
}

/// `get_intermediary_internal_influence_map`
fn get_intermediary_internal_influence_map(state: State) -> Result<(State, Rc<InternalInfluenceMap>), Fatal> {
    get_gen(
        Gen {
            log_prefix: Some("Influence_map:"),
            log_title: Some("Refining the influence map"),
            phase: Some(StepKind::InternalInfluenceMap("medium".into())),
            ..Gen::default()
        },
        get_cached_im(AccuracyLevel::Medium),
        compute_intermediary_internal_influence_map,
        None,
        state,
    )
}

/// `get_internal_influence_map ~accuracy_level state` (High and Full need
/// the reachability analysis: Phase 8c; `unported` refuses them first)
pub fn get_internal_influence_map(level: AccuracyLevel, state: State) -> Result<(State, Rc<InternalInfluenceMap>), Fatal> {
    match level {
        AccuracyLevel::Low => get_raw_internal_influence_map(state),
        AccuracyLevel::Medium => get_intermediary_internal_influence_map(state),
        AccuracyLevel::High | AccuracyLevel::Full => get_high_res_internal_influence_map(state),
    }
}

/// `compute_high_res_internal_influence_map`. The error log is read
/// before the reachability analysis runs, so what the analysis logs is
/// dropped (as in OCaml). `convert_influence_map` is not run (see
/// [`compute_intermediary_internal_influence_map`]).
fn compute_high_res_internal_influence_map(
    show: Show<'_>,
    state: State,
) -> Result<(State, Rc<InternalInfluenceMap>), Fatal> {
    let (state, handler) = get_handler(state)?;
    let (state, compil) = get_c_compilation(state)?;
    let (state, medium) = get_intermediary_internal_influence_map(state)?;
    let parameters = state.parameters.clone();
    let error = state.errors.clone();
    let (state, analyzer) = get_reachability_analysis(state)?;
    show(&state);
    let mut maybe_reachable = |error, pattern: &kappa_kasa::frontend::cckappa_sig::Mixture| {
        analyzer.borrow_mut().maybe_reachable(error, kappa_reachability::analyzer_headers::PatternMatchingFlag::Morphisms, pattern)
    };
    let (error, wake_up_map) = algebraic_construction::filter_influence_high(
        &mut maybe_reachable,
        &parameters,
        &handler,
        error,
        &compil,
        &medium.1,
        true,
    );
    let (error, inhibition_map) = algebraic_construction::filter_influence_high(
        &mut maybe_reachable,
        &parameters,
        &handler,
        error,
        &compil,
        &medium.2,
        false,
    );
    let im = Rc::new((medium.0.clone(), wake_up_map, inhibition_map));
    let internal_influence_map = state.internal_influence_map.add(AccuracyLevel::High, im.clone());
    // the API view (Phase 8d): its conversion errors are kept
    let (state, error) = if crate::export_api::api_views() {
        let state = State { errors: error, internal_influence_map: internal_influence_map.clone(), ..state };
        let (state, output) = crate::export_api::convert_influence_map(state, &im)?;
        let state = State { influence_map: state.influence_map.add(AccuracyLevel::High, output), ..state };
        let error = state.errors.clone();
        (state, error)
    } else {
        (state, error)
    };
    let trace = get_trace(&parameters) || PRINT_QUARKS_TRACE;
    let error = if trace { print_quarks::print_wake_up_map(&parameters, error, &handler, &compil, &im.1) } else { error };
    let error = if trace { print_quarks::print_inhibition_map(&parameters, error, &handler, &compil, &im.2) } else { error };
    Ok((State { errors: error, internal_influence_map, ..state }, im))
}

/// `get_high_res_internal_influence_map`
fn get_high_res_internal_influence_map(state: State) -> Result<(State, Rc<InternalInfluenceMap>), Fatal> {
    get_gen(
        Gen {
            log_prefix: Some("Influence_map:"),
            log_title: Some("Refining further the influence map"),
            phase: Some(StepKind::InternalInfluenceMap("high".into())),
            ..Gen::default()
        },
        get_cached_im(AccuracyLevel::High),
        compute_high_res_internal_influence_map,
        None,
        state,
    )
}

/// `output_internal_influence_map ~accuracy_level state` (no `?logger`)
pub fn output_internal_influence_map(level: AccuracyLevel, state: State) -> Result<State, Fatal> {
    let parameters = state.parameters.clone();
    let (state, influence_map) = get_internal_influence_map(level, state)?;
    let (state, c_compil) = get_c_compilation(state)?;
    let (state, handler) = get_handler(state)?;
    let error = state.errors.clone();
    let error = print_quarks::dot_of_influence_map(None, &parameters, error, &handler, &c_compil, &influence_map);
    Ok(State { errors: error, ..state })
}

/// the accuracy KaSa.ml asks for (`get_influence_map_accuracy_level`)
pub fn influence_map_accuracy(parameters: &Parameters) -> AccuracyLevel {
    im_accuracy(parameters)
}

/// `get_ctmc_flow`
pub fn get_ctmc_flow(state: State) -> Result<(State, Rc<stochastic_classes::Flow>), Fatal> {
    get_gen(
        Gen {
            log_prefix: Some("Flow of information in the CTMC semantics:"),
            log_title: Some("Flow of information in the CTMC semantcs:"),
            ..Gen::default()
        },
        |s| s.ctmc_flow.clone(),
        |show, state| {
            let (state, c_compil) = get_c_compilation(state)?;
            let (state, handler) = get_handler(state)?;
            show(&state);
            let parameters = state.parameters.clone();
            let error = state.errors.clone();
            let (error, output) = stochastic_classes::stochastic_classes(&parameters, error, &handler, &c_compil);
            let output = Rc::new(output);
            Ok((State { errors: error, ctmc_flow: Some(output.clone()), ..state }, output))
        },
        None,
        state,
    )
}

/// `get_ode_flow`
pub fn get_ode_flow(state: State) -> Result<(State, Rc<OdeFrag>), Fatal> {
    get_gen(
        Gen {
            log_prefix: Some("Flow of information in the ODE semantics:"),
            log_title: Some("Flow of information in the ODE semantcs:"),
            ..Gen::default()
        },
        |s| s.ode_flow.clone(),
        |show, state| {
            let (state, c_compil) = get_c_compilation(state)?;
            let (state, handler) = get_handler(state)?;
            show(&state);
            let parameters = state.parameters.clone();
            let error = state.errors.clone();
            let (error, output) = ode_fragmentation::scan_rule_set(&parameters, error, &handler, &c_compil);
            let output = Rc::new(output);
            Ok((State { errors: error, ode_flow: Some(output.clone()), ..state }, output))
        },
        None,
        state,
    )
}

// ---------------------------------------------------------------------------
// Phase 8c: the reachability analysis

/// `Reachability.static_information * dynamic_information`, as stored in
/// `Remanent_state.reachability_state`
pub type ReachabilityResult = Rc<std::cell::RefCell<kappa_reachability::analyzer::Analyzer>>;

pub(crate) fn get_reachability_result(state: &State) -> Option<ReachabilityResult> {
    state
        .reachability_state
        .as_ref()
        .and_then(|a| a.clone().downcast::<std::cell::RefCell<kappa_reachability::analyzer::Analyzer>>().ok())
}

/// `compute_reachability_result show_title state`
pub(crate) fn compute_reachability_result(show: Show<'_>, state: State) -> Result<(State, ReachabilityResult), Fatal> {
    let (state, c_compil) = get_c_compilation(state)?;
    let (state, handler) = get_handler(state)?;
    show(&state);
    let bdu_handler = rs::get_bdu_handler(&state).clone();
    let log_info = state.log_info.clone();
    let parameters = state.parameters.clone();
    let error = state.errors.clone();
    let inits = match kappa_reachability::domain_selection::select_domain(&parameters) {
        Ok(l) => l,
        // every domain is ported: `select_domain` cannot refuse
        Err(what) => return Err(Fatal::Text(format!("KaSa (Rust): unknown domain {what}"))),
    };
    let (error, log_info, mut analyzer) =
        kappa_reachability::analyzer::main(&parameters, log_info, error, bdu_handler.clone(), c_compil, handler, &inits);
    let (error, state) = analyzer.export(error, state);
    let state = State { errors: error, log_info, ..state };
    let state = rs::set_bdu_handler(bdu_handler, state);
    let result: ReachabilityResult = Rc::new(std::cell::RefCell::new(analyzer));
    let any: Rc<dyn std::any::Any> = result.clone();
    Ok((State { reachability_state: Some(any), ..state }, result))
}

/// `get_reachability_analysis`
pub fn get_reachability_analysis(state: State) -> Result<(State, ReachabilityResult), Fatal> {
    get_gen(
        Gen {
            log_title: Some("Reachability analysis"),
            ..Gen::default()
        },
        get_reachability_result,
        compute_reachability_result,
        None,
        state,
    )
}

/// `get_intermediary_internal_contact_map`
fn get_intermediary_internal_contact_map(state: State) -> Result<(State, InternalContactMap), Fatal> {
    get_gen(
        Gen {
            do_we_show_title: title_only_in_kasa,
            log_title: Some("Generating the intermediary contact map"),
            ..Gen::default()
        },
        |s| rs::get_internal_contact_map(AccuracyLevel::Medium, s),
        |_show, state| {
            let (state, _) = get_reachability_analysis(state)?;
            match rs::get_internal_contact_map(AccuracyLevel::Medium, &state) {
                Some(map) => Ok((state, map)),
                // `Printexc` of `Assert_failure` (OCaml 5 format)
                None => Err(Fatal::Text(format!("File \"{FILE}\", line 1261, characters 16-22: Assertion failed"))),
            }
        },
        None,
        state,
    )
}

/// `get_internal_contact_map ~accuracy_level state`
pub fn get_internal_contact_map(level: AccuracyLevel, state: State) -> Result<(State, InternalContactMap), Fatal> {
    match level {
        AccuracyLevel::Low => get_raw_internal_contact_map(state),
        AccuracyLevel::Medium | AccuracyLevel::High | AccuracyLevel::Full => get_intermediary_internal_contact_map(state),
    }
}

/// `get_internal_constraints_list`
pub fn get_internal_constraints_list(state: State) -> Result<(State, rs::InternalConstraintsList), Fatal> {
    get_gen(
        Gen {
            do_we_show_title: title_only_in_kasa,
            log_title: Some("Extract refinement lemmas"),
            ..Gen::default()
        },
        |s| rs::get_internal_constraints_list(s).cloned(),
        |_show, state| {
            let (state, _) = get_reachability_analysis(state)?;
            match rs::get_internal_constraints_list(&state).cloned() {
                None => {
                    let (error, output) = warn(&state.parameters, state.errors.clone(), (FILE, 1934), "", Exn::Exit, Vec::new());
                    Ok((State { errors: error, ..state }, output))
                }
                Some(output) => Ok((state, output)),
            }
        },
        None,
        state,
    )
}

/// `output_internal_constraints_list ?logger state` (Export_to_KaSa's
/// `output_constraints_list`)
pub fn output_constraints_list(state: State) -> Result<State, Fatal> {
    let (state, constraints_list) = get_internal_constraints_list(state)?;
    let parameters = state.parameters.clone();
    let error = state.errors.clone();
    let (state, kappa_handler) = get_handler(state)?;
    let error = kappa_kasa::backend::ckappa_site_graph::print_internal_pattern(
        None,
        &parameters,
        error,
        &kappa_handler,
        &constraints_list,
    );
    Ok(State { errors: error, ..state })
}

// ---------------------------------------------------------------------------
// Phase 8c: potential polymers (strongly connected components of the
// contact map)

use kappa_kasa::polymer_detection::contact_map_scc;
use kappa_kasa::remanent_state::InternalSccDecomposition;

fn get_internal_scc(cm: AccuracyLevel, scc: AccuracyLevel) -> impl Fn(&State) -> Option<InternalSccDecomposition> {
    move |s: &State| s.internal_scc_decomposition.find_option(&cm).and_then(|m| m.find_option(&scc)).cloned()
}

/// `compute_internal_scc_decomposition ~accuracy_level_cm ~accuracy_level_scc`
fn compute_internal_scc_decomposition(
    cm: AccuracyLevel,
    scc_level: AccuracyLevel,
    state: State,
) -> Result<(State, InternalSccDecomposition), Fatal> {
    let parameters = state.parameters.clone();
    let (state, contact_map) = get_internal_contact_map(cm, state)?;
    let errors = state.errors.clone();
    let (errors, cm_graph) = contact_map_scc::convert_contact_map(&parameters, errors, &contact_map);
    let (state, analyzer) = get_reachability_analysis(state)?;
    let (state, handler) = get_handler(state)?;
    let (errors, cm_graph) = match scc_level {
        AccuracyLevel::Low => (errors, cm_graph),
        AccuracyLevel::Medium | AccuracyLevel::High | AccuracyLevel::Full => {
            let mut maybe_reachable = |_: &Parameters, error, mixture: &kappa_kasa::frontend::cckappa_sig::Mixture| {
                analyzer.borrow_mut().maybe_reachable(
                    error,
                    kappa_reachability::analyzer_headers::PatternMatchingFlag::Embeddings,
                    mixture,
                )
            };
            contact_map_scc::filter_edges_in_converted_contact_map(
                &parameters,
                errors,
                &handler,
                &mut maybe_reachable,
                &cm_graph,
            )
        }
    };
    let (errors, graph_scc) = contact_map_scc::compute_graph_scc(&parameters, errors, &cm_graph);
    let old = state.internal_scc_decomposition.find_option(&cm).cloned().unwrap_or_else(kappa_kasa::public_data::AccuracyMap::empty);
    let internal_scc_decomposition = state.internal_scc_decomposition.add(cm, old.add(scc_level, graph_scc.clone()));
    Ok((State { errors, internal_scc_decomposition, ..state }, graph_scc))
}

/// `let _, x = f state` in KaSa's main: the state `f` returns is dropped.
/// OCaml's reachability result is a functional record whose mvbdu handler
/// keeps its memo tables in imperative arrays: dropping the state drops the
/// new dictionaries while the memo tables keep what `f` added. The Rust
/// analyzer is shared and updated in place, so its global dynamic
/// information (mvbdu handler, log info) is put back after `f` (the handler
/// clone shares the memo tables, as OCaml does).
pub fn with_dropped_state<T>(state: &State, f: impl FnOnce(State) -> Result<(State, T), Fatal>) -> Result<T, Fatal> {
    let snapshot = get_reachability_result(state).map(|a| {
        let global = a.borrow().global.clone();
        (a, global)
    });
    let r = f(state.clone());
    if let Some((a, global)) = snapshot {
        a.borrow_mut().global = global;
    }
    r.map(|(_, x)| x)
}

/// `get_internal_scc_decomposition ~accuracy_level_cm ~accuracy_level_scc`
pub fn get_internal_scc_decomposition(
    cm: AccuracyLevel,
    scc: AccuracyLevel,
    state: State,
) -> Result<(State, InternalSccDecomposition), Fatal> {
    get_gen(
        Gen::default(),
        get_internal_scc(cm, scc),
        |_show, state| compute_internal_scc_decomposition(cm, scc, state),
        None,
        state,
    )
}

/// `dump_internal_scc_decomposition ~accuracy_level_cm ~accuracy_level_scc`
/// (Export_to_KaSa's `output_scc_decomposition`)
pub fn output_scc_decomposition(cm: AccuracyLevel, scc: AccuracyLevel, state: State) -> Result<State, Fatal> {
    let parameters = state.parameters.clone();
    let (state, handler) = get_handler(state)?;
    let logger = get_logger(&parameters);
    let (state, graph_scc) = get_internal_scc_decomposition(cm, scc, state)?;
    let mut error = state.errors.clone();
    fprintf(logger, "Potential polymerization:", &mut []);
    print_newline(logger);
    for list in &graph_scc {
        for &((ag, st), (ag2, st2)) in list {
            let (e, agent_name) = handler::string_of_agent(&parameters, error, &handler, ag);
            let (e, site_name) = handler::string_of_site(&parameters, e, &handler, None, false, ag, st);
            let (e, agent_name2) = handler::string_of_agent(&parameters, e, &handler, ag2);
            let (e, site_name2) = handler::string_of_site(&parameters, e, &handler, None, false, ag2, st2);
            error = e;
            fprintf(
                logger,
                "   (%s,%s)--(%s,%s); ",
                &mut [
                    Arg::s(agent_name.as_str()),
                    Arg::s(site_name.as_str()),
                    Arg::s(agent_name2.as_str()),
                    Arg::s(site_name2.as_str()),
                ],
            );
            print_newline(logger);
        }
        print_newline(logger);
    }
    Ok(State { errors: error, ..state })
}
