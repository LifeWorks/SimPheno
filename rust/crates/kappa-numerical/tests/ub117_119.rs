//! Regressions of the fixed upstream bugs UB-117 (`Matrice::merge`) and
//! UB-119 (`solve_inf`, first phase) of the counters numerical domains
//! (docs/rust-rewrite/UPSTREAM_BUGS.md). Rust only: the differential test
//! against the patched OCaml is oracle_numerical.rs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_numerical::fraction::{frac, FFraction};
use kappa_numerical::mat_inter::{MatInt, MatInter};
use kappa_numerical::matrices::{LineTbl, MatInner};
use kappa_numerical::occu1::Trans;
use kappa_numerical::stbl::STbl;
use kappa_params::exception_without_parameter::empty_exceptions_caught_and_uncaught;
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};

/// KaSa's parameters (they write output/profiling.html in the current
/// directory: work outside the source tree)
fn params() -> Parameters {
    let dir = std::env::temp_dir().join("kappa-numerical-ub117-119");
    std::fs::create_dir_all(dir.join("output")).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    get_parameters(None, CalledFrom::KaSa).unwrap()
}

fn line(m: &mut MatInner, coefs: &[(Trans, i64)]) {
    let mut t: LineTbl = STbl::create();
    for (v, c) in coefs {
        t.add(*v, frac(*c, 1));
    }
    m.new_copy_ligne(coefs.iter().map(|(v, _)| *v).collect(), &t);
}

/// UB-117, the shape of oracle job 313761: `m` has one row, `m2` a
/// constant-only row (no pivot) then a row with a pivot. The unpatched
/// merge appended empty rows forever once `m` was exhausted; the fixed one
/// copies the rows of `m2`: three rows, `m.1`, `m2.1`, `m2.2`.
#[test]
fn ub117_merge_terminates() {
    let p = params();
    let (x, y) = (Trans::Counter(0), Trans::Counter(1));
    let mut m = MatInner::make(&p);
    line(&mut m, &[(x, 1), (Trans::AffineCst, -2)]);
    let mut m2 = MatInner::make(&p);
    line(&mut m2, &[(Trans::AffineCst, 3)]);
    line(&mut m2, &[(y, 1), (Trans::AffineCst, -1)]);
    assert!(m2.pivot_r(1).is_err(), "row 1 of m2 has no pivot");
    let r = MatInner::merge(&p, &m, &m2);
    assert_eq!(r.n_ligne(), 3);
    assert_eq!(r.get_line(1).0, vec![x, Trans::AffineCst]);
    assert_eq!(r.get_line(2).0, vec![Trans::AffineCst]);
    assert_eq!(r.get_line(3).0, vec![y, Trans::AffineCst]);
    assert_eq!(r.read_val(1, &Trans::AffineCst), frac(-2, 1));
    assert_eq!(r.read_val(2, &Trans::AffineCst), frac(3, 1));
    assert_eq!(r.read_val(3, &Trans::AffineCst), frac(-1, 1));
    // the other order: `m2` exhausted first is unchanged (rows of `m` copied)
    let r = MatInner::merge(&p, &m2, &m);
    assert_eq!(r.n_ligne(), 3);
}

/// UB-119, P119a sequence 2 (oracle_numerical.rs `UB119_SEQS[1]`): `Counter_2`
/// is `[0, 3]` after `solve_all` (as in the patched OCaml); the unpatched
/// first phase of `solve_inf` (a negative row also in the positive list)
/// left it `[0, +oo]`
#[test]
fn ub119_solve_all_tightens() {
    let p = params();
    let e = empty_exceptions_caught_and_uncaught;
    let (c0, c1, c2) = (Trans::Counter(0), Trans::Counter(1), Trans::Counter(2));
    let c3 = Trans::Counter(3);
    let (_, r0) = MatInt::compt_of_var_list(&p, e(), &[c0, c1]);
    let (_, r1) = MatInt::union(&p, e(), &r0, &r0);
    let (_, r2) = MatInt::push(&p, e(), &r1, c2, frac(3, 1));
    let (_, r3) = MatInt::copy(&p, e(), &r2);
    let (_, _r4) = MatInt::push(&p, e(), &r2, c2, frac(1, 1));
    let (_, (_r5, _)) = MatInt::widen(&p, e(), &r3, &r1);
    let (_, r6) = MatInt::push(&p, e(), &r3, c3, frac(3, 1));
    let (_, r7) = MatInt::union(&p, e(), &r0, &r6);
    let (_, solved) = MatInt::solve_all(&p, e(), &r7);
    assert!(solved.is_some());
    let (_, i) = MatInt::interval_of_pro(&p, e(), &r7, c2);
    assert_eq!(i, Some((FFraction::Frac(frac(0, 1)), FFraction::Frac(frac(3, 1)))));
}
