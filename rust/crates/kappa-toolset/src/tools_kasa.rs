//! Port of core/KaSa_rep/more_datastructures/tools_kasa.ml (`Tools_kasa`).
//! Strings are OCaml strings (one char per byte, `ocaml_compat::ostr`).

use kappa_params::remanent_parameters::get_make_labels_compatible_with_dot;
use kappa_params::remanent_parameters_sig::Parameters;
use ocaml_compat::ostr;

pub fn fst_option<A: Clone, B>(x: &Option<(A, B)>) -> Option<A> {
    x.as_ref().map(|(a, _)| a.clone())
}

pub fn snd_option<A, B: Clone>(x: &Option<(A, B)>) -> Option<B> {
    x.as_ref().map(|(_, b)| b.clone())
}

/// `escape_label_in_dot`: `"` -> `\"`, `\` -> `\\`
pub fn escape_label_in_dot(s: &str) -> String {
    let mut out = Vec::new();
    for c in ostr::to_bytes(s).iter().copied() {
        match c {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            c => out.push(c),
        }
    }
    ostr::of_bytes(&out)
}

/// `make_id_compatible_with_dot_format parameters error string`
pub fn make_id_compatible_with_dot_format<E>(
    parameters: &Parameters,
    error: E,
    string: &str,
) -> (E, String) {
    let tab = get_make_labels_compatible_with_dot(parameters);
    let mut out = Vec::new();
    for c in ostr::to_bytes(string).iter().copied() {
        match tab.get(&c) {
            Some(l) => out.extend_from_slice(l),
            None => out.push(c),
        }
    }
    (error, ostr::of_bytes(&out))
}

/// `sorted_parts_of_list n list`: the `n`-element sublists, in OCaml's
/// order
pub fn sorted_parts_of_list<T: Ord + Clone>(n: i64, list: &[T]) -> Vec<Vec<T>> {
    let mut list = list.to_vec();
    // List.sort (fun a b -> compare b a): stable, decreasing
    list.sort_by(|a, b| b.cmp(a));
    // suffix: OCaml list reversed (head last); output: consed (head last)
    fn aux<T: Clone>(k: i64, list: &[T], suffix: &mut Vec<T>, output: &mut Vec<Vec<T>>) {
        if k == 0 {
            output.push(suffix.iter().rev().cloned().collect());
        } else if let Some((h, t)) = list.split_first() {
            suffix.push(h.clone());
            aux(k - 1, t, suffix, output);
            suffix.pop();
            aux(k, t, suffix, output);
        }
    }
    let mut output = Vec::new();
    aux(n, &list, &mut Vec::new(), &mut output);
    output.reverse();
    output
}

/// `sort_list key parameter error list`: OCaml sorts the reversed list by
/// decreasing key (stable) and reverses the result: increasing keys, equal
/// keys in list order
pub fn sort_list<P, E, T: Clone, K: Ord>(
    key: &mut dyn FnMut(&P, E, &T) -> (E, K),
    parameter: &P,
    error: E,
    list: &[T],
) -> (E, Vec<T>) {
    let mut error = error;
    let mut refined: Vec<(K, &T)> = Vec::with_capacity(list.len());
    for a in list {
        let (e, k) = key(parameter, error, a);
        error = e;
        refined.push((k, a));
    }
    refined.reverse();
    refined.sort_by(|(a, _), (b, _)| b.cmp(a));
    (
        error,
        refined.into_iter().rev().map(|(_, a)| a.clone()).collect(),
    )
}
