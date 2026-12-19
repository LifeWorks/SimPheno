//! Port of list_sanity.ml: the invariants of a hash-consed association
//! list (increasing variables, maximal sharing in memory).

use super::Remanent;
use kappa_mvbdu::boolean_mvbdu::Handler;
use kappa_mvbdu::list_sig::{List, ListCell, ListSkeleton};
use kappa_params::exception_without_parameter::Errors;
use std::rc::Rc;

/// `allocate_uniquely` of the association-list dictionary for a list of
/// the library (see `mvbdu_sanity::allocate_uniquely`)
fn allocate_uniquely(error: Errors, handler: &mut Handler, list: &List<i64>) -> (Errors, bool) {
    let skeleton = match &list.value {
        ListCell::Empty => ListSkeleton::Empty,
        ListCell::Cons { variable, association, tail } => {
            ListSkeleton::Cons { variable: *variable, association: *association, tail: tail.id }
        }
    };
    let found = kappa_toolset::dictionary::Dictionary::fold(
        &mut |k, (_asso, b): &(ListCell<i64>, List<i64>), _i, acc: Option<List<i64>>| {
            if acc.is_none() && *k == skeleton {
                Some(b.clone())
            } else {
                acc
            }
        },
        &handler.association_list_dictionary,
        None,
    );
    match found {
        Some(b) => (error, Rc::ptr_eq(&b, list)),
        // every list of the test is in the dictionary
        None => (error, false),
    }
}

fn safety_check_maximal_sharing(error: Errors, list: &List<i64>, handler: &mut Handler) -> (Errors, bool) {
    let mut error = error;
    let mut l = list.clone();
    loop {
        match &l.value {
            ListCell::Empty => return (error, true),
            ListCell::Cons { tail, .. } => {
                let (e, ok) = allocate_uniquely(error, handler, &l);
                error = e;
                if !ok {
                    return (error, false);
                }
                let t = tail.clone();
                l = t;
            }
        }
    }
}

fn safety_check_increasing_nodes(list: &List<i64>) -> bool {
    let ListCell::Cons { variable, tail, .. } = &list.value else { return true };
    let mut var = *variable;
    let mut l = tail.clone();
    loop {
        let next = match &l.value {
            ListCell::Empty => return true,
            ListCell::Cons { variable, tail, .. } => {
                if var >= *variable {
                    return false;
                }
                var = *variable;
                tail.clone()
            }
        };
        l = next;
    }
}

fn add_string(m1: &str, m2: &str) -> String {
    if m1.is_empty() {
        m2.to_string()
    } else if m2.is_empty() {
        m1.to_string()
    } else {
        format!("{m1} / {m2}")
    }
}

/// `test handler (b1, b2) list`
pub fn test(remanent: Remanent, (b1, b2): (bool, bool), list: &List<i64>) -> (Remanent, bool, Option<String>) {
    let mut handler = remanent.mvbdu_handler.clone();
    let c1 = safety_check_increasing_nodes(list);
    let (error, c2) = safety_check_maximal_sharing(remanent.error.clone(), list, &mut handler);
    let remanent = Remanent { error, mvbdu_handler: handler, ..remanent };
    if c1 == b1 && c2 == b2 {
        return (remanent, true, None);
    }
    let m1 = if c1 {
        if !b1 { "List_sig.Nodes were not decreasing, which was not detected" } else { "" }
    } else if b1 {
        "List_sig.Nodes are detected to be not increasing, although they are"
    } else {
        ""
    };
    let m2 = if c2 {
        if !b2 { "Representation in memory is not unique, but it was not detected" } else { "" }
    } else if b2 {
        "Representation in memory is detected to be non unique, although it is"
    } else {
        ""
    };
    (remanent, false, Some(add_string(m1, m2)))
}
