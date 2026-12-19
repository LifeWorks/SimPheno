//! The state dump of dev/oracle/oracle_kasa_reachability.ml (Phase 8c test
//! support: `run_with_oracle_dump`), printed after KaSa's main.

use kappa_ds::logical_formulae::Formula;
use kappa_kasa::backend::ckappa_site_graph;
use kappa_kasa::frontend::handler::RuleDirection;
use kappa_kasa::public_data::{AgentKind, Rule};
use kappa_kasa::remanent_state::State;
use kappa_kasa::site_graphs::site_graphs::{self as sg, BindingState};
use kappa_params::exception_without_parameter::empty_exceptions_caught_and_uncaught;
use ocaml_compat::stdio;

fn formula(f: &Formula<String>) -> String {
    match f {
        Formula::P(s) => s.clone(),
        Formula::Not(f) => format!("!({})", formula(f)),
        Formula::And(a, b) => format!("({} & {})", formula(a), formula(b)),
        Formula::Or(a, b) => format!("({} | {})", formula(a), formula(b)),
        Formula::Imply(a, b) => format!("({} => {})", formula(a), formula(b)),
        Formula::True => "T".into(),
        Formula::False => "F".into(),
    }
}

fn rule(r: &Rule) -> String {
    let d = match r.rule_direction {
        RuleDirection::DirectRule => "direct",
        RuleDirection::ReverseRule => "reverse",
        RuleDirection::DummyRuleDirection => "dummy",
        RuleDirection::Variable => "variable",
        RuleDirection::BothDirections => "both",
    };
    format!(
        "{}|{}|{}|{}|{}|{}",
        r.rule_id,
        r.rule_label,
        r.rule_ast,
        d,
        r.rule_hidden,
        r.rule_position.to_ocaml_string()
    )
}

fn agent_kind(a: &AgentKind) -> String {
    let pos: Vec<String> = a.agent_position.iter().map(|l| l.to_ocaml_string()).collect();
    format!("{}|{}|{}", a.agent_id, a.agent_ast, pos.join(";"))
}

fn opt<T>(o: &Option<T>, f: impl Fn(&T) -> String) -> String {
    match o {
        None => "-".into(),
        Some(x) => f(x),
    }
}

fn binding(b: &BindingState) -> String {
    match b {
        BindingState::Free => "free".into(),
        BindingState::Wildcard => "?".into(),
        BindingState::BoundToUnknown => "_".into(),
        BindingState::BindingType(a, s) => format!("{a}.{s}"),
        BindingState::BoundTo(i) => i.to_string(),
    }
}

fn site_graph(l: &[sg::Agent]) -> String {
    let v: Vec<String> = l
        .iter()
        .map(|(name, interface)| {
            let mut sites = Vec::new();
            interface.iter(&mut |site, (int, bind, counter)| {
                sites.push(format!(
                    "{}{{{}}}[{}]{{{}}}",
                    site,
                    opt(int, |x| x.clone()),
                    opt(bind, binding),
                    opt(counter, |(a, b)| format!("{}..{}", opt(a, |x| x.to_string()), opt(b, |x| x.to_string())))
                ));
            });
            format!("{}({})", name, sites.join(" "))
        })
        .collect();
    v.join(",")
}

fn section<T>(out: &mut String, name: &str, l: Option<&Vec<T>>, f: impl Fn(&T) -> String) {
    match l {
        None => out.push_str(&format!("{name}: none\n")),
        Some(l) => {
            out.push_str(&format!("{}: {}\n", name, l.len()));
            for x in l {
                out.push_str(&format!("  {}\n", f(x)));
            }
        }
    }
}

/// `dump_oracle state`
pub fn dump(state: &State) {
    stdio::with_out(|f| f.print_flush());
    stdio::flush_out();
    let mut out = String::from("=== reachability oracle ===\n");
    out.push_str(&format!("ran: {}\n", state.reachability_state.is_some()));
    section(&mut out, "dead rules", state.dead_rules.as_ref(), rule);
    section(&mut out, "conditionally dead rules", state.conditionally_dead_rules.as_ref(), |(r, f)| {
        format!("{} if {}", rule(r), formula(f))
    });
    section(&mut out, "dead agents", state.dead_agents.as_ref(), agent_kind);
    section(&mut out, "conditionally dead agents", state.conditionally_dead_agents.as_ref(), |(a, f)| {
        format!("{} if {}", agent_kind(a), formula(f))
    });
    section(&mut out, "separating transitions", state.separating_transitions.as_ref(), |(r, l)| {
        let v: Vec<String> = l.iter().map(|(a, b)| format!("{a}->{b}")).collect();
        format!("{} : {}", rule(r), v.join(";"))
    });
    section(&mut out, "transition system lengths", state.transition_system_length.as_ref(), |i| i.to_string());
    section(&mut out, "constraints", state.internal_constraints_list.as_ref(), |(domain, lemmas)| {
        let mut s = format!("{} ({})", domain, lemmas.len());
        for lem in lemmas {
            let (_, hyp) = ckappa_site_graph::site_graph_to_list(
                empty_exceptions_caught_and_uncaught(),
                sg::get_string_version(&lem.hyp),
            );
            let (_, refine) = ckappa_site_graph::site_graph_list_to_list(empty_exceptions_caught_and_uncaught(), &lem.refinement);
            let r: Vec<String> =
                refine.iter().map(|(g, f)| format!(" [{}]{}", site_graph(g), opt(f, formula))).collect();
            s.push_str(&format!("\n    {} =>{}", site_graph(&hyp), r.join(" v")));
        }
        s
    });
    stdio::print_out(out.as_str());
    stdio::flush_out();
}
