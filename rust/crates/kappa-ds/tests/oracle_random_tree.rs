//! Layer 2: `RandomTree` vs OCaml `Random_tree` (picks, totals, lazy slot layout).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::random_tree::{RandomTree, TreeError};
use ocaml_compat::lockstep::rng_fingerprint;
use ocaml_compat::random::State;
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
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn hexf(v: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

#[test]
fn random_tree_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x7EE);
    let mut compared = 0;
    for case in 0..300u64 {
        // sizes incl. non-powers of two and tiny trees; ids < size so slots never run out
        let size = [1usize, 2, 3, 7, 8, 13, 64, 101, 512][(case % 9) as usize];
        let ops: Vec<Value> = (0..2000)
            .map(|_| {
                let id = (g.next() % size as u64) as i64;
                match g.next() % 20 {
                    0..=8 => {
                        let w = match g.next() % 12 {
                            0 => 0.0,
                            1 if case % 4 == 0 => f64::INFINITY,
                            2 => g.unit() * 1e-300,          // tiny
                            3 => g.unit() * 1e12,            // huge
                            4 => (g.next() % 1000) as f64, // integral
                            _ => g.unit() * 10.0,
                        };
                        json!(["add", id, fbits(w)])
                    }
                    9..=14 => json!(["random"]),
                    15..=16 => json!(["total"]),
                    _ => json!(["find", id]),
                }
            })
            .collect();
        let seed = [case as i64 * 7919];
        let exp = o
            .call(&json!({"cmd":"random_tree","size":size,"seed":seed,"ops":ops}))
            .unwrap_or_else(|e| panic!("{e}"));
        let exp_res = exp["results"].as_array().unwrap();
        let mut rs = State::make(&seed);
        let mut t = RandomTree::create(size);
        for (i, op) in ops.iter().enumerate() {
            let a = op.as_array().unwrap();
            let got = match a[0].as_str().unwrap() {
                "add" => {
                    t.add(a[1].as_i64().unwrap(), hexf(&a[2])).unwrap();
                    Value::Null
                }
                "total" => fbits(t.total()),
                "find" => fbits(t.find(a[1].as_i64().unwrap()).unwrap()),
                "random" => match t.random(&mut rs) {
                    Ok((id, w)) => json!([id, fbits(w)]),
                    Err(TreeError::NotFound) => json!("Not_found"),
                    Err(e) => panic!("{e:?}"),
                },
                _ => unreachable!(),
            };
            assert_eq!(got, exp_res[i], "case {case} (size {size}), op #{i} {op}");
            compared += 1;
        }
        assert_eq!(rng_fingerprint(&rs), exp["rng"].as_str().unwrap(), "case {case}");
    }
    eprintln!("compared {compared} random_tree ops");
}
