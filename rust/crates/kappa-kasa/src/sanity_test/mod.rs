//! Port of core/KaSa_rep/sanity_test (the OCaml dune test `sanity_test`,
//! expected output sanity_test.expected): the counting examples, the
//! mvbdu library tests (`Mvbdu_test`, `Mvbdu_sanity`, `List_sanity`) and the
//! map-wrapper tests (`Map_test`). [`main`] prints exactly what the OCaml
//! test prints (the `Printf` lines on the `stdout` channel, the loggers on
//! `Format`'s).

pub mod list_sanity;
pub mod map_test;
pub mod mvbdu_sanity;
pub mod mvbdu_test;

use kappa_mvbdu::boolean_mvbdu::{self as bm, Handler};
use kappa_mvbdu::list_sig::List;
use kappa_mvbdu::mvbdu_sig::Mvbdu;
use kappa_params::exception::{empty_exceptions_caught_and_uncaught, print};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};

/// `Sanity_test_sig.remanent` (the allocators are fixed: [`mvbdu_sanity`],
/// [`list_sanity`])
#[derive(Clone)]
pub struct Remanent {
    pub mvbdu_handler: Handler,
    pub error: Errors,
    pub parameters: Parameters,
}

/// A test of the list: its outcome is computed when it is run
pub enum Test {
    Bool(bool),
    /// `Mvbdu_sanity.test remanent expected mvbdu`
    Mvbdu(Mvbdu, (bool, bool, bool)),
    /// `List_sanity.test remanent expected list`
    List(List<i64>, (bool, bool)),
}

fn kasa_parameters() -> Parameters {
    match get_parameters(None, CalledFrom::KaSa) {
        Ok(p) => p,
        Err(e) => kappa_params::exception::raise(e),
    }
}

/// `remanent parameters` (`Sanity_test_sig.initial_remanent`)
pub fn remanent(parameters: &Parameters) -> Remanent {
    let error = empty_exceptions_caught_and_uncaught();
    let (error, handler) = bm::init_remanent(parameters, error);
    Remanent { mvbdu_handler: handler, error, parameters: kasa_parameters() }
}

/// `test remanent p s1`
fn test(remanent: Remanent, p: Test, s1: &str) -> Remanent {
    let (remanent, b, report) = match p {
        Test::Bool(b) => (remanent, b, None),
        Test::Mvbdu(bdu, expected) => mvbdu_sanity::test(remanent, expected, &bdu),
        Test::List(l, expected) => list_sanity::test(remanent, expected, &l),
    };
    let s2 = match report {
        Some(s2) => s2,
        None => (if b { "ok" } else { "FAIL!" }).to_string(),
    };
    ocaml_compat::stdio::print_out(format!("{s1}: {s2}\n"));
    remanent
}

/// The sanity test (`let () = ...` of sanity_test.ml)
pub fn main() {
    let error = empty_exceptions_caught_and_uncaught();
    let parameters = kasa_parameters();
    print(&parameters, &error);
    let counting_test_list = crate::counting_enumerating_species::counting_test::test_counting_procedure(
        &parameters,
        &mut |s: &str| ocaml_compat::stdio::print_out(s.to_string()),
    );
    let (remanent_bdd, bdu_test_list) = mvbdu_test::bdu_test(remanent(&parameters), &parameters);
    let map_test_list = map_test::map_test(remanent(&parameters), &parameters);
    let mut r = remanent_bdd;
    for (s, p) in bdu_test_list.into_iter().chain(map_test_list) {
        r = test(r, p, s);
    }
    for (s, b) in counting_test_list {
        r = test(r, Test::Bool(b), s);
    }
    let _ = r;
    ocaml_compat::stdio::print_out("END SANITY\n".to_string());
}
