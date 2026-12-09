//! OCaml 4.14 `int_of_string` / `float_of_string` (runtime `parse_intnat`
//! and `caml_float_of_string`). Used by Kappa for `-var` CLI values.

use crate::int63;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure(pub &'static str);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Failure(\"{}\")", self.0)
    }
}

impl std::error::Error for Failure {}

/// `int_of_string`: optional `-`/`+`, optional `0x 0o 0b 0u` prefix (any
/// case), digits with `_` allowed after the first digit. Decimal must fit
/// in [min_int, max_int]; other bases accept up to 2^63-1 and wrap.
pub fn int_of_string(s: &str) -> Result<i64, Failure> {
    const ERR: Failure = Failure("int_of_string");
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
        return Err(ERR);
    }
    // threshold: values must stay <= 2^63 - 1 (unsigned bases) during accumulation
    let mut res: u64 = 0;
    let limit: u64 = (1u64 << 63) - 1;
    while i < b.len() {
        let c = b[i];
        i += 1;
        if c == b'_' {
            continue;
        }
        let d = digit(c).ok_or(ERR)? as u64;
        res = res.checked_mul(base as u64).and_then(|r| r.checked_add(d)).ok_or(ERR)?;
        if res > limit + 1 {
            return Err(ERR);
        }
    }
    if signed {
        // decimal: |res| <= 2^62 if negative, < 2^62 if positive
        let bound = 1u64 << 62;
        if (neg && res > bound) || (!neg && res >= bound) {
            return Err(ERR);
        }
    } else if res > limit {
        return Err(ERR);
    }
    let v = res as i64;
    Ok(int63::wrap(if neg { v.wrapping_neg() } else { v }))
}

/// musl/glibc `scalbn`/`ldexp`: `y * 2^n` with a single rounding.
pub fn ldexp(mut y: f64, mut n: i32) -> f64 {
    let p = |e: i32| f64::from_bits(((0x3ff + e) as u64) << 52);
    if n > 1023 {
        y *= p(1023);
        n -= 1023;
        if n > 1023 {
            y *= p(1023);
            n -= 1023;
            if n > 1023 {
                n = 1023;
            }
        }
    } else if n < -1022 {
        // keep the final n < -53 to avoid double rounding in the subnormal range
        y *= p(-1022) * p(53);
        n += 1022 - 53;
        if n < -1022 {
            y *= p(-1022) * p(53);
            n += 1022 - 53;
            if n < -1022 {
                n = -1022;
            }
        }
    }
    y * p(n)
}

/// OCaml runtime `caml_float_of_hex` (after `0x`): at most 60 mantissa bits,
/// later digits folded into a sticky (round-to-odd) bit, then `ldexp`.
fn float_of_hex(s: &[u8]) -> Option<f64> {
    let mut m: i64 = 0;
    let (mut n_bits, mut m_bits, mut x_bits) = (0i32, 0i32, 0i32);
    let mut dec_point: i32 = -1;
    let mut exp: i32 = 0;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        i += 1;
        match c {
            b'.' => {
                if dec_point >= 0 {
                    return None;
                }
                dec_point = n_bits;
            }
            b'p' | b'P' => {
                // strtol: optional leading whitespace and sign, decimal digits, to the end
                let rest = std::str::from_utf8(&s[i..]).ok()?;
                let t = rest.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
                let (neg, digits) = match t.as_bytes().first() {
                    Some(b'-') => (true, &t[1..]),
                    Some(b'+') => (false, &t[1..]),
                    _ => (false, t),
                };
                if digits.is_empty() || !digits.bytes().all(|d| d.is_ascii_digit()) {
                    return None;
                }
                // saturating like strtol + the INT_MIN/INT_MAX tests
                let mut e: i64 = 0;
                for d in digits.bytes() {
                    e = (e * 10 + i64::from(d - b'0')).min(i64::from(i32::MAX) + 1);
                }
                let e = if neg { -e } else { e };
                if e <= i64::from(i32::MIN) {
                    return Some(0.0);
                } else if e >= i64::from(i32::MAX) {
                    return Some(if m == 0 { 0.0 } else { f64::INFINITY });
                }
                exp = e as i32;
                break;
            }
            _ => {
                let d = (c as char).to_digit(16)? as i64;
                n_bits += 4;
                if d == 0 && m == 0 {
                    continue;
                }
                if m_bits < 60 {
                    m = (m << 4) + d;
                    m_bits += 4;
                } else {
                    if d != 0 {
                        m |= 1;
                    }
                    x_bits += 4;
                }
            }
        }
    }
    if n_bits == 0 {
        return None;
    }
    let f = m as f64;
    let mut adj = x_bits;
    if dec_point >= 0 {
        adj += dec_point - n_bits;
    }
    let exp = exp.saturating_add(adj);
    Some(if exp != 0 { ldexp(f, exp) } else { f })
}

/// `float_of_string`: `_` removed; `[+-]0x...` goes through the OCaml hex
/// parser; everything else is a full-string `strtod` (leading C whitespace
/// allowed). `nan(...)` payload syntax is not supported (error).
pub fn float_of_string(s: &str) -> Result<f64, Failure> {
    const ERR: Failure = Failure("float_of_string");
    let t: String = s.chars().filter(|c| *c != '_').collect();
    let b = t.as_bytes();
    let (neg, body) = match b.first() {
        Some(b'-') => (true, &b[1..]),
        Some(b'+') => (false, &b[1..]),
        _ => (false, b),
    };
    if body.len() >= 2 && body[0] == b'0' && (body[1] == b'x' || body[1] == b'X') {
        let d = float_of_hex(&body[2..]).ok_or(ERR)?;
        return Ok(if neg { -d } else { d });
    }
    let t = t.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let tb = t.trim_start_matches(['+', '-']);
    if tb.starts_with("0x") || tb.starts_with("0X") {
        // glibc strtod hex after leading whitespace: same digits, single rounding
        let d = float_of_hex(&tb.as_bytes()[2..]).ok_or(ERR)?;
        return Ok(if t.starts_with('-') { -d } else { d });
    }
    let lower = tb.to_ascii_lowercase();
    if lower.starts_with("nan") && lower != "nan" {
        return Err(ERR);
    }
    t.parse::<f64>().map_err(|_| ERR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ints() {
        assert_eq!(int_of_string("42"), Ok(42));
        assert_eq!(int_of_string("-1_000"), Ok(-1000));
        assert_eq!(int_of_string("0x7FFFFFFFFFFFFFFF"), Ok(-1));
        assert_eq!(int_of_string("4611686018427387903"), Ok(int63::MAX_INT));
        assert_eq!(int_of_string("-4611686018427387904"), Ok(int63::MIN_INT));
        assert!(int_of_string("4611686018427387904").is_err());
        assert!(int_of_string("_1").is_err());
        assert!(int_of_string("").is_err());
        assert!(int_of_string("1.5").is_err());
    }

    #[test]
    fn floats() {
        assert_eq!(float_of_string("1.5"), Ok(1.5));
        assert_eq!(float_of_string("1_000.5"), Ok(1000.5));
        assert_eq!(float_of_string("  2e3"), Ok(2000.0));
        assert!(float_of_string("2e3 ").is_err());
        assert!(float_of_string("abc").is_err());
        assert_eq!(float_of_string("0x8000000000000000"), Ok(9223372036854775808.0));
        assert_eq!(float_of_string("-0x1.8p1"), Ok(-3.0));
        assert_eq!(float_of_string("0x1p-1074"), Ok(5e-324));
        assert!(float_of_string("0x").is_err());
    }
}
