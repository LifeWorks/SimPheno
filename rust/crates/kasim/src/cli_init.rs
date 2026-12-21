//! Port of `Cli_init` (core/cli/cli_init.ml): from the command line to a
//! compiled model, its initial states and the `Counter`.

use crate::args::{Args, Unit};
use crate::blob::Package;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_grammar::ast::SyntaxVersion;
use kappa_grammar::configuration::{self, Configuration, Period};
use kappa_grammar::ast::ParsingCompil;
use kappa_grammar::driver::{self, ParseOutcome, Syntax};
use kappa_grammar::eval::{self, Init};
use kappa_grammar::lkappa_compiler;
use kappa_sim::counter::Counter;
use kappa_terms::alg_expr::AlgExpr;
use kappa_terms::contact_map::ContactMap;
use kappa_terms::model::Model;
use kappa_terms::primitives::PAlgExpr;
use ocaml_compat::format::Formatter;
use std::rc::Rc;

/// Where an error came from, for the message and the exit code (the
/// handlers of `core/main/KaSim.ml`).
#[derive(Debug)]
pub enum Failure {
    /// an OCaml exception reaching KaSim's toplevel handler
    Kappa(KappaError),
    /// syntax errors: the lexer driver prints the first one and exits 3
    Syntax(Vec<(Vec<u8>, Loc)>),
    /// OCaml would never terminate (UB-3)
    Diverges,
    /// another exception (its `Printexc.to_string`), exit 3
    Exn(String),
    /// `exit code` after printing this to stderr (and that to stdout)
    Exit(i32, String, String),
    /// `Sys.Break` (`SIGINT`)
    Break,
}

impl From<KappaError> for Failure {
    fn from(e: KappaError) -> Self {
        Failure::Kappa(e)
    }
}

impl From<crate::kappa_files::FileError> for Failure {
    fn from(e: crate::kappa_files::FileError) -> Self {
        match e {
            crate::kappa_files::FileError::Sys(m) => Failure::Exn(format!("Sys_error({})", ocaml_string(&m))),
            crate::kappa_files::FileError::Unix(m) => Failure::Exit(2, m, String::new()),
            crate::kappa_files::FileError::Exn(m) => Failure::Exn(m),
        }
    }
}

/// OCaml `%S` (`String.escaped` between quotes)
pub fn ocaml_string(s: &str) -> String {
    let mut o = String::from("\"");
    for &b in ocaml_compat::ostr::to_bytes(s).iter() {
        match b {
            b'"' => o.push_str("\\\""),
            b'\\' => o.push_str("\\\\"),
            b'\n' => o.push_str("\\n"),
            b'\t' => o.push_str("\\t"),
            b'\r' => o.push_str("\\r"),
            8 => o.push_str("\\b"),
            b' '..=b'~' => o.push(b as char),
            _ => o.push_str(&format!("\\{b:03}")),
        }
    }
    o.push('"');
    o
}

/// `Cli_init.compilation_result` (+ the counter)
pub struct Compiled {
    pub conf: Configuration,
    pub story_compression: Option<(bool, bool, bool)>,
    pub format_cflow: String,
    pub cflow_file: Option<String>,
    pub env: Model,
    pub contact_map: ContactMap,
    pub updated_alg_vars: Vec<usize>,
    pub init_l: Vec<Init>,
    pub counter: Counter,
    /// what `-make-sim` stores
    pub package: Package,
}


fn sv(s: Syntax) -> SyntaxVersion {
    if s == Syntax::V3 {
        SyntaxVersion::V3
    } else {
        SyntaxVersion::V4
    }
}

pub fn parse_failure(o: ParseOutcome) -> Failure {
    match o {
        ParseOutcome::Errors(l) => Failure::Syntax(l),
        ParseOutcome::InternalError(m, l) => Failure::Kappa(KappaError::InternalError(m, l)),
        ParseOutcome::Escaped(s) if s.starts_with("Sys_error") => Failure::Exn(s),
        ParseOutcome::Escaped(s) if s == "Parse_error" => Failure::Exn("Stdlib.Parsing.Parse_error".into()),
        ParseOutcome::Escaped(s) => Failure::Kappa(KappaError::Failure(s)),
        ParseOutcome::Diverges => Failure::Diverges,
        ParseOutcome::Ok(_) => Failure::Exn("unexpected parse outcome".into()),
    }
}

/// `open_in f` + read everything (`Err`: the `Sys_error` text)
fn read_file(f: &str) -> Result<Vec<u8>, String> {
    std::fs::read(ocaml_compat::ostr::path(f)).map_err(|e| format!("Sys_error({})", ocaml_string(&crate::kappa_files::sys_error(f, &e))))
}

/// `Format.printf "%s@." s` on the std formatter
pub fn log(s: &str) {
    ocaml_compat::stdio::with_out(|f| {
        f.print_string(s);
        f.print_newline();
    });
}

/// Where the model text comes from.
enum Sources<'a> {
    /// the files on disk, with logging (a fresh compilation)
    Disk,
    /// a simulation package, silently (`-load-sim`)
    Package(&'a Package),
}

/// Parse `files` (`get_ast_from_list_of_files`), recording their contents.
fn parse(syntax: Syntax, files: &[String], src: &Sources<'_>, read: &mut Vec<(String, Vec<u8>)>) -> Result<ParsingCompil, Failure> {
    match src {
        Sources::Disk => driver::parse_files_logged(
            syntax,
            files,
            |f| {
                let c = read_file(f)?;
                read.push((f.to_string(), c.clone()));
                Ok(c)
            },
            &mut |l| log(l),
        )
        .map_err(parse_failure),
        Sources::Package(p) => {
            let srcs: Vec<(String, Vec<u8>)> = files
                .iter()
                .map(|f| {
                    let c = p
                        .files
                        .iter()
                        .chain(p.mixture.iter())
                        .find(|(n, _)| n == f)
                        .map(|(_, c)| c.clone())
                        .unwrap_or_default();
                    (f.clone(), c)
                })
                .collect();
            driver::parse_sources_compil(syntax, &srcs).map_err(parse_failure)
        }
    }
}

/// The warning callback of the compiler (`Outputs.go (Data.Warning (Some
/// pos, msg))`): the rendered warnings, in order.
pub type Warnings = Vec<Vec<u8>>;

/// The compilation of a package: `preprocess_ast` +
/// `get_pack_from_preprocessed_ast` (the pack's `compilation_result`).
struct Pack {
    conf: Configuration,
    story_compression: Option<(bool, bool, bool)>,
    format_cflow: String,
    cflow_file: Option<String>,
    env: Model,
    contact_map: ContactMap,
    counters_info: Rc<kappa_sitegraph::counters_info::CountersInfo>,
    updated_alg_vars: Vec<usize>,
    init_l: Vec<Init>,
    overwrite_t0: Option<f64>,
}

fn compile_package(p: &Package, src: Sources<'_>, compile_mode_on: bool, warnings: &mut Warnings) -> Result<(Pack, Package), Failure> {
    let quiet = matches!(src, Sources::Package(_));
    let say = |s: &str| {
        if !quiet {
            log(s)
        }
    };
    let mut read = Vec::new();
    let files: Vec<String> = p.files.iter().map(|(n, _)| n.clone()).collect();
    let ast = parse(p.syntax, &files, &src, &mut read)?;
    say("+ simulation parameters");
    let (conf, story, format_cflow, cflow_file) = configuration::parse(&ast.configurations)?;
    say("+ Sanity checks");
    let mut warning = |pos: &Loc, pr: &mut dyn FnMut(&mut Formatter)| {
        if !quiet {
            warnings.push(kappa_sim::data::render_warning(Some(pos), pr));
        }
    };
    let mut d = lkappa_compiler::compil_of_ast(&mut warning, p.debug_mode, sv(p.syntax), &p.var_overwrite, ast)?;
    let mut mixture_read = Vec::new();
    let (overwrite_init, overwrite_t0) = match &p.mixture {
        None => (None, None),
        Some((m, _)) => {
            let compil = parse(p.syntax, std::slice::from_ref(m), &src, &mut mixture_read)?;
            let (conf2, _, _, _) = configuration::parse(&compil.configurations)?;
            let inits = lkappa_compiler::init_of_ast(
                &mut warning,
                sv(p.syntax),
                &d.agents_sig,
                &d.counters_info,
                &mut d.contact_map,
                d.token_names.finder(),
                &d.alg_vars_finder,
                &compil.init,
                &compil.guard_param_values,
            )?;
            (Some(inits), conf2.initial)
        }
    };
    say("+ Compiling...");
    let mut logf = |s: &str| say(s);
    let counters_info = Rc::new(d.counters_info.clone());
    let (env, has_tracking, init_l) = eval::compile(
        &mut warning,
        &mut logf,
        p.sharing,
        p.debug_mode,
        compile_mode_on,
        overwrite_init.as_deref(),
        overwrite_t0,
        p.rescale,
        Rc::new(d.agents_sig.clone()),
        counters_info.clone(),
        &d.token_names,
        &d.contact_map,
        &d.result,
    )?;
    let (n, w, s) = story;
    let package = match src {
        Sources::Package(p) => p.clone(),
        Sources::Disk => Package { files: read, mixture: mixture_read.pop(), ..p.clone() },
    };
    Ok((
        Pack {
            conf,
            story_compression: if has_tracking && (n || w || s) { Some(story) } else { None },
            format_cflow,
            cflow_file,
            env,
            contact_map: d.contact_map,
            counters_info,
            updated_alg_vars: d.updated_alg_vars,
            init_l,
            overwrite_t0,
        },
        package,
    ))
}

/// `Cli_init.get_compilation ~warning ~debug_mode ~compile_mode_on
/// ~kasim_args cli_args`
pub fn get_compilation(a: &Args, warnings: &mut Warnings) -> Result<Compiled, Failure> {
    let (pack, alg_overwrite, overwrite_t0, package) = if a.marshalized_in_file.is_empty() {
        let spec = Package {
            syntax: a.syntax,
            sharing: a.sharing,
            rescale: a.rescale,
            debug_mode: a.debug,
            var_overwrite: a.alg_var_overwrite.clone(),
            files: a.input_files.iter().map(|f| (f.clone(), Vec::new())).collect(),
            mixture: a.initial_mix.as_ref().map(|m| (m.clone(), Vec::new())),
        };
        let (pack, package) = compile_package(&spec, Sources::Disk, a.compile_mode, warnings)?;
        let t0 = pack.overwrite_t0;
        (pack, Vec::new(), t0, package)
    } else {
        let f = &a.marshalized_in_file;
        let bad = |e: String| {
            Failure::Exit(
                1,
                format!("Exception raised when opening marshalized file: {e}"),
                "Simulation package seems to have been created with a different version of KaSim, aborting...".into(),
            )
        };
        let bytes = std::fs::read(ocaml_compat::ostr::path(f)).map_err(|e| bad(format!("Sys_error({})", ocaml_string(&crate::kappa_files::sys_error(f, &e)))))?;
        if !a.input_files.is_empty() {
            warnings.push(kappa_sim::data::render_warning(Some(&Loc::dummy()), &mut |f| {
                f.print_string("Simulation package loaded, all kappa files are ignored")
            }));
        }
        log(&format!("+ Loading simulation package {f}..."));
        let package = Package::decode(&bytes).map_err(|e| bad(format!("Failure({})", ocaml_string(&e))))?;
        // the package was compiled when it was made: its messages are not
        // repeated
        let (mut pack, _) = compile_package(&package, Sources::Package(&package), false, &mut Vec::new())?;
        let alg_overwrite: Vec<(usize, PAlgExpr)> = a
            .alg_var_overwrite
            .iter()
            .map(|(s, v)| Ok((pack.env.algs.elt_id("variable", s, &Loc::dummy())?, AlgExpr::Const(*v))))
            .collect::<KResult<_>>()?;
        let overwrite_t0 = match &a.initial_mix {
            None => None,
            Some(file) => {
                let compil = parse(a.syntax, std::slice::from_ref(file), &Sources::Disk, &mut Vec::new())?;
                let (conf2, _, _, _) = configuration::parse(&compil.configurations)?;
                let mut warning = |pos: &Loc, pr: &mut dyn FnMut(&mut Formatter)| {
                    warnings.push(kappa_sim::data::render_warning(Some(pos), pr));
                };
                let raw_inits = lkappa_compiler::init_of_ast(
                    &mut warning,
                    sv(a.syntax),
                    pack.env.signatures(),
                    &pack.counters_info,
                    &mut pack.contact_map,
                    pack.env.tokens.finder(),
                    pack.env.algs.finder(),
                    &compil.init,
                    &compil.guard_param_values,
                )?;
                pack.init_l = eval::compile_inits(a.debug, &mut warning, a.rescale, &pack.contact_map, &pack.env, &raw_inits)?;
                conf2.initial
            }
        };
        (pack, alg_overwrite, overwrite_t0, package)
    };
    // get_compilation_from_pack
    let init_t_from_files = overwrite_t0.or(pack.conf.initial).unwrap_or(0.);
    let nb_rules = pack.env.nb_rules();
    let counter = match a.unit {
        Unit::Time => Counter::create(
            Some(a.min_value.unwrap_or(init_t_from_files)),
            None,
            a.max_value,
            None,
            match a.plot_period {
                Some(p) => Period::DT(p),
                None => pack.conf.plot_period.unwrap_or(Period::DT(1.)),
            },
            nb_rules,
        ),
        Unit::Event => Counter::create(
            Some(init_t_from_files),
            Some(ocaml_compat::int63::int_of_float(a.min_value.unwrap_or(0.))),
            None,
            a.max_value.map(ocaml_compat::int63::int_of_float),
            match a.plot_period {
                Some(p) => Period::DE(ocaml_compat::int63::int_of_float(p.ceil())),
                None => pack.conf.plot_period.unwrap_or(Period::DE(1)),
            },
            nb_rules,
        ),
    };
    let env = if a.batchmode && a.marshalize_out_file.is_none() {
        let mut warning = |pos: &Loc, pr: &mut dyn FnMut(&mut Formatter)| {
            warnings.push(kappa_sim::data::render_warning(Some(pos), pr));
        };
        pack.env.propagate_constant(
            &mut warning,
            counter.max_time(),
            counter.max_events(),
            &pack.updated_alg_vars,
            &alg_overwrite,
        )?
    } else {
        pack.env.overwrite_vars(&alg_overwrite)?
    };
    Ok(Compiled {
        conf: pack.conf,
        story_compression: pack.story_compression,
        format_cflow: pack.format_cflow,
        cflow_file: pack.cflow_file,
        env,
        contact_map: pack.contact_map,
        updated_alg_vars: pack.updated_alg_vars,
        init_l: pack.init_l,
        counter,
        package,
    })
}
