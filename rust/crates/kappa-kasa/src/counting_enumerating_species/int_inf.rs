//! Port of int_inf.ml: unbounded integers with a `+oo`.
//!
//! OCaml uses `Big_int` (arbitrary precision); [`BigInt`] is a small
//! sign-magnitude equivalent with the operations this module needs
//! (addition, multiplication, successor, decimal printing), so no count
//! overflows where OCaml's would not.

/// An arbitrary-precision integer: sign and magnitude (base 2^32 limbs,
/// least significant first, no trailing zero limb; zero is non-negative).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BigInt {
    neg: bool,
    mag: Vec<u32>,
}

fn trim(v: &mut Vec<u32>) {
    while v.last() == Some(&0) {
        v.pop();
    }
}

fn cmp_mag(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut r = Vec::with_capacity(a.len().max(b.len()) + 1);
    let mut carry = 0u64;
    for i in 0..a.len().max(b.len()) {
        let s = u64::from(a.get(i).copied().unwrap_or(0)) + u64::from(b.get(i).copied().unwrap_or(0)) + carry;
        r.push(s as u32);
        carry = s >> 32;
    }
    if carry > 0 {
        r.push(carry as u32);
    }
    r
}

/// a - b, with |a| >= |b|
fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut r = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for (i, &x) in a.iter().enumerate() {
        let mut d = i64::from(x) - i64::from(b.get(i).copied().unwrap_or(0)) - borrow;
        if d < 0 {
            d += 1 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        r.push(d as u32);
    }
    trim(&mut r);
    r
}

impl BigInt {
    pub fn of_i64(i: i64) -> BigInt {
        let u = i.unsigned_abs();
        let mut mag = vec![u as u32, (u >> 32) as u32];
        trim(&mut mag);
        BigInt { neg: i < 0, mag }
    }

    fn mk(neg: bool, mag: Vec<u32>) -> BigInt {
        let neg = neg && !mag.is_empty();
        BigInt { neg, mag }
    }

    /// `Big_int.add_big_int`
    pub fn add(&self, o: &BigInt) -> BigInt {
        if self.neg == o.neg {
            return BigInt::mk(self.neg, add_mag(&self.mag, &o.mag));
        }
        match cmp_mag(&self.mag, &o.mag) {
            std::cmp::Ordering::Less => BigInt::mk(o.neg, sub_mag(&o.mag, &self.mag)),
            _ => BigInt::mk(self.neg, sub_mag(&self.mag, &o.mag)),
        }
    }

    /// `Big_int.mult_big_int`
    pub fn mul(&self, o: &BigInt) -> BigInt {
        if self.mag.is_empty() || o.mag.is_empty() {
            return BigInt::default();
        }
        let mut r = vec![0u32; self.mag.len() + o.mag.len()];
        for (i, &x) in self.mag.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &y) in o.mag.iter().enumerate() {
                let t = u64::from(x) * u64::from(y) + u64::from(r[i + j]) + carry;
                r[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + o.mag.len();
            while carry > 0 {
                let t = u64::from(r[k]) + carry;
                r[k] = t as u32;
                carry = t >> 32;
                k += 1;
            }
        }
        trim(&mut r);
        BigInt::mk(self.neg != o.neg, r)
    }

    /// `Big_int.succ_big_int`
    pub fn succ(&self) -> BigInt {
        self.add(&BigInt::of_i64(1))
    }

    /// the magnitude shifted right by one bit (an exact halving of an even
    /// number)
    fn half(&self) -> BigInt {
        let mut r = self.mag.clone();
        let mut carry = 0u32;
        for x in r.iter_mut().rev() {
            let next = *x & 1;
            *x = (*x >> 1) | (carry << 31);
            carry = next;
        }
        trim(&mut r);
        BigInt::mk(self.neg, r)
    }
}

impl std::fmt::Display for BigInt {
    /// `Big_int.string_of_big_int`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.mag.is_empty() {
            return f.write_str("0");
        }
        // repeated division by 10^9
        let mut m = self.mag.clone();
        let mut chunks = Vec::new();
        while !m.is_empty() {
            let mut rem = 0u64;
            for x in m.iter_mut().rev() {
                let cur = (rem << 32) | u64::from(*x);
                *x = (cur / 1_000_000_000) as u32;
                rem = cur % 1_000_000_000;
            }
            trim(&mut m);
            chunks.push(rem as u32);
        }
        let mut s = String::new();
        if self.neg {
            s.push('-');
        }
        let mut it = chunks.iter().rev();
        if let Some(h) = it.next() {
            s.push_str(&h.to_string());
        }
        for c in it {
            s.push_str(&format!("{c:09}"));
        }
        f.write_str(&s)
    }
}

/// `bi_intinf`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntInf {
    Int(BigInt),
    Infinity,
}

/// `equal`
pub fn equal(a: &IntInf, b: &IntInf) -> bool {
    a == b
}

/// `bi_add`
pub fn bi_add(a: &IntInf, b: &IntInf) -> IntInf {
    match (a, b) {
        (IntInf::Infinity, _) | (_, IntInf::Infinity) => IntInf::Infinity,
        (IntInf::Int(i), IntInf::Int(j)) => IntInf::Int(i.add(j)),
    }
}

/// `bi_mult`
pub fn bi_mult(a: &IntInf, b: &IntInf) -> IntInf {
    match (a, b) {
        (IntInf::Infinity, _) | (_, IntInf::Infinity) => IntInf::Infinity,
        (IntInf::Int(i), IntInf::Int(j)) => IntInf::Int(i.mul(j)),
    }
}

pub const INFTY: IntInf = IntInf::Infinity;
pub const BI_ZERO: IntInf = IntInf::Int(BigInt { neg: false, mag: Vec::new() });

/// `bi_one`
pub fn bi_one() -> IntInf {
    bi_of_int(1)
}

pub fn bi_of_int(i: i64) -> IntInf {
    IntInf::Int(BigInt::of_i64(i))
}

/// `bi_string_of`
pub fn bi_string_of(i: &IntInf) -> String {
    match i {
        IntInf::Int(i) => i.to_string(),
        IntInf::Infinity => "+oo".into(),
    }
}

/// `bi_n_n_plus_1_divided_by_2 n` = `n * (n + 1) / 2` (UB-139 fixed:
/// upstream `big_two` was `Big_int.unit_big_int`, one, so every `n` was
/// "even" and the result was `n * (n + 1)`). `n * (n + 1)` is even, so
/// the halving is exact, as each branch of the fixed OCaml.
pub fn bi_n_n_plus_1_divided_by_2(n: &IntInf) -> IntInf {
    match n {
        IntInf::Int(i) => IntInf::Int(i.mul(&i.succ()).half()),
        IntInf::Infinity => IntInf::Infinity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bigint_arith() {
        let a = BigInt::of_i64(i64::MAX);
        let p = a.mul(&a).mul(&a);
        assert_eq!(
            p.to_string(),
            "784637716923335095224261902710254454442933591094742482943"
        );
        assert_eq!(BigInt::of_i64(-5).add(&BigInt::of_i64(3)).to_string(), "-2");
        assert_eq!(BigInt::of_i64(-5).add(&BigInt::of_i64(5)), BigInt::default());
        assert_eq!(BigInt::of_i64(1_000_000_000).mul(&BigInt::of_i64(-1_000_000_000)).to_string(), "-1000000000000000000");
        // UB-139: n (n + 1) / 2 (upstream 42 for 6)
        for (n, r) in [(0, "0"), (1, "1"), (2, "3"), (5, "15"), (6, "21"), (7, "28"), (-3, "3"), (-4, "6")] {
            assert_eq!(bi_string_of(&bi_n_n_plus_1_divided_by_2(&bi_of_int(n))), r, "n = {n}");
        }
        let big = BigInt::of_i64(i64::MAX);
        let exp = big.mul(&big.succ());
        assert_eq!(bi_n_n_plus_1_divided_by_2(&IntInf::Int(big)), IntInf::Int(exp.half()));
        assert_eq!(bi_string_of(&bi_n_n_plus_1_divided_by_2(&bi_of_int(i64::MAX))), "42535295865117307928310139910543638528");
    }
}
