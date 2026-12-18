//! Port of mvbdu_algebra.ml, instantiated with the memoised functions of
//! boolean_mvbdu.ml (see there). Every lookup, allocation, store and
//! warning happens in the OCaml order; upstream quirks are kept (e.g.
//! `width` adds the width of the true branch twice, `height` stops at the
//! first non-head node, `keep_head_only*` never store their result).

use crate::boolean_mvbdu::{
    BinaryMemo, Handler, Hash1, Hash2, Hash3, T2, UnaryMemo, binary_f, binary_get, binary_store,
    mvbdu_allocate, ok, unary_f, unary_get, unary_store,
};
use crate::list_sig::{List, ListCell};
use crate::mvbdu_core::{compress_node, get_skeleton, mvbdu_equal};
use crate::mvbdu_sig::{Cell, Mvbdu, Precell};
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::Storage;

const FILE: &str = "core/KaSa_rep/abstract_domains/mvbdu/mvbdu_algebra.ml";

/// OCaml's `Stack_overflow`: the recursions below run on the system stack
/// in OCaml and some never stop (e.g. when a memo table shared with a
/// later handler returns an mvbdu of another dictionary, UB-116); past
/// [`MAX_DEPTH`] nested calls they raise `Stack_overflow` instead of
/// overflowing the Rust stack (callers run on a big stack: KaSa uses 1 GiB)
pub const MAX_DEPTH: usize = 100_000;

thread_local! {
    static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// the depth counter of one recursive call (decremented when dropped,
/// also when an exception unwinds)
pub(crate) struct Depth;

impl Drop for Depth {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get() - 1));
    }
}

/// enter a recursive call; raises `Stack_overflow` past [`MAX_DEPTH`]
pub(crate) fn enter() -> Depth {
    DEPTH.with(|d| {
        let n = d.get() + 1;
        if n > MAX_DEPTH {
            kappa_params::exception::raise(Exn::StackOverflow)
        }
        d.set(n)
    });
    Depth
}


/// `downgrade parameters mh message value mvbdu`
fn downgrade(
    parameters: &Parameters,
    error: Errors,
    line: i64,
    value: impl FnOnce() -> Mvbdu,
    mvbdu: Option<Mvbdu>,
) -> (Errors, Mvbdu) {
    match mvbdu {
        Some(x) => (error, x),
        None => warn(parameters, error, (FILE, line), "", Exn::Exit, value()),
    }
}

/// `generic_zeroary allocate handler f error parameters` (`f error` gives
/// `cell`)
pub fn generic_zeroary(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    cell: Cell,
) -> (Errors, Option<Mvbdu>) {
    let skel = get_skeleton(&cell);
    match mvbdu_allocate(parameters, error, skel, cell, handler) {
        (error, None) => warn(parameters, error, (FILE, 43), "", Exn::Exit, None),
        (error, Some((_, _, m))) => (error, Some(m)),
    }
}

fn node_with(x: &Precell, bt: Mvbdu, bf: Mvbdu) -> Cell {
    Cell::Node(Precell {
        variable: x.variable,
        upper_bound: x.upper_bound,
        branch_true: bt,
        branch_false: bf,
    })
}

/// `compress_node` returning the mvbdu (`None` on failure)
fn compress(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    cell: Cell,
) -> (Errors, Option<Mvbdu>) {
    match compress_node(parameters, error, handler, cell) {
        (error, None) => (error, None),
        (error, Some((_, _, m))) => (error, Some(m)),
    }
}

/// `generic_unary allocate memoized_fun handler error parameters mvbdu_input`
pub fn generic_unary(
    parameters: &Parameters,
    memo: UnaryMemo,
    handler: &mut Handler,
    error: Errors,
    input: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    match unary_get(parameters, error, handler, memo, input) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &input.value {
                Cell::Leaf(a) => {
                    let (error, cell) = unary_f(parameters, error, memo, *a);
                    generic_zeroary(parameters, handler, error, cell)
                }
                Cell::Node(x) => {
                    match generic_unary(parameters, memo, handler, error, &x.branch_true) {
                        (error, None) => (error, None),
                        (error, Some(mt)) => {
                            match generic_unary(parameters, memo, handler, error, &x.branch_false) {
                                (error, None) => (error, None),
                                (error, Some(mf)) => {
                                    compress(parameters, error, handler, node_with(x, mt, mf))
                                }
                            }
                        }
                    }
                }
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let error = unary_store(parameters, error, handler, memo, input, o.clone());
                    (error, Some(o))
                }
            }
        }
    }
}

/// `less parameters error x y`
fn less(_parameters: &Parameters, error: Errors, x: &Precell, y: &Precell) -> (Errors, i64) {
    match x.variable.cmp(&y.variable) {
        std::cmp::Ordering::Equal => (error, x.upper_bound.cmp(&y.upper_bound) as i64),
        o => (error, o as i64),
    }
}

/// `cut x t1`
fn cut(x: i64, t1: &Mvbdu) -> Mvbdu {
    match &t1.value {
        Cell::Node(y) if x == y.variable => y.branch_true.clone(),
        _ => t1.clone(),
    }
}

/// `generic_binary allocate memoized_fun handler error parameters mvbdu_a mvbdu_b`
pub fn generic_binary(
    parameters: &Parameters,
    memo: BinaryMemo,
    handler: &mut Handler,
    error: Errors,
    a: &Mvbdu,
    b: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    match binary_get(parameters, error, handler, memo, a, b) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match (&a.value, &b.value) {
                (Cell::Leaf(x), _) => {
                    let (error, d) = binary_f(parameters, error, memo, true, *x);
                    generic_unary(parameters, d, handler, error, b)
                }
                (_, Cell::Leaf(y)) => {
                    let (error, d) = binary_f(parameters, error, memo, false, *y);
                    generic_unary(parameters, d, handler, error, a)
                }
                (Cell::Node(x), Cell::Node(y)) => {
                    let (error, cmp) = less(parameters, error, x, y);
                    let (cell, xt, xf, yt, yf) = match cmp {
                        0 => (
                            x,
                            x.branch_true.clone(),
                            x.branch_false.clone(),
                            y.branch_true.clone(),
                            y.branch_false.clone(),
                        ),
                        -1 => (
                            x,
                            x.branch_true.clone(),
                            x.branch_false.clone(),
                            cut(x.variable, b),
                            b.clone(),
                        ),
                        _ => (
                            y,
                            cut(y.variable, a),
                            a.clone(),
                            y.branch_true.clone(),
                            y.branch_false.clone(),
                        ),
                    };
                    match generic_binary(parameters, memo, handler, error, &xt, &yt) {
                        (error, None) => (error, None),
                        (error, Some(mt)) => {
                            match generic_binary(parameters, memo, handler, error, &xf, &yf) {
                                (error, None) => (error, None),
                                (error, Some(mf)) => {
                                    compress(parameters, error, handler, node_with(cell, mt, mf))
                                }
                            }
                        }
                    }
                }
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let error = binary_store(parameters, error, handler, memo, a, b, o.clone());
                    (error, Some(o))
                }
            }
        }
    }
}

/// `union parameters handler error parameters t a` = `boolean_mvbdu_or`
fn union(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    t: &Mvbdu,
    a: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    generic_binary(parameters, BinaryMemo::Or, handler, error, t, a)
}

/// `clean_head _allocate memo_clean_head boolean_mvbdu_or handler error parameters mvbdu_input`
pub fn clean_head(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    input: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    match ok(Hash1::unsafe_get(
        parameters,
        error,
        input.id,
        &handler.data.boolean_mvbdu_clean_head,
    )) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &input.value {
                Cell::Leaf(_) => (error, Some(input.clone())),
                Cell::Node(x) => {
                    let var_ref = x.variable;
                    let mut stack: Vec<Mvbdu> = vec![input.clone()];
                    let mut output: Option<Mvbdu> = None;
                    let mut error = error;
                    // aux handler error mvbdu_input_list mvbdu_output (the
                    // list is a stack: its head is the last element)
                    loop {
                        let Some(t) = stack.pop() else {
                            break (error, output);
                        };
                        match &t.value {
                            Cell::Node(y) if y.variable == var_ref => {
                                stack.push(y.branch_false.clone());
                                stack.push(y.branch_true.clone());
                            }
                            _ => match output {
                                None => output = Some(t),
                                Some(a) => {
                                    let (e, o) = union(parameters, handler, error, &t, &a);
                                    error = e;
                                    match o {
                                        None => {
                                            break warn(
                                                parameters,
                                                error,
                                                (FILE, 263),
                                                "",
                                                Exn::Exit,
                                                None,
                                            );
                                        }
                                        Some(a) => output = Some(a),
                                    }
                                }
                            },
                        }
                    }
                }
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let t = handler.data.boolean_mvbdu_clean_head.clone();
                    let (error, t) = ok(Hash1::set(parameters, error, input.id, o.clone(), t));
                    handler.data.boolean_mvbdu_clean_head = t;
                    (error, Some(o))
                }
            }
        }
    }
}

/// `keep_head_only_with_threshold allocate memo union handler error parameters (threshold, mvbdu_input)`
pub fn keep_head_only_with_threshold(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    threshold: i64,
    input: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    match ok(Hash2::unsafe_get(
        parameters,
        error,
        (threshold, input.id),
        &handler.data.boolean_mvbdu_keep_head_only_with_threshold,
    )) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => match &input.value {
            Cell::Leaf(_) => (error, Some(input.clone())),
            Cell::Node(p) if p.variable > threshold => (error, Some(input.clone())),
            Cell::Node(x) => {
                fn aux(
                    parameters: &Parameters,
                    handler: &mut Handler,
                    error: Errors,
                    threshold: i64,
                    var_ref: i64,
                    mvbdu: &Mvbdu,
                ) -> (Errors, Option<Mvbdu>) {
                    match &mvbdu.value {
                        Cell::Node(x) if x.variable == var_ref => {
                            let (error, bt) = aux(
                                parameters,
                                handler,
                                error,
                                threshold,
                                var_ref,
                                &x.branch_true,
                            );
                            let (error, bf) = aux(
                                parameters,
                                handler,
                                error,
                                threshold,
                                var_ref,
                                &x.branch_false,
                            );
                            match (bt, bf) {
                                (Some(bt), Some(bf)) => {
                                    match compress(parameters, error, handler, node_with(x, bt, bf))
                                    {
                                        (error, None) => warn(
                                            parameters,
                                            error,
                                            (FILE, 311),
                                            "",
                                            Exn::Exit,
                                            None,
                                        ),
                                        (error, Some(b)) => (error, Some(b)),
                                    }
                                }
                                _ => (error, None),
                            }
                        }
                        Cell::Leaf(_) => (error, Some(mvbdu.clone())),
                        Cell::Node(p) if p.variable > threshold => (error, Some(mvbdu.clone())),
                        Cell::Node(x) => {
                            let (error, bt) = aux(
                                parameters,
                                handler,
                                error,
                                threshold,
                                var_ref,
                                &x.branch_true,
                            );
                            let (error, bf) = aux(
                                parameters,
                                handler,
                                error,
                                threshold,
                                var_ref,
                                &x.branch_false,
                            );
                            match (bt, bf) {
                                (Some(bt), Some(bf)) => {
                                    match union(parameters, handler, error, &bt, &bf) {
                                        (error, None) => warn(
                                            parameters,
                                            error,
                                            (FILE, 331),
                                            "",
                                            Exn::Exit,
                                            None,
                                        ),
                                        (error, Some(a)) => (error, Some(a)),
                                    }
                                }
                                _ => (error, None),
                            }
                        }
                    }
                }
                aux(parameters, handler, error, threshold, x.variable, input)
            }
        },
    }
}

/// `keep_head_only allocate memo bdu_true handler error parameters mvbdu_input`
pub fn keep_head_only(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    input: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    match ok(Hash1::unsafe_get(
        parameters,
        error,
        input.id,
        &handler.data.boolean_mvbdu_keep_head_only,
    )) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => match &input.value {
            Cell::Leaf(_) => (error, Some(input.clone())),
            Cell::Node(x) => {
                fn aux(
                    parameters: &Parameters,
                    handler: &mut Handler,
                    error: Errors,
                    var_ref: i64,
                    mvbdu: &Mvbdu,
                ) -> (Errors, Option<Mvbdu>) {
                    match &mvbdu.value {
                        Cell::Node(x) if x.variable == var_ref => {
                            let (error, bt) =
                                aux(parameters, handler, error, var_ref, &x.branch_true);
                            let (error, bf) =
                                aux(parameters, handler, error, var_ref, &x.branch_false);
                            match (bt, bf) {
                                (Some(bt), Some(bf)) => {
                                    match compress(parameters, error, handler, node_with(x, bt, bf))
                                    {
                                        (error, None) => warn(
                                            parameters,
                                            error,
                                            (FILE, 367),
                                            "",
                                            Exn::Exit,
                                            None,
                                        ),
                                        (error, Some(b)) => (error, Some(b)),
                                    }
                                }
                                _ => (error, None),
                            }
                        }
                        Cell::Leaf(_) => (error, Some(mvbdu.clone())),
                        Cell::Node(_) => {
                            match generic_zeroary(parameters, handler, error, Cell::Leaf(true)) {
                                (error, None) => {
                                    warn(parameters, error, (FILE, 376), "", Exn::Exit, None)
                                }
                                (error, Some(a)) => (error, Some(a)),
                            }
                        }
                    }
                }
                aux(parameters, handler, error, x.variable, input)
            }
        },
    }
}

/// The tables of the `(mvbdu, list)` memoised functions
#[derive(Clone, Copy)]
pub enum ListMemo {
    Redefine,
    RedefineRange,
    Rename,
    ProjectKeepOnly,
    ProjectAbstractAway,
}

fn list_table(handler: &mut Handler, m: ListMemo) -> &mut T2<Mvbdu> {
    let d = &mut handler.data;
    match m {
        ListMemo::Redefine => &mut d.boolean_mvbdu_redefine,
        ListMemo::RedefineRange => &mut d.boolean_mvbdu_redefine_range,
        ListMemo::Rename => &mut d.boolean_mvbdu_monotonicaly_rename,
        ListMemo::ProjectKeepOnly => &mut d.boolean_mvbdu_project_keep_only,
        ListMemo::ProjectAbstractAway => &mut d.boolean_mvbdu_project_abstract_away,
    }
}

fn list_get(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    m: ListMemo,
    a: i64,
    l: i64,
) -> (Errors, Option<Mvbdu>) {
    ok(Hash2::unsafe_get(
        parameters,
        error,
        (a, l),
        list_table(handler, m),
    ))
}

fn list_store(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    m: ListMemo,
    a: i64,
    l: i64,
    v: Mvbdu,
) -> Errors {
    let t = list_table(handler, m).clone();
    let (error, t) = ok(Hash2::set(parameters, error, (a, l), v, t));
    *list_table(handler, m) = t;
    error
}

/// the `build_true var bound mvbdu_false mvbdu_true` of `reset_handler`
fn build_true(var: i64, bound: i64, mvbdu_false: Mvbdu, mvbdu_true: Mvbdu) -> Cell {
    if mvbdu_equal(&mvbdu_true, &mvbdu_false) {
        mvbdu_true.value.clone()
    } else {
        Cell::Node(Precell {
            variable: var,
            upper_bound: bound,
            branch_true: mvbdu_true,
            branch_false: mvbdu_false,
        })
    }
}

/// `generic_unary ... memo_clean_head` (the `clean_head` of `reset_handler`)
fn clean_head_memo(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    input: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    generic_unary(parameters, UnaryMemo::CleanHead, handler, error, input)
}

/// `redefine_range allocate memoized_fun error parameters handler mvbdu_input list_input`
pub fn redefine_range(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    input: &Mvbdu,
    list: &List<(Option<i64>, Option<i64>)>,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    let m = ListMemo::RedefineRange;
    match list_get(parameters, error, handler, m, input.id, list.id) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &list.value {
                ListCell::Empty => {
                    generic_unary(parameters, UnaryMemo::Identity, handler, error, input)
                }
                ListCell::Cons {
                    variable,
                    association,
                    tail,
                } => match &input.value {
                    Cell::Node(mv) if *variable > mv.variable => {
                        let (error, bt) =
                            redefine_range(parameters, error, handler, &mv.branch_true, list);
                        let (error, mt) =
                            downgrade(parameters, error, 404, || mv.branch_true.clone(), bt);
                        let (error, bf) =
                            redefine_range(parameters, error, handler, &mv.branch_false, list);
                        let (error, mf) =
                            downgrade(parameters, error, 413, || mv.branch_false.clone(), bf);
                        compress(parameters, error, handler, node_with(mv, mt, mf))
                    }
                    _ => {
                        let (error, branch_true) = match &input.value {
                            Cell::Node(x) if *variable == x.variable => {
                                clean_head_memo(parameters, handler, error, input)
                            }
                            _ => (error, Some(input.clone())),
                        };
                        let (error, branch_true) =
                            downgrade(parameters, error, 443, || input.clone(), branch_true);
                        let (error, enriched_branch_true) = match association.1 {
                            Some(ub) => {
                                let (error, bf) =
                                    generic_zeroary(parameters, handler, error, Cell::Leaf(false));
                                let (error, bf) =
                                    downgrade(parameters, error, 458, || input.clone(), bf);
                                let cell = build_true(*variable, ub, bf, branch_true);
                                let (error, e) = generic_zeroary(parameters, handler, error, cell);
                                downgrade(parameters, error, 470, || input.clone(), e)
                            }
                            None => (error, branch_true),
                        };
                        let (error, rep) = match association.0 {
                            Some(lb) => {
                                let (error, bf) =
                                    generic_zeroary(parameters, handler, error, Cell::Leaf(false));
                                let (error, bf) =
                                    downgrade(parameters, error, 488, || input.clone(), bf);
                                let cell = build_true(*variable, lb - 1, enriched_branch_true, bf);
                                let (error, r) = generic_zeroary(parameters, handler, error, cell);
                                downgrade(parameters, error, 501, || input.clone(), r)
                            }
                            None => (error, enriched_branch_true),
                        };
                        redefine_range(parameters, error, handler, &rep, tail)
                    }
                },
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let error =
                        list_store(parameters, error, handler, m, input.id, list.id, o.clone());
                    (error, Some(o))
                }
            }
        }
    }
}

/// `redefine allocate memoized_fun error parameters handler mvbdu_input list_input`
pub fn redefine(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    input: &Mvbdu,
    list: &List<i64>,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    let m = ListMemo::Redefine;
    match list_get(parameters, error, handler, m, input.id, list.id) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &list.value {
                ListCell::Empty => {
                    generic_unary(parameters, UnaryMemo::Identity, handler, error, input)
                }
                ListCell::Cons {
                    variable,
                    association,
                    tail,
                } => match &input.value {
                    Cell::Node(mv) if *variable > mv.variable => {
                        let (error, bt) =
                            redefine(parameters, error, handler, &mv.branch_true, list);
                        let (error, mt) =
                            downgrade(parameters, error, 542, || mv.branch_true.clone(), bt);
                        let (error, bf) =
                            redefine(parameters, error, handler, &mv.branch_false, list);
                        let (error, mf) =
                            downgrade(parameters, error, 551, || mv.branch_false.clone(), bf);
                        compress(parameters, error, handler, node_with(mv, mt, mf))
                    }
                    _ => {
                        let (error, branch_true) = match &input.value {
                            Cell::Node(x) if *variable == x.variable => {
                                clean_head_memo(parameters, handler, error, input)
                            }
                            _ => (error, Some(input.clone())),
                        };
                        let (error, branch_true) =
                            downgrade(parameters, error, 581, || input.clone(), branch_true);
                        let (error, bf) =
                            generic_zeroary(parameters, handler, error, Cell::Leaf(false));
                        let (error, branch_false) =
                            downgrade(parameters, error, 593, || input.clone(), bf);
                        let cell =
                            build_true(*variable, *association, branch_false.clone(), branch_true);
                        let (error, e) = generic_zeroary(parameters, handler, error, cell);
                        let (error, enriched) =
                            downgrade(parameters, error, 606, || input.clone(), e);
                        let cell = build_true(*variable, *association - 1, enriched, branch_false);
                        let (error, r) = generic_zeroary(parameters, handler, error, cell);
                        let (error, rep) = downgrade(parameters, error, 620, || input.clone(), r);
                        redefine(parameters, error, handler, &rep, tail)
                    }
                },
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let error =
                        list_store(parameters, error, handler, m, input.id, list.id, o.clone());
                    (error, Some(o))
                }
            }
        }
    }
}

/// `monotonicaly_rename allocate memoized_fun error parameters handler mvbdu_input list_input`
pub fn monotonicaly_rename(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    input: &Mvbdu,
    list: &List<i64>,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    let m = ListMemo::Rename;
    match list_get(parameters, error, handler, m, input.id, list.id) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &input.value {
                Cell::Leaf(_) => (error, Some(input.clone())),
                Cell::Node(mv) => match &list.value {
                    ListCell::Empty => warn(parameters, error, (FILE, 647), "", Exn::Exit, None),
                    ListCell::Cons {
                        variable,
                        association,
                        tail,
                    } => {
                        if *variable < mv.variable {
                            monotonicaly_rename(parameters, error, handler, input, tail)
                        } else if *variable == mv.variable {
                            let (error, bt) = monotonicaly_rename(
                                parameters,
                                error,
                                handler,
                                &mv.branch_true,
                                list,
                            );
                            let (error, mt) =
                                downgrade(parameters, error, 659, || mv.branch_true.clone(), bt);
                            let (error, bf) = monotonicaly_rename(
                                parameters,
                                error,
                                handler,
                                &mv.branch_false,
                                list,
                            );
                            let (error, mf) =
                                downgrade(parameters, error, 668, || mv.branch_false.clone(), bf);
                            let cell = Cell::Node(Precell {
                                variable: *association,
                                upper_bound: mv.upper_bound,
                                branch_true: mt,
                                branch_false: mf,
                            });
                            compress(parameters, error, handler, cell)
                        } else {
                            warn(parameters, error, (FILE, 686), "", Exn::Exit, None)
                        }
                    }
                },
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let error =
                        list_store(parameters, error, handler, m, input.id, list.id, o.clone());
                    (error, Some(o))
                }
            }
        }
    }
}

/// `project_keep_only allocate memoized_fun bdu_true error parameters handler mvbdu_input list_input`
pub fn project_keep_only(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    input: &Mvbdu,
    list: &List<()>,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    let m = ListMemo::ProjectKeepOnly;
    match list_get(parameters, error, handler, m, input.id, list.id) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &list.value {
                ListCell::Empty => match &input.value {
                    Cell::Leaf(_) => (error, Some(input.clone())),
                    Cell::Node(_) => generic_zeroary(parameters, handler, error, Cell::Leaf(true)),
                },
                ListCell::Cons { variable, tail, .. } => match &input.value {
                    Cell::Leaf(_) => (error, Some(input.clone())),
                    Cell::Node(mv) => {
                        if *variable > mv.variable {
                            let (error, o) = clean_head_memo(parameters, handler, error, input);
                            let (error, mvbdu) =
                                downgrade(parameters, error, 728, || input.clone(), o);
                            project_keep_only(parameters, error, handler, &mvbdu, list)
                        } else if *variable == mv.variable {
                            let (error, bt) = project_keep_only(
                                parameters,
                                error,
                                handler,
                                &mv.branch_true,
                                list,
                            );
                            let (error, mt) =
                                downgrade(parameters, error, 738, || mv.branch_true.clone(), bt);
                            let (error, bf) = project_keep_only(
                                parameters,
                                error,
                                handler,
                                &mv.branch_false,
                                list,
                            );
                            let (error, mf) =
                                downgrade(parameters, error, 747, || mv.branch_false.clone(), bf);
                            compress(parameters, error, handler, node_with(mv, mt, mf))
                        } else {
                            project_keep_only(parameters, error, handler, input, tail)
                        }
                    }
                },
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let error =
                        list_store(parameters, error, handler, m, input.id, list.id, o.clone());
                    (error, Some(o))
                }
            }
        }
    }
}

/// `width allocate memo_width error parameters handler mvbdu_input`
pub fn width(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    input: &Mvbdu,
) -> (Errors, Option<i64>) {
    let _depth = enter();
    match ok(Hash1::unsafe_get(
        parameters,
        error,
        input.id,
        &handler.data.boolean_mvbdu_width,
    )) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &input.value {
                Cell::Leaf(true) => (error, 1),
                Cell::Leaf(false) => (error, 0),
                Cell::Node(mv) => {
                    let (error, bt) = width(parameters, error, handler, &mv.branch_true);
                    // upstream: the "false" width is the true branch's again
                    let (error, bf) = width(parameters, error, handler, &mv.branch_true);
                    let (error, bt) = match bt {
                        Some(b) => (error, b),
                        None => warn(parameters, error, (FILE, 796), "", Exn::Exit, 0),
                    };
                    let (error, bf) = match bf {
                        Some(b) => (error, b),
                        None => warn(parameters, error, (FILE, 801), "", Exn::Exit, 0),
                    };
                    (error, bt + bf)
                }
            };
            let t = handler.data.boolean_mvbdu_width.clone();
            let (error, t) = ok(Hash1::set(parameters, error, input.id, output, t));
            handler.data.boolean_mvbdu_width = t;
            (error, Some(output))
        }
    }
}

/// `height allocate memo_height error parameters handler mvbdu_input`
pub fn height(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    input: &Mvbdu,
) -> (Errors, Option<i64>) {
    let _depth = enter();
    match ok(Hash1::unsafe_get(
        parameters,
        error,
        input.id,
        &handler.data.boolean_mvbdu_height,
    )) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &input.value {
                Cell::Leaf(_) => (error, Some(0)),
                Cell::Node(x) => {
                    let var_ref = x.variable;
                    let mut stack = vec![input.clone()];
                    let acc: Option<i64> = None;
                    let mut error = error;
                    loop {
                        let Some(t) = stack.pop() else {
                            break (error, acc);
                        };
                        match &t.value {
                            Cell::Node(y) if y.variable == var_ref => {
                                stack.push(y.branch_false.clone());
                                stack.push(y.branch_true.clone());
                            }
                            _ => {
                                let (e, h_opt) = height(parameters, error, handler, &t);
                                error = e;
                                let (e, h) = match h_opt {
                                    None => warn(parameters, error, (FILE, 839), "", Exn::Exit, 0),
                                    Some(h) => (error, h),
                                };
                                // upstream: acc is still None here, and aux returns
                                let (e, acc) = match acc {
                                    None => warn(parameters, e, (FILE, 844), "", Exn::Exit, 0),
                                    Some(a) => (e, a),
                                };
                                break (e, Some(acc.max(1 + h)));
                            }
                        }
                    }
                }
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let t = handler.data.boolean_mvbdu_height.clone();
                    let (error, t) = ok(Hash1::set(parameters, error, input.id, o, t));
                    handler.data.boolean_mvbdu_height = t;
                    (error, Some(o))
                }
            }
        }
    }
}

/// `project_keep_only_with_threshold allocate memoized_fun bdu_true error parameters handler ~threshold mvbdu_input list_input`
pub fn project_keep_only_with_threshold(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    threshold: i64,
    input: &Mvbdu,
    list: &List<()>,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    let key = (threshold, (input.id, list.id));
    match ok(Hash3::unsafe_get(
        parameters,
        error,
        key,
        &handler.data.boolean_mvbdu_project_keep_only_with_threshold,
    )) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &list.value {
                ListCell::Empty => match &input.value {
                    Cell::Leaf(_) => (error, Some(input.clone())),
                    Cell::Node(mv) => {
                        if mv.variable <= threshold {
                            let (error, o) = clean_head_memo(parameters, handler, error, input);
                            let (error, mvbdu) =
                                downgrade(parameters, error, 886, || input.clone(), o);
                            project_keep_only_with_threshold(
                                parameters, error, handler, threshold, &mvbdu, list,
                            )
                        } else {
                            (error, Some(input.clone()))
                        }
                    }
                },
                ListCell::Cons { variable, tail, .. } => match &input.value {
                    Cell::Leaf(_) => (error, Some(input.clone())),
                    Cell::Node(mv) => {
                        let id = mv.variable;
                        if id <= threshold {
                            if *variable > id {
                                let (error, o) = clean_head_memo(parameters, handler, error, input);
                                let (error, mvbdu) =
                                    downgrade(parameters, error, 910, || input.clone(), o);
                                project_keep_only_with_threshold(
                                    parameters, error, handler, threshold, &mvbdu, list,
                                )
                            } else if *variable == id {
                                let (error, bt) = project_keep_only_with_threshold(
                                    parameters,
                                    error,
                                    handler,
                                    threshold,
                                    &mv.branch_true,
                                    list,
                                );
                                let (error, mt) = downgrade(
                                    parameters,
                                    error,
                                    923,
                                    || mv.branch_true.clone(),
                                    bt,
                                );
                                let (error, bf) = project_keep_only_with_threshold(
                                    parameters,
                                    error,
                                    handler,
                                    threshold,
                                    &mv.branch_false,
                                    list,
                                );
                                let (error, mf) = downgrade(
                                    parameters,
                                    error,
                                    933,
                                    || mv.branch_false.clone(),
                                    bf,
                                );
                                compress(parameters, error, handler, node_with(mv, mt, mf))
                            } else {
                                project_keep_only_with_threshold(
                                    parameters, error, handler, threshold, input, tail,
                                )
                            }
                        } else {
                            (error, Some(input.clone()))
                        }
                    }
                },
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let t = handler
                        .data
                        .boolean_mvbdu_project_keep_only_with_threshold
                        .clone();
                    let (error, t) = ok(Hash3::set(parameters, error, key, o.clone(), t));
                    handler.data.boolean_mvbdu_project_keep_only_with_threshold = t;
                    (error, Some(o))
                }
            }
        }
    }
}

/// `project_abstract_away allocate memoized_fun error parameters handler mvbdu_input list_input`
pub fn project_abstract_away(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    input: &Mvbdu,
    list: &List<()>,
) -> (Errors, Option<Mvbdu>) {
    let _depth = enter();
    let m = ListMemo::ProjectAbstractAway;
    match list_get(parameters, error, handler, m, input.id, list.id) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match &list.value {
                ListCell::Empty => {
                    generic_unary(parameters, UnaryMemo::Identity, handler, error, input)
                }
                ListCell::Cons { variable, tail, .. } => match &input.value {
                    Cell::Leaf(_) => (error, Some(input.clone())),
                    Cell::Node(mv) => {
                        if *variable > mv.variable {
                            let (error, bt) = project_abstract_away(
                                parameters,
                                error,
                                handler,
                                &mv.branch_true,
                                list,
                            );
                            let (error, mt) =
                                downgrade(parameters, error, 993, || mv.branch_true.clone(), bt);
                            let (error, bf) = project_abstract_away(
                                parameters,
                                error,
                                handler,
                                &mv.branch_false,
                                list,
                            );
                            let (error, mf) =
                                downgrade(parameters, error, 1002, || mv.branch_false.clone(), bf);
                            compress(parameters, error, handler, node_with(mv, mt, mf))
                        } else if *variable == mv.variable {
                            let (error, o) = clean_head_memo(parameters, handler, error, input);
                            let (error, mvbdu) =
                                downgrade(parameters, error, 1027, || input.clone(), o);
                            project_abstract_away(parameters, error, handler, &mvbdu, list)
                        } else {
                            project_abstract_away(parameters, error, handler, input, tail)
                        }
                    }
                },
            };
            match output {
                None => (error, None),
                Some(o) => {
                    let error =
                        list_store(parameters, error, handler, m, input.id, list.id, o.clone());
                    (error, Some(o))
                }
            }
        }
    }
}
