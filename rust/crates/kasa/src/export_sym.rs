//! The symmetry part of core/KaSa_rep/export/export.ml (Phase 8d): the
//! KaSim compilation of the model (`compute_env_init`, `get_env`,
//! `get_init`, `get_contact_map_int`) and `compute_symmetries` /
//! `get_symmetric_sites` / `output_symmetries`.

use crate::export::{get_gen, Gen, Show};
use crate::export_api;
use crate::Fatal;
use kappa_ds::error::KappaError;
use kappa_grammar::eval::Init as KInit;
use kappa_kasa::public_data::AccuracyLevel;
use kappa_kasa::remanent_state::{Init, State};
use kappa_params::remanent_parameters_sig::SyntaxVersion;
use kappa_params::story_profiling::StepKind;
use kappa_symmetries::symmetries::{self, SymmetriesT};
use kappa_terms::contact_map::ContactMap;
use kappa_terms::model::Model;
use kappa_terms::pattern::PreEnv;
use std::rc::Rc;

/// OCaml's `Printexc.to_string` of an exception escaping KaSa
pub fn exn_text(e: &KappaError) -> String {
    match e {
        KappaError::NotFound => "Not_found".into(),
        KappaError::Failure(s) => format!("Failure({})", kasim::cli_init::ocaml_string(s)),
        KappaError::InvalidArgument(s) => format!("Invalid_argument({})", kasim::cli_init::ocaml_string(s)),
        KappaError::SyntaxError(..) => "Kappa_data_structures.ExceptionDefn.Syntax_Error(_)".into(),
        KappaError::MalformedDecl(..) => "Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)".into(),
        KappaError::InternalError(..) => "Kappa_data_structures.ExceptionDefn.Internal_Error(_)".into(),
        KappaError::Exn(s) => s.clone(),
    }
}

/// An exception escaping the symmetry code
fn kexn(e: KappaError) -> Fatal {
    Fatal::Text(exn_text(&e))
}

/// How `Cli_init.get_compilation` ends inside KaSa
fn kasim_failure(f: kasim::cli_init::Failure) -> Fatal {
    use kasim::cli_init::Failure;
    match f {
        Failure::Kappa(e) => kexn(e),
        Failure::Syntax(l) => {
            // Klexer4.compile / KappaLexer.compile: the first error, exit 3
            if let Some((m, loc)) = l.first() {
                ocaml_compat::stdio::with_err(|f| {
                    f.print_string(loc.to_ocaml_string());
                    f.print_space();
                    f.print_string(m);
                    f.print_newline();
                });
            }
            Fatal::Exit(3)
        }
        Failure::Diverges => Fatal::Diverges,
        Failure::Exn(s) => Fatal::Text(s),
        Failure::Exit(code, err, out) => {
            ocaml_compat::stdio::with_out(|f| f.print_string(&out));
            ocaml_compat::stdio::with_err(|f| f.print_string(&err));
            Fatal::Exit(code)
        }
        Failure::Break => Fatal::Text("Stdlib.Sys.Break".into()),
    }
}

/// the initial states of the KaSim compilation
pub type Inits = Option<Rc<Vec<KInit>>>;

type EnvInit = (Option<Rc<Model>>, Option<Rc<Vec<KInit>>>, Option<Rc<ContactMap>>);

/// `compute_env_init show_title state`
fn compute_env_init(show: Show<'_>, state: State) -> Result<(State, EnvInit), Fatal> {
    let files = match &state.init {
        Init::Compil(_) => return Ok((state, (None, None, None))),
        Init::Files(files) => files.clone(),
    };
    show(&state);
    let syntax = match kappa_params::remanent_parameters::get_syntax_version(&state.parameters) {
        SyntaxVersion::V3 => kappa_grammar::driver::Syntax::V3,
        SyntaxVersion::V4 => kappa_grammar::driver::Syntax::V4,
    };
    let args = kasim::args::Args { syntax, input_files: files, ..kasim::args::Args::default() };
    // `~warning:(fun ~pos:_ _msg -> ())`
    let mut warnings = Vec::new();
    let c = kasim::cli_init::get_compilation(&args, &mut warnings).map_err(kasim_failure)?;
    let env = Rc::new(c.env);
    let init = Rc::new(c.init_l);
    let cm = Rc::new(c.contact_map);
    let state = State {
        init_state: Some(init.clone()),
        env: Some(Some(env.clone())),
        contact_map_int: Some(Some(cm.clone())),
        ..state
    };
    Ok((state, (Some(env), Some(init), Some(cm))))
}

/// `get_env`
pub fn get_env(state: State) -> Result<(State, Option<Rc<Model>>), Fatal> {
    get_gen(
        Gen { phase: Some(StepKind::LKappaSignature), ..Gen::default() },
        |s| s.env.clone(),
        |show, state| compute_env_init(show, state).map(|(s, (env, _, _))| (s, env)),
        None,
        state,
    )
}

/// `get_init` (its getter never fails: the stored initial state, if any)
pub fn get_init(state: State) -> Result<(State, Inits), Fatal> {
    let init = state.init_state.clone();
    Ok((state, init))
}

/// `get_contact_map_int`
pub fn get_contact_map_int(state: State) -> Result<(State, Option<Rc<ContactMap>>), Fatal> {
    get_gen(
        Gen { phase: Some(StepKind::LKappaSignature), ..Gen::default() },
        |s| s.contact_map_int.clone(),
        |show, state| compute_env_init(show, state).map(|(s, (_, _, cm))| (s, cm)),
        None,
        state,
    )
}

/// DV-4: the depth of `smart_map (smart_map f) tests` (see
/// `kappa_terms::instantiation::with_smart_map_depth_limit`) past which
/// OCaml KaSa 4.14 (ulimit -s 8192) dies with `Stack_overflow` in
/// `species_of_initial_state_env`; calibrated on the cluster (DEVIATIONS.md).
const DV4_SMART_MAP_DEPTH: usize = 174_534;

/// `compute_symmetries ~accuracy_level _show_title state`
fn compute_symmetries(level: AccuracyLevel, state: State) -> Result<(State, Option<Rc<SymmetriesT>>), Fatal> {
    let (state, env) = get_env(state)?;
    let (state, init) = get_init(state)?;
    let (state, contact_map_int) = get_contact_map_int(state)?;
    let (Some(env), Some(init), Some(contact_map_int)) = (env, init, contact_map_int) else {
        return Ok((state, None));
    };
    // `Model.fold_rules (fun _ acc r -> r :: acc) [] env`
    let rules: Vec<&kappa_terms::primitives::ElementaryRule> = env.rules.iter().rev().collect();
    let parameters = state.parameters.clone();
    let mut cache = kappa_symmetries::lkappa_auto::init_cache();
    let cc_cache = PreEnv::of_env(env.domain());
    // DV-4 (UB-140): OCaml's non-tail `List_util.smart_map` over the tests
    // of a big species overflows its 8 MB stack here
    let (_, chemical_species) = kappa_terms::instantiation::with_smart_map_depth_limit(DV4_SMART_MAP_DEPTH, || {
        kappa_symmetries::symmetry_interface::species_of_initial_state_env(false, &env, &contact_map_int, cc_cache, &init)
    })
    .map_err(kexn)?;
    let (state, contact_map) = export_api::get_contact_map(level, state)?;
    let rate_convention = parameters.marshalisable_parameters.rate_convention;
    let sym = symmetries::detect_symmetries(&parameters, &env, &mut cache, rate_convention, &chemical_species, &rules, &contact_map)
        .map_err(kexn)?;
    Ok((state, Some(Rc::new(sym))))
}

/// `get_symmetric_sites ~accuracy_level` (its result is never stored)
pub fn get_symmetric_sites(level: AccuracyLevel, state: State) -> Result<(State, Option<Rc<SymmetriesT>>), Fatal> {
    get_gen(
        Gen::default(),
        |s| s.symmetric_sites.find_option(&level).map(|x| x.clone().and_then(|a| a.downcast::<SymmetriesT>().ok())),
        |_show, state| compute_symmetries(level, state),
        None,
        state,
    )
}

/// `output_symmetries ?logger ~accuracy_level state`
pub fn output_symmetries(level: AccuracyLevel, state: State) -> Result<State, Fatal> {
    let parameters = state.parameters.clone();
    let (state, sym) = get_symmetric_sites(level, state)?;
    let (state, env) = get_env(state)?;
    match (sym, env) {
        (Some(sym), Some(env)) => {
            symmetries::print_symmetries(&parameters, &env, &sym).map_err(kexn)?;
            Ok(state)
        }
        _ => Ok(state),
    }
}
