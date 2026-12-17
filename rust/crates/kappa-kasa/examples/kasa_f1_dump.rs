//! Rust mirror of dev/oracle/oracle_kasa_f1.ml (`Prepreprocess` dump):
//! `kasa_f1_dump SYNTAX FILE...`.

use kappa_ds::logical_formulae::Formula;
use kappa_grammar::ast::{InitT, ModifExpr};
use kappa_grammar::driver::{parse_files_logged, Syntax};
use kappa_kasa::frontend::ckappa_sig::{Interface, Mixture};
use kappa_kasa::frontend::prepreprocess::translate_compil;
use kappa_kasa::frontend::print_ckappa::{print_alg, print_bool, print_rule};
use kappa_logging::lfprintf;
use kappa_logging::loggers::{fprintf, print_newline};
use kappa_params::exception_without_parameter::{
    empty_exceptions_caught_and_uncaught, to_json, Errors,
};
use kappa_params::remanent_parameters::{get_logger, get_parameters};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use kappa_terms::alg_expr::AlgExpr;
use kappa_terms::lkappa::Guard;
use kappa_terms::primitives::PrintExpr;
use ocaml_compat::format::Arg;
use ocaml_compat::stdio;

fn guard(g: &Guard<String>) -> String {
    match g {
        Formula::P((a, _)) => a.clone(),
        Formula::Not(g) => format!("!({})", guard(g)),
        Formula::And(a, b) => format!("({} & {})", guard(a), guard(b)),
        Formula::Or(a, b) => format!("({} | {})", guard(a), guard(b)),
        Formula::Imply(a, b) => format!("({} => {})", guard(a), guard(b)),
        Formula::True => "T".into(),
        Formula::False => "F".into(),
    }
}

fn dump(p: &Parameters, error: Errors, c: &kappa_kasa::frontend::ckappa_sig::CkCompil) -> Errors {
    let log = get_logger(p);
    let line = |s: &str| {
        lfprintf!(log, "%s", s);
        print_newline(log);
    };
    let mut error = error;
    for (label, g, (rule, pos)) in &c.rules {
        line(&format!(
            "rule {} prefix={} delta={} {} bidir={} guard={} pos={}",
            match label {
                None => "_".to_string(),
                Some((l, p)) => format!("{l}@{}", p.to_ocaml_string()),
            },
            rule.prefix,
            rule.delta,
            match rule.interprete_delta {
                kappa_kasa::frontend::ckappa_sig::Direction::Direct => "Direct",
                kappa_kasa::frontend::ckappa_sig::Direction::Reverse => "Reverse",
            },
            rule.from_a_biderectional_rule,
            match g {
                None => "_".to_string(),
                Some(g) => guard(g),
            },
            pos.to_ocaml_string() + "/" + &rule.position.to_ocaml_string()
        ));
        line(&format!("ast: {}", rule.ast));
        line(&format!("ast_no_rate: {}", rule.ast_no_rate));
        line(&format!("original_ast: {}", rule.original_ast));
        line(&format!(
            "original_ast_no_rate: {}",
            rule.original_ast_no_rate
        ));
        error = print_rule(p, error, rule);
        print_newline(log);
        error = print_alg(p, error, &rule.k_def.0);
        print_newline(log);
        if let Some((k, _)) = &rule.k_un {
            error = print_alg(p, error, k);
            print_newline(log);
        }
    }
    for ((name, _), (alg, _)) in &c.variables {
        lfprintf!(log, "var %s: ", name.as_str());
        error = print_alg(p, error, alg);
        print_newline(log);
    }
    for agent in &c.signatures {
        let pos = agent.agent_name_pos.to_ocaml_string();
        lfprintf!(log, "sig %s %s:", agent.agent_name.as_str(), pos.as_str());
        let mut i = &agent.ag_intf;
        loop {
            match i {
                Interface::EmptyIntf => break,
                Interface::PortSep(port, j) => {
                    let ints: Vec<&str> = port
                        .port_int
                        .iter()
                        .map(|x| x.as_deref().unwrap_or("#"))
                        .collect();
                    let ints = ints.join(",");
                    let f = match port.port_free {
                        None => "?",
                        Some(true) => "t",
                        Some(false) => "f",
                    };
                    lfprintf!(log, " %s[%s]%s", port.port_name.as_str(), ints.as_str(), f);
                    i = j;
                }
                Interface::CounterSep(c, j) => {
                    let o = |x: &Option<Option<i64>>| match x {
                        None => "N".to_string(),
                        Some(None) => "SN".to_string(),
                        Some(Some(i)) => i.to_string(),
                    };
                    let (mn, mx) = (o(&c.counter_sig_min), o(&c.counter_sig_max));
                    fprintf(
                        log,
                        " %s{%i,%s,%s}",
                        &mut [
                            Arg::s(c.counter_sig_name.as_str()),
                            Arg::I(c.counter_sig_default),
                            Arg::s(mn.as_str()),
                            Arg::s(mx.as_str()),
                        ],
                    );
                    i = j;
                }
            }
        }
        print_newline(log);
    }
    for (alg, _) in &c.observables {
        lfprintf!(log, "obs: ");
        error = print_alg(p, error, alg);
        print_newline(log);
    }
    for (_g, (alg, _), init) in &c.init {
        lfprintf!(log, "init: ");
        error = print_alg(p, error, alg);
        lfprintf!(log, " ");
        match init {
            InitT::InitMix((m, _)) => {
                error = print_alg(
                    p,
                    error,
                    &AlgExpr::<Mixture, String>::KappaInstance(m.clone()),
                );
            }
            InitT::InitTok(l) => {
                for (t, _) in l {
                    lfprintf!(log, "%s ", t.as_str());
                }
            }
        }
        print_newline(log);
    }
    for ((_, b, m, o), _) in &c.perturbations {
        lfprintf!(log, "pert: ");
        if let Some((b, _)) = b {
            error = print_bool(p, error, b);
        }
        for m in m {
            match m {
                ModifExpr::Apply((a, _), (r, _)) => {
                    lfprintf!(log, " APPLY ");
                    error = print_alg(p, error, a);
                    lfprintf!(log, " ");
                    error = print_rule(p, error, r);
                }
                ModifExpr::Update((x, _), (a, _)) => {
                    lfprintf!(log, " UPDATE %s ", x.as_str());
                    error = print_alg(p, error, a);
                }
                ModifExpr::Stop(l) | ModifExpr::Snapshot(_, l) => {
                    lfprintf!(log, " STOP/SNAP");
                    for x in l {
                        match x {
                            PrintExpr::StrPexpr((s, _)) => lfprintf!(log, " \"%s\"", s.as_str()),
                            PrintExpr::AlgPexpr((a, _)) => {
                                lfprintf!(log, " ");
                                error = print_alg(p, error, a);
                            }
                        }
                    }
                }
                _ => lfprintf!(log, " OTHER"),
            }
        }
        if let Some((b, _)) = o {
            lfprintf!(log, " post ");
            error = print_bool(p, error, b);
        }
        print_newline(log);
    }
    error
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let syntax = args[1].clone();
    let files: Vec<String> = args[2..].to_vec();
    kappa_params::config::update(|c| c.syntax_version = syntax.clone());
    let p = match get_parameters(None, CalledFrom::KaSa) {
        Ok(p) => p,
        Err(e) => {
            stdio::print_out(format!("EXN {}\n", e.to_printexc()));
            return 2;
        }
    };
    let sv = if matches!(syntax.as_str(), "3" | "v3" | "V3") {
        Syntax::V3
    } else {
        Syntax::V4
    };
    let compil = match parse_files_logged(
        sv,
        &files,
        |f| std::fs::read(ocaml_compat::ostr::path(f)).map_err(|e| e.to_string()),
        &mut |s| {
            stdio::with_out(|f| {
                f.print_string(s);
                f.print_newline();
            })
        },
    ) {
        Ok(c) => c,
        Err(_) => {
            stdio::print_out("PARSE ERROR\n");
            return 3;
        }
    };
    let r = kappa_params::exception::catch(|| {
        let (error, refined) =
            translate_compil(&p, empty_exceptions_caught_and_uncaught(), &compil);
        dump(&p, error, &refined)
    });
    stdio::with_out(|f| f.print_flush());
    match r {
        Ok(error) => stdio::print_out(format!("{}\n", to_json(&error).to_compact_string())),
        Err(e) => stdio::print_out(format!("EXN {}\n", e.to_printexc())),
    }
    stdio::flush_out();
    0
}

fn main() {
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(run)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
