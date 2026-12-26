//! Port of core/KaSa_rep/more_datastructures/working_list.ml
//! (`Working_list.WlMake (Ord)` on ints): a FIFO work list without
//! duplicates.
//!
//! The OCaml `t = in_list * out_list * pool` (two lists and a logged
//! `IntSet`) is a persistent value; here the two lists are vectors
//! (`in_list` in push order, `out_list` reversed so that its head is the
//! last element), so cloning an old work list is O(n). `pop` reverses the
//! in-list into the out-list when the latter is empty, like OCaml; a work
//! list whose pool is empty is empty even if its lists are not.

use crate::map_wrapper::set;
use kappa_ds::set::Set;
use kappa_logging::lfprintf;
use kappa_params::exception::check_point;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::get_logger;
use kappa_params::remanent_parameters_sig::Parameters;

const FILE: &str = "core/KaSa_rep/more_datastructures/working_list.ml";

/// `Working_list.local_trace`
pub const LOCAL_TRACE: bool = false;

/// `WlMake(Ord).t`
#[derive(Debug, Clone, Default)]
pub struct WorkList {
    /// in push order (the OCaml list reversed)
    in_list: Vec<i64>,
    /// reversed (the OCaml head is the last element)
    out_list: Vec<i64>,
    pool: Set<i64>,
}

/// `empty`
pub fn empty() -> WorkList {
    WorkList::default()
}

/// `is_empty` (the pool is empty)
pub fn is_empty(x: &WorkList) -> bool {
    x.pool.is_empty()
}

/// `push parameter error e x` (no-op when `e` is already waiting)
pub fn push(parameter: &Parameters, error: Errors, e: i64, x: WorkList) -> (Errors, WorkList) {
    if x.pool.mem(&e) {
        (error, x)
    } else {
        let (error2, add_elt) = set::add(parameter, error.clone(), e, &x.pool);
        let error = check_point(parameter, error, error2, (FILE, 63), "", Exn::Exit);
        let mut in_list = x.in_list;
        in_list.push(e);
        (
            error,
            WorkList {
                in_list,
                out_list: x.out_list,
                pool: add_elt,
            },
        )
    }
}

/// `fold_left f acc x`: the out-list then the in-list, in FIFO order
pub fn fold_left<A>(f: &mut dyn FnMut(A, i64) -> A, acc: A, x: &WorkList) -> A {
    let mut acc = acc;
    for e in x.out_list.iter().rev() {
        acc = f(acc, *e);
    }
    for e in x.in_list.iter() {
        acc = f(acc, *e);
    }
    acc
}

/// `print_wl parameters wl`: the pool in increasing order
pub fn print_wl(parameters: &Parameters, wl: &WorkList) {
    let logger = get_logger(parameters);
    wl.pool.iter_in_order(&mut |i: &i64| {
        lfprintf!(logger, "%i ", *i);
    });
    lfprintf!(logger, "\n");
}

/// `pop parameter error x`
pub fn pop(
    parameter: &Parameters,
    error: Errors,
    x: WorkList,
) -> (Errors, (Option<i64>, WorkList)) {
    if is_empty(&x) {
        return (error, (None, x));
    }
    let WorkList {
        mut in_list,
        mut out_list,
        pool,
    } = x;
    if out_list.is_empty() {
        // pop parameter error ([], List.rev in_list, pool)
        std::mem::swap(&mut in_list, &mut out_list);
        out_list.reverse();
    }
    match out_list.pop() {
        Some(h) => {
            let (error, remove_elt) = set::remove(parameter, error, &h, &pool);
            (
                error,
                (
                    Some(h),
                    WorkList {
                        in_list,
                        out_list,
                        pool: remove_elt,
                    },
                ),
            )
        }
        // both lists empty with a non-empty pool (unreachable through the
        // API): a logged warning and the empty list (UB-52; upstream
        // `pop` loops forever on this state)
        None => {
            let (error, ()) = kappa_params::exception::warn(parameter, error, (FILE, 92), "", Exn::Exit, ());
            (error, (None, empty()))
        }
    }
}

/// whether `e` is waiting in the working list (`push` is then a no-op and
/// returns its argument: OCaml's `==` test on the result)
pub fn mem(e: i64, x: &WorkList) -> bool {
    x.pool.mem(&e)
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    /// UB-52: an inconsistent work list (no element in the lists, one in
    /// the pool) pops nothing, logs a warning and becomes empty
    #[test]
    fn ub52_pop_on_empty_lists_with_a_pool() {
        use kappa_params::exception_without_parameter as ewp;
        let p = kappa_params::remanent_parameters::get_parameters(None, kappa_params::remanent_parameters_sig::CalledFrom::Server)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let x = WorkList {
            in_list: Vec::new(),
            out_list: Vec::new(),
            pool: Set::empty().add(3),
        };
        let (error, (h, x)) = pop(&p, ewp::empty_exceptions_caught_and_uncaught(), x);
        assert_eq!(h, None);
        assert!(is_empty(&x));
        assert_eq!(ewp::get_uncaught_exception_list(&error).len() + ewp::get_caught_exception_list(&error).len(), 1);
    }
}
