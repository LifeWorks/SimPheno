//! Port of counting_test.ml: the two counting examples of the sanity test.

use super::counting_algebrae::{Counting, Enumeration, ExplicitEnumeration};
use super::counting_engine::{Count, HoleHandler};
use super::int_inf::{self, IntInf};
use kappa_params::exception::empty_exceptions_caught_and_uncaught;
use kappa_params::remanent_parameters_sig::Parameters;

/// `f parameters dual dual_and_self interface_of_brick init`: both counts,
/// printed on `out`
fn f(parameters: &Parameters, hh: &HoleHandler<'_>, init: &[(i64, i64)], out: &mut dyn FnMut(&str)) -> (IntInf, IntInf) {
    let init = init.to_vec();
    let i = Count::<ExplicitEnumeration>::count(parameters, empty_exceptions_caught_and_uncaught(), hh, &init, out);
    let j = Count::<Counting>::count(parameters, empty_exceptions_caught_and_uncaught(), hh, &init, out);
    (ExplicitEnumeration::size_of_abstract_species_set(&i), Counting::size_of_abstract_species_set(&j))
}

/// A test of the sanity test: its name and whether it passed
pub type TestResult = (&'static str, bool);

/// `test_counting_procedure parameters` (the two examples are run, and
/// printed, when the list is built)
pub fn test_counting_procedure(parameters: &Parameters, out: &mut dyn FnMut(&str)) -> Vec<TestResult> {
    let print_hole = |o: &mut dyn FnMut(&str), x: i64| o(&x.to_string());
    let dual1 = |x: i64| -> Vec<i64> {
        match x {
            1 => vec![2, 3],
            2 | 3 => vec![1],
            4 => vec![5],
            5 => vec![4],
            _ => vec![],
        }
    };
    let dual = |e, x| (e, dual1(x));
    let dual_and_self = |e, x| (e, dual1(x), x == 6);
    let interface_of_brick = |e, x: i64| {
        (
            e,
            match x {
                0 => vec![1],
                1 => vec![2, 3],
                3 => vec![4],
                4 => vec![5, 6],
                _ => vec![],
            },
        )
    };
    let hh = HoleHandler { dual: &dual, dual_and_self: &dual_and_self, interface_of_brick: &interface_of_brick, print_hole: &print_hole };
    let init = [(2, 0), (4, 1), (5, 2), (2, 3), (2, 4)];
    out("\n\nFirst test\n\n");
    let n = f(parameters, &hh, &init, out);
    let dual2 = |x: i64| -> Vec<i64> {
        if x == 1 {
            vec![2]
        } else if x == 2 {
            vec![1]
        } else {
            vec![]
        }
    };
    let dual = |e, x| (e, dual2(x));
    let dual_and_self = |e, x| (e, dual2(x), false);
    let interface_of_brick = |e, x: i64| {
        (
            e,
            if x == 1 {
                vec![2]
            } else if x == 2 {
                vec![1, 2]
            } else {
                vec![]
            },
        )
    };
    let hh = HoleHandler { dual: &dual, dual_and_self: &dual_and_self, interface_of_brick: &interface_of_brick, print_hole: &print_hole };
    let init = [(1, 1), (1, 2)];
    out("\n\nSecond test\n\n");
    let m = f(parameters, &hh, &init, out);
    vec![
        ("Counting0", int_inf::equal(&n.0, &n.1)),
        // UB-139: 31 with n(n+1)/2 (41 upstream, where big_two is 1);
        // the OCaml test with UB-139.patch expects 31 too
        ("Counting1", int_inf::equal(&n.0, &int_inf::bi_of_int(31))),
        ("Counting2", int_inf::equal(&m.0, &m.1)),
        ("Counting3", int_inf::equal(&m.0, &IntInf::Infinity)),
    ]
}
