//! The `Cli_init` entry points KaDE uses (core/cli/cli_init.ml):
//! `get_ast_from_cli_args`, `preprocess_ast` and
//! `get_compilation_from_preprocessed_ast` (with `Kasim_args.default`),
//! split as `Symmetry_interface` calls them (KaDE compiles the same
//! preprocessed AST twice with `--with-symmetries Backward`).

use crate::args::RunCli;
use kappa_ds::loc::Loc;
use kappa_grammar::ast::{ParsingCompil, SyntaxVersion};
use kappa_grammar::compiled::AstCompiledData;
use kappa_grammar::configuration::{self, Configuration, Period};
use kappa_grammar::driver::{self, Syntax};
use kappa_grammar::eval::{self, Init};
use kappa_grammar::lkappa_compiler;
use kappa_sim::counter::Counter;
use kappa_terms::contact_map::ContactMap;
use kappa_terms::model::Model;
use kasim::cli_init::{log, ocaml_string, Failure};
use ocaml_compat::format::Formatter;
use std::rc::Rc;

/// `Cli_init.preprocessed_ast` (the fields KaDE uses)
pub struct Preprocessed {
    pub conf: Configuration,
    pub ast_compiled_data: AstCompiledData,
}

/// `Cli_init.compilation_result` (the fields KaDE uses)
pub struct Compilation {
    pub env: Model,
    pub contact_map: ContactMap,
    pub init_l: Vec<Init>,
}

fn syntax(cli: &RunCli) -> Syntax {
    if cli.syntax_v3 {
        Syntax::V3
    } else {
        Syntax::V4
    }
}

fn syntax_version(cli: &RunCli) -> SyntaxVersion {
    if cli.syntax_v3 {
        SyntaxVersion::V3
    } else {
        SyntaxVersion::V4
    }
}

/// `Data.print_warning ~pos Format.err_formatter msg`, at once
pub fn print_warning(pos: &Loc, msg: &mut dyn FnMut(&mut Formatter)) {
    let b = kappa_sim::data::render_warning(Some(pos), msg);
    ocaml_compat::stdio::with_err(|f| {
        f.print_string(b.as_slice());
        f.print_flush();
    });
}

/// `Cli_init.get_ast_from_cli_args cli_args`. An unreadable file is the
/// `Sys_error` of `open_in`, which KaDE's handler prints (`eprintf
/// "%s@."`, exit 2).
pub fn get_ast(cli: &RunCli) -> Result<ParsingCompil, Failure> {
    let sys = std::cell::RefCell::new(None);
    let r = driver::parse_files_logged(
        syntax(cli),
        &cli.input_kappa_file_names,
        |f| {
            std::fs::read(ocaml_compat::ostr::path(f)).map_err(|e| {
                let m = kasim::kappa_files::sys_error(f, &e);
                *sys.borrow_mut() = Some(m.clone());
                format!("Sys_error({})", ocaml_string(&m))
            })
        },
        &mut |l| log(l),
    );
    match r {
        Ok(a) => Ok(a),
        Err(e) => match sys.into_inner() {
            Some(m) => Err(Failure::Exit(2, format!("{m}\n"), String::new())),
            None => Err(kasim::cli_init::parse_failure(e)),
        },
    }
}

/// `Cli_init.preprocess_ast ~warning ~debug_mode:false cli_args ast`
pub fn preprocess(cli: &RunCli, ast: ParsingCompil) -> Result<Preprocessed, Failure> {
    log("+ simulation parameters");
    let (conf, _, _, _) = configuration::parse(&ast.configurations)?;
    log("+ Sanity checks");
    let mut warning = |pos: &Loc, pr: &mut dyn FnMut(&mut Formatter)| print_warning(pos, pr);
    let d = lkappa_compiler::compil_of_ast(&mut warning, false, syntax_version(cli), &[], ast)?;
    Ok(Preprocessed { conf, ast_compiled_data: d })
}

/// `Cli_init.get_compilation_from_preprocessed_ast ~warning cli_args
/// preprocessed_ast` (`debug_mode` is `!Parameter.debug_modeOn`). The
/// warnings of `Eval.compile` go to `Outputs`' warning buffer, which KaDE
/// never flushes: they are not printed.
pub fn compile(cli: &RunCli, debug_mode: bool, p: &Preprocessed) -> Result<Compilation, Failure> {
    log("+ Compiling...");
    let d = &p.ast_compiled_data;
    let mut lost = |_: &Loc, _: &mut dyn FnMut(&mut Formatter)| {};
    let mut logf = |s: &str| log(s);
    let (env, _has_tracking, init_l) = eval::compile(
        &mut lost,
        &mut logf,
        kappa_terms::pattern::SharingLevel::CompatiblePatterns,
        debug_mode,
        false,
        None,
        None,
        None,
        Rc::new(d.agents_sig.clone()),
        Rc::new(d.counters_info.clone()),
        &d.token_names,
        &d.contact_map,
        &d.result,
    )?;
    // get_compilation_from_pack (unit Time)
    let init_t_from_files = p.conf.initial.unwrap_or(0.);
    let counter = Counter::create(
        Some(cli.min_value.unwrap_or(init_t_from_files)),
        None,
        cli.max_value,
        None,
        match cli.plot_period {
            Some(a) => Period::DT(a),
            None => p.conf.plot_period.unwrap_or(Period::DT(1.)),
        },
        env.nb_rules(),
    );
    let env = if cli.batchmode {
        let mut warning = |pos: &Loc, pr: &mut dyn FnMut(&mut Formatter)| print_warning(pos, pr);
        env.propagate_constant(&mut warning, counter.max_time(), counter.max_events(), &d.updated_alg_vars, &[])?
    } else {
        env.overwrite_vars(&[])?
    };
    Ok(Compilation { env, contact_map: d.contact_map.clone(), init_l })
}
