//! Port of core/KaSa_rep/more_datastructures/misc_sa.ml (`Misc_sa`).
//!
//! OCaml lists are slices/vectors, head first. `inter_list` returns the
//! common elements in *decreasing* list order (upstream: `rev_inter_list`
//! already reverses back, and `inter_list` reverses again).

use kappa_logging::lfprintf;
use kappa_params::remanent_parameters::{get_logger, get_prefix, get_trace};
use kappa_params::remanent_parameters_sig::Parameters;
use std::cmp::Ordering;

/// `const_unit _ = ()`
pub fn const_unit<T>(_: T) {}

/// `array_of_list create set parameters error list`
pub fn array_of_list<P, E, D, T, X>(
    create: &mut dyn FnMut(&P, E, i64) -> Result<(E, D), X>,
    set: &mut dyn FnMut(&P, E, i64, &T, D) -> Result<(E, D), X>,
    parameters: &P,
    error: E,
    list: &[T],
) -> Result<(E, D), X> {
    let mut a = create(parameters, error, list.len() as i64)?;
    for (k, t) in list.iter().enumerate() {
        let (e, d) = a;
        a = set(parameters, e, k as i64, t, d)?;
    }
    Ok(a)
}

/// `unsome (error, x) f`
pub fn unsome<E, T>((error, x): (E, Option<T>), f: impl FnOnce(E) -> (E, T)) -> (E, T) {
    match x {
        None => f(error),
        Some(x) => (error, x),
    }
}

/// `trace parameters string`: prints `prefix ^ string ()` when tracing
pub fn trace(parameters: &Parameters, string: impl FnOnce() -> String) {
    if get_trace(parameters) {
        let s = string();
        lfprintf!(
            get_logger(parameters),
            "%s%s",
            get_prefix(parameters),
            s.as_str()
        );
    }
}

/// `inter_list compare l1 l2` (sorted lists; the intersection in the same
/// order: UB-51, upstream returned it in reverse order, so that chaining
/// two intersections, as `Usual_domains.glb_list` does in the views
/// domain, dropped common elements)
pub fn inter_list<A: Clone, B>(
    compare: &mut dyn FnMut(&A, &B) -> Ordering,
    l1: &[A],
    l2: &[B],
) -> Vec<A> {
    let mut rep = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < l1.len() && j < l2.len() {
        match compare(&l1[i], &l2[j]) {
            Ordering::Equal => {
                rep.push(l1[i].clone());
                i += 1;
                j += 1;
            }
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
        }
    }
    rep
}

/// `list_0_n k` = `[0; ...; k]`
pub fn list_0_n(k: i64) -> Vec<i64> {
    (0..=k).collect()
}

/// `list_minus l1 l2`: drops from `l1` the elements matching `l2` in
/// sequence
pub fn list_minus<T: PartialEq + Clone>(l1: &[T], l2: &[T]) -> Vec<T> {
    let mut rep = Vec::new();
    let mut j = 0;
    for t1 in l1 {
        if j < l2.len() && *t1 == l2[j] {
            j += 1;
        } else {
            rep.push(t1.clone());
        }
    }
    rep
}

/// `print_comma parameter bool comma`
pub fn print_comma(parameter: &Parameters, b: bool, comma: &str) {
    if b {
        lfprintf!(get_logger(parameter), "%s", comma);
    }
}

/// `fetch_array i array def` (`def` out of bounds)
pub fn fetch_array<T: Clone>(i: i64, array: &[Option<T>], def: T) -> T {
    if i < 0 {
        return def;
    }
    match array.get(i as usize) {
        Some(Some(x)) => x.clone(),
        _ => def,
    }
}
