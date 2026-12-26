//! Port of core/KaSa_rep/more_datastructures/map_wrapper.ml (`Map_wrapper`)
//! together with the `*_with_logs` half of core/dataStructures/setMap.ml
//! that it lifts with `Exception.wrap`.
//!
//! `Map_wrapper.Make (S)` shares its types with `S`: a logged set is a
//! [`kappa_ds::set::Set`] and a logged map a [`kappa_ds::map::Map`] (the
//! exact AVL ports, whose shapes are observable). The OCaml modules
//! `Make(S).Set` and `Make(S).Map` are the modules [`set`] and [`map`] of
//! generic functions (`Ord::cmp` is `S.compare`); `Proj`/`Proj2` are
//! [`proj`] and [`proj2`].
//!
//! Faithfulness points:
//! * The `*_with_logs` functions follow setMap.ml on the tree itself
//!   (`add_while_testing_freshness` rebuilds the path even when the element
//!   is there; `remove_while_testing_existence` returns the tree itself
//!   when it is absent, so later physical-equality shortcuts behave as in
//!   OCaml). Where the logged and plain versions are the same code up to
//!   the unreachable `DeadCodeIsNotDead` case (`Map` `join`, `split`,
//!   `merge`, `union`, `update`, `diff`), the `kappa_ds` port is used.
//! * Warnings are `Exception.wrap parameters error "setMap.ml" (Some msg)
//!   exn` with setMap.ml's (partly stale) messages.
//! * Upstream bugs fixed here (batch b5; the OCaml oracle carries the
//!   same fixes, dev/oracle/known_diffs/UB-46.patch): `map::remove` of a
//!   missing key logs `Failure "Try to remove an association that is not
//!   defined in Map.remove"` (UB-46; upstream raised it, the `failwith`
//!   being evaluated before the warning); `set::diff` is the symmetric
//!   difference, as documented (UB-47; upstream computed `set1 \ set2`,
//!   the code of `minus`); `map2` (and so `map2z`) gives `h` the errors
//!   logged while handling the right subtree (UB-48); `Proj2` overwrites
//!   when two keys project to the same pair, without a warning (UB-49).

use kappa_ds::json::Json;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_params::exception::{warn, wrap};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use std::cmp::Ordering;

const SETMAP: &str = "setMap.ml";
const MAP_WRAPPER: &str = "core/KaSa_rep/more_datastructures/map_wrapper.ml";

/// `Exception.wrap parameters error file (Some msg) exn`
fn w(parameters: &Parameters, error: Errors, file: &str, msg: &str, exn: Exn) -> Errors {
    wrap(parameters, error, file, Some(msg), exn)
}

fn ord_int(o: Ordering) -> i64 {
    match o {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `Map_wrapper.Make(S).Set` (the `Set_with_logs` signature)
pub mod set {
    use super::*;

    pub fn empty<T: Ord + Clone>() -> Set<T> {
        Set::empty()
    }

    pub fn is_empty<T: Ord + Clone>(s: &Set<T>) -> bool {
        s.is_empty()
    }

    pub fn singleton<T: Ord + Clone>(x: T) -> Set<T> {
        Set::singleton(x)
    }

    pub fn is_singleton<T: Ord + Clone>(s: &Set<T>) -> bool {
        match s.view() {
            None => false,
            Some((l, _, r)) => l.is_empty() && r.is_empty(),
        }
    }

    // ---- setMap.ml, Set, *_with_logs ----

    /// `add_while_testing_freshness` (the flag: the element was not there)
    pub fn add_while_testing_freshness<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        new_val: T,
        set: &Set<T>,
    ) -> (Errors, bool, Set<T>) {
        match set.view() {
            None => (error, true, Set::singleton(new_val)),
            Some((left, value, right)) => match new_val.cmp(value) {
                Ordering::Equal => (error, false, set.clone()),
                Ordering::Less => {
                    let (error, b, left2) =
                        add_while_testing_freshness(parameters, error, new_val, left);
                    (
                        error,
                        b,
                        Set::make_balance(left2, value.clone(), right.clone()),
                    )
                }
                Ordering::Greater => {
                    let (error, b, right2) =
                        add_while_testing_freshness(parameters, error, new_val, right);
                    (
                        error,
                        b,
                        Set::make_balance(left.clone(), value.clone(), right2),
                    )
                }
            },
        }
    }

    /// `add_with_logs`
    fn add_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        x: T,
        set: &Set<T>,
    ) -> (Errors, Set<T>) {
        let (error, b, set) = add_while_testing_freshness(parameters, error, x, set);
        let error = if b {
            error
        } else {
            w(
                parameters,
                error,
                SETMAP,
                "SetMap line 300 an already elt has been added to a set",
                Exn::Failure("Set_and_Map.SET.add".into()),
            )
        };
        (error, set)
    }

    fn add_even_if_it_exists<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        x: T,
        set: &Set<T>,
    ) -> (Errors, Set<T>) {
        let (error, _, set) = add_while_testing_freshness(parameters, error, x, set);
        (error, set)
    }

    fn min_elt_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        set: &Set<T>,
    ) -> (Errors, Option<T>) {
        match set.view() {
            None => (
                w(
                    parameters,
                    error,
                    SETMAP,
                    "min_elt_with_logs, line 303",
                    Exn::NotFound,
                ),
                None,
            ),
            Some((l, v, _)) if l.is_empty() => (error, Some(v.clone())),
            Some((l, _, _)) => min_elt_with_logs(parameters, error, l),
        }
    }

    fn remove_min_elt_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        set: &Set<T>,
    ) -> (Errors, Set<T>) {
        match set.view() {
            None => (
                w(
                    parameters,
                    error,
                    SETMAP,
                    "remove_min_elt_with_logs, line 311",
                    Exn::NotFound,
                ),
                Set::empty(),
            ),
            Some((l, _, r)) if l.is_empty() => (error, r.clone()),
            Some((l, v, r)) => {
                let (error, l2) = remove_min_elt_with_logs(parameters, error, l);
                (error, Set::make_balance(l2, v.clone(), r.clone()))
            }
        }
    }

    fn merge_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        if s1.is_empty() {
            return (error, s2.clone());
        }
        if s2.is_empty() {
            return (error, s1.clone());
        }
        let (error, left2) = remove_min_elt_with_logs(parameters, error, s2);
        let (error, elt) = min_elt_with_logs(parameters, error, s2);
        match elt {
            None => (
                w(
                    parameters,
                    error,
                    SETMAP,
                    "merge_with_logs,line 339",
                    Exn::NotFound,
                ),
                s1.clone(),
            ),
            Some(elt) => (error, Set::make_balance(s1.clone(), elt, left2)),
        }
    }

    fn join_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        left: &Set<T>,
        value: T,
        right: &Set<T>,
    ) -> (Errors, Set<T>) {
        match (left.view(), right.view()) {
            (None, _) => add_with_logs(parameters, error, value, right),
            (_, None) => add_with_logs(parameters, error, value, left),
            (Some((ll, lv, lr)), Some((rl, rv, rr))) => {
                let lh = left.height();
                let rh = right.height();
                if lh > rh + 2 {
                    let (error, right2) = join_with_logs(parameters, error, lr, value, right);
                    (error, Set::make_balance(ll.clone(), lv.clone(), right2))
                } else if rh > lh + 2 {
                    let (error, left2) = join_with_logs(parameters, error, left, value, rl);
                    (error, Set::make_balance(left2, rv.clone(), rr.clone()))
                } else {
                    (error, Set::make_node(left.clone(), value, right.clone()))
                }
            }
        }
    }

    fn concat_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        if s1.is_empty() {
            return (error, s2.clone());
        }
        if s2.is_empty() {
            return (error, s1.clone());
        }
        let (error, left2) = remove_min_elt_with_logs(parameters, error, s2);
        let (error, elt) = min_elt_with_logs(parameters, error, s2);
        match elt {
            None => (
                w(
                    parameters,
                    error,
                    SETMAP,
                    "concat_with_logs,line 390",
                    Exn::NotFound,
                ),
                s1.clone(),
            ),
            Some(elt) => join_with_logs(parameters, error, s1, elt, &left2),
        }
    }

    type Triple<T> = (Set<T>, bool, Set<T>);

    fn split_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        x: &T,
        set: &Set<T>,
    ) -> (Errors, Triple<T>) {
        match set.view() {
            None => (error, (Set::empty(), false, Set::empty())),
            Some((left, v, right)) => match x.cmp(v) {
                Ordering::Equal => (error, (left.clone(), true, right.clone())),
                Ordering::Less => {
                    let (error, (ll, b, rl)) = split_with_logs(parameters, error, x, left);
                    let (error, rr) = join_with_logs(parameters, error, &rl, v.clone(), right);
                    (error, (ll, b, rr))
                }
                Ordering::Greater => {
                    let (error, (lr, b, rr)) = split_with_logs(parameters, error, x, right);
                    let (error, ll) = join_with_logs(parameters, error, left, v.clone(), &lr);
                    (error, (ll, b, rr))
                }
            },
        }
    }

    /// `remove_while_testing_existence` (the flag: the element was there)
    pub fn remove_while_testing_existence<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        x: &T,
        set: &Set<T>,
    ) -> (Errors, bool, Set<T>) {
        match set.view() {
            None => (error, false, set.clone()),
            Some((left, v, right)) => match x.cmp(v) {
                Ordering::Equal => {
                    let (error, s) = merge_with_logs(parameters, error, left, right);
                    (error, true, s)
                }
                Ordering::Less => {
                    let (error, b, left2) =
                        remove_while_testing_existence(parameters, error, x, left);
                    if left2.ptr_eq(left) {
                        // (b is false here: an element found below is
                        // always removed into a new tree)
                        (error, b, set.clone())
                    } else {
                        (error, b, Set::make_balance(left2, v.clone(), right.clone()))
                    }
                }
                Ordering::Greater => {
                    let (error, b, right2) =
                        remove_while_testing_existence(parameters, error, x, right);
                    if right2.ptr_eq(right) {
                        let error = if b {
                            w(parameters, error, SETMAP, "SetMap line 467", Exn::NotFound)
                        } else {
                            error
                        };
                        (error, b, set.clone())
                    } else {
                        (error, b, Set::make_balance(left.clone(), v.clone(), right2))
                    }
                }
            },
        }
    }

    type AddGen<T> = fn(&Parameters, Errors, T, &Set<T>) -> (Errors, Set<T>);

    /// UB-18 fix (KaSa logged variant): an element found by the `split` at
    /// the other set's root is in both sets; report it as `add_gen` does for
    /// a shared element in the singleton cases (`disjoint_union` logs
    /// "an already elt has been added", `union` logs nothing). OCaml ignored
    /// the flag (patched oracle: dev/oracle/known_diffs/UB-18.patch).
    fn shared_root<T: Ord + Clone>(add_gen: AddGen<T>, parameters: &Parameters, error: Errors, mem: bool, v: &T) -> Errors {
        if mem {
            add_gen(parameters, error, v.clone(), &Set::singleton(v.clone())).0
        } else {
            error
        }
    }

    fn union_gen<T: Ord + Clone>(
        add_gen: AddGen<T>,
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        match (s1.view(), s2.view()) {
            (None, _) => (error, s2.clone()),
            (_, None) => (error, s1.clone()),
            (Some((l1, v1, r1)), Some((l2, v2, r2))) => {
                let h1 = s1.height();
                let h2 = s2.height();
                if h1 > h2 {
                    if h2 == 1 {
                        add_gen(parameters, error, v2.clone(), s1)
                    } else {
                        let (error, (l2, mem, r2)) = split_with_logs(parameters, error, v1, s2);
                        let error = shared_root(add_gen, parameters, error, mem, v1);
                        let (error, left) = union_gen(add_gen, parameters, error, l1, &l2);
                        let (error, right) = union_gen(add_gen, parameters, error, r1, &r2);
                        join_with_logs(parameters, error, &left, v1.clone(), &right)
                    }
                } else if h1 == 1 {
                    add_gen(parameters, error, v1.clone(), s2)
                } else {
                    let (error, (l1, mem, r1)) = split_with_logs(parameters, error, v2, s1);
                    let error = shared_root(add_gen, parameters, error, mem, v2);
                    let (error, left) = union_gen(add_gen, parameters, error, &l1, l2);
                    let (error, right) = union_gen(add_gen, parameters, error, &r1, r2);
                    join_with_logs(parameters, error, &left, v2.clone(), &right)
                }
            }
        }
    }

    type Rec<T> = fn(&Parameters, Errors, &Set<T>, &Set<T>) -> (Errors, Set<T>);

    fn suture_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        (l1, v1, r1): (&Set<T>, &T, &Set<T>),
        (l2, b, r2): Triple<T>,
        f: Rec<T>,
    ) -> (Errors, Set<T>) {
        let (error, left) = f(parameters, error, l1, &l2);
        let (error, right) = f(parameters, error, r1, &r2);
        if b {
            join_with_logs(parameters, error, &left, v1.clone(), &right)
        } else {
            concat_with_logs(parameters, error, &left, &right)
        }
    }

    fn suture_not_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        (l1, v1, r1): (&Set<T>, &T, &Set<T>),
        (l2, b, r2): Triple<T>,
        f: Rec<T>,
    ) -> (Errors, Set<T>) {
        let (error, left) = f(parameters, error, l1, &l2);
        let (error, right) = f(parameters, error, r1, &r2);
        if b {
            concat_with_logs(parameters, error, &left, &right)
        } else {
            join_with_logs(parameters, error, &left, v1.clone(), &right)
        }
    }

    fn inter_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        match s1.view() {
            None => (error, Set::empty()),
            _ if s2.is_empty() => (error, Set::empty()),
            Some((l1, v1, r1)) => {
                let (error, t) = split_with_logs(parameters, error, v1, s2);
                suture_with_logs(parameters, error, (l1, v1, r1), t, inter_with_logs)
            }
        }
    }

    /// `diff_with_logs`: the symmetric difference (UB-47: upstream gave
    /// `empty` for an empty `set1`, i.e. the code of `minus_with_logs`)
    fn diff_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        match s1.view() {
            None => (error, s2.clone()),
            _ if s2.is_empty() => (error, s1.clone()),
            Some((l1, v1, r1)) => {
                let (error, t) = split_with_logs(parameters, error, v1, s2);
                suture_not_with_logs(parameters, error, (l1, v1, r1), t, diff_with_logs)
            }
        }
    }

    /// `minus_with_logs`
    fn minus_with_logs<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        match s1.view() {
            None => (error, Set::empty()),
            _ if s2.is_empty() => (error, s1.clone()),
            Some((l1, v1, r1)) => {
                let (error, t) = split_with_logs(parameters, error, v1, s2);
                suture_not_with_logs(parameters, error, (l1, v1, r1), t, minus_with_logs)
            }
        }
    }

    // ---- Map_wrapper.Make(S).Set ----

    /// `add` (logs "an already elt has been added to a set")
    pub fn add<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        x: T,
        s: &Set<T>,
    ) -> (Errors, Set<T>) {
        add_with_logs(parameters, error, x, s)
    }

    pub fn add_when_not_in<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        x: T,
        s: &Set<T>,
    ) -> (Errors, Set<T>) {
        let (error, _, s) = add_while_testing_freshness(parameters, error, x, s);
        (error, s)
    }

    /// `remove` (logs "Attempt to remove an elt that does not exist")
    pub fn remove<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        x: &T,
        s: &Set<T>,
    ) -> (Errors, Set<T>) {
        let (error, b, s) = remove_while_testing_existence(parameters, error, x, s);
        if b {
            (error, s)
        } else {
            (
                w(
                    parameters,
                    error,
                    SETMAP,
                    "SetMap line 481Attempt to remove an elt that does not exist",
                    Exn::NotFound,
                ),
                s,
            )
        }
    }

    pub fn union<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        union_gen(add_even_if_it_exists, parameters, error, s1, s2)
    }

    /// `disjoint_union` (logs for every common element)
    pub fn disjoint_union<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        union_gen(add_with_logs, parameters, error, s1, s2)
    }

    pub fn inter<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        inter_with_logs(parameters, error, s1, s2)
    }

    /// `diff`: the symmetric difference (UB-47; upstream `set1 \ set2`)
    pub fn diff<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        diff_with_logs(parameters, error, s1, s2)
    }

    pub fn minus<T: Ord + Clone>(
        parameters: &Parameters,
        error: Errors,
        s1: &Set<T>,
        s2: &Set<T>,
    ) -> (Errors, Set<T>) {
        minus_with_logs(parameters, error, s1, s2)
    }

    /// `cardinal` (= `size`)
    pub fn cardinal<T: Ord + Clone>(s: &Set<T>) -> i64 {
        s.size()
    }

    pub fn mem<T: Ord + Clone>(x: &T, s: &Set<T>) -> bool {
        s.mem(x)
    }

    /// pre-order: `p value || exists p left || exists p right`
    pub fn exists<T: Ord + Clone>(p: &mut dyn FnMut(&T) -> bool, s: &Set<T>) -> bool {
        match s.view() {
            None => false,
            Some((l, v, r)) => p(v) || exists(p, l) || exists(p, r),
        }
    }

    pub fn filter<T: Ord + Clone>(p: &mut dyn FnMut(&T) -> bool, s: &Set<T>) -> Set<T> {
        s.filter(p)
    }

    /// pre-order: `p value && for_all p left && for_all p right`
    pub fn for_all<T: Ord + Clone>(p: &mut dyn FnMut(&T) -> bool, s: &Set<T>) -> bool {
        match s.view() {
            None => true,
            Some((l, v, r)) => p(v) && for_all(p, l) && for_all(p, r),
        }
    }

    pub fn partition<T: Ord + Clone>(
        p: &mut dyn FnMut(&T) -> bool,
        s: &Set<T>,
    ) -> (Set<T>, Set<T>) {
        s.partition(p)
    }

    /// `compare` (lexicographic on the increasing enumerations)
    pub fn compare<T: Ord + Clone>(s1: &Set<T>, s2: &Set<T>) -> i64 {
        let a = s1.elements();
        let b = s2.elements();
        for (x, y) in a.iter().zip(b.iter()) {
            match x.cmp(y) {
                Ordering::Equal => {}
                c => return ord_int(c),
            }
        }
        ord_int(a.len().cmp(&b.len()))
    }

    pub fn equal<T: Ord + Clone>(s1: &Set<T>, s2: &Set<T>) -> bool {
        compare(s1, s2) == 0
    }

    pub fn subset<T: Ord + Clone>(s1: &Set<T>, s2: &Set<T>) -> bool {
        match (s1.view(), s2.view()) {
            (None, _) => true,
            (_, None) => false,
            (Some((l1, v1, r1)), Some((l2, v2, r2))) => match v1.cmp(v2) {
                Ordering::Equal => subset(l1, l2) && subset(r1, r2),
                Ordering::Less => {
                    subset(&Set::make_node(l1.clone(), v1.clone(), Set::empty()), l2)
                        && subset(r1, s2)
                }
                Ordering::Greater => {
                    subset(&Set::make_node(Set::empty(), v1.clone(), r1.clone()), r2)
                        && subset(l1, s2)
                }
            },
        }
    }

    /// increasing order
    pub fn iter<T: Ord + Clone>(f: &mut dyn FnMut(&T), s: &Set<T>) {
        s.iter_in_order(&mut |x| f(x));
    }

    /// increasing order
    pub fn fold<T: Ord + Clone, A>(f: &mut dyn FnMut(&T, A) -> A, s: &Set<T>, acc: A) -> A {
        s.fold(|x, a| f(x, a), acc)
    }

    /// decreasing order
    pub fn fold_inv<T: Ord + Clone, A>(f: &mut dyn FnMut(&T, A) -> A, s: &Set<T>, acc: A) -> A {
        match s.view() {
            None => acc,
            Some((l, v, r)) => {
                let acc = fold_inv(f, r, acc);
                let acc = f(v, acc);
                fold_inv(f, l, acc)
            }
        }
    }

    pub fn elements<T: Ord + Clone>(s: &Set<T>) -> Vec<T> {
        s.elements()
    }

    /// the root element
    pub fn choose<T: Ord + Clone>(s: &Set<T>) -> Option<T> {
        s.view().map(|(_, v, _)| v.clone())
    }

    pub fn min_elt<T: Ord + Clone>(s: &Set<T>) -> Option<T> {
        s.min_elt().cloned()
    }

    pub fn max_elt<T: Ord + Clone>(s: &Set<T>) -> Option<T> {
        s.max_elt().cloned()
    }
}

/// `Map_wrapper.Make(S).Map` (the `Map_with_logs` signature)
pub mod map {
    use super::*;

    /// `(parameters, error, data) -> error * data'` callbacks
    pub type MonadicF<'f, A, C> = dyn FnMut(&Parameters, Errors, &A) -> (Errors, C) + 'f;
    /// `(parameters, error, data, data') -> error * data''` callbacks
    pub type MonadicF2<'f, A, B, C> = dyn FnMut(&Parameters, Errors, &A, &B) -> (Errors, C) + 'f;
    /// `(parameters, error, key, data, acc) -> error * acc` callbacks
    pub type FoldF<'f, K, A, C> = dyn FnMut(&Parameters, Errors, &K, &A, C) -> (Errors, C) + 'f;
    /// `(parameters, error, key, data, data', acc) -> error * acc` callbacks
    pub type Fold2F<'f, K, A, B, C> =
        dyn FnMut(&Parameters, Errors, &K, &A, &B, C) -> (Errors, C) + 'f;

    pub fn empty<K: Ord + Clone, V: Clone>() -> Map<K, V> {
        Map::empty()
    }

    pub fn is_empty<K: Ord + Clone, V: Clone>(m: &Map<K, V>) -> bool {
        m.is_empty()
    }

    pub fn min_elt<K: Ord + Clone, V: Clone>(m: &Map<K, V>) -> Option<(K, V)> {
        m.min_elt().map(|(k, v)| (k.clone(), v.clone()))
    }

    pub fn mem<K: Ord + Clone, V: Clone>(k: &K, m: &Map<K, V>) -> bool {
        m.mem(k)
    }

    // ---- setMap.ml, Map, *_with_logs ----

    /// `add_while_testing_freshness` (the flag: the key was not bound);
    /// an existing binding keeps its key and gets the new data
    pub fn add_while_testing_freshness<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: K,
        data: V,
        m: &Map<K, V>,
    ) -> (Errors, bool, Map<K, V>) {
        match m.view() {
            None => (
                error,
                true,
                Map::make_node(Map::empty(), key, data, Map::empty()),
            ),
            Some((l, k, d, r)) => match key.cmp(k) {
                Ordering::Equal => (
                    error,
                    false,
                    Map::make_node(l.clone(), k.clone(), data, r.clone()),
                ),
                Ordering::Less => {
                    let (error, b, l2) =
                        add_while_testing_freshness(parameters, error, key, data, l);
                    (
                        error,
                        b,
                        Map::make_balance(l2, k.clone(), d.clone(), r.clone()),
                    )
                }
                Ordering::Greater => {
                    let (error, b, r2) =
                        add_while_testing_freshness(parameters, error, key, data, r);
                    (
                        error,
                        b,
                        Map::make_balance(l.clone(), k.clone(), d.clone(), r2),
                    )
                }
            },
        }
    }

    /// `add_with_logs`
    fn add_with_logs<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: K,
        data: V,
        m: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        let (error, b, m) = add_while_testing_freshness(parameters, error, key, data, m);
        if b {
            (error, m)
        } else {
            (
                w(
                    parameters,
                    error,
                    "setMap.ml ",
                    "core/dataStructures/setMap.ml line: 1360: Attempt to add an association over a former one in a map",
                    Exn::Failure("Set_and_Map.Map.add".into()),
                ),
                m,
            )
        }
    }

    /// `remove_while_testing_existence` (the flag: the key was bound)
    pub fn remove_while_testing_existence<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: &K,
        m: &Map<K, V>,
    ) -> (Errors, bool, Map<K, V>) {
        match m.view() {
            None => (error, false, Map::empty()),
            Some((l, k, d, r)) => match key.cmp(k) {
                Ordering::Equal => (error, true, Map::merge(l, r)),
                Ordering::Less => {
                    let (error, b, l2) = remove_while_testing_existence(parameters, error, key, l);
                    if l2.ptr_eq(l) {
                        // b is false here (OCaml raises Failure otherwise)
                        (error, b, m.clone())
                    } else {
                        (
                            error,
                            b,
                            Map::make_balance(l2, k.clone(), d.clone(), r.clone()),
                        )
                    }
                }
                Ordering::Greater => {
                    let (error, b, r2) = remove_while_testing_existence(parameters, error, key, r);
                    if r2.ptr_eq(r) {
                        (error, b, m.clone())
                    } else {
                        (
                            error,
                            b,
                            Map::make_balance(l.clone(), k.clone(), d.clone(), r2),
                        )
                    }
                }
            },
        }
    }

    fn monadic_fold<K: Ord + Clone, A: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, K, A, C>,
        m: &Map<K, A>,
        c: C,
    ) -> (Errors, C) {
        match m.view() {
            None => (error, c),
            Some((l, k, d, r)) => {
                let (error, c) = monadic_fold(parameters, error, f, l, c);
                let (error, c) = f(parameters, error, k, d, c);
                monadic_fold(parameters, error, f, r, c)
            }
        }
    }

    fn map_with_logs<K: Ord + Clone, B: Clone, C: Clone>(
        parameters: &Parameters,
        errors: Errors,
        f: &mut MonadicF<'_, B, C>,
        m: &Map<K, B>,
    ) -> (Errors, Map<K, C>) {
        match m.view() {
            None => (errors, Map::empty()),
            Some((l, k, d, r)) => {
                let (errors, l2) = map_with_logs(parameters, errors, f, l);
                let (errors, d2) = f(parameters, errors, d);
                let (error, r2) = map_with_logs(parameters, errors, f, r);
                (error, Map::make_node(l2, k.clone(), d2, r2))
            }
        }
    }

    /// `map2_with_logs` (UB-48: `h` gets the errors of the right subtree;
    /// upstream gave it the log from before the right subtree)
    #[allow(clippy::too_many_arguments)]
    fn map2_with_logs<K: Ord + Clone, A: Clone, B: Clone, C: Clone>(
        parameters: &Parameters,
        errors: Errors,
        f: &mut MonadicF<'_, A, C>,
        g: &mut MonadicF<'_, B, C>,
        h: &mut MonadicF2<'_, A, B, C>,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
    ) -> (Errors, Map<K, C>) {
        match m1.view() {
            None => {
                if m2.is_empty() {
                    (errors, Map::empty())
                } else {
                    map_with_logs(parameters, errors, g, m2)
                }
            }
            Some((l1, k1, d1, r1)) => {
                let (l2, d2, r2) = m2.split(k1);
                let (errors, left) = map2_with_logs(parameters, errors, f, g, h, l1, &l2);
                let (error, right) = map2_with_logs(parameters, errors, f, g, h, r1, &r2);
                let (error, data) = match d2 {
                    None => f(parameters, error, d1),
                    Some(d2) => h(parameters, error, d1, &d2),
                };
                (error, Map::join(left, k1.clone(), data, right))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fold2_with_logs<K: Ord + Clone, A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, K, A, C>,
        g: &mut FoldF<'_, K, B, C>,
        h: &mut Fold2F<'_, K, A, B, C>,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
        res: C,
    ) -> (Errors, C) {
        match (m1.view(), m2.is_empty()) {
            (None, true) => (error, res),
            (None, false) => monadic_fold(parameters, error, g, m2, res),
            (Some(_), true) => monadic_fold(parameters, error, f, m1, res),
            (Some((l1, k1, d1, r1)), false) => {
                let (l2, d2, r2) = m2.split(k1);
                let (error, res) = fold2_with_logs(parameters, error, f, g, h, l1, &l2, res);
                let (error, res) = match d2 {
                    None => f(parameters, error, k1, d1, res),
                    Some(d2) => h(parameters, error, k1, d1, &d2, res),
                };
                fold2_with_logs(parameters, error, f, g, h, r1, &r2, res)
            }
        }
    }

    fn fold2_sparse_with_logs<K: Ord + Clone, A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut Fold2F<'_, K, A, B, C>,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
        res: C,
    ) -> (Errors, C) {
        match m1.view() {
            None => (error, res),
            _ if m2.is_empty() => (error, res),
            Some((l1, k1, d1, r1)) => {
                let (l2, d2, r2) = m2.split(k1);
                let (error, res) = fold2_sparse_with_logs(parameters, error, f, l1, &l2, res);
                let (error, res) = match d2 {
                    None => (error, res),
                    Some(d2) => f(parameters, error, k1, d1, &d2, res),
                };
                fold2_sparse_with_logs(parameters, error, f, r1, &r2, res)
            }
        }
    }

    // ---- Map_wrapper.Make(S).Map ----

    /// `find_option` (logs `Not_found` when the key is not bound)
    pub fn find_option<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: &K,
        m: &Map<K, V>,
    ) -> (Errors, Option<V>) {
        match m.find_option(key) {
            Some(v) => (error, Some(v.clone())),
            None => (
                w(parameters, error, SETMAP, "line 659", Exn::NotFound),
                None,
            ),
        }
    }

    /// `find_default` (logs `Not_found` when the key is not bound)
    pub fn find_default<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        default: V,
        key: &K,
        m: &Map<K, V>,
    ) -> (Errors, V) {
        match m.find_option(key) {
            Some(v) => (error, v.clone()),
            None => (
                w(parameters, error, SETMAP, "line 669", Exn::NotFound),
                default,
            ),
        }
    }

    pub fn find_default_without_logs<K: Ord + Clone, V: Clone>(
        _parameters: &Parameters,
        error: Errors,
        default: V,
        key: &K,
        m: &Map<K, V>,
    ) -> (Errors, V) {
        (error, m.find_default(default, key))
    }

    pub fn find_option_without_logs<K: Ord + Clone, V: Clone>(
        _parameters: &Parameters,
        error: Errors,
        key: &K,
        m: &Map<K, V>,
    ) -> (Errors, Option<V>) {
        (error, m.find_option(key).cloned())
    }

    /// `add` (logs "Attempt to add an association over a former one", and
    /// overwrites)
    pub fn add<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: K,
        data: V,
        m: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        add_with_logs(parameters, error, key, data, m)
    }

    /// `overwrite` (warns when the key was not bound, and adds)
    pub fn overwrite<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: K,
        data: V,
        m: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        let (error, b, m) = add_while_testing_freshness(parameters, error, key, data, m);
        if b {
            warn(
                parameters,
                error,
                (MAP_WRAPPER, 463),
                "attempt to overwrite an association that does not exist",
                Exn::Failure("Attempt to overwrite an association that does not exist".into()),
                m,
            )
        } else {
            (error, m)
        }
    }

    pub fn add_or_overwrite<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: K,
        data: V,
        m: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        let (error, _, m) = add_while_testing_freshness(parameters, error, key, data, m);
        (error, m)
    }

    /// `remove`: logs `Failure "Try to remove an association that is not
    /// defined in Map.remove"` when the key is not bound (UB-46; upstream
    /// raised it)
    pub fn remove<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: &K,
        m: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        const MSG: &str = "Try to remove an association that is not defined in Map.remove";
        let (error, b, m) = remove_while_testing_existence(parameters, error, key, m);
        if b {
            (error, m)
        } else {
            (w(parameters, error, SETMAP, MSG, Exn::Failure(MSG.into())), m)
        }
    }

    pub fn remove_or_not<K: Ord + Clone, V: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: &K,
        m: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        let (error, _, m) = remove_while_testing_existence(parameters, error, key, m);
        (error, m)
    }

    /// `update m1 m2`: the bindings of `m2` override those of `m1`
    pub fn update<K: Ord + Clone, V: Clone>(
        _parameters: &Parameters,
        error: Errors,
        m1: &Map<K, V>,
        m2: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        (error, m1.update(m2))
    }

    pub fn map2<K: Ord + Clone, A: Clone, B: Clone, C: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut MonadicF<'_, A, C>,
        g: &mut MonadicF<'_, B, C>,
        h: &mut MonadicF2<'_, A, B, C>,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
    ) -> (Errors, Map<K, C>) {
        map2_with_logs(parameters, error, f, g, h, m1, m2)
    }

    /// `map2z` (logs `Not_found` for every key bound in one map only)
    pub fn map2z<K: Ord + Clone, A: Clone>(
        parameters: &Parameters,
        error: Errors,
        h: &mut MonadicF2<'_, A, A, A>,
        m1: &Map<K, A>,
        m2: &Map<K, A>,
    ) -> (Errors, Map<K, A>) {
        map2_with_logs(
            parameters,
            error,
            &mut |p, e, a: &A| {
                (
                    w(
                        p,
                        e,
                        SETMAP,
                        "line 1248, incompatible maps in map2z_safe",
                        Exn::NotFound,
                    ),
                    a.clone(),
                )
            },
            &mut |p, e, a: &A| {
                (
                    w(
                        p,
                        e,
                        SETMAP,
                        "line 1251, incompatible maps in map2z_safe",
                        Exn::NotFound,
                    ),
                    a.clone(),
                )
            },
            h,
            m1,
            m2,
        )
    }

    /// `fold2z` (logs `Not_found` for every key bound in one map only)
    pub fn fold2z<K: Ord + Clone, A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        h: &mut Fold2F<'_, K, A, B, C>,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
        c: C,
    ) -> (Errors, C) {
        fold2_with_logs(
            parameters,
            error,
            &mut |p, e, _, _, c| {
                (
                    w(
                        p,
                        e,
                        SETMAP,
                        "line 1248, incompatible maps in fold2z_safe",
                        Exn::NotFound,
                    ),
                    c,
                )
            },
            &mut |p, e, _, _, c| {
                (
                    w(
                        p,
                        e,
                        SETMAP,
                        "line 1251, incompatible maps in fold2z_safe",
                        Exn::NotFound,
                    ),
                    c,
                )
            },
            h,
            m1,
            m2,
            c,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fold2<K: Ord + Clone, A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, K, A, C>,
        g: &mut FoldF<'_, K, B, C>,
        h: &mut Fold2F<'_, K, A, B, C>,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
        c: C,
    ) -> (Errors, C) {
        fold2_with_logs(parameters, error, f, g, h, m1, m2, c)
    }

    /// `iter2`
    #[allow(clippy::type_complexity)]
    pub fn iter2<K: Ord + Clone, A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&Parameters, Errors, &K, &A) -> Errors,
        g: &mut dyn FnMut(&Parameters, Errors, &K, &B) -> Errors,
        h: &mut dyn FnMut(&Parameters, Errors, &K, &A, &B) -> Errors,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
    ) -> Errors {
        fold2_with_logs(
            parameters,
            error,
            &mut |p, e, k, a, ()| (f(p, e, k, a), ()),
            &mut |p, e, k, b, ()| (g(p, e, k, b), ()),
            &mut |p, e, k, a, b, ()| (h(p, e, k, a, b), ()),
            m1,
            m2,
            (),
        )
        .0
    }

    pub fn fold2_sparse<K: Ord + Clone, A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut Fold2F<'_, K, A, B, C>,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
        c: C,
    ) -> (Errors, C) {
        fold2_sparse_with_logs(parameters, error, f, m1, m2, c)
    }

    pub fn iter2_sparse<K: Ord + Clone, A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&Parameters, Errors, &K, &A, &B) -> Errors,
        m1: &Map<K, A>,
        m2: &Map<K, B>,
    ) -> Errors {
        fold2_sparse_with_logs(
            parameters,
            error,
            &mut |p, e, k, a, b, ()| (f(p, e, k, a, b), ()),
            m1,
            m2,
            (),
        )
        .0
    }

    /// `diff m1 m2` = (bindings of m1 not in m2 with the same data, and
    /// conversely)
    pub fn diff<K: Ord + Clone, V: Clone + PartialEq>(
        _parameters: &Parameters,
        error: Errors,
        m1: &Map<K, V>,
        m2: &Map<K, V>,
    ) -> (Errors, Map<K, V>, Map<K, V>) {
        let (a, b) = m1.diff(m2);
        (error, a, b)
    }

    pub fn diff_pred<K: Ord + Clone, V: Clone>(
        _parameters: &Parameters,
        error: Errors,
        pred: &dyn Fn(&V, &V) -> bool,
        m1: &Map<K, V>,
        m2: &Map<K, V>,
    ) -> (Errors, Map<K, V>, Map<K, V>) {
        let (a, b) = m1.diff_pred(m2, pred);
        (error, a, b)
    }

    pub fn merge<K: Ord + Clone, V: Clone>(
        _parameters: &Parameters,
        error: Errors,
        m1: &Map<K, V>,
        m2: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        (error, Map::merge(m1, m2))
    }

    /// `union` (SetMap's quirky union, see `kappa_ds::map`)
    pub fn union<K: Ord + Clone, V: Clone>(
        _parameters: &Parameters,
        error: Errors,
        m1: &Map<K, V>,
        m2: &Map<K, V>,
    ) -> (Errors, Map<K, V>) {
        (error, m1.union(m2))
    }

    /// `fold_restriction_with_missing_associations`: in increasing order of
    /// the elements of `set`, `f` on the bound ones, `g` on the others
    #[allow(clippy::type_complexity)]
    pub fn fold_restriction_with_missing_associations<K: Ord + Clone, A: Clone, B>(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&K, &A, (Errors, B)) -> (Errors, B),
        g: &mut dyn FnMut(&K, (Errors, B)) -> (Errors, B),
        set: &Set<K>,
        m: &Map<K, A>,
        res: B,
    ) -> (Errors, B) {
        match set.view() {
            None => (error, res),
            Some((l1, k1, r1)) => {
                let (l2, d2, r2) = m.split(k1);
                let (error, res) = fold_restriction_with_missing_associations(
                    parameters, error, f, g, l1, &l2, res,
                );
                let (error, res) = match d2 {
                    None => g(k1, (error, res)),
                    Some(d2) => f(k1, &d2, (error, res)),
                };
                fold_restriction_with_missing_associations(parameters, error, f, g, r1, &r2, res)
            }
        }
    }

    pub fn fold_restriction<K: Ord + Clone, A: Clone, B>(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&K, &A, (Errors, B)) -> (Errors, B),
        set: &Set<K>,
        m: &Map<K, A>,
        res: B,
    ) -> (Errors, B) {
        fold_restriction_with_missing_associations(parameters, error, f, &mut |_, x| x, set, m, res)
    }

    /// increasing keys
    pub fn iter<K: Ord + Clone, V: Clone>(f: &mut dyn FnMut(&K, &V), m: &Map<K, V>) {
        m.iter(f)
    }

    /// increasing keys
    pub fn fold<K: Ord + Clone, V: Clone, B>(
        f: &mut dyn FnMut(&K, &V, B) -> B,
        m: &Map<K, V>,
        b: B,
    ) -> B {
        m.fold(b, f)
    }

    pub fn mapi<K: Ord + Clone, V: Clone, W: Clone>(
        f: &mut dyn FnMut(&K, &V) -> W,
        m: &Map<K, V>,
    ) -> Map<K, W> {
        m.mapi(f)
    }

    pub fn map<K: Ord + Clone, V: Clone, W: Clone>(
        f: &mut dyn FnMut(&V) -> W,
        m: &Map<K, V>,
    ) -> Map<K, W> {
        m.map(f)
    }

    /// root, then right subtree, then left subtree
    pub fn for_all<K: Ord + Clone, V: Clone>(
        p: &mut dyn FnMut(&K, &V) -> bool,
        m: &Map<K, V>,
    ) -> bool {
        m.for_all(p)
    }

    /// pre-order search
    pub fn filter_one<K: Ord + Clone, V: Clone>(
        p: &mut dyn FnMut(&K, &V) -> bool,
        m: &Map<K, V>,
    ) -> Option<(K, V)> {
        m.filter_one(p).map(|(k, v)| (k.clone(), v.clone()))
    }

    pub fn compare<K: Ord + Clone, V: Clone>(
        cmp: &mut dyn FnMut(&V, &V) -> i64,
        m1: &Map<K, V>,
        m2: &Map<K, V>,
    ) -> i64 {
        let a = m1.bindings();
        let b = m2.bindings();
        for ((k1, d1), (k2, d2)) in a.iter().zip(b.iter()) {
            match k1.cmp(k2) {
                Ordering::Equal => {}
                c => return ord_int(c),
            }
            let c = cmp(d1, d2);
            if c != 0 {
                return c;
            }
        }
        ord_int(a.len().cmp(&b.len()))
    }

    pub fn equal<K: Ord + Clone, V: Clone>(
        eq: &mut dyn FnMut(&V, &V) -> bool,
        m1: &Map<K, V>,
        m2: &Map<K, V>,
    ) -> bool {
        compare(&mut |x, y| if eq(x, y) { 0 } else { 1 }, m1, m2) == 0
    }

    pub fn bindings<K: Ord + Clone, V: Clone>(m: &Map<K, V>) -> Vec<(K, V)> {
        m.bindings()
    }

    /// `to_json ?lab_key ?lab_value key_to_json value_to_json map`
    /// (`None` labels: "key"/"value")
    pub fn to_json<K: Ord + Clone, V: Clone>(
        lab_key: Option<&str>,
        lab_value: Option<&str>,
        key_to_json: &mut dyn FnMut(&K) -> Json,
        value_to_json: &mut dyn FnMut(&V) -> Json,
        m: &Map<K, V>,
    ) -> Json {
        let lk = lab_key.unwrap_or("key");
        let lv = lab_value.unwrap_or("value");
        let mut l = Vec::new();
        m.iter(&mut |k, v| {
            l.push(Json::Assoc(vec![
                (lk.to_string(), key_to_json(k)),
                (lv.to_string(), value_to_json(v)),
            ]));
        });
        Json::List(l)
    }

    /// `of_json ?lab_key ?lab_value ?error_msg json_to_key json_to_value
    /// json` (JsonUtil.to_map with SetMap's plain `add`); the converters'
    /// `Not_found` and missing labels become `Type_error (error_msg, x)`;
    /// the value is converted before the key (OCaml evaluates the
    /// arguments of `add` right to left)
    #[allow(clippy::type_complexity)]
    pub fn of_json<K: Ord + Clone, V: Clone>(
        lab_key: Option<&str>,
        lab_value: Option<&str>,
        error_msg: Option<&str>,
        json_to_key: &mut dyn FnMut(&Json) -> Result<K, Exn>,
        json_to_value: &mut dyn FnMut(&Json) -> Result<V, Exn>,
        json: &Json,
    ) -> Result<Map<K, V>, Exn> {
        let lk = lab_key.unwrap_or("key");
        let lv = lab_value.unwrap_or("value");
        let msg = error_msg.map_or_else(
            || "Not a correct `map`: couldn't import from json.".to_string(),
            str::to_string,
        );
        let type_error = |x: &Json| Exn::TypeError(msg.clone(), x.clone());
        match json {
            Json::List(l) => {
                let mut m = Map::empty();
                for x in l {
                    match x {
                        Json::Assoc(a) if a.len() == 2 => {
                            let assoc =
                                |lab: &str| a.iter().find(|(k, _)| k == lab).map(|(_, v)| v);
                            let not_found =
                                |r: Exn| if r == Exn::NotFound { type_error(x) } else { r };
                            let v = match assoc(lv) {
                                None => return Err(type_error(x)),
                                Some(j) => json_to_value(j).map_err(not_found)?,
                            };
                            let k = match assoc(lk) {
                                None => return Err(type_error(x)),
                                Some(j) => json_to_key(j).map_err(not_found)?,
                            };
                            m = m.add(k, v);
                        }
                        x => return Err(type_error(x)),
                    }
                }
                Ok(m)
            }
            x => Err(type_error(x)),
        }
    }
}

/// `Map_wrapper.Proj (A) (B)`
pub mod proj {
    use super::*;

    /// `proj_map f parameter error identity_elt merge map`: maps each
    /// `f(a)` to the merge of the images of its antecedents
    pub fn proj_map<KA: Ord + Clone, KB: Ord + Clone, A: Clone, B: Clone>(
        f: &mut dyn FnMut(&KA) -> KB,
        parameters: &Parameters,
        error: Errors,
        identity_elt: &B,
        merge: &mut dyn FnMut(&B, &A) -> B,
        m: &Map<KA, A>,
    ) -> (Errors, Map<KB, B>) {
        m.fold(
            (error, Map::empty()),
            &mut |key_a, data_a, (error, map_b)| {
                let key_b = f(key_a);
                match map::find_option_without_logs(parameters, error, &key_b, &map_b) {
                    (error, None) => map::add_or_overwrite(
                        parameters,
                        error,
                        key_b,
                        merge(identity_elt, data_a),
                        &map_b,
                    ),
                    (error, Some(old)) => {
                        map::add_or_overwrite(parameters, error, key_b, merge(&old, data_a), &map_b)
                    }
                }
            },
        )
    }

    #[allow(clippy::type_complexity)]
    pub fn monadic_proj_map_i<KA: Ord + Clone, KB: Ord + Clone, A: Clone, B: Clone>(
        f: &mut dyn FnMut(&Parameters, Errors, &KA) -> (Errors, KB),
        parameters: &Parameters,
        error: Errors,
        identity_elt: &B,
        merge: &mut dyn FnMut(&Parameters, Errors, &B, &KA, &A) -> (Errors, B),
        m: &Map<KA, A>,
    ) -> (Errors, Map<KB, B>) {
        m.fold(
            (error, Map::empty()),
            &mut |key_a, data_a, (error, map_b)| {
                let (error, key_b) = f(parameters, error, key_a);
                match map::find_option_without_logs(parameters, error, &key_b, &map_b) {
                    (error, None) => {
                        let (error, d) = merge(parameters, error, identity_elt, key_a, data_a);
                        map::add_or_overwrite(parameters, error, key_b, d, &map_b)
                    }
                    (error, Some(old)) => {
                        let (error, d) = merge(parameters, error, &old, key_a, data_a);
                        map::add_or_overwrite(parameters, error, key_b, d, &map_b)
                    }
                }
            },
        )
    }

    #[allow(clippy::type_complexity)]
    pub fn monadic_proj_map<KA: Ord + Clone, KB: Ord + Clone, A: Clone, B: Clone>(
        f: &mut dyn FnMut(&Parameters, Errors, &KA) -> (Errors, KB),
        parameters: &Parameters,
        error: Errors,
        identity_elt: &B,
        merge: &mut dyn FnMut(&Parameters, Errors, &B, &A) -> (Errors, B),
        m: &Map<KA, A>,
    ) -> (Errors, Map<KB, B>) {
        monadic_proj_map_i(
            f,
            parameters,
            error,
            identity_elt,
            &mut |p, e, old, _, d| merge(p, e, old, d),
            m,
        )
    }

    pub fn partition_set<KA: Ord + Clone, KB: Ord + Clone>(
        f: &mut dyn FnMut(&KA) -> KB,
        parameters: &Parameters,
        error: Errors,
        s: &Set<KA>,
    ) -> (Errors, Map<KB, Set<KA>>) {
        s.fold(
            |key_a, (error, map_b): (Errors, Map<KB, Set<KA>>)| {
                let key_b = f(key_a);
                match map::find_option_without_logs(parameters, error, &key_b, &map_b) {
                    (error, None) => map::add_or_overwrite(
                        parameters,
                        error,
                        key_b,
                        Set::singleton(key_a.clone()),
                        &map_b,
                    ),
                    (error, Some(old)) => {
                        let (error, newset) = set::add(parameters, error, key_a.clone(), &old);
                        map::add_or_overwrite(parameters, error, key_b, newset, &map_b)
                    }
                }
            },
            (error, Map::empty()),
        )
    }

    pub fn monadic_partition_set<KA: Ord + Clone, KB: Ord + Clone>(
        f: &mut dyn FnMut(&Parameters, Errors, &KA) -> (Errors, KB),
        parameters: &Parameters,
        error: Errors,
        s: &Set<KA>,
    ) -> (Errors, Map<KB, Set<KA>>) {
        s.fold(
            |key_a, (error, map_b): (Errors, Map<KB, Set<KA>>)| {
                let (error, key_b) = f(parameters, error, key_a);
                match map::find_option_without_logs(parameters, error, &key_b, &map_b) {
                    (error, None) => map::add_or_overwrite(
                        parameters,
                        error,
                        key_b,
                        Set::singleton(key_a.clone()),
                        &map_b,
                    ),
                    (error, Some(old)) => {
                        let (error, d) =
                            set::add_when_not_in(parameters, error, key_a.clone(), &old);
                        map::add_or_overwrite(parameters, error, key_b, d, &map_b)
                    }
                }
            },
            (error, Map::empty()),
        )
    }

    pub fn proj_set<KA: Ord + Clone, KB: Ord + Clone>(
        f: &mut dyn FnMut(&KA) -> KB,
        parameters: &Parameters,
        error: Errors,
        s: &Set<KA>,
    ) -> (Errors, Set<KB>) {
        s.fold(
            |key_a, (error, set_b): (Errors, Set<KB>)| {
                set::add_when_not_in(parameters, error, f(key_a), &set_b)
            },
            (error, Set::empty()),
        )
    }

    pub fn monadic_proj_set<KA: Ord + Clone, KB: Ord + Clone>(
        f: &mut dyn FnMut(&Parameters, Errors, &KA) -> (Errors, KB),
        parameters: &Parameters,
        error: Errors,
        s: &Set<KA>,
    ) -> (Errors, Set<KB>) {
        s.fold(
            |key_a, (error, set_b): (Errors, Set<KB>)| {
                let (error, key_b) = f(parameters, error, key_a);
                set::add_when_not_in(parameters, error, key_b, &set_b)
            },
            (error, Set::empty()),
        )
    }
}

/// `Map_wrapper.Proj2 (A) (B) (C)`
pub mod proj2 {
    use super::*;

    /// `proj2 parameter error f g identity_elt merge map`
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    pub fn proj2<KA: Ord + Clone, KB: Ord + Clone, KC: Ord + Clone, A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&KA) -> KB,
        g: &mut dyn FnMut(&KA) -> KC,
        identity_elt: &B,
        merge: &mut dyn FnMut(&Parameters, Errors, &B, &A) -> B,
        m: &Map<KA, A>,
    ) -> (Errors, Map<KB, Map<KC, B>>) {
        m.fold(
            (error, Map::empty()),
            &mut |key_a, data_a, (error, map_b)| {
                let key_b = f(key_a);
                let key_c = g(key_a);
                let (error, submap) =
                    map::find_default_without_logs(parameters, error, Map::empty(), &key_b, &map_b);
                let (error, find_default) = map::find_default_without_logs(
                    parameters,
                    error,
                    identity_elt.clone(),
                    &key_c,
                    &submap,
                );
                let d = merge(parameters, error.clone(), &find_default, data_a);
                // UB-49: overwrite (upstream `add` warned on colliding pairs)
                let (error, submap) = map::add_or_overwrite(parameters, error, key_c, d, &submap);
                map::add_or_overwrite(parameters, error, key_b, submap, &map_b)
            },
        )
    }

    /// `proj2_monadic parameter handler mvbdu_handler f g identity_elt merge map`
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    pub fn proj2_monadic<
        KA: Ord + Clone,
        KB: Ord + Clone,
        KC: Ord + Clone,
        A: Clone,
        B: Clone,
        H,
    >(
        parameters: &Parameters,
        handler: Errors,
        mvbdu_handler: H,
        f: &mut dyn FnMut(&KA) -> KB,
        g: &mut dyn FnMut(&KA) -> KC,
        identity_elt: &B,
        merge: &mut dyn FnMut(&Parameters, Errors, H, &B, &A) -> (Errors, H, B),
        m: &Map<KA, A>,
    ) -> (Errors, H, Map<KB, Map<KC, B>>) {
        m.fold((handler, mvbdu_handler, Map::empty()), &mut |key_a,
                                                             data_a,
                                                             (
            handler,
            mvbdu_handler,
            map_b,
        )| {
            let key_b = f(key_a);
            let key_c = g(key_a);
            let (handler, submap) =
                map::find_default_without_logs(parameters, handler, Map::empty(), &key_b, &map_b);
            let (handler, find_default) = map::find_default_without_logs(
                parameters,
                handler,
                identity_elt.clone(),
                &key_c,
                &submap,
            );
            let (handler, mvbdu_handler, d) =
                merge(parameters, handler, mvbdu_handler, &find_default, data_a);
            // UB-49: overwrite (upstream `add` warned on colliding pairs)
            let (handler, submap) = map::add_or_overwrite(parameters, handler, key_c, d, &submap);
            let (handler, add) = map::add_or_overwrite(parameters, handler, key_b, submap, &map_b);
            (handler, mvbdu_handler, add)
        })
    }
}
