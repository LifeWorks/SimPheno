//! Port of core/KaSa_rep/frontend/influence_labels.ml (`Influence_labels`):
//! the labels of the influence relations. Only `Int_labels` and
//! `Extensive (Int_labels)` (the `Quark_type.Labels` instance) are used by
//! KaSa; `Empty` and `Implicit` are not instantiated anywhere and are not
//! ported.
//!
//! A label is an `int`: `i >= 0` is the agent `i` of the rule, `i < 0`
//! the side effect `-i - 1` (printed `"-i-1*"`). A label set is a
//! `SetMap` set of ints, a couple set a `SetMap` set of pairs (the exact
//! AVL ports, ascending fold order as OCaml).
//!
//! Upstream quirk reproduced: `Extensive.to_string` discards the strings
//! it builds (`let _ = ... :: sol`) and always returns `["["; "]"]`.

use kappa_ds::set::Set;
use kappa_logging::lfprintf;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::get_logger;
use kappa_params::remanent_parameters_sig::Parameters;

/// `label` (`Int_labels.label = int`)
pub type Label = i64;
/// `label_set`
pub type LabelSet = Set<Label>;
/// `label_set_couple`
pub type LabelSetCouple = Set<(Label, Label)>;

/// `Int_labels.label_of_int`
pub fn label_of_int(_parameters: &Parameters, error: Errors, i: i64) -> (Errors, Label) {
    (error, i)
}

/// `Int_labels.to_string`
pub fn label_to_string(_parameters: &Parameters, error: Errors, i: Label) -> (Errors, String) {
    (error, label_string(i))
}

/// the string of `Int_labels.to_string` (also `Int_labels.print`)
pub fn label_string(i: Label) -> String {
    if i < 0 {
        format!("{}*", -i - 1)
    } else {
        i.to_string()
    }
}

/// `Int_labels.dump`
pub fn label_dump(parameters: &Parameters, error: Errors, i: Label) -> Errors {
    let (error, s) = label_to_string(parameters, error, i);
    lfprintf!(get_logger(parameters), "%s", s.as_str());
    error
}

/// `Int_labels.int_of_label`
pub fn int_of_label(i: Label) -> i64 {
    i
}

/// `Labels.empty`
pub fn empty() -> LabelSet {
    Set::empty()
}

/// `Labels.member`
pub fn member(l: Label, s: &LabelSet) -> bool {
    s.mem(&l)
}

/// `Labels.empty_couple`
pub fn empty_couple() -> LabelSetCouple {
    Set::empty()
}

/// `Labels.is_empty_couple`
pub fn is_empty_couple(s: &LabelSetCouple) -> bool {
    s.is_empty()
}

/// `Labels.add_set` (returns the set itself when `l` is in it)
pub fn add_set(l: Label, s: &LabelSet) -> LabelSet {
    s.add(l)
}

/// `Labels.remove_set` (returns the set itself when `l` is not in it)
pub fn remove_set(l: Label, s: &LabelSet) -> LabelSet {
    s.remove(&l)
}

/// `Labels.add_couple remanent error bool a b sol`: every pair of `a x b`
/// (but the diagonal when `bool` is false) added to `sol`
pub fn add_couple(
    _parameters: &Parameters,
    error: Errors,
    bool: bool,
    a: &LabelSet,
    b: &LabelSet,
    sol: LabelSetCouple,
) -> (Errors, LabelSetCouple) {
    let sol = a.fold(
        |&x, sol: LabelSetCouple| {
            b.fold(
                |&y, sol: LabelSetCouple| {
                    if !bool && x == y {
                        sol
                    } else {
                        sol.add((x, y))
                    }
                },
                sol,
            )
        },
        sol,
    );
    (error, sol)
}

/// `Labels.dump parameter error handler a`
pub fn dump(parameters: &Parameters, error: Errors, a: &LabelSet) -> Errors {
    let log = get_logger(parameters);
    lfprintf!(log, "[");
    let (_, error) = a.fold(
        |&x, (bool, error): (bool, Errors)| {
            let (error, s) = label_to_string(parameters, error, x);
            if bool {
                lfprintf!(log, ";%s", s.as_str());
            } else {
                lfprintf!(log, "%s", s.as_str());
            }
            (true, error)
        },
        (false, error),
    );
    lfprintf!(log, "]");
    error
}

/// `Labels.to_string parameter error handler a` (always `["["; "]"]`, see
/// the module documentation)
pub fn to_string(parameters: &Parameters, error: Errors, a: &LabelSet) -> (Errors, Vec<String>) {
    let (_, error) = a.fold(
        |&x, (_bool, error): (bool, Errors)| {
            let (error, _s) = label_to_string(parameters, error, x);
            (true, error)
        },
        (false, error),
    );
    (error, vec!["[".to_string(), "]".to_string()])
}

/// `Labels.dump_couple parameter error handler a`
pub fn dump_couple(parameters: &Parameters, error: Errors, a: &LabelSetCouple) -> Errors {
    let log = get_logger(parameters);
    let (_, error) = a.fold(
        |&(x, y), (bool, error): (bool, Errors)| {
            let (error, x) = label_to_string(parameters, error, x);
            let (error, y) = label_to_string(parameters, error, y);
            if bool {
                lfprintf!(log, ";[%s->%s]", x.as_str(), y.as_str());
            } else {
                lfprintf!(log, "[%s->%s]", x.as_str(), y.as_str());
            }
            (true, error)
        },
        (false, error),
    );
    error
}

/// `Labels.filter_couple parameter error handler f a`
pub fn filter_couple<E>(
    _parameters: &Parameters,
    error: E,
    f: &mut dyn FnMut(E, Label, Label) -> (E, bool),
    a: &LabelSetCouple,
) -> (E, LabelSetCouple) {
    a.fold(
        |&(x, y), (error, set): (E, LabelSetCouple)| {
            let (error, keep) = f(error, x, y);
            (error, if keep { set.add((x, y)) } else { set })
        },
        (error, Set::empty()),
    )
}

/// `Labels.to_string_couple parameter error handler a`
pub fn to_string_couple(
    parameters: &Parameters,
    error: Errors,
    a: &LabelSetCouple,
) -> (Errors, Vec<String>) {
    let (_, sol, error) = a.fold(
        |&(x, y), (bool, mut sol, error): (bool, Vec<String>, Errors)| {
            let (error, x) = label_to_string(parameters, error, x);
            let (error, y) = label_to_string(parameters, error, y);
            sol.push(if bool {
                format!(";[{x}->{y}]")
            } else {
                format!("[{x}->{y}]")
            });
            (true, sol, error)
        },
        (false, Vec::new(), error),
    );
    (error, sol)
}

/// `Labels.convert_label_set_couple set`: the pairs in decreasing order
/// (a fold that conses)
pub fn convert_label_set_couple(set: &LabelSetCouple) -> Vec<(i64, i64)> {
    let mut v = set.fold(
        |&(a, b), mut l: Vec<(i64, i64)>| {
            l.push((int_of_label(a), int_of_label(b)));
            l
        },
        Vec::new(),
    );
    v.reverse();
    v
}
