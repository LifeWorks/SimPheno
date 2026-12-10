//! Port of `Kappa_printer` (core/term/kappa_printer.ml): printers of
//! compiled model items, plus `Primitives.Transformation.print` and the
//! `Matching.Agent` printers it uses.
//!
//! Every printer may raise (name lookups), as in OCaml; what was printed
//! before the exception stays in the formatter.

use crate::alg_expr::{try_print, try_print_bool};
use crate::lkappa;
use crate::matching::Place;
use crate::model::{self, Model};
use crate::pattern::{self, Id};
use crate::pattern_compiler::lkappa_of_elementary_rule;
use crate::primitives::transformation::Transformation;
use crate::primitives::{DinKind, ElementaryRule, Modification, PAlgExpr, PBoolExpr, PPrintExpr, Perturbation, PrintExpr};
use crate::raw_mixture;
use kappa_ds::error::KResult;
use kappa_ds::nbr::Nbr;
use kappa_sitegraph::signature::Signatures;
use ocaml_compat::format::{BoxType, Formatter};

fn comma(f: &mut Formatter) {
    f.print_string(",");
    f.print_space();
}

/// `Pp.colon`
fn colon(f: &mut Formatter) {
    f.print_string(";");
    f.print_space();
}

/// `cc_mix ~noCounters ?env f mix`
pub fn cc_mix(f: &mut Formatter, no_counters: bool, env: Option<&Model>, mix: &[Vec<Id>]) -> KResult<()> {
    let domain = env.map(|e| e.domain());
    if mix.is_empty() {
        f.print_string("0");
        return Ok(());
    }
    for (k, ccs) in mix.iter().enumerate() {
        if k > 0 {
            f.print_string(" +");
            f.print_space();
        }
        for (i, cc) in ccs.iter().enumerate() {
            if i > 0 {
                f.print_string("*");
            }
            f.print_string("|");
            pattern::print(f, no_counters, domain, false, *cc)?;
            f.print_string("|");
        }
    }
    Ok(())
}

/// `alg_expr ~noCounters ?env f e`
pub fn alg_expr(f: &mut Formatter, no_counters: bool, env: Option<&Model>, e: &PAlgExpr) -> KResult<()> {
    let pm = |f: &mut Formatter, m: &Vec<Vec<Id>>| cc_mix(f, no_counters, env, m);
    let pt = model::token_printer(env);
    let pv = model::alg_printer(env);
    try_print(&pm, &pt, &pv, f, e)
}

/// `bool_expr ~noCounters ?env f e` (tokens are printed `|t|` by this
/// printer *and* by `Alg_expr.print`, hence `||t||`).
pub fn bool_expr(f: &mut Formatter, no_counters: bool, env: Option<&Model>, e: &PBoolExpr) -> KResult<()> {
    let pm = |f: &mut Formatter, m: &Vec<Vec<Id>>| cc_mix(f, no_counters, env, m);
    let pt = |f: &mut Formatter, i: &usize| -> KResult<()> {
        f.print_string("|");
        model::print_token(f, env, *i)?;
        f.print_string("|");
        Ok(())
    };
    let pv = model::alg_printer(env);
    try_print_bool(&pm, &pt, &pv, f, e)
}

/// `print_expr ~noCounters ?env f e`
pub fn print_expr(f: &mut Formatter, no_counters: bool, env: Option<&Model>, e: &[PPrintExpr]) -> KResult<()> {
    match e {
        [] => Ok(()),
        [PrintExpr::StrPexpr((s, _))] => {
            f.print_string(format!("\"{s}\""));
            Ok(())
        }
        _ => {
            f.print_string("(");
            for (k, x) in e.iter().enumerate() {
                if k > 0 {
                    f.print_string(".");
                }
                match x {
                    PrintExpr::StrPexpr((s, _)) => f.print_string(format!("\"{s}\"")),
                    PrintExpr::AlgPexpr((a, _)) => alg_expr(f, no_counters, env, a)?,
                }
            }
            f.print_string(")");
            Ok(())
        }
    }
}

/// `print_expr_val alg_val f e`
pub fn print_expr_val(
    f: &mut Formatter,
    alg_val: &mut dyn FnMut(&PAlgExpr) -> KResult<Nbr>,
    e: &[PPrintExpr],
) -> KResult<()> {
    for (k, x) in e.iter().enumerate() {
        if k > 0 {
            f.print_cut();
        }
        match x {
            PrintExpr::StrPexpr((s, _)) => f.print_string(s),
            PrintExpr::AlgPexpr((a, _)) => {
                let v = alg_val(a)?;
                f.print_string(v.to_ocaml_string());
            }
        }
    }
    Ok(())
}

fn unary_rate(
    f: &mut Formatter,
    no_counters: bool,
    env: Option<&Model>,
    u: &Option<(kappa_ds::loc::Annoted<PAlgExpr>, Option<PAlgExpr>)>,
) -> KResult<()> {
    if let Some(((rate, _), dist)) = u {
        f.print_string(" {");
        alg_expr(f, no_counters, env, rate)?;
        if let Some(md) = dist {
            // `Pp.option` (with_space defaults to true)
            f.print_space();
            f.print_string(":");
            alg_expr(f, no_counters, env, md)?;
        }
        f.print_string("}");
    }
    Ok(())
}

/// `decompiled_rule ~noCounters ~full env f r`
pub fn decompiled_rule(f: &mut Formatter, no_counters: bool, full: bool, env: &Model, r: &ElementaryRule) -> KResult<()> {
    let sigs = env.signatures();
    let counters_info = env.counters_info();
    let (r_mix, r_created) = lkappa_of_elementary_rule(sigs, env.domain(), r)?;
    lkappa::print_rule_mixture(f, no_counters, sigs, counters_info, false, &r_created, &r_mix)?;
    raw_mixture::print(f, no_counters, true, !r_mix.is_empty(), Some(sigs), Some(counters_info), &r_created)?;
    if !r.delta_tokens.is_empty() {
        f.print_string("|");
        f.print_space();
    }
    for (k, ((va, _), tok)) in r.delta_tokens.iter().enumerate() {
        if k > 0 {
            comma(f);
        }
        alg_expr(f, no_counters, Some(env), va)?;
        f.print_string(" ");
        model::print_token(f, Some(env), *tok)?;
    }
    if full {
        f.print_space();
        f.print_string("@ ");
        alg_expr(f, no_counters, Some(env), &r.rate.0)?;
        unary_rate(f, no_counters, Some(env), &r.unary_rate)?;
    }
    Ok(())
}

// ---- Matching.Agent / Agent printers (place of a transformation) ----

fn place_print(f: &mut Formatter, sigs: Option<&Signatures>, p: &Place) -> KResult<()> {
    match p {
        Place::Existing((id, ty), cc) => {
            // Agent.print ?sigs ~with_id:true
            match sigs {
                Some(sigs) => {
                    sigs.print_agent(f, *ty)?;
                    f.print_string(format!("/*{id}*/"));
                }
                None => f.print_string(format!("n{id}")),
            }
            f.print_string(format!("/*{cc}*/"));
        }
        Place::Fresh(ty, i) => {
            match sigs {
                None => f.print_int(*ty as i64),
                Some(sigs) => sigs.print_agent(f, *ty)?,
            }
            f.print_string("/*");
            f.print_string("\u{3bd}");
            f.print_string(format!(" {i}*/"));
        }
    }
    Ok(())
}

fn place_print_site(f: &mut Formatter, sigs: Option<&Signatures>, p: &Place, site: usize) -> KResult<()> {
    match (p, sigs) {
        (Place::Existing((id, _), _), None) => f.print_string(format!("n{id}s{site}")),
        (Place::Existing((_, ty), _), Some(sigs)) | (Place::Fresh(ty, _), Some(sigs)) => sigs.print_site(f, *ty, site)?,
        (Place::Fresh(..), None) => f.print_int(site as i64),
    }
    Ok(())
}

fn place_print_internal(f: &mut Formatter, sigs: Option<&Signatures>, p: &Place, site: usize, id: usize) -> KResult<()> {
    match (p, sigs) {
        (Place::Existing((n, _), _), None) => f.print_string(format!("n{n}s{site}~{id}")),
        (Place::Existing((_, ty), _), Some(sigs)) | (Place::Fresh(ty, _), Some(sigs)) => {
            sigs.print_site_internal_state(f, *ty, site, Some(id))?
        }
        (Place::Fresh(..), None) => f.print_string(format!("{site}~{id}")),
    }
    Ok(())
}

/// `Primitives.Transformation.print ?sigs f t`
pub fn print_transformation(f: &mut Formatter, sigs: Option<&Signatures>, t: &Transformation<Place>) -> KResult<()> {
    f.open_box(0);
    match t {
        Transformation::Agent(p) => place_print(f, sigs, p)?,
        Transformation::Freed((p, s)) => {
            place_print(f, sigs, p)?;
            f.print_string(".");
            place_print_site(f, sigs, p, *s)?;
            f.print_string(" = ");
            f.print_string("\u{22a5}");
        }
        Transformation::NegativeWhatEver((p, s)) => {
            place_print(f, sigs, p)?;
            f.print_string(".");
            place_print_site(f, sigs, p, *s)?;
            f.print_string(" = ???");
        }
        Transformation::Linked((p1, s1), (p2, s2)) => {
            place_print(f, sigs, p1)?;
            f.print_string(".");
            place_print_site(f, sigs, p1, *s1)?;
            f.print_string(" = ");
            place_print(f, sigs, p2)?;
            f.print_string(".");
            place_print_site(f, sigs, p2, *s2)?;
        }
        Transformation::PositiveInternalized(p, s, i) => {
            place_print(f, sigs, p)?;
            f.print_string(".");
            place_print_internal(f, sigs, p, *s, *i)?;
            f.print_string(" =");
        }
        Transformation::NegativeInternalized((p, s)) => {
            place_print(f, sigs, p)?;
            f.print_string(".");
            place_print_site(f, sigs, p, *s)?;
            f.print_string("~ =");
        }
    }
    f.close_box();
    Ok(())
}

/// `elementary_rule ~noCounters ?env f r`
pub fn elementary_rule(f: &mut Formatter, no_counters: bool, env: Option<&Model>, r: &ElementaryRule) -> KResult<()> {
    let domain = env.map(|e| e.domain());
    let sigs = env.map(|e| e.signatures());
    f.print_string(format!("(ast: {})", r.syntactic_rule));
    f.print_space();
    f.open_box(0);
    f.open_box(0);
    for (i, cc) in r.connected_components.iter().enumerate() {
        if i > 0 {
            comma(f);
        }
        f.open_box(2);
        f.print_int(i as i64);
        f.print_string(": ");
        pattern::print(f, no_counters, domain, true, *cc)?;
        f.close_box();
    }
    f.close_box();
    if !r.delta_tokens.is_empty() {
        f.print_string("|");
        f.print_space();
    }
    f.open_box(0);
    for (k, ((va, _), tok)) in r.delta_tokens.iter().enumerate() {
        if k > 0 {
            comma(f);
        }
        alg_expr(f, no_counters, env, va)?;
        f.print_string(" ");
        model::print_token(f, env, *tok)?;
    }
    f.close_box();
    f.close_box();
    f.print_space();
    f.print_string("-- ");
    f.open_box(0);
    for (k, t) in r.removed.iter().enumerate() {
        if k > 0 {
            comma(f);
        }
        print_transformation(f, sigs, t)?;
    }
    f.close_box();
    f.print_space();
    f.print_string("++ ");
    f.open_box(0);
    for (k, t) in r.inserted.iter().enumerate() {
        if k > 0 {
            comma(f);
        }
        print_transformation(f, sigs, t)?;
    }
    f.close_box();
    f.print_space();
    f.print_string("@");
    alg_expr(f, no_counters, env, &r.rate.0)?;
    unary_rate(f, no_counters, env, &r.unary_rate)?;
    Ok(())
}

fn print_ccs(f: &mut Formatter, no_counters: bool, env: Option<&Model>, cc: &[Id]) -> KResult<()> {
    let domain = env.map(|e| e.domain());
    for (k, c) in cc.iter().enumerate() {
        if k > 0 {
            comma(f);
        }
        pattern::print(f, no_counters, domain, false, *c)?;
    }
    Ok(())
}

/// `modification ~noCounters ?env f m`
pub fn modification(f: &mut Formatter, no_counters: bool, env: Option<&Model>, m: &Modification) -> KResult<()> {
    match m {
        Modification::Print(nme, va) => {
            f.print_string("$PRINTF ");
            print_expr(f, no_counters, env, va)?;
            if !nme.is_empty() {
                f.print_string(" > ");
                print_expr(f, no_counters, env, nme)?;
            }
        }
        Modification::PlotEntry => f.print_string("$PLOTENTRY"),
        Modification::IterRule((n, _), rule) => {
            f.print_string("$APPLY ");
            alg_expr(f, no_counters, env, n)?;
            f.print_string(" ");
            match env {
                None => elementary_rule(f, no_counters, env, rule)?,
                Some(e) => decompiled_rule(f, no_counters, false, e, rule)?,
            }
        }
        Modification::Update(id, (va, _)) => {
            f.print_string("$UPDATE ");
            model::print_alg(f, env, *id)?;
            f.print_string(" ");
            alg_expr(f, no_counters, env, va)?;
        }
        Modification::Snapshot(raw, fname) => {
            f.print_string("$SNAPSHOT ");
            print_expr(f, no_counters, env, fname)?;
            if *raw {
                f.print_string(" [true]");
            }
        }
        Modification::Stop(fname) => {
            f.print_string("$STOP ");
            print_expr(f, no_counters, env, fname)?;
        }
        Modification::Din(kind, fname) => {
            f.print_string("$DIN ");
            print_expr(f, no_counters, env, fname)?;
            f.print_string(" ");
            match kind {
                DinKind::Absolute => f.print_string("\"absolute\" "),
                DinKind::Relative => {}
                DinKind::Probability => f.print_string("\"probability\" "),
            }
            f.print_string("[true]");
        }
        Modification::DinOff(fname) => {
            f.print_string("$DIN ");
            print_expr(f, no_counters, env, fname)?;
            f.print_string(" [false]");
        }
        Modification::Cflow(_, cc, _) => {
            f.print_string("$TRACK ");
            f.open_box(0);
            print_ccs(f, no_counters, env, cc)?;
            f.close_box();
            f.print_string(" [true]");
        }
        Modification::CflowOff(_, cc) => {
            f.print_string("$TRACK ");
            print_ccs(f, no_counters, env, cc)?;
            f.print_string(" [false]");
        }
        Modification::Species(fname, cc, _) => {
            f.print_string("$SPECIES_OF ");
            f.open_box(0);
            print_ccs(f, no_counters, env, cc)?;
            f.close_box();
            f.print_string(" [true] > ");
            print_expr(f, no_counters, env, fname)?;
        }
        Modification::SpeciesOff(fname) => {
            f.print_string("$SPECIES_OF [false] > ");
            print_expr(f, no_counters, env, fname)?;
        }
    }
    Ok(())
}

/// `perturbation ~noCounters ?env f pert`
pub fn perturbation(f: &mut Formatter, no_counters: bool, env: Option<&Model>, pert: &Perturbation) -> KResult<()> {
    f.print_string("%mod: ");
    if let Some(n) = pert.alarm {
        f.print_string(format!("alarm {} ", n.to_ocaml_string()));
    }
    bool_expr(f, no_counters, env, &pert.precondition.0)?;
    f.print_string(" do ");
    for (k, m) in pert.effect.iter().enumerate() {
        if k > 0 {
            colon(f);
        }
        modification(f, no_counters, env, m)?;
        if k + 1 == pert.effect.len() {
            colon(f);
        }
    }
    f.print_string("repeat ");
    bool_expr(f, no_counters, env, &pert.repeat.0)
}

/// `env ~noCounters f env`
pub fn env(f: &mut Formatter, no_counters: bool, env: &Model) -> KResult<()> {
    model::print(
        f,
        no_counters,
        &|f, e, x| alg_expr(f, no_counters, Some(e), x),
        &|f, e, r| elementary_rule(f, no_counters, Some(e), r),
        &|f, e, p| perturbation(f, no_counters, Some(e), p),
        env,
    )
}

/// `env_kappa ~noCounters f env`
pub fn env_kappa(f: &mut Formatter, no_counters: bool, env: &Model) -> KResult<()> {
    model::print_kappa(
        f,
        no_counters,
        &|f, e, x| alg_expr(f, no_counters, Some(e), x),
        None,
        &|f, e, p| perturbation(f, no_counters, Some(e), p),
        env,
    )
}

/// `decompiled_env ~noCounters f env`
pub fn decompiled_env(f: &mut Formatter, no_counters: bool, env: &Model) -> KResult<()> {
    model::print_kappa(
        f,
        no_counters,
        &|f, e, x| alg_expr(f, no_counters, Some(e), x),
        Some(&|f, e, r| decompiled_rule(f, no_counters, true, e, r)),
        &|f, e, p| perturbation(f, no_counters, Some(e), p),
        env,
    )
}

/// `Format.asprintf "@[<h>%a@]" (alg_expr ~noCounters ~env)` of every
/// observable (`Model.map_observables`): the plot legend.
pub fn plot_legend(no_counters: bool, env: &Model) -> KResult<Vec<Vec<u8>>> {
    env.observables
        .iter()
        .map(|(o, _)| {
            let mut f = Formatter::new();
            f.open_box_gen(0, BoxType::HBox);
            alg_expr(&mut f, no_counters, Some(env), o)?;
            f.close_box();
            f.print_flush();
            Ok(f.take_buffer())
        })
        .collect()
}
