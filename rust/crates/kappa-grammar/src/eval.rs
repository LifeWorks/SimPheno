//! Port of `Eval.compile` (core/grammar/eval.ml): from the compiled AST
//! (`LKappa_compiler.ast_compiled_data`) to a [`Model`], the tracking flag
//! and the initial-state rules.
//!
//! Faithfulness notes (each one is observable through CC ids, warnings or
//! the error raised first):
//! * `tokenify`, `compile_print_expr` and `compile_inits` are
//!   `List.fold_right`s: the **last** element is compiled first.
//! * The elementary rules of an ambiguous rule are built from the last
//!   disambiguated mixture to the first (`List.fold_right`), so the
//!   "Useless molecular ambiguity" warnings come in that order.
//! * `compile_rules` accumulates with `List.append cr acc` and reverses at
//!   the end: the elementary rules of one ambiguous rule are in the
//!   **reverse** order of its disambiguated mixtures.
//! * The initial states are compiled in a fresh `PreEnv` (their CC ids are
//!   unrelated to the model's domain).
//! * Only variables (`ALG i`), rules (`RULE i`) and the mixtures of
//!   `$TRACK`/`$SPECIES_OF` (`MODIF i`) register an origin in the domain;
//!   the other expressions of interventions, observables and token deltas
//!   are compiled without one.
//! * `obs_of_result` looks for time dependencies with the `in_t` set as it
//!   was before the rules were compiled (OCaml passes the original tuple),
//!   but with the reverse-dependency arrays the rules and interventions
//!   mutated in place.

use crate::ast::{InitT, ModifExpr, PExpr, VariableDef};
use crate::compiled::{CompiledCompil, CompiledPerturbation};
use kappa_ds::error::{assert_failure, KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::named_decls::NamedDecls;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{CompareOp, RevDep, StateAlgOp};
use kappa_sitegraph::counters_info::CountersInfo;
use kappa_sitegraph::signature::Signatures;
use kappa_terms::alg_expr::{
    self, add_dep, add_dep_bool, has_mix_vd, has_progress_dep, AlgDeps, AlgExpr, BoolExpr, Warning,
};
use kappa_terms::contact_map::ContactMap;
use kappa_terms::instantiation::Test;
use kappa_terms::lkappa::{self, LAlgExpr, Rule, RuleMixture};
use kappa_terms::matching::Place;
use kappa_terms::model::{Model, RuleWithLabelAndGuard};
use kappa_terms::pattern::{self, DepSet, Id, PreEnv, SharingLevel};
use kappa_terms::pattern_compiler::{
    connected_components_sum_of_ambiguous_mixture, connected_components_sum_of_ambiguous_rule,
};
use kappa_terms::primitives::{ElementaryRule, Modification, PAlgExpr, PBoolExpr, PPrintExpr, Perturbation, PrintExpr};
use ocaml_compat::format::Formatter;
use std::rc::Rc;

type LAlg = Annoted<LAlgExpr>;
type LBool = Annoted<BoolExpr<RuleMixture, usize>>;
type PAlg = Annoted<PAlgExpr>;
type PBool = Annoted<PBoolExpr>;

/// An initial state: the quantity and the rule creating it.
pub type Init = (PAlgExpr, ElementaryRule);

/// The `Data.Log` messages of `Eval.compile`.
pub type Log<'a> = dyn FnMut(&str) + 'a;

/// The `Some (origin, contact_map, domain)` of `compile_alg`.
struct Dom<'a> {
    origin: Option<RevDep>,
    cm: &'a ContactMap,
    env: PreEnv,
}

/// The CCs and tests of each disambiguation of a mixture.
type CcsTests = Vec<(Vec<(Id, Rc<pattern::Cc>)>, Vec<Vec<Test<Place>>>)>;

fn mixture(dm: bool, d: &mut Dom, ast: &[lkappa::RuleAgent]) -> KResult<CcsTests> {
    let (env, ccs) = connected_components_sum_of_ambiguous_mixture(dm, d.cm, d.env.clone(), d.origin, ast)?;
    d.env = env;
    Ok(ccs)
}

fn calg(dm: bool, dom: &mut Option<Dom>, (alg, pos): &LAlg) -> KResult<PAlg> {
    let b = |x: PAlg| Box::new(x);
    let e = match alg {
        AlgExpr::KappaInstance(ast) => match dom {
            Some(d) => {
                let ccs = mixture(dm, d, ast)?;
                AlgExpr::KappaInstance(ccs.into_iter().map(|(x, _)| x.into_iter().map(|(i, _)| i).collect()).collect())
            }
            None => return Err(KappaError::internal("Theoritically pure alg_expr has a mixture", pos)),
        },
        AlgExpr::AlgVar(i) => AlgExpr::AlgVar(*i),
        AlgExpr::TokenId(i) => AlgExpr::TokenId(*i),
        AlgExpr::StateAlgOp(op) => AlgExpr::StateAlgOp(*op),
        AlgExpr::Const(n) => AlgExpr::Const(*n),
        AlgExpr::BinAlgOp(op, a, c) => {
            let a = calg(dm, dom, a)?;
            let c = calg(dm, dom, c)?;
            AlgExpr::BinAlgOp(*op, b(a), b(c))
        }
        AlgExpr::UnAlgOp(op, a) => AlgExpr::UnAlgOp(*op, b(calg(dm, dom, a)?)),
        AlgExpr::If(c, y, n) => {
            let c = cbool(dm, dom, c)?;
            let y = calg(dm, dom, y)?;
            let n = calg(dm, dom, n)?;
            AlgExpr::If(Box::new(c), b(y), b(n))
        }
        AlgExpr::DiffKappaInstance(..) | AlgExpr::DiffToken(..) => {
            return Err(KappaError::internal("Cannot deal with derivative in expressions", pos))
        }
    };
    Ok((e, pos.clone()))
}

fn cbool(dm: bool, dom: &mut Option<Dom>, (e, pos): &LBool) -> KResult<PBool> {
    let e = match e {
        BoolExpr::True => BoolExpr::True,
        BoolExpr::False => BoolExpr::False,
        BoolExpr::BinBoolOp(op, a, c) => {
            let a = cbool(dm, dom, a)?;
            let c = cbool(dm, dom, c)?;
            BoolExpr::BinBoolOp(*op, Box::new(a), Box::new(c))
        }
        BoolExpr::UnBoolOp(op, a) => BoolExpr::UnBoolOp(*op, Box::new(cbool(dm, dom, a)?)),
        BoolExpr::CompareOp(op, a, c) => {
            let a = calg(dm, dom, a)?;
            let c = calg(dm, dom, c)?;
            BoolExpr::CompareOp(*op, Box::new(a), Box::new(c))
        }
    };
    Ok((e, pos.clone()))
}

/// `Eval.compile_pure_alg`: an expression without mixtures.
pub fn compile_pure_alg(dm: bool, e: &LAlg) -> KResult<PAlg> {
    calg(dm, &mut None, e)
}

/// `Eval.compile_alg ?origin contact_map domain e`.
pub fn compile_alg(dm: bool, origin: Option<RevDep>, cm: &ContactMap, env: PreEnv, e: &LAlg) -> KResult<(PreEnv, PAlg)> {
    let mut dom = Some(Dom { origin, cm, env });
    let r = calg(dm, &mut dom, e)?;
    match dom {
        Some(d) => Ok((d.env, r)),
        None => Err(KappaError::Failure("domain has been lost in Expr.compile_alg".into())),
    }
}

/// `Eval.compile_bool ?origin contact_map domain e`.
pub fn compile_bool(dm: bool, origin: Option<RevDep>, cm: &ContactMap, env: PreEnv, e: &LBool) -> KResult<(PreEnv, PBool)> {
    let mut dom = Some(Dom { origin, cm, env });
    let r = cbool(dm, &mut dom, e)?;
    match dom {
        Some(d) => Ok((d.env, r)),
        None => Err(KappaError::Failure("domain has been lost in Expr.compile_alg".into())),
    }
}

/// `Eval.tokenify` (last token first).
fn tokenify(dm: bool, cm: &ContactMap, env: PreEnv, l: &[(LAlg, usize)]) -> KResult<(PreEnv, Vec<(PAlg, usize)>)> {
    let mut env = env;
    let mut out = Vec::with_capacity(l.len());
    for (e, id) in l.iter().rev() {
        let (env2, a) = compile_alg(dm, None, cm, env, e)?;
        env = env2;
        out.push((a, *id));
    }
    out.reverse();
    Ok((env, out))
}

/// `Eval.rules_of_ast ?deps_machinery contact_map domain ~syntax_ref rule`:
/// the domain, the next origin and the elementary rules.
#[allow(clippy::too_many_arguments)]
pub fn rules_of_ast(
    dm: bool,
    warning: &mut Warning,
    deps_machinery: Option<(RevDep, &mut AlgDeps)>,
    cm: &ContactMap,
    env: PreEnv,
    syntax_ref: usize,
    rule: &Rule,
) -> KResult<(PreEnv, Option<RevDep>, Vec<ElementaryRule>)> {
    let (env, delta_toks) = tokenify(dm, cm, env, &rule.r_delta_tokens)?;
    let (origin, mut deps) = match deps_machinery {
        None => (None, None),
        Some((o, d)) => (Some(o), Some(d)),
    };
    let crp = compile_pure_alg(dm, &rule.r_rate)?;
    let un = match &rule.r_un_rate {
        None => None,
        Some((rate, dist)) => {
            let dist2 = match dist {
                None => None,
                Some(d) => Some(compile_pure_alg(dm, d)?.0),
            };
            let unrate = compile_pure_alg(dm, rate)?;
            Some((rate.1.clone(), unrate, dist2))
        }
    };
    #[allow(clippy::type_complexity)]
    let mut unary_infos = |n: usize, fresh: bool| -> KResult<(PAlg, Option<(PAlg, Option<PAlgExpr>)>)> {
        match &un {
            None => Ok((crp.clone(), None)),
            Some((pos, unrate, dist)) => match n {
                0 | 1 => {
                    if !fresh {
                        warning(pos, &mut |f: &mut Formatter| {
                            f.print_text("Useless molecular ambiguity, the rules is always considered as unary.")
                        });
                    }
                    Ok((unrate.clone(), None))
                }
                2 => Ok((crp.clone(), Some((unrate.clone(), dist.clone())))),
                n => Err(KappaError::malformed(
                    format!("Unary rule does not deal with {n} connected components."),
                    pos,
                )),
            },
        }
    };
    let (mixtures, env, origin2) =
        connected_components_sum_of_ambiguous_rule(dm, cm, env, origin, &rule.r_mix, &rule.r_created)?;
    let mut rules_l = Vec::with_capacity(mixtures.len());
    for m in mixtures.into_iter().rev() {
        let ccs: Vec<Id> = m.ccs.iter().map(|(i, _)| *i).collect();
        let (rate, unrate) = unary_infos(ccs.len(), m.fresh_only)?;
        if let Some(d) = deps.as_deref_mut() {
            let Some(o) = m.origin else { return Err(KappaError::Failure("ugly Eval.rule_of_ast".into())) };
            if let Some((ur, _)) = &unrate {
                add_dep(d, o, ur)?;
            }
            add_dep(d, o, &rate)?;
        }
        rules_l.push(ElementaryRule {
            rate,
            unary_rate: unrate,
            connected_components: ccs,
            removed: m.removed,
            inserted: m.added,
            delta_tokens: delta_toks.clone(),
            syntactic_rule: syntax_ref,
            instantiations: m.event,
        });
    }
    rules_l.reverse();
    let origin_out = match origin2 {
        None => None,
        Some(o) => {
            if deps.is_none() {
                return Err(KappaError::Failure("ugly Eval.rule_of_ast".into()));
            }
            Some(o)
        }
    };
    Ok((env, origin_out, rules_l))
}

/// `Eval.obs_of_result`.
fn obs_of_result(
    dm: bool,
    cm: &ContactMap,
    env: PreEnv,
    in_t: &DepSet,
    deps_out: &[DepSet],
    observables: &[LAlg],
) -> KResult<(PreEnv, Vec<PAlg>)> {
    let mut env = env;
    let mut out = Vec::with_capacity(observables.len() + 1);
    for e in observables {
        let (env2, a) = compile_alg(dm, None, cm, env, e)?;
        env = env2;
        out.push(a);
    }
    // `List.exists` on the reversed list
    let mut exists = false;
    for a in out.iter().rev() {
        if has_progress_dep(false, in_t, deps_out, a)? {
            exists = true;
            break;
        }
    }
    if !exists {
        out.insert(0, (AlgExpr::StateAlgOp(StateAlgOp::TimeVar), Loc::dummy()));
    }
    Ok((env, out))
}

/// `Eval.compile_print_expr` (last element first).
fn compile_print_expr(
    dm: bool,
    cm: &ContactMap,
    env: PreEnv,
    ex: &[PExpr<RuleMixture, usize>],
) -> KResult<(PreEnv, Vec<PPrintExpr>)> {
    let mut env = env;
    let mut out = Vec::with_capacity(ex.len());
    for el in ex.iter().rev() {
        match el {
            PrintExpr::StrPexpr(s) => out.push(PrintExpr::StrPexpr(s.clone())),
            PrintExpr::AlgPexpr(a) => {
                let (env2, a) = compile_alg(dm, None, cm, env, a)?;
                env = env2;
                out.push(PrintExpr::AlgPexpr(a));
            }
        }
    }
    out.reverse();
    Ok((env, out))
}

/// The AST parts the interventions refer to.
struct Refs<'a> {
    algs: &'a [VariableDef<RuleMixture, usize>],
    rules: &'a [RuleWithLabelAndGuard],
}

fn ids_of(ccs: &[(Id, Rc<pattern::Cc>)]) -> Vec<Id> {
    ccs.iter().map(|(i, _)| *i).collect()
}

/// `Eval.cflows_of_label`; `rev_effects` is the OCaml list, head last.
#[allow(clippy::too_many_arguments)]
fn cflows_of_label(
    dm: bool,
    origin: RevDep,
    cm: &ContactMap,
    env: PreEnv,
    on: bool,
    refs: &Refs,
    (label, pos): &Annoted<String>,
    rev_effects: &mut Vec<Modification>,
) -> KResult<PreEnv> {
    let found_rule = refs.rules.iter().find(|(l, _, _)| matches!(l, Some((l, _)) if l == label));
    let mix = match found_rule {
        Some((_, _, (rule, _))) => lkappa::to_maintained(&rule.r_mix),
        None => match refs.algs.iter().find(|((l, _), _)| l == label) {
            Some((_, (AlgExpr::KappaInstance(mix), _))) => mix.clone(),
            _ => {
                return Err(KappaError::malformed(
                    format!("Label '{label}' does not refer to a non ambiguous Kappa expression"),
                    pos,
                ))
            }
        },
    };
    let mut d = Dom { origin: Some(origin), cm, env };
    let ccs = mixture(dm, &mut d, &mix)?;
    for (y, t) in ccs {
        let x = ids_of(&y);
        rev_effects.push(if on {
            Modification::Cflow(Some(label.clone()), x, t)
        } else {
            Modification::CflowOff(Some(label.clone()), x)
        });
    }
    Ok(d.env)
}

/// `Eval.effects_of_modif`.
#[allow(clippy::too_many_arguments)]
fn effects_of_modif(
    dm: bool,
    warning: &mut Warning,
    refs: &Refs,
    origin: RevDep,
    cm: &ContactMap,
    env: PreEnv,
    rev_effects: &mut Vec<Modification>,
    m: &ModifExpr<RuleMixture, usize, Rule>,
) -> KResult<PreEnv> {
    Ok(match m {
        ModifExpr::Apply(alg, (rule, pos)) => {
            let (env, a) = compile_alg(dm, None, cm, env, alg)?;
            let (env, _, mut rules) = rules_of_ast(dm, warning, None, cm, env, 0, rule)?;
            if rules.len() != 1 {
                return Err(KappaError::malformed("Ambiguous rule in modifition is impossible", pos));
            }
            let Some(r) = rules.pop() else { return Err(assert_failure("eval.ml", 280)) };
            rev_effects.push(Modification::IterRule(a, Box::new(r)));
            env
        }
        ModifExpr::Update((i, _), alg) => {
            let (env, a) = compile_alg(dm, None, cm, env, alg)?;
            rev_effects.push(Modification::Update(*i, a));
            env
        }
        ModifExpr::Snapshot(raw, p) => {
            let (env, p) = compile_print_expr(dm, cm, env, p)?;
            rev_effects.push(Modification::Snapshot(*raw, p));
            env
        }
        ModifExpr::Stop(p) => {
            let (env, p) = compile_print_expr(dm, cm, env, p)?;
            rev_effects.push(Modification::Stop(p));
            env
        }
        ModifExpr::CflowLabel(on, lab) => cflows_of_label(dm, origin, cm, env, *on, refs, lab, rev_effects)?,
        ModifExpr::CflowMix(on, (ast, _)) => {
            let mut d = Dom { origin: Some(origin), cm, env };
            let ccs = mixture(dm, &mut d, ast)?;
            for (y, t) in ccs {
                let x = ids_of(&y);
                rev_effects.push(if *on { Modification::Cflow(None, x, t) } else { Modification::CflowOff(None, x) });
            }
            d.env
        }
        ModifExpr::Din(rel, p) => {
            let (env, p) = compile_print_expr(dm, cm, env, p)?;
            rev_effects.push(Modification::Din(*rel, p));
            env
        }
        ModifExpr::DinOff(p) => {
            let (env, p) = compile_print_expr(dm, cm, env, p)?;
            rev_effects.push(Modification::DinOff(p));
            env
        }
        ModifExpr::Print(pexpr, print) => {
            let (env, p1) = compile_print_expr(dm, cm, env, pexpr)?;
            let (env, p2) = compile_print_expr(dm, cm, env, print)?;
            rev_effects.push(Modification::Print(p1, p2));
            env
        }
        ModifExpr::PlotEntry => {
            rev_effects.push(Modification::PlotEntry);
            env
        }
        ModifExpr::SpeciesOf(on, pexpr, (ast, pos)) => {
            let (env, p) = compile_print_expr(dm, cm, env, pexpr)?;
            let mut d = Dom { origin: Some(origin), cm, env };
            let ccs = mixture(dm, &mut d, ast)?;
            if ccs.iter().any(|(arr, _)| arr.len() > 1) {
                return Err(KappaError::malformed("SPECIES_OF can only be applied to one connected component", pos));
            }
            for (y, t) in ccs {
                let x = ids_of(&y);
                rev_effects.push(if *on {
                    Modification::Species(p.clone(), x, t)
                } else {
                    Modification::SpeciesOff(p.clone())
                });
            }
            d.env
        }
    })
}

/// `Eval.pert_not_init overwrite_t0 alarm pre post`.
fn pert_not_init(overwrite_t0: Option<f64>, alarm: &Option<Nbr>, pre: &Option<LBool>, post: &Option<LBool>) -> LBool {
    match (alarm, pre, post) {
        (_, Some(p), _) => p.clone(),
        (Some(_), None, None) => {
            let t_var = (AlgExpr::StateAlgOp(StateAlgOp::TimeVar), Loc::dummy());
            let t0 = overwrite_t0.map_or(Nbr::I(0), Nbr::F);
            let init_t = (AlgExpr::Const(t0), Loc::dummy());
            (BoolExpr::CompareOp(CompareOp::Greater, Box::new(t_var), Box::new(init_t)), Loc::dummy())
        }
        _ => (BoolExpr::True, Loc::dummy()),
    }
}

/// `Eval.pert_of_result`: domain, interventions and `has_tracking`.
#[allow(clippy::too_many_arguments)]
fn pert_of_result(
    dm: bool,
    warning: &mut Warning,
    overwrite_t0: Option<f64>,
    refs: &Refs,
    deps: &mut AlgDeps,
    cm: &ContactMap,
    env: PreEnv,
    perts: &[CompiledPerturbation],
) -> KResult<(PreEnv, Vec<Perturbation>, bool)> {
    let mut env = env;
    let mut lpert = Vec::with_capacity(perts.len());
    let mut tracking_enabled = false;
    for (p_id, ((alarm, pre_expr, modifs, opt_post), pos)) in perts.iter().enumerate() {
        if let Some(n) = alarm {
            if n.compare(Nbr::I(0)) != std::cmp::Ordering::Greater {
                return Err(KappaError::malformed("alarm has to be strictly greater than 0.0", pos));
            }
        }
        let origin = RevDep::Modif(p_id as i64);
        let pre2 = pert_not_init(overwrite_t0, alarm, pre_expr, opt_post);
        let (env2, pre) = compile_bool(dm, Some(origin), cm, env, &pre2)?;
        env = env2;
        if alarm.is_none() {
            add_dep_bool(deps, origin, &pre)?;
        }
        let mut effects = Vec::new();
        for m in modifs {
            env = effects_of_modif(dm, warning, refs, origin, cm, env, &mut effects, m)?;
        }
        let opt = match opt_post {
            None => None,
            Some(post) => {
                let (env2, p) = compile_bool(dm, None, cm, env, post)?;
                env = env2;
                Some(p)
            }
        };
        tracking_enabled = tracking_enabled
            || effects.iter().any(|e| matches!(e, Modification::Cflow(..) | Modification::Species(..)));
        let needs_backtrack = effects
            .iter()
            .any(|e| matches!(e, Modification::Update(..) | Modification::Stop(_) | Modification::IterRule(..)));
        let repeat = opt.unwrap_or((BoolExpr::False, Loc::dummy()));
        lpert.push(Perturbation { alarm: *alarm, precondition: pre, effect: effects, repeat, needs_backtrack });
    }
    Ok((env, lpert, tracking_enabled))
}

/// `Eval.compile_inits ?rescale contact_map env inits` (last init first,
/// in a fresh `PreEnv`).
pub fn compile_inits(
    dm: bool,
    warning: &mut Warning,
    rescale: Option<f64>,
    cm: &ContactMap,
    env: &Model,
    inits: &[crate::ast::InitStatement<RuleMixture, kappa_terms::raw_mixture::RawMixture, usize>],
) -> KResult<Vec<Init>> {
    let mut preenv = PreEnv::empty(env.domain.sig_decl.clone(), env.domain.counters_info.clone());
    let get_alg = |i: usize| env.get_alg(i);
    let mut out = Vec::with_capacity(inits.len());
    for (_guard, alg, init_t) in inits.iter().rev() {
        if has_mix_vd(&get_alg, &alg.0)? {
            return Err(KappaError::malformed("Initial quantities cannot depend on a number of occurence", &alg.1));
        }
        let alg = match rescale {
            None => alg.clone(),
            Some(r) => (
                AlgExpr::BinAlgOp(
                    kappa_ds::operator::BinAlgOp::Mult,
                    Box::new(alg.clone()),
                    Box::new(alg_expr::float(r)),
                ),
                Loc::dummy(),
            ),
        };
        match init_t {
            InitT::InitMix((raw_mix, _mix_pos)) => {
                let (preenv2, alg2) = compile_alg(dm, None, cm, preenv, &alg)?;
                let fake_rule = Rule {
                    r_mix: Vec::new(),
                    r_created: raw_mix.clone(),
                    r_delta_tokens: Vec::new(),
                    r_rate: alg_expr::const_(Nbr::I(0)),
                    r_un_rate: None,
                    r_edit_style: true,
                };
                let (preenv3, _, mut rules) = rules_of_ast(dm, warning, None, cm, preenv2, 0, &fake_rule)?;
                // An empty `r_mix` always has exactly one disambiguation, so
                // OCaml's "initial mixture %a is partially defined" error
                // (which prints the mixture) is unreachable.
                if rules.len() != 1 {
                    return Err(assert_failure("eval.ml", 538));
                }
                let Some(r) = rules.pop() else { return Err(assert_failure("eval.ml", 538)) };
                out.push((alg2.0, r));
                preenv = preenv3;
            }
            InitT::InitTok(tk_l) => {
                let r_delta_tokens = tk_l.iter().map(|(tk, _)| (alg.clone(), *tk)).collect();
                let fake_rule = Rule {
                    r_mix: Vec::new(),
                    r_created: Vec::new(),
                    r_delta_tokens,
                    r_rate: alg_expr::const_(Nbr::I(0)),
                    r_un_rate: None,
                    r_edit_style: false,
                };
                let (preenv2, _, mut rules) = rules_of_ast(dm, warning, None, cm, preenv, 0, &fake_rule)?;
                if rules.len() != 1 {
                    return Err(assert_failure("eval.ml", 563));
                }
                let Some(r) = rules.pop() else { return Err(assert_failure("eval.ml", 563)) };
                out.push((AlgExpr::Const(Nbr::I(1)), r));
                preenv = preenv2;
            }
        }
    }
    out.reverse();
    Ok(out)
}

/// The result of [`compile`]: the model, `has_tracking`, the initial states.
pub type Compiled = (Model, bool, Vec<Init>);

/// `Eval.compile ~outputs ~pause ~return ~sharing ~debug_mode
/// ~compile_mode_on ?overwrite_init ?overwrite_t0 ?rescale_init sigs
/// counters_info tk_nd contact_map result` (`pause`/`return` are the
/// identity). Warnings go to `warning`, `Data.Log` messages to `log`. With
/// `compile_mode_on`, every ambiguous rule/mixture is printed to
/// `Format.err_formatter` (`ocaml_compat::stdio`) as it is compiled.
#[allow(clippy::too_many_arguments)]
pub fn compile(
    warning: &mut Warning,
    log: &mut Log,
    sharing: SharingLevel,
    debug_mode: bool,
    compile_mode_on: bool,
    overwrite_init: Option<&[crate::ast::InitStatement<RuleMixture, kappa_terms::raw_mixture::RawMixture, usize>]>,
    overwrite_t0: Option<f64>,
    rescale_init: Option<f64>,
    sigs: Rc<Signatures>,
    counters_info: Rc<CountersInfo>,
    tk_nd: &NamedDecls<()>,
    contact_map: &ContactMap,
    result: &CompiledCompil,
) -> KResult<Compiled> {
    kappa_terms::pattern_compiler::with_compile_mode(compile_mode_on, || {
        compile_inner(
            warning,
            log,
            sharing,
            debug_mode,
            overwrite_init,
            overwrite_t0,
            rescale_init,
            sigs,
            counters_info,
            tk_nd,
            contact_map,
            result,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn compile_inner(
    warning: &mut Warning,
    log: &mut Log,
    sharing: SharingLevel,
    debug_mode: bool,
    overwrite_init: Option<&[crate::ast::InitStatement<RuleMixture, kappa_terms::raw_mixture::RawMixture, usize>]>,
    overwrite_t0: Option<f64>,
    rescale_init: Option<f64>,
    sigs: Rc<Signatures>,
    counters_info: Rc<CountersInfo>,
    tk_nd: &NamedDecls<()>,
    contact_map: &ContactMap,
    result: &CompiledCompil,
) -> KResult<Compiled> {
    let dm = debug_mode;
    let cm = contact_map;
    log("+ Building initial simulation conditions...");
    let mut preenv = PreEnv::empty(sigs.clone(), counters_info.clone());
    log("\t -variable declarations");
    let mut alg_a = Vec::with_capacity(result.variables.len());
    for (i, (lbl, ast)) in result.variables.iter().enumerate() {
        let (env2, alg) = compile_alg(dm, Some(RevDep::Alg(i as i64)), cm, preenv, ast)?;
        preenv = env2;
        alg_a.push((lbl.clone(), alg));
    }
    let alg_nd = NamedDecls::create(None, alg_a.clone())?;
    let mut deps = alg_expr::setup_alg_vars_rev_dep(tk_nd.size(), &alg_a)?;
    let in_t0 = deps.in_t.clone();

    log("\t -rules");
    let mut origin = Some(RevDep::Rule(0));
    let mut compiled_rules = Vec::new();
    for (syntax_ref, (_, _guard, (rule, _))) in result.rules.iter().enumerate() {
        let dmach = origin.map(|o| (o, &mut deps));
        let (env2, origin2, cr) = rules_of_ast(dm, warning, dmach, cm, preenv, syntax_ref + 1, rule)?;
        preenv = env2;
        origin = origin2;
        // `List.append cr acc` then `List.rev`: the elementary rules of one
        // ambiguous rule come out in reverse order
        compiled_rules.extend(cr.into_iter().rev());
    }
    if origin.is_none() {
        return Err(KappaError::Failure("The origin of Eval.compile_rules has been lost".into()));
    }

    log("\t -interventions");
    let refs = Refs { algs: &result.variables, rules: &result.rules };
    let (preenv, pert, has_tracking) =
        pert_of_result(dm, warning, overwrite_t0, &refs, &mut deps, cm, preenv, &result.perturbations)?;

    log("\t -observables");
    let (preenv, obs) = obs_of_result(dm, cm, preenv, &in_t0, &deps.out, &result.observables)?;
    log("\t -update_domain construction");
    let (domain, stats) = pattern::finalize(dm, sharing, preenv, cm)?;
    log(&format!("\t {} (sub)observables {} navigation steps", stats.stat_nodes, stats.stat_nav_steps));

    let env = Model {
        filenames: result.filenames.clone(),
        domain: Rc::new(domain),
        tokens: tk_nd.clone(),
        algs: alg_nd,
        observables: obs,
        ast_rules: Rc::clone(&result.rules),
        rules: compiled_rules,
        interventions: pert,
        dependencies_in_time: deps.in_t,
        dependencies_in_event: deps.in_e,
        algs_reverse_dependencies: deps.out,
        tokens_reverse_dependencies: deps.toks_d,
        contact_map: cm.clone(),
        counters_info,
    };

    log("\t -initial conditions");
    let inits = overwrite_init.unwrap_or(&result.init);
    let init_l = compile_inits(dm, warning, rescale_init, cm, &env, inits)?;
    Ok((env, has_tracking, init_l))
}

/// `Eval.compile_modifications_no_track ~debug_mode ~warning
/// ~compile_mode_on contact_map domain l` (the interventions typed at
/// KaSim's toplevel or sent to the simulation agent): the domain and the
/// modifications, in order.
pub fn compile_modifications_no_track(
    dm: bool,
    warning: &mut Warning,
    cm: &ContactMap,
    env: PreEnv,
    l: &[crate::compiled::CompiledModif],
) -> KResult<(PreEnv, Vec<Modification>)> {
    let refs = Refs { algs: &[], rules: &[] };
    let mut env = env;
    let mut effects = Vec::new();
    for m in l {
        env = effects_of_modif(dm, warning, &refs, RevDep::Modif(-1), cm, env, &mut effects, m)?;
    }
    Ok((env, effects))
}
