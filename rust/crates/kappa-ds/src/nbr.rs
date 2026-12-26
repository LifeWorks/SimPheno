//! Port of `Nbr` (determinism item D11): Kappa's numeric value, an OCaml
//! 63-bit `int`, an `Int64.t`, or a `float`, with OCaml's mixed-type
//! promotion rules.
//!
//! Exact-port notes:
//! * `I` arithmetic wraps at 63 bits (`ocaml_compat::int63`), `I64` at 64.
//! * integer `/` and `mod` raise `Division_by_zero` (`Err` here).
//! * `min`/`max` use OCaml's `if a <= b then a else b` (NaN-sensitive).
//! * `compare` uses `Stdlib.compare` (NaN smallest, equal to itself).
//! * `int_of_float` follows x86-64 `cvttsd2si` + tagging (NaN gives 0).
//! * `Tools.pow64` with the UB-2 fix: right-to-left square-and-multiply
//!   (upstream squared the accumulator while scanning the exponent bits
//!   from the low end, so `pow (I64 3) (I64 2)` was `I64 3`); `Int64`
//!   wrap-around kept. See `tests::ub2_pow64_exponents`.

use crate::operator::{BinAlgOp, CompareOp, UnAlgOp};
use ocaml_compat::int63::{self, DivisionByZero};
use ocaml_compat::{parse, printf};
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy)]
pub enum Nbr {
    F(f64),
    I(i64),
    I64(i64),
}

pub use Nbr::{F, I, I64};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NbrError {
    DivisionByZero,
    InvalidArgument(&'static str),
    Failure(&'static str),
}

impl std::fmt::Display for NbrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NbrError::DivisionByZero => f.write_str("Division_by_zero"),
            NbrError::InvalidArgument(s) => write!(f, "Invalid_argument(\"{s}\")"),
            NbrError::Failure(s) => write!(f, "Failure(\"{s}\")"),
        }
    }
}

impl std::error::Error for NbrError {}

impl From<DivisionByZero> for NbrError {
    fn from(_: DivisionByZero) -> Self {
        NbrError::DivisionByZero
    }
}

type R = Result<Nbr, NbrError>;

type FOp<'a> = &'a dyn Fn(f64, f64) -> f64;
type IOp<'a> = &'a dyn Fn(i64, i64) -> Result<i64, NbrError>;

fn f_of_i(x: i64) -> f64 {
    x as f64
}

/// OCaml `cast_bin_op ~op_f ?op_i ?op_i64`.
fn cast_bin_op(op_f: FOp, op_i: Option<IOp>, op_i64: Option<IOp>, x: Nbr, y: Nbr) -> R {
    Ok(match (x, y) {
        (F(x), F(y)) => F(op_f(x, y)),
        (I(x), F(y)) => F(op_f(f_of_i(x), y)),
        (F(x), I(y)) => F(op_f(x, f_of_i(y))),
        (I(x), I(y)) => match op_i {
            None => F(op_f(f_of_i(x), f_of_i(y))),
            Some(op) => I(op(x, y)?),
        },
        (I(x), I64(y)) => match op_i64 {
            None => F(op_f(f_of_i(x), f_of_i(y))),
            Some(op) => I64(op(x, y)?),
        },
        (I64(x), I(y)) => match op_i64 {
            None => F(op_f(f_of_i(x), f_of_i(y))),
            Some(op) => I64(op(x, y)?),
        },
        (I64(x), I64(y)) => match op_i64 {
            None => F(op_f(f_of_i(x), f_of_i(y))),
            Some(op) => I64(op(x, y)?),
        },
        (F(x), I64(y)) => F(op_f(x, f_of_i(y))),
        (I64(x), F(y)) => F(op_f(f_of_i(x), y)),
    })
}

type UF<'a> = Option<&'a dyn Fn(f64) -> f64>;
type UI<'a> = Option<&'a dyn Fn(i64) -> i64>;

/// OCaml `cast_un_op ?op_f ?op_i ?op_i64`.
fn cast_un_op(op_f: UF, op_i: UI, op_i64: UI, x: Nbr) -> R {
    match x {
        F(x) => match (op_f, op_i) {
            (Some(f), _) => Ok(F(f(x))),
            (None, Some(i)) => Ok(I(i(int63::int_of_float(x)))),
            (None, None) => Err(NbrError::InvalidArgument("cast_un")),
        },
        I64(x) => match (op_i64, op_f) {
            (Some(i), _) => Ok(I64(i(x))),
            (None, Some(f)) => Ok(F(f(f_of_i(x)))),
            (None, None) => Err(NbrError::InvalidArgument("cast_un_op")),
        },
        I(x) => match (op_i, op_f) {
            (Some(i), _) => Ok(I(i(x))),
            (None, Some(f)) => Ok(F(f(f_of_i(x)))),
            (None, None) => Err(NbrError::InvalidArgument("cast_un_op")),
        },
    }
}

fn ok_i(f: fn(i64, i64) -> i64) -> impl Fn(i64, i64) -> Result<i64, NbrError> {
    move |a, b| Ok(f(a, b))
}

/// `Tools.pow`: square-and-multiply with 63-bit wrapping (`assert (0 <= j)`).
fn tools_pow(i: i64, j: i64) -> Result<i64, NbrError> {
    if j < 0 {
        return Err(NbrError::Failure("Assert_failure tools.ml"));
    }
    let (mut i, mut k, mut accu) = (i, j, 1i64);
    while k != 0 {
        if k & 1 != 0 {
            accu = int63::mul(i, accu);
        }
        i = int63::mul(i, i);
        k /= 2;
    }
    Ok(accu)
}

/// `Tools.pow64` with the UB-2 fix (see module docs): `aux base k accu`
/// squares the base and multiplies it into the accumulator for each set
/// bit, scanning the exponent from the low end; 64-bit wrap-around.
fn tools_pow64(x: i64, n: i64) -> Result<i64, NbrError> {
    if n < 0 {
        return Err(NbrError::Failure("Assert_failure tools.ml"));
    }
    let (mut base, mut k, mut accu) = (x, n, 1i64);
    while k != 0 {
        if k & 1 != 0 {
            accu = base.wrapping_mul(accu);
        }
        base = base.wrapping_mul(base);
        k /= 2;
    }
    Ok(accu)
}

#[allow(clippy::should_implement_trait)] // OCaml names; these return Result
impl Nbr {
    pub const ZERO: Nbr = I(0);
    pub const ONE: Nbr = I(1);

    pub fn compare(self, other: Nbr) -> Ordering {
        match (self, other) {
            (F(x), F(y)) => int63::compare_float(x, y),
            (I(x), I(y)) | (I(x), I64(y)) | (I64(x), I64(y)) | (I64(x), I(y)) => x.cmp(&y),
            (F(x), I(y)) | (F(x), I64(y)) => int63::compare_float(x, f_of_i(y)),
            (I(x), F(y)) | (I64(x), F(y)) => int63::compare_float(f_of_i(x), y),
        }
    }

    pub fn is_greater(self, o: Nbr) -> bool {
        self.compare(o) == Ordering::Greater
    }
    pub fn is_smaller(self, o: Nbr) -> bool {
        self.compare(o) == Ordering::Less
    }
    pub fn is_equal(self, o: Nbr) -> bool {
        self.compare(o) == Ordering::Equal
    }

    pub fn add(self, o: Nbr) -> R {
        cast_bin_op(&|a, b| a + b, Some(&ok_i(int63::add)), Some(&ok_i(i64::wrapping_add)), self, o)
    }
    pub fn sub(self, o: Nbr) -> R {
        cast_bin_op(&|a, b| a - b, Some(&ok_i(int63::sub)), Some(&ok_i(i64::wrapping_sub)), self, o)
    }
    pub fn mult(self, o: Nbr) -> R {
        cast_bin_op(&|a, b| a * b, Some(&ok_i(int63::mul)), Some(&ok_i(i64::wrapping_mul)), self, o)
    }
    pub fn min(self, o: Nbr) -> R {
        cast_bin_op(&int63::min_float, Some(&ok_i(std::cmp::min)), Some(&ok_i(std::cmp::min)), self, o)
    }
    pub fn max(self, o: Nbr) -> R {
        cast_bin_op(&int63::max_float, Some(&ok_i(std::cmp::max)), Some(&ok_i(std::cmp::max)), self, o)
    }
    pub fn rem(self, o: Nbr) -> R {
        cast_bin_op(
            &|a, b| a % b, // C fmod
            Some(&|a, b| Ok(int63::rem(a, b)?)),
            Some(&|a, b| Ok(int63::rem64(a, b)?)),
            self,
            o,
        )
    }
    pub fn internal_div(self, o: Nbr) -> R {
        cast_bin_op(&|a, b| a / b, Some(&|a, b| Ok(int63::div(a, b)?)), Some(&|a, b| Ok(int63::div64(a, b)?)), self, o)
    }

    pub fn succ(self) -> R {
        cast_un_op(Some(&|x| 1.0 + x), Some(&|x| int63::add(x, 1)), Some(&|x| x.wrapping_add(1)), self)
    }
    pub fn pred(self) -> R {
        cast_un_op(Some(&|x| x - 1.0), Some(&|x| int63::sub(x, 1)), Some(&|x| x.wrapping_sub(1)), self)
    }
    pub fn neg(self) -> R {
        cast_un_op(Some(&|x: f64| -x), Some(&int63::neg), Some(&i64::wrapping_neg), self)
    }

    pub fn to_float(self) -> Option<f64> {
        match self {
            I(x) | I64(x) => Some(f_of_i(x)),
            F(x) => x.is_finite().then_some(x),
        }
    }

    pub fn to_int(self) -> i64 {
        match self {
            F(x) => int63::int_of_float(x),
            I(x) => x,
            I64(x) => int63::of_int64(x),
        }
    }

    pub fn is_zero(self) -> bool {
        match self {
            I(x) | I64(x) => x == 0,
            F(x) => x == 0.0,
        }
    }

    pub fn is_strictly_positive(self) -> bool {
        match self {
            F(x) => x > 0.0,
            I(x) | I64(x) => x > 0,
        }
    }

    fn pos_pow(self, n: Nbr) -> R {
        cast_bin_op(&f64::powf, Some(&tools_pow), Some(&tools_pow64), self, n)
    }

    pub fn pow(self, n: Nbr) -> R {
        if n.is_zero() || n.is_strictly_positive() {
            self.pos_pow(n)
        } else {
            match self.to_float() {
                Some(x) => F(1.0 / x).pos_pow(n.neg()?),
                None => Ok(F(ocaml_compat::NAN)),
            }
        }
    }

    /// `Nbr.print` / `Nbr.to_string`.
    pub fn to_ocaml_string(self) -> String {
        match self {
            F(x) => printf::string_of_float(x),
            I(x) | I64(x) => x.to_string(),
        }
    }

    /// `Nbr.pretty_print` (`%g` for floats).
    pub fn pretty(self) -> String {
        match self {
            F(x) => printf::format_g(x, 6, false),
            I(x) | I64(x) => x.to_string(),
        }
    }

    /// `Nbr.print_option`: non-finite floats print nothing.
    pub fn print_option(self) -> String {
        match self {
            F(x) if !x.is_finite() => String::new(),
            n => n.to_ocaml_string(),
        }
    }

    /// `Nbr.of_string`: `I (int_of_string s)`, else `F (float_of_string s)`.
    pub fn of_string(s: &str) -> R {
        match parse::int_of_string(s) {
            Ok(i) => Ok(I(i)),
            Err(_) => parse::float_of_string(s).map(F).map_err(|e| NbrError::Failure(e.0)),
        }
    }

    /// `Yojson.Basic.to_string (Nbr.to_yojson n)`.
    pub fn to_json_string(self) -> String {
        match self {
            I(x) => x.to_string(),
            I64(x) => format!("\"{x}\""),
            F(x) if x.is_finite() => printf::yojson_float(x),
            F(x) => format!("\"{}\"", printf::string_of_float(x)),
        }
    }

    pub fn of_bin_alg_op(op: BinAlgOp, x: Nbr, y: Nbr) -> R {
        match op {
            BinAlgOp::Mult => x.mult(y),
            BinAlgOp::Sum => x.add(y),
            BinAlgOp::Div => {
                if !y.is_zero() && x.rem(y)?.is_zero() {
                    x.internal_div(y)
                } else {
                    cast_bin_op(&|a, b| a / b, None, None, x, y)
                }
            }
            BinAlgOp::Minus => x.sub(y),
            BinAlgOp::Modulo => x.rem(y),
            BinAlgOp::Min => x.min(y),
            BinAlgOp::Max => x.max(y),
            BinAlgOp::Pow => x.pow(y),
        }
    }

    pub fn of_un_alg_op(op: UnAlgOp, x: Nbr) -> R {
        match op {
            UnAlgOp::Log => cast_un_op(Some(&f64::ln), None, None, x),
            UnAlgOp::Sqrt => cast_un_op(Some(&f64::sqrt), None, None, x),
            UnAlgOp::Exp => cast_un_op(Some(&f64::exp), None, None, x),
            UnAlgOp::Sinus => cast_un_op(Some(&f64::sin), None, None, x),
            UnAlgOp::Cosinus => cast_un_op(Some(&f64::cos), None, None, x),
            UnAlgOp::Tan => cast_un_op(Some(&f64::tan), None, None, x),
            UnAlgOp::Int => cast_un_op(None, Some(&|n| n), Some(&|n| n), x),
            UnAlgOp::UMinus => x.neg(),
        }
    }

    pub fn of_compare_op(op: CompareOp, x: Nbr, y: Nbr) -> bool {
        match op {
            CompareOp::Greater => x.is_greater(y),
            CompareOp::Smaller => x.is_smaller(y),
            CompareOp::Equal => x.is_equal(y),
            CompareOp::Diff => !x.is_equal(y),
        }
    }
}

/// OCaml structural equality `=` on `Nbr.t` (same constructor, then `=` on
/// the payload: `F nan <> F nan`, `I 1 <> F 1.`).
impl PartialEq for Nbr {
    fn eq(&self, other: &Nbr) -> bool {
        match (self, other) {
            (F(a), F(b)) => a == b,
            (I(a), I(b)) | (I64(a), I64(b)) => a == b,
            _ => false,
        }
    }
}

/// `Int64.of_string` (runtime `parse_intnat` with 64 bits): decimal must fit
/// in `[Int64.min_int, Int64.max_int]`, `0x/0o/0b/0u` accept up to 2^64-1.
fn int64_of_string(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut neg = false;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut base = 10u32;
    let mut signed = true;
    if i + 1 < b.len() && b[i] == b'0' {
        match b[i + 1] {
            b'x' | b'X' => { base = 16; signed = false; i += 2 }
            b'o' | b'O' => { base = 8; signed = false; i += 2 }
            b'b' | b'B' => { base = 2; signed = false; i += 2 }
            b'u' | b'U' => { signed = false; i += 2 }
            _ => {}
        }
    }
    let digit = |c: u8| (c as char).to_digit(base);
    if i >= b.len() || digit(b[i]).is_none() {
        return None;
    }
    let mut res: u64 = 0;
    while i < b.len() {
        let c = b[i];
        i += 1;
        if c == b'_' {
            continue;
        }
        let d = digit(c)? as u64;
        res = res.checked_mul(base as u64)?.checked_add(d)?;
    }
    if signed {
        let bound = 1u64 << 63;
        if (neg && res > bound) || (!neg && res >= bound) {
            return None;
        }
    }
    let v = res as i64;
    Some(if neg { v.wrapping_neg() } else { v })
}

impl Nbr {
    /// `Nbr.to_yojson`.
    pub fn to_yojson(self) -> crate::json::Json {
        use crate::json::Json;
        match self {
            I(x) => Json::Int(x),
            I64(x) => Json::String(x.to_string()),
            F(x) if x.is_finite() => Json::Float(x),
            F(x) => Json::String(printf::string_of_float(x)),
        }
    }

    /// `Nbr.of_yojson`.
    pub fn of_yojson(j: &crate::json::Json) -> Result<Nbr, String> {
        use crate::json::Json;
        match j {
            Json::Int(x) => Ok(I(*x)),
            Json::Float(x) => Ok(F(*x)),
            Json::String(n) => match int64_of_string(n) {
                Some(x) => Ok(I64(x)),
                None => parse::float_of_string(n)
                    .map(F)
                    .map_err(|_| crate::json_read::type_error("Not an Nbr", j)),
            },
            x => Err(crate::json_read::type_error("Not an Nbr", x)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UB-2: `I64` powers are right for every exponent (upstream gave
    /// `x^(bit-reverse of n)`, e.g. `3^2 = 3`), with `Int64` wrap-around.
    #[test]
    fn ub2_pow64_exponents() {
        assert!(matches!(I64(3).pow(I64(2)), Ok(I64(9))));
        assert!(matches!(I(3).pow(I(2)), Ok(I(9))));
        for x in [0i64, 1, -1, 2, 3, -3, 7, 10, 1 << 31, i64::MAX, i64::MIN] {
            let mut expect = 1i64;
            for n in 0..=64i64 {
                assert_eq!(tools_pow64(x, n), Ok(expect), "{x}^{n}");
                expect = expect.wrapping_mul(x);
            }
        }
        assert!(matches!(I64(2).pow(I64(6)), Ok(I64(64))));
        assert!(matches!(I(2).pow(I64(10)), Ok(I64(1024))));
        assert!(tools_pow64(2, -1).is_err());
    }

    #[test]
    fn div_is_exact_or_float() {
        assert!(matches!(Nbr::of_bin_alg_op(BinAlgOp::Div, I(8), I(2)), Ok(I(4))));
        assert!(matches!(Nbr::of_bin_alg_op(BinAlgOp::Div, I(7), I(2)), Ok(F(x)) if x == 3.5));
        assert!(matches!(Nbr::of_bin_alg_op(BinAlgOp::Div, I(7), I(0)), Ok(F(x)) if x == f64::INFINITY));
        assert_eq!(I(1).rem(I(0)).err(), Some(NbrError::DivisionByZero));
    }

    #[test]
    fn yojson() {
        for n in [I(3), I64(-9), I64(i64::MIN), F(1.5), F(f64::INFINITY), F(f64::NEG_INFINITY)] {
            let j = n.to_yojson();
            assert_eq!(j.to_compact_string(), n.to_json_string());
            assert_eq!(Nbr::of_yojson(&j).unwrap(), n);
        }
        assert!(matches!(Nbr::of_yojson(&F(f64::NAN).to_yojson()), Ok(F(x)) if x.is_nan()));
        assert!(Nbr::of_yojson(&crate::json::Json::str("abc")).is_err());
        assert_eq!(Nbr::of_yojson(&crate::json::Json::str("0xFFFFFFFFFFFFFFFF")).unwrap(), I64(-1));
    }
}
