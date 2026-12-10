//! The `KaSim` command (core/main/KaSim.ml) on top of the Rust port.
//!
//! Phase 4b: compile, build the initial state, run the simulation loop
//! with `KAPPA_LOCKSTEP` tracing; output files are Phase 5 (only `.ka`
//! snapshots and `-dump-cc` are written). Rust-only: `--check-invariants`
//! (or `KAPPA_CHECK_INVARIANTS=1`) recomputes the incremental state from
//! scratch after every loop iteration and aborts on a mismatch.

pub mod args;
pub mod blob;
pub mod cli_init;
pub mod outputs;

use args::{Args, Exit};
use cli_init::{Compiled, Failure};
use kappa_ds::error::KappaError;
use kappa_sim::data::Data;
use kappa_sim::state_interpreter::{build_initial_state, observables_values};
use kappa_terms::primitives::{exists_modification, Modification};
use ocaml_compat::random::State;
use outputs::Files;

fn report_kappa(e: &KappaError) -> i32 {
    match e {
        KappaError::MalformedDecl(m, l) | KappaError::SyntaxError(m, l) => {
            eprintln!("{}\nError: {}", l.to_ocaml_string(), String::from_utf8_lossy(m));
            2
        }
        KappaError::InternalError(m, l) => {
            eprintln!("{}\nError: Internal Error (please report): {}", l.to_ocaml_string(), String::from_utf8_lossy(m));
            2
        }
        KappaError::InvalidArgument(m) => {
            eprintln!("\n***Runtime error {m}***");
            2
        }
        e => {
            eprintln!("{e}");
            3
        }
    }
}

fn report(f: &Failure) -> i32 {
    match f {
        Failure::Kappa(e) => report_kappa(e),
        Failure::Syntax(l) => {
            if let Some((m, loc)) = l.first() {
                eprintln!("{}\nError: {}", loc.to_ocaml_string(), String::from_utf8_lossy(m));
            }
            3
        }
        Failure::Diverges => {
            // OCaml's lexer loops forever here (UB-3); do not hang
            eprintln!("KaSim (Rust): the OCaml lexer would not terminate on this input (UB-3)");
            3
        }
        Failure::Other(m, c) => {
            eprintln!("{m}");
            *c
        }
    }
}

/// `Random.self_init (); Random.bits ()` (12 bytes of /dev/urandom)
fn self_seed() -> i64 {
    use std::io::Read;
    let mut buf = [0u8; 12];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_err() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        buf[..8].copy_from_slice(&(t as u64).to_le_bytes());
    }
    let seed: Vec<i64> = buf.iter().map(|b| i64::from(*b)).collect();
    State::make(&seed).bits()
}

fn print_messages(warnings: &mut cli_init::Warnings, logs: &mut Vec<String>) {
    for l in logs.drain(..) {
        println!("{l}");
    }
    for (m, loc) in warnings.drain(..) {
        eprintln!("{}\nWarning: {}", loc.to_ocaml_string(), String::from_utf8_lossy(&m));
    }
}

/// `Model.check_if_counter_is_filled_enough`
fn counter_filled_enough(c: &Compiled) -> Result<(), KappaError> {
    if exists_modification(|m| matches!(m, Modification::Stop(_)), &c.env.interventions) {
        Ok(())
    } else {
        Err(KappaError::malformed("There is no way for the simulation to stop.", &kappa_ds::loc::Loc::dummy()))
    }
}

/// KaSim on `argv` (without the program name): the exit code.
pub fn run(argv: &[String]) -> i32 {
    let a: Args = match args::parse(argv) {
        Ok(a) => a,
        Err(Exit::Info(s)) => {
            print!("{s}");
            return 0;
        }
        Err(Exit::Bad(s)) => {
            eprint!("{s}");
            return 2;
        }
    };
    // Kappa_files.set_dir
    let od = std::path::Path::new(&a.output_directory);
    if od.exists() && !od.is_dir() {
        eprintln!("'{}' is not a directory", a.output_directory);
        return 1;
    }
    if !od.exists() {
        if let Err(e) = std::fs::create_dir_all(od) {
            eprintln!("{e}");
            return 2;
        }
    }
    if a.input_files.is_empty() && a.marshalized_in_file.is_empty() {
        eprint!("{}", args::USAGE);
        return 1;
    }
    let check_invariants =
        a.check_invariants || std::env::var("KAPPA_CHECK_INVARIANTS").is_ok_and(|v| !v.is_empty() && v != "0");
    let mut warnings = Vec::new();
    let mut logs = Vec::new();
    let compiled = match cli_init::get_compilation(&a, &mut warnings, &mut logs) {
        Ok(c) => c,
        Err(f) => {
            print_messages(&mut warnings, &mut logs);
            return report(&f);
        }
    };
    print_messages(&mut warnings, &mut logs);
    let files = Files { output_dir: a.output_directory.clone(), overwrite: a.batchmode };
    match simulate(&a, compiled, &files, check_invariants) {
        Ok(()) => 0,
        Err(e) => report(&e),
    }
}

fn simulate(a: &Args, c: Compiled, files: &Files, check_invariants: bool) -> Result<(), Failure> {
    let seed = match (a.seed, c.conf.seed) {
        (Some(s), _) | (None, Some(s)) => s,
        (None, None) => {
            println!("+ Self seeding...");
            self_seed()
        }
    };
    let random_state = State::make(&[seed]);
    if a.batchmode && c.counter.max_time().is_none() && c.counter.max_events().is_none() {
        counter_filled_enough(&c)?;
    }
    let trace_file = a
        .trace_file
        .clone()
        .or_else(|| c.conf.trace_file_name.clone())
        .or_else(|| c.story_compression.map(|_| "trace.json".to_string()));
    if let Some(f) = &a.marshalize_out_file {
        let p = files.path(f);
        if let Some(d) = p.parent() {
            if !d.as_os_str().is_empty() {
                std::fs::create_dir_all(d).map_err(|e| Failure::Other(e.to_string(), 2))?;
            }
        }
        std::fs::write(&p, c.package.encode()).map_err(|e| Failure::Other(format!("Sys_error(\"{}\")", e), 3))?;
    }
    let mut out = |d: Data| files.go(d);
    let (mut sim, stop) = build_initial_state(
        &mut out,
        a.debug,
        c.counter.clone(),
        &c.env,
        trace_file.is_some(),
        c.conf.delta_activities_file_name.is_some(),
        random_state,
        &c.init_l,
        c.conf.max_consecutive_clash,
        c.conf.dump_if_deadlocked,
    )?;
    println!("+ Building initial state ({} agents)", sim.graph.edges.stats().nb_agents);
    if let Some(f) = &a.domain_output_file {
        let j = c.env.domain().to_yojson()?;
        std::fs::write(files.path(f), j.to_compact_string()).map_err(|e| Failure::Other(e.to_string(), 3))?;
    }
    if a.compile_mode {
        return Ok(());
    }
    if c.env.observables.len() > 1 && sim.counter.positive_plot_period() {
        let v = observables_values(&c.env, &sim.graph, &sim.counter, None)?;
        out(Data::Plot(v));
    }
    if !stop {
        if a.interactive {
            return Err(Failure::Other("KaSim (Rust): interactive mode is not supported yet (Phase 6)".into(), 2));
        }
        loop {
            let stop = sim.a_loop(&mut out)?;
            if check_invariants {
                if let Err(m) = kappa_sim::invariants::check(&sim) {
                    return Err(Failure::Other(
                        format!(
                            "Invariant violated after event {} (t={}): {m}",
                            sim.counter.current_event(),
                            sim.counter.current_time()
                        ),
                        4,
                    ));
                }
            }
            if stop {
                break;
            }
        }
    }
    sim.end_of_simulation(&mut out)?;
    println!("Simulation ended");
    Ok(())
}
