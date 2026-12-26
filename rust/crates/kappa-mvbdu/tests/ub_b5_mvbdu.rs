//! Regressions of the mvbdu fixes of batch b5 (docs/rust-rewrite/
//! UPSTREAM_BUGS.md): UB-111 (`width` read the true branch twice), UB-112
//! (`height` started its walk with no accumulator), UB-113
//! (`build_reverse_sorted_renaming_list` sorted increasingly). The OCaml
//! oracle with the same fixes (registry patch UB-111) is compared by
//! oracle_mvbdu.rs; these tests fail on the sources before the fixes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_mvbdu::boolean_mvbdu::Handler;
use kappa_mvbdu::mvbdu_sig::Mvbdu;
use kappa_mvbdu::mvbdu_wrapper::{make, mvbdu};
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};

fn setup() -> (Parameters, Handler) {
    let p = get_parameters(None, CalledFrom::Server).unwrap();
    let (_, h) = mvbdu::init(&p, ewp::empty_exceptions_caught_and_uncaught());
    (p, h)
}

fn n(e: &Errors) -> usize {
    ewp::get_caught_exception_list(e).len() + ewp::get_uncaught_exception_list(e).len()
}

fn of_list(p: &Parameters, h: Handler, l: &[(i64, i64)]) -> (Handler, Mvbdu) {
    let (e, h, m) = make::mvbdu_of_association_list(p, h, ewp::empty_exceptions_caught_and_uncaught(), l);
    assert_eq!(n(&e), 0);
    (h, m)
}

#[test]
fn ub111_width_counts_the_paths_to_true() {
    let (p, h) = setup();
    let e0 = ewp::empty_exceptions_caught_and_uncaught;
    let (_, h, t) = make::mvbdu_true(&p, h, e0());
    let (_, h, f) = make::mvbdu_false(&p, h, e0());
    let (_, h, wt) = make::mvbdu_width(&p, h, e0(), &t);
    let (_, h, wf) = make::mvbdu_width(&p, h, e0(), &f);
    assert_eq!((wt, wf), (1, 0));
    // one valuation: one path to true (upstream: 0, twice the width of the
    // `x1 < 2` branch, which is false)
    let (h, m) = of_list(&p, h, &[(1, 2)]);
    let (e, h, w) = make::mvbdu_width(&p, h, e0(), &m);
    assert_eq!((w, n(&e)), (1, 0));
    let (h, m2) = of_list(&p, h, &[(1, 2), (3, 1)]);
    let (e, _, w2) = make::mvbdu_width(&p, h, e0(), &m2);
    assert_eq!((w2, n(&e)), (1, 0));
}

#[test]
fn ub112_height_counts_the_variables() {
    let (p, h) = setup();
    let e0 = ewp::empty_exceptions_caught_and_uncaught;
    let (_, h, t) = make::mvbdu_true(&p, h, e0());
    let (_, h, ht) = make::mvbdu_height(&p, h, e0(), &t);
    assert_eq!(ht, 0);
    // upstream: a warning (`None` accumulator) and no result for the
    // nodes below the head
    let (h, m1) = of_list(&p, h, &[(1, 2)]);
    let (e, h, h1) = make::mvbdu_height(&p, h, e0(), &m1);
    assert_eq!((h1, n(&e)), (1, 0));
    let (h, m3) = of_list(&p, h, &[(1, 2), (3, 1), (4, 0)]);
    let (e, _, h3) = make::mvbdu_height(&p, h, e0(), &m3);
    assert_eq!((h3, n(&e)), (3, 0));
}

#[test]
fn ub113_reverse_sorted_renaming_list_reads_a_decreasing_list() {
    // `build_reverse_sorted_*` take a list sorted in decreasing order,
    // `build_sorted_*` one sorted in increasing order: both give the same
    // list (upstream the reverse renaming list read its input as increasing)
    let (p, h) = setup();
    let e0 = ewp::empty_exceptions_caught_and_uncaught;
    let inc = [(1, 10), (2, 20), (3, 30)];
    let dec = [(3, 30), (2, 20), (1, 10)];
    let (_, h, s) = make::build_sorted_renaming_list(&p, h, e0(), &inc);
    let (_, h, r) = make::build_reverse_sorted_renaming_list(&p, h, e0(), &dec);
    let (_, h, rs) = make::build_reverse_sorted_association_list(&p, h, e0(), &dec);
    let (_, h, xs) = make::extensional_of_association_list(&p, h, e0(), &s);
    let (_, h, xr) = make::extensional_of_association_list(&p, h, e0(), &r);
    let (_, _, xrs) = make::extensional_of_association_list(&p, h, e0(), &rs);
    assert_eq!(xs.len(), 3);
    assert_eq!(*xrs, *xs);
    // upstream: the list in the other order
    assert_eq!(*xr, *xs);
    assert_eq!(r.id, s.id);
}
