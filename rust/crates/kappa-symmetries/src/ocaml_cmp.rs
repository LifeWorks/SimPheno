//! OCaml's polymorphic `compare` on the values where the symmetries code
//! uses it to choose something observable.

use kappa_ds::set::Set;
use std::cmp::Ordering;

/// `compare` on a `SetMap` set (`Empty | Node of t * elt * t * int * int`):
/// the tree, not its contents (`Empty` is an immediate, smaller than any
/// block; nodes compare their fields left to right)
pub fn compare_set<T: Ord + Clone>(a: &Set<T>, b: &Set<T>) -> Ordering {
    match (a.view(), b.view()) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some((l1, v1, r1)), Some((l2, v2, r2))) => compare_set(l1, l2)
            .then_with(|| v1.cmp(v2))
            .then_with(|| compare_set(r1, r2))
            .then_with(|| a.height().cmp(&b.height()))
            .then_with(|| a.size().cmp(&b.size())),
    }
}
