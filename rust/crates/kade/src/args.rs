//! KaDE's command line: `Run_cli_args.options_gui` / `default_gui` /
//! `copy_from_gui` (core/cli/run_cli_args.ml), `Common_args.options_gui`
//! (core/cli/common_args.ml) and `Ode_args` (core/parameters/ode_args.ml).

use crate::superarg::{self, Category, Level, Opt, Spec};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn b(v: bool) -> Rc<Cell<bool>> {
    Rc::new(Cell::new(v))
}
fn s(v: &str) -> Rc<RefCell<String>> {
    Rc::new(RefCell::new(v.to_string()))
}
fn so(v: Option<&str>) -> Rc<RefCell<Option<String>>> {
    Rc::new(RefCell::new(v.map(str::to_string)))
}

// Common_args categories
pub const DATA_SET: Category = ("Data set", 0, None);
pub const OUTPUT: Category = ("Output", 1, None);
pub const SEMANTICS: Category = ("Semantics", 2, None);
pub const INTEGRATION_SETTINGS: Category = ("Integration settings", 3, None);
pub const MODEL_REDUCTION: Category = ("Model reduction", 4, None);
pub const STATIC_ANALYSIS: Category = ("Static analysis", 5, Some(Level::Expert));
pub const DEBUG_MODE: Category = ("Debug mode", 6, Some(Level::Expert));

/// `Run_cli_args.t_gui` (`default_gui`)
pub struct RunCliGui {
    pub input_kappa_file_names: Rc<RefCell<Vec<String>>>,
    pub min_value: Rc<Cell<Option<f64>>>,
    pub max_value: Rc<Cell<Option<f64>>>,
    pub plot_period: Rc<Cell<Option<f64>>>,
    pub output_data_file: Rc<RefCell<Option<String>>>,
    pub output_directory: Rc<RefCell<String>>,
    pub syntax_version: Rc<RefCell<String>>,
    pub batchmode: Rc<RefCell<String>>,
}

impl RunCliGui {
    pub fn default_gui() -> Self {
        RunCliGui {
            input_kappa_file_names: Rc::new(RefCell::new(Vec::new())),
            min_value: Rc::new(Cell::new(Some(0.))),
            max_value: Rc::new(Cell::new(Some(1.))),
            plot_period: Rc::new(Cell::new(Some(0.01))),
            output_data_file: so(Some("data.csv")),
            output_directory: s("."),
            syntax_version: s("4"),
            batchmode: s("interactive"),
        }
    }
}

/// `Run_cli_args.t` (the fields KaDE reads)
#[derive(Debug, Clone)]
pub struct RunCli {
    pub input_kappa_file_names: Vec<String>,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    pub plot_period: Option<f64>,
    pub output_data_file: Option<String>,
    pub output_directory: String,
    pub batchmode: bool,
    pub interactive: bool,
    pub syntax_v3: bool,
}

/// `Run_cli_args.get_from_gui`
pub fn run_cli_from_gui(g: &RunCliGui) -> RunCli {
    let sv = g.syntax_version.borrow().clone();
    let bm = g.batchmode.borrow().to_ascii_lowercase();
    RunCli {
        input_kappa_file_names: g.input_kappa_file_names.borrow().clone(),
        min_value: g.min_value.get(),
        max_value: g.max_value.get(),
        plot_period: g.plot_period.get(),
        output_data_file: g.output_data_file.borrow().clone(),
        output_directory: g.output_directory.borrow().clone(),
        syntax_v3: matches!(sv.as_str(), "3" | "v3" | "V3"),
        batchmode: bm == "batch",
        interactive: bm == "interactive",
    }
}

/// `Common_args.t_gui`
pub struct CommonGui {
    pub backtrace: Rc<Cell<bool>>,
    pub debug: Rc<Cell<bool>>,
    pub version: Rc<Cell<bool>>,
    pub gluttony: Rc<Cell<bool>>,
}

/// `Ode_args.t`
pub struct OdeArgs {
    pub backend: Rc<RefCell<String>>,
    pub rule_rate_convention: Rc<RefCell<String>>,
    pub reaction_rate_convention: Rc<RefCell<String>>,
    pub count: Rc<RefCell<String>>,
    pub internal_meaning: Rc<RefCell<String>>,
    pub show_reactions: Rc<Cell<bool>>,
    pub compute_jacobian: Rc<Cell<bool>>,
    pub octave_output: Rc<RefCell<Option<String>>>,
    pub matlab_output: Rc<RefCell<Option<String>>>,
    pub maple_output: Rc<RefCell<Option<String>>>,
    pub mathematica_output: Rc<RefCell<Option<String>>>,
    pub sbml_output: Rc<RefCell<Option<String>>>,
    pub dotnet_output: Rc<RefCell<Option<String>>>,
    pub with_symmetries: Rc<RefCell<String>>,
    pub show_symmetries: Rc<Cell<bool>>,
    pub views: Rc<Cell<bool>>,
    pub dbonds: Rc<Cell<bool>>,
    pub site_across: Rc<Cell<bool>>,
    pub nonnegative: Rc<Cell<bool>>,
    pub show_time_advance: Rc<Cell<bool>>,
    pub initial_step: Rc<Cell<f64>>,
    pub max_step: Rc<Cell<f64>>,
    pub relative_tolerance: Rc<Cell<f64>>,
    pub absolute_tolerance: Rc<Cell<f64>>,
    pub smash_reactions: Rc<Cell<bool>>,
    pub propagate_constants: Rc<Cell<bool>>,
    pub print_efficiency: Rc<Cell<bool>>,
    pub max_size_for_species: Rc<Cell<Option<i64>>>,
    pub csv_sep: Rc<RefCell<String>>,
}

impl OdeArgs {
    /// `Ode_args.default`
    pub fn default_args() -> Self {
        OdeArgs {
            backend: s("octave"),
            rule_rate_convention: s("Divide_by_nbr_of_autos_in_lhs"),
            reaction_rate_convention: s("Divide_by_nbr_of_autos_in_lhs"),
            count: s("Embeddings"),
            internal_meaning: s("Embeddings"),
            show_reactions: b(true),
            compute_jacobian: b(true),
            dotnet_output: so(Some("network.net")),
            octave_output: so(Some("ode.m")),
            matlab_output: so(Some("ode.m")),
            maple_output: so(Some("ode.mws")),
            mathematica_output: so(Some("ode.nb")),
            sbml_output: so(Some("network.xml")),
            with_symmetries: s("None"),
            show_symmetries: b(false),
            views: b(true),
            dbonds: b(true),
            site_across: b(true),
            nonnegative: b(false),
            show_time_advance: b(false),
            initial_step: Rc::new(Cell::new(0.00001)),
            max_step: Rc::new(Cell::new(0.02)),
            absolute_tolerance: Rc::new(Cell::new(0.001)),
            relative_tolerance: Rc::new(Cell::new(0.001)),
            smash_reactions: b(false),
            propagate_constants: b(false),
            print_efficiency: b(false),
            max_size_for_species: Rc::new(Cell::new(None)),
            csv_sep: s(" "),
        }
    }
}

fn o(key: &'static str, spec: Spec, msg: &'static str, cats: Vec<(Category, i64)>, level: Level) -> Opt {
    Opt { key, spec, msg, cats, level }
}

/// `Run_cli_args.options_gui t_gui`
pub fn run_cli_options_gui(g: &RunCliGui) -> Vec<Opt> {
    use Level::*;
    vec![
        o(
            "-i",
            Spec::StringList(g.input_kappa_file_names.clone()),
            "name of a kappa file to use as input (can be used multiple times for multiple input files)",
            vec![],
            Hidden,
        ),
        o(
            "-initial",
            Spec::FloatOpt(g.min_value.clone()),
            "Min time of simulation (arbitrary time unit)",
            vec![(DATA_SET, 0), (INTEGRATION_SETTINGS, 0)],
            Normal,
        ),
        o("-l", Spec::FloatOpt(g.max_value.clone()), "Limit of the simulation", vec![(DATA_SET, 1), (INTEGRATION_SETTINGS, 1)], Normal),
        o("-t", Spec::FloatOpt(g.max_value.clone()), "Deprecated option", vec![], Hidden),
        o(
            "-p",
            Spec::FloatOpt(g.plot_period.clone()),
            "plot period: time interval between points in plot (default: 1.0)",
            vec![(DATA_SET, 2), (INTEGRATION_SETTINGS, 2)],
            Normal,
        ),
        o(
            "-o",
            Spec::StringOpt(g.output_data_file.clone()),
            "file name for data output",
            vec![(DATA_SET, 3), (OUTPUT, 3), (INTEGRATION_SETTINGS, 3)],
            Hidden,
        ),
        o(
            "-d",
            Spec::String(g.output_directory.clone()),
            "Specifies directory name where output file(s) should be stored",
            vec![
                (DATA_SET, 100),
                (OUTPUT, 100),
                (SEMANTICS, 100),
                (INTEGRATION_SETTINGS, 100),
                (MODEL_REDUCTION, 100),
                (STATIC_ANALYSIS, 100),
                (DEBUG_MODE, 100),
            ],
            Normal,
        ),
        o(
            "-mode",
            Spec::Choice(vec![("batch", "batch mode"), ("interactive", "interactive mode")], vec![], g.batchmode.clone()),
            "either \"batch\" to never ask anything to the user or \"interactive\" to ask something before doing anything",
            vec![(OUTPUT, 7), (DEBUG_MODE, 7)],
            Expert,
        ),
        o(
            "-syntax",
            Spec::Choice(
                vec![("3", "old"), ("v3", "old"), ("V3", "old"), ("4", "new"), ("v4", "new"), ("V4", "new")],
                vec![],
                g.syntax_version.clone(),
            ),
            "Use explicit notation for free site",
            vec![(SEMANTICS, 8)],
            Normal,
        ),
        o(
            "--output-plot",
            Spec::StringOpt(g.output_data_file.clone()),
            "file name for data output",
            vec![(OUTPUT, 1), (SEMANTICS, 1), (INTEGRATION_SETTINGS, 1)],
            Normal,
        ),
        o(
            "--data-file",
            Spec::StringOpt(g.output_data_file.clone()),
            "file name for data output",
            vec![(OUTPUT, 1), (SEMANTICS, 2), (INTEGRATION_SETTINGS, 3)],
            Hidden,
        ),
    ]
}

/// `Common_args.options_gui t_gui`
pub fn common_options_gui(g: &CommonGui) -> Vec<Opt> {
    use Level::*;
    vec![
        o("--version", Spec::Bool(g.version.clone()), "display version number", vec![], Hidden),
        o("--debug", Spec::Bool(g.debug.clone()), "Enable debug mode", vec![(DEBUG_MODE, 1)], Expert),
        o("--backtrace", Spec::Bool(g.backtrace.clone()), "Backtracing exceptions", vec![(DEBUG_MODE, 2)], Expert),
        o(
            "--gluttony",
            Spec::Bool(g.gluttony.clone()),
            "Lower gc activity for a faster but memory intensive simulation",
            vec![(DEBUG_MODE, 3)],
            Expert,
        ),
    ]
}

/// `Ode_args.combine l1 l2`
fn combine(l1: &[Category], l2: &[i64]) -> Vec<(Category, i64)> {
    let mut out = Vec::new();
    for a1 in l1 {
        for a2 in l2 {
            out.insert(0, (*a1, *a2));
        }
    }
    out
}

const RATE_CHOICES: [&str; 7] =
    ["kasim", "KASIM", "Kasim", "DIVIDE_BY_NBR_OF_AUTOS_IN_LHS", "divide_by_nbr_of_autos_in_lhs", "biobhemist", "BIOCHEMIST"];

fn rate_choice(lhs_word: &'static str) -> Vec<(&'static str, &'static str)> {
    if lhs_word == "rules" {
        vec![
            ("KaSim", "do not divide by anything"),
            ("Divide_by_nbr_of_autos_in_lhs", "divide by the number of autos in the lhs of rules"),
            ("Biochemist", "divide by the number of autos in the lhs of rules that induce an auto also in the rhs"),
        ]
    } else {
        vec![
            ("KaSim", "do not divide by anything"),
            ("Divide_by_nbr_of_autos_in_lhs", "divide by the number of autos in the lhs of reactions"),
            ("Biochemist", "divide by the number of autos in the lhs of reactions that induce an auto also in the rhs"),
        ]
    }
}

/// `Ode_args.options t`
pub fn ode_options(t: &OdeArgs) -> Vec<Opt> {
    use Level::*;
    let count_choices = vec!["embeddings", "EMBEDDINGS", "occurrences", "OCCURRENCES"];
    vec![
        o(
            "--void",
            Spec::Void,
            "",
            combine(
                &[DATA_SET, OUTPUT, SEMANTICS, INTEGRATION_SETTINGS, MODEL_REDUCTION, STATIC_ANALYSIS, DEBUG_MODE],
                &[50, 51, 52],
            ),
            Normal,
        ),
        o(
            "--output",
            Spec::MultiExt(vec![
                ("--dotnet-output", ".net"),
                ("--maple-output", ".mws"),
                ("--mathematica-output", ".nb"),
                ("--matlab-output", ".m"),
                ("--octave-output", ".m"),
                ("--sbml-output", ".xml"),
            ]),
            "Prefix for file name output",
            vec![
                (DATA_SET, 101),
                (OUTPUT, 101),
                (SEMANTICS, 101),
                (INTEGRATION_SETTINGS, 101),
                (MODEL_REDUCTION, 101),
                (STATIC_ANALYSIS, 101),
                (DEBUG_MODE, 101),
            ],
            Normal,
        ),
        o(
            "--ode-backend",
            Spec::Choice(
                vec![
                    ("dotnet", "dotnet (BNGL) backend"),
                    ("maple", "maple backend (in progress)"),
                    ("mathematica", "mathematica backend (in progress)"),
                    ("matlab", "matlab backend"),
                    ("octave", "octave backend"),
                    ("sbml", "sbml backend"),
                ],
                vec![
                    "Dotnet",
                    "DOTNET",
                    "Octave",
                    "OCTAVE",
                    "Matlab",
                    "MATLAB",
                    "Mathematica",
                    "MATHEMATICA",
                    "Maple",
                    "MAPLE",
                    "Sbml",
                    "SBML",
                ],
                t.backend.clone(),
            ),
            "Select the backend format",
            vec![(OUTPUT, 1)],
            Normal,
        ),
        o("--dotnet-output", Spec::StringOpt(t.dotnet_output.clone()), "ODEs file for dotnet backend", vec![(OUTPUT, 2)], Hidden),
        o("--maple-output", Spec::StringOpt(t.maple_output.clone()), "ODEs file for maple backend", vec![(OUTPUT, 3)], Hidden),
        o(
            "--mathematica-output",
            Spec::StringOpt(t.mathematica_output.clone()),
            "ODEs file for mathematica backend",
            vec![(OUTPUT, 4)],
            Hidden,
        ),
        o("--matlab-output", Spec::StringOpt(t.matlab_output.clone()), "ODEs file for matlab backend", vec![(OUTPUT, 5)], Hidden),
        o("--octave-output", Spec::StringOpt(t.octave_output.clone()), "ODEs file for octave backend", vec![(OUTPUT, 6)], Hidden),
        o("--sbml-output", Spec::StringOpt(t.sbml_output.clone()), "ODEs file for sbml backend", vec![(OUTPUT, 7)], Hidden),
        o("--propagate-constants", Spec::Bool(t.propagate_constants.clone()), "propagate constants", vec![(OUTPUT, 8)], Hidden),
        o("--constant-propagation", Spec::Bool(t.propagate_constants.clone()), "propagate constants", vec![(OUTPUT, 9)], Normal),
        o("--csv-separator", Spec::String(t.csv_sep.clone()), "separator symbol in CSV files", vec![(OUTPUT, 10)], Normal),
        o(
            "--rate-convention",
            Spec::Choice(rate_choice("rules"), RATE_CHOICES.to_vec(), t.rule_rate_convention.clone()),
            "convention for dividing constant rates",
            vec![(SEMANTICS, 1)],
            Hidden,
        ),
        o(
            "--rule-rate-convention",
            Spec::Choice(rate_choice("rules"), RATE_CHOICES.to_vec(), t.rule_rate_convention.clone()),
            "convention for dividing constant rates (for rules)",
            vec![(SEMANTICS, 1)],
            Normal,
        ),
        o(
            "--reaction-rate-convention",
            Spec::Choice(rate_choice("reactions"), RATE_CHOICES.to_vec(), t.reaction_rate_convention.clone()),
            "convention for dividing constant rates (for reactions)",
            vec![(SEMANTICS, 2)],
            Normal,
        ),
        o(
            "--count",
            Spec::Choice(
                vec![
                    ("Embeddings", "count the number of embeddings of patterns into species"),
                    ("Occurrences", "count the number of occurrences of species"),
                ],
                count_choices.clone(),
                t.count.clone(),
            ),
            "tune whether we count in embeddings or in occurrences",
            vec![(SEMANTICS, 3)],
            Normal,
        ),
        o(
            "--internal-meaning",
            Spec::Choice(
                vec![
                    ("Embeddings", "Variables for Kappa species denote numbers of embeddings"),
                    ("Occurrences", "Variables for Kappa species denote numbers of occurrences"),
                ],
                count_choices,
                t.internal_meaning.clone(),
            ),
            "tune the meaning of variable for Kappa species (whether it is the number of embeddings or the number of occurrences)",
            vec![(SEMANTICS, 4)],
            Hidden,
        ),
        o(
            "--truncate",
            Spec::IntOpt(t.max_size_for_species.clone()),
            "truncate the network by discarding species with size greater than the argument",
            vec![(SEMANTICS, 4)],
            Normal,
        ),
        o(
            "--max-size-for-species",
            Spec::IntOpt(t.max_size_for_species.clone()),
            "truncate the network by discarding species with size greater than the argument",
            vec![(SEMANTICS, 5)],
            Hidden,
        ),
        o(
            "--show-reactions",
            Spec::Bool(t.show_reactions.clone()),
            "Annotate ODEs by the corresponding chemical reactions",
            vec![(OUTPUT, 10)],
            Normal,
        ),
        o(
            "--smash-reactions",
            Spec::Bool(t.smash_reactions.clone()),
            "Gather identical reactions in the ODEs",
            vec![(OUTPUT, 11), (INTEGRATION_SETTINGS, 1)],
            Normal,
        ),
        o(
            "--compute-jacobian",
            Spec::Bool(t.compute_jacobian.clone()),
            "Enable/disable the computation of the Jacobian of the ODEs \n\t (not available yet)",
            vec![(INTEGRATION_SETTINGS, 2)],
            Normal,
        ),
        o(
            "--with-symmetries",
            Spec::Choice(
                vec![
                    ("None", "no symmetries reduction"),
                    ("Backward", "use the symmetries satisfied by the rules and the algebraic expressions"),
                    ("Forward", "use the symmetries satisfied by the rules and the initial state"),
                ],
                vec!["none", "NONE", "BACKWARD", "backward", "forward", "FORWARD", "true", "TRUE", "True", "false", "FALSE", "False"],
                t.with_symmetries.clone(),
            ),
            "Tune which kind of bisimulation is used to reduce the set of species",
            vec![(SEMANTICS, 5), (MODEL_REDUCTION, 1)],
            Normal,
        ),
        o(
            "--show-symmetries",
            Spec::Bool(t.show_symmetries.clone()),
            "Display the equivalence relations over the sites",
            vec![(MODEL_REDUCTION, 2)],
            Normal,
        ),
        o(
            "--views-domain",
            Spec::Bool(t.views.clone()),
            "Enable/disable views analysis when detecting symmetric sites",
            vec![(STATIC_ANALYSIS, 1)],
            Expert,
        ),
        o(
            "--double-bonds-domain",
            Spec::Bool(t.dbonds.clone()),
            "Enable/disable double bonds analysis when detecting symmetric sites",
            vec![(STATIC_ANALYSIS, 2)],
            Expert,
        ),
        o(
            "--site-across-bonds-domain",
            Spec::Bool(t.site_across.clone()),
            "Enable/disable the analysis of the relation amond the states of sites in connected agents",
            vec![(STATIC_ANALYSIS, 3)],
            Expert,
        ),
        o(
            "--nonnegative",
            Spec::Bool(t.nonnegative.clone()),
            "Enable/disable the correction of negative concentrations in stiff ODE systems",
            vec![(INTEGRATION_SETTINGS, 3)],
            Normal,
        ),
        o(
            "--show-time-advance",
            Spec::Bool(t.show_time_advance.clone()),
            "Display time advance during numerical integration",
            vec![(DEBUG_MODE, 1)],
            Expert,
        ),
        o("--initial-step", Spec::Float(t.initial_step.clone()), "Initial integration step", vec![(INTEGRATION_SETTINGS, 4)], Normal),
        o("--max-step", Spec::Float(t.max_step.clone()), "Maximum integration step", vec![(INTEGRATION_SETTINGS, 5)], Normal),
        o(
            "--relative-tolerance",
            Spec::Float(t.relative_tolerance.clone()),
            "tolerance to relative rounding errors",
            vec![(INTEGRATION_SETTINGS, 6)],
            Normal,
        ),
        o(
            "--absolute-tolerance",
            Spec::Float(t.absolute_tolerance.clone()),
            "tolerance to absolute rounding errors",
            vec![(INTEGRATION_SETTINGS, 7)],
            Normal,
        ),
        o(
            "--print-efficiency",
            Spec::Bool(t.print_efficiency.clone()),
            "prompt CPU time and various datas",
            vec![(DEBUG_MODE, 2)],
            Expert,
        ),
    ]
}

/// The option table of KaDE.main: `List.rev (Run_cli_args.options_gui
/// cli_args_gui @ Ode_args.options ode_args @ Common_args.options_gui
/// common_args_gui)`
pub fn kade_options(run: &RunCliGui, ode: &OdeArgs, common: &CommonGui) -> Vec<Opt> {
    let mut l = run_cli_options_gui(run);
    l.extend(ode_options(ode));
    l.extend(common_options_gui(common));
    l.reverse();
    l
}

/// `Ode_args.get_option options`: the file names (OCaml list order)
pub fn get_option(title: &str, options: &[Opt], args: &[String]) -> Result<Result<Vec<String>, ()>, superarg::BadOption> {
    match superarg::parse(title, options, args)? {
        None => Ok(Ok(Vec::new())),
        Some(superarg::Outcome::Files(f)) => Ok(Ok(f)),
        Some(superarg::Outcome::Exit0) => Ok(Err(())),
    }
}
