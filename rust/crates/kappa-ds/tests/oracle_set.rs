//! Layer 2: `kappa_ds::set::Set<i64>` vs OCaml `Mods.IntSet`, including the
//! shape-dependent `random`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::set::Set;
use ocaml_compat::lockstep::rng_fingerprint;
use ocaml_compat::random::State;
use oracle_client::{skip_requested, Oracle};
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

#[test]
fn intset_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x5E7);
    for case in 0..200u64 {
        let range = [4u64, 16, 100, 1000, 100_000][(case % 5) as usize];
        // phases biased to grow then shrink, so shapes after removals are exercised
        let ops: Vec<Value> = (0..3000)
            .map(|i| {
                let grow = (i / 500) % 2 == 0;
                let r = g.next() % 10;
                let x = (g.next() % range) as i64;
                match r {
                    0..=4 if grow => json!(["add", x]),
                    0..=4 => json!(["remove", x]),
                    5 => json!(["add", x]),
                    6 => json!(["remove", x]),
                    7 | 8 => json!(["random"]),
                    _ => if i % 97 == 0 { json!(["elements"]) } else { json!(["size"]) },
                }
            })
            .collect();
        let seed = [case as i64];
        let exp = o
            .call(&json!({"cmd":"intset","seed":seed,"ops":ops}))
            .unwrap_or_else(|e| panic!("{e}"));
        let mut rs = State::make(&seed);
        let mut s: Set<i64> = Set::empty();
        let exp_res = exp["results"].as_array().unwrap();
        for (i, op) in ops.iter().enumerate() {
            let a = op.as_array().unwrap();
            let got = match a[0].as_str().unwrap() {
                "add" => { s = s.add(a[1].as_i64().unwrap()); Value::Null }
                "remove" => { s = s.remove(&a[1].as_i64().unwrap()); Value::Null }
                "random" => s.random(&mut rs).map_or(Value::Null, |x| json!(x)),
                "size" => json!(s.size()),
                "elements" => json!(s.elements()),
                _ => unreachable!(),
            };
            assert_eq!(got, exp_res[i], "case {case}, op #{i} {op}");
        }
        assert_eq!(rng_fingerprint(&rs), exp["rng"].as_str().unwrap(), "case {case}");
    }
}
