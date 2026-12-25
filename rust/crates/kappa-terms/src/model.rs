//! Port of `Model` (core/term/model.ml): the compiled model, its JSON
//! writer, `overwrite_vars` and `propagate_constant`.
//!
//! **Evaluation order reproduced** in `propagate_constant` (warnings are
//! observable): the variables in index order (each one sees the already
//! propagated earlier ones: OCaml mutates the array it reads), then the
//! record fields right to left: interventions, rules, observables.

use crate::alg_expr::{Propagate, Warning};
use crate::contact_map::{self, ContactMap};
use crate::counters_info::CountersInfo;
use crate::lkappa::{self, Guard, Rule};
use crate::pattern::{depset_to_yojson, DepSet, Env};
use crate::primitives::{self, ElementaryRule, PAlgExpr, Perturbation};
use kappa_ds::error::KResult;
use kappa_ds::json::Json;
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::named_decls::NamedDecls;
use kappa_sitegraph::signature::Signatures;
use std::rc::Rc;

/// `Model.rule_with_label_and_guard`.
pub type RuleWithLabelAndGuard = (Option<Annoted<String>>, Option<Guard<String>>, Annoted<Rule>);

/// `Model.t`.
#[derive(Debug, Clone)]
pub struct Model {
    pub filenames: Vec<String>,
    pub domain: Rc<Env>,
    pub tokens: NamedDecls<()>,
    pub algs: NamedDecls<Annoted<PAlgExpr>>,
    pub observables: Vec<Annoted<PAlgExpr>>,
    /// shared with the compiled compil, as in OCaml
    pub ast_rules: Rc<[RuleWithLabelAndGuard]>,
    pub rules: Vec<ElementaryRule>,
    pub interventions: Vec<Perturbation>,
    pub dependencies_in_time: DepSet,
    pub dependencies_in_event: DepSet,
    pub algs_reverse_dependencies: Vec<DepSet>,
    pub tokens_reverse_dependencies: Vec<DepSet>,
    pub contact_map: ContactMap,
    pub counters_info: Rc<CountersInfo>,
}

impl Model {
    pub fn domain(&self) -> &Env {
        &self.domain
    }

    pub fn signatures(&self) -> &Signatures {
        self.domain.signatures()
    }

    pub fn counters_info(&self) -> &CountersInfo {
        &self.counters_info
    }

    /// `Model.get_alg env i`
    pub fn get_alg(&self, i: usize) -> KResult<&PAlgExpr> {
        Ok(&self.algs.elt_val(i)?.0)
    }

    /// `unary_patterns env`: the two CCs of every rule with a unary rate
    /// (`connected_components.(0)` and `.(1)`).
    pub fn unary_patterns(&self) -> KResult<kappa_ds::set::Set<crate::pattern::Id>> {
        let mut acc = kappa_ds::set::Set::empty();
        for r in &self.rules {
            if r.unary_rate.is_some() {
                let c1 = *r.connected_components.get(1).ok_or_else(kappa_ds::error::KappaError::index_out_of_bounds)?;
                let c0 = *r.connected_components.first().ok_or_else(kappa_ds::error::KappaError::index_out_of_bounds)?;
                acc = acc.add(c1).add(c0);
            }
        }
        Ok(acc)
    }

    pub fn nb_rules(&self) -> usize {
        self.rules.len()
    }

    /// `Model.overwrite_vars alg_overwrite env`: variables get dummy
    /// locations, then the overwritten ones their new value.
    pub fn overwrite_vars(&self, alg_overwrite: &[(usize, PAlgExpr)]) -> KResult<Model> {
        let mut algs = dummy_named(&self.algs);
        for (i, v) in alg_overwrite {
            kappa_ds::error::get(&algs, *i)?;
            algs[*i].1 = (v.clone(), Loc::dummy());
        }
        Ok(Model { algs: NamedDecls::create(None, algs)?, ..self.clone() })
    }

    /// `Model.propagate_constant ~warning ?max_time ?max_events
    /// ~updated_vars ~alg_overwrite x`.
    pub fn propagate_constant(
        &self,
        warning: &mut Warning,
        max_time: Option<f64>,
        max_events: Option<i64>,
        updated_vars: &[usize],
        alg_overwrite: &[(usize, PAlgExpr)],
    ) -> KResult<Model> {
        let mut algs = dummy_named(&self.algs);
        for (i, v) in alg_overwrite {
            kappa_ds::error::get(&algs, *i)?;
            algs[*i].1 = (v.clone(), Loc::dummy());
        }
        for i in 0..algs.len() {
            let v = Propagate { warning: &mut *warning, max_time, max_events, updated_vars, vars: &algs }
                .alg(&algs[i].1)?;
            algs[i].1 = v;
        }
        let mut p = Propagate { warning, max_time, max_events, updated_vars, vars: &algs };
        let mut interventions = Vec::with_capacity(self.interventions.len());
        for x in &self.interventions {
            let pp = std::cell::RefCell::new(&mut p);
            let mut fa = |e: &Annoted<PAlgExpr>| pp.borrow_mut().alg(e);
            let pb = &pp;
            let mut fb = |e: &Annoted<primitives::PBoolExpr>| pb.borrow_mut().bool_(e);
            interventions.push(primitives::map_expr_perturbation(&mut fa, &mut fb, x)?);
        }
        let mut rules = Vec::with_capacity(self.rules.len());
        for r in &self.rules {
            rules.push(primitives::map_expr_rule(&mut |e| p.alg(e), r)?);
        }
        let mut observables = Vec::with_capacity(self.observables.len());
        for o in &self.observables {
            observables.push(p.alg(o)?);
        }
        Ok(Model {
            algs: NamedDecls::create(None, algs)?,
            observables,
            rules,
            interventions,
            ..self.clone()
        })
    }

    /// `Model.to_yojson`.
    pub fn to_yojson(&self) -> KResult<Json> {
        let mut files = vec![String::new()];
        files.extend(self.filenames.iter().cloned());
        let fs = &files;
        let alg = |e: &PAlgExpr| primitives::alg_expr_to_yojson(fs, e);
        Ok(Json::assoc(vec![
            ("filenames", Json::List(files.iter().map(|s| Json::str(s.as_str())).collect())),
            ("update", self.domain.to_yojson()?),
            ("tokens", self.tokens.to_json(|()| Json::Null)),
            ("algs", self.algs.to_json(|(x, _)| alg(x))),
            ("observables", Json::List(self.observables.iter().map(|(x, _)| alg(x)).collect())),
            (
                "ast_rules",
                Json::List(
                    self.ast_rules
                        .iter()
                        .map(|(n, guard, (r, _))| {
                            Json::List(vec![
                                match n {
                                    None => Json::Null,
                                    Some((n, _)) => Json::str(n.as_str()),
                                },
                                lkappa::rule_to_json(fs, guard, r),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "elementary_rules",
                Json::List(self.rules.iter().map(|r| primitives::rule_to_yojson(fs, r)).collect()),
            ),
            ("contact_map", contact_map::to_yojson(&self.contact_map)),
            (
                "interventions",
                Json::List(self.interventions.iter().map(|p| primitives::perturbation_to_yojson(fs, p)).collect()),
            ),
            ("dependencies_in_time", depset_to_yojson(&self.dependencies_in_time)),
            ("dependencies_in_event", depset_to_yojson(&self.dependencies_in_event)),
            (
                "algs_reverse_dependencies",
                Json::List(self.algs_reverse_dependencies.iter().map(depset_to_yojson).collect()),
            ),
            (
                "tokens_reverse_dependencies",
                Json::List(self.tokens_reverse_dependencies.iter().map(depset_to_yojson).collect()),
            ),
        ]))
    }
}

impl Model {
    /// `Model.of_yojson`. OCaml's order: `filenames`, `domain` (read once
    /// for the `counters_info` fallback), then the record fields in reverse
    /// order of the type definition (`counters_info`, `contact_map`, ...,
    /// `domain` again, `filenames`); `Not_found` anywhere inside becomes
    /// `Type_error ("Not a correct environment", x)`, a `Failure`,
    /// `Invalid_argument` or `Malformed_Decl` (e.g. an out-of-range file
    /// index, duplicate alg names) `Type_error ("Not a correct environment:
    /// <msg>", x)`, an empty `filenames` `Type_error ("Empty filenames", x)`
    /// (UB-32: upstream lets these escape); other errors (e.g.
    /// `Assert_failure`) escape.
    pub fn of_yojson(x: &Json) -> kappa_ds::json_read::JResult<Model> {
        use crate::pattern::depset_of_yojson;
        use kappa_ds::json_read::{
            assoc_nf, catch_nf, exn_message, member, to_array, to_string, type_error, NOT_FOUND,
        };
        const MSG: &str = "Not a correct environment";
        let l = match x {
            Json::Assoc(l) if l.len() == 13 => l,
            x => return Err(type_error(MSG, x)),
        };
        let nf = || NOT_FOUND.to_string();
        let r = (|| {
            let filenames: Vec<String> = to_array(assoc_nf(l, "filenames")?, to_string)?;
            let names: Vec<Rc<str>> = filenames.iter().map(|s| Rc::from(s.as_str())).collect();
            let names = &names[..];
            // `Env::of_yojson` reports a missing "signatures" as a bare "Not_found"
            let domain =
                Env::of_yojson(assoc_nf(l, "update")?).map_err(|e| if e == "Not_found" { nf() } else { e })?;
            let counters_info = match assoc_nf(l, "counters_info")
                .and_then(|c| crate::counters_info::of_yojson(names, c))
            {
                Ok(c) => Rc::new(c),
                Err(e) if e == NOT_FOUND => Rc::new(domain.counters_info().clone()),
                Err(e) => return Err(e),
            };
            let contact_map = contact_map::of_yojson(assoc_nf(l, "contact_map")?)?;
            let tokens_reverse_dependencies = to_array(member("tokens_reverse_dependencies", x)?, depset_of_yojson)?;
            let algs_reverse_dependencies = to_array(member("algs_reverse_dependencies", x)?, depset_of_yojson)?;
            let dependencies_in_event = depset_of_yojson(member("dependencies_in_event", x)?)?;
            let dependencies_in_time = depset_of_yojson(member("dependencies_in_time", x)?)?;
            let interventions =
                to_array(member("interventions", x)?, |p| primitives::perturbation_of_yojson(names, p))?;
            let rules = match assoc_nf(l, "elementary_rules")? {
                Json::List(o) => o.iter().map(|r| primitives::rule_of_yojson(names, r)).collect::<Result<Vec<_>, _>>()?,
                _ => return Err(nf()),
            };
            let ast_rules = match assoc_nf(l, "ast_rules")? {
                Json::List(o) => o
                    .iter()
                    .map(|r| match r {
                        Json::List(p) => match p.as_slice() {
                            [Json::Null, r] => {
                                let (guard, rule) = lkappa::rule_of_json(names, r)?;
                                Ok((None, guard, (rule, Loc::dummy())))
                            }
                            [Json::String(n), r] => {
                                let (guard, rule) = lkappa::rule_of_json(names, r)?;
                                Ok((Some((n.clone(), Loc::dummy())), guard, (rule, Loc::dummy())))
                            }
                            _ => Err(nf()),
                        },
                        _ => Err(nf()),
                    })
                    .collect::<Result<Vec<_>, _>>()?
                    .into(),
                Json::Null => Rc::from(Vec::new()),
                _ => return Err(nf()),
            };
            let alg = |y: &Json| primitives::alg_expr_of_yojson(names, y).map(|e| (e, Loc::dummy()));
            let observables = match assoc_nf(l, "observables")? {
                Json::List(o) => o.iter().map(alg).collect::<Result<Vec<_>, _>>()?,
                Json::Null => Vec::new(),
                _ => return Err(nf()),
            };
            let algs = NamedDecls::of_json(assoc_nf(l, "algs")?, alg)?;
            let tokens = NamedDecls::of_json(assoc_nf(l, "tokens")?, |_| Ok(()))?;
            // `domain` is read a second time: same result
            let filenames = match filenames.split_first() {
                Some((_, tl)) => tl.to_vec(),
                None => return Err(type_error("Empty filenames", x)),
            };
            Ok(Model {
                filenames,
                domain: Rc::new(domain),
                tokens,
                algs,
                observables,
                ast_rules,
                rules,
                interventions,
                dependencies_in_time,
                dependencies_in_event,
                algs_reverse_dependencies,
                tokens_reverse_dependencies,
                contact_map,
                counters_info,
            })
        })();
        let r = r.map_err(|e| match exn_message(&e) {
            Some(m) => type_error(&format!("{MSG}: {m}"), x),
            None => e,
        });
        catch_nf(r, MSG, x)
    }
}

/// `Array.map (fun (x, y) -> Loc.annot_with_dummy x, y) nd.decls`
fn dummy_named(nd: &NamedDecls<Annoted<PAlgExpr>>) -> Vec<(Annoted<String>, Annoted<PAlgExpr>)> {
    nd.decls().iter().map(|(n, v)| ((n.clone(), Loc::dummy()), v.clone())).collect()
}

// ---------------------------------------------------------------------------
// Printers (`Model.print_*`)
// ---------------------------------------------------------------------------

use ocaml_compat::format::{BoxType, Formatter};

/// `Tools.not_an_id s`: names that must be quoted.
pub fn not_an_id(s: &str) -> bool {
    let b = ocaml_compat::ostr::to_bytes(s);
    if b.is_empty() {
        return true;
    }
    let i = b[0];
    if !(65..=122).contains(&i) || (i > 90 && (i != 95 || b.len() == 1) && i < 97) {
        return true;
    }
    b.iter().any(|&i| !(48..=122).contains(&i) || (i > 57 && (i < 65 || (i > 90 && i != 95 && i < 97))))
}

/// `Model.print_agent ?env f i`
pub fn print_agent(f: &mut Formatter, env: Option<&Model>, i: usize) -> KResult<()> {
    match env {
        None => {
            f.print_string(format!("__agent_{i}"));
            Ok(())
        }
        Some(env) => env.signatures().print_agent(f, i),
    }
}

/// `Model.print_alg ?env f id`
pub fn print_alg(f: &mut Formatter, env: Option<&Model>, id: usize) -> KResult<()> {
    match env {
        None => f.print_string(format!("__alg_{id}")),
        Some(env) => {
            let name = env.algs.elt_name(id)?;
            let special = not_an_id(name);
            if special {
                f.print_string("'");
            }
            f.print_string(name);
            if special {
                f.print_string("'");
            }
        }
    }
    Ok(())
}

/// `Model.print_token ?env f id`
pub fn print_token(f: &mut Formatter, env: Option<&Model>, id: usize) -> KResult<()> {
    match env {
        None => f.print_string(format!("__token_{id}")),
        Some(env) => {
            let n = env.tokens.elt_name(id)?;
            f.print_string(n);
        }
    }
    Ok(())
}

/// `Model.print_ast_rule ~noCounters ?env f i`
pub fn print_ast_rule(f: &mut Formatter, no_counters: bool, env: Option<&Model>, i: usize) -> KResult<()> {
    let Some(env) = env else {
        f.print_string(format!("__ast_rule_{i}"));
        return Ok(());
    };
    if i == 0 {
        f.print_string("Interventions");
        return Ok(());
    }
    match kappa_ds::error::get(&env.ast_rules, i - 1)? {
        (Some((na, _)), _, _) => {
            f.print_string(na);
            Ok(())
        }
        (None, guard, (r, _)) => {
            let pt = |f: &mut Formatter, t: &usize| print_token(f, Some(env), *t);
            let pv = |f: &mut Formatter, t: &usize| print_alg(f, Some(env), *t);
            lkappa::print_rule(f, no_counters, false, env.signatures(), env.counters_info(), &pt, &pv, guard, r)
        }
    }
}

/// `Model.print_rule ~noCounters ?env f id`
pub fn print_rule(f: &mut Formatter, no_counters: bool, env: Option<&Model>, id: usize) -> KResult<()> {
    match env {
        None => {
            f.print_string(format!("__rule_{id}"));
            Ok(())
        }
        Some(e) => {
            let sr = kappa_ds::error::get(&e.rules, id)?.syntactic_rule;
            print_ast_rule(f, no_counters, env, sr)
        }
    }
}

/// `Pp.array ?trailing pr_sep pr_el f a`: the trailing printer is only
/// called after the last of at least two elements.
pub fn pp_array<T>(
    f: &mut Formatter,
    a: &[T],
    sep: &dyn Fn(&mut Formatter),
    trailing: Option<&dyn Fn(&mut Formatter)>,
    pr: &mut dyn FnMut(&mut Formatter, usize, &T) -> KResult<()>,
) -> KResult<()> {
    for (i, x) in a.iter().enumerate() {
        pr(f, i, x)?;
        if i + 1 < a.len() {
            sep(f);
        } else if i > 0 {
            if let Some(t) = trailing {
                t(f);
            }
        }
    }
    Ok(())
}

fn space(f: &mut Formatter) {
    f.print_space();
}

/// A printer of model items that needs the model (`pr_alg env`, ...).
pub type EnvPr<'a, T> = &'a dyn Fn(&mut Formatter, &Model, &T) -> KResult<()>;

/// `Model.print_kappa ~noCounters pr_alg ?pr_rule pr_pert f env`
pub fn print_kappa(
    f: &mut Formatter,
    no_counters: bool,
    pr_alg: EnvPr<PAlgExpr>,
    pr_rule: Option<EnvPr<ElementaryRule>>,
    pr_pert: EnvPr<Perturbation>,
    env: &Model,
) -> KResult<()> {
    let sigs = env.signatures();
    let counters_info = env.counters_info();
    f.open_box_gen(0, BoxType::VBox);
    contact_map::print_kappa(f, no_counters, sigs, &env.contact_map)?;
    f.print_cut();
    pp_array(f, env.tokens.decls(), &space, None, &mut |f, _, (n, ())| {
        f.print_string(format!("%token: {n}"));
        Ok(())
    })?;
    if !env.tokens.decls().is_empty() {
        f.print_space();
    }
    f.print_cut();
    pp_array(f, env.algs.decls(), &space, None, &mut |f, i, (n, (e, _))| {
        f.open_box_gen(0, BoxType::HBox);
        f.print_string(format!("%var:/*{i}*/ '{n}' "));
        pr_alg(f, env, e)?;
        f.close_box();
        Ok(())
    })?;
    if !env.algs.decls().is_empty() {
        f.print_space();
    }
    pp_array(f, &env.observables, &space, Some(&space), &mut |f, _, (e, _)| {
        f.open_box_gen(0, BoxType::HBox);
        f.print_string("%plot: ");
        pr_alg(f, env, e)?;
        f.close_box();
        Ok(())
    })?;
    f.print_cut();
    match pr_rule {
        None => {
            let pt = |f: &mut Formatter, t: &usize| print_token(f, Some(env), *t);
            let pv = |f: &mut Formatter, t: &usize| print_alg(f, Some(env), *t);
            pp_array(f, &env.ast_rules, &space, Some(&space), &mut |f, _, (na, guard, (e, _))| {
                if let Some((na, _)) = na {
                    f.print_string(format!("'{na}' "));
                }
                lkappa::print_rule(f, no_counters, true, sigs, counters_info, &pt, &pv, guard, e)
            })?;
        }
        Some(pr_rule) => {
            pp_array(f, &env.rules, &space, Some(&space), &mut |f, _, r| {
                f.open_box(2);
                pr_rule(f, env, r)?;
                f.close_box();
                Ok(())
            })?;
        }
    }
    if !env.interventions.is_empty() {
        f.print_space();
    }
    pp_array(f, &env.interventions, &space, None, &mut |f, i, p| {
        f.open_box_gen(0, BoxType::HBox);
        f.print_string(format!("/*{i}*/"));
        pr_pert(f, env, p)?;
        f.close_box();
        Ok(())
    })?;
    f.close_box();
    Ok(())
}

/// `Model.print ~noCounters pr_alg pr_rule pr_pert f env`
pub fn print(
    f: &mut Formatter,
    no_counters: bool,
    pr_alg: EnvPr<PAlgExpr>,
    pr_rule: EnvPr<ElementaryRule>,
    pr_pert: EnvPr<Perturbation>,
    env: &Model,
) -> KResult<()> {
    print_kappa(f, no_counters, pr_alg, None, pr_pert, env)?;
    f.print_cut();
    f.open_box_gen(0, BoxType::VBox);
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("Rules:");
    f.print_cut();
    pp_array(f, &env.rules, &space, None, &mut |f, i, r| {
        f.open_box(2);
        f.print_string(format!("{i}:"));
        f.print_space();
        pr_rule(f, env, r)?;
        f.close_box();
        Ok(())
    })?;
    f.close_box();
    f.close_box();
    Ok(())
}

/// `Model.nb_syntactic_rules`
impl Model {
    pub fn nb_syntactic_rules(&self) -> usize {
        self.ast_rules.len()
    }
}

/// The `TPr` printers of tokens and variables of a model.
pub fn token_printer(env: Option<&Model>) -> impl Fn(&mut Formatter, &usize) -> KResult<()> + '_ {
    move |f: &mut Formatter, t: &usize| print_token(f, env, *t)
}

/// See [`token_printer`].
pub fn alg_printer(env: Option<&Model>) -> impl Fn(&mut Formatter, &usize) -> KResult<()> + '_ {
    move |f: &mut Formatter, t: &usize| print_alg(f, env, *t)
}
