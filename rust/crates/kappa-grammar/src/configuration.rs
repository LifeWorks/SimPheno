//! Port of `Configuration.parse` (core/term/configuration.ml): the `%def`
//! parameters of a model, with OCaml's error messages and locations.

use crate::ast::Configuration as Def;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use ocaml_compat::parse::{float_of_string, int_of_string};

/// `Configuration.period`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Period {
    DE(i64),
    DT(f64),
}

/// `Configuration.t`.
#[derive(Debug, Clone, PartialEq)]
pub struct Configuration {
    pub progress_size: i64,
    pub progress_char: u8,
    pub dump_if_deadlocked: bool,
    pub initial: Option<f64>,
    pub max_consecutive_clash: i64,
    pub output_file_name: Option<String>,
    pub plot_period: Option<Period>,
    pub seed: Option<i64>,
    pub trace_file_name: Option<String>,
    pub delta_activities_file_name: Option<String>,
}

impl Default for Configuration {
    /// `Configuration.empty`
    fn default() -> Self {
        Configuration {
            progress_size: 70,
            progress_char: b'#',
            dump_if_deadlocked: true,
            initial: None,
            max_consecutive_clash: 3,
            output_file_name: None,
            plot_period: None,
            seed: None,
            trace_file_name: None,
            delta_activities_file_name: None,
        }
    }
}

/// The result of `Configuration.parse`: the configuration, the story
/// compression modes `(none, weak, strong)`, the cflow format and file.
pub type Parsed = (Configuration, (bool, bool, bool), String, Option<String>);

fn malformed(m: String, pos: &Loc) -> KappaError {
    KappaError::malformed(m, pos)
}

fn get_value<'a>(pos_p: &Loc, param: &str, l: &'a [Annoted<String>]) -> KResult<&'a Annoted<String>> {
    match l {
        [x] => Ok(x),
        _ => Err(malformed(format!("Wrong number of arguments for parameter {param}"), pos_p)),
    }
}

fn to_int(v: &str, p: &Loc) -> KResult<i64> {
    int_of_string(v).map_err(|_| malformed(format!("Value {v} should be an integer"), p))
}

fn to_float(v: &str, p: &Loc) -> KResult<f64> {
    float_of_string(v).map_err(|_| malformed(format!("Value {v} should be a float"), p))
}

/// `Configuration.parse result`.
pub fn parse(result: &[Def]) -> KResult<Parsed> {
    let mut conf = Configuration::default();
    let mut story = (false, false, false);
    let mut format_cflow = "dot".to_string();
    let mut cflow_file = None;
    for ((param, pos_p), values) in result {
        match param.as_str() {
            "displayCompression" => {
                let (mut a, mut b, mut c) = story;
                for (v, pos) in values {
                    match v.as_str() {
                        "strong" => c = true,
                        "weak" => b = true,
                        "none" => a = true,
                        e => return Err(malformed(format!("Unknown value {e} for compression mode"), pos)),
                    }
                }
                story = (a, b, c);
            }
            "cflowFileName" => cflow_file = Some(get_value(pos_p, param, values)?.0.clone()),
            "seed" => {
                let (s, p) = get_value(pos_p, param, values)?;
                conf.seed = Some(to_int(s, p)?);
            }
            "T0" => {
                let (s, p) = get_value(pos_p, param, values)?;
                conf.initial = Some(to_float(s, p)?);
            }
            "plotPeriod" => match values.as_slice() {
                [(s, p)] => conf.plot_period = Some(Period::DT(to_float(s, p)?)),
                [(s, sp), (u, up)] => {
                    if matches!(u.as_str(), "e" | "event" | "events" | "Event" | "Events") {
                        conf.plot_period = Some(Period::DE(to_int(s, sp)?));
                    } else if matches!(u.as_str(), "t.u." | "time units" | "Time units" | "time unit" | "Time unit") {
                        conf.plot_period = Some(Period::DT(to_float(s, sp)?));
                    } else {
                        return Err(malformed(format!("Incorrect unit {u}"), up));
                    }
                }
                _ => return Err(malformed(format!("Wrong number of arguments for parameter {param}"), pos_p)),
            },
            "outputFileName" => conf.output_file_name = Some(get_value(pos_p, param, values)?.0.clone()),
            "traceFileName" => conf.trace_file_name = Some(get_value(pos_p, param, values)?.0.clone()),
            "deltaActivitiesFileName" => {
                conf.delta_activities_file_name = Some(get_value(pos_p, param, values)?.0.clone())
            }
            "progressBarSize" => {
                let (v, p) = get_value(pos_p, param, values)?;
                conf.progress_size = to_int(v, p)?;
            }
            "progressBarSymbol" => {
                // `String.unsafe_get v 0`: the terminating NUL of an empty string
                let (v, _) = get_value(pos_p, param, values)?;
                conf.progress_char = ocaml_compat::ostr::to_bytes(v).first().copied().unwrap_or(0);
            }
            "dumpIfDeadlocked" => {
                let (v, pos_v) = get_value(pos_p, param, values)?;
                conf.dump_if_deadlocked = match v.as_str() {
                    "true" | "yes" => true,
                    "false" | "no" => false,
                    e => return Err(malformed(format!("Value {e} should be either \"yes\" or \"no\""), pos_v)),
                };
            }
            "maxConsecutiveClash" => {
                let (v, p) = get_value(pos_p, param, values)?;
                conf.max_consecutive_clash = to_int(v, p)?;
            }
            "dotCflows" => format_cflow = get_value(pos_p, param, values)?.0.clone(),
            e => return Err(malformed(format!("Unknown parameter {e}"), pos_p)),
        }
    }
    Ok((conf, story, format_cflow, cflow_file))
}

/// `Configuration.print f conf`
pub fn print(f: &mut ocaml_compat::format::Formatter, conf: &Configuration) {
    use ocaml_compat::printf::format_g;
    f.open_box_gen(0, ocaml_compat::format::BoxType::VBox);
    if let Some(s) = conf.seed {
        f.print_string(format!("%def: \"seed\" \"{s}\""));
        f.print_cut();
    }
    f.print_string(format!("%def: \"dumpIfDeadlocked\" \"{}\"", conf.dump_if_deadlocked));
    f.print_cut();
    f.print_string(format!("%def: \"maxConsecutiveClash\" \"{}\"", conf.max_consecutive_clash));
    f.print_cut();
    f.print_string(format!("%def: \"progressBarSize\" \"{}\"", conf.progress_size));
    f.print_cut();
    f.print_string("%def: \"progressBarSymbol\" \"");
    f.print_char(conf.progress_char);
    f.print_string("\"");
    f.print_cut();
    if let Some(t) = conf.initial {
        f.print_string(format!("%def: \"T0\" \"{}\"", format_g(t, 6, false)));
        f.print_cut();
    }
    match conf.plot_period {
        None => {}
        Some(Period::DE(i)) => {
            f.print_string(format!("%def: \"plotPeriod\" \"{i}\" \"events\""));
            f.print_cut();
        }
        Some(Period::DT(t)) => {
            f.print_string(format!("%def: \"plotPeriod\" \"{}\" \"t.u.\"", format_g(t, 6, false)));
            f.print_cut();
        }
    }
    for (k, v) in [
        ("outputFileName", &conf.output_file_name),
        ("traceFileName", &conf.trace_file_name),
        ("deltaActivitiesFileName", &conf.delta_activities_file_name),
    ] {
        if let Some(v) = v {
            f.print_string(format!("%def: \"{k}\" \""));
            f.print_string(v);
            f.print_string("\"");
            f.print_cut();
        }
    }
    f.close_box();
}
