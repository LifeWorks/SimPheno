//! `kade-network-oracle`: the Rust twin of
//! dev/oracle/kade/oracle_kade_network.ml. KaDE (same command line,
//! messages, errors and exit codes) up to `network_from_compil`, then a dump
//! of the network on stdout instead of the export (no ODE file).

use kade::interface::{self, Compil};
use kade::odes::{Decl, Network, OdeVar};
use kappa_ds::error::KappaError;
use kappa_symmetries::rule_modes::{Arity, Direction};
use kappa_terms::alg_expr::{self, AlgExpr};
use ocaml_compat::format::{Arg, Formatter};
use ocaml_compat::stdio::with_out;
use std::os::unix::ffi::OsStrExt;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

type R = Result<(), KappaError>;

fn bad(e: ocaml_compat::format::FormatError) -> KappaError {
    KappaError::Exn(format!("oracle: format error {e:?}"))
}

fn mode(m: &(usize, Arity, Direction)) -> String {
    let a = match m.1 {
        Arity::Usual => "Usual",
        Arity::Unary => "Unary",
        Arity::UnaryRefinement => "Unary_refinement",
    };
    let d = match m.2 {
        Direction::Direct => "Direct",
        Direction::Op => "Op",
    };
    format!("({},{},{})", m.0, a, d)
}

fn bool_opt(b: Option<bool>) -> String {
    match b {
        None => "None".into(),
        Some(b) => format!("Some {b}"),
    }
}

fn int_opt(b: Option<i64>) -> String {
    match b {
        None => "None".into(),
        Some(b) => format!("Some {b}"),
    }
}

fn ints(l: &[i64]) -> String {
    format!("[{}]", l.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(";"))
}

/// `%S`
fn quoted(s: &str) -> String {
    kasim::cli_init::ocaml_string(s)
}

fn pr_expr(f: &mut Formatter, e: &AlgExpr<i64, i64>) {
    alg_expr::print(
        &|f: &mut Formatter, i: &i64| f.print_string(format!("s{i}")),
        &|f: &mut Formatter, i: &i64| f.print_string(format!("t{i}")),
        &|f: &mut Formatter, i: &i64| f.print_string(format!("v{i}")),
        f,
        e,
    )
}

fn p(fmt: &str, args: &mut [Arg<'_>]) -> R {
    with_out(|f| f.printf(fmt, args)).map_err(bad)
}

/// `Format.printf "%s@." s`
fn line(s: &str) -> R {
    p("%s@.", &mut [Arg::s(s)])
}

/// `Format.printf "<pre>%a<post>@."`: an exception in the printer stops
/// the format there (nothing after it is printed)
fn line_a(pre: &str, post: &str, pr: &mut dyn FnMut(&mut Formatter) -> R) -> R {
    with_out(|f| {
        f.print_string(pre);
        pr(f)?;
        f.print_string(post);
        f.print_newline();
        Ok(())
    })
}

fn dump(compil: &Compil, network: &Network) -> R {
    let (nrules, nreactions, nspecies) = network.get_data();
    line("=== network dump")?;
    line(&format!("get_data: rules {nrules} reactions {nreactions} species {nspecies}"))?;
    line(&format!(
        "n_rules: {} n_obs: {} fresh_ode_var_id: {} fresh_var_id: {}",
        network.n_rules, network.n_obs, network.fresh_ode_var_id, network.fresh_var_id
    ))?;
    line(&format!(
        "max_stoch_coef: {} fictitious_species: {} has_empty_lhs: {} has_time_reaction: {}",
        network.max_stoch_coef,
        int_opt(network.fictitious_species),
        bool_opt(network.has_empty_lhs),
        bool_opt(network.has_time_reaction)
    ))?;
    line(&format!(
        "time_homogeneous: obs {} vars {} rates {}",
        bool_opt(network.time_homogeneous_obs),
        bool_opt(network.time_homogeneous_vars),
        bool_opt(network.time_homogeneous_rates)
    ))?;
    line(&format!("symmetries: {}", if network.symmetries.is_some() { "Some" } else { "None" }))?;
    line(&format!("--- rules ({})", network.rules.len()))?;
    for r in &network.rules {
        line(&format!(
            "rule {} divide_rate_by {} comment {}",
            mode(&r.rule_id_with_mode),
            r.divide_rate_by,
            quoted(&r.comment)
        ))?;
        line_a("  ", "", &mut |f| interface::print_rule(f, compil, &r.rule))?;
        for (id, cc) in &r.lhs_cc {
            line_a(&format!("  cc {id}: "), "", &mut |f| interface::print_connected_component(f, Some(compil), *cc))?;
        }
    }
    line("--- ode variables")?;
    for i in 1..network.fresh_ode_var_id {
        let v = network.ode_vars_tab.get(i as usize);
        match &v {
            OdeVar::Nembed(_) | OdeVar::Noccurrences(_) => {
                let kind = if matches!(v, OdeVar::Nembed(_)) { "Nembed" } else { "Noccurrences" };
                let (sp, nauto) = match network.species_tab.get(i as usize) {
                    Some((sp, n)) => (sp, n),
                    None => (network.dummy_species.clone(), 1),
                };
                line_a(&format!("{i} {kind} nauto {nauto}: "), "", &mut |f| {
                    interface::print_chemical_species(f, Some(compil), &sp)
                })?;
            }
            OdeVar::Token(t) => line(&format!("{i} Token {t}"))?,
            OdeVar::Dummy => line(&format!("{i} Dummy"))?,
        }
    }
    let reactions: Vec<_> = network.reactions_rev.iter().rev().collect();
    line(&format!("--- reactions ({})", reactions.len()))?;
    for ((reactants, products, tokens, r), n) in reactions {
        line(&format!(
            "{} -> {} tokens {} rule {} x{} {}",
            ints(reactants),
            ints(products),
            ints(tokens),
            mode(&r.rule_id_with_mode),
            n,
            quoted(&r.comment)
        ))?;
    }
    line(&format!("--- var declarations ({})", network.var_declaration.len()))?;
    for d in &network.var_declaration {
        match d {
            Decl::Var(id, name, e) => {
                let name = match name {
                    None => "-".to_string(),
                    Some(s) => {
                        let q = quoted(s);
                        q[1..q.len() - 1].to_string()
                    }
                };
                line_a(&format!("Var {id} {name}: "), "", &mut |f| {
                    pr_expr(f, &e.0);
                    Ok(())
                })?
            }
            Decl::InitExpr(id, e, l) => line_a(&format!("Init_expr {id} {}: ", ints(l)), "", &mut |f| {
                pr_expr(f, &e.0);
                Ok(())
            })?,
            Decl::DummyDecl => line("Dummy_decl")?,
        }
    }
    line(&format!("--- obs ({})", network.obs.len()))?;
    for (id, e) in &network.obs {
        line_a(&format!("obs {id}: "), "", &mut |f| {
            pr_expr(f, &e.0);
            Ok(())
        })?;
    }
    line("--- varmap")?;
    for (k, v) in &network.varmap {
        line(&format!("{k} -> {v}"))?;
    }
    line("--- tokenmap")?;
    for (k, v) in &network.tokenmap {
        line(&format!("{k} -> {v}"))?;
    }
    line("=== end")
}

fn main() {
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let bytes: Vec<Vec<u8>> = raw.iter().skip(1).map(|a| a.as_bytes().to_vec()).collect();
    if let Err(e) = kappa_sim::lockstep::init(&bytes) {
        ocaml_compat::stdio::print_err(format!("Fatal error: exception {e}\n"));
        std::process::exit(2);
    }
    let argv: Vec<String> = raw.iter().map(|a| ocaml_compat::ostr::of_bytes(a.as_bytes())).collect();
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || {
            let mut hook = |c: &Compil, n: &Network| dump(c, n);
            kade::run(&argv, Some(&mut hook))
        })
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
