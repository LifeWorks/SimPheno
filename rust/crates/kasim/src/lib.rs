//! The `KaSim` command (core/main/KaSim.ml) on top of the Rust port.
//!
//! Rust-only: `--check-invariants` (or `KAPPA_CHECK_INVARIANTS=1`)
//! recomputes the incremental state from scratch after every loop
//! iteration and aborts (exit 4) on a mismatch.

pub mod args;
pub mod blob;
pub mod cli_init;
pub mod kappa_files;
pub mod outputs;
pub mod pp_svg;
pub mod printers;
pub mod progress;

use args::{Args, Exit};
use cli_init::{ocaml_string, Compiled, Failure};
use kappa_ds::error::KappaError;
use kappa_sim::data::Data;
use kappa_sim::state_interpreter::{build_initial_state, observables_values};
use kappa_terms::primitives::{exists_modification, Modification};
use ocaml_compat::random::State;
use ocaml_compat::stdio::{print_err, print_out, with_err, with_out};
use outputs::{Colors, Outputs};
use std::cell::RefCell;

thread_local! {
    static ARGV0: RefCell<String> = const { RefCell::new(String::new()) };
}

/// `Sys.argv.(0)`
pub fn argv0() -> String {
    ARGV0.with(|a| a.borrow().clone())
}

/// `Pp.error pr (msg, pos)` on `err_formatter`: the location, a break,
/// the message
fn pp_error(loc: &kappa_ds::loc::Loc, msg: &mut dyn FnMut(&mut ocaml_compat::format::Formatter)) {
    with_err(|f| {
        f.print_string(loc.to_ocaml_string());
        f.print_space();
        msg(f);
        f.print_newline();
    });
}

/// 12 bytes of `/dev/urandom`, as `caml_sys_random_seed`
fn random_seed() -> Vec<i64> {
    use std::io::Read;
    let mut buf = [0u8; 12];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_err() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        buf[..8].copy_from_slice(&(t as u64).to_le_bytes());
    }
    buf.iter().map(|b| i64::from(*b)).collect()
}

/// `Random.State.bits (Random.State.make_self_init ())`
fn self_init_bits() -> i64 {
    State::make(&random_seed()).bits()
}

/// `Filename.temp_file prefix suffix`
fn temp_file(prefix: &str, suffix: &str) -> Result<String, Failure> {
    let dir = std::env::var_os("TMPDIR").map_or_else(|| "/tmp".into(), |d| ocaml_compat::ostr::of_os(&d));
    let mut prng = State::make(&random_seed());
    let mut last = None;
    for _ in 0..=1000 {
        let rnd = prng.bits() & 0xFF_FFFF;
        let name = kappa_files::concat(&dir, &format!("{prefix}{rnd:06x}{suffix}"));
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(ocaml_compat::ostr::path(&name)) {
            Ok(_) => return Ok(name),
            Err(e) => last = Some(kappa_files::sys_error(&name, &e)),
        }
    }
    Err(Failure::Exn(format!("Sys_error({})", ocaml_string(&last.unwrap_or_default()))))
}

/// The state the toplevel exception handlers of KaSim.ml use.
struct Ctx {
    outputs: Outputs,
    colors: Colors,
    tmp_trace: Option<String>,
}

impl Ctx {
    fn remove_trace(&mut self) {
        if let Some(d) = self.tmp_trace.take() {
            let _ = std::fs::remove_file(ocaml_compat::ostr::path(&d));
        }
    }

    /// `Outputs.close ()` in a handler: its own errors escape (exit 3)
    fn close(&mut self) {
        if let Err(e) = self.outputs.close(None) {
            let f: Failure = e.into();
            if let Failure::Exn(s) = f {
                with_err(|fm| {
                    fm.print_string(&s);
                    fm.print_newline();
                });
            }
        }
    }
}

/// `Printexc.to_string` of an exception
fn exn_text(e: &KappaError) -> String {
    match e {
        KappaError::NotFound => "Not_found".into(),
        KappaError::Failure(s) => format!("Failure({})", ocaml_string(s)),
        KappaError::InvalidArgument(s) => format!("Invalid_argument({})", ocaml_string(s)),
        KappaError::SyntaxError(..) => "ExceptionDefn.Syntax_Error(_)".into(),
        KappaError::Exn(s) => s.clone(),
        KappaError::MalformedDecl(..) => "ExceptionDefn.Malformed_Decl(_)".into(),
        KappaError::InternalError(..) => "ExceptionDefn.Internal_Error(_)".into(),
    }
}

/// The handlers at the end of KaSim.ml: the exit code
fn handle(ctx: &mut Ctx, f: Failure) -> i32 {
    match f {
        Failure::Kappa(KappaError::MalformedDecl(m, l)) => {
            ctx.close();
            ctx.remove_trace();
            pp_error(&l, &mut |f| f.print_string(&m));
            2
        }
        Failure::Kappa(KappaError::InternalError(m, l)) => {
            ctx.close();
            ctx.remove_trace();
            pp_error(&l, &mut |f| {
                f.print_string("Internal Error (please report):");
                f.print_space();
                f.print_string(&m);
            });
            2
        }
        Failure::Kappa(KappaError::InvalidArgument(m)) => {
            ctx.close();
            ctx.remove_trace();
            with_err(|f| {
                f.print_newline();
                f.open_vbox(0);
                f.print_string(format!("***Runtime error {m}***"));
                f.close_box();
                f.print_newline();
            });
            2
        }
        Failure::Kappa(e) => {
            let s = exn_text(&e);
            with_err(|f| {
                f.print_string(&s);
                f.print_newline();
            });
            ctx.close();
            ctx.remove_trace();
            3
        }
        Failure::Exn(s) => {
            with_err(|f| {
                f.print_string(&s);
                f.print_newline();
            });
            ctx.close();
            ctx.remove_trace();
            3
        }
        Failure::Syntax(l) => {
            // Klexer4.compile / KappaLexer.compile: print the first error,
            // exit 3 (no Outputs.close: buffered warnings are lost)
            if let Some((m, loc)) = l.first() {
                pp_error(loc, &mut |f| f.print_string(m));
            }
            3
        }
        Failure::Diverges => {
            // OCaml's lexer loops forever here (UB-3); do not hang
            print_err("KaSim (Rust): the OCaml lexer would not terminate on this input (UB-3)\n");
            3
        }
        Failure::Exit(code, err, out) => {
            print_out(out);
            print_err(err);
            code
        }
    }
}

/// `at_exit`: `Format` flushes the std formatters
fn exit_flush() {
    with_out(|f| f.print_flush());
    with_err(|f| f.print_flush());
}

/// KaSim on `argv` (`argv[0]` is the program name): the exit code.
pub fn run(argv: &[String]) -> i32 {
    ARGV0.with(|a| *a.borrow_mut() = argv.first().cloned().unwrap_or_default());
    let code = run_inner(argv);
    exit_flush();
    code
}

fn run_inner(argv: &[String]) -> i32 {
    let a: Args = match args::parse(argv) {
        Ok(a) => a,
        Err(Exit::Info(s)) => {
            print_out(s);
            return 0;
        }
        Err(Exit::Bad(s)) => {
            print_err(s);
            return 2;
        }
        Err(Exit::Version) => {
            with_out(|f| {
                f.print_string(format!("Kappa Simulator: {}", args::VERSION));
                f.print_newline();
            });
            return 0;
        }
    };
    // Outputs.uuid is drawn when the module is initialised
    let uuid = self_init_bits();
    let mut ctx =
        Ctx { outputs: Outputs::new(kappa_files::KappaFiles::default(), uuid), colors: Colors::new(0), tmp_trace: None };
    match main(&a, argv, &mut ctx) {
        Ok(code) => code,
        Err(f) => handle(&mut ctx, f),
    }
}

/// `Kappa_files.set_dir`
fn set_dir(ctx: &mut Ctx, s: &str) -> Result<(), Failure> {
    match std::fs::metadata(ocaml_compat::ostr::path(s)) {
        Ok(m) if !m.is_dir() => {
            with_err(|f| {
                f.print_string(format!("'{s}' is not a directory"));
                f.print_newline();
            });
            return Err(Failure::Exit(1, String::new(), String::new()));
        }
        Ok(_) => {}
        Err(_) => kappa_files::mk_dir_r(s)?,
    }
    ctx.outputs.files.dir = s.to_string();
    Ok(())
}

/// `Tools.read_input ()`: a line of stdin (`Invalid_argument` at the end
/// of the input)
fn read_input() -> Result<String, Failure> {
    use std::io::Read;
    let mut acc = Vec::new();
    let mut b = [0u8; 1];
    loop {
        match std::io::stdin().read(&mut b) {
            Ok(1) if b[0] == b'\n' => return Ok(ocaml_compat::ostr::of_bytes(&acc)),
            Ok(1) => acc.push(b[0]),
            _ => {
                return Err(Failure::Kappa(KappaError::InvalidArgument("Tools.Read_input: cannot read stream".into())))
            }
        }
    }
}

/// `Kappa_files.check_not_exists`
fn check_not_exists(ctx: &mut Ctx, file: &str) -> Result<(), Failure> {
    if file.is_empty() {
        return Ok(());
    }
    let file = ctx.outputs.files.path(file);
    if ocaml_compat::ostr::path(&file).exists() {
        with_err(|f| {
            f.print_string(format!("File '{file}' already exists do you want to erase (y/N)?"));
            f.print_newline();
        });
        let answer = read_input()?;
        if !["y", "Y", "yes", "YES", "Yes"].contains(&answer.as_str()) {
            return Err(Failure::Exit(1, String::new(), String::new()));
        }
        ctx.outputs.files.overwrite = true;
    }
    Ok(())
}

fn main(a: &Args, argv: &[String], ctx: &mut Ctx) -> Result<i32, Failure> {
    set_dir(ctx, &a.output_directory)?;
    if let Some(m) = &a.marshalize_out_file {
        ctx.outputs.files.marshalized = m.clone();
    }
    let debug_mode = a.debug;
    if a.input_files.is_empty() && a.marshalized_in_file.is_empty() {
        print_err(args::usage_msg());
        return Ok(1);
    }
    let check_invariants =
        a.check_invariants || std::env::var("KAPPA_CHECK_INVARIANTS").is_ok_and(|v| !v.is_empty() && v != "0");
    let cpu_time = progress::sys_time();
    let mut warnings = Vec::new();
    let compiled = cli_init::get_compilation(a, &mut warnings);
    for w in warnings {
        ctx.outputs.warning(w);
    }
    let c: Compiled = compiled?;
    if a.show_efficiency {
        let t = progress::sys_time() - cpu_time;
        with_out(|f| {
            f.print_string(format!(" All that took {}s", ocaml_compat::printf::format_f(t, 6)));
            f.print_newline();
        });
    }
    let (the_seed, seed_arg) = match (a.seed, c.conf.seed) {
        (Some(s), _) | (None, Some(s)) => (s, None),
        (None, None) => {
            with_out(|f| {
                f.print_string("+ Self seeding...");
                f.print_newline();
            });
            let out = self_init_bits();
            (out, Some(out))
        }
    };
    ctx.colors = Colors::new(the_seed);
    let random_state = State::make(&[the_seed]);
    if a.batchmode
        && c.counter.max_time().is_none()
        && c.counter.max_events().is_none()
        && !exists_modification(|m| matches!(m, Modification::Stop(_)), &c.env.interventions)
    {
        return Err(Failure::Kappa(KappaError::malformed(
            "There is no way for the simulation to stop.",
            &kappa_ds::loc::Loc::dummy(),
        )));
    }
    let command_line = {
        let mut s = String::new();
        for (i, x) in argv.iter().enumerate() {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(&format!("'{}'", if i == 0 { "KaSim" } else { x.as_str() }));
        }
        if let Some(seed) = seed_arg {
            s.push_str(&format!(" -seed {seed}"));
        }
        s
    };
    let (trace_file, user_trace_file) = match (&a.trace_file, &c.conf.trace_file_name) {
        (Some(x), _) | (None, Some(x)) => (Some(x.clone()), Some(x.clone())),
        (None, None) => match c.story_compression {
            None => (None, None),
            Some(_) => {
                let t = temp_file("trace", ".json")?;
                ctx.tmp_trace = Some(t.clone());
                (Some(t), None)
            }
        },
    };
    let plot_file =
        a.output_data_file.clone().or_else(|| c.conf.output_file_name.clone()).unwrap_or_else(|| "data.csv".into());
    let head = printers::plot_legend(&c.env, debug_mode)?;
    let plot_pack = if head.len() > 1 { Some((plot_file.clone(), format!("Output of {command_line}"), head)) } else { None };
    if !a.compile_mode {
        if let Some(filename) = &a.log_file {
            let conf = kappa_grammar::configuration::Configuration {
                seed: Some(the_seed),
                progress_char: c.conf.progress_char,
                progress_size: c.conf.progress_size,
                dump_if_deadlocked: c.conf.dump_if_deadlocked,
                max_consecutive_clash: c.conf.max_consecutive_clash,
                delta_activities_file_name: c.conf.delta_activities_file_name.clone(),
                trace_file_name: user_trace_file.clone(),
                initial: if c.counter.init_time() == 0. { None } else { Some(c.counter.init_time()) },
                plot_period: Some(c.counter.plot_period()),
                output_file_name: Some(plot_file.clone()),
            };
            let text = printers::initial_inputs(ctx.outputs.uuid, &conf, &c.env, &c.init_l)?;
            ctx.outputs.initial_inputs(filename, &text)?;
        }
    }
    // Kappa_files.setCheckFileExists ~batchmode plot_file
    ctx.outputs.files.set_output_name();
    if a.batchmode {
        ctx.outputs.files.overwrite = true;
    } else {
        let flux = ctx.outputs.files.flux_file.clone();
        check_not_exists(ctx, &flux)?;
        let m = ctx.outputs.files.marshalized.clone();
        check_not_exists(ctx, &m)?;
        check_not_exists(ctx, &plot_file)?;
    }
    if !a.compile_mode {
        ctx.outputs.names.din_rules = printers::ast_rule_names(&c.env)?;
        let pr = printers::print_ast_rule(&c.env, debug_mode);
        let acts = c
            .conf
            .delta_activities_file_name
            .as_deref()
            .map(|f| (f, c.env.nb_syntactic_rules(), &pr as outputs::ActsPrinter<'_>));
        let trace = match &trace_file {
            None => None,
            Some(t) => Some((t.as_str(), trace_header(ctx.outputs.uuid, &c)?)),
        };
        ctx.outputs.initialize(acts, trace, plot_pack.clone())?;
    }
    // Kappa_files.with_marshalized
    if !ctx.outputs.files.marshalized.is_empty() {
        let x = ctx.outputs.files.path(&ctx.outputs.files.marshalized.clone());
        kappa_files::mk_dir_r(&kappa_files::dirname(&x))?;
        std::fs::write(ocaml_compat::ostr::path(&x), c.package.encode())
            .map_err(|e| Failure::Exn(format!("Sys_error({})", ocaml_string(&kappa_files::sys_error(&x, &e)))))?;
    }
    let cpu_time = progress::sys_time();
    with_out(|f| {
        f.print_string("+ Building initial state");
        f.print_flush();
    });
    ctx.outputs.counter_now = (c.counter.current_time(), c.counter.current_event());
    let Ctx { outputs, colors, .. } = ctx;
    let mut out = |d: Data| outputs.go(colors, d);
    let (mut sim, stop) = build_initial_state(
        &mut out,
        debug_mode,
        c.counter.clone(),
        &c.env,
        trace_file.is_some(),
        c.conf.delta_activities_file_name.is_some(),
        random_state,
        &c.init_l,
        c.conf.max_consecutive_clash,
        c.conf.dump_if_deadlocked,
    )?;
    ctx.outputs.counter_now = (sim.counter.current_time(), sim.counter.current_event());
    check_output(&mut ctx.outputs)?;
    with_out(|f| f.print_string(format!(" ({} agents)", sim.graph.edges.stats().nb_agents)));
    if a.show_efficiency {
        let t = progress::sys_time() - cpu_time;
        with_out(|f| f.print_string(format!(" took {}s", ocaml_compat::printf::format_f(t, 6))));
    }
    with_out(|f| {
        f.print_newline();
        f.print_string("Done");
        f.print_newline();
        f.print_string(format!("+ Command line to rerun is: {command_line}"));
        f.print_newline();
    });
    if a.compile_mode || debug_mode {
        with_err(|f| printers::compile_dump(f, &c.env, &c.contact_map, &mut sim.graph, debug_mode))?;
    }
    if let Some(f) = &a.domain_output_file {
        let j = c.env.domain().to_yojson()?;
        let p = ctx.outputs.files.path(f);
        std::fs::write(ocaml_compat::ostr::path(&p), ocaml_compat::ostr::into_bytes(format!("{}\n", j.to_compact_string())))
            .map_err(|e| Failure::Exn(format!("Sys_error({})", ocaml_string(&kappa_files::sys_error(&p, &e)))))?;
    }
    ctx.outputs.flush_warning();
    if a.compile_mode {
        ctx.remove_trace();
        return Ok(0);
    }
    if plot_pack.is_some() && sim.counter.positive_plot_period() {
        let v = observables_values(&c.env, &sim.graph, &sim.counter, None)?;
        ctx.outputs.go(&mut ctx.colors, Data::Plot(v));
        check_output(&mut ctx.outputs)?;
    }
    let mut progress = progress::Progress::create(c.conf.progress_size, c.conf.progress_char);
    if !stop {
        if a.interactive {
            return Err(Failure::Exit(2, "KaSim (Rust): interactive mode is not supported yet (Phase 6)\n".into(), String::new()));
        }
        loop {
            let Ctx { outputs, colors, .. } = &mut *ctx;
            let mut out = |d: Data| outputs.go(colors, d);
            let r = sim.a_loop(&mut out);
            outputs.counter_now = (sim.counter.current_time(), sim.counter.current_event());
            let stop = r?;
            check_output(&mut ctx.outputs)?;
            if check_invariants {
                if let Err(m) = kappa_sim::invariants::check(&sim) {
                    return Err(Failure::Exit(
                        4,
                        format!(
                            "Invariant violated after event {} (t={}): {m}\n",
                            sim.counter.current_event(),
                            sim.counter.current_time()
                        ),
                        String::new(),
                    ));
                }
            }
            if stop {
                break;
            }
            progress.tick(
                a.show_efficiency,
                sim.counter.current_time(),
                sim.counter.time_ratio(),
                sim.counter.current_event(),
                sim.counter.event_ratio(),
            );
        }
    }
    // finalize
    {
        let Ctx { outputs, colors, .. } = &mut *ctx;
        let mut out = |d: Data| outputs.go(colors, d);
        let r = sim.end_of_simulation(&mut out);
        outputs.counter_now = (sim.counter.current_time(), sim.counter.current_event());
        r?;
    }
    check_output(&mut ctx.outputs)?;
    progress.complete(sim.counter.current_time(), sim.counter.current_event());
    ctx.outputs.close(Some(sim.counter.current_event()))?;
    if let (Some(dump), Some((none, weak, strong))) = (&trace_file, c.story_compression) {
        let mut args: Vec<String> = Vec::new();
        if a.time_independent {
            args.push("--time-independent".into());
        }
        if let Some(f) = &c.cflow_file {
            args.push("-o".into());
            args.push(f.clone());
        }
        args.push("-format".into());
        args.push(c.format_cflow.clone());
        if strong {
            args.push("--strong".into());
        }
        if weak {
            args.push("--weak".into());
        }
        if none {
            args.push("--none".into());
        }
        args.push("-d".into());
        args.push(ctx.outputs.files.dir.clone());
        args.push(ctx.outputs.files.path(dump));
        let prog = kastor_path();
        match std::process::Command::new(ocaml_compat::ostr::path(&prog)).args(args.iter().map(|a| ocaml_compat::ostr::path(a))).status() {
            Err(_) => {
                return Err(Failure::Kappa(KappaError::malformed(
                    format!("Executable '{prog}' can not be found to compute stories."),
                    &kappa_ds::loc::Loc::dummy(),
                )))
            }
            Ok(st) => match st.code() {
                Some(127) => {
                    return Err(Failure::Kappa(KappaError::malformed(
                        format!("Executable '{prog}' can not be found to compute stories."),
                        &kappa_ds::loc::Loc::dummy(),
                    )))
                }
                Some(0) => {}
                Some(n) => return Err(Failure::Exit(n, String::new(), String::new())),
                None => {
                    use std::os::unix::process::ExitStatusExt;
                    let s = st.signal().unwrap_or(0);
                    return Err(Failure::Kappa(KappaError::Failure(format!("Killed with signal {s}"))));
                }
            },
        }
    }
    print_out("Simulation ended\n");
    ctx.remove_trace();
    let mut f = ocaml_compat::format::Formatter::new();
    sim.counter.print_efficiency(&mut f);
    f.print_flush();
    print_out(f.take_buffer());
    Ok(0)
}

/// An output error met during the last step escapes as OCaml's exception
fn check_output(o: &mut Outputs) -> Result<(), Failure> {
    match o.error.take() {
        None => Ok(()),
        Some(e) => Err(e.into()),
    }
}

/// `Trace.init_trace_file ~uuid env desc`
fn trace_header(uuid: i64, c: &Compiled) -> Result<Vec<u8>, Failure> {
    let model = c.env.to_yojson().map_err(Failure::Kappa)?;
    Ok(kappa_sim::trace::trace_header(uuid, &model))
}

/// The KaStor executable next to ours (`finalize` in KaSim.ml)
fn kastor_path() -> String {
    let exe = std::env::current_exe().map(|p| ocaml_compat::ostr::of_os(p.as_os_str())).unwrap_or_else(|_| argv0());
    let predir = kappa_files::dirname(&exe);
    let dir = if kappa_files::is_implicit(&exe) && predir == "." { String::new() } else { format!("{predir}/") };
    if kappa_files::basename(&predir) == "main" {
        let prepredir = kappa_files::dirname(&predir);
        if kappa_files::basename(&prepredir) == "core"
            && kappa_files::basename(&kappa_files::dirname(&prepredir)) == "default"
        {
            return format!("{prepredir}/agents/KaStor.exe");
        }
    }
    format!("{dir}KaStor")
}
