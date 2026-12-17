//! The KaSa command line (core/KaSa_rep/main/KaSa.ml), Phase 8a: option
//! parsing (`Superarg`, `Get_option`), the session (`Export`), the
//! compilation and the raw contact map. Analyses that are not ported yet
//! are refused (see [`unported`]) before anything is computed.
//!
//! As in OCaml, the standard channels are buffered and flushed at exit
//! (`kappa_logging::channel::at_exit`); an escaping exception prints
//! `Fatal error: exception ...` on stderr after the flushes, exit 2.

pub mod export;
mod fe;
pub mod get_option;
pub mod malloc;
pub mod superarg;

use get_option::{get_option, GetOption};
use kappa_kasa::remanent_state::State;
use kappa_logging::channel;
use kappa_logging::loggers::{fprintf, print_newline};
use kappa_params::config::{self, Config};
use kappa_params::exception;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{self as rp, get_logger, get_logger_backdoor};
use ocaml_compat::format::Arg;
use ocaml_compat::stdio;

/// How the program ends early
#[derive(Debug)]
pub enum Fatal {
    /// `exit n` (the `at_exit` flushes run)
    Exit(i32),
    /// an escaping OCaml exception
    Exn(Exn),
    /// an escaping exception given by its `Printexc` text
    Text(String),
    /// OCaml's lexer would not terminate (UB-3)
    Diverges,
    /// an analysis that is not ported yet was requested
    Unported(&'static str),
}

/// `strerror` of an I/O error (the `Sys_error` text)
pub fn strerror(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(n) => {
            // SAFETY: strerror returns a static NUL-terminated string
            let p = unsafe { libc::strerror(n) };
            if p.is_null() {
                e.to_string()
            } else {
                ocaml_compat::ostr::of_bytes(unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes())
            }
        }
        None => e.to_string(),
    }
}

/// The analyses the options request that are not ported yet (Phase 8b:
/// everything that needs the reachability analysis), decided from the
/// options alone (before anything is printed): the first one, in the
/// order KaSa.ml would reach them.
pub fn unported(c: &Config) -> Option<&'static str> {
    let low = |s: &str| matches!(s, "None" | "Low");
    // `get_influence_map_accuracy_level`: High and Full need the
    // reachability analysis (an unknown level is left to the real code,
    // which raises)
    let im_high = {
        use kappa_params::remanent_parameters_sig::AccuracyLevel as A;
        match c.influence_map_accuracy_level.to_ascii_lowercase().as_str() {
            "indirect" | "direct" => false,
            "realisable" | "realizable" => true,
            _ => matches!(rp::fetch_accuracy_level(&c.influence_map_accuracy_level), Ok(A::High | A::Full)),
        }
    };
    if c.do_symmetries {
        return Some("--compute-symmetries");
    }
    if c.do_scc {
        return Some("the polymer detection (--compute-potential-cycles)");
    }
    if c.do_contact_map && !low(&c.contact_map_accuracy_level) {
        return Some("the contact map at accuracy level High");
    }
    if c.do_influence_map && im_high {
        return Some("the influence map at accuracy level High");
    }
    // `Remanent_parameters.get_do_reachability_analysis` is
    // `do_reachability_analysis || compute_local_traces`
    if c.do_reachability_analysis || c.compute_local_traces || c.compute_separating_transitions {
        return Some("the reachability analysis");
    }
    if c.backdoor_nbr_of_constraints || c.backdoor_nbr_of_nr_constraints {
        return Some("the reachability analysis (backdoor)");
    }
    if c.backdoor_nbr_of_influences && im_high {
        return Some("the influence map at accuracy level High (backdoor)");
    }
    if c.backdoor_nbr_of_scc || c.backdoor_average_size_of_scc {
        return Some("the polymer detection (backdoor)");
    }
    None
}

/// `KaSa.main ()` after the first `get_option`
fn main_body(args: &[String], input: &mut Vec<String>, start_time: f64) -> Result<(), Fatal> {
    let state = export::init(args, input)?;
    let parameters = state.parameters.clone();
    // contact map (Low accuracy) or, in trace mode, the compilation dump
    let state = if rp::get_do_contact_map(&parameters)
        && matches!(
            rp::get_contact_map_accuracy_level(&parameters),
            kappa_params::remanent_parameters_sig::AccuracyLevel::None
                | kappa_params::remanent_parameters_sig::AccuracyLevel::Low
        ) {
        export::output_internal_contact_map_low(state)?
    } else if rp::get_trace(&parameters) {
        let (state, c_compil) = export::get_c_compilation(state)?;
        let parameters2 = rp::update_prefix(&parameters, "Compilation:");
        let state = State { parameters: parameters2, ..state };
        let state = export::dump_c_compil(state, &c_compil)?;
        State { parameters: parameters.clone(), ..state }
    } else {
        state
    };
    // influence map (Low or Medium accuracy)
    let state = if rp::get_do_influence_map(&parameters) {
        export::output_internal_influence_map(export::influence_map_accuracy(&parameters), state)?
    } else {
        state
    };
    // (reachability analysis, Medium contact map, symmetries: refused by
    // `unported`)
    // flows of information
    let state = if rp::get_do_stochastic_flow_of_information(&parameters) {
        export::get_ctmc_flow(state)?.0
    } else {
        state
    };
    let state = if rp::get_do_ode_flow_of_information(&parameters) {
        export::get_ode_flow(state)?.0
    } else {
        state
    };
    exception::print(&parameters, &state.errors);
    if rp::get_print_efficiency(&parameters) {
        let cpu_time = channel::sys_time() - start_time;
        let log = get_logger(&parameters);
        fprintf(log, "CPU time: %g s.", &mut [Arg::F(cpu_time)]);
        if let Some(h) = &state.handler {
            fprintf(log, "; rules: %i", &mut [Arg::I(h.nrules)]);
        }
        // no dead rules, separating transitions nor transition systems
        // without the reachability analysis
        print_newline(log);
        fprintf(log, ".", &mut []);
        print_newline(log);
    }
    let b = rp::get_backdoors(&parameters);
    if b.backdoor_nbr_of_scc
        || b.backdoor_average_size_of_scc
        || b.backdoor_nbr_of_dead_rules
        || b.backdoor_nbr_of_non_weakly_reversible_transitions
        || b.backdoor_timing
        || b.backdoor_nbr_of_rules_with_non_weakly_reversible_transitions
        || b.backdoor_nbr_of_rules
        || b.backdoor_nbr_of_constraints
        || b.backdoor_nbr_of_nr_constraints
        || b.backdoor_nbr_of_influences
    {
        let log = get_logger_backdoor(&parameters);
        if b.backdoor_nbr_of_rules {
            if let Some(h) = &state.handler {
                fprintf(log, "%i", &mut [Arg::I(h.nrules)]);
            }
        }
        if b.backdoor_nbr_of_influences {
            let (_, im) = export::get_internal_influence_map(export::influence_map_accuracy(&parameters), state.clone())?;
            let n = im.2.size() + im.1.size();
            fprintf(log, "%i", &mut [Arg::I(n)]);
        }
        if b.backdoor_timing {
            let cpu_time = channel::sys_time() - start_time;
            let fmt = if cpu_time <= 1. {
                "%0.3f"
            } else if cpu_time <= 10. {
                "%.2f"
            } else if cpu_time <= 1000. {
                "%3.0f"
            } else {
                "%3.0g"
            };
            fprintf(log, fmt, &mut [Arg::F(cpu_time)]);
        }
        kappa_logging::loggers::flush_logger(log);
    }
    Ok(())
}

/// KaSa on `argv` (`argv[0]` = the program name): the exit code. Must run
/// on the thread that owns the standard formatters.
pub fn run(argv: &[String]) -> i32 {
    channel::init_ocaml_channels();
    let start_time = channel::sys_time();
    let args = argv.get(1..).unwrap_or(&[]);
    let mut input: Vec<String> = Vec::new();
    let r = exception::catch(|| -> Result<(), Fatal> {
        match get_option(args, &mut input) {
            GetOption::Ok(..) => (),
            GetOption::Exit0 => return Err(Fatal::Exit(0)),
            GetOption::BadOption => return Err(Fatal::Exn(Exn::Failure("bad option".into()))),
            GetOption::Exn(e) => return Err(Fatal::Exn(e)),
        }
        if let Some(what) = unported(&config::get()) {
            return Err(Fatal::Unported(what));
        }
        main_body(args, &mut input, start_time)
    });
    let r = match r {
        Ok(r) => r,
        Err(e) => Err(Fatal::Exn(e)),
    };
    let fatal = |text: String| {
        channel::at_exit();
        stdio::print_err(format!("Fatal error: exception {text}\n"));
        stdio::flush_err();
        2
    };
    match r {
        Ok(()) => {
            channel::at_exit();
            0
        }
        Err(Fatal::Exit(n)) => {
            channel::at_exit();
            n
        }
        Err(Fatal::Exn(e)) => fatal(e.to_printexc()),
        Err(Fatal::Text(t)) => fatal(t),
        Err(Fatal::Diverges) => {
            channel::at_exit();
            stdio::print_err("KaSa (Rust): the OCaml lexer would not terminate on this input (UB-3)\n");
            stdio::flush_err();
            3
        }
        Err(Fatal::Unported(what)) => {
            channel::at_exit();
            stdio::print_err(format!("KaSa (Rust): {what} is not ported yet\n"));
            stdio::flush_err();
            3
        }
    }
}
