//! Port of list_algebra.ml.

use crate::boolean_mvbdu::{Handler, ListAsso};
use crate::list_core::build_list as allocate;
use crate::list_sig::{List, ListCell, ListNode, ListSkeleton};
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_logger, get_prefix, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/abstract_domains/mvbdu/list_algebra.ml";

fn dummy_list<A>() -> List<A> {
    Rc::new(ListNode {
        id: 0,
        value: ListCell::Empty,
    })
}

/// `build_reversed_sorted_list_aux allocate parameters error handler list already`
pub fn build_reversed_sorted_list_aux<A: ListAsso>(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &[(i64, A)],
    already: List<A>,
) -> (Errors, List<A>) {
    let mut error = error;
    let mut already = already;
    for (var, asso) in list {
        let skel = ListSkeleton::Cons {
            variable: *var,
            association: asso.clone(),
            tail: already.id,
        };
        let cell = ListCell::Cons {
            variable: *var,
            association: asso.clone(),
            tail: already.clone(),
        };
        match allocate(parameters, error, handler, skel, cell) {
            (e, Some((_, _, l))) => {
                error = e;
                already = l;
            }
            (e, None) => {
                let (e, ()) = warn(parameters, e, (FILE, 36), "", Exn::Exit, ());
                error = e;
            }
        }
    }
    (error, already)
}

/// `build_reversed_sorted_list allocate parameters error handler list`
pub fn build_reversed_sorted_list<A: ListAsso>(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &[(i64, A)],
) -> (Errors, List<A>) {
    match allocate(
        parameters,
        error,
        handler,
        ListSkeleton::Empty,
        ListCell::Empty,
    ) {
        (error, Some((_, _, empty))) => {
            build_reversed_sorted_list_aux(parameters, error, handler, list, empty)
        }
        (error, None) => warn(parameters, error, (FILE, 49), "", Exn::Exit, dummy_list()),
    }
}

/// `build_sorted_list allocate parameters error handler list`
pub fn build_sorted_list<A: ListAsso>(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &[(i64, A)],
) -> (Errors, List<A>) {
    let rev: Vec<(i64, A)> = list.iter().rev().cloned().collect();
    build_reversed_sorted_list(parameters, error, handler, &rev)
}

/// `build_list allocate parameters error handler list` (a stable sort by
/// decreasing variable, then `build_reversed_sorted_list`)
pub fn build_list<A: ListAsso>(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &[(i64, A)],
) -> (Errors, List<A>) {
    let mut l: Vec<(i64, A)> = list.to_vec();
    l.sort_by(|(i, _), (j, _)| j.cmp(i));
    build_reversed_sorted_list(parameters, error, handler, &l)
}

/// `print_association_list parameter list`
pub fn print_association_list(parameter: &Parameters, list: &List<i64>) {
    lfprintf!(
        get_logger(parameter),
        "%sId=%i",
        get_prefix(parameter),
        list.id
    );
    print_newline(get_logger(parameter));
    let parameter = update_prefix(parameter, " ");
    match &list.value {
        ListCell::Empty => {
            lfprintf!(get_logger(&parameter), "%s%s", get_prefix(&parameter), "[]");
            print_newline(get_logger(&parameter));
        }
        ListCell::Cons {
            variable,
            association,
            tail,
        } => {
            lfprintf!(
                get_logger(&parameter),
                "%s(site_type:%i = %i)",
                get_prefix(&parameter),
                *variable,
                *association
            );
            print_newline(get_logger(&parameter));
            let parameter = update_prefix(&parameter, " ");
            print_association_list(&parameter, tail)
        }
    }
}

/// `print_variables_list parameter list`
pub fn print_variables_list<A>(parameter: &Parameters, list: &List<A>) {
    lfprintf!(
        get_logger(parameter),
        "%sId=%i",
        get_prefix(parameter),
        list.id
    );
    print_newline(get_logger(parameter));
    let parameter = update_prefix(parameter, " ");
    match &list.value {
        ListCell::Empty => {
            lfprintf!(get_logger(&parameter), "%s%s", get_prefix(&parameter), "[]");
            print_newline(get_logger(&parameter));
        }
        ListCell::Cons { variable, tail, .. } => {
            lfprintf!(
                get_logger(&parameter),
                "%s(site_type:%i)",
                get_prefix(&parameter),
                *variable
            );
            print_newline(get_logger(&parameter));
            print_variables_list(&update_prefix(&parameter, " "), tail)
        }
    }
}

/// `extensional_gen f get set error parameters handler list`
pub fn extensional_gen<A, T: Clone>(
    f: &dyn Fn(i64, &A) -> T,
    get: &mut dyn FnMut(
        &Parameters,
        Errors,
        &mut Handler,
        &List<A>,
    ) -> (Errors, Option<Rc<Vec<T>>>),
    set: &mut dyn FnMut(&Parameters, Errors, &mut Handler, &List<A>, Rc<Vec<T>>) -> Errors,
    error: Errors,
    parameters: &Parameters,
    handler: &mut Handler,
    list: &List<A>,
) -> (Errors, Option<Rc<Vec<T>>>) {
    match get(parameters, error, handler, list) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => match &list.value {
            ListCell::Empty => (error, Some(Rc::new(Vec::new()))),
            ListCell::Cons {
                variable,
                association,
                tail,
            } => {
                let (error, t) = extensional_gen(f, get, set, error, parameters, handler, tail);
                match t {
                    Some(t) => {
                        let mut v = Vec::with_capacity(t.len() + 1);
                        v.push(f(*variable, association));
                        v.extend(t.iter().cloned());
                        let output = Rc::new(v);
                        let error = set(parameters, error, handler, list, output.clone());
                        (error, Some(output))
                    }
                    None => warn(
                        parameters,
                        error,
                        (FILE, 162),
                        "",
                        Exn::Exit,
                        Some(Rc::new(Vec::new())),
                    ),
                }
            }
        },
    }
}

/// `length allocate get set error parameters handler list`
pub fn length<A>(
    get: &mut dyn FnMut(&Parameters, Errors, &mut Handler, &List<A>) -> (Errors, Option<i64>),
    set: &mut dyn FnMut(&Parameters, Errors, &mut Handler, &List<A>, i64) -> Errors,
    error: Errors,
    parameters: &Parameters,
    handler: &mut Handler,
    list: &List<A>,
) -> (Errors, i64) {
    match get(parameters, error, handler, list) {
        (error, Some(o)) => (error, o),
        (error, None) => {
            let (error, output) = match &list.value {
                ListCell::Empty => (error, 0),
                ListCell::Cons { tail, .. } => {
                    let (error, s) = length(get, set, error, parameters, handler, tail);
                    (error, s + 1)
                }
            };
            let error = set(parameters, error, handler, list, output);
            (error, output)
        }
    }
}

/// `overwrite allocate get set error parameters handler list1 list2`
pub fn overwrite<A: ListAsso>(
    get: &mut dyn FnMut(
        &Parameters,
        Errors,
        &mut Handler,
        &List<A>,
        &List<A>,
    ) -> (Errors, Option<List<A>>),
    set: &mut dyn FnMut(&Parameters, Errors, &mut Handler, &List<A>, &List<A>, List<A>) -> Errors,
    error: Errors,
    parameters: &Parameters,
    handler: &mut Handler,
    list1: &List<A>,
    list2: &List<A>,
) -> (Errors, Option<List<A>>) {
    match get(parameters, error, handler, list1, list2) {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let (error, output) = match (&list1.value, &list2.value) {
                (ListCell::Empty, _) => (error, list2.clone()),
                (_, ListCell::Empty) => (error, list1.clone()),
                (
                    ListCell::Cons {
                        variable: var1,
                        association: a1,
                        tail: t1,
                    },
                    ListCell::Cons {
                        variable: var2,
                        association: a2,
                        tail: t2,
                    },
                ) => {
                    let (var, asso, tail1, tail2) = if var1 < var2 {
                        (*var1, a1.clone(), t1.clone(), list2.clone())
                    } else if var1 == var2 {
                        (*var1, a2.clone(), t1.clone(), t2.clone())
                    } else {
                        (*var2, a2.clone(), list1.clone(), t2.clone())
                    };
                    let (error, tail) =
                        overwrite(get, set, error, parameters, handler, &tail1, &tail2);
                    match tail {
                        Some(tail) => {
                            let skel = ListSkeleton::Cons {
                                variable: var,
                                association: asso.clone(),
                                tail: tail.id,
                            };
                            let cell = ListCell::Cons {
                                variable: var,
                                association: asso,
                                tail,
                            };
                            match allocate(parameters, error, handler, skel, cell) {
                                (error, Some((_, _, l))) => (error, l),
                                (error, None) => warn(
                                    parameters,
                                    error,
                                    (FILE, 233),
                                    "",
                                    Exn::Exit,
                                    dummy_list(),
                                ),
                            }
                        }
                        None => warn(parameters, error, (FILE, 236), "", Exn::Exit, dummy_list()),
                    }
                }
            };
            let error = set(parameters, error, handler, list1, list2, output.clone());
            (error, Some(output))
        }
    }
}
