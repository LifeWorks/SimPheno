//! Port of numerical_domains/integer.ml: integers with +infinity.

use crate::fraction::idiv;
use kappa_params::exception::raise;
use kappa_params::exn::Exn;
use ocaml_compat::int63;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unbounded {
    Bounded(i64),
    Infinity,
}

use Unbounded::*;

pub fn plus(x: Unbounded, y: Unbounded) -> Unbounded {
    match (x, y) {
        (Bounded(x), Bounded(y)) => Bounded(int63::add(x, y)),
        _ => Infinity,
    }
}

pub fn min(a: Unbounded, b: Unbounded) -> Unbounded {
    match (a, b) {
        (Bounded(x), Bounded(y)) => {
            if x < y {
                a
            } else {
                b
            }
        }
        (Bounded(_), Infinity) => a,
        (Infinity, _) => b,
    }
}

/// `minl` (raises `Exit` on the empty list)
pub fn minl(l: &[Unbounded]) -> Unbounded {
    match l.split_first() {
        Some((a, b)) => b.iter().fold(*a, |rep, x| min(*x, rep)),
        None => raise(Exn::Exit),
    }
}

pub fn max(a: Unbounded, b: Unbounded) -> Unbounded {
    match (a, b) {
        (Bounded(x), Bounded(y)) => {
            if x < y {
                b
            } else {
                a
            }
        }
        _ => Infinity,
    }
}

pub fn div2(x: Unbounded) -> Unbounded {
    match x {
        Bounded(x) => Bounded(idiv(x, 2)),
        Infinity => Infinity,
    }
}

/// `p x y`: x > y
pub fn p(x: Unbounded, y: Unbounded) -> bool {
    match (x, y) {
        (Bounded(x), Bounded(y)) => x > y,
        (_, Infinity) => false,
        (Infinity, Bounded(_)) => true,
    }
}
