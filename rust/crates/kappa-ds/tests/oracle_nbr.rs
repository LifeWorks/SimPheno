//! Layer 2: `Nbr` (D11) vs OCaml: every operation on mixed I/I64/F operands
//! near the interesting edges (0, ±1, 63/64-bit limits, NaN, ±inf, -0.).
//!
//! UB-2 (fixed: `Tools.pow64`, the power of `I64` values): strict against
//! the patched `kappa_oracle` of `$KNOWN_DIFFS_PATCHED_BIN` when its
//! `PATCHES` lists UB-2; with the unpatched oracle the `pow` operations on
//! an `I64` (and no float) operand are skipped and counted.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::nbr::{Nbr, NbrError, F, I, I64};
use kappa_ds::operator::{BinAlgOp, UnAlgOp};
use ocaml_compat::int63::{MAX_INT, MIN_INT};
use oracle_client::{fbits, skip_requested, Oracle};
use serde_json::{json, Value};

struct SplitMix(u64);
impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn enc(n: Nbr) -> Value {
    match n {
        I(i) => json!({"I": i}),
        I64(l) => json!({"L": l.to_string()}),
        F(f) => json!({"F": fbits(f)}),
    }
}

fn res(r: Result<Nbr, NbrError>) -> Value {
    match r {
        Ok(n) => enc(n),
        Err(NbrError::DivisionByZero) => json!({"exn": "Division_by_zero"}),
        Err(e) => json!({"exn": e.to_string()}),
    }
}

fn gen(g: &mut SplitMix) -> Nbr {
    let ints = [0i64, 1, -1, 2, 3, 7, -7, 10, 62, 63, 64, MAX_INT, MIN_INT, MAX_INT - 1, 1 << 31, 1 << 40];
    let floats = [0.0, -0.0, 1.0, -1.0, 0.5, 2.0, 3.0, 1e300, -1e-300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 4.6e18, 9.3e18, -2.5];
    let r = g.next();
    let pick_i = |r: u64| if r & 8 != 0 { ints[(r >> 8) as usize % ints.len()] } else { ((r >> 8) % 41) as i64 - 20 };
    match r % 3 {
        0 => I(pick_i(r)),
        1 => I64(if r & 16 != 0 { [i64::MAX, i64::MIN, -1, 0][(r >> 20) as usize % 4] } else { pick_i(r) }),
        _ => F(if r & 8 != 0 { floats[(r >> 8) as usize % floats.len()] } else { ((r >> 8) % 4001) as f64 / 100.0 - 20.0 }),
    }
}

const BIN: [&str; 9] = ["add", "sub", "mult", "min", "max", "rem", "internal_div", "div", "pow"];
const UN: [&str; 10] = ["succ", "pred", "neg", "log", "sqrt", "exp", "sin", "cos", "tan", "int"];

fn bin(o: &str, a: Nbr, b: Nbr) -> Result<Nbr, NbrError> {
    match o {
        "add" => a.add(b),
        "sub" => a.sub(b),
        "mult" => a.mult(b),
        "min" => a.min(b),
        "max" => a.max(b),
        "rem" => a.rem(b),
        "internal_div" => a.internal_div(b),
        "div" => Nbr::of_bin_alg_op(BinAlgOp::Div, a, b),
        "pow" => Nbr::of_bin_alg_op(BinAlgOp::Pow, a, b),
        _ => unreachable!(),
    }
}

fn un(o: &str, a: Nbr) -> Result<Nbr, NbrError> {
    match o {
        "succ" => a.succ(),
        "pred" => a.pred(),
        "neg" => a.neg(),
        "log" => Nbr::of_un_alg_op(UnAlgOp::Log, a),
        "sqrt" => Nbr::of_un_alg_op(UnAlgOp::Sqrt, a),
        "exp" => Nbr::of_un_alg_op(UnAlgOp::Exp, a),
        "sin" => Nbr::of_un_alg_op(UnAlgOp::Sinus, a),
        "cos" => Nbr::of_un_alg_op(UnAlgOp::Cosinus, a),
        "tan" => Nbr::of_un_alg_op(UnAlgOp::Tan, a),
        "int" => Nbr::of_un_alg_op(UnAlgOp::Int, a),
        _ => unreachable!(),
    }
}

#[test]
fn nbr_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let patched = oracle_client::patched_oracle_path("kappa_oracle", "UB-2");
    let ub2 = patched.is_some();
    let mut o = match patched {
        Some(p) => Oracle::spawn_path(p),
        None => Oracle::spawn(),
    }
    .unwrap_or_else(|e| panic!("{e}"));
    let mut skipped = 0;
    let mut g = SplitMix(0x9B2);
    for _round in 0..40 {
        let mut ops = Vec::new();
        let mut local: Vec<Box<dyn Fn() -> Value>> = Vec::new();
        let mut skip = Vec::new();
        for _ in 0..2000 {
            let (a, b) = (gen(&mut g), gen(&mut g));
            let k = g.next() % 30;
            if k < 12 {
                let op = BIN[(g.next() % BIN.len() as u64) as usize];
                ops.push(json!([op, enc(a), enc(b)]));
                local.push(Box::new(move || res(bin(op, a, b))));
                // UB-2: the unpatched OCaml computes I64 powers wrongly
                let is = |n: Nbr| matches!(n, I(_) | I64(_));
                skip.push(!ub2 && op == "pow" && is(a) && is(b) && (matches!(a, I64(_)) || matches!(b, I64(_))));
            } else if k < 22 {
                let op = UN[(g.next() % UN.len() as u64) as usize];
                ops.push(json!([op, enc(a)]));
                local.push(Box::new(move || res(un(op, a))));
                skip.push(false);
            } else {
                let (op, f): (&str, Box<dyn Fn() -> Value>) = match k {
                    22 => ("compare", Box::new(move || json!(a.compare(b) as i8))),
                    23 => ("to_float", Box::new(move || a.to_float().map_or(Value::Null, fbits))),
                    24 => ("to_int", Box::new(move || json!(a.to_int()))),
                    25 => ("is_zero", Box::new(move || json!(a.is_zero()))),
                    26 => ("print", Box::new(move || json!(a.to_ocaml_string()))),
                    27 => ("pretty_print", Box::new(move || json!(a.pretty()))),
                    28 => ("print_option", Box::new(move || json!(a.print_option()))),
                    _ => ("to_yojson", Box::new(move || json!(a.to_json_string()))),
                };
                ops.push(if op == "compare" { json!([op, enc(a), enc(b)]) } else { json!([op, enc(a)]) });
                local.push(f);
                skip.push(false);
            }
        }
        let exp = o.call(&json!({"cmd":"nbr","ops":ops})).unwrap_or_else(|e| panic!("{e}"));
        for (i, f) in local.iter().enumerate() {
            if skip[i] {
                skipped += 1;
                continue;
            }
            assert_eq!(f(), exp["results"][i], "{}", ops[i]);
        }
    }
    eprintln!("nbr_matches_ocaml: patched oracle with UB-2: {ub2}; {skipped} I64 pow ops skipped (KNOWN(UB-2), unpatched oracle)");
}

#[test]
fn of_string_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let inputs = [
        "0", "42", "-42", "+7", "1_000", "_1", "1__0", "0x1F", "0X7FFFFFFFFFFFFFFF", "0x8000000000000000", "-0x1",
        "0o17", "0b101", "0u42", "4611686018427387903", "4611686018427387904", "-4611686018427387904",
        "-4611686018427387905", "9223372036854775807", "1.5", "-1.5e3", "1e", "1.", ".5", "1_000.25", "inf",
        "-infinity", "nan", "NaN", "-nan", "0x1.8p3", "-0X1P-1074", "0x1p", "0x.8", "0x1.fffffffffffffffffp0", " 0x10", "0x1p99999999999", "  3.5", "3.5 ", "", "-", "abc", "1e400", "1e-400", "0.1", "12345678901234567890",
    ];
    let ops: Vec<Value> = inputs.iter().map(|s| json!(["of_string", s])).collect();
    let exp = o.call(&json!({"cmd":"nbr","ops":ops})).unwrap_or_else(|e| panic!("{e}"));
    for (i, s) in inputs.iter().enumerate() {
        let got = match Nbr::of_string(s) {
            Ok(n) => enc(n),
            Err(NbrError::Failure(m)) => json!({"exn": format!("Failure(\"{m}\")")}),
            Err(e) => json!({"exn": e.to_string()}),
        };
        assert_eq!(got, exp["results"][i], "input {s:?}");
    }
}
