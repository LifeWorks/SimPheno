//! Port of mvbdu_sanity.ml: the invariants of an mvbdu (increasing
//! variables / bounds, maximal sharing in memory, maximal compression).

use super::Remanent;
use kappa_mvbdu::boolean_mvbdu::Handler;
use kappa_mvbdu::mvbdu_core::get_skeleton;
use kappa_mvbdu::mvbdu_sig::{compare_cell_int, Cell, Mvbdu, MvbduNode};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::dictionary::Dictionary;
use std::rc::Rc;

/// `allocate_uniquely` of the mvbdu dictionary (`D_mvbdu_skeleton`) for a
/// node of the library: OCaml compares the cell with the stored one
/// physically; a node's cell is the stored one exactly when the node is
/// the stored node (nodes are only made by the dictionary, but for the
/// test's `copy`). `None`: the dictionary refuses (or raises: caught).
pub fn allocate_uniquely(parameters: &Parameters, error: Errors, handler: &mut Handler, mvbdu: &Mvbdu) -> (Errors, bool) {
    let skeleton = get_skeleton(&mvbdu.value);
    let found = Dictionary::fold(
        &mut |k, (asso, b): &(Cell, Mvbdu), _i, acc: Option<(Cell, Mvbdu)>| {
            if acc.is_none() && *k == skeleton {
                Some((asso.clone(), b.clone()))
            } else {
                acc
            }
        },
        &handler.mvbdu_dictionary,
        None,
    );
    match found {
        Some((_, b)) => (error, Rc::ptr_eq(&b, mvbdu)),
        None => {
            let cell = mvbdu.value.clone();
            let cell2 = cell.clone();
            let (error, output) = Dictionary::allocate(
                parameters,
                error,
                &mut |a: &Cell, b: &Cell| compare_cell_int(a, b),
                skeleton,
                cell,
                &mut |key| Rc::new(MvbduNode { id: key, value: cell2.clone() }),
                &handler.mvbdu_dictionary,
            );
            match output {
                None => (error, false),
                Some((_, _, _, dic)) => {
                    handler.mvbdu_dictionary = dic;
                    (error, true)
                }
            }
        }
    }
}

fn safety_check_maximal_sharing(parameters: &Parameters, error: Errors, mvbdu: &Mvbdu, handler: &mut Handler) -> (Errors, bool) {
    let mut error = error;
    let mut work: Vec<Mvbdu> = vec![mvbdu.clone()];
    while let Some(m) = work.pop() {
        let (e, ok) = allocate_uniquely(parameters, error, handler, &m);
        error = e;
        if !ok {
            return (error, false);
        }
        if let Cell::Node(x) = &m.value {
            // branch_true :: branch_false :: tail
            work.push(x.branch_false.clone());
            work.push(x.branch_true.clone());
        }
    }
    (error, true)
}

fn safety_check_maximaly_compressed(mvbdu: &Mvbdu) -> bool {
    let mut work: Vec<Mvbdu> = vec![mvbdu.clone()];
    while let Some(head) = work.pop() {
        if let Cell::Node(x) = &head.value {
            if Rc::ptr_eq(&x.branch_true, &x.branch_false) {
                return false;
            }
            match &x.branch_false.value {
                Cell::Leaf(_) => {}
                Cell::Node(y) => {
                    if Rc::ptr_eq(&x.branch_true, &y.branch_true) {
                        return false;
                    }
                    // branch_false :: branch_true :: tail
                    work.push(x.branch_true.clone());
                    work.push(x.branch_false.clone());
                }
            }
        }
    }
    true
}

fn safety_check_increasing_nodes(mvbdu: &Mvbdu) -> bool {
    let Cell::Node(x) = &mvbdu.value else { return true };
    // the working list, head last
    let mut work: Vec<(Mvbdu, bool, i64, i64)> = vec![
        (x.branch_true.clone(), true, x.variable, x.upper_bound),
        (x.branch_false.clone(), false, x.variable, x.upper_bound),
    ];
    while let Some((m, b, var, bound)) = work.pop() {
        let Cell::Node(x) = &m.value else { continue };
        let new_var = x.variable;
        match var.cmp(&new_var) {
            std::cmp::Ordering::Less => {
                work.push((x.branch_true.clone(), true, new_var, x.upper_bound));
                work.push((x.branch_false.clone(), false, new_var, x.upper_bound));
            }
            std::cmp::Ordering::Greater => return false,
            std::cmp::Ordering::Equal => {
                if b {
                    return false;
                }
                let new_bound = x.upper_bound;
                if bound >= new_bound {
                    return false;
                }
                work.push((x.branch_true.clone(), true, new_var, new_bound));
                work.push((x.branch_false.clone(), false, new_var, new_bound));
            }
        }
    }
    true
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

fn msg(c: bool, b: bool, t: &'static str, f: &'static str) -> &'static str {
    if c {
        if !b {
            t
        } else {
            ""
        }
    } else if b {
        f
    } else {
        ""
    }
}

/// `test handler (b1, b2, b3) bdu`
pub fn test(remanent: Remanent, (b1, b2, b3): (bool, bool, bool), bdu: &Mvbdu) -> (Remanent, bool, Option<String>) {
    let mut handler = remanent.mvbdu_handler.clone();
    let c1 = safety_check_increasing_nodes(bdu);
    let (error, c2) = safety_check_maximal_sharing(&remanent.parameters, remanent.error.clone(), bdu, &mut handler);
    let c3 = safety_check_maximaly_compressed(bdu);
    let remanent = Remanent { error, mvbdu_handler: handler, ..remanent };
    if c1 == b1 && c2 == b2 && c3 == b3 {
        (remanent, true, None)
    } else {
        let s = add_string(
            msg(
                c1,
                b1,
                "Mvbdu_sig.Nodes/bounds were not decreasing, which was not detected",
                "Mvbdu_sig.Nodes/bounds are detected to be not increasing, although they are",
            ),
            &add_string(
                msg(
                    c2,
                    b2,
                    "Representation in memory is not unique, but it was not detected",
                    "Representation in memory is detected to be non unique, although it is",
                ),
                msg(
                    c3,
                    b3,
                    "MVBDU is not maximally compressed, which was not detected",
                    "MVBDU is maximally compressed, which was not detected",
                ),
            ),
        );
        (remanent, false, Some(s))
    }
}
