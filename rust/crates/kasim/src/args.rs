//! The KaSim command line: `Run_cli_args`, `Kasim_args` and `Common_args`
//! (core/cli), parsed with OCaml `Arg.parse` semantics (options in any
//! order, `-opt=value` accepted, anonymous arguments are input files,
//! list-valued options *prepend*, so the input files and the `-var`
//! overwrites end up in reverse command-line order, as in OCaml).

use kappa_ds::nbr::Nbr;
use kappa_grammar::driver::Syntax;
use kappa_terms::pattern::SharingLevel;
use ocaml_compat::parse::int_of_string;

/// `Kasim_args.directive_unit`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Time,
    Event,
}

/// `Run_cli_args.t` + `Kasim_args.t` + `Common_args.t` (+ Rust-only flags)
#[derive(Debug, Clone)]
pub struct Args {
    // Run_cli_args
    /// in OCaml list order (last given first)
    pub input_files: Vec<String>,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub plot_period: Option<f64>,
    pub output_data_file: Option<String>,
    pub output_directory: String,
    pub batchmode: bool,
    pub interactive: bool,
    pub syntax: Syntax,
    // Kasim_args
    /// in OCaml list order (last given first)
    pub alg_var_overwrite: Vec<(String, Nbr)>,
    pub marshalized_in_file: String,
    pub initial_mix: Option<String>,
    pub rescale: Option<f64>,
    pub seed: Option<i64>,
    pub unit: Unit,
    pub marshalize_out_file: Option<String>,
    pub domain_output_file: Option<String>,
    pub trace_file: Option<String>,
    pub log_file: Option<String>,
    pub compile_mode: bool,
    pub sharing: SharingLevel,
    pub show_efficiency: bool,
    pub time_independent: bool,
    // Common_args
    pub debug: bool,
    pub backtrace: bool,
    // Rust only
    /// `--check-invariants`: recompute the incremental state from scratch
    /// after every event and abort on a mismatch
    pub check_invariants: bool,
}

impl Default for Args {
    fn default() -> Self {
        Args {
            input_files: Vec::new(),
            min_value: None,
            max_value: None,
            plot_period: None,
            output_data_file: None,
            output_directory: ".".into(),
            batchmode: false,
            interactive: false,
            syntax: Syntax::V4,
            alg_var_overwrite: Vec::new(),
            marshalized_in_file: String::new(),
            initial_mix: None,
            rescale: None,
            seed: None,
            unit: Unit::Time,
            marshalize_out_file: None,
            domain_output_file: None,
            trace_file: None,
            log_file: Some("inputs".into()),
            compile_mode: false,
            sharing: SharingLevel::CompatiblePatterns,
            show_efficiency: false,
            time_independent: false,
            debug: false,
            backtrace: false,
            check_invariants: false,
        }
    }
}

/// How the parsing ended without a usable [`Args`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    /// `Arg.Help`: print to stdout, exit 0
    Info(String),
    /// `Arg.Bad`: print to stderr, exit 2
    Bad(String),
    /// `--version` (`Common_args.do_version`): `Format.print_string`
    /// + `print_newline` on stdout, exit 0
    Version,
}

/// `Version.version_string` (`git describe --always --dirty` at build
/// time, as `dev/get-git-version.ml`; see build.rs)
pub const VERSION: &str = env!("KAPPA_VERSION_STRING");

/// `KaSim.usage_msg`
pub fn usage_msg() -> String {
    format!("KaSim {VERSION}:\nUsage is KaSim [-l time] [-p delta_t] [-o output_file] input_files\n")
}

enum Spec {
    Unit(fn(&mut Args)),
    Str(fn(&mut Args, &str) -> Result<(), String>),
    Float(fn(&mut Args, f64) -> Result<(), String>),
    Int(fn(&mut Args, i64) -> Result<(), String>),
    /// `-var`: `Arg.Tuple [String; String]`
    Var,
    /// `--version`
    Version,
}

/// The options in `Arg` order with their documentation
/// (`Run_cli_args.options @ Kasim_args.options @ Common_args.options`).
const DOCS: &[(&str, &str)] = &[
    ("-i", "name of a kappa file to use as input (can be used multiple times for multiple input files)"),
    ("-initial", "Min time of simulation (arbitrary time unit)"),
    ("-l", "Limit of the simulation"),
    ("-t", "Deprecated option"),
    ("-p", "plot period: time interval between points in plot (default: 1.0)"),
    ("-o", "file name for data output"),
    ("-d", "Specifies directory name where output file(s) should be stored"),
    (
        "-mode",
        "either \"batch\" to never ask anything to the user or \"interactive\" to ask something before doing anything",
    ),
    ("-syntax", "Use explicit notation for free site"),
    ("-mixture", "Take the initial state from this file (ignore %init from other files)"),
    ("-var", "Set a variable to a given value"),
    ("-load-sim", "load simulation package instead of kappa files"),
    ("-rescale", "Apply rescaling factor to initial condition"),
    ("-u", "unit (time/event) in which limit and plot period are specified"),
    ("-e", "Deprecated option"),
    ("-make-sim", "save kappa files as a simulation package"),
    ("-dump-cc", "file name for dumping the domain of observables"),
    ("-trace", "file name for dumping the simulation trace"),
    ("--time-independent", "Disable the use of time in story heuristics (for the test suite)"),
    ("-seed", "Seed for the random number generator"),
    ("--print-efficiency", "KaSim tells how fast it runs"),
    ("-sharing", "Level of sharing computed between patterns during initialization (None/Compatible/Max)"),
    ("--compile", "Display rule compilation as action list"),
    ("-log", "file name of the file to regenerate the exact same simulation"),
    ("--no-log", "Do not generate a file to redo the exact same simulation"),
    ("--version", "display version number"),
    ("--debug", "Enable debug mode"),
    ("--backtrace", "Backtracing exceptions"),
    ("--gluttony", "Lower gc activity for a faster but memory intensive simulation"),
];

/// `Arg.usage_string speclist usage_msg` (with the added `-help`/`--help`)
pub fn usage_string() -> String {
    let mut b = format!("{}\n", usage_msg());
    for (k, d) in DOCS {
        b.push_str(&format!("  {k} {d}\n"));
    }
    b.push_str("  -help  Display this list of options\n  --help  Display this list of options\n");
    b
}

fn spec(key: &str) -> Option<Spec> {
    Some(match key {
        // Run_cli_args
        "-i" => Spec::Str(|a, s| {
            a.input_files.insert(0, s.to_string());
            Ok(())
        }),
        "-initial" => Spec::Float(|a, f| {
            a.min_value = Some(f);
            Ok(())
        }),
        "-l" => Spec::Float(|a, f| {
            a.max_value = Some(f);
            Ok(())
        }),
        "-t" => Spec::Float(|_, f| {
            Err(format!(
                "Option '-t' has been replace by '[-u time] -l {}'",
                ocaml_compat::printf::string_of_float(f)
            ))
        }),
        "-p" => Spec::Float(|a, f| {
            a.plot_period = Some(f);
            Ok(())
        }),
        "-o" => Spec::Str(|a, s| {
            a.output_data_file = Some(s.into());
            Ok(())
        }),
        "-d" => Spec::Str(|a, s| {
            a.output_directory = s.into();
            Ok(())
        }),
        "-mode" => Spec::Str(|a, s| {
            if s == "batch" {
                a.batchmode = true
            } else if s == "interactive" {
                a.interactive = true
            }
            Ok(())
        }),
        "-syntax" => Spec::Str(|a, s| {
            a.syntax = match s {
                "3" | "v3" | "V3" => Syntax::V3,
                "4" | "v4" | "V4" => Syntax::V4,
                _ => return Err(format!("\"{s}\" is not a valid syntax version")),
            };
            Ok(())
        }),
        // Kasim_args
        "-mixture" => Spec::Str(|a, s| {
            a.initial_mix = Some(s.into());
            Ok(())
        }),
        "-var" => Spec::Var,
        "-load-sim" => Spec::Str(|a, s| {
            a.marshalized_in_file = s.into();
            Ok(())
        }),
        "-rescale" => Spec::Float(|a, f| {
            a.rescale = Some(f);
            Ok(())
        }),
        "-u" => Spec::Str(|a, s| {
            a.unit = match s {
                "time" | "Time" | "t" => Unit::Time,
                "event" | "events" | "e" | "Event" | "Events" => Unit::Event,
                _ => return Err(format!("Unrecognized unit: {s}")),
            };
            Ok(())
        }),
        "-e" => Spec::Int(|_, e| Err(format!("Option '-e' has been replace by '-u event -l {e}'"))),
        "-make-sim" => Spec::Str(|a, s| {
            a.marshalize_out_file = Some(s.into());
            Ok(())
        }),
        "-dump-cc" => Spec::Str(|a, s| {
            a.domain_output_file = Some(s.into());
            Ok(())
        }),
        "-trace" => Spec::Str(|a, s| {
            a.trace_file = Some(s.into());
            Ok(())
        }),
        "--time-independent" => Spec::Unit(|a| a.time_independent = true),
        "-seed" => Spec::Int(|a, i| {
            a.seed = Some(i);
            Ok(())
        }),
        "--print-efficiency" => Spec::Unit(|a| a.show_efficiency = true),
        "-sharing" => Spec::Str(|a, s| {
            a.sharing = match s {
                "no" | "none" | "None" => SharingLevel::NoSharing,
                // "Compatible" selects Max_sharing in OCaml (sic)
                "Compatible" | "max" | "Max" => SharingLevel::MaxSharing,
                _ => return Err(format!("Unrecognized sharing level: {s}")),
            };
            Ok(())
        }),
        "--compile" => Spec::Unit(|a| a.compile_mode = true),
        "-log" => Spec::Str(|a, s| {
            a.log_file = Some(s.into());
            Ok(())
        }),
        "--no-log" => Spec::Unit(|a| a.log_file = None),
        // Common_args
        "--version" => Spec::Version,
        "--debug" => Spec::Unit(|a| a.debug = true),
        "--backtrace" => Spec::Unit(|a| a.backtrace = true),
        "--gluttony" => Spec::Unit(|_| ()),
        // Rust only
        "--check-invariants" => Spec::Unit(|a| a.check_invariants = true),
        _ => return None,
    })
}

/// `Arg` internal errors (`Arg.error`)
enum ArgError {
    Unknown(String),
    Missing(String),
    Wrong(String, String, &'static str),
    Message(String),
}

/// `Arg.parse` of KaSim's options on `argv` (`argv[0]` is the program
/// name, used in error messages as OCaml does).
pub fn parse(argv: &[String]) -> Result<Args, Exit> {
    let progname = argv.first().map_or("(?)", |s| s.as_str()).to_string();
    let convert = |e: ArgError| -> Exit {
        let mut b = String::new();
        let help = matches!(&e, ArgError::Unknown(s) if s == "-help" || s == "--help");
        match e {
            ArgError::Unknown(s) if s == "-help" || s == "--help" => {}
            ArgError::Unknown(s) => b.push_str(&format!("{progname}: unknown option '{s}'.\n")),
            ArgError::Missing(s) => b.push_str(&format!("{progname}: option '{s}' needs an argument.\n")),
            ArgError::Wrong(o, a, exp) => {
                b.push_str(&format!("{progname}: wrong argument '{a}'; option '{o}' expects {exp}.\n"))
            }
            ArgError::Message(s) => b.push_str(&format!("{progname}: {s}.\n")),
        }
        b.push_str(&usage_string());
        if help {
            Exit::Info(b)
        } else {
            Exit::Bad(b)
        }
    };
    let mut a = Args::default();
    let mut cur = 1;
    while cur < argv.len() {
        let s = &argv[cur];
        if s.starts_with('-') {
            let (sp, follow): (Spec, Option<String>) = match spec(s) {
                Some(sp) => (sp, None),
                None => match s.split_once('=') {
                    Some((k, v)) => match spec(k) {
                        Some(sp) => (sp, Some(v.to_string())),
                        None => return Err(convert(ArgError::Unknown(s.clone()))),
                    },
                    None => return Err(convert(ArgError::Unknown(s.clone()))),
                },
            };
            let get_arg = |cur: usize| -> Result<String, Exit> {
                match &follow {
                    Some(v) => Ok(v.clone()),
                    None => match argv.get(cur + 1) {
                        Some(v) => Ok(v.clone()),
                        None => Err(convert(ArgError::Missing(s.clone()))),
                    },
                }
            };
            let consume = |cur: &mut usize| {
                if follow.is_none() {
                    *cur += 1
                }
            };
            let no_arg = || -> Result<(), Exit> {
                match &follow {
                    None => Ok(()),
                    Some(v) => Err(convert(ArgError::Wrong(s.clone(), v.clone(), "no argument"))),
                }
            };
            let user = |r: Result<(), String>| r.map_err(|m| convert(ArgError::Message(m)));
            match sp {
                Spec::Unit(f) => {
                    no_arg()?;
                    f(&mut a)
                }
                Spec::Version => {
                    no_arg()?;
                    return Err(Exit::Version);
                }
                Spec::Str(f) => {
                    let v = get_arg(cur)?;
                    user(f(&mut a, &v))?;
                    consume(&mut cur);
                }
                Spec::Float(f) => {
                    let v = get_arg(cur)?;
                    let x = ocaml_compat::parse::float_of_string(&v)
                        .map_err(|_| convert(ArgError::Wrong(s.clone(), v.clone(), "a float")))?;
                    user(f(&mut a, x))?;
                    consume(&mut cur);
                }
                Spec::Int(f) => {
                    let v = get_arg(cur)?;
                    let x = int_of_string(&v).map_err(|_| convert(ArgError::Wrong(s.clone(), v.clone(), "an integer")))?;
                    user(f(&mut a, x))?;
                    consume(&mut cur);
                }
                Spec::Var => {
                    no_arg()?;
                    // Tuple [String name; String value]: follow is None here
                    let name = get_arg(cur)?;
                    cur += 1;
                    let v = get_arg(cur)?;
                    let n = Nbr::of_string(&v).map_err(|_| convert(ArgError::Message(format!("\"{v}\" is not a valid value"))))?;
                    a.alg_var_overwrite.insert(0, (name, n));
                    cur += 1;
                }
            }
        } else {
            a.input_files.insert(0, s.clone());
        }
        cur += 1;
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;

    fn p(s: &str) -> Args {
        parse(&std::iter::once("KaSim").chain(s.split_whitespace()).map(String::from).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn order_and_values() {
        let a = p("a.ka -seed 12 b.ka -l 3 -u e -var x 2 -var y 1.5 -syntax 3 -mode batch -sharing Compatible");
        assert_eq!(a.input_files, vec!["b.ka".to_string(), "a.ka".to_string()]);
        assert_eq!(a.seed, Some(12));
        assert_eq!(a.max_value, Some(3.));
        assert_eq!(a.unit, Unit::Event);
        assert_eq!(a.alg_var_overwrite[0].0, "y");
        assert_eq!(a.syntax, Syntax::V3);
        assert!(a.batchmode);
        assert_eq!(a.sharing, SharingLevel::MaxSharing);
        let a = p("-l=4 -i m.ka");
        assert_eq!(a.max_value, Some(4.));
        assert_eq!(a.input_files, vec!["m.ka".to_string()]);
        assert!(matches!(parse(&["K".to_string(), "-zz".to_string()]), Err(Exit::Bad(_))));
        assert!(matches!(parse(&["K".to_string(), "-l".to_string()]), Err(Exit::Bad(_))));
    }
}
