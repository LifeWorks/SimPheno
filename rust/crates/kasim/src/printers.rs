//! The model printers KaSim's outputs need (Kappa_printer, Model,
//! Data.print_initial_inputs, the `--compile` dump).

use kappa_ds::error::KResult;
use kappa_grammar::configuration::Configuration;
use kappa_grammar::eval::Init;
use kappa_sim::model_print;
use kappa_sim::rule_interpreter::Graph;
use kappa_terms::contact_map::{self, ContactMap};
use kappa_terms::kappa_printer;
use kappa_terms::model::{self, Model};
use ocaml_compat::format::{asprint, BoxType, Formatter};

/// `Model.map_observables (Format.asprintf "@[<h>%a@]" (Kappa_printer.alg_expr
/// ~noCounters ~env))`
pub fn plot_legend(env: &Model, no_counters: bool) -> KResult<Vec<String>> {
    Ok(kappa_printer::plot_legend(no_counters, env)?
        .into_iter()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect())
}

/// `Format.asprintf "%a" (Model.print_ast_rule ~noCounters:false ~env)` of
/// every syntactic rule `0 .. nb_syntactic_rules` (inclusive), the
/// `din_rules` of `Fluxmap.stop_flux`
pub fn ast_rule_names(env: &Model) -> KResult<Vec<String>> {
    (0..=env.nb_syntactic_rules())
        .map(|i| {
            let mut r = Ok(());
            let b = asprint(|f| r = model::print_ast_rule(f, false, Some(env), i));
            r.map(|()| String::from_utf8_lossy(&b).into_owned())
        })
        .collect()
}

/// `Model.print_ast_rule ~noCounters ~env` (the activities file header)
pub fn print_ast_rule(env: &Model, no_counters: bool) -> impl Fn(&mut Formatter, usize) -> KResult<()> + '_ {
    move |f, i| model::print_ast_rule(f, no_counters, Some(env), i)
}

/// `Data.print_initial_inputs ~uuid conf env inputs_form init` on a fresh
/// formatter of the `inputs.ka` channel
pub fn initial_inputs(uuid: i64, conf: &Configuration, env: &Model, init: &[Init]) -> KResult<Vec<u8>> {
    let mut r = Ok(());
    let b = asprint(|f| r = model_print::print_initial_inputs(f, Some(uuid), conf, env, init));
    r.map(|()| b)
}

/// The `--compile`/`--debug` dump of KaSim.ml, on `err_formatter`:
/// `"@[<v>@[<v 2>Environment:@,%a@]@,@[<v 2>Polymers:@,%a@]@,@[<v
/// 2>Domain:@,%a@]@,@[<v 2>Intial graph;@,%a@]@]@."`
pub fn compile_dump(f: &mut Formatter, env: &Model, cm: &ContactMap, graph: &mut Graph, no_counters: bool) -> KResult<()> {
    f.open_box_gen(0, BoxType::VBox);
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("Environment:");
    f.print_cut();
    kappa_printer::env(f, no_counters, env)?;
    f.close_box();
    f.print_cut();
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("Polymers:");
    f.print_cut();
    contact_map::print_cycles(f, env.signatures(), cm)?;
    f.close_box();
    f.print_cut();
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("Domain:");
    f.print_cut();
    env.domain().print(f, no_counters)?;
    f.close_box();
    f.print_cut();
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("Intial graph;");
    f.print_cut();
    model_print::print_graph(f, env, graph)?;
    f.close_box();
    f.close_box();
    f.print_newline();
    Ok(())
}
