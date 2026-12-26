//! Regressions of the KaSa fixes of batch b5 that no KaSa command line
//! reaches (docs/rust-rewrite/UPSTREAM_BUGS.md): UB-82 (`print_counter`
//! closing symbol), UB-90 (`Print_handler.gexf_of_contact_map` edges),
//! UB-138 (`Remanent_state.to_json`/`of_json` with an scc decomposition).
//! Each assertion fails on the sources before the fix.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_grammar::driver::{parse_files_logged, Syntax};
use kappa_kasa::frontend::ckappa_sig::Counter;
use kappa_kasa::frontend::list_tokens::scan_compil;
use kappa_kasa::frontend::prepreprocess::translate_compil;
use kappa_kasa::frontend::{print_ckappa, print_handler};
use kappa_kasa::public_data::{AccuracyLevel, AccuracyMap};
use kappa_kasa::remanent_state::{create_state, Init};
use kappa_kasa::remanent_state_json::{of_json, to_json};
use kappa_logging::channel::Fmt;
use kappa_logging::loggers::open_logger_from_formatter;
use kappa_params::exception_without_parameter::empty_exceptions_caught_and_uncaught;
use kappa_params::remanent_parameters::{get_parameters, set_logger};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use kappa_params::symbol_table::SymbolTable;
use std::rc::Rc;

/// Server parameters (no output/profiling.html in the package directory)
/// whose logger writes into `buf`
fn params(buf: &Fmt) -> Parameters {
    let p = get_parameters(None, CalledFrom::Server).unwrap();
    set_logger(&p, open_logger_from_formatter(None, buf))
}

#[test]
fn ub82_negative_counter_delta_closes_with_the_delta_symbol() {
    let buf = Fmt::buffer();
    let p = params(&buf);
    let mut m = (*p.marshalisable_parameters).clone();
    m.symbols = Rc::new(SymbolTable {
        open_counterdelta: "<D",
        close_counterdelta: "D>",
        close_countercvar: "V>",
        ..(*m.symbols).clone()
    });
    let p = Parameters { marshalisable_parameters: Rc::new(m), ..p };
    let c = |d| Counter { counter_name: "c".into(), counter_test: None, counter_delta: Some(d) };
    let _ = print_ckappa::print_counter(&p, empty_exceptions_caught_and_uncaught(), &c(2));
    let _ = print_ckappa::print_counter(&p, empty_exceptions_caught_and_uncaught(), &c(-3));
    buf.print_flush();
    let out = String::from_utf8(buf.contents()).unwrap();
    // upstream: "c<D-3V>" (the CVAR closing symbol)
    assert!(out.contains("c<D+2D>"), "{out}");
    assert!(out.contains("c<D-3D>"), "{out}");
    assert!(!out.contains("V>"), "{out}");
}

#[test]
fn ub90_gexf_edges_name_existing_nodes() {
    let buf = Fmt::buffer();
    let p = params(&buf);
    let model = "%agent: A(x y)\n%agent: B(z)\n'r' A(x[.]),B(z[.]) -> A(x[1]),B(z[1]) @ 1\n%init: 1 A(),B()\n";
    let compil = parse_files_logged(Syntax::V4, &["m.ka".to_string()], |_| Ok(model.as_bytes().to_vec()), &mut |_| ())
        .unwrap_or_else(|_| panic!("parse"));
    let (error, refined) = translate_compil(&p, empty_exceptions_caught_and_uncaught(), &compil);
    let (error, handler) = scan_compil(&p, error, &refined);
    let log = kappa_params::remanent_parameters::get_logger(&p).clone();
    let _ = print_handler::gexf_of_contact_map(Some(&log), &p, error, &handler);
    buf.print_flush();
    let out = String::from_utf8(buf.contents()).unwrap();
    let ids: Vec<&str> = out.split("<node id=\"").skip(1).map(|s| &s[..s.find('"').unwrap()]).collect();
    assert!(ids.contains(&"A") && ids.contains(&"A:x") && ids.contains(&"B:z"), "{out}");
    let mut n_edges = 0;
    for e in out.split("<edge ").skip(1) {
        for key in ["source =\"", "target=\""] {
            let s = &e[e.find(key).unwrap() + key.len()..];
            let id = &s[..s.find('"').unwrap()];
            // upstream: source ="0" target="0:x" (the agent number)
            assert!(ids.contains(&id), "edge end {id} is not a node:\n{out}");
        }
        n_edges += 1;
    }
    assert!(n_edges >= 3, "{out}");
}

#[test]
fn ub138_scc_decomposition_round_trips_through_json() {
    let buf = Fmt::buffer();
    let p = params(&buf);
    let mut state = create_state(None, p, Init::Files(vec![]));
    let bond = |a: &str, b: &str| ((a.to_string(), "x".to_string()), (b.to_string(), "y".to_string()));
    let low = AccuracyMap::empty().add(AccuracyLevel::Low, vec![vec![bond("A", "B"), bond("B", "A")]]);
    let high = AccuracyMap::empty()
        .add(AccuracyLevel::Low, vec![vec![bond("A", "B")]])
        .add(AccuracyLevel::High, vec![vec![bond("C", "D")], vec![]]);
    state.scc_decomposition = AccuracyMap::empty().add(AccuracyLevel::Low, low).add(AccuracyLevel::High, high);
    // upstream: Type_error "Not a correct `scc contact map`" for the first scc
    let json = to_json(&state).unwrap_or_else(|e| panic!("to_json: {e:?}"));
    let s = json.to_compact_string();
    assert!(s.contains("\"scc contact maps\""), "{s}");
    let back = of_json(&json).unwrap_or_else(|e| panic!("of_json: {e:?}"));
    assert_eq!(back.6, state.scc_decomposition);
}
