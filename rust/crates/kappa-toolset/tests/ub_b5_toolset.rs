//! Regressions of the toolset fixes of batch b5 (docs/rust-rewrite/
//! UPSTREAM_BUGS.md): Int_storage UB-41..UB-45, SetMap/Map_wrapper
//! UB-46..UB-49, Dictionary UB-50, Misc_sa UB-51. The OCaml oracle with
//! the same fixes (oracle_toolset of the patched oracle, registry patches
//! UB-41, UB-46, UB-50, UB-51) is compared by oracle_storage.rs,
//! oracle_setmap.rs and oracle_misc.rs; these tests check the fixed
//! functions alone and fail on the sources before the fixes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{IntStorageImperatif, QuickKeyList, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::{map, proj2, set};
use kappa_toolset::misc_sa::inter_list;

fn p() -> Parameters {
    get_parameters(None, CalledFrom::Server).unwrap()
}

fn e0() -> Errors {
    ewp::empty_exceptions_caught_and_uncaught()
}

/// number of logged errors
fn n(e: &Errors) -> usize {
    ewp::get_caught_exception_list(e).len() + ewp::get_uncaught_exception_list(e).len()
}

fn s(l: &[i64]) -> Set<i64> {
    l.iter().fold(Set::empty(), |s, x| s.add(*x))
}

#[test]
fn ub41_expand_and_copy_keeps_every_key() {
    let p = p();
    type S = IntStorageImperatif;
    // init fills the keys 0..=3; growing must keep key 3 (upstream: lost)
    let (e, a) = S::init(&p, e0(), 3, &mut |_, e, k| Ok((e, 10 * k))).unwrap();
    let (e, a) = S::expand_and_copy(&p, e, a, 6).unwrap();
    let (e, v) = S::get(&p, e, 3, &a).unwrap();
    assert_eq!(v, Some(30));
    assert_eq!(n(&e), 0);
    // shrinking to 2 keeps the keys 0..=2, and folds work (upstream: the
    // array was one slot short and the fold raised "index out of bounds")
    let (e, b) = S::expand_and_copy(&p, e, a, 2).unwrap();
    let (e, keys) = S::fold(&p, e, &mut |_, e, k, _, mut l: Vec<i64>| {
        l.push(k);
        Ok((e, l))
    }, &b, Vec::new())
    .unwrap();
    assert_eq!(keys, vec![0, 1, 2]);
    assert_eq!(n(&e), 0);
    // a negative size is logged (upstream: Invalid_argument "Array.sub")
    let (e, _) = S::expand_and_copy(&p, e, b, -1).unwrap();
    assert_eq!(n(&e), 1);
}

#[test]
fn ub42_fold2_visits_the_keys_of_the_larger_storage() {
    let p = p();
    type S = IntStorageImperatif;
    let (e, a) = S::init(&p, e0(), 1, &mut |_, e, k| Ok((e, k))).unwrap();
    let (e, b) = S::init(&p, e, 4, &mut |_, e, k| Ok((e, k))).unwrap();
    let (_, seen) = S::fold2(
        &p,
        e,
        &mut |_, e, k, _, mut l: Vec<(i64, char)>| {
            l.push((k, 'f'));
            Ok((e, l))
        },
        &mut |_, e, k, _, mut l: Vec<(i64, char)>| {
            l.push((k, 'g'));
            Ok((e, l))
        },
        &mut |_, e, k, _, _, mut l: Vec<(i64, char)>| {
            l.push((k, 'h'));
            Ok((e, l))
        },
        &a,
        &b,
        Vec::new(),
    )
    .unwrap();
    // upstream: [(0,'h'), (1,'h')] only
    assert_eq!(seen, vec![(0, 'h'), (1, 'h'), (2, 'g'), (3, 'g'), (4, 'g')]);
}

#[test]
fn ub43_free_removes_the_key_from_the_key_list() {
    let p = p();
    type Q = QuickNearlyInfImperatif;
    let (e, a) = Q::create(&p, e0(), 4).unwrap();
    let (e, a) = Q::set(&p, e, 1, 'a', a).unwrap();
    let (e, a) = Q::set(&p, e, 2, 'b', a).unwrap();
    let (e, a) = Q::free(&p, e, 1, a).unwrap();
    let (e, keys) = Q::key_list(&p, e, &a).unwrap();
    assert_eq!(keys, vec![2]);
    // a fold logs nothing (upstream: "133:1" and a warning for the freed key)
    let (e, _) = Q::fold(&p, e, &mut |_, e, _, _, c: usize| Ok((e, c + 1)), &a, 0).unwrap();
    assert_eq!(n(&e), 0);
    // set again: listed once (upstream: twice)
    let (e, a) = Q::set(&p, e, 1, 'c', a).unwrap();
    let (_, c) = Q::fold(&p, e, &mut |_, e, _, _, c: usize| Ok((e, c + 1)), &a, 0).unwrap();
    assert_eq!(c, 2);
}

#[test]
fn ub44_ub45_fold_with_interruption_keeps_errors_and_visits_oldest_first() {
    let p = p();
    type Q = QuickKeyList<IntStorageImperatif>;
    let (e, a) = Q::create(&p, e0(), 4).unwrap();
    let (e, a) = Q::set(&p, e, 3, (), a).unwrap();
    let (e, a) = Q::set(&p, e, 1, (), a).unwrap();
    let (e, a) = Q::set(&p, e, 2, (), a).unwrap();
    // every step logs a warning: all three are kept (upstream: only the
    // last step's), in the order of insertion (upstream: newest first)
    let (e, order) = Q::fold_with_interruption(
        &p,
        e,
        &mut |p, e, k, _, mut l: Vec<i64>| {
            l.push(k);
            Ok((warn(p, e, ("test", k), "", Exn::Exit, ()).0, l))
        },
        &a,
        Vec::new(),
    )
    .unwrap();
    assert_eq!(order, vec![3, 1, 2]);
    assert_eq!(n(&e), 3);
    // for_all: oldest first too (upstream: newest first)
    let mut seen = Vec::new();
    let (_, b) = Q::for_all(
        &p,
        e0(),
        &mut |_, e, k, _| {
            seen.push(k);
            Ok((e, true))
        },
        &a,
    )
    .unwrap();
    assert!(b);
    assert_eq!(seen, vec![3, 1, 2]);
}

#[test]
fn ub46_removing_a_missing_key_is_logged() {
    let p = p();
    let m: Map<i64, i64> = Map::empty().add(1, 10);
    // upstream: Failure raised
    let (e, m2) = map::remove(&p, e0(), &2, &m);
    assert_eq!(n(&e), 1);
    assert_eq!(m2.find_option(&1), Some(&10));
    let (e, m3) = map::remove(&p, e0(), &1, &m);
    assert_eq!(n(&e), 0);
    assert!(m3.is_empty());
}

#[test]
fn ub47_set_diff_is_symmetric() {
    let p = p();
    // upstream: {1} diff {2} = {1}
    let (_, d) = set::diff(&p, e0(), &s(&[1]), &s(&[2]));
    assert_eq!(d.elements(), vec![1, 2]);
    let (_, d) = set::diff(&p, e0(), &s(&[]), &s(&[2, 5]));
    assert_eq!(d.elements(), vec![2, 5]);
    let (_, d) = set::diff(&p, e0(), &s(&[1, 2, 3, 7]), &s(&[2, 3, 4]));
    assert_eq!(d.elements(), vec![1, 4, 7]);
    let (_, m) = set::minus(&p, e0(), &s(&[1, 2, 3, 7]), &s(&[2, 3, 4]));
    assert_eq!(m.elements(), vec![1, 7]);
}

#[test]
fn ub48_map2_keeps_the_errors_of_the_right_subtree() {
    let p = p();
    // keys in both maps; every callback logs: one warning per key
    let m1: Map<i64, i64> = (0..7).fold(Map::empty(), |m, k| m.add(k, k));
    let m2: Map<i64, i64> = (0..7).fold(Map::empty(), |m, k| m.add(k, k));
    let (e, _) = map::map2(
        &p,
        e0(),
        &mut |p, e, x: &i64| (warn(p, e, ("f", 1), "", Exn::Exit, ()).0, *x),
        &mut |p, e, x: &i64| (warn(p, e, ("g", 1), "", Exn::Exit, ()).0, *x),
        &mut |p, e, x: &i64, y: &i64| (warn(p, e, ("h", 1), "", Exn::Exit, ()).0, x + y),
        &m1,
        &m2,
    );
    // upstream: the warnings logged in the right subtrees were dropped
    assert_eq!(n(&e), 7);
}

#[test]
fn ub49_proj2_overwrites_colliding_pairs_silently() {
    let p = p();
    let m: Map<i64, i64> = Map::empty().add(1, 10).add(2, 20).add(3, 30);
    // 1 and 2 project to the same pair (0, 0)
    let (e, r) = proj2::proj2(
        &p,
        e0(),
        &mut |k: &i64| i64::from(*k == 3),
        &mut |_k: &i64| 0i64,
        &0i64,
        &mut |_, _, acc: &i64, x: &i64| acc + x,
        &m,
    );
    // upstream: "Attempt to add an association over a former one"
    assert_eq!(n(&e), 0);
    assert_eq!(r.find_option(&0).and_then(|s| s.find_option(&0)), Some(&30));
    assert_eq!(r.find_option(&1).and_then(|s| s.find_option(&0)), Some(&30));
}

#[test]
fn ub50_unsafe_allocate_unstabilizes_the_dictionary() {
    let p = p();
    type D = Dictionary<i64, String, i64>;
    let d = D::init();
    let (e, (k0, _, _, d)) = D::unsafe_allocate(&p, e0(), 7, "a".to_string(), &mut |k| k, &d);
    let d = D::stabilize(&d);
    let (e, (k1, _, _, d)) = D::unsafe_allocate(&p, e, 8, "b".to_string(), &mut |k| k, &d);
    assert_eq!((k0, k1), (0, 1));
    // upstream: None and a "missing entry" warning (still stabilized)
    let (e, r) = D::translate(&p, e, k1, &d);
    assert_eq!(r.map(|(v, a, _)| (v, a)), Some((8, "b".to_string())));
    assert_eq!(n(&e), 0);
}

#[test]
fn ub51_inter_list_is_increasing_and_chains() {
    let cmp = &mut |a: &i64, b: &i64| a.cmp(b);
    // upstream: [3; 2; 1]
    assert_eq!(inter_list(cmp, &[1, 2, 3], &[1, 2, 3]), vec![1, 2, 3]);
    assert_eq!(inter_list(cmp, &[0, 1, 3, 5, 8], &[1, 2, 3, 8, 9]), vec![1, 3, 8]);
    // the chain of Usual_domains.glb_list: upstream [2]
    let first = inter_list(cmp, &[1, 2], &[1, 2]);
    assert_eq!(inter_list(cmp, &[1, 2], &first), vec![1, 2]);
}
