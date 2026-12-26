//! `Int_storage` modules vs the OCaml oracle (`{"cmd":"storage"}` of
//! dev/oracle/oracle_toolset.ml): random op sequences including the error
//! paths (negative / out-of-range keys, missing entries, negative sizes,
//! shrinking `expand_and_copy` and the later out-of-bounds accesses, huge
//! sizes making `Array.make` raise),
//! aliasing of imperative arrays (`goto` an older version), iteration
//! orders, printing, `fold_with_interruption` with `Sys.Break`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{cases, compare, Session, SplitMix};
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_logger, get_prefix};
use kappa_toolset::int_storage::*;
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};
use std::cell::RefCell;

trait Conv: Storage {
    const KIND: &'static str;
    fn key_json(k: &Self::Key) -> Value;
    fn key_of(v: &Value) -> Self::Key;
    fn dim_json(d: &Self::Dimension) -> Value;
    fn dim_of(v: &Value) -> Self::Dimension;
    fn rand_key(g: &mut SplitMix) -> Value;
    fn rand_dim(g: &mut SplitMix) -> Value;
    /// a dimension larger than the random ones
    fn big_dim(g: &mut SplitMix, i: i64) -> Value;
}

macro_rules! int_conv {
    ($t:ty, $kind:expr, $klo:expr, $khi:expr, $dlo:expr, $dhi:expr) => {
        impl Conv for $t {
            const KIND: &'static str = $kind;
            fn key_json(k: &i64) -> Value {
                json!(k)
            }
            fn key_of(v: &Value) -> i64 {
                v.as_i64().unwrap()
            }
            fn dim_json(d: &i64) -> Value {
                json!(d)
            }
            fn dim_of(v: &Value) -> i64 {
                v.as_i64().unwrap()
            }
            fn rand_key(g: &mut SplitMix) -> Value {
                json!(g.range($klo, $khi))
            }
            fn rand_dim(g: &mut SplitMix) -> Value {
                json!(g.range($dlo, $dhi))
            }
            fn big_dim(_g: &mut SplitMix, i: i64) -> Value {
                json!(300 + 100 * i)
            }
        }
    };
}

int_conv!(IntStorageImperatif, "int_storage", -2, 24, -1, 20);
int_conv!(NearlyInfImperatif, "nearly_inf", -2, 70, -1, 6);
int_conv!(QuickNearlyInfImperatif, "quick_nearly_inf", -2, 70, -1, 6);
int_conv!(
    QuickKeyList<IntStorageImperatif>,
    "quick_int_storage",
    -2,
    24,
    -1,
    20
);

fn pair(g: &mut SplitMix, lo: i64, hi: i64) -> Value {
    json!([g.range(lo, hi), g.range(lo, hi)])
}

macro_rules! pair_conv {
    ($t:ty, $kind:expr, $klo:expr, $khi:expr, $dlo:expr, $dhi:expr) => {
        impl Conv for $t {
            const KIND: &'static str = $kind;
            fn key_json(k: &(i64, i64)) -> Value {
                json!([k.0, k.1])
            }
            fn key_of(v: &Value) -> (i64, i64) {
                (v[0].as_i64().unwrap(), v[1].as_i64().unwrap())
            }
            fn dim_json(d: &(i64, i64)) -> Value {
                json!([d.0, d.1])
            }
            fn dim_of(v: &Value) -> (i64, i64) {
                (v[0].as_i64().unwrap(), v[1].as_i64().unwrap())
            }
            fn rand_key(g: &mut SplitMix) -> Value {
                pair(g, $klo, $khi)
            }
            fn rand_dim(g: &mut SplitMix) -> Value {
                pair(g, $dlo, $dhi)
            }
            fn big_dim(g: &mut SplitMix, _i: i64) -> Value {
                pair(g, 300, 400)
            }
        }
    };
}

pair_conv!(IntIntStorageImperatifImperatif, "int_int", -1, 9, -1, 7);
pair_conv!(
    NearlyInfIntIntStorageImperatifImperatif,
    "nearly_inf_int_int",
    -1,
    20,
    -1,
    4
);

impl Conv for NearlyInfIntIntIntStorageImperatifImperatifImperatif {
    const KIND: &'static str = "nearly_inf_int_int_int";
    fn key_json(k: &(i64, (i64, i64))) -> Value {
        json!([k.0, [k.1 .0, k.1 .1]])
    }
    fn key_of(v: &Value) -> (i64, (i64, i64)) {
        (
            v[0].as_i64().unwrap(),
            (v[1][0].as_i64().unwrap(), v[1][1].as_i64().unwrap()),
        )
    }
    fn dim_json(d: &(i64, (i64, i64))) -> Value {
        Self::key_json(d)
    }
    fn dim_of(v: &Value) -> (i64, (i64, i64)) {
        Self::key_of(v)
    }
    fn rand_key(g: &mut SplitMix) -> Value {
        json!([g.range(-1, 8), [g.range(-1, 8), g.range(-1, 8)]])
    }
    fn rand_dim(g: &mut SplitMix) -> Value {
        json!([g.range(-1, 3), [g.range(-1, 3), g.range(-1, 3)]])
    }
    fn big_dim(_g: &mut SplitMix, i: i64) -> Value {
        json!([300 + i, [1, 1]])
    }
}

/// sizes for which OCaml's `Array.make` (or the allocation) raises at once:
/// `Invalid_argument "Array.make"` (`> Sys.max_array_length`, or `max_int`
/// whose `+ 1` overflows) or `Out_of_memory` (beyond the address space)
fn huge(g: &mut SplitMix) -> i64 {
    const OCAML_MAX_INT: i64 = (1 << 62) - 1;
    match g.below(6) {
        0 => MAX_ARRAY_LENGTH,
        1 => MAX_ARRAY_LENGTH - 1,
        2 => g.range(1 << 48, MAX_ARRAY_LENGTH - 2),
        3 => OCAML_MAX_INT,
        4 => g.range(MAX_ARRAY_LENGTH + 1, OCAML_MAX_INT),
        _ => -(1 << 62) + g.range(0, 5),
    }
}

/// a huge (or hugely negative) dimension in one random component
fn huge_dim<S: Conv>(g: &mut SplitMix) -> Value {
    let mut d = S::rand_dim(g);
    match &mut d {
        Value::Array(a) => {
            let i = g.below(a.len() as u64) as usize;
            match &mut a[i] {
                Value::Array(b) => {
                    let j = g.below(2) as usize;
                    b[j] = json!(huge(g));
                }
                x => *x = json!(huge(g)),
            }
        }
        x => *x = json!(huge(g)),
    }
    d
}

fn gen_ops<S: Conv>(g: &mut SplitMix, n: usize) -> Vec<Value> {
    let mut ops = Vec::new();
    let mut versions = 0u64;
    let first = match g.below(3) {
        0 => json!(["create", S::rand_dim(g)]),
        1 => json!(["create_biggest_key", S::rand_key(g)]),
        _ => json!(["init", S::rand_dim(g)]),
    };
    ops.push(first);
    versions += 1;
    while ops.len() < n {
        let r = g.below(100);
        let op = match r {
            0..=34 => json!(["set", S::rand_key(g), g.range(0, 9)]),
            35..=44 => json!(["free", S::rand_key(g)]),
            45..=56 => json!(["get", S::rand_key(g)]),
            57..=62 => json!(["unsafe_get", S::rand_key(g)]),
            63..=64 => json!(["dimension"]),
            65..=67 => json!(["key_list"]),
            68..=70 => json!(["iter"]),
            71..=74 => json!(["fold"]),
            75..=77 => json!(["for_all", g.range(0, 9)]),
            78..=80 => json!(["fwi", g.range(0, 6)]),
            81..=83 => json!(["fold2", g.below(versions)]),
            84..=85 => json!(["fold2_common", g.below(versions)]),
            86..=87 => json!(["print"]),
            88 => json!(["free_all"]),
            // growing, shrinking or negative sizes (UB-41)
            89 => json!(["expand_and_copy", S::rand_dim(g)]),
            90..=92 => json!(["goto", g.below(versions)]),
            93 => {
                let k = ["create", "init", "create_biggest_key", "expand_and_copy"]
                    [g.below(4) as usize];
                json!([k, huge_dim::<S>(g)])
            }
            94 => json!(["create", S::rand_dim(g)]),
            95 => json!(["init", S::rand_dim(g)]),
            96 => json!(["create_biggest_key", S::rand_key(g)]),
            97 => {
                let i = g.range(0, 3);
                json!(["expand_and_copy", S::big_dim(g, i)])
            }
            _ => json!(["get", S::rand_key(g)]),
        };
        if matches!(
            op[0].as_str().unwrap(),
            "set"
                | "free"
                | "free_all"
                | "expand_and_copy"
                | "create"
                | "init"
                | "create_biggest_key"
        ) {
            // (a raising op makes no version: later indices may be out of
            // range, `!versions.(j)` then raises in the oracle too)
            versions += 1;
        }
        ops.push(op);
    }
    ops
}

fn opt(v: Option<i64>) -> Value {
    v.map_or(Value::Null, |v| json!(v))
}

type Step<T> = Result<(Errors, Value, Option<T>), Exn>;

fn run<S: Conv>(ops: &[Value]) -> (Vec<Value>, Value) {
    let mut s = Session::new();
    let p = s.p.clone();
    let mut results = Vec::new();
    let mut versions: Vec<S::T<i64>> = Vec::new();
    let mut cur: Option<S::T<i64>> = None;
    let mut counter = 0i64;
    let partial: RefCell<Vec<Value>> = RefCell::new(Vec::new());
    for op in ops {
        let a = op.as_array().unwrap();
        let name = a[0].as_str().unwrap();
        let error = s.error.clone();
        partial.borrow_mut().clear();
        let tr = |x: Value| {
            partial.borrow_mut().push(x.clone());
            x
        };
        let kv = |k: &S::Key, v: i64| tr(json!([S::key_json(k), v]));
        let step: Step<S::T<i64>> = (|| match name {
            "create" => {
                let (e, t) = S::create(&p, error, S::dim_of(&a[1]))?;
                Ok((e, Value::Null, Some(t)))
            }
            "create_biggest_key" => {
                let (e, t) = S::create_biggest_key(&p, error, S::key_of(&a[1]))?;
                Ok((e, Value::Null, Some(t)))
            }
            "init" => {
                let mut calls = Vec::new();
                let (e, t) = S::init(&p, error, S::dim_of(&a[1]), &mut |_, e, k| {
                    let v = counter;
                    counter += 1;
                    calls.push(tr(S::key_json(&k)));
                    Ok((e, v))
                })?;
                Ok((e, Value::Array(calls), Some(t)))
            }
            "set" => {
                let (e, t) = S::set(
                    &p,
                    error,
                    S::key_of(&a[1]),
                    a[2].as_i64().unwrap(),
                    cur.clone().unwrap(),
                )?;
                Ok((e, Value::Null, Some(t)))
            }
            "free" => {
                let (e, t) = S::free(&p, error, S::key_of(&a[1]), cur.clone().unwrap())?;
                Ok((e, Value::Null, Some(t)))
            }
            "get" => {
                let (e, v) = S::get(&p, error, S::key_of(&a[1]), cur.as_ref().unwrap())?;
                Ok((e, opt(v), None))
            }
            "unsafe_get" => {
                let (e, v) = S::unsafe_get(&p, error, S::key_of(&a[1]), cur.as_ref().unwrap())?;
                Ok((e, opt(v), None))
            }
            "dimension" => {
                let (e, d) = S::dimension(&p, error, cur.as_ref().unwrap())?;
                Ok((e, S::dim_json(&d), None))
            }
            "key_list" => {
                let (e, l) = S::key_list(&p, error, cur.as_ref().unwrap())?;
                Ok((e, Value::Array(l.iter().map(S::key_json).collect()), None))
            }
            "iter" => {
                let mut l = Vec::new();
                let e = S::iter(
                    &p,
                    error,
                    &mut |_, e, k, v| {
                        l.push(kv(&k, v));
                        Ok(e)
                    },
                    cur.as_ref().unwrap(),
                )?;
                Ok((e, Value::Array(l), None))
            }
            "fold" => {
                let (e, l) = S::fold(
                    &p,
                    error,
                    &mut |_, e, k, v, mut l: Vec<Value>| {
                        l.push(kv(&k, v));
                        Ok((e, l))
                    },
                    cur.as_ref().unwrap(),
                    Vec::new(),
                )?;
                Ok((e, Value::Array(l), None))
            }
            "for_all" => {
                let stop = a[1].as_i64().unwrap();
                let mut l = Vec::new();
                let (e, b) = S::for_all(
                    &p,
                    error,
                    &mut |_, e, k, v| {
                        l.push(kv(&k, v));
                        Ok((e, v != stop))
                    },
                    cur.as_ref().unwrap(),
                )?;
                Ok((e, json!([b, l]), None))
            }
            "fwi" => {
                let n = a[1].as_i64().unwrap();
                let mut calls = 0;
                let (e, l) = S::fold_with_interruption(
                    &p,
                    error,
                    &mut |_, e, k, v, mut l: Vec<Value>| {
                        let c = calls;
                        calls += 1;
                        if c == n {
                            Err(Exn::SysBreak)
                        } else {
                            l.push(kv(&k, v));
                            Ok((e, l))
                        }
                    },
                    cur.as_ref().unwrap(),
                    Vec::new(),
                )?;
                Ok((e, json!([calls, l]), None))
            }
            "fold2" => {
                let other = versions
                    .get(a[1].as_u64().unwrap() as usize)
                    .cloned()
                    .ok_or_else(index_out_of_bounds)?;
                let (e, l) = S::fold2(
                    &p,
                    error,
                    &mut |_, e, k, v, mut l: Vec<Value>| {
                        l.push(tr(json!(["f", S::key_json(&k), v])));
                        Ok((e, l))
                    },
                    &mut |_, e, k, v, mut l: Vec<Value>| {
                        l.push(tr(json!(["g", S::key_json(&k), v])));
                        Ok((e, l))
                    },
                    &mut |_, e, k, v, w, mut l: Vec<Value>| {
                        l.push(tr(json!(["h", S::key_json(&k), v, w])));
                        Ok((e, l))
                    },
                    cur.as_ref().unwrap(),
                    &other,
                    Vec::new(),
                )?;
                Ok((e, Value::Array(l), None))
            }
            "fold2_common" => {
                let other = versions
                    .get(a[1].as_u64().unwrap() as usize)
                    .cloned()
                    .ok_or_else(index_out_of_bounds)?;
                let (e, l) = S::fold2_common(
                    &p,
                    error,
                    &mut |_, e, k, v, w, mut l: Vec<Value>| {
                        l.push(tr(json!(["h", S::key_json(&k), v, w])));
                        Ok((e, l))
                    },
                    cur.as_ref().unwrap(),
                    &other,
                    Vec::new(),
                )?;
                Ok((e, Value::Array(l), None))
            }
            "print" => {
                let e = S::print(
                    &p,
                    error,
                    &mut |p, e, v| {
                        lfprintf!(get_logger(p), "%s=%i", get_prefix(p), v);
                        print_newline(get_logger(p));
                        tr(json!(v));
                        Ok(e)
                    },
                    cur.as_ref().unwrap(),
                )?;
                Ok((e, Value::Null, None))
            }
            "free_all" => {
                let (e, t) = S::free_all(&p, error, cur.clone().unwrap())?;
                Ok((e, Value::Null, Some(t)))
            }
            "expand_and_copy" => {
                let (e, t) = S::expand_and_copy(&p, error, cur.clone().unwrap(), S::dim_of(&a[1]))?;
                Ok((e, Value::Null, Some(t)))
            }
            "goto" => {
                // `!versions.(j)`
                let j = a[1].as_u64().unwrap() as usize;
                if j >= versions.len() {
                    return Err(index_out_of_bounds());
                }
                Ok((error, json!(["goto", j]), None))
            }
            _ => panic!("op {op}"),
        })();
        let r = match step {
            Ok((error, r, new)) => {
                s.error = error;
                if let Some(t) = new {
                    versions.push(t.clone());
                    cur = Some(t);
                }
                if r.get(0) == Some(&json!("goto")) {
                    let j = r[1].as_u64().unwrap() as usize;
                    cur = Some(versions[j].clone());
                    Value::Null
                } else {
                    r
                }
            }
            Err(x) => json!(["exn", x.to_printexc(), partial.borrow().clone()]),
        };
        results.push(json!([r, s.error_count()]));
    }
    let rest = s.finish();
    (results, rest)
}

fn check<S: Conv>(seed: u64, cases: usize, len: usize) {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn_path(oracle_client::patched_or_named("oracle_toolset", "UB-41")).unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(seed);
    let mut raised = std::collections::BTreeMap::<String, usize>::new();
    for case in 0..cases {
        let ops = gen_ops::<S>(&mut g, len);
        let exp = o
            .call(&json!({"cmd":"storage","kind":S::KIND,"ops":ops}))
            .unwrap_or_else(|e| panic!("{e}"));
        let (results, rest) = run::<S>(&ops);
        for r in &results {
            if r[0][0] == json!("exn") {
                *raised
                    .entry(r[0][1].as_str().unwrap().to_string())
                    .or_default() += 1;
            }
        }
        compare(
            &format!("{} case {case}", S::KIND),
            &ops,
            &exp,
            &results,
            &rest,
        );
    }
    eprintln!("{}: exceptions raised {raised:?}", S::KIND);
    for x in ["Invalid_argument(\"Array.make\")", "Out of memory"] {
        assert!(raised.contains_key(x), "{}: {x} never raised", S::KIND);
    }
}

// cases x ops: >= 10^4 ops per module with TOOLSET_SCALE >= 1

#[test]
fn int_storage_imperatif() {
    check::<IntStorageImperatif>(1, cases(10), 1000);
}

#[test]
fn nearly_inf_imperatif() {
    check::<NearlyInfImperatif>(2, cases(10), 1000);
}

#[test]
fn quick_nearly_inf_imperatif() {
    check::<QuickNearlyInfImperatif>(3, cases(10), 1000);
}

#[test]
fn quick_key_list_int_storage() {
    check::<QuickKeyList<IntStorageImperatif>>(4, cases(10), 1000);
}

#[test]
fn int_int_storage() {
    check::<IntIntStorageImperatifImperatif>(5, cases(10), 1000);
}

#[test]
fn nearly_inf_int_int_storage() {
    check::<NearlyInfIntIntStorageImperatifImperatif>(6, cases(10), 1000);
}

#[test]
fn nearly_inf_int_int_int_storage() {
    check::<NearlyInfIntIntIntStorageImperatifImperatifImperatif>(7, cases(10), 1000);
}
