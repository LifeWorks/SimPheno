//! Port of the parts of core/KaSa_rep/export/export.ml (the `Export`
//! functor, as instantiated by export_to_KaSa.ml) that Phase 8a needs:
//! `init`, `get_gen`, the compilation chain (`get_compilation`,
//! `get_refined_compil`, `get_prehandler`, `get_c_compilation`,
//! `get_handler`), `dump_c_compil` and the raw (Low accuracy) contact map.

use crate::fe;
use crate::get_option::{get_option, GetOption};
use crate::Fatal;
use kappa_grammar::ast::ParsingCompil;
use std::rc::Rc;
use kappa_grammar::driver::{self, ParseOutcome, Syntax};
use kappa_kasa::frontend::cckappa_sig::{Compil, KappaHandler};
use kappa_kasa::frontend::ckappa_sig::CkCompil;
use kappa_kasa::public_data::AccuracyLevel;
use kappa_kasa::remanent_state::{self as rs, Init, InternalContactMap, State};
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
fn title_only_in_kasa(parameters: &Parameters) -> bool {
    match get_called_from(parameters) {
        CalledFrom::Server | CalledFrom::Internalised | CalledFrom::KaSim => false,
        CalledFrom::KaSa => true,
    }
}

fn always(_: &Parameters) -> bool {
    true
}

/// The optional arguments of `get_gen`
struct Gen {
    debug_mode: bool,
    dump_result: bool,
    stack_title: Option<&'static str>,
    do_we_show_title: fn(&Parameters) -> bool,
    log_title: Option<&'static str>,
    log_prefix: Option<&'static str>,
    phase: Option<StepKind>,
}

impl Default for Gen {
    fn default() -> Self {
        Gen {
            debug_mode: false,
            dump_result: false,
            stack_title: None,
            do_we_show_title: always,
            log_title: None,
            log_prefix: None,
            phase: None,
        }
    }
}

/// `compute_show_title do_we_show_title log_title state`
fn show_title(g: &Gen, state: &State) {
    let parameters = &state.parameters;
    if (g.do_we_show_title)(parameters) {
        if let Some(title) = g.log_title {
            let title = if title_only_in_kasa(parameters) { format!("{title}...") } else { format!("+ {title}") };
            fprintf(get_logger(parameters), "%s", &mut [Arg::s(title.as_str())]);
            print_newline(get_logger(parameters));
        }
    }
}

type Show<'a> = &'a dyn Fn(&State);
type Dump<'a, T> = &'a dyn Fn(State, &T) -> State;

/// `get_gen ... get compute state`
fn get_gen<T: Clone>(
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
    let parameters = state.parameters.clone();
    let (state, contact_map) = get_raw_internal_contact_map(state)?;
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
