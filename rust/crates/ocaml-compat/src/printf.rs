//! C/OCaml-exact float formatting (determinism item D9).
//!
//! OCaml's `Printf` float conversions and `string_of_float` call the C
//! library's `snprintf`. glibc prints the exact binary value rounded
//! half-to-even; Rust's `{:.N}`/`{:.Ne}` formatting is exact with the same
//! tie rule, so only the surrounding syntax (exponent sign/width, `%g`
//! selection and trailing-zero removal, inf/nan spelling) is emulated here.
//! Checked against OCaml in `tests/oracle_printf.rs`.

fn non_finite(x: f64, upper: bool) -> Option<String> {
    let s = if x.is_nan() {
        // glibc prints the sign bit of NaN too
        if x.is_sign_negative() { "-nan" } else { "nan" }
    } else if x.is_infinite() {
        if x < 0.0 { "-inf" } else { "inf" }
    } else {
        return None;
    };
    Some(if upper { s.to_uppercase() } else { s.to_string() })
}

/// Split Rust's `d.ddde-5` into mantissa and exponent and print as C does:
/// at least two exponent digits with an explicit sign.
fn c_exponent(rust: &str, upper: bool) -> String {
    let (mant, exp) = rust.split_once('e').unwrap_or((rust, "0"));
    let e: i32 = exp.parse().unwrap_or(0);
    let sign = if e < 0 { '-' } else { '+' };
    format!("{mant}{}{sign}{:02}", if upper { 'E' } else { 'e' }, e.unsigned_abs())
}

/// `%.{prec}e` (or `%.{prec}E`).
pub fn format_e(x: f64, prec: usize, upper: bool) -> String {
    if let Some(s) = non_finite(x, upper) {
        return s;
    }
    c_exponent(&format!("{x:.prec$e}"), upper)
}

/// `%.{prec}f`.
pub fn format_f(x: f64, prec: usize) -> String {
    if let Some(s) = non_finite(x, false) {
        return s;
    }
    format!("{x:.prec$}")
}

fn strip_trailing_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// `%.{prec}g` (or `%G`), without the `#` flag.
pub fn format_g(x: f64, prec: usize, upper: bool) -> String {
    if let Some(s) = non_finite(x, upper) {
        return s;
    }
    let p = if prec == 0 { 1 } else { prec };
    // exponent X of the value as rounded by %e with precision p-1
    let e_form = format!("{x:.prec$e}", prec = p - 1);
    let x_exp: i64 = e_form.split_once('e').and_then(|(_, e)| e.parse().ok()).unwrap_or(0);
    if x_exp < -4 || x_exp >= p as i64 {
        let (mant, _) = e_form.split_once('e').unwrap_or((&e_form, ""));
        let mant = strip_trailing_zeros(mant);
        let sign = if x_exp < 0 { '-' } else { '+' };
        format!("{mant}{}{sign}{:02}", if upper { 'E' } else { 'e' }, x_exp.unsigned_abs())
    } else {
        let fprec = (p as i64 - 1 - x_exp) as usize;
        strip_trailing_zeros(&format!("{x:.fprec$}")).to_string()
    }
}

/// OCaml 4.14 `string_of_float`: `%.12g`, then a `.` appended when the
/// result looks like an integer (only digits and `-`).
pub fn string_of_float(x: f64) -> String {
    let s = format_g(x, 12, false);
    if s.bytes().all(|c| c.is_ascii_digit() || c == b'-') {
        s + "."
    } else {
        s
    }
}

/// Yojson 2.1 `write_float` (used by `Yojson.Basic.to_string` for `Float):
/// `%.16g` if it round-trips, else `%.17g`; `.0` appended when the result
/// is only digits and `-`; non-finite values as `NaN`/`Infinity`/`-Infinity`.
pub fn yojson_float(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let s1 = format_g(x, 16, false);
    let s = if s1.parse::<f64>().ok() == Some(x) { s1 } else { format_g(x, 17, false) };
    if s.bytes().all(|c| c.is_ascii_digit() || c == b'-') {
        s + ".0"
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        assert_eq!(format_e(1234.5, 6, false), "1.234500e+03");
        assert_eq!(format_e(1e-300, 2, true), "1.00E-300");
        assert_eq!(format_f(2.5, 0), "2");
        assert_eq!(format_g(100000.0, 6, false), "100000");
        assert_eq!(format_g(1000000.0, 6, false), "1e+06");
        assert_eq!(format_g(0.0001, 6, false), "0.0001");
        assert_eq!(format_g(0.00001, 6, false), "1e-05");
        assert_eq!(format_g(0.0, 6, false), "0");
        assert_eq!(format_g(-0.0, 6, false), "-0");
        assert_eq!(string_of_float(1.0), "1.");
        assert_eq!(string_of_float(-0.0), "-0.");
        assert_eq!(string_of_float(0.1), "0.1");
        assert_eq!(string_of_float(1e100), "1e+100");
        assert_eq!(string_of_float(f64::INFINITY), "inf");
        assert_eq!(string_of_float(f64::NAN), "nan");
        assert_eq!(yojson_float(1.0), "1.0");
        assert_eq!(yojson_float(0.1), "0.1");
        assert_eq!(yojson_float(1e300), "1e+300");
    }
}
