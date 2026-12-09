//! Layer 2: `Hashtbl` with int keys (D7) vs OCaml: hash values and the
//! `fold` visit order across resizes and resets.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use ocaml_compat::hashtbl::{hash_int, Hashtbl};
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
fn hashtbl_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x4A5);
    for case in 0..100u64 {
        let range = [10u64, 100, 10_000, 1 << 40][(case % 4) as usize];
        let n0 = [0, 1, 16, 32, 100][(case % 5) as usize];
        let mut ops: Vec<Value> = vec![json!(["create", n0])];
        for i in 0..3000 {
            let k = (g.next() % range) as i64 - if case % 3 == 0 { (range / 2) as i64 } else { 0 };
            ops.push(match g.next() % 20 {
                0..=13 => json!(["replace", k]),
                14 => json!(["hash", k]),
                15 => json!(["length"]),
                16 if i % 300 == 0 => json!(["reset"]),
                _ => json!(["fold"]),
            });
        }
        let exp = o.call(&json!({"cmd":"hashtbl","ops":ops})).unwrap_or_else(|e| panic!("{e}"));
        let mut h: Hashtbl<()> = Hashtbl::create(32);
        for (i, op) in ops.iter().enumerate() {
            let a = op.as_array().unwrap();
            let got = match a[0].as_str().unwrap() {
                "create" => { h = Hashtbl::create(a[1].as_u64().unwrap() as usize); Value::Null }
                "replace" => { h.replace(a[1].as_i64().unwrap(), ()); Value::Null }
                "hash" => json!(hash_int(a[1].as_i64().unwrap())),
                "length" => json!(h.length()),
                "reset" => { h.reset(); Value::Null }
                "fold" => json!(h.iter().map(|(k, _)| k).collect::<Vec<_>>()),
                _ => unreachable!(),
            };
            assert_eq!(got, exp["results"][i], "case {case} op #{i} {op}");
        }
    }
}
