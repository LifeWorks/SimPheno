//! The KaDE ODE generator (Phase 9): a port of core/odes/KaDE.ml and the
//! network half of core/odes/odes.ml, with the KaDE command line
//! (core/parameters/ode_args.ml, the KaDE parts of core/cli) and the KaDE
//! part of core/symmetries/symmetry_interface.ml. The loggers / backends
//! are in `kappa-odes`.

pub mod args;
pub mod cli;
pub mod export;
pub mod interface;
pub mod odes;
pub mod superarg;

use crate::args::{CommonGui, OdeArgs, RunCliGui};
use crate::interface::{Compil, CompilOpts};
use crate::odes::Network;
use kappa_ds::error::KappaError;
use kappa_ds::loc::Loc;
use kappa_kasa::public_data::AccuracyLevel;
use kappa_logging::channel::{self, OutChannel};
use kappa_logging::loggers::{self, Encoding};
use kappa_odes::ode_loggers_sig as sig;
use kappa_odes::Count;
use kappa_params::remanent_parameters as rp;
use kappa_params::remanent_parameters_sig::{CalledFrom, RateConvention};
use kasim::cli_init::Failure;
use ocaml_compat::format::{Arg, Formatter};
use ocaml_compat::stdio::{self, with_err, with_out};
use std::cell::Cell;
use std::rc::Rc;

/// How KaDE ends (besides a normal return)
pub enum Stop {
    /// `exit n` (`at_exit` flushes)
    Exit(i32),
    /// an exception escaping `main` (its `Printexc.to_string`): exit 2
    Uncaught(String),
    /// `Malformed_Decl (msg, pos)`: `Pp.error`, exit 2
    Malformed(Vec<u8>, Loc),
    /// `Sys_error msg`: `eprintf "%s@."`, exit 2
    SysError(String),
    /// the lexer's own syntax error handler: first error, exit 3
    Syntax(Vec<(Vec<u8>, Loc)>),
    /// the OCaml lexer would loop (UB-3)
    Diverges,
    /// print to stdout / stderr, then exit
    Exit2(i32, String, String),
}

/// `Printexc.to_string` of an exception escaping KaDE
pub fn exn_text(e: &KappaError) -> String {
    kasa::export_sym::exn_text(e)
}

impl From<KappaError> for Stop {
    fn from(e: KappaError) -> Self {
        match e {
            KappaError::MalformedDecl(m, l) => Stop::Malformed(m, l),
            e => Stop::Uncaught(exn_text(&e)),
        }
    }
}

impl From<Failure> for Stop {
    fn from(f: Failure) -> Self {
        match f {
            Failure::Kappa(e) => e.into(),
            Failure::Syntax(l) => Stop::Syntax(l),
            Failure::Diverges => Stop::Diverges,
            Failure::Exn(s) => match s.strip_prefix("Sys_error(") {
                Some(_) => Stop::Uncaught(s),
                None => Stop::Uncaught(s),
            },
            Failure::Exit(code, err, out) => Stop::Exit2(code, out, err),
            Failure::Break => Stop::Uncaught("Stdlib.Sys.Break".into()),
        }
    }
}

impl From<kasa::Fatal> for Stop {
    fn from(f: kasa::Fatal) -> Self {
        match f {
            kasa::Fatal::Exit(n) => Stop::Exit(n),
            kasa::Fatal::Exn(e) => Stop::Uncaught(e.to_printexc()),
            kasa::Fatal::Text(t) => Stop::Uncaught(t),
            kasa::Fatal::Diverges => Stop::Diverges,
        }
    }
}

/// The hook of the network oracle: called after `network_from_compil`
/// instead of the export (no ODE file, no `check_not_exists`)
pub type Hook<'a> = &'a mut dyn FnMut(&Compil, &Network) -> Result<(), KappaError>;

fn lowercase(s: &str) -> String {
    s.to_ascii_lowercase()
}

fn print_out_fmt(fmt: &str, args: &mut [Arg<'_>]) {
    with_out(|f| {
        let _ = f.printf(fmt, args);
    });
}

/// `Kappa_files` state of KaDE (`outputDirName`)
struct Files {
    dir: String,
}

impl Files {
    fn path(&self, f: &str) -> String {
        if kasim::kappa_files::is_implicit(f) {
            kasim::kappa_files::concat(&self.dir, f)
        } else {
            f.to_string()
        }
    }
}

/// `Kappa_files.mk_dir_r` (`Unix.handle_unix_error`: message, exit 2)
fn mk_dir_r(d: &str) -> Result<(), Stop> {
    kasim::kappa_files::mk_dir_r(d).map_err(|e| match e {
        kasim::kappa_files::FileError::Unix(m) => Stop::Exit2(2, String::new(), m),
        kasim::kappa_files::FileError::Sys(m) => Stop::SysError(m),
        kasim::kappa_files::FileError::Exn(m) => Stop::Uncaught(m),
    })
}

/// `Kappa_files.set_dir s`
fn set_dir(s: &str) -> Result<String, Stop> {
    match std::fs::metadata(ocaml_compat::ostr::path(s)) {
        Ok(m) => {
            if !m.is_dir() {
                with_err(|f| {
                    let _ = f.printf("'%s' is not a directory@.", &mut [Arg::s(s)]);
                });
                return Err(Stop::Exit(1));
            }
        }
        Err(_) => mk_dir_r(s)?,
    }
    Ok(s.to_string())
}

/// `Tools.read_input ()`: a line of stdin (`None`: end of input before a
/// newline)
fn read_input() -> Option<String> {
    use std::io::Read;
    let mut out = Vec::new();
    let mut b = [0u8; 1];
    let mut stdin = std::io::stdin();
    loop {
        match stdin.read(&mut b) {
            Ok(1) => {
                if b[0] == b'\n' {
                    return Some(ocaml_compat::ostr::of_bytes(&out));
                }
                out.push(b[0]);
            }
            _ => return None,
        }
    }
}

/// `Kappa_files.check_not_exists file`
fn check_not_exists(files: &Files, file: &str) -> Result<(), Stop> {
    if file.is_empty() {
        return Ok(());
    }
    let file = files.path(file);
    if ocaml_compat::ostr::path(&file).exists() {
        with_err(|f| {
            let _ = f.printf("File '%s' already exists do you want to erase (y/N)?@.", &mut [Arg::s(file.as_str())]);
        });
        match read_input() {
            None => return Err(Stop::Uncaught("Invalid_argument(\"Tools.Read_input: cannot read stream\")".into())),
            Some(a) => {
                if !matches!(a.as_str(), "y" | "Y" | "yes" | "YES" | "Yes") {
                    return Err(Stop::Exit(1));
                }
            }
        }
    }
    Ok(())
}

/// `Kappa_files.open_out f`
fn open_out(files: &Files, f: &str) -> Result<OutChannel, Stop> {
    let x = files.path(f);
    mk_dir_r(&kasim::kappa_files::dirname(&x))?;
    OutChannel::open_out(&x).map_err(|e| match e {
        kappa_params::exn::Exn::SysError(m) => Stop::SysError(m),
        e => Stop::Uncaught(e.to_printexc()),
    })
}

/// KaDE on `argv` (`argv[0]` is the program name): the exit code
pub fn run(argv: &[String], hook: Option<Hook<'_>>) -> i32 {
    kasim::set_argv0(argv.first().map(String::as_str).unwrap_or(""));
    channel::init_ocaml_channels();
    let start_time = channel::sys_time();
    let r = match kappa_params::exception::catch(|| main(argv, start_time, hook)) {
        Ok(r) => r,
        Err(e) => Err(Stop::Uncaught(e.to_printexc())),
    };
    let at_exit = || {
        with_out(|f| f.print_flush());
        with_err(|f| f.print_flush());
        channel::at_exit();
    };
    match r {
        Ok(()) => {
            at_exit();
            0
        }
        Err(Stop::Exit(n)) => {
            at_exit();
            n
        }
        Err(Stop::Exit2(n, out, err)) => {
            stdio::print_out(out);
            stdio::print_err(err);
            at_exit();
            n
        }
        Err(Stop::Uncaught(t)) => {
            at_exit();
            stdio::print_err(format!("Fatal error: exception {t}\n"));
            stdio::flush_err();
            2
        }
        Err(Stop::Malformed(m, l)) => {
            with_err(|f| {
                f.print_string(l.to_ocaml_string());
                f.print_space();
                f.print_string(m.as_slice());
                f.print_newline();
            });
            at_exit();
            2
        }
        Err(Stop::SysError(m)) => {
            with_err(|f| {
                let _ = f.printf("%s@.", &mut [Arg::s(m.as_str())]);
            });
            at_exit();
            2
        }
        Err(Stop::Syntax(l)) => {
            if let Some((m, loc)) = l.first() {
                with_err(|f| {
                    f.print_string(loc.to_ocaml_string());
                    f.print_space();
                    f.print_string(m.as_slice());
                    f.print_newline();
                });
            }
            at_exit();
            3
        }
        Err(Stop::Diverges) => {
            at_exit();
            stdio::print_err("KaDE (Rust): the OCaml lexer would not terminate on this input (UB-3)\n");
            stdio::flush_err();
            3
        }
    }
}

/// `Version.version_kade_full_name`
pub fn version_kade_full_name() -> String {
    format!("KaDE ({})", kasim::args::VERSION)
}

fn wrong_option(s: &str, what: &str) -> Stop {
    print_out_fmt("Wrong option %s.@.%s@.", &mut [Arg::s(s), Arg::s(what)]);
    Stop::Exit(0)
}

/// `KaDE.main ~called_from:KaSa ()`
fn main(argv: &[String], start_time: f64, mut hook: Option<Hook<'_>>) -> Result<(), Stop> {
    let cli_gui = RunCliGui::default_gui();
    let common_gui = CommonGui {
        backtrace: Rc::new(Cell::new(false)),
        debug: Rc::new(Cell::new(false)),
        version: Rc::new(Cell::new(false)),
        gluttony: Rc::new(Cell::new(false)),
    };
    let ode_args = OdeArgs::default_args();
    let options = args::kade_options(&cli_gui, &ode_args, &common_gui);
    let rest = argv.get(1..).unwrap_or(&[]);
    let files = match args::get_option(&version_kade_full_name(), &options, rest) {
        Err(superarg::BadOption(m)) => return Err(Stop::Uncaught(format!("Failure({})", kasim::cli_init::ocaml_string(&m)))),
        Ok(Err(())) => return Err(Stop::Exit(0)),
        Ok(Ok(f)) => f,
    };
    // List.fold_left (fun list elt -> elt :: list) gui_files files
    let mut all: Vec<String> = files.iter().rev().cloned().collect();
    all.extend(cli_gui.input_kappa_file_names.borrow().iter().cloned());
    if all.is_empty() {
        print_out_fmt("No input file has been provided.@.", &mut []);
        return Err(Stop::Exit(0));
    }
    // Common_args.copy_from_gui
    if common_gui.version.get() {
        with_out(|f| {
            f.print_string(format!("Kappa Simulator: {}", kasim::args::VERSION));
            f.print_newline();
        });
        return Err(Stop::Exit(0));
    }
    let debug = common_gui.debug.get();
    let mut cli = args::run_cli_from_gui(&cli_gui);
    cli.input_kappa_file_names = all;
    let files = Files { dir: set_dir(&cli.output_directory)? };
    let backend = match lowercase(&ode_args.backend.borrow()).as_str() {
        "octave" => Encoding::Octave,
        "matlab" => Encoding::Matlab,
        "mathematica" => Encoding::Mathematica,
        "maple" => Encoding::Maple,
        "dotnet" => Encoding::Dotnet,
        "sbml" => Encoding::Sbml,
        s => return Err(wrong_option(s, "Only DOTNET, Matlab, Mathematica, Maple, Octave, and SBML backends are supported.")),
    };
    let rule_rate_convention = match lowercase(&ode_args.rule_rate_convention.borrow()).as_str() {
        "kasim" => RateConvention::NoCorrection,
        "divide_by_nbr_of_autos_in_lhs" => RateConvention::DivideByNbrOfAutosInLhs,
        "biochemist" => RateConvention::Biochemist,
        s => return Err(wrong_option(s, "Only KaSim and Biochemist are supported.")),
    };
    let reaction_rate_convention = {
        let s = lowercase(&ode_args.reaction_rate_convention.borrow());
        let ode_like = matches!(backend, Encoding::Octave | Encoding::Matlab | Encoding::Mathematica | Encoding::Maple);
        match s.as_str() {
            "kasim" | "divide_by_nbr_of_autos_in_lhs" | "biochemist" if ode_like => RateConvention::NoCorrection,
            "kasim" => RateConvention::NoCorrection,
            "divide_by_nbr_of_autos_in_lhs" => RateConvention::DivideByNbrOfAutosInLhs,
            "biochemist" => RateConvention::Biochemist,
            s => return Err(wrong_option(s, "Only KaSim and Biochemist are supported.")),
        }
    };
    let propagate_constants = ode_args.propagate_constants.get();
    let max_size = ode_args.max_size_for_species.get();
    if let Some(s) = ode_args.matlab_output.borrow().as_deref() {
        sig::set_ode(Encoding::Matlab, s);
    }
    if let Some(s) = ode_args.octave_output.borrow().as_deref() {
        sig::set_ode(Encoding::Octave, s);
    }
    if let Some(s) = ode_args.sbml_output.borrow().as_deref() {
        sig::set_ode(Encoding::Sbml, s);
    }
    if let Some(s) = ode_args.dotnet_output.borrow().as_deref() {
        sig::set_ode(Encoding::Dotnet, s);
    }
    let count_of = |s: &str| -> Result<Count, Stop> {
        match lowercase(s).as_str() {
            "embedding" | "embeddings" => Ok(Count::Embeddings),
            "occurrences" | "occurrence" | "instances" | "instance" => Ok(Count::Occurrences),
            s => Err(wrong_option(s, "Only Embeddings and Occurrences are supported.")),
        }
    };
    let count = count_of(&ode_args.count.borrow())?;
    let internal_meaning = count_of(&ode_args.internal_meaning.borrow())?;
    let show_reactions = ode_args.show_reactions.get();
    let compute_jacobian = ode_args.compute_jacobian.get();
    let show_time_advance = ode_args.show_time_advance.get();
    let nonnegative = ode_args.nonnegative.get();
    let initial_step = ode_args.initial_step.get();
    let max_step = ode_args.max_step.get();
    let reltol = ode_args.relative_tolerance.get();
    let abstol = ode_args.absolute_tolerance.get();
    if !cli.batchmode && hook.is_none() {
        check_not_exists(&files, &sig::get_ode(backend))?;
    }
    let command_line = {
        let mut l: Vec<&str> = vec!["KaDE"];
        l.extend(argv.iter().skip(1).map(String::as_str));
        l.join(" ")
    };
    let command_line_quotes = {
        let b = ocaml_compat::format::asprint(|f: &mut Formatter| {
            for (i, s) in argv.iter().enumerate() {
                if i > 0 {
                    f.print_space();
                }
                let s = if i == 0 { "KaDE" } else { s.as_str() };
                f.print_string(format!("'{s}'"));
            }
        });
        ocaml_compat::ostr::of_bytes(&b)
    };
    let (ignore_obs, dotnet) = match backend {
        Encoding::Dotnet => (true, true),
        Encoding::Octave | Encoding::Matlab | Encoding::Mathematica | Encoding::Maple | Encoding::Json => (false, false),
        _ => (true, false),
    };
    let reduction = match lowercase(&ode_args.with_symmetries.borrow()).as_str() {
        "true" | "forward" => 1,
        "backward" => 2,
        _ => 0,
    };
    let with_kasa = reduction != 0 || ode_args.show_symmetries.get();
    let ast = cli::get_ast(&cli)?;
    // the AST goes to the compiler by value; KaSa only gets a copy when the
    // symmetries are computed (OCaml shares the one immutable value)
    let kasa_ast = if with_kasa { Some(ast.clone()) } else { None };
    let preprocessed = cli::preprocess(&cli, ast)?;
    // Ode_args.build_kasa_parameters ~called_from:KaSa
    kappa_params::config::update(|c| {
        c.with_views_analysis = ode_args.views.get();
        c.with_parallel_bonds_analysis = ode_args.dbonds.get();
        c.with_site_across_bonds_analysis = ode_args.site_across.get();
        c.trace = debug;
    });
    let parameters = rp::get_parameters(None, CalledFrom::KaSa).map_err(|e| Stop::Uncaught(e.to_printexc()))?;
    let opts = CompilOpts {
        debug_mode: debug,
        dotnet,
        rule_rate_convention,
        reaction_rate_convention: Some(reaction_rate_convention),
        show_reactions,
        count,
        internal_meaning,
        compute_jacobian,
    };
    let (mut network, compil) = if let Some(ast) = kasa_ast {
        print_out_fmt("+ compute symmetric sites... @.", &mut []);
        let state = kasa::export_to::init_server(ast)?;
        let (state, contact_map) = kasa::export_api::get_contact_map(AccuracyLevel::High, state)?;
        let p2 = rp::set_logger(&state.parameters, rp::get_logger(&parameters).clone());
        let p2 = rp::set_trace(&p2, rp::get_trace(&parameters));
        let compil = interface::get_compil(&opts, None, &cli, debug, &preprocessed)?;
        let mut network = odes::init(&compil);
        odes::compute_symmetries_from_model(&p2, &compil, &mut network, &contact_map)?;
        let (network, compil) = if reduction == 2 {
            odes::set_to_backward_symmetries_from_model(&mut network);
            let mut bwd_bisim = odes::init_bwd_bisim_info(&network);
            print_out_fmt("+ restart compilation to account for ~-equivalent patterns in algebraic expressions... @.", &mut []);
            let compil = interface::get_compil(&opts, bwd_bisim.as_mut(), &cli, debug, &preprocessed)?;
            let mut network = odes::reset(&compil, network);
            odes::set_to_backward_symmetries_from_model(&mut network);
            (network, compil)
        } else if reduction == 1 {
            odes::set_to_forward_symmetries_from_model(&mut network);
            (network, compil)
        } else {
            (network, compil)
        };
        if ode_args.show_symmetries.get() {
            odes::print_symmetries(&p2, &compil, &network)?;
        }
        (network, compil)
    } else {
        let compil = interface::get_compil(&opts, None, &cli, debug, &preprocessed)?;
        let network = odes::init(&compil);
        (network, compil)
    };
    let smash_reactions = ode_args.smash_reactions.get();
    odes::network_from_compil(max_size, smash_reactions, ignore_obs, &parameters, &compil, &mut network)?;
    if let Some(h) = hook.as_mut() {
        h(&compil, &network)?;
        return Ok(());
    }
    let out_channel = open_out(&files, &sig::get_ode(backend))?;
    let pre_logger = loggers::open_logger_from_channel(Some(backend), &out_channel);
    let csv_sep = ode_args.csv_sep.borrow().clone();
    let logger = sig::extend_logger(&csv_sep, pre_logger.clone());
    // the expressions of the Jacobian variables are never read back
    sig::drop_jacobian_exprs(&logger);
    let logger_buffer = match backend {
        Encoding::Sbml => sig::extend_logger(&csv_sep, loggers::open_infinite_buffer(Some(backend))),
        _ => logger.clone(),
    };
    let logger_err = match backend {
        Encoding::Dotnet | Encoding::Sbml => loggers::open_infinite_buffer(Some(backend)),
        _ => pre_logger.clone(),
    };
    let a = export::ExportArgs {
        command_line,
        command_line_quotes,
        data_file: cli.output_data_file.clone(),
        init_t: cli.min_value,
        max_t: cli.max_value.unwrap_or(1.),
        plot_period: cli.plot_period,
        compute_jacobian,
        propagate_constants,
        show_time_advance,
        nonnegative,
        initial_step,
        max_step,
        abstol,
        reltol,
    };
    export::export_network(&a, &parameters, &logger, &logger_buffer, &logger_err, &compil, &mut network)?;
    sig::flush_logger(&logger);
    out_channel.close_out();
    if ode_args.print_efficiency.get() {
        let cpu_time = channel::sys_time() - start_time;
        let (nrules, nreactions, nspecies) = network.get_data();
        let t = ocaml_compat::printf::format_g(cpu_time, 6, false);
        print_out_fmt(
            "CPU time: %s s.; %i rules; %i species; %i reactions.@.",
            &mut [Arg::s(t.as_str()), Arg::I(nrules), Arg::I(nspecies), Arg::I(nreactions)],
        );
    }
    Ok(())
}
