//! Port of list_core.ml.

use crate::boolean_mvbdu::{Handler, ListAsso, list_allocate};
use crate::list_sig::{HashKey, List, ListCell, ListSkeleton};
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::{get_logger, get_prefix, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use std::rc::Rc;

/// `get_hash_key`
pub fn get_hash_key<A>(list: &List<A>) -> HashKey {
    list.id
}

/// `list_equal a b = a == b`
pub fn list_equal<A>(a: &List<A>, b: &List<A>) -> bool {
    Rc::ptr_eq(a, b)
}

/// `get_skeleton`
pub fn get_skeleton<A: Clone>(cell: &ListCell<A>) -> ListSkeleton<A> {
    match cell {
        ListCell::Empty => ListSkeleton::Empty,
        ListCell::Cons {
            variable,
            association,
            tail,
        } => ListSkeleton::Cons {
            variable: *variable,
            association: association.clone(),
            tail: tail.id,
        },
    }
}

/// `build_list allocate error handler skeleton cell`
pub fn build_list<A: ListAsso>(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    skeleton: ListSkeleton<A>,
    cell: ListCell<A>,
) -> (Errors, Option<(HashKey, ListCell<A>, List<A>)>) {
    list_allocate(parameters, error, skeleton, cell, handler)
}

/// `id_of_list`
pub fn id_of_list<A>(x: &List<A>) -> HashKey {
    x.id
}

/// `print_list error print_empty string_of_var string_of_value parameters list`
pub fn print_list<A>(
    error: Errors,
    print_empty: &mut dyn FnMut(Errors, &Parameters) -> Errors,
    string_of_var: &dyn Fn(i64) -> String,
    string_of_value: &dyn Fn(&A) -> String,
    parameters: &Parameters,
    list: &List<A>,
) -> Errors {
    match &list.value {
        ListCell::Empty => print_empty(error, parameters),
        ListCell::Cons {
            variable,
            association,
            tail,
        } => {
            let parameters2 = update_prefix(parameters, " ");
            lfprintf!(
                get_logger(parameters),
                "%s (%d )%s=%s;",
                get_prefix(parameters),
                list.id,
                string_of_var(*variable).as_str(),
                string_of_value(association).as_str()
            );
            print_newline(get_logger(parameters));
            print_list(
                error,
                print_empty,
                string_of_var,
                string_of_value,
                &parameters2,
                tail,
            )
        }
    }
}
