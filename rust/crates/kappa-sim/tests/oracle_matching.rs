//! Phase 4a gate: `Matching`, `Navigation` (graph part), `Roots`/`Instances`
//! and `Expr_interpreter` vs the oracle's `sitegraph` command on compiled
//! corpus models: random graphs over the model's signature, then for the
//! domain's CCs the roots (`roots_of`), `reconstruct_renaming`,
//! `is_root_of`, `concretize`, step-by-step `imperative_edge_is_valid`,
//! the `observables_from_*` sweep, every rule's rectangular instances
//! through `Matching.reconstruct` (+ `elements_with_types`), then an
//! interleaving of graph mutations with `Instances` updates/queries
//! (incl. seeded random picks and the `mod_connectivity` Hashtbl order) and
//! the evaluation of every variable, observable, rate and perturbation
//! condition. `KAPPA_MATCHING_GRAPHS` = graphs per model (default 3),
//! `KAPPA_MATCHING_FILES` = max files (default all).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use kappa_grammar::driver::Syntax;
use kappa_grammar::pipeline::{compile, Options};
use kappa_terms::model::Model;
use oracle_client::{fbits, skip_requested, Oracle};
use serde_json::{json, Value};
use std::path::PathBuf;

fn rand_nbr(g: &mut SplitMix) -> Value {
    match g.below(4) {
        0 => j_nbr(kappa_ds::nbr::Nbr::I(g.below(20) as i64 - 3)),
        1 => j_nbr(kappa_ds::nbr::Nbr::I64(g.below(9) as i64)),
        _ => j_nbr(kappa_ds::nbr::Nbr::F(g.float() * 50. - 5.)),
    }
}

fn rand_counter(g: &mut SplitMix, nb_rules: usize) -> Value {
    json!({
        "init_t": if g.chance(50) { Value::Null } else { fbits(g.float() * 10.) },
        "init_e": if g.chance(50) { Value::Null } else { json!(g.below(10)) },
        "max_time": if g.chance(50) { Value::Null } else { fbits(g.float() * 100.) },
        "max_event": if g.chance(50) { Value::Null } else { json!(g.below(100)) },
        "plot_period": if g.chance(50) { json!(["DE", g.below(4)]) } else { json!(["DT", fbits(g.float() * 3.)]) },
        "nb_rules": nb_rules.max(1),
    })
}

fn rule_pats(m: &Model, g: &mut SplitMix) -> Vec<usize> {
    if m.rules.is_empty() || g.chance(15) {
        let n = m.domain().domain.len();
        (0..1 + g.below(2)).map(|_| g.below(n.max(1))).collect()
    } else {
        m.rules[g.below(m.rules.len())].connected_components.clone()
    }
}

fn unary_pairs(m: &Model) -> Vec<(usize, usize)> {
    m.rules
        .iter()
        .filter(|r| r.unary_rate.is_some() && r.connected_components.len() >= 2)
        .map(|r| (r.connected_components[0], r.connected_components[1]))
        .collect()
}

fn run_model(o: &mut Oracle, f: &str, m: &Model, g: &mut SplitMix, seed: i64, stats: &mut std::collections::BTreeMap<String, (usize, usize)>) -> usize {
    let sigs = m.signatures();
    let has_cputime = m.to_yojson().map(|j| j.to_compact_string().contains("[Tsim]")).unwrap_or(true);
    let mut ctx = Ctx::new(sigs, Some(m), true, &[seed]);
    let mut rec = Rec { ctx: &mut ctx, ops: Vec::new(), res: Vec::new(), safe: true };
    let npts = m.domain().domain.len();
    // 1. a random graph
    for _ in 0..10 + g.below(40) {
        rec.mutate(g);
    }
    let live: Vec<usize> =
        rec.ctx.g.all_agents_where(|_| Ok(true)).unwrap().as_slice().iter().map(|x| *x as usize).collect();
    let pick = |g: &mut SplitMix| if live.is_empty() { 0 } else { live[g.below(live.len())] };
    // 2. matching
    let ccs: Vec<usize> = if npts <= 40 { (0..npts).collect() } else { (0..40).map(|_| g.below(npts)).collect() };
    for &cc in &ccs {
        let r = rec.emit(json!(["roots_of", cc]));
        let roots: Vec<u64> = r[0][0].as_array().map(|l| l.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
        for x in roots.iter().take(3) {
            rec.emit(json!(["reconstruct_renaming", cc, x]));
        }
        for _ in 0..2 {
            let a = pick(g);
            let ty = rec.ctx.g.get_sort(a).unwrap_or(0);
            rec.emit(json!(["is_root_of", a, ty, cc]));
            rec.emit(json!(["concretize", a, ty, cc]));
            rec.emit(json!(["check_edges", cc, a, ty]));
        }
    }
    rec.emit(json!(["obs_sweep"]));
    for r in 0..m.rules.len().min(25) {
        rec.emit(json!(["rule_instances", r, 30]));
    }
    // 3. instances
    if npts <= 400 {
        for cc in 0..npts {
            rec.emit(json!(["incorporate", cc]));
        }
    }
    let upairs = unary_pairs(m);
    for _ in 0..40 {
        match g.below(12) {
            0..=2 => {
                rec.mutate(g);
                rec.emit(json!(["apply_last"]));
            }
            3 | 4 => {
                let live: Vec<usize> =
                    rec.ctx.g.all_agents_where(|_| Ok(true)).map(|c| c.as_slice().iter().map(|x| *x as usize).collect()).unwrap_or_default();
                let root = if live.is_empty() { 0 } else { live[g.below(live.len())] };
                let p = if !upairs.is_empty() && g.chance(50) {
                    let (a, b) = upairs[g.below(upairs.len())];
                    if g.chance(50) { a } else { b }
                } else {
                    g.below(npts.max(1))
                };
                rec.emit(json!(["update_roots", g.chance(60), p, root]));
            }
            5 => {
                let pats = rule_pats(m, g);
                let n = rec.ctx.insts.as_ref().unwrap().number_of_instances(&pats);
                rec.emit(json!(["number", pats]));
                rec.emit(json!(["fold_picked", pats]));
                if (0..2000).contains(&n) {
                    let excp = if g.chance(30) && !pats.is_empty() { json!([pats[0], pick(g)]) } else { Value::Null };
                    rec.emit(json!(["fold_instances", pats, excp]));
                }
            }
            6 | 7 => {
                let (p1, p2) = if !upairs.is_empty() && g.chance(80) {
                    upairs[g.below(upairs.len())]
                } else {
                    (g.below(npts.max(1)), g.below(npts.max(1)))
                };
                let a = pick(g);
                let cc = rec.ctx.g.get_connected_component(a).ok().flatten().unwrap_or(a);
                rec.emit(json!(["unary_count", p1, p2, cc]));
                rec.emit(json!(["pick_unary", p1, p2, cc]));
                rec.emit(json!(["fold_unary", p1, p2]));
                rec.emit(json!(["of_unary", p1]));
            }
            8 => {
                let p = g.below(npts.max(1));
                rec.emit(json!(["of_pattern", p]));
                rec.emit(json!(["is_valid", p, pick(g)]));
            }
            9 => {
                rec.emit(json!(["mod_conn"]));
                rec.emit(json!(["rng"]));
            }
            _ => {
                let toks: Vec<Value> = (0..m.tokens.size()).map(|_| rand_nbr(g)).collect();
                rec.emit(json!(["set_tokens", toks]));
                rec.emit(json!(["set_counter", rand_counter(g, m.rules.len())]));
                if g.chance(50) {
                    rec.emit(json!(["counter_op", ["advance", fbits(g.float())]]));
                    rec.emit(json!(["counter_op", ["constructive", 0]]));
                }
                let t = if g.chance(50) { Value::Null } else { fbits(g.float() * 20.) };
                rec.emit(json!(["eval_all", t]));
            }
        }
    }
    let files = vec![f.to_string()];
    let req = json!({"cmd": "sitegraph", "syntax": 4, "files": files, "ccs": true, "seed": [seed], "ops": rec.ops});
    let ans = o.call(&req).unwrap();
    if has_cputime {
        // `[Tsim]` (Sys.time) differs by nature: drop eval_all results
        let mut ans = ans.clone();
        for (k, op) in rec.ops.iter().enumerate() {
            if op[0] == "eval_all" {
                ans["results"][k] = rec.res[k].clone();
            }
        }
        compare(&format!("{f} seed {seed}"), &rec.ops, &rec.res, &ans);
    } else {
        compare(&format!("{f} seed {seed}"), &rec.ops, &rec.res, &ans);
    }
    for (op, r) in rec.ops.iter().zip(rec.res.iter()) {
        let e = stats.entry(op[0].as_str().unwrap().to_string()).or_default();
        e.0 += 1;
        let v = &r[0];
        let interesting = v.as_array().is_some_and(|a| a.len() == 1)
            && !v[0].is_null()
            && v[0] != json!([])
            && v[0] != json!(false)
            && v[0] != json!(0);
        if interesting {
            e.1 += 1;
        }
    }
    rec.ops.len()
}

/// A model without `%agent` (and `%token`) lines that uses counters (UB-11).
fn implicit_counters(f: &str) -> bool {
    use kappa_grammar::ast::{ParametricAgent, Site};
    let Ok(c) = kappa_grammar::driver::parse_files_compil(Syntax::V4, &[f.to_string()]) else { return false };
    if !c.signatures.is_empty() || !c.tokens.is_empty() {
        return false;
    }
    kappa_grammar::ast::infer_agent_signatures(c).signatures.iter().any(|a| {
        matches!(a, ParametricAgent::Present(_, sites, _) if sites.iter().any(|s| matches!(s, Site::Counter(_))))
    })
}

#[test]
fn matching_instances_expr_match_ocaml_on_corpus() {
    if skip_requested() {
        return;
    }
    let graphs: usize = std::env::var("KAPPA_MATCHING_GRAPHS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let max_files: usize = std::env::var("KAPPA_MATCHING_FILES").ok().and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    // UB-11 (counters compiler): the patched kappa_oracle of
    // $KNOWN_DIFFS_PATCHED_BIN when it holds the fix; without it, the models
    // whose counter signature is inferred (no %agent line) are skipped: the
    // unpatched OCaml crashes on some that Rust compiles (KaSim's own
    // snapshots of counter models)
    let ub11 = std::env::var_os("KNOWN_DIFFS_PATCHED_BIN")
        .map(PathBuf::from)
        .filter(|d| {
            d.join("kappa_oracle").exists()
                && std::fs::read_to_string(d.join("PATCHES")).is_ok_and(|p| p.lines().any(|l| l.trim() == "UB-11"))
        })
        .map(|d| d.join("kappa_oracle"));
    let mut o = match &ub11 {
        Some(p) => Oracle::spawn_path(p.clone()).unwrap(),
        None => Oracle::spawn().unwrap(),
    };
    let mut n_ub11 = 0;
    let mut g = SplitMix(0x4b);
    let (mut nfiles, mut nruns, mut nops) = (0, 0, 0);
    let mut stats = Default::default();
    for f in corpus() {
        if nfiles >= max_files {
            break;
        }
        // the 3 generated counter_perturbation files are huge (> 2000 rules)
        if std::fs::metadata(&f).map(|m| m.len() > 200_000).unwrap_or(true) {
            continue;
        }
        let st = compile(std::slice::from_ref(&f), &Options::new(Syntax::V4));
        let Some(m) = st.model else { continue };
        if st.error.is_some() {
            continue;
        }
        if ub11.is_none() && implicit_counters(&f) {
            n_ub11 += 1;
            continue;
        }
        nfiles += 1;
        for k in 0..graphs {
            nops += run_model(&mut o, &f, &m, &mut g, (nfiles * 10 + k) as i64, &mut stats);
            nruns += 1;
        }
    }
    eprintln!(
        "matching: {nfiles} models, {nruns} graphs, {nops} ops ({n_ub11} implicit counter models skipped: no patched oracle with UB-11); (ops, non-trivial results): {stats:?}"
    );
}
