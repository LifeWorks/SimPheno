//! Layer 2: `kappa_ds::map::Map<i64, i64>` vs OCaml `Mods.IntMap`, comparing
//! the tree shape (pre-order key/height) after every operation, so that
//! shape-dependent results (`filter_one`, `root`) are covered too. `union`
//! is compared only where it never takes the branch fixed for UB-8 (first map
//! lower than the second, at any level); elsewhere the fixed semantics are
//! checked without the oracle.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::map::Map;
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
    fn below(&mut self, n: u64) -> i64 {
        (self.next() % n) as i64
    }
}

type M = Map<i64, i64>;

/// OCaml `union m1 m2` (recursively) reaches the branch where `m1` is lower
/// than `m2`, where OCaml uses the wrong key (UB-8, fixed in Rust).
fn reaches_ub8_branch(m1: &M, m2: &M) -> bool {
    match (m1.view(), m2.view()) {
        (None, _) | (_, None) => false,
        (Some((l1, k1, _, r1)), Some(_)) => {
            if m1.height() >= m2.height() {
                let (l2, _, r2) = m2.split(k1);
                reaches_ub8_branch(l1, &l2) || reaches_ub8_branch(r1, &r2)
            } else {
                true
            }
        }
    }
}

fn shape(m: &M) -> Value {
    json!(m.shape().into_iter().map(|(k, h)| json!([k, h])).collect::<Vec<_>>())
}

fn binding(b: Option<(&i64, &i64)>) -> Value {
    b.map_or(Value::Null, |(k, v)| json!([k, v]))
}

fn opt(o: Option<i64>) -> Value {
    o.map_or(Value::Null, |x| json!(x))
}

fn apply(m: &mut [M; 4], op: &[Value]) -> Value {
    let i = |j: usize| op[j].as_i64().unwrap();
    let s = |j: usize| op[j].as_u64().unwrap() as usize;
    match op[0].as_str().unwrap() {
        "add" => { m[s(1)] = m[s(1)].add(i(2), i(3)); Value::Null }
        "remove" => { m[s(1)] = m[s(1)].remove(&i(2)); Value::Null }
        "pop" => { let (o, t) = m[s(1)].pop(&i(2)); m[s(1)] = t; opt(o) }
        "find" => opt(m[s(1)].find_option(&i(2)).copied()),
        "mem" => json!(m[s(1)].mem(&i(2))),
        "copy" => { m[s(1)] = m[s(2)].clone(); Value::Null }
        "union" => { m[s(1)] = m[s(2)].union(&m[s(3)]); Value::Null }
        "update" => { m[s(1)] = m[s(2)].update(&m[s(3)]); Value::Null }
        "map2" => { m[s(1)] = m[s(2)].map2(&m[s(3)], &|x, y| (x * 10 + y) % 997); Value::Null }
        "merge" => { m[s(1)] = M::merge(&m[s(2)], &m[s(3)]); Value::Null }
        "diff" => { let (x, y) = m[s(2)].diff(&m[s(3)]); m[s(1)] = x; shape(&y) }
        "split" => { let (l, d, r) = m[s(1)].split(&i(2)); m[s(1)] = l; json!([opt(d), shape(&r)]) }
        "filter_one" => {
            let (md, r) = (i(2), i(3));
            // OCaml `mod` truncates like Rust `%`
            binding(m[s(1)].filter_one(&mut |k, v| (k + v) % md == r))
        }
        "root" => binding(m[s(1)].root()),
        "min_elt" => binding(m[s(1)].min_elt()),
        "max_key" => opt(m[s(1)].max_key().copied()),
        "size" => json!(m[s(1)].size()),
        "shape" => shape(&m[s(1)]),
        "bindings" => json!(m[s(1)].bindings().into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()),
        o => panic!("unknown op {o}"),
    }
}

#[test]
fn intmap_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x3A9);
    for case in 0..200u64 {
        let range = [8u64, 32, 200, 5000][(case % 4) as usize];
        // Generation consults a shadow copy of the Rust state only to respect
        // OCaml preconditions (merge needs ordered disjoint maps; union is
        // only compared with OCaml where it never takes UB-8's branch); results are
        // still compared op by op below.
        let mut shadow: [M; 4] = Default::default();
        let mut ops: Vec<Value> = Vec::new();
        for n in 0..2500 {
            let grow = (n / 400) % 2 == 0;
            let sl = g.below(4);
            let k = g.below(range);
            let v = g.below(5);
            let (a, b) = (g.below(4) as usize, g.below(4) as usize);
            let op = match g.below(24) {
                0..=7 if grow => json!(["add", sl, k, v]),
                0..=7 => json!(["remove", sl, k]),
                8 | 9 => json!(["add", sl, k, v]),
                10 => json!(["remove", sl, k]),
                11 => json!(["pop", sl, k]),
                12 => json!(["find", sl, k]),
                13 => json!(["mem", sl, k]),
                14 => json!(["filter_one", sl, 1 + g.below(7), g.below(3)]),
                15 => json!(["root", sl]),
                16 => json!(["min_elt", sl]),
                17 => json!(["max_key", sl]),
                18 => json!(["copy", sl, a]),
                19 => json!(["update", sl, a, b]),
                20 => json!(["map2", sl, a, b]),
                21 => json!(["diff", sl, a, b]),
                22 if !reaches_ub8_branch(&shadow[a], &shadow[b]) => json!(["union", sl, a, b]),
                23 if match (shadow[a].max_key(), shadow[b].min_elt()) {
                    (Some(x), Some((y, _))) => x < y,
                    _ => true,
                } => json!(["merge", sl, a, b]),
                _ if n % 7 == 0 => json!(["split", sl, k]),
                _ => json!(["size", sl]),
            };
            apply(&mut shadow, op.as_array().unwrap());
            ops.push(op);
            if n % 50 == 0 {
                ops.push(json!(["shape", g.below(4)]));
                ops.push(json!(["bindings", g.below(4)]));
            }
        }
        let exp = o.call(&json!({"cmd":"intmap","ops":ops})).unwrap_or_else(|e| panic!("{e}"));
        let exp_res = exp["results"].as_array().unwrap_or_else(|| panic!("oracle: {exp}"));
        let mut m: [M; 4] = Default::default();
        for (n, op) in ops.iter().enumerate() {
            let got = apply(&mut m, op.as_array().unwrap());
            assert_eq!(got, exp_res[n], "case {case}, op #{n} {op}");
        }
        for (j, mj) in m.iter().enumerate() {
            let last = apply(&mut m.clone(), &[json!("shape"), json!(j)]);
            assert_eq!(last, shape(mj));
        }
    }
}

/// UB-8 fixed: `union` when the first map is the shorter one. OCaml
/// re-inserts the wrong key there; Rust must give a search tree with the
/// bindings of both maps, the second map winning on shared keys (checked
/// without the oracle), and match OCaml exactly when the fixed branch is not
/// reached (the first map at least as tall at every level).
#[test]
fn union_fixed_ub8() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x0B0E);
    let (mut fixed, mut compared) = (0, 0);
    for case in 0..600 {
        let mut ops = Vec::new();
        let (n0, n1) = if case % 2 == 0 { (g.below(4), 4 + g.below(30)) } else { (4 + g.below(30), g.below(4)) };
        for _ in 0..n0 {
            ops.push(json!(["add", 0, g.below(40), g.below(3)]));
        }
        for _ in 0..n1 {
            ops.push(json!(["add", 1, g.below(40), g.below(3)]));
        }
        let mut m: [M; 4] = Default::default();
        for op in &ops {
            apply(&mut m, op.as_array().unwrap());
        }
        let u = m[0].union(&m[1]);
        u.check_invariants(false).unwrap_or_else(|e| panic!("case {case}: {e}"));
        let mut exp: std::collections::BTreeMap<i64, i64> = m[0].bindings().into_iter().collect();
        exp.extend(m[1].bindings());
        assert_eq!(u.bindings(), exp.into_iter().collect::<Vec<_>>(), "case {case}");
        if reaches_ub8_branch(&m[0], &m[1]) {
            fixed += 1;
            continue;
        }
        compared += 1;
        ops.push(json!(["union", 2, 0, 1]));
        ops.push(json!(["shape", 2]));
        ops.push(json!(["bindings", 2]));
        let exp = o.call(&json!({"cmd":"intmap","ops":ops})).unwrap_or_else(|e| panic!("{e}"));
        let mut m: [M; 4] = Default::default();
        for (n, op) in ops.iter().enumerate() {
            assert_eq!(apply(&mut m, op.as_array().unwrap()), exp["results"][n], "case {case} op {op}");
        }
    }
    assert!(fixed > 0 && compared > 0, "fixed {fixed} compared {compared}");
}
