//! Port of numerical_domains/occu1.ml: the variables of the counters
//! domains.

use kappa_logging::loggers::fprintf;
use kappa_params::remanent_parameters::get_logger;
use kappa_params::remanent_parameters_sig::Parameters;
use ocaml_compat::format::Arg;

/// `Occu1.trans` (site names and states are the `Ckappa_sig` ints)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trans {
    Bool(i64, i64),
    Site(i64),
    Counter(i64),
    AffineCst,
}

use Trans::*;

/// `Occu1.p`
pub fn p(x: &Trans, y: &Trans) -> i64 {
    let c = |a: i64, b: i64| match a.cmp(&b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    match (x, y) {
        (AffineCst, AffineCst) => 0,
        (_, AffineCst) => -1,
        (AffineCst, _) => 1,
        (Bool(a, b), Bool(a2, b2)) => {
            let cmp = c(*a, *a2);
            if cmp == 0 {
                c(*b, *b2)
            } else {
                cmp
            }
        }
        (Bool(..), _) => 1,
        (_, Bool(..)) => -1,
        (Site(a), Site(b)) => c(*a, *b),
        (_, Site(_)) => -1,
        (Site(_), _) => 1,
        (Counter(a), Counter(b)) => c(*a, *b),
    }
}

/// `Occu1.po`
pub fn po(x: &Trans, y: &Trans) -> bool {
    p(x, y) > 0
}

pub fn string_of_trans(x: &Trans) -> String {
    match x {
        AffineCst => "Affine constant".to_string(),
        Counter(c) => format!("Counter_{c}"),
        Bool(a, b) => format!("Is_site_{a}_in_state_{b}"),
        Site(a) => format!("Site_{a}"),
    }
}

pub fn print_trans(parameters: &Parameters, x: &Trans) {
    let log = get_logger(parameters);
    match x {
        AffineCst => {}
        Counter(c) => fprintf(log, "Counter_%i", &mut [Arg::I(*c)]),
        Site(c) => fprintf(log, "Site_%i", &mut [Arg::I(*c)]),
        Bool(a, b) => fprintf(log, "Is_site_%i_in_state_%i", &mut [Arg::I(*a), Arg::I(*b)]),
    }
}
