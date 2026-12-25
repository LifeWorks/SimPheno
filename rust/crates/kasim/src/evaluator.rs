//! Port of `Evaluator` (core/grammar/evaluator.ml): pause criteria and
//! interventions typed at KaSim's toplevel or sent to the simulation agent
//! (`Kappa_facade`), compiled against a running simulation.
//!
//! The running simulation is held as [`Parts`] (graph, perturbation state,
//! counter) because an intervention may extend the pattern domain, giving
//! a new `Model` that the simulation then runs on (`Sim` borrows its
//! model).

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_grammar::ast::{Mixture, ParsingModif, SyntaxVersion};
use kappa_grammar::{eval, lkappa_compiler};
use kappa_sim::counter::Counter;
use kappa_sim::data::{render_warning, Data, Outputs};
use kappa_sim::rule_interpreter::Graph;
use kappa_sim::state_interpreter::{Sim, State};
use kappa_terms::alg_expr::{has_progress_dep, AlgExpr, BoolExpr};
use kappa_terms::contact_map::ContactMap;
use kappa_terms::model::Model;
use kappa_terms::pattern::{self, Id, PreEnv, SharingLevel};
use kappa_terms::primitives::{ElementaryRule, Modification, PAlgExpr, PBoolExpr, PPrintExpr, PrintExpr};
use kappa_ds::operator::CompareOp;
use std::rc::Rc;

/// A simulation without its model: what `Sim` holds besides the borrowed
/// `Model`.
pub struct Parts {
    pub graph: Graph,
    pub state: State,
    pub counter: Counter,
    pub debug_mode: bool,
    pub max_consecutive_clash: i64,
    pub dump_if_deadlocked: bool,
}

impl Parts {
    pub fn of_sim(s: Sim<'_>) -> Parts {
        Parts {
            graph: s.graph,
            state: s.state,
            counter: s.counter,
            debug_mode: s.debug_mode,
            max_consecutive_clash: s.max_consecutive_clash,
            dump_if_deadlocked: s.dump_if_deadlocked,
        }
    }

    fn into_sim(self, env: &Model) -> Sim<'_> {
        Sim {
            env,
            debug_mode: self.debug_mode,
            max_consecutive_clash: self.max_consecutive_clash,
            dump_if_deadlocked: self.dump_if_deadlocked,
            graph: self.graph,
            state: self.state,
            counter: self.counter,
        }
    }
}

/// [`Parts`] that can be lent to a `Sim` on some model.
pub struct Held(Option<Parts>);

impl Held {
    pub fn new(p: Parts) -> Held {
        Held(Some(p))
    }

    /// No simulation yet
    pub fn empty() -> Held {
        Held(None)
    }

    /// Take the simulation out
    pub fn take(&mut self) -> Option<Parts> {
        self.0.take()
    }

    pub fn parts(&self) -> KResult<&Parts> {
        self.0.as_ref().ok_or_else(|| KappaError::Failure("simulation lost".into()))
    }

    pub fn parts_mut(&mut self) -> KResult<&mut Parts> {
        self.0.as_mut().ok_or_else(|| KappaError::Failure("simulation lost".into()))
    }

    /// Run `f` on the simulation running on `env`.
    pub fn with<R, E: From<KappaError>>(&mut self, env: &Model, f: impl FnOnce(&mut Sim<'_>) -> Result<R, E>) -> Result<R, E> {
        let p = self.0.take().ok_or_else(|| E::from(KappaError::Failure("simulation lost".into())))?;
        let mut sim = p.into_sim(env);
        let r = f(&mut sim);
        self.0 = Some(Parts::of_sim(sim));
        r
    }
}

/// `Model.new_domain fenv env`
fn new_domain(fenv: pattern::Env, env: &Model) -> Model {
    Model { domain: Rc::new(fenv), ..env.clone() }
}

/// OCaml lists are built by prepending: `acc` holds the list head last.
fn aux_extract_cc(acc: &mut Vec<Vec<Vec<Id>>>, e: &Annoted<PAlgExpr>) {
    match &e.0 {
        AlgExpr::BinAlgOp(_, a, b) => {
            aux_extract_cc(acc, a);
            aux_extract_cc(acc, b);
        }
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) | AlgExpr::DiffKappaInstance(a, _) => aux_extract_cc(acc, a),
        AlgExpr::AlgVar(_) | AlgExpr::Const(_) | AlgExpr::TokenId(_) | AlgExpr::StateAlgOp(_) => {}
        AlgExpr::KappaInstance(i) => acc.push(i.clone()),
        AlgExpr::If(cond, yes, no) => {
            extract_cc_bool(acc, cond);
            aux_extract_cc(acc, yes);
            aux_extract_cc(acc, no);
        }
    }
}

fn extract_cc_bool(acc: &mut Vec<Vec<Vec<Id>>>, b: &Annoted<PBoolExpr>) {
    match &b.0 {
        BoolExpr::True | BoolExpr::False => {}
        BoolExpr::BinBoolOp(_, a, c) => {
            extract_cc_bool(acc, a);
            extract_cc_bool(acc, c);
        }
        BoolExpr::UnBoolOp(_, a) => extract_cc_bool(acc, a),
        BoolExpr::CompareOp(_, a, c) => {
            aux_extract_cc(acc, a);
            aux_extract_cc(acc, c);
        }
    }
}

/// `List.fold_left (List.fold_left (fun acc a -> List.rev_append
/// (Array.to_list a) acc)) acc l` with `l` (head last)
fn flatten_into(acc: &mut Vec<Id>, l: &[Vec<Vec<Id>>]) {
    for x in l.iter().rev() {
        for a in x {
            acc.extend(a.iter().copied());
        }
    }
}

/// `Primitives.extract_connected_components_expr acc e`
fn extract_expr(acc: &mut Vec<Id>, e: &Annoted<PAlgExpr>) {
    let mut l = Vec::new();
    aux_extract_cc(&mut l, e);
    flatten_into(acc, &l);
}

/// `Primitives.extract_connected_components_bool e` (head last)
fn extract_bool(b: &Annoted<PBoolExpr>) -> Vec<Id> {
    let mut l = Vec::new();
    extract_cc_bool(&mut l, b);
    let mut acc = Vec::new();
    flatten_into(&mut acc, &l);
    acc
}

fn extract_print(acc: &mut Vec<Id>, p: &[PPrintExpr]) {
    for x in p {
        if let PrintExpr::AlgPexpr(e) = x {
            extract_expr(acc, e);
        }
    }
}

fn extract_rule(acc: &mut Vec<Id>, r: &ElementaryRule) {
    for (x, _) in &r.delta_tokens {
        extract_expr(acc, x);
    }
    if let Some((x, _)) = &r.unary_rate {
        extract_expr(acc, x);
    }
    extract_expr(acc, &r.rate);
    // List.rev_append (Array.to_list ccs) c
    acc.extend(r.connected_components.iter().copied());
}

/// `Primitives.extract_connected_components_modifications l` (head last)
fn extract_modifications(l: &[Modification]) -> Vec<Id> {
    let mut acc = Vec::new();
    for m in l {
        match m {
            Modification::IterRule(e, r) => {
                extract_expr(&mut acc, e);
                extract_rule(&mut acc, r);
            }
            Modification::Update(_, e) => extract_expr(&mut acc, e),
            Modification::Snapshot(_, p)
            | Modification::Stop(p)
            | Modification::SpeciesOff(p)
            | Modification::Din(_, p)
            | Modification::DinOff(p) => extract_print(&mut acc, p),
            Modification::Print(f, p) => {
                extract_print(&mut acc, p);
                extract_print(&mut acc, f);
            }
            Modification::Cflow(_, x, _) | Modification::CflowOff(_, x) | Modification::Species(_, x, _) => {
                acc.extend(x.iter().copied())
            }
            Modification::PlotEntry => {}
        }
    }
    acc
}

/// `Alg_expr.is_equality_test_time (Model.all_dependencies env) b`
fn is_equality_test_time(env: &Model, b: &PBoolExpr) -> KResult<bool> {
    Ok(match b {
        BoolExpr::True | BoolExpr::False => false,
        BoolExpr::UnBoolOp(_, a) => is_equality_test_time(env, &a.0)?,
        BoolExpr::BinBoolOp(_, a, c) => is_equality_test_time(env, &a.0)? || is_equality_test_time(env, &c.0)?,
        BoolExpr::CompareOp(op, a, c) => {
            let in_t = &env.dependencies_in_time;
            let deps = &env.algs_reverse_dependencies;
            *op == CompareOp::Equal
                && (has_progress_dep(true, in_t, deps, a)? || has_progress_dep(true, in_t, deps, c)?)
        }
    })
}

/// The `warning` of the evaluator: `outputs (Data.Warning (Some pos, msg))`
fn warn<'a, 'b>(outputs: &'a mut Outputs<'b>) -> impl FnMut(&Loc, &mut dyn FnMut(&mut ocaml_compat::format::Formatter)) + use<'a, 'b> {
    move |pos, msg| outputs(Data::Warning(render_warning(Some(pos), msg)))
}

/// `Evaluator.get_pause_criteria ~debug_mode ~outputs ~sharing
/// ~syntax_version contact_map env graph b`: the new model (`None`: `env`
/// itself) and the compiled criteria. `graph` is updated in place (as
/// OCaml's mutable instances, also when an error is raised afterwards).
#[allow(clippy::too_many_arguments)]
pub fn get_pause_criteria(
    debug_mode: bool,
    outputs: &mut Outputs<'_>,
    sharing: SharingLevel,
    syntax_version: SyntaxVersion,
    contact_map: &ContactMap,
    env: &Model,
    graph: &mut Graph,
    b: &Annoted<BoolExpr<Mixture, String>>,
) -> KResult<(Option<Model>, Annoted<PBoolExpr>)> {
    let cc_preenv = PreEnv::of_env(env.domain());
    let b1 = {
        let mut w = warn(outputs);
        lkappa_compiler::bool_expr_of_ast_pub(
            &mut w,
            syntax_version,
            env.signatures(),
            env.counters_info(),
            env.tokens.finder(),
            env.algs.finder(),
            b,
        )?
    };
    let (cc_preenv2, b2) = eval::compile_bool(debug_mode, None, contact_map, cc_preenv.clone(), &b1)?;
    let env2 = if cc_preenv.same_record(&cc_preenv2) {
        None
    } else {
        let (fenv, _) = pattern::finalize(debug_mode, sharing, cc_preenv2, contact_map)?;
        for p in extract_bool(&b2).iter().rev() {
            graph.incorporate_extra_pattern(debug_mode, &fenv, *p)?;
        }
        Some(new_domain(fenv, env))
    };
    if is_equality_test_time(env, &b2.0)? {
        return Err(KappaError::malformed("[T] can only be used in inequalities", &b2.1));
    }
    Ok((env2, b2))
}

/// `Evaluator.do_interactive_directives ~debug_mode ~outputs ~sharing
/// ~syntax_version contact_map env counter graph state e`: the compiled
/// modifications, the new model (`None`: `env` itself) and whether the
/// simulation must stop. The simulation in `held` is updated in place.
#[allow(clippy::too_many_arguments)]
pub fn do_interactive_directives(
    debug_mode: bool,
    outputs: &mut Outputs<'_>,
    sharing: SharingLevel,
    syntax_version: SyntaxVersion,
    contact_map: &ContactMap,
    env: &Model,
    held: &mut Held,
    e: &[ParsingModif],
) -> KResult<(Vec<Modification>, Option<Model>, bool)> {
    let cc_preenv = PreEnv::of_env(env.domain());
    let mut contact_map2 = contact_map.clone();
    let (e1, _) = {
        let mut w = warn(outputs);
        lkappa_compiler::modif_exprs_of_ast(
            &mut w,
            syntax_version,
            env.signatures(),
            env.counters_info(),
            env.tokens.finder(),
            env.algs.finder(),
            &mut contact_map2,
            e,
        )?
    };
    // a link type that the contact map does not have (UB-24 fixed: OCaml
    // compared the entries physically, and every bond of the interventions
    // stores a fresh entry, even for a known link type)
    if contact_map2.iter().zip(contact_map).any(|(a, b)| a.iter().zip(b).any(|(x, y)| x.1 != y.1)) {
        return Err(KappaError::malformed("Creating new link type is forbidden", &Loc::dummy()));
    }
    let (cc_preenv2, e2) = {
        let mut w = warn(outputs);
        eval::compile_modifications_no_track(debug_mode, &mut w, contact_map, cc_preenv.clone(), &e1)?
    };
    let env2 = if cc_preenv.same_record(&cc_preenv2) {
        None
    } else {
        let (fenv, _) = pattern::finalize(debug_mode, sharing, cc_preenv2, contact_map)?;
        let graph = &mut held.parts_mut()?.graph;
        for p in extract_modifications(&e2).iter().rev() {
            graph.incorporate_extra_pattern(debug_mode, &fenv, *p)?;
        }
        Some(new_domain(fenv, env))
    };
    let stop = held.with(env2.as_ref().unwrap_or(env), |sim| sim.do_modifications(outputs, &e2))?;
    Ok((e2, env2, stop))
}
