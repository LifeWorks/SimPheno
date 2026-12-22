//! Layer 2: `ValMap`, `IntCollection` and `List_util.random` vs OCaml. These
//! are the remaining random-choice structures of the simulator (D4-D6);
//! results, tree shapes (ValMap) and the final RNG state must all match.
//!
//! `ValMap` has UB-1 and UB-9 fixed (every operation changes the tree shape
//! or the weights), so it is compared with the patched oracle
//! `$KNOWN_DIFFS_PATCHED_BIN/kappa_oracle` (dev/oracle/known_diffs/
//! build_patched.sh, with UB-1.patch); without it, the same operations are
//! checked against a reference map (bindings, total, drawn keys).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::int_collection::IntCollection;
use kappa_ds::list_util;
use kappa_ds::val_map::{ValMap, ValMapError};
use ocaml_compat::lockstep::rng_fingerprint;
use ocaml_compat::random::State;
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

struct SplitMix(u64);
impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> i64 {
        (self.next() % n) as i64
    }
}

fn valmap_shape(m: &ValMap) -> Value {
    json!(m.shape().into_iter().map(|(k, h, a)| json!([k, h, a.to_string()])).collect::<Vec<_>>())
}

#[test]
fn valmap_matches_ocaml() {
    if skip_requested() {
        return;
    }
    // the patched oracle (UB-1, UB-9), when there is one
    let patched = std::env::var_os("KNOWN_DIFFS_PATCHED_BIN")
        .map(|p| PathBuf::from(p).join("kappa_oracle"))
        .filter(|p| p.exists() && !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0"));
    let mut o = match &patched {
        Some(p) => Some(Oracle::spawn_path(p.clone()).unwrap_or_else(|e| panic!("{e}"))),
        None => {
            eprintln!("no patched kappa_oracle (KNOWN_DIFFS_PATCHED_BIN): ValMap checked against a reference map only");
            None
        }
    };
    let mut g = SplitMix(0x7A1);
    for case in 0..300u64 {
        let range = [6u64, 40, 300, 10_000][(case % 4) as usize];
        // weights: mostly small; some cases with huge weights near 2^62
        let big = case % 5 == 4;
        let ops: Vec<Value> = (0..2000)
            .map(|i| {
                let grow = (i / 300) % 2 == 0;
                let k = g.below(range);
                match g.below(10) {
                    0..=4 if grow => {
                        let w = if big { (g.next() >> 3) as i64 } else { g.below(20) };
                        json!(["add", k, w])
                    }
                    0..=4 => json!(["remove", k]),
                    5 => json!(["add", k, g.below(20)]),
                    6 => json!(["remove", k]),
                    7 => json!(["random"]),
                    8 => json!(["mem", k]),
                    _ if i % 13 == 0 => json!(["shape"]),
                    _ => json!(["total"]),
                }
            })
            .collect();
        let seed = [case as i64];
        let exp = o.as_mut().map(|o| o.call(&json!({"cmd":"valmap","seed":seed,"ops":ops})).unwrap_or_else(|e| panic!("{e}")));
        let exp_res = exp.as_ref().map(|exp| exp["results"].as_array().unwrap_or_else(|| panic!("oracle: {exp}")).clone());
        let mut rs = State::make(&seed);
        let mut m = ValMap::empty();
        let mut reference: BTreeMap<i64, i64> = BTreeMap::new();
        for (i, op) in ops.iter().enumerate() {
            let a = op.as_array().unwrap();
            let got = match a[0].as_str().unwrap() {
                "add" => {
                    m = m.add(a[1].as_i64().unwrap(), a[2].as_i64().unwrap());
                    reference.insert(a[1].as_i64().unwrap(), a[2].as_i64().unwrap());
                    Value::Null
                }
                "remove" => {
                    m = m.remove(a[1].as_i64().unwrap());
                    reference.remove(&a[1].as_i64().unwrap());
                    Value::Null
                }
                "mem" => json!(m.mem(a[1].as_i64().unwrap())),
                "total" => json!(m.total().to_string()),
                "shape" => valmap_shape(&m),
                "random" => match m.random(&mut rs) {
                    Ok(k) => json!(k),
                    Err(ValMapError::InvalidArgument(s)) => json!(format!("Invalid_argument {s}")),
                    Err(ValMapError::NotFound) => json!("Not_found"),
                },
                _ => unreachable!(),
            };
            match &exp_res {
                Some(exp_res) => assert_eq!(got, exp_res[i], "case {case}, op #{i} {op}"),
                None => {
                    // reference semantics (UB-1 fixed): exact weights
                    assert_eq!(m.bindings(), reference.iter().map(|(k, w)| (*k, *w)).collect::<Vec<_>>(), "case {case}, op #{i}");
                    let total = reference.values().fold(0i64, |a, w| a.wrapping_add(*w));
                    assert_eq!(m.total(), total, "case {case}, op #{i}");
                    if let (false, Some(k)) = (big, got.as_i64()) {
                        assert!(reference.get(&k).is_some_and(|w| *w > 0), "case {case}, op #{i}: drew {k}");
                    }
                }
            }
        }
        if let Some(exp) = &exp {
            assert_eq!(rng_fingerprint(&rs), exp["rng"].as_str().unwrap(), "case {case}");
        }
    }
}

#[test]
fn intcollection_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x1C0);
    for case in 0..200u64 {
        let range = [5u64, 50, 2000][(case % 3) as usize];
        let ops: Vec<Value> = (0..3000)
            .map(|i| {
                let grow = (i / 400) % 2 == 0;
                let x = g.below(range);
                match g.below(10) {
                    0..=4 if grow => json!(["add", x]),
                    0..=4 => json!(["remove", x]),
                    5 => json!(["add", x]),
                    6 => json!(["remove", x]),
                    7 => json!(["random"]),
                    8 => json!(["mem", x]),
                    _ if i % 50 == 0 => json!(["fold"]),
                    _ => json!(["size"]),
                }
            })
            .collect();
        let seed = [case as i64];
        let exp = o.call(&json!({"cmd":"intcollection","seed":seed,"ops":ops})).unwrap_or_else(|e| panic!("{e}"));
        let exp_res = exp["results"].as_array().unwrap_or_else(|| panic!("oracle: {exp}"));
        let mut rs = State::make(&seed);
        let mut c = IntCollection::create(4);
        for (i, op) in ops.iter().enumerate() {
            let a = op.as_array().unwrap();
            let got = match a[0].as_str().unwrap() {
                "add" => { c.add(a[1].as_i64().unwrap()); Value::Null }
                "remove" => { c.remove(a[1].as_i64().unwrap()); Value::Null }
                "mem" => json!(c.mem(a[1].as_i64().unwrap())),
                "size" => json!(c.size()),
                "random" => c.random(&mut rs).unwrap().map_or(Value::Null, |x| json!(x)),
                // oracle reverses the fold accumulator: fold visit order
                "fold" => json!(c.fold(Vec::new(), |x, mut v| { v.push(x); v })),
                _ => unreachable!(),
            };
            assert_eq!(got, exp_res[i], "case {case}, op #{i} {op}");
        }
        assert_eq!(rng_fingerprint(&rs), exp["rng"].as_str().unwrap(), "case {case}");
    }
}

#[test]
fn list_random_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x115);
    for case in 0..100u64 {
        let lists: Vec<Vec<i64>> = (0..500)
            .map(|_| {
                let n = [0u64, 1, 2, 3, 10, 1000][g.below(6) as usize];
                (0..n).map(|_| g.below(1_000_000)).collect()
            })
            .collect();
        let seed = [case as i64, 7];
        let exp = o.call(&json!({"cmd":"list_random","seed":seed,"lists":lists})).unwrap_or_else(|e| panic!("{e}"));
        let mut rs = State::make(&seed);
        for (i, l) in lists.iter().enumerate() {
            let got = match list_util::random(&mut rs, l) {
                Ok(x) => json!(x),
                Err(_) => json!("Invalid_argument Random.int"),
            };
            assert_eq!(got, exp["results"][i], "case {case} list #{i}");
        }
        assert_eq!(rng_fingerprint(&rs), exp["rng"].as_str().unwrap(), "case {case}");
    }
}
