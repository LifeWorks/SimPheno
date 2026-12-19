//! Port of core/dataStructures/fractions.ml (`Fractions`), OCaml 63-bit
//! integer arithmetic.

use kappa_ds::error::{KResult, KappaError};
use ocaml_compat::int63;

/// `Fractions.t`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fraction {
    pub num: i64,
    pub den: i64,
}

fn div0() -> KappaError {
    KappaError::Exn("Division_by_zero".into())
}

/// `Tools.gcd_2`
pub fn gcd_2(a: i64, b: i64) -> i64 {
    // OCaml's `abs` and `mod` on 63-bit ints (no overflow below 2^62)
    let a = int63::wrap(a.wrapping_abs());
    let b = int63::wrap(b.wrapping_abs());
    let (mut a, mut b) = if a < b { (b, a) } else { (a, b) };
    while b != 0 {
        let r = a.wrapping_rem(b);
        a = b;
        b = r;
    }
    a
}

/// `Tools.lcm_2`
pub fn lcm_2(a: i64, b: i64) -> KResult<i64> {
    let p = int63::mul(int63::wrap(a.wrapping_abs()), int63::wrap(b.wrapping_abs()));
    int63::div(p, gcd_2(a, b)).map_err(|_| div0())
}

/// `Tools.lcm`
pub fn lcm(list: &[i64]) -> KResult<i64> {
    match list.split_first() {
        None => Ok(0),
        Some((h, t)) => t.iter().try_fold(*h, |acc, x| lcm_2(acc, *x)),
    }
}

#[allow(clippy::should_implement_trait)] // the OCaml names; fallible
impl Fraction {
    fn sign(self) -> Fraction {
        if self.num == 0 {
            Fraction { num: 0, den: 1 }
        } else if self.den < 0 {
            Fraction { num: int63::neg(self.num), den: int63::neg(self.den) }
        } else {
            self
        }
    }

    /// `simplify`
    pub fn simplify(self) -> KResult<Fraction> {
        if self.den == 1 {
            return Ok(self);
        }
        let gcd = gcd_2(self.num, self.den);
        let num = int63::div(self.num, gcd).map_err(|_| div0())?;
        let den = int63::div(self.den, gcd).map_err(|_| div0())?;
        Ok(Fraction { num, den }.sign())
    }

    /// `add`
    pub fn add(self, b: Fraction) -> KResult<Fraction> {
        Fraction {
            num: int63::add(int63::mul(self.num, b.den), int63::mul(b.num, self.den)),
            den: int63::mul(b.den, self.den),
        }
        .simplify()
    }

    /// `op`
    pub fn op(self) -> Fraction {
        Fraction { num: int63::neg(self.num), den: self.den }
    }

    /// `sub`
    pub fn sub(self, b: Fraction) -> KResult<Fraction> {
        self.add(b.op())
    }

    /// `mult`
    pub fn mult(self, b: Fraction) -> KResult<Fraction> {
        Fraction { num: int63::mul(self.num, b.num), den: int63::mul(self.den, b.den) }.simplify()
    }

    /// `inv`
    pub fn inv(self) -> Option<Fraction> {
        if self.num == 0 {
            None
        } else {
            Some(Fraction { num: self.den, den: self.num })
        }
    }

    /// `div`
    pub fn div(self, b: Fraction) -> KResult<Option<Fraction>> {
        match b.inv() {
            None => Ok(None),
            Some(b_inv) => self.mult(b_inv).map(Some),
        }
    }

    pub const ZERO: Fraction = Fraction { num: 0, den: 1 };

    /// `is_equal` (structural)
    pub fn is_equal(self, b: Fraction) -> bool {
        self == b
    }

    /// `of_int`
    pub fn of_int(i: i64) -> KResult<Fraction> {
        Fraction { num: i, den: 1 }.simplify()
    }

    /// `is_zero`
    pub fn is_zero(self) -> bool {
        self.num == 0
    }

    /// `one`
    pub fn one() -> Fraction {
        Fraction { num: 1, den: 1 }
    }
}
