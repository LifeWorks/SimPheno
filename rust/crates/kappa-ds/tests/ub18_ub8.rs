//! UB-18 and UB-8 (`SetMap`), fixed in Rust (docs/rust-rewrite/UPSTREAM_BUGS.md).
//!
//! UB-18: `Set::disjoint_union a b` is `None` iff `a` and `b` intersect, else
//! `Some (union a b)`; OCaml ignored the `split` flag and could answer
//! `Some` for sets sharing the split element. UB-8: `Map::union` keeps every
//! key (the second map winning on shared keys) and gives a search tree.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_ds::map::Map;
use kappa_ds::set::Set;
use proptest::prelude::*;

fn set(l: &[i64]) -> Set<i64> {
    l.iter().fold(Set::empty(), |s, x| s.add(*x))
}

/// The KaSim shape of the bug: two height-2 renaming images sharing their
/// root (the agent matched by both CC roots), other elements distinct.
#[test]
fn ub18_shared_split_root_is_a_clash() {
    let a = set(&[5, 9]); // root 5
    let b = set(&[5, 2]); // root 5
    assert_eq!(a.height(), 2);
    assert_eq!(b.height(), 2);
    assert!(Set::disjoint_union(&a, &b).is_none());
    assert!(!Set::disjoint_union_is_some(&a, &b));
    let c = set(&[6, 2]);
    assert_eq!(Set::disjoint_union(&a, &c).unwrap().elements(), vec![2, 5, 6, 9]);
}

proptest! {
    #[test]
    fn ub18_disjoint_union_iff_disjoint(a in proptest::collection::vec(0i64..40, 0..25),
                                        b in proptest::collection::vec(0i64..40, 0..25)) {
        let (sa, sb) = (set(&a), set(&b));
        let inter = sa.elements().iter().any(|x| sb.mem(x));
        match Set::disjoint_union(&sa, &sb) {
            None => prop_assert!(inter),
            Some(u) => {
                prop_assert!(!inter);
                prop_assert_eq!(u.elements(), Set::union(&sa, &sb).elements());
            }
        }
        prop_assert_eq!(Set::disjoint_union_is_some(&sa, &sb), !inter);
    }

    #[test]
    fn ub8_union_keeps_every_key(a in proptest::collection::vec((0i64..40, 0i64..5), 0..25),
                                 b in proptest::collection::vec((0i64..40, 0i64..5), 0..25)) {
        let ma = a.iter().fold(Map::empty(), |m: Map<i64, i64>, (k, v)| m.add(*k, *v));
        let mb = b.iter().fold(Map::empty(), |m: Map<i64, i64>, (k, v)| m.add(*k, *v));
        let u = ma.union(&mb);
        prop_assert!(u.check_invariants(false).is_ok());
        let mut exp: std::collections::BTreeMap<i64, i64> = ma.bindings().into_iter().collect();
        exp.extend(mb.bindings());
        prop_assert_eq!(u.bindings(), exp.into_iter().collect::<Vec<_>>());
    }
}
