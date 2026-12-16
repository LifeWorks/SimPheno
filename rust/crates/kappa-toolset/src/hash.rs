//! Port of core/KaSa_rep/more_datastructures/hash.ml (`Hash.Hash (Map)` and
//! `Hash.Hash_of_Ord`): a logged map from keys to `(int, 'a)`.
//!
//! `'a hash` is a [`kappa_ds::map::Map`]`<K, (i64, A)>` (persistent).

use crate::map_wrapper::map;
use kappa_ds::map::Map;
use kappa_params::exception::{print, warn};
use kappa_params::exception_without_parameter::{empty_exceptions_caught_and_uncaught, Errors};
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::dummy_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};

const FILE: &str = "core/KaSa_rep/more_datastructures/hash.ml";

/// `'a hash`
pub type Hash<K, A> = Map<K, (i64, A)>;

/// `create _`
pub fn create<K: Ord + Clone, A: Clone>(_n: i64) -> Hash<K, A> {
    Map::empty()
}

/// `add parameter error key asso int hash` (logs if `key` is bound)
pub fn add<K: Ord + Clone, A: Clone>(
    parameter: &Parameters,
    error: Errors,
    key: K,
    asso: A,
    int: i64,
    hash: &Hash<K, A>,
) -> (Errors, Hash<K, A>) {
    map::add(parameter, error, key, (int, asso), hash)
}

/// `overwrite` (logs if `key` is not bound)
pub fn overwrite<K: Ord + Clone, A: Clone>(
    parameter: &Parameters,
    error: Errors,
    key: K,
    asso: A,
    int: i64,
    hash: &Hash<K, A>,
) -> (Errors, Hash<K, A>) {
    map::overwrite(parameter, error, key, (int, asso), hash)
}

pub fn add_or_overwrite<K: Ord + Clone, A: Clone>(
    parameter: &Parameters,
    error: Errors,
    key: K,
    asso: A,
    int: i64,
    hash: &Hash<K, A>,
) -> (Errors, Hash<K, A>) {
    map::add_or_overwrite(parameter, error, key, (int, asso), hash)
}

/// `find_option` (two errors when the key is not bound: the map's and
/// "attempt to read an unexisting association")
pub fn find_option<K: Ord + Clone, A: Clone>(
    parameter: &Parameters,
    error: Errors,
    a: &K,
    b: &Hash<K, A>,
) -> (Errors, Option<(i64, A)>) {
    let (error2, output) = map::find_option(parameter, error.clone(), a, b);
    if error.ptr_eq(&error2) {
        (error2, output)
    } else {
        warn(
            parameter,
            error2,
            (FILE, 92),
            "attempt to read an unexisting association",
            Exn::NotFound,
            output,
        )
    }
}

pub fn find_option_without_logs<K: Ord + Clone, A: Clone>(
    parameter: &Parameters,
    error: Errors,
    a: &K,
    b: &Hash<K, A>,
) -> (Errors, Option<(i64, A)>) {
    map::find_option_without_logs(parameter, error, a, b)
}

/// `find_option_log_on_the_fly a b` (`Lift_error_logs`): runs
/// `find_option` with the KaSa dummy parameters and a fresh error log,
/// then `Exception.print`s that log
pub fn find_option_log_on_the_fly<K: Ord + Clone, A: Clone>(
    a: &K,
    b: &Hash<K, A>,
) -> Result<Option<(i64, A)>, Exn> {
    let parameters = dummy_parameters(CalledFrom::KaSa).get()?;
    let error = empty_exceptions_caught_and_uncaught();
    let (error, output) = find_option(&parameters, error, a, b);
    print(&parameters, &error);
    Ok(output)
}

/// `iter f hash`: `f key asso int`, increasing keys
pub fn iter<K: Ord + Clone, A: Clone>(f: &mut dyn FnMut(&K, &A, i64), hash: &Hash<K, A>) {
    hash.iter(&mut |k, (i, a)| f(k, a, *i))
}

/// `fold f hash acc`: `f key asso int acc`, increasing keys
pub fn fold<K: Ord + Clone, A: Clone, B>(
    f: &mut dyn FnMut(&K, &A, i64, B) -> B,
    hash: &Hash<K, A>,
    acc: B,
) -> B {
    hash.fold(acc, &mut |k, (i, a), acc| f(k, a, *i, acc))
}
