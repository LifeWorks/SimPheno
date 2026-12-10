//! Printers of the simulation layer that need the model printers:
//! `Data.print_initial_inputs` (core/simulation/data.ml, the `inputs.ka`
//! file) and `Rule_interpreter.print` (core/simulation/
//! generic_rule_interpreter.ml, the "Intial graph" of `KaSim --compile`),
//! and `Trace.print_event_kind` (core/simulation/trace.ml).

use crate::data::print_cc;
use crate::rule_interpreter::Graph;
use crate::trace::EventKind;
use kappa_ds::error::KResult;
use kappa_ds::loc::Loc;
use kappa_grammar::configuration::{self, Configuration};
use kappa_grammar::eval::Init;
use kappa_terms::alg_expr::AlgExpr;
use kappa_terms::kappa_printer;
use kappa_terms::model::{self, Model};
use kappa_terms::pattern_compiler::lkappa_of_elementary_rule;
use kappa_terms::raw_mixture;
use ocaml_compat::format::{BoxType, Formatter};

/// `Data.print_initial_inputs ?uuid conf env inputs_form init`
pub fn print_initial_inputs(
    f: &mut Formatter,
    uuid: Option<i64>,
    conf: &Configuration,
    env: &Model,
    init: &[Init],
) -> KResult<()> {
    let no_counters = false;
    if let Some(u) = uuid {
        f.print_string(format!("// \"uuid\" : \"{u}\""));
        f.print_newline();
    }
    configuration::print(f, conf);
    f.print_newline();
    kappa_printer::env_kappa(f, no_counters, env)?;
    f.print_newline();
    let sigs = env.signatures();
    let counters_info = env.counters_info();
    f.print_newline();
    f.open_box_gen(0, BoxType::VBox);
    for (k, (n, r)) in init.iter().enumerate() {
        if k > 0 {
            f.print_space();
        }
        let (_, ins_fresh) = lkappa_of_elementary_rule(sigs, env.domain(), r)?;
        if !ins_fresh.is_empty() {
            f.open_box(2);
            f.print_string("%init:");
            f.print_space();
            f.open_box(0);
            kappa_printer::alg_expr(f, no_counters, Some(env), n)?;
            f.close_box();
            f.print_space();
            f.open_box(0);
            raw_mixture::print(f, no_counters, false, false, Some(sigs), Some(counters_info), &ins_fresh)?;
            f.close_box();
            f.close_box();
            if !r.delta_tokens.is_empty() {
                f.print_space();
            }
        }
        for (j, (nb, tk)) in r.delta_tokens.iter().enumerate() {
            if j > 0 {
                f.print_space();
            }
            // `fst (Alg_expr.mult (Loc.annot_with_dummy n) nb)`
            let e = AlgExpr::BinAlgOp(
                kappa_ds::operator::BinAlgOp::Mult,
                Box::new((n.clone(), Loc::dummy())),
                Box::new(nb.clone()),
            );
            f.open_box(2);
            f.print_string("%init:");
            f.print_space();
            f.open_box(0);
            kappa_printer::alg_expr(f, no_counters, Some(env), &e)?;
            f.close_box();
            f.print_space();
            model::print_token(f, Some(env), *tk)?;
            f.close_box();
        }
    }
    f.close_box();
    f.print_newline();
    Ok(())
}

/// `Rule_interpreter.print env f state`
pub fn print_graph(f: &mut Formatter, env: &Model, state: &mut Graph) -> KResult<()> {
    let snap = state.edges.build_user_snapshot(false, false, env.signatures())?;
    f.open_box_gen(0, BoxType::VBox);
    for (k, (i, mix)) in snap.iter().enumerate() {
        if k > 0 {
            f.print_space();
        }
        f.print_string(format!("%init: {i} "));
        f.open_box_gen(0, BoxType::HBox);
        print_cc(f, mix);
        f.close_box();
    }
    f.print_cut();
    for (i, el) in state.imp.tokens.iter().enumerate() {
        if i > 0 {
            f.print_space();
        }
        f.print_string(format!("%init: {} ", el.to_ocaml_string()));
        model::print_token(f, Some(env), i)?;
    }
    f.close_box();
    Ok(())
}

/// `Trace.print_event_kind ?env f x`
pub fn print_event_kind(f: &mut Formatter, env: Option<&Model>, x: &EventKind) -> KResult<()> {
    let comma = |f: &mut Formatter| {
        f.print_string(",");
        f.print_space();
    };
    match (env, x) {
        (None, EventKind::Rule(i)) => f.print_string(format!("RULE({i})")),
        (None, EventKind::Init(l)) => {
            f.print_string("INIT(");
            for (k, i) in l.iter().enumerate() {
                if k > 0 {
                    comma(f);
                }
                f.print_string(i.to_string());
            }
            f.print_string(")");
        }
        (None, EventKind::Pert(s)) => f.print_string(format!("PERT({s})")),
        (Some(_), EventKind::Pert(s)) => f.print_string(s.as_str()),
        (Some(env), EventKind::Rule(r)) => model::print_rule(f, false, Some(env), *r)?,
        (Some(env), EventKind::Init(l)) => {
            f.print_string("Intro ");
            f.open_box_gen(0, BoxType::HBox);
            for (k, i) in l.iter().enumerate() {
                if k > 0 {
                    comma(f);
                }
                model::print_agent(f, Some(env), *i)?;
            }
            f.close_box();
        }
    }
    Ok(())
}
