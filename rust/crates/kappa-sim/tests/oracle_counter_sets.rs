//! Phase 4a gate: `Counter` op sequences vs the oracle's `counter` command,
//! and the new `SetMap.Set` operations (union, disjoint_union, partition,
//! filter, split, random + tree shape) vs `intset2`. UB-18 (OCaml's
//! `disjoint_union` ignores the split bool) is fixed in Rust: on
//! intersecting sets the result must be `None` (checked here, not sent to the
//! unpatched oracle, which may answer `Some`); on disjoint sets the fix
//! changes nothing and the result and shape are compared with OCaml.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use kappa_ds::set::Set;
use ocaml_compat::lockstep::rng_fingerprint;
use ocaml_compat::random::State;
use oracle_client::{fbits, skip_requested, Oracle};
use serde_json::{json, Value};

fn rand_counter_cfg(g: &mut SplitMix) -> Value {
    json!({
        "init_t": if g.chance(50) { Value::Null } else { fbits(g.float() * 10.) },
        "init_e": if g.chance(50) { Value::Null } else { json!(g.below(10)) },
        "max_time": if g.chance(40) { Value::Null } else { fbits(g.float() * 30.) },
        "max_event": if g.chance(40) { Value::Null } else { json!(g.below(60)) },
        "plot_period": if g.chance(50) { json!(["DE", g.below(4)]) } else { json!(["DT", fbits(g.float() * 3.)]) },
        "nb_rules": 1 + g.below(5),
    })
}

#[test]
fn counter_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap();
    let mut g = SplitMix(0x4c);
    let (n, mut nops) = (2000, 0);
    for k in 0..n {
        let cfg = rand_counter_cfg(&mut g);
        let mut c = counter_of(&cfg);
        let nr = cfg["nb_rules"].as_u64().unwrap() as usize;
        let mut ops = Vec::new();
        for _ in 0..10 + g.below(50) {
            let r = g.below(nr + 1); // sometimes out of bounds
            let op = match g.below(16) {
                0..=2 => json!(["advance", fbits(if g.chance(5) { 0. } else { g.float() * 2. })]),
                3 | 4 => json!(["constructive", r]),
                5 => json!(["clash", r]),
                6 => json!(["no_unary", r]),
                7 => json!(["no_binary", r]),
                8 => json!(["correction", if g.chance(30) { Value::Null } else { j_nbr(kappa_ds::nbr::Nbr::F(g.float() * 3.)) }]),
                9 => json!(["blocked"]),
                10 => json!(["fill", fbits(g.float() * 4.)]),
                11 => json!(["next_story"]),
                12 => json!(["consecutive", r]),
                13 => {
                    if g.chance(50) {
                        json!(["set_max_time", if g.chance(30) { Value::Null } else { fbits(g.float() * 30.) }])
                    } else {
                        json!(["set_max_events", if g.chance(30) { Value::Null } else { json!(g.below(60)) }])
                    }
                }
                14 => json!([if g.chance(20) { "reinit" } else { "inc_stories" }]),
                _ => json!(["state"]),
            };
            ops.push(op);
        }
        ops.push(json!(["state"]));
        let res: Vec<Value> = ops
            .iter()
            .map(|op| match counter_op(&mut c, op) {
                Ok(v) => json!([v]),
                Err(e) => json!([null, exn(&e)]),
            })
            .collect();
        let ans = o.call(&json!({"cmd": "counter", "counter": cfg, "ops": ops})).unwrap();
        compare(&format!("counter seq {k}"), &ops, &res, &ans);
        nops += ops.len();
    }
    eprintln!("counter: {n} sequences, {nops} ops");
}

fn j_shape(s: &Set<i64>) -> Value {
    Value::Array(s.shape().into_iter().map(|(v, h)| json!([v, h])).collect())
}

#[test]
fn intset_ops_match_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap();
    let mut g = SplitMix(0x4d);
    let (n, mut nops, mut inter_calls) = (3000, 0, 0);
    for k in 0..n {
        let mut rs = State::make(&[k as i64]);
        let mut m: Vec<Set<i64>> = vec![Set::empty(); 4];
        let mut ops = Vec::new();
        let mut res = Vec::new();
        let range = 5 + g.below(60) as i64;
        for _ in 0..20 + g.below(60) {
            let s = g.below(4);
            let (d, a, b) = (g.below(4), g.below(4), g.below(4));
            let x = g.below(range as usize) as i64;
            let (md, r) = (2 + g.below(3) as i64, g.below(2) as i64);
            let (op, v) = match g.below(12) {
                0..=4 => {
                    m[s] = m[s].add(x);
                    (json!(["add", s, x]), Value::Null)
                }
                5 => {
                    m[s] = m[s].remove(&x);
                    (json!(["remove", s, x]), Value::Null)
                }
                6 => {
                    m[d] = Set::union(&m[a], &m[b]);
                    (json!(["union", d, a, b]), Value::Null)
                }
                7 => {
                    let inter = m[a].elements().iter().any(|y| m[b].mem(y));
                    match Set::disjoint_union(&m[a], &m[b]) {
                        None => {
                            assert!(inter, "intset2 seq {k}: disjoint_union None on disjoint sets");
                            // UB-18 fixed: not comparable with the unpatched oracle
                            inter_calls += 1;
                            continue;
                        }
                        Some(x) => {
                            assert!(!inter, "intset2 seq {k}: disjoint_union Some on intersecting sets (UB-18)");
                            assert_eq!(x.elements(), Set::union(&m[a], &m[b]).elements());
                            m[d] = x;
                            (json!(["disjoint_union", d, a, b]), json!(true))
                        }
                    }
                }
                8 => {
                    let (p, q) = m[s].partition(&mut |y| y.rem_euclid(md) == r);
                    m[d] = p;
                    m[a] = q;
                    (json!(["partition", d, a, s, md, r]), Value::Null)
                }
                9 => {
                    m[d] = m[s].filter(&mut |y| y.rem_euclid(md) == r);
                    (json!(["filter", d, s, md, r]), Value::Null)
                }
                10 => {
                    let (p, bb, q) = m[s].split(&x);
                    m[d] = p;
                    m[a] = q;
                    (json!(["split", d, a, s, x]), json!(bb))
                }
                _ => {
                    if g.chance(50) {
                        (json!(["random", s]), m[s].random(&mut rs).map_or(Value::Null, |v| json!(v)))
                    } else {
                        (json!(["shape", s]), j_shape(&m[s]))
                    }
                }
            };
            ops.push(op);
            res.push(v);
        }
        for (s, set) in m.iter().enumerate() {
            ops.push(json!(["shape", s]));
            res.push(j_shape(set));
        }
        let ans = o.call(&json!({"cmd": "intset2", "seed": [k], "ops": ops})).unwrap();
        assert_eq!(json!(res), ans["results"], "intset2 seq {k}: ops {}", json!(ops));
        assert_eq!(json!(rng_fingerprint(&rs)), ans["rng"], "intset2 seq {k} rng");
        nops += ops.len();
    }
    eprintln!("intset2: {n} sequences, {nops} ops, {inter_calls} disjoint_union calls on intersecting sets (None, UB-18 fixed)");
    assert!(inter_calls > 0, "disjoint_union never called on intersecting sets");
}
