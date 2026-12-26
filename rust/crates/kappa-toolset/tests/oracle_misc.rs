//! Working_list, Union_find, Graphs, Hash, Dictionary, Misc_sa and
//! Tools_kasa vs the OCaml oracle (dev/oracle/oracle_toolset.ml, commands
//! "wl", "uf", "ufq", "graph", "hash", "dict", "misc"): random op
//! sequences including the error paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{cases, compare, esc_bytes, Session, SplitMix};
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::set_trace;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::union_find::UnionFind;
use kappa_toolset::{graphs, hash, misc_sa, tools_kasa, working_list};
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};
use std::rc::Rc;

fn cb_warn(p: &Parameters, e: Errors, line: i64, v: i64) -> Errors {
    if v % 3 == 0 {
        warn(p, e, ("test", line), "cb", Exn::Exit, ()).0
    } else {
        e
    }
}

fn ints(v: &Value) -> Vec<i64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap())
        .collect()
}

/// run `f` on every op of a session, like the oracle's `session_ops`
fn session(
    ops: &[Value],
    mut f: impl FnMut(&Parameters, &mut Errors, &[Value]) -> Result<Value, Exn>,
) -> (Vec<Value>, Value) {
    let mut s = Session::new();
    let p = s.p.clone();
    let mut results = Vec::new();
    for op in ops {
        let mut e = s.error.clone();
        // an op that raises keeps the error log from before it
        let r = match f(&p, &mut e, op.as_array().unwrap()) {
            Ok(r) => {
                s.error = e;
                r
            }
            Err(x) => json!(["exn", x.to_printexc()]),
        };
        results.push(json!([r, s.error_count()]));
    }
    (results, s.finish())
}

fn check(
    cmd: &str,
    seed: u64,
    full: usize,
    gen: impl Fn(&mut SplitMix) -> Vec<Value>,
    run: impl Fn(&[Value]) -> (Vec<Value>, Value),
) {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn_path(oracle_client::patched_or_named("oracle_toolset", "UB-50")).unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(seed);
    for case in 0..cases(full) {
        let ops = gen(&mut g);
        let exp = o
            .call(&json!({"cmd": cmd, "ops": ops}))
            .unwrap_or_else(|e| panic!("{e}"));
        let (results, rest) = run(&ops);
        compare(&format!("{cmd} case {case}"), &ops, &exp, &results, &rest);
    }
}

/// a size / node id for which `Array.make` raises at once
/// (`Invalid_argument "Array.make"` or `Out_of_memory`)
fn huge(g: &mut SplitMix) -> i64 {
    use kappa_toolset::int_storage::MAX_ARRAY_LENGTH;
    match g.below(4) {
        0 => MAX_ARRAY_LENGTH,
        1 => MAX_ARRAY_LENGTH - 1,
        2 => g.range(1 << 48, MAX_ARRAY_LENGTH - 2),
        _ => (1 << 62) - 1,
    }
}

// ---------------------------------------------------------------- wl

fn gen_wl(g: &mut SplitMix) -> Vec<Value> {
    (0..1000)
        .map(|_| match g.below(10) {
            0..=4 => json!(["push", g.range(0, 20)]),
            5..=7 => json!(["pop"]),
            8 => {
                let n = ["fold", "is_empty", "print"][g.below(3) as usize];
                json!([n])
            }
            _ => json!(["pop"]),
        })
        .collect()
}

fn run_wl(ops: &[Value]) -> (Vec<Value>, Value) {
    let mut wl = working_list::empty();
    session(ops, |p, error, op| {
        Ok(match op[0].as_str().unwrap() {
            "push" => {
                let (e, w) = working_list::push(
                    p,
                    error.clone(),
                    op[1].as_i64().unwrap(),
                    std::mem::take(&mut wl),
                );
                *error = e;
                wl = w;
                Value::Null
            }
            "pop" => {
                let (e, (x, w)) = working_list::pop(p, error.clone(), std::mem::take(&mut wl));
                *error = e;
                wl = w;
                x.map_or(Value::Null, |x| json!(x))
            }
            "fold" => json!(working_list::fold_left(
                &mut |mut l: Vec<i64>, x| {
                    l.push(x);
                    l
                },
                Vec::new(),
                &wl
            )),
            "is_empty" => json!(working_list::is_empty(&wl)),
            "print" => {
                working_list::print_wl(p, &wl);
                Value::Null
            }
            o => panic!("{o}"),
        })
    })
}

#[test]
fn working_list_matches() {
    check("wl", 11, 10, gen_wl, run_wl);
}

// ---------------------------------------------------------------- uf

fn gen_uf(g: &mut SplitMix) -> Vec<Value> {
    let mut ops = vec![json!(["create", g.range(-1, 15)])];
    while ops.len() < 1000 {
        ops.push(match g.below(10) {
            0..=4 => {
                let n = g.below(5);
                let l: Vec<i64> = (0..n).map(|_| g.range(-2, 20)).collect();
                json!(["union_list", l])
            }
            5..=7 => json!(["rep", g.range(-2, 20)]),
            8 => json!(["iter"]),
            _ => json!([
                "create",
                if g.below(10) == 0 {
                    huge(g)
                } else {
                    g.range(-1, 15)
                }
            ]),
        });
    }
    ops
}

fn run_uf<S: Storage<Key = i64, Dimension = i64>>(ops: &[Value]) -> (Vec<Value>, Value) {
    let mut t: Option<S::T<i64>> = None;
    session(ops, |p, error, op| {
        Ok(match op[0].as_str().unwrap() {
            "create" => {
                let (e, u) = UnionFind::<S>::create(p, error.clone(), op[1].as_i64().unwrap())?;
                *error = e;
                t = Some(u);
                Value::Null
            }
            "union_list" => {
                let (e, u) = UnionFind::<S>::union_list(
                    p,
                    error.clone(),
                    t.clone().unwrap(),
                    &ints(&op[1]),
                )?;
                *error = e;
                t = Some(u);
                Value::Null
            }
            "rep" => {
                let (e, u, r) = UnionFind::<S>::get_representent(
                    p,
                    error.clone(),
                    op[1].as_i64().unwrap(),
                    t.clone().unwrap(),
                )?;
                *error = e;
                t = Some(u);
                json!(r)
            }
            "iter" => {
                let mut l = Vec::new();
                let e = UnionFind::<S>::iteri(
                    p,
                    error.clone(),
                    &mut |_, e, k, v| {
                        l.push(json!([k, v]));
                        Ok(e)
                    },
                    t.as_ref().unwrap(),
                )?;
                *error = e;
                Value::Array(l)
            }
            o => panic!("{o}"),
        })
    })
}

#[test]
fn union_find_nearly_inf() {
    check("uf", 12, 10, gen_uf, run_uf::<NearlyInfImperatif>);
}

#[test]
fn union_find_quick_nearly_inf() {
    check("ufq", 13, 10, gen_uf, run_uf::<QuickNearlyInfImperatif>);
}

// ---------------------------------------------------------------- graphs

fn gen_graph(g: &mut SplitMix) -> Vec<Value> {
    (0..100)
        .map(|_| {
            let n = g.range(0, 12);
            let nodes: Vec<i64> = (0..g.below(n as u64 + 2))
                .map(|_| match g.below(60) {
                    0 | 1 => -1,
                    2 => huge(g),
                    _ => g.range(0, n),
                })
                .collect();
            let m = g.below(3 * (n as u64 + 1));
            let edges: Vec<Value> = (0..m)
                .map(|_| {
                    let a = if g.below(40) == 0 {
                        g.range(-1, n + 3)
                    } else {
                        g.range(0, n)
                    };
                    // (no huge target: Tarjan would then expand a
                    // Nearly_inf array up to it, a real out-of-memory)
                    let b = if g.below(30) == 0 {
                        g.range(-1, n + 3)
                    } else {
                        g.range(0, n)
                    };
                    json!([a, g.range(0, 9), b])
                })
                .collect();
            json!([
                if g.below(2) == 0 { "bridges" } else { "scc" },
                nodes,
                edges,
                g.below(4) == 0
            ])
        })
        .collect()
}

fn run_graph(ops: &[Value]) -> (Vec<Value>, Value) {
    session(ops, |p, error, op| {
        let p = set_trace(p, op[3].as_bool().unwrap());
        let nodes = ints(&op[1]);
        let edges: Vec<(i64, i64, i64)> = op[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e[0].as_i64().unwrap(),
                    e[1].as_i64().unwrap(),
                    e[2].as_i64().unwrap(),
                )
            })
            .collect();
        let (e, gr) = graphs::create(&p, error.clone(), &mut |i| format!("n{i}"), &nodes, &edges)?;
        match op[0].as_str().unwrap() {
            "bridges" => {
                let (e, low, pre, on_stack, scc, bridges) = graphs::add_bridges(
                    None,
                    None,
                    None,
                    None,
                    &mut |(a, l, b), mut acc: Vec<Value>| {
                        acc.push(json!([a, l, b]));
                        acc
                    },
                    &p,
                    e,
                    &mut |s: &String| s.clone(),
                    &mut |l: &i64| l.to_string(),
                    &gr,
                    Vec::new(),
                )?;
                let d = |a: &graphs::NodeArray<i64>| {
                    graphs::Nodearray::dimension(&p, e.clone(), a).map(|x| x.1)
                };
                let dims = json!([
                    d(&low)?,
                    d(&pre)?,
                    d(&scc)?,
                    graphs::Nodearray::dimension(&p, e.clone(), &on_stack)?.1
                ]);
                *error = e;
                Ok(json!([bridges, dims]))
            }
            _ => {
                let (e, _, _, _, scc) =
                    graphs::compute_scc(None, None, None, &p, e, &mut |s: &String| s.clone(), &gr)?;
                *error = e;
                Ok(json!(scc))
            }
        }
    })
}

#[test]
fn graphs_matches() {
    check("graph", 14, 10, gen_graph, run_graph);
}

// ---------------------------------------------------------------- hash

fn gen_hash(g: &mut SplitMix) -> Vec<Value> {
    (0..1000)
        .map(|_| match g.below(10) {
            0..=2 => json!(["add", g.range(0, 10), g.range(0, 9), g.range(0, 5)]),
            3 => json!(["overwrite", g.range(0, 10), g.range(0, 9), g.range(0, 5)]),
            4 => json!([
                "add_or_overwrite",
                g.range(0, 10),
                g.range(0, 9),
                g.range(0, 5)
            ]),
            5..=6 => json!(["find", g.range(0, 12)]),
            7 => json!(["find_nl", g.range(0, 12)]),
            8 => json!(["iter"]),
            _ => json!(["fold"]),
        })
        .collect()
}

fn run_hash(ops: &[Value]) -> (Vec<Value>, Value) {
    let mut h: hash::Hash<i64, i64> = hash::create(0);
    session(ops, |p, error, op| {
        Ok({
            let i = |k: usize| op[k].as_i64().unwrap();
            let opt = |x: Option<(i64, i64)>| x.map_or(Value::Null, |(i, a)| json!([i, a]));
            match op[0].as_str().unwrap() {
                n @ ("add" | "overwrite" | "add_or_overwrite") => {
                    let f = match n {
                        "add" => hash::add::<i64, i64>,
                        "overwrite" => hash::overwrite::<i64, i64>,
                        _ => hash::add_or_overwrite::<i64, i64>,
                    };
                    let (e, x) = f(p, error.clone(), i(1), i(2), i(3), &h);
                    *error = e;
                    h = x;
                    Value::Null
                }
                "find" => {
                    let (e, x) = hash::find_option(p, error.clone(), &i(1), &h);
                    *error = e;
                    opt(x)
                }
                "find_nl" => {
                    let (e, x) = hash::find_option_without_logs(p, error.clone(), &i(1), &h);
                    *error = e;
                    opt(x)
                }
                "iter" => {
                    let mut l = Vec::new();
                    hash::iter(&mut |k, a, i| l.push(json!([k, a, i])), &h);
                    Value::Array(l)
                }
                "fold" => {
                    let l = hash::fold(
                        &mut |k, a, i, mut l: Vec<Value>| {
                            l.push(json!([k, a, i]));
                            l
                        },
                        &h,
                        Vec::new(),
                    );
                    Value::Array(l)
                }
                o => panic!("{o}"),
            }
        })
    })
}

#[test]
fn hash_matches() {
    check("hash", 15, 10, gen_hash, run_hash);
}

// ---------------------------------------------------------------- dict

fn gen_dict(g: &mut SplitMix) -> Vec<Value> {
    let s = |g: &mut SplitMix| ["a", "b", "c"][g.below(3) as usize];
    (0..1000)
        .map(|_| match g.below(16) {
            0 => json!(["member", g.range(0, 12)]),
            1..=3 => json!(["allocate", g.range(0, 12), s(g)]),
            4 => json!(["allocate_last", g.range(0, 12)]),
            5 => json!(["allocate_uniquely", g.range(0, 12), s(g)]),
            6 => json!(["allocate_uniquely_last", g.range(0, 12)]),
            7 => json!(["allocate_bool", g.range(0, 12), s(g)]),
            8 => json!(["unsafe_allocate", g.range(0, 12), s(g)]),
            9..=10 => json!(["translate", g.range(-2, 15)]),
            11 => json!(["stabilize"]),
            12 => json!(["iter"]),
            13 => json!(["last_entry"]),
            _ => json!(["fold"]),
        })
        .collect()
}

type Dic = Dictionary<i64, Rc<String>, i64>;

fn run_dict(ops: &[Value]) -> (Vec<Value>, Value) {
    let mut d: Dic = Dictionary::init();
    let mut last: Rc<String> = Rc::new(String::new());
    let cmp = |a: &Rc<String>, b: &Rc<String>| match a.cmp(b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    session(ops, |p, error, op| {
        Ok({
            let i = |k: usize| op[k].as_i64().unwrap();
            let name = op[0].as_str().unwrap();
            let asso = |k: usize| Rc::new(op[k].as_str().unwrap().to_string());
            match name {
                "member" => {
                    let (e, b) = Dic::member(p, error.clone(), &i(1), &d);
                    *error = e;
                    json!(b)
                }
                "allocate" | "allocate_last" | "allocate_uniquely" | "allocate_uniquely_last" => {
                    let a = if name.ends_with("_last") {
                        last.clone()
                    } else {
                        asso(2)
                    };
                    let f = if name.starts_with("allocate_uniquely") {
                        Dic::allocate_uniquely
                    } else {
                        Dic::allocate
                    };
                    let (e, r) = f(
                        p,
                        error.clone(),
                        &mut |x, y| cmp(x, y),
                        i(1),
                        a,
                        &mut |k| 2 * k,
                        &d,
                    );
                    *error = e;
                    match r {
                        None => Value::Null,
                        Some((k, a, b, d2)) => {
                            d = d2;
                            last = a.clone();
                            json!([k, a.as_str(), b])
                        }
                    }
                }
                "allocate_bool" => {
                    let (e, (b, r)) = Dic::allocate_bool(
                        p,
                        error.clone(),
                        &mut |x, y| cmp(x, y),
                        i(1),
                        asso(2),
                        &mut |k| 2 * k,
                        &d,
                    );
                    *error = e;
                    match r {
                        None => json!([b, null]),
                        Some((k, a, b2, d2)) => {
                            d = d2;
                            last = a.clone();
                            json!([b, [k, a.as_str(), b2]])
                        }
                    }
                }
                "unsafe_allocate" => {
                    let (e, (k, a, b, d2)) =
                        Dic::unsafe_allocate(p, error.clone(), i(1), asso(2), &mut |k| 2 * k, &d);
                    *error = e;
                    d = d2;
                    last = a.clone();
                    json!([k, a.as_str(), b])
                }
                "translate" => {
                    let (e, r) = Dic::translate(p, error.clone(), i(1), &d);
                    *error = e;
                    r.map_or(Value::Null, |(v, a, b)| json!([v, a.as_str(), b]))
                }
                "stabilize" => {
                    d = Dic::stabilize(&d);
                    Value::Null
                }
                "iter" => {
                    let mut l = Vec::new();
                    let e = Dic::iter(
                        p,
                        error.clone(),
                        &mut |_, e, k, v, a, b| {
                            l.push(json!([k, v, a.as_str(), b]));
                            e
                        },
                        &d,
                    );
                    *error = e;
                    Value::Array(l)
                }
                "last_entry" => {
                    let (e, k) = Dic::last_entry(p, error.clone(), &d);
                    *error = e;
                    json!(k)
                }
                "fold" => {
                    let l = Dic::fold(
                        &mut |v, (a, b), k, mut l: Vec<Value>| {
                            l.push(json!([v, a.as_str(), b, k]));
                            l
                        },
                        &d,
                        Vec::new(),
                    );
                    Value::Array(l)
                }
                o => panic!("{o}"),
            }
        })
    })
}

#[test]
fn dictionary_matches() {
    check("dict", 16, 10, gen_dict, run_dict);
}

// ---------------------------------------------------------------- misc

fn gen_list(g: &mut SplitMix, n: u64, lo: i64, hi: i64, sorted: bool) -> Vec<i64> {
    let mut l: Vec<i64> = (0..g.below(n)).map(|_| g.range(lo, hi)).collect();
    if sorted {
        l.sort();
    }
    l
}

fn gen_misc(g: &mut SplitMix) -> Vec<Value> {
    let strs = [
        "", "a\"b", "x\\y", "a.b-c d", "\"\"\\", "plain", "f(x)", "a\nb",
    ];
    (0..300)
        .map(|_| match g.below(11) {
            0 => json!([
                "inter_list",
                gen_list(g, 8, 0, 10, true),
                gen_list(g, 8, 0, 10, true)
            ]),
            1 => json!(["list_0_n", g.range(-2, 10)]),
            2 => json!([
                "list_minus",
                gen_list(g, 8, 0, 4, false),
                gen_list(g, 5, 0, 4, false)
            ]),
            3 => {
                let a: Vec<Value> = (0..g.below(6))
                    .map(|_| {
                        if g.below(3) == 0 {
                            Value::Null
                        } else {
                            json!(g.range(0, 9))
                        }
                    })
                    .collect();
                json!(["fetch_array", g.range(-2, 7), a])
            }
            4 => json!(["sorted_parts", g.range(0, 4), gen_list(g, 6, 0, 5, false)]),
            5 => {
                let l: Vec<Value> = (0..g.below(8))
                    .map(|_| json!([g.range(0, 4), g.range(0, 20)]))
                    .collect();
                json!(["sort_list", l])
            }
            6 => json!(["escape", strs[g.below(strs.len() as u64) as usize]]),
            7 => json!(["dot_id", strs[g.below(strs.len() as u64) as usize]]),
            8 => json!([
                "print_comma",
                g.below(2) == 0,
                strs[g.below(strs.len() as u64) as usize]
            ]),
            9 => json!([
                "trace",
                g.below(2) == 0,
                strs[g.below(strs.len() as u64) as usize]
            ]),
            _ => json!(["array_of_list", gen_list(g, 10, 0, 9, false)]),
        })
        .collect()
}

fn run_misc(ops: &[Value]) -> (Vec<Value>, Value) {
    session(ops, |p, error, op| {
        Ok({
            let s = |k: usize| op[k].as_str().unwrap().to_string();
            match op[0].as_str().unwrap() {
                "inter_list" => json!(misc_sa::inter_list(
                    &mut |a: &i64, b: &i64| a.cmp(b),
                    &ints(&op[1]),
                    &ints(&op[2])
                )),
                "list_0_n" => json!(misc_sa::list_0_n(op[1].as_i64().unwrap())),
                "list_minus" => json!(misc_sa::list_minus(&ints(&op[1]), &ints(&op[2]))),
                "fetch_array" => {
                    let a: Vec<Option<i64>> = op[2]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_i64())
                        .collect();
                    json!(misc_sa::fetch_array(op[1].as_i64().unwrap(), &a, -7))
                }
                "sorted_parts" => json!(tools_kasa::sorted_parts_of_list(
                    op[1].as_i64().unwrap(),
                    &ints(&op[2])
                )),
                "sort_list" => {
                    let l: Vec<(i64, i64)> = op[1]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| (x[0].as_i64().unwrap(), x[1].as_i64().unwrap()))
                        .collect();
                    let (e, l) = tools_kasa::sort_list(
                        &mut |p: &Parameters, e, (a, b): &(i64, i64)| (cb_warn(p, e, 9, *b), *a),
                        p,
                        error.clone(),
                        &l,
                    );
                    *error = e;
                    json!(l.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>())
                }
                "escape" => json!(esc_bytes(&ocaml_compat::ostr::to_bytes(
                    &tools_kasa::escape_label_in_dot(&s(1))
                ))),
                "dot_id" => {
                    let ((), r) = tools_kasa::make_id_compatible_with_dot_format(p, (), &s(1));
                    json!(esc_bytes(&ocaml_compat::ostr::to_bytes(&r)))
                }
                "print_comma" => {
                    misc_sa::print_comma(p, op[1].as_bool().unwrap(), &s(2));
                    Value::Null
                }
                "trace" => {
                    let p = set_trace(p, op[1].as_bool().unwrap());
                    misc_sa::trace(&p, || s(2));
                    Value::Null
                }
                "array_of_list" => {
                    let l = ints(&op[1]);
                    let (e, a) = misc_sa::array_of_list(
                        &mut |p, e, n| NearlyInfImperatif::create::<i64>(p, e, n),
                        &mut |p, e, k, t: &i64, a| NearlyInfImperatif::set(p, e, k, *t, a),
                        p,
                        error.clone(),
                        &l,
                    )?;
                    let (e, l) = NearlyInfImperatif::fold(
                        p,
                        e,
                        &mut |_, e, k, v, mut l: Vec<Value>| {
                            l.push(json!([k, v]));
                            Ok((e, l))
                        },
                        &a,
                        Vec::new(),
                    )?;
                    *error = e;
                    Value::Array(l)
                }
                o => panic!("{o}"),
            }
        })
    })
}

#[test]
fn misc_matches() {
    check("misc", 17, 10, gen_misc, run_misc);
}
