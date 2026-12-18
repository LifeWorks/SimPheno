//! Port of mvbdu_core.ml.

use crate::boolean_mvbdu::{Handler, mvbdu_allocate};
use crate::mvbdu_sig::{Cell, HashKey, Mvbdu, Skeleton};
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::{get_logger, get_prefix, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use std::rc::Rc;

/// `get_hash_key`
pub fn get_hash_key(mvbdu: &Mvbdu) -> HashKey {
    mvbdu.id
}

/// `mvbdu_equal a b = a == b`
pub fn mvbdu_equal(a: &Mvbdu, b: &Mvbdu) -> bool {
    Rc::ptr_eq(a, b)
}

/// `get_skeleton`
pub fn get_skeleton(cell: &Cell) -> Skeleton {
    match cell {
        Cell::Leaf(x) => Skeleton::Leaf(*x),
        Cell::Node(x) => Skeleton::Node {
            variable: x.variable,
            upper_bound: x.upper_bound,
            branch_true: x.branch_true.id,
            branch_false: x.branch_false.id,
        },
    }
}

/// `print_flag`
pub fn print_flag(parameters: &Parameters, bool: bool) {
    if bool {
        lfprintf!(get_logger(parameters), "Yes");
    } else {
        lfprintf!(get_logger(parameters), "No");
    }
}

/// `(key, cell, mvbdu)` of a successful allocation (the handler is updated
/// in place)
pub type Allocated = (HashKey, Cell, Mvbdu);

/// `build_already_compressed_cell allocate error handler skeleton cell`
pub fn build_already_compressed_cell(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    skeleton: Skeleton,
    cell: Cell,
) -> (Errors, Option<Allocated>) {
    mvbdu_allocate(parameters, error, skeleton, cell, handler)
}

/// `compress_node allocate error handler cell`
pub fn compress_node(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    cell: Cell,
) -> (Errors, Option<Allocated>) {
    match cell {
        Cell::Leaf(a) => build_already_compressed_cell(
            parameters,
            error,
            handler,
            Skeleton::Leaf(a),
            Cell::Leaf(a),
        ),
        Cell::Node(x) => {
            if mvbdu_equal(&x.branch_true, &x.branch_false) {
                let bt = x.branch_true;
                return (error, Some((bt.id, bt.value.clone(), bt)));
            }
            if let Cell::Node(y) = &x.branch_false.value {
                if mvbdu_equal(&y.branch_true, &x.branch_true) {
                    let bf = x.branch_false.clone();
                    return (error, Some((bf.id, bf.value.clone(), bf)));
                }
            }
            let skeleton = Skeleton::Node {
                variable: x.variable,
                upper_bound: x.upper_bound,
                branch_true: x.branch_true.id,
                branch_false: x.branch_false.id,
            };
            build_already_compressed_cell(parameters, error, handler, skeleton, Cell::Node(x))
        }
    }
}

/// `print_mvbdu error print_leaf string_of_var parameters mvbdu`
pub fn print_mvbdu(
    error: Errors,
    print_leaf: &mut dyn FnMut(Errors, &Parameters, bool) -> Errors,
    string_of_var: &dyn Fn(i64) -> String,
    parameters: &Parameters,
    mvbdu: &Mvbdu,
) -> Errors {
    match &mvbdu.value {
        Cell::Leaf(a) => print_leaf(error, parameters, *a),
        Cell::Node(x) => {
            let parameters2 = update_prefix(parameters, " ");
            lfprintf!(
                get_logger(parameters),
                "%s if(mvbdu_id:%d) %s < %d then ",
                get_prefix(parameters),
                mvbdu.id,
                string_of_var(x.variable).as_str(),
                x.upper_bound + 1
            );
            print_newline(get_logger(parameters));
            let error = print_mvbdu(
                error,
                print_leaf,
                string_of_var,
                &parameters2,
                &x.branch_true,
            );
            lfprintf!(get_logger(parameters), "%s else ", get_prefix(parameters));
            print_newline(get_logger(parameters));
            print_mvbdu(
                error,
                print_leaf,
                string_of_var,
                &parameters2,
                &x.branch_false,
            )
        }
    }
}

/// `id_of_mvbdu`
pub fn id_of_mvbdu(x: &Mvbdu) -> HashKey {
    x.id
}
