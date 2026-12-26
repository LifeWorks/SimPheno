//! `Map_wrapper.Make (Mods.IntSetMap)` (Set/Map with logs, Proj, Proj2) vs
//! the OCaml oracle (`{"cmd":"setmap"}` of dev/oracle/oracle_toolset.ml):
//! random op sequences on registers of int sets and int->int maps, with
//! callbacks that log warnings, shape witnesses (pre-order traversals),
//! error paths (double adds, missing keys, remove raising, bad JSON).
//! The ops that reach the code fixed for UB-18 (`sdunion` on intersecting
//! sets: the logged `disjoint_union` now logs the shared root elements too)
//! and UB-8 (`munion` taking the branch where the first map is lower) are
//! dropped from the sequence before it is sent to the unpatched oracle.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{cases, compare, Session, SplitMix};
use kappa_ds::json::Json;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::map_wrapper::{map, proj, proj2, set};
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};

type S = Set<i64>;
type M = Map<i64, i64>;

fn cb_warn(p: &Parameters, e: Errors, line: i64, v: i64) -> Errors {
    if v % 3 == 0 {
        warn(p, e, ("test", line), "cb", Exn::Exit, ()).0
    } else {
        e
    }
}

fn ints(l: &[i64]) -> Value {
    json!(l)
}

fn set_json(s: &S) -> Value {
    ints(&s.elements())
}

fn set_shape(s: &S) -> Value {
    let mut l = Vec::new();
    set::for_all(
        &mut |x| {
            l.push(*x);
            true
        },
        s,
    );
    ints(&l)
}

fn map_json(m: &M) -> Value {
    Value::Array(m.bindings().iter().map(|(k, v)| json!([k, v])).collect())
}

fn map_shape(m: &M) -> Value {
    let mut l = Vec::new();
    map::for_all(
        &mut |k, _| {
            l.push(*k);
            true
        },
        m,
    );
    ints(&l)
}

fn to_json(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Number(n) => Json::Int(n.as_i64().unwrap()),
        Value::String(s) => Json::String(s.clone()),
        Value::Array(a) => Json::List(a.iter().map(to_json).collect()),
        Value::Object(o) => Json::Assoc(o.iter().map(|(k, v)| (k.clone(), to_json(v))).collect()),
    }
}

fn opt(v: Option<i64>) -> Value {
    v.map_or(Value::Null, |x| json!(x))
}

fn gen_json(g: &mut SplitMix) -> Value {
    if g.below(20) == 0 {
        return json!({"k": 1});
    }
    let n = g.below(5);
    let mut l = Vec::new();
    for _ in 0..n {
        let k = g.range(0, 20);
        let v = g.range(0, 9);
        l.push(match g.below(12) {
            0 => json!({"k": k}),
            1 => json!({"k": k, "v": null}),
            2 => json!({"k": null, "v": v}),
            3 => json!({"k": "x", "v": v}),
            4 => json!({"k": k, "v": "y"}),
            5 => json!({"k": k, "w": v}),
            6 => json!([k, v]),
            7 => json!({"k": k, "v": v, "z": 1}),
            _ => json!({"v": v, "k": k}),
        });
    }
    Value::Array(l)
}

fn pick(g: &mut SplitMix, l: &[&str]) -> String {
    l[g.below(l.len() as u64) as usize].to_string()
}

fn gen_ops(g: &mut SplitMix, n: usize) -> Vec<Value> {
    let mut ops = Vec::new();
    let r = |g: &mut SplitMix| g.range(0, 5);
    let x = |g: &mut SplitMix| g.range(0, 30);
    while ops.len() < n {
        let op = match g.below(60) {
            0..=7 => json!(["sadd", r(g), x(g)]),
            8..=9 => json!(["sadd_nin", r(g), x(g)]),
            10..=12 => json!(["sremove", r(g), x(g)]),
            13 => json!(["sunion", r(g), r(g), r(g)]),
            14 => json!(["sdunion", r(g), r(g), r(g)]),
            15 => json!(["sinter", r(g), r(g), r(g)]),
            16 => json!(["sdiff", r(g), r(g), r(g)]),
            17 => json!(["sminus", r(g), r(g), r(g)]),
            18 => json!(["sfilter", r(g), r(g)]),
            19 => json!(["spartition", r(g), r(g), r(g)]),
            20..=21 => json!(["sinfo", r(g)]),
            22 => json!(["smem", r(g), x(g)]),
            23 => json!(["scmp", r(g), r(g)]),
            24..=29 => json!(["madd", r(g), x(g), g.range(0, 20)]),
            30 => json!(["mover", r(g), x(g), g.range(0, 20)]),
            31..=32 => json!(["maddo", r(g), x(g), g.range(0, 20)]),
            33 => json!(["mremove", r(g), x(g)]),
            34 => json!(["mremove_or_not", r(g), x(g)]),
            35 => json!(["mupdate", r(g), r(g), r(g)]),
            36 => json!(["mmerge", r(g), r(g), r(g)]),
            37 => json!(["munion", r(g), r(g), r(g)]),
            38 => json!(["mdiff", r(g), r(g), r(g), r(g)]),
            39 => json!(["mdiff_pred", r(g), r(g), r(g), r(g)]),
            40 => json!(["mmap2", r(g), r(g), r(g)]),
            41 => json!(["mmap2z", r(g), r(g), r(g)]),
            42 => json!(["mfold2z", r(g), r(g)]),
            43 => json!(["mfold2", r(g), r(g)]),
            44 => json!(["miter2", r(g), r(g)]),
            45 => json!(["mfold2_sparse", r(g), r(g)]),
            46 => json!(["miter2_sparse", r(g), r(g)]),
            47 => json!([
                pick(
                    g,
                    &["mfind", "mfind_default", "mfind_nl", "mfind_default_nl"]
                ),
                r(g),
                x(g)
            ]),
            48 => json!(["mfold_restr", r(g), r(g)]),
            49 => json!(["mfold_restr_missing", r(g), r(g)]),
            50..=51 => json!(["minfo", r(g)]),
            52 => json!(["mcmp", r(g), r(g)]),
            53 => json!(["mjson", r(g)]),
            54 => json!(["mofjson", r(g), gen_json(g)]),
            55 => json!([
                pick(g, &["proj_map", "monadic_proj_map", "monadic_proj_map_i"]),
                r(g),
                r(g)
            ]),
            56 => json!([pick(g, &["proj_set", "monadic_proj_set"]), r(g), r(g)]),
            57 => json!([pick(g, &["partition_set", "monadic_partition_set"]), r(g)]),
            58 => json!([pick(g, &["proj2", "proj2_monadic"]), r(g)]),
            _ => json!(["mmem", r(g), x(g)]),
        };
        ops.push(op);
    }
    ops
}

/// `union m1 m2` (recursively) takes UB-8's branch (first map lower).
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

/// Run the ops; the third result lists the ops whose result the UB-18 /
/// UB-8 fixes may change (not comparable with the unpatched oracle).
fn run(ops: &[Value]) -> (Vec<Value>, Value, Vec<usize>) {
    let mut s = Session::new();
    let p = s.p.clone();
    let mut sets: Vec<S> = vec![Set::empty(); 6];
    let mut maps: Vec<M> = vec![Map::empty(); 6];
    let mut results = Vec::new();
    let mut fixed = Vec::new();
    for (n_op, op) in ops.iter().enumerate() {
        let a = op.as_array().unwrap();
        match a[0].as_str().unwrap() {
            "sdunion" if sets[a[2].as_u64().unwrap() as usize].elements().iter().any(|x| sets[a[3].as_u64().unwrap() as usize].mem(x)) => fixed.push(n_op),
            "munion" if reaches_ub8_branch(&maps[a[2].as_u64().unwrap() as usize], &maps[a[3].as_u64().unwrap() as usize]) => fixed.push(n_op),
            _ => (),
        }
        let i = |k: usize| a[k].as_i64().unwrap();
        let u = |k: usize| a[k].as_i64().unwrap() as usize;
        let e = s.error.clone();
        let mut trace: Vec<Value> = Vec::new();
        let (e, r) = match a[0].as_str().unwrap() {
            "sadd" => {
                let (e, x) = set::add(&p, e, i(2), &sets[u(1)]);
                sets[u(1)] = x;
                (e, Value::Null)
            }
            "sadd_nin" => {
                let (e, x) = set::add_when_not_in(&p, e, i(2), &sets[u(1)]);
                sets[u(1)] = x;
                (e, Value::Null)
            }
            "sremove" => {
                let (e, x) = set::remove(&p, e, &i(2), &sets[u(1)]);
                sets[u(1)] = x;
                (e, Value::Null)
            }
            name @ ("sunion" | "sdunion" | "sinter" | "sdiff" | "sminus") => {
                let f = match name {
                    "sunion" => set::union::<i64>,
                    "sdunion" => set::disjoint_union::<i64>,
                    "sinter" => set::inter::<i64>,
                    "sdiff" => set::diff::<i64>,
                    _ => set::minus::<i64>,
                };
                let (e, x) = f(&p, e, &sets[u(2)], &sets[u(3)]);
                sets[u(1)] = x;
                (e, Value::Null)
            }
            "sfilter" => {
                sets[u(1)] = set::filter(&mut |x| x % 2 == 0, &sets[u(2)]);
                (e, Value::Null)
            }
            "spartition" => {
                let (x, y) = set::partition(&mut |x| x % 3 == 0, &sets[u(3)]);
                sets[u(1)] = x;
                sets[u(2)] = y;
                (e, Value::Null)
            }
            "sinfo" => {
                let st = &sets[u(1)];
                let mut ex = Vec::new();
                let b = set::exists(
                    &mut |x| {
                        ex.push(*x);
                        x % 5 == 4
                    },
                    st,
                );
                let fi = set::fold_inv(
                    &mut |x, mut l: Vec<i64>| {
                        l.insert(0, *x);
                        l
                    },
                    st,
                    Vec::new(),
                );
                let fo = set::fold(
                    &mut |x, mut l: Vec<i64>| {
                        l.insert(0, *x);
                        l
                    },
                    st,
                    Vec::new(),
                );
                let r = json!([
                    set_json(st),
                    set_shape(st),
                    set::cardinal(st),
                    opt(set::choose(st)),
                    opt(set::min_elt(st)),
                    opt(set::max_elt(st)),
                    set::is_empty(st),
                    set::is_singleton(st),
                    b,
                    ex,
                    fi,
                    fo
                ]);
                (e, r)
            }
            "smem" => (e, json!(set::mem(&i(2), &sets[u(1)]))),
            "scmp" => {
                let (x, y) = (&sets[u(1)], &sets[u(2)]);
                (
                    e,
                    json!([set::compare(x, y), set::equal(x, y), set::subset(x, y)]),
                )
            }
            "madd" => {
                let (e, m) = map::add(&p, e, i(2), i(3), &maps[u(1)]);
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "mover" => {
                let (e, m) = map::overwrite(&p, e, i(2), i(3), &maps[u(1)]);
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "maddo" => {
                let (e, m) = map::add_or_overwrite(&p, e, i(2), i(3), &maps[u(1)]);
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "mremove" => {
                // UB-46: a missing key is logged (upstream raised Failure)
                let (e, m) = map::remove(&p, e, &i(2), &maps[u(1)]);
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "mremove_or_not" => {
                let (e, m) = map::remove_or_not(&p, e, &i(2), &maps[u(1)]);
                maps[u(1)] = m;
                (e, Value::Null)
            }
            name @ ("mupdate" | "mmerge" | "munion") => {
                let f = match name {
                    "mupdate" => map::update::<i64, i64>,
                    "mmerge" => map::merge::<i64, i64>,
                    _ => map::union::<i64, i64>,
                };
                let (e, m) = f(&p, e, &maps[u(2)], &maps[u(3)]);
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "mdiff" => {
                let (e, x, y) = map::diff(&p, e, &maps[u(3)], &maps[u(4)]);
                maps[u(1)] = x;
                maps[u(2)] = y;
                (e, Value::Null)
            }
            "mdiff_pred" => {
                let (e, x, y) = map::diff_pred(
                    &p,
                    e,
                    &|x: &i64, y: &i64| x % 2 == y % 2,
                    &maps[u(3)],
                    &maps[u(4)],
                );
                maps[u(1)] = x;
                maps[u(2)] = y;
                (e, Value::Null)
            }
            "mmap2" => {
                let tr = std::cell::RefCell::new(&mut trace);
                let (e, m) = map::map2(
                    &p,
                    e,
                    &mut |p, e, v: &i64| {
                        tr.borrow_mut().push(json!(["f", v]));
                        (cb_warn(p, e, 1, *v), (v + 100) % 1000)
                    },
                    &mut |p, e, v: &i64| {
                        tr.borrow_mut().push(json!(["g", v]));
                        (cb_warn(p, e, 2, *v), (v + 200) % 1000)
                    },
                    &mut |p, e, v: &i64, w: &i64| {
                        tr.borrow_mut().push(json!(["h", v, w]));
                        (cb_warn(p, e, 3, v + w), (v * 10 + w) % 1000)
                    },
                    &maps[u(2)],
                    &maps[u(3)],
                );
                maps[u(1)] = m;
                (e, Value::Array(std::mem::take(&mut trace)))
            }
            "mmap2z" => {
                let (e, m) = map::map2z(
                    &p,
                    e,
                    &mut |p, e, v: &i64, w: &i64| {
                        trace.push(json!(["h", v, w]));
                        (cb_warn(p, e, 3, v + w), (v * 10 + w) % 1000)
                    },
                    &maps[u(2)],
                    &maps[u(3)],
                );
                maps[u(1)] = m;
                (e, Value::Array(std::mem::take(&mut trace)))
            }
            "mfold2z" => {
                let (e, l) = map::fold2z(
                    &p,
                    e,
                    &mut |p, e, k, v: &i64, w: &i64, mut l: Vec<Value>| {
                        l.push(json!([k, v, w]));
                        (cb_warn(p, e, 3, v + w), l)
                    },
                    &maps[u(1)],
                    &maps[u(2)],
                    Vec::new(),
                );
                (e, Value::Array(l))
            }
            "mfold2" => {
                let (e, l) = map::fold2(
                    &p,
                    e,
                    &mut |p, e, k, v: &i64, mut l: Vec<Value>| {
                        l.push(json!(["f", k, v]));
                        (cb_warn(p, e, 1, *v), l)
                    },
                    &mut |p, e, k, v: &i64, mut l: Vec<Value>| {
                        l.push(json!(["g", k, v]));
                        (cb_warn(p, e, 2, *v), l)
                    },
                    &mut |p, e, k, v: &i64, w: &i64, mut l: Vec<Value>| {
                        l.push(json!(["h", k, v, w]));
                        (cb_warn(p, e, 3, v + w), l)
                    },
                    &maps[u(1)],
                    &maps[u(2)],
                    Vec::new(),
                );
                (e, Value::Array(l))
            }
            "miter2" => {
                let tr = std::cell::RefCell::new(&mut trace);
                let e = map::iter2(
                    &p,
                    e,
                    &mut |p, e, k, v: &i64| {
                        tr.borrow_mut().push(json!(["f", k, v]));
                        cb_warn(p, e, 1, *v)
                    },
                    &mut |p, e, k, v: &i64| {
                        tr.borrow_mut().push(json!(["g", k, v]));
                        cb_warn(p, e, 2, *v)
                    },
                    &mut |p, e, k, v: &i64, w: &i64| {
                        tr.borrow_mut().push(json!(["h", k, v, w]));
                        cb_warn(p, e, 3, v + w)
                    },
                    &maps[u(1)],
                    &maps[u(2)],
                );
                (e, Value::Array(std::mem::take(&mut trace)))
            }
            "mfold2_sparse" => {
                let (e, l) = map::fold2_sparse(
                    &p,
                    e,
                    &mut |p, e, k, v: &i64, w: &i64, mut l: Vec<Value>| {
                        l.push(json!([k, v, w]));
                        (cb_warn(p, e, 3, v + w), l)
                    },
                    &maps[u(1)],
                    &maps[u(2)],
                    Vec::new(),
                );
                (e, Value::Array(l))
            }
            "miter2_sparse" => {
                let e = map::iter2_sparse(
                    &p,
                    e,
                    &mut |p, e, k, v: &i64, w: &i64| {
                        trace.push(json!([k, v, w]));
                        cb_warn(p, e, 3, v + w)
                    },
                    &maps[u(1)],
                    &maps[u(2)],
                );
                (e, Value::Array(std::mem::take(&mut trace)))
            }
            "mfind" => {
                let (e, v) = map::find_option(&p, e, &i(2), &maps[u(1)]);
                (e, opt(v))
            }
            "mfind_default" => {
                let (e, v) = map::find_default(&p, e, -1, &i(2), &maps[u(1)]);
                (e, json!(v))
            }
            "mfind_nl" => {
                let (e, v) = map::find_option_without_logs(&p, e, &i(2), &maps[u(1)]);
                (e, opt(v))
            }
            "mfind_default_nl" => {
                let (e, v) = map::find_default_without_logs(&p, e, -1, &i(2), &maps[u(1)]);
                (e, json!(v))
            }
            "mfold_restr" => {
                let (e, l) = map::fold_restriction(
                    &p,
                    e,
                    &mut |k, v: &i64, (e, mut l): (Errors, Vec<Value>)| {
                        l.push(json!([k, v]));
                        (cb_warn(&p, e, 4, *v), l)
                    },
                    &sets[u(1)],
                    &maps[u(2)],
                    Vec::new(),
                );
                (e, Value::Array(l))
            }
            "mfold_restr_missing" => {
                let (e, l) = map::fold_restriction_with_missing_associations(
                    &p,
                    e,
                    &mut |k, v: &i64, (e, mut l): (Errors, Vec<Value>)| {
                        l.push(json!([k, v]));
                        (cb_warn(&p, e, 4, *v), l)
                    },
                    &mut |k, (e, mut l): (Errors, Vec<Value>)| {
                        l.push(json!(k));
                        (cb_warn(&p, e, 5, *k), l)
                    },
                    &sets[u(1)],
                    &maps[u(2)],
                    Vec::new(),
                );
                (e, Value::Array(l))
            }
            "minfo" => {
                let m = &maps[u(1)];
                let mut fo = Vec::new();
                let one = map::filter_one(
                    &mut |k, v| {
                        fo.push(*k);
                        (k + v) % 4 == 0
                    },
                    m,
                );
                let folded = map::fold(
                    &mut |k, v, mut l: Vec<i64>| {
                        l.insert(0, k + v);
                        l
                    },
                    m,
                    Vec::new(),
                );
                let r = json!([
                    map_json(m),
                    map_shape(m),
                    map::min_elt(m).map_or(Value::Null, |(k, v)| json!([k, v])),
                    map::is_empty(m),
                    one.map_or(Value::Null, |(k, v)| json!([k, v])),
                    fo,
                    folded,
                    map_json(&map::mapi(&mut |k, v| k - v, m)),
                    map_json(&map::map(&mut |v| v * 2, m))
                ]);
                (e, r)
            }
            "mmem" => (e, json!(map::mem(&i(2), &maps[u(1)]))),
            "mcmp" => {
                let (x, y) = (&maps[u(1)], &maps[u(2)]);
                (
                    e,
                    json!([
                        map::compare(&mut |a, b| (a > b) as i64 - (a < b) as i64, x, y),
                        map::equal(&mut |a, b| a == b, x, y)
                    ]),
                )
            }
            "mjson" => {
                let j = map::to_json(
                    Some("k"),
                    None,
                    &mut |k| Json::Int(*k),
                    &mut |v| Json::Int(*v),
                    &maps[u(1)],
                );
                (e, serde_json::from_str(&j.to_compact_string()).unwrap())
            }
            "mofjson" => {
                let conv = |what: &'static str| {
                    move |j: &Json| match j {
                        Json::Int(k) => Ok(*k),
                        Json::Null => Err(Exn::NotFound),
                        _ => Err(Exn::Failure(what.into())),
                    }
                };
                let mut ck = conv("key");
                let mut cv = conv("value");
                match map::of_json(None, Some("v"), None, &mut ck, &mut cv, &to_json(&a[2])) {
                    Ok(m) => {
                        maps[u(1)] = m;
                        (e, Value::Null)
                    }
                    Err(x) => (e, json!(x.to_printexc())),
                }
            }
            "proj_map" => {
                let (e, m) = proj::proj_map(
                    &mut |k| k % 3,
                    &p,
                    e,
                    &7,
                    &mut |x, y| (x * 3 + y) % 1000,
                    &maps[u(2)],
                );
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "monadic_proj_map" => {
                let (e, m) = proj::monadic_proj_map(
                    &mut |p, e, k| (cb_warn(p, e, 6, *k), k % 4),
                    &p,
                    e,
                    &7,
                    &mut |p, e, x, y| (cb_warn(p, e, 7, *y), (x * 3 + y) % 1000),
                    &maps[u(2)],
                );
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "monadic_proj_map_i" => {
                let (e, m) = proj::monadic_proj_map_i(
                    &mut |p, e, k| (cb_warn(p, e, 6, *k), k % 4),
                    &p,
                    e,
                    &7,
                    &mut |p, e, x, k, y| (cb_warn(p, e, 7, *y), (x * 3 + y + k) % 1000),
                    &maps[u(2)],
                );
                maps[u(1)] = m;
                (e, Value::Null)
            }
            "proj_set" => {
                let (e, x) = proj::proj_set(&mut |k| k / 2, &p, e, &sets[u(2)]);
                sets[u(1)] = x;
                (e, Value::Null)
            }
            "monadic_proj_set" => {
                let (e, x) = proj::monadic_proj_set(
                    &mut |p, e, k| (cb_warn(p, e, 6, *k), k / 3),
                    &p,
                    e,
                    &sets[u(2)],
                );
                sets[u(1)] = x;
                (e, Value::Null)
            }
            name @ ("partition_set" | "monadic_partition_set") => {
                let (e, m) = if name == "partition_set" {
                    proj::partition_set(&mut |k| k % 3, &p, e, &sets[u(1)])
                } else {
                    proj::monadic_partition_set(
                        &mut |p, e, k| (cb_warn(p, e, 6, *k), k % 4),
                        &p,
                        e,
                        &sets[u(1)],
                    )
                };
                let r = m
                    .bindings()
                    .iter()
                    .map(|(k, s)| json!([k, set_json(s), set_shape(s)]))
                    .collect();
                (e, Value::Array(r))
            }
            "proj2" => {
                let (e, m) = proj2::proj2(
                    &p,
                    e,
                    &mut |k| k % 2,
                    &mut |k| k % 3,
                    &5,
                    &mut |_, _, x, y| (x * 2 + y) % 1000,
                    &maps[u(1)],
                );
                let r = m
                    .bindings()
                    .iter()
                    .map(|(k, s)| json!([k, map_json(s), map_shape(s)]))
                    .collect();
                (e, Value::Array(r))
            }
            "proj2_monadic" => {
                let (e, h, m) = proj2::proj2_monadic(
                    &p,
                    e,
                    0i64,
                    &mut |k| k % 2,
                    &mut |k| k % 3,
                    &5,
                    &mut |p, e, h, x, y| (cb_warn(p, e, 8, *y), h + 1, (x * 2 + y) % 1000),
                    &maps[u(1)],
                );
                let mut r = vec![json!(h)];
                r.extend(
                    m.bindings()
                        .iter()
                        .map(|(k, s)| json!([k, map_json(s), map_shape(s)])),
                );
                (e, Value::Array(r))
            }
            other => panic!("op {other}"),
        };
        s.error = e;
        results.push(json!([r, s.error_count()]));
    }
    (results, s.finish(), fixed)
}

#[test]
fn map_wrapper_int_setmap() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn_path(oracle_client::patched_or_named("oracle_toolset", "UB-46")).unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0x5E7_3A9);
    for case in 0..cases(20) {
        let mut ops = gen_ops(&mut g, 1000);
        // drop the ops reaching the fixed code (UB-18, UB-8) until none is left
        loop {
            let fixed = run(&ops).2;
            if fixed.is_empty() {
                break;
            }
            ops = ops.into_iter().enumerate().filter(|(i, _)| !fixed.contains(i)).map(|(_, o)| o).collect();
        }
        let exp = o
            .call(&json!({"cmd":"setmap","ops":ops}))
            .unwrap_or_else(|e| panic!("{e}"));
        let (results, rest, _) = run(&ops);
        compare(&format!("setmap case {case}"), &ops, &exp, &results, &rest);
    }
}
