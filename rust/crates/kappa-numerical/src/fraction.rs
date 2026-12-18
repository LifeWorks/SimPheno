//! Port of numerical_domains/fraction.ml: fractions on OCaml 63-bit ints
//! (wrapping arithmetic, `Division_by_zero` raised as in OCaml) and the
//! extended fractions with infinities.
//!
//! Faithfulness: `reduit` does not guard a zero denominator (`fdiv` by a
//! zero fraction gives a `{num = ±1; den = 0}` value, no exception);
//! `abs min_int = min_int`.

use kappa_params::exception::raise;
use kappa_params::exn::Exn;
use ocaml_compat::int63;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fraction {
    pub num: i64,
    pub den: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FFraction {
    Frac(Fraction),
    Infinity,
    Unknown,
    Minfinity,
}

use FFraction::*;

/// OCaml `a / b` (raises `Division_by_zero`)
pub fn idiv(a: i64, b: i64) -> i64 {
    match int63::div(a, b) {
        Ok(x) => x,
        Err(_) => raise(Exn::DivisionByZero),
    }
}

/// OCaml `a mod b` (raises `Division_by_zero`)
pub fn imod(a: i64, b: i64) -> i64 {
    match int63::rem(a, b) {
        Ok(x) => x,
        Err(_) => raise(Exn::DivisionByZero),
    }
}

/// OCaml `abs` (`abs min_int = min_int`)
pub fn iabs(a: i64) -> i64 {
    if a >= 0 {
        a
    } else {
        int63::neg(a)
    }
}

pub fn frac(num: i64, den: i64) -> Fraction {
    Fraction { num, den }
}

pub fn trunc(a: FFraction) -> i64 {
    match a {
        Frac(f) => idiv(f.num, f.den),
        _ => raise(Exn::Exit),
    }
}

pub fn floor_int(a: FFraction) -> i64 {
    match a {
        Frac(Fraction { num: x, den: y }) => match (x >= 0, y > 0) {
            (true, true) => idiv(x, y),
            (false, false) => floor_int(Frac(frac(int63::neg(x), int63::neg(y)))),
            (true, false) => int63::neg(cell_int(Frac(frac(x, int63::neg(y))))),
            (false, true) => int63::neg(cell_int(Frac(frac(int63::neg(x), y)))),
        },
        _ => raise(Exn::Exit),
    }
}

pub fn cell_int(a: FFraction) -> i64 {
    match a {
        Frac(Fraction { num: x, den: y }) => match (x >= 0, y > 0) {
            (true, true) => {
                let q = idiv(x, y);
                if int63::mul(q, y) == x {
                    q
                } else {
                    int63::add(q, 1)
                }
            }
            (false, false) => cell_int(Frac(frac(int63::neg(x), int63::neg(y)))),
            (true, false) => int63::neg(floor_int(Frac(frac(x, int63::neg(y))))),
            (false, true) => int63::neg(floor_int(Frac(frac(int63::neg(x), y)))),
        },
        _ => raise(Exn::Exit),
    }
}

pub const ZERO: Fraction = Fraction { num: 0, den: 1 };

pub fn pgcd(a: i64, b: i64) -> i64 {
    fn aux(mut a: i64, mut b: i64) -> i64 {
        while b != 0 {
            let r = imod(a, b);
            a = b;
            b = r;
        }
        a
    }
    let (a, b) = (iabs(a), iabs(b));
    if a < b {
        aux(b, a)
    } else {
        aux(a, b)
    }
}

pub fn reduit(f: Fraction) -> Fraction {
    let (n, d) = (f.num, f.den);
    if n == 0 {
        frac(0, 1)
    } else {
        let e = pgcd(n, d);
        let (n, d) = (idiv(n, e), idiv(d, e));
        if d < 0 {
            frac(int63::neg(n), int63::neg(d))
        } else {
            frac(n, d)
        }
    }
}

pub fn finf(a: Fraction, b: Fraction) -> bool {
    int63::mul(a.num, b.den) < int63::mul(a.den, b.num)
}

pub fn finfeq(a: Fraction, b: Fraction) -> bool {
    int63::mul(a.num, b.den) <= int63::mul(a.den, b.num)
}

pub fn fplus(a: Fraction, b: Fraction) -> Fraction {
    reduit(frac(int63::add(int63::mul(a.num, b.den), int63::mul(a.den, b.num)), int63::mul(a.den, b.den)))
}

pub fn fmoins(a: Fraction, b: Fraction) -> Fraction {
    reduit(frac(int63::sub(int63::mul(a.num, b.den), int63::mul(a.den, b.num)), int63::mul(a.den, b.den)))
}

pub fn ffois(a: Fraction, b: Fraction) -> Fraction {
    reduit(frac(int63::mul(a.num, b.num), int63::mul(a.den, b.den)))
}

pub fn fdiv(a: Fraction, b: Fraction) -> Fraction {
    reduit(frac(int63::mul(a.num, b.den), int63::mul(a.den, b.num)))
}

pub fn ffdiv(a: FFraction, b: FFraction) -> FFraction {
    match (a, b) {
        (Frac(a), Frac(b)) => Frac(fdiv(a, b)),
        (Infinity, Frac(a)) if a.num > 0 => Infinity,
        (Infinity, Frac(a)) if a.num < 0 => Minfinity,
        (Minfinity, Frac(a)) if a.num < 0 => Infinity,
        (Minfinity, Frac(a)) if a.num > 0 => Minfinity,
        (Frac(_), Infinity) => Frac(frac(0, 1)),
        (Frac(_), Minfinity) => Frac(frac(0, 1)),
        _ => Unknown,
    }
}

pub fn ffplus(a: FFraction, i: Fraction, b: FFraction) -> FFraction {
    if i.num == 0 {
        return a;
    }
    let c = match b {
        Unknown => Unknown,
        Infinity if i.num > 0 => Infinity,
        Minfinity if i.num > 0 => Minfinity,
        Infinity => Minfinity,
        Minfinity => Infinity,
        Frac(b) => Frac(ffois(i, b)),
    };
    match (a, c) {
        (_, Frac(c)) if c.num == 0 => a,
        (Unknown, _) => Unknown,
        (_, Unknown) => Unknown,
        (Infinity, Minfinity) => Unknown,
        (Infinity, _) => Infinity,
        (Minfinity, Infinity) => Unknown,
        (_, Infinity) => Infinity,
        (Minfinity, _) => Minfinity,
        (_, Minfinity) => Minfinity,
        (Frac(a), Frac(b)) => Frac(fplus(a, b)),
    }
}

pub fn ffneg(a: FFraction) -> FFraction {
    ffplus(Frac(ZERO), frac(-1, 1), a)
}

pub fn ffmin(a: FFraction, b: FFraction) -> FFraction {
    match (a, b) {
        (Unknown, _) | (_, Unknown) => raise(Exn::Exit),
        (Minfinity, _) | (_, Infinity) => a,
        (Frac(x), Frac(y)) if fmoins(x, y).num < 0 => a,
        (_, b) => b,
    }
}

pub fn ffinf(a: FFraction, b: FFraction) -> bool {
    match (a, b) {
        (Unknown, _) | (_, Unknown) => raise(Exn::Exit),
        (Minfinity, _) | (_, Infinity) => true,
        (Frac(x), Frac(y)) if fmoins(x, y).num < 0 => true,
        _ => false,
    }
}

pub fn ffmax(a: FFraction, b: FFraction) -> FFraction {
    match (a, b) {
        (Unknown, _) | (_, Unknown) => raise(Exn::Exit),
        (Minfinity, _) | (_, Infinity) => b,
        (Frac(x), Frac(y)) if fmoins(x, y).num < 0 => b,
        (a, _) => a,
    }
}

pub fn fsup(a: Fraction, b: Fraction) -> Fraction {
    if finf(a, b) {
        b
    } else {
        a
    }
}

pub fn string_of(a: Fraction) -> String {
    if a.den == 1 {
        a.num.to_string()
    } else {
        format!("({}/{})", a.num, a.den)
    }
}
