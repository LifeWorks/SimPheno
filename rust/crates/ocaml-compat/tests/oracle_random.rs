//! Layer 2: differential tests of `random::State` against OCaml 4.14 `Random.State`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ocaml_compat::lockstep::rng_fingerprint;
use ocaml_compat::random::State;
use oracle_client::{fbits, skip_requested, Oracle};
use serde_json::{json, Value};

fn oracle() -> Option<Oracle> {
    if skip_requested() {
        eprintln!("KAPPA_SKIP_ORACLE=1: skipping oracle test");
        return None;
    }
    Some(Oracle::spawn().unwrap_or_else(|e| panic!("{e}")))
}

/// Tiny deterministic generator for test inputs (independent of the code under test).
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

fn run_rust(seed: &[i64], ops: &[Value]) -> (Vec<Value>, String) {
    let mut s = State::make(seed);
    let res = ops
        .iter()
        .map(|op| {
            let a = op.as_array().unwrap();
            match a[0].as_str().unwrap() {
                "bits" => json!(s.bits()),
                "int" => json!(s.int(a[1].as_i64().unwrap()).unwrap()),
                "full_int" => json!(s.full_int(a[1].as_i64().unwrap()).unwrap()),
                "int64" => {
                    let b: i64 = a[1].as_str().unwrap().parse().unwrap();
                    json!(s.int64(b).unwrap().to_string())
                }
                "float" => {
                    let b = f64::from_bits(
                        u64::from_str_radix(a[1].as_str().unwrap(), 16).unwrap(),
                    );
                    fbits(s.float(b))
                }
                "bool" => json!(s.bool()),
                other => panic!("unknown op {other}"),
            }
        })
        .collect();
    (res, rng_fingerprint(&s))
}

fn gen_ops(g: &mut SplitMix, n: usize) -> Vec<Value> {
    (0..n)
        .map(|_| match g.next() % 6 {
            0 => json!(["bits"]),
            1 => json!(["int", 1 + (g.next() % 0x3FFF_FFFF) as i64]),
            2 => json!(["int", 1 + (g.next() % 100) as i64]),
            3 => json!(["full_int", 1 + (g.next() % ((1u64 << 62) - 1)) as i64]),
            4 => json!(["int64", (1 + ((g.next() >> 1) as i64 % (i64::MAX - 1))).to_string()]),
            _ => json!(["float", fbits(f64::from_bits(g.next() >> 2) % 1e6)]),
        })
        .collect()
}

#[test]
fn random_matches_ocaml() {
    let Some(mut o) = oracle() else { return };
    let mut g = SplitMix(0xC0FFEE);
    let mut total = 0usize;
    for case in 0..300 {
        // seeds: small, negative, large 63-bit, multi-element arrays, empty
        let seed: Vec<i64> = match case % 5 {
            0 => vec![case as i64],
            1 => vec![-(case as i64) - 1],
            2 => vec![(g.next() >> 2) as i64],
            3 => (0..(g.next() % 70)).map(|_| (g.next() >> 33) as i64).collect(),
            _ => vec![],
        };
        let ops = gen_ops(&mut g, 2000);
        total += ops.len();
        let expected = o
            .call(&json!({"cmd":"random","seed":seed,"ops":ops}))
            .unwrap_or_else(|e| panic!("{}", &e.to_string()[..e.to_string().len().min(500)]));
        let (res, fp) = run_rust(&seed, &ops);
        let exp_res = expected["results"].as_array().unwrap();
        for (i, (r, e)) in res.iter().zip(exp_res).enumerate() {
            assert_eq!(r, e, "seed {seed:?}: op #{i} {} differs", ops[i]);
        }
        assert_eq!(fp, expected["rng"].as_str().unwrap(), "rng fingerprint, seed {seed:?}");
    }
    eprintln!("compared {total} random ops");
}
