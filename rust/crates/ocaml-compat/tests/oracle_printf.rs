//! Layer 2: float formatting (D9) vs OCaml `Printf` / `string_of_float`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use ocaml_compat::printf::{format_e, format_f, format_g, string_of_float};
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

/// Specials, ties (k / 2^n), integers, powers of ten, subnormals, signed
/// NaN, random bit patterns and random "decimal-looking" values.
fn corpus(g: &mut SplitMix, n: usize) -> Vec<f64> {
    let mut v = vec![
        0.0, -0.0, 1.0, -1.0, 0.5, 1.5, 2.5, 0.125, 0.375, 1e21, 1e22, 1e-5, 1e-4, 9.9999995e-5,
        999999.5, 9999995.0, 123456.5, 0.1, 0.2, 0.3, 1.0 / 3.0, 2.0 / 3.0,
        f64::INFINITY, f64::NEG_INFINITY, f64::NAN, -f64::NAN, f64::MAX, f64::MIN_POSITIVE,
        5e-324, -5e-324, f64::from_bits(1), f64::from_bits(0x000F_FFFF_FFFF_FFFF), 1e308,
        (1u64 << 53) as f64, ((1u64 << 53) + 1) as f64 * 2.0, 4611686018427387904.0,
    ];
    for _ in 0..n {
        let r = g.next();
        let x = match r % 5 {
            0 | 1 => f64::from_bits(g.next()),
            2 => (g.next() % 2_000_001) as f64 / [1.0, 2.0, 8.0, 1024.0, 10.0, 100.0, 1000.0][(r >> 8) as usize % 7],
            3 => ((g.next() % 1_000_000) as f64) * 10f64.powi((g.next() % 60) as i32 - 30),
            _ => (g.next() >> 11) as f64 / (1u64 << 53) as f64,
        };
        v.push(if r & (1 << 40) != 0 { -x } else { x });
    }
    v
}

#[test]
fn printf_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0xF0F);
    let xs = corpus(&mut g, 20_000);
    let precs = [0usize, 1, 2, 3, 5, 6, 12, 15, 16, 17, 20];
    for chunk in xs.chunks(500) {
        let mut ops: Vec<Value> = Vec::new();
        for (i, &x) in chunk.iter().enumerate() {
            ops.push(json!(["sof", fbits(x)]));
            let p = precs[i % precs.len()];
            for c in ["e", "E", "f", "g", "G"] {
                // keep %f output sane for huge values
                if c == "f" && x.abs() > 1e60 && p > 3 {
                    continue;
                }
                ops.push(json!([c, p, fbits(x)]));
            }
        }
        let exp = o.call(&json!({"cmd":"printfp","ops":ops})).unwrap_or_else(|e| panic!("{e}"));
        for (k, op) in ops.iter().enumerate() {
            let a = op.as_array().unwrap();
            let got = if a[0] == "sof" {
                string_of_float(f64::from_bits(u64::from_str_radix(a[1].as_str().unwrap(), 16).unwrap()))
            } else {
                let p = a[1].as_u64().unwrap() as usize;
                let x = f64::from_bits(u64::from_str_radix(a[2].as_str().unwrap(), 16).unwrap());
                match a[0].as_str().unwrap() {
                    "e" => format_e(x, p, false),
                    "E" => format_e(x, p, true),
                    "f" => format_f(x, p),
                    "g" => format_g(x, p, false),
                    "G" => format_g(x, p, true),
                    _ => unreachable!(),
                }
            };
            assert_eq!(json!(got), exp["results"][k], "{op}");
        }
    }
}
