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
    pub ast_rules: Vec<RuleWithLabelAndGuard>,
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

/// `Array.map (fun (x, y) -> Loc.annot_with_dummy x, y) nd.decls`
fn dummy_named(nd: &NamedDecls<Annoted<PAlgExpr>>) -> Vec<(Annoted<String>, Annoted<PAlgExpr>)> {
    nd.decls().iter().map(|(n, v)| ((n.clone(), Loc::dummy()), v.clone())).collect()
}
