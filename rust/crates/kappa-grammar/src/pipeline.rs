//! The compile path of KaSim (`Cli_init`) as the oracle's `compile`
//! command runs it (dev/oracle/kappa_oracle.ml): parse the files,
//! `Configuration.parse`, `LKappa_compiler.compil_of_ast`, `Eval.compile`,
//! then `Model.overwrite_vars []` (interactive model) and
//! `Model.propagate_constant` (batch model). Every stage is kept, so a
//! mismatch can be localised; the first error stops the pipeline.

use crate::ast::SyntaxVersion;
use crate::compiled::{files_of, AstCompiledData};
use crate::driver::{parse_files_compil, ParseOutcome, Syntax};
use crate::eval::{self, Init};
use crate::lkappa_compiler::compil_of_ast;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::Json;
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_sitegraph::navigation;
use kappa_terms::model::Model;
use kappa_terms::pattern::{depset_to_yojson, SharingLevel};
use kappa_terms::primitives;
use kappa_terms::counters_info;
use ocaml_compat::format::Formatter;
use std::rc::Rc;

/// The options of the `compile` request.
#[derive(Debug, Clone)]
pub struct Options {
    pub syntax: Syntax,
    pub sharing: SharingLevel,
    pub var_overwrite: Vec<(String, Nbr)>,
    pub max_time: Option<f64>,
    pub max_events: Option<i64>,
    /// `~compile_mode_on` of `Eval.compile` (prints to `ocaml_compat::stdio`'s stderr)
    pub compile_mode_on: bool,
    /// `~debug_mode` of the compiler
    pub debug_mode: bool,
}

impl Options {
    pub fn new(syntax: Syntax) -> Options {
        Options {
            syntax,
            sharing: SharingLevel::CompatiblePatterns,
            var_overwrite: Vec::new(),
            max_time: None,
            max_events: None,
            compile_mode_on: false,
            debug_mode: false,
        }
    }
}

/// What made the pipeline stop early without an OCaml exception.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Abort {
    /// OCaml would never terminate (a lexer loop, UB-3)
    Diverges,
}

/// The stages of the oracle's `compile` answer, in order (`None`: not
/// reached).
#[derive(Debug, Default)]
pub struct Stages {
    /// `Configuration.parse` of the model's `%def`s
    pub conf: Option<crate::configuration::Configuration>,
    pub ast_compiled: Option<AstCompiledData>,
    pub model: Option<Model>,
    pub has_tracking: Option<bool>,
    pub init: Option<Vec<Init>>,
    pub model_interactive: Option<Model>,
    pub model_batch: Option<Model>,
    /// the exception that stopped the pipeline
    pub error: Option<KappaError>,
    pub abort: Option<Abort>,
    /// rendered on one line (margin 10⁶), with their location
    pub warnings: Vec<(Vec<u8>, Loc)>,
    /// `Data.Log` messages
    pub logs: Vec<String>,
}

fn parse_error(o: ParseOutcome) -> Result<KappaError, Abort> {
    Ok(match o {
        ParseOutcome::Errors(mut l) => {
            if l.is_empty() {
                KappaError::Exn("no syntax error".into())
            } else {
                let (m, loc) = l.swap_remove(0);
                KappaError::SyntaxError(m, loc)
            }
        }
        ParseOutcome::InternalError(m, l) => KappaError::InternalError(m, l),
        ParseOutcome::Escaped(s) if s == "Parse_error" => KappaError::Exn("Stdlib.Parsing.Parse_error".into()),
        ParseOutcome::Escaped(s) => KappaError::Failure(s),
        ParseOutcome::Diverges => return Err(Abort::Diverges),
        ParseOutcome::Ok(_) => KappaError::Exn("unexpected parse outcome".into()),
    })
}

/// Run the compile path on `files` (in order).
pub fn compile(files: &[String], opts: &Options) -> Stages {
    let mut st = Stages::default();
    let mut warnings = Vec::new();
    let mut logs = Vec::new();
    if let Err(e) = run(files, opts, &mut st, &mut warnings, &mut logs) {
        st.error = Some(e);
    }
    st.warnings = warnings;
    st.logs = logs;
    st
}

fn run(
    files: &[String],
    opts: &Options,
    st: &mut Stages,
    warnings: &mut Vec<(Vec<u8>, Loc)>,
    logs: &mut Vec<String>,
) -> KResult<()> {
    let ast = match parse_files_compil(opts.syntax, files) {
        Ok(c) => c,
        Err(o) => {
            return match parse_error(o) {
                Ok(e) => Err(e),
                Err(a) => {
                    st.abort = Some(a);
                    Ok(())
                }
            }
        }
    };
    st.conf = Some(crate::configuration::parse(&ast.configurations)?.0);
    let mut warning = |pos: &Loc, pr: &mut dyn FnMut(&mut Formatter)| {
        let mut f = Formatter::new();
        f.set_margin(1_000_000);
        f.set_max_indent(999_999);
        pr(&mut f);
        f.print_flush();
        warnings.push((f.take_buffer(), pos.clone()));
    };
    let sv = if opts.syntax == Syntax::V4 { SyntaxVersion::V4 } else { SyntaxVersion::V3 };
    let d = compil_of_ast(&mut warning, opts.debug_mode, sv, &opts.var_overwrite, &ast)?;
    let d = st.ast_compiled.insert(d);
    let mut log = |s: &str| logs.push(s.to_string());
    let (env, has_tracking, init) = eval::compile(
        &mut warning,
        &mut log,
        opts.sharing,
        opts.debug_mode,
        opts.compile_mode_on,
        None,
        None,
        None,
        Rc::new(d.agents_sig.clone()),
        Rc::new(d.counters_info.clone()),
        &d.token_names,
        &d.contact_map,
        &d.result,
    )?;
    let updated_vars = d.updated_alg_vars.clone();
    let env = st.model.insert(env);
    st.has_tracking = Some(has_tracking);
    st.init = Some(init);
    st.model_interactive = Some(env.overwrite_vars(&[])?);
    st.model_batch = Some(env.propagate_constant(&mut warning, opts.max_time, opts.max_events, &updated_vars, &[])?);
    Ok(())
}

impl Stages {
    /// The `model_extra` stage: per domain point the `recogn_nav` of its
    /// CC, the single-agent points' dependencies, and the model's
    /// `counters_info`.
    pub fn model_extra_json(&self) -> Option<Json> {
        let m = self.model.as_ref()?;
        let files = files_of(&self.ast_compiled.as_ref()?.result);
        Some(Json::assoc(vec![
            (
                "recogn_nav",
                Json::List(m.domain.domain.iter().map(|p| navigation::to_yojson(&p.content.recogn_nav)).collect()),
            ),
            (
                "single_agent_deps",
                Json::List(
                    m.domain
                        .single_agent_points
                        .iter()
                        .map(|x| match x {
                            None => Json::Null,
                            Some((_, d)) => depset_to_yojson(d),
                        })
                        .collect(),
                ),
            ),
            ("counters_info", counters_info::to_yojson(&files, m.counters_info())),
        ]))
    }

    /// The `init` stage.
    pub fn init_json(&self) -> Option<Json> {
        let init = self.init.as_ref()?;
        let files = files_of(&self.ast_compiled.as_ref()?.result);
        Some(Json::List(
            init.iter()
                .map(|(a, r)| {
                    Json::List(vec![
                        primitives::alg_expr_to_yojson(&files, a),
                        primitives::rule_to_yojson(&files, r),
                    ])
                })
                .collect(),
        ))
    }

    /// The `dump_cc` stage: `Pattern.Env.to_yojson` of the domain, as text.
    pub fn dump_cc_json(&self) -> Option<KResult<Json>> {
        let m = self.model.as_ref()?;
        Some(m.domain.to_yojson().map(|j| Json::String(j.to_compact_string())))
    }
}
