//! The KaSim command line: `Run_cli_args`, `Kasim_args` and `Common_args`
//! (core/cli), parsed with OCaml `Arg.parse` semantics (options in any
//! order, `-opt=value` accepted, anonymous arguments are input files,
//! list-valued options *prepend*, so the input files and the `-var`
//! overwrites end up in reverse command-line order, as in OCaml).

use kappa_ds::nbr::Nbr;
use kappa_grammar::driver::Syntax;
use kappa_terms::pattern::SharingLevel;
use ocaml_compat::parse::{float_of_string, int_of_string};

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
    /// print to stdout, exit 0 (`-help`, `--version`)
    Info(String),
    /// `Arg.Bad`/`Arg.Help`-style error: print to stderr, exit 2
    Bad(String),
}

pub const USAGE: &str = "KaSim 4.1.3 (Rust port):\nUsage is KaSim [-l time] [-p delta_t] [-o output_file] input_files\n";

enum Spec {
    Unit(fn(&mut Args)),
    Str(fn(&mut Args, &str) -> Result<(), String>),
    Float(fn(&mut Args, f64) -> Result<(), String>),
    Int(fn(&mut Args, i64) -> Result<(), String>),
    Var,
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
        "--debug" => Spec::Unit(|a| a.debug = true),
        "--backtrace" => Spec::Unit(|a| a.backtrace = true),
        "--gluttony" => Spec::Unit(|_| ()),
        // Rust only
        "--check-invariants" => Spec::Unit(|a| a.check_invariants = true),
        _ => return None,
    })
}

/// `Arg.parse` of KaSim's options on `argv` (without the program name).
pub fn parse(argv: &[String]) -> Result<Args, Exit> {
    let mut a = Args::default();
    let mut i = 0;
    let bad = |m: String| Exit::Bad(format!("KaSim: {m}.\n{USAGE}"));
    while i < argv.len() {
        let arg = &argv[i];
        i += 1;
        if !arg.starts_with('-') {
            a.input_files.insert(0, arg.clone());
            continue;
        }
        if arg == "-help" || arg == "--help" {
            return Err(Exit::Info(USAGE.to_string()));
        }
        if arg == "--version" {
            return Err(Exit::Info("Kappa Simulator: 4.1.3 (Rust port)\n".to_string()));
        }
        let (key, inline): (&str, Option<String>) = match spec(arg) {
            Some(_) => (arg.as_str(), None),
            None => match arg.split_once('=') {
                Some((k, v)) if spec(k).is_some() => (k, Some(v.to_string())),
                _ => return Err(bad(format!("unknown option '{arg}'"))),
            },
        };
        let Some(sp) = spec(key) else { return Err(bad(format!("unknown option '{arg}'"))) };
        let mut inline = inline;
        let mut next = |i: &mut usize| -> Result<String, Exit> {
            if let Some(v) = inline.take() {
                return Ok(v);
            }
            match argv.get(*i) {
                Some(v) => {
                    *i += 1;
                    Ok(v.clone())
                }
                None => Err(Exit::Bad(format!("KaSim: option '{key}' needs an argument.\n{USAGE}"))),
            }
        };
        match sp {
            Spec::Unit(f) => f(&mut a),
            Spec::Str(f) => {
                let v = next(&mut i)?;
                f(&mut a, &v).map_err(|m| Exit::Bad(format!("KaSim: {m}\n{USAGE}")))?
            }
            Spec::Float(f) => {
                let v = next(&mut i)?;
                let x = float_of_string(&v)
                    .map_err(|_| bad(format!("wrong argument '{v}'; option '{key}' expects a float")))?;
                f(&mut a, x).map_err(|m| Exit::Bad(format!("KaSim: {m}\n{USAGE}")))?
            }
            Spec::Int(f) => {
                let v = next(&mut i)?;
                let x = int_of_string(&v)
                    .map_err(|_| bad(format!("wrong argument '{v}'; option '{key}' expects an integer")))?;
                f(&mut a, x).map_err(|m| Exit::Bad(format!("KaSim: {m}\n{USAGE}")))?
            }
            Spec::Var => {
                let name = next(&mut i)?;
                let v = next(&mut i)?;
                let n = Nbr::of_string(&v)
                    .map_err(|_| Exit::Bad(format!("KaSim: \"{v}\" is not a valid value\n{USAGE}")))?;
                a.alg_var_overwrite.insert(0, (name, n));
            }
        }
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;

    fn p(s: &str) -> Args {
        parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>()).unwrap()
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
        assert!(matches!(parse(&["-zz".to_string()]), Err(Exit::Bad(_))));
        assert!(matches!(parse(&["-l".to_string()]), Err(Exit::Bad(_))));
    }
}
