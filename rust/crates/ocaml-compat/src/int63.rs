//! OCaml native `int` semantics on x86-64 (determinism item D11): 63-bit
//! two's complement, so arithmetic wraps at 2^62, not 2^63.
//!
//! Values are carried in `i64` and kept in the 63-bit range; every operation
//! that can leave the range goes through [`wrap`].

pub const MAX_INT: i64 = (1 << 62) - 1;
pub const MIN_INT: i64 = -(1 << 62);

/// Truncate to 63 bits and sign-extend (what tagging does).
pub fn wrap(x: i64) -> i64 {
    x.wrapping_shl(1) >> 1
}

pub fn add(a: i64, b: i64) -> i64 {
    wrap(a.wrapping_add(b))
}

pub fn sub(a: i64, b: i64) -> i64 {
    wrap(a.wrapping_sub(b))
}

pub fn mul(a: i64, b: i64) -> i64 {
    wrap(a.wrapping_mul(b))
}

pub fn neg(a: i64) -> i64 {
    wrap(a.wrapping_neg())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DivisionByZero;

impl std::fmt::Display for DivisionByZero {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Division_by_zero")
    }
}

impl std::error::Error for DivisionByZero {}

/// OCaml `/`: truncated; `min_int / -1 = min_int`.
pub fn div(a: i64, b: i64) -> Result<i64, DivisionByZero> {
    if b == 0 {
        return Err(DivisionByZero);
    }
    Ok(wrap(a.wrapping_div(b)))
}

/// OCaml `mod`: sign of the dividend.
pub fn rem(a: i64, b: i64) -> Result<i64, DivisionByZero> {
    if b == 0 {
        return Err(DivisionByZero);
    }
    Ok(wrap(a.wrapping_rem(b)))
}

/// `Int64.div` (full 64 bits): `min_int / -1 = min_int`.
pub fn div64(a: i64, b: i64) -> Result<i64, DivisionByZero> {
    if b == 0 {
        return Err(DivisionByZero);
    }
    Ok(a.wrapping_div(b))
}

pub fn rem64(a: i64, b: i64) -> Result<i64, DivisionByZero> {
    if b == 0 {
        return Err(DivisionByZero);
    }
    Ok(a.wrapping_rem(b))
}

/// `Int64.to_int`: drop the top bit.
pub fn of_int64(x: i64) -> i64 {
    wrap(x)
}

/// x86-64 `cvttsd2si`: truncation, and the "integer indefinite" value
/// `i64::MIN` for NaN and out-of-range inputs.
pub fn cvttsd2si(x: f64) -> i64 {
    // 2^63 as f64 is exact; the valid range is (-2^63 - 1, 2^63)
    if x.is_nan() || x >= 9_223_372_036_854_775_808.0 || x < -9_223_372_036_854_775_808.0 {
        i64::MIN
    } else {
        x.trunc() as i64
    }
}

/// OCaml native `int_of_float`: `cvttsd2si`, then tagging drops the top bit.
/// So NaN and huge values give 0, and values in [2^62, 2^63) wrap.
pub fn int_of_float(x: f64) -> i64 {
    wrap(cvttsd2si(x))
}

/// `Int64.of_float` (no tagging).
pub fn int64_of_float(x: f64) -> i64 {
    cvttsd2si(x)
}

/// OCaml `Stdlib.compare` on floats: a total order where NaN equals itself
/// and is smaller than everything else.
pub fn compare_float(x: f64, y: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if x < y {
        Less
    } else if x > y {
        Greater
    } else if x == y {
        Equal
    } else if x.is_nan() {
        if y.is_nan() { Equal } else { Less }
    } else {
        Greater
    }
}

/// OCaml `Stdlib.min` on floats: `if x <= y then x else y` (so a NaN
/// operand yields `y`, and `min 0. (-0.)` is `0.`).
pub fn min_float(x: f64, y: f64) -> f64 {
    if x <= y { x } else { y }
}

/// OCaml `Stdlib.max` on floats: `if x >= y then x else y`.
pub fn max_float(x: f64, y: f64) -> f64 {
    if x >= y { x } else { y }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping() {
        assert_eq!(add(MAX_INT, 1), MIN_INT);
        assert_eq!(mul(1 << 61, 2), MIN_INT);
        assert_eq!(div(MIN_INT, -1), Ok(MIN_INT));
        assert_eq!(rem(7, 0), Err(DivisionByZero));
        assert_eq!(rem(-7, 2), Ok(-1));
        assert_eq!(int_of_float(f64::NAN), 0);
        assert_eq!(int_of_float(1e30), 0);
        assert_eq!(int_of_float(-2.9), -2);
    }
}
