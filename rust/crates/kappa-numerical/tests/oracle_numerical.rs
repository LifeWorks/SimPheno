//! Differential test of the counters numerical domains (Phase 8c1:
//! `kappa_numerical::{mat_inter::MatInt, octo::Octo, non_rel::NonRel}`)
//! against the oracle `oracle_kasa_numerical`
//! (dev/oracle/oracle_kasa_numerical.ml; its header documents the
//! requests): random operation sequences, the same on both sides,
//! comparing the result of every operation, the bytes written on
//! stdout / stderr and the final error log.
//!
//! `KAPPA_NUM_SEED` (default 1), `KAPPA_NUM_N` (sequences per domain,
//! default 30), `KAPPA_NUM_LEN` (operations per sequence, default 25),
//! `KAPPA_NUM_DOMAINS` (default "mi,oct,nr").

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_logging::loggers::flush_logger;
use kappa_numerical::counters_domain_type::ComparisonOp;
use kappa_numerical::fraction::{string_of, FFraction, Fraction};
use kappa_numerical::mat_inter::{MatInt, MatInter, MatProd};
use kappa_numerical::non_rel::NonRel;
use kappa_numerical::occu1::{string_of_trans, Trans};
use kappa_numerical::octo::Octo;
use kappa_params::config;
use kappa_params::exception::catch;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::remanent_parameters::{get_logger, get_parameters};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use ocaml_compat::stdio;
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};

fn flush_std() {
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
}

fn ostr(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> i64 {
        (self.next() % n) as i64
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64)
    }
}

fn gen_var(r: &mut Rng) -> Value {
    match r.below(10) {
        0..=4 => json!(["C", r.below(4)]),
        5..=7 => json!(["B", r.below(3), r.below(2)]),
        8 => json!(["S", r.below(3)]),
        _ => json!(["A"]),
    }
}

fn gen_vars(r: &mut Rng, max: u64) -> Value {
    let n = r.below(max + 1);
    Value::Array((0..n).map(|_| gen_var(r)).collect())
}

fn gen_ops(r: &mut Rng, len: usize) -> Vec<Value> {
    let mut ops = Vec::new();
    let mut nregs: i64 = 0;
    let reg = |r: &mut Rng, nregs: i64| if nregs == 0 { 0 } else { r.below(nregs as u64) };
    for _ in 0..len {
        let op = if nregs == 0 {
            if r.below(2) == 0 {
                json!(["create"])
            } else {
                json!(["compt", gen_vars(r, 4)])
            }
        } else {
            match r.below(20) {
                0 => json!(["create"]),
                1 | 2 => json!(["compt", gen_vars(r, 4)]),
                3 => json!(["copy", reg(r, nregs)]),
                4 | 5 => json!(["push", reg(r, nregs), gen_var(r), r.range(-3, 3), if r.below(6) == 0 { r.range(1, 3) } else { 1 }]),
                6 | 7 => {
                    let n = r.range(1, 3);
                    let l: Vec<Value> = (0..n)
                        .map(|_| {
                            let o = ["<=", "<", ">", ">=", "="][r.below(5) as usize];
                            json!([gen_var(r), o, r.range(-2, 6)])
                        })
                        .collect();
                    json!(["guard", reg(r, nregs), l])
                }
                8 => json!(["union", reg(r, nregs), reg(r, nregs)]),
                9 => json!(["merge", reg(r, nregs), reg(r, nregs)]),
                10 => json!(["widen", reg(r, nregs), reg(r, nregs)]),
                11 => json!(["union_incr", reg(r, nregs), reg(r, nregs)]),
                12 => json!(["solve_all", reg(r, nregs)]),
                13 => json!(["solve_inf", reg(r, nregs), gen_vars(r, 3)]),
                14 => json!(["plonge", reg(r, nregs), gen_vars(r, 3)]),
                15 => json!(["abstract_away", reg(r, nregs), gen_vars(r, 2)]),
                16 => json!(["interval", reg(r, nregs), gen_var(r)]),
                17 => json!(["string", reg(r, nregs), gen_var(r)]),
                18 => {
                    let name = ["is_vide", "is_infinite", "list_var"][r.below(3) as usize];
                    json!([name, reg(r, nregs), gen_var(r)])
                }
                _ => json!(["affiche", reg(r, nregs)]),
            }
        };
        // `list_var` takes no variable
        let op = if op[0] == "list_var" { json!(["list_var", op[1]]) } else { op };
        if matches!(
            op[0].as_str().unwrap(),
            "create" | "compt" | "copy" | "push" | "guard" | "union" | "merge" | "widen" | "union_incr"
                | "solve_all" | "solve_inf" | "plonge" | "abstract_away"
        ) {
            nregs += 1;
        }
        ops.push(op);
    }
    ops
}

fn var_of(j: &Value) -> Trans {
    let a = j.as_array().unwrap();
    let i = |k: usize| a[k].as_i64().unwrap();
    match a[0].as_str().unwrap() {
        "B" => Trans::Bool(i(1), i(2)),
        "S" => Trans::Site(i(1)),
        "C" => Trans::Counter(i(1)),
        _ => Trans::AffineCst,
    }
}

fn vars_of(j: &Value) -> Vec<Trans> {
    j.as_array().unwrap().iter().map(var_of).collect()
}

fn op_of(s: &str) -> ComparisonOp {
    match s {
        "<=" => ComparisonOp::Lteq,
        "<" => ComparisonOp::Lt,
        ">" => ComparisonOp::Gt,
        ">=" => ComparisonOp::Gteq,
        _ => ComparisonOp::Eq,
    }
}

fn string_of_ff(f: FFraction) -> String {
    match f {
        FFraction::Frac(f) => string_of(f),
        FFraction::Infinity => "+oo".into(),
        FFraction::Minfinity => "-oo".into(),
        FFraction::Unknown => "?".into(),
    }
}

/// `Matrices.merge` does not terminate (UB-117) when the rows of its first
/// matrix are exhausted while the current row of the second has no pivot:
/// such merges answer "loop" (as the oracle does)
fn merge_loops(m: &MatProd, m2: &MatProd) -> bool {
    let (a, b) = (m.mat.0.borrow(), m2.mat.0.borrow());
    let (n1, n2) = (a.n_ligne(), b.n_ligne());
    let (mut k1, mut k2) = (1, 1);
    loop {
        if k2 > n2 && k1 > n1 {
            return false;
        }
        let avant = match (a.pivot_r(k1).ok(), b.pivot_r(k2).ok()) {
            (None, None) => true,
            (None, _) => false,
            (_, None) => true,
            (Some(x), Some(y)) => kappa_numerical::occu1::po(&x, &y),
        };
        if avant {
            if k1 > n1 {
                return true;
            }
            k1 += 1;
        } else {
            k2 += 1;
        }
    }
}

fn run_domain<M: MatInter>(
    p: &Parameters,
    error: &mut Errors,
    ops: &[Value],
    loops: &dyn Fn(&M::Prod, &M::Prod) -> bool,
) -> Vec<Value> {
    let mut regs: Vec<M::Prod> = Vec::new();
    let mut res = Vec::new();
    for op in ops {
        let a = op.as_array().unwrap();
        let s = catch(|| {
            let reg = |j: &Value| -> M::Prod {
                let i = j.as_i64().unwrap() as usize;
                match regs.get(i) {
                    Some(x) => x.clone(),
                    None => kappa_params::exception::raise(kappa_params::exn::Exn::InvalidArgument(
                        "index out of bounds".into(),
                    )),
                }
            };
            let mut out: Option<Option<M::Prod>> = None;
            let mut suffix = String::new();
            let mut text = String::new();
            let e0 = error.clone();
            let mut set_e = |e: Errors| *error = e;
            match a[0].as_str().unwrap() {
                "create" => out = Some(Some(M::create(p, 10))),
                "compt" => {
                    let (e, x) = M::compt_of_var_list(p, e0, &vars_of(&a[1]));
                    set_e(e);
                    out = Some(Some(x));
                }
                "copy" => {
                    let (e, x) = M::copy(p, e0, &reg(&a[1]));
                    set_e(e);
                    out = Some(Some(x));
                }
                "solve_all" => {
                    let (e, x) = M::solve_all(p, e0, &reg(&a[1]));
                    set_e(e);
                    out = Some(x);
                }
                "push" => {
                    let f = Fraction { num: a[3].as_i64().unwrap(), den: a[4].as_i64().unwrap() };
                    let (e, x) = M::push(p, e0, &reg(&a[1]), var_of(&a[2]), f);
                    set_e(e);
                    out = Some(Some(x));
                }
                "guard" => {
                    let l: Vec<(Trans, ComparisonOp, i64)> = a[2]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|t| (var_of(&t[0]), op_of(t[1].as_str().unwrap()), t[2].as_i64().unwrap()))
                        .collect();
                    let (e, x) = M::guard(p, e0, &reg(&a[1]), &l);
                    set_e(e);
                    out = Some(x);
                }
                "union" => {
                    let (r1, r2) = (reg(&a[1]), reg(&a[2]));
                    let (e, x) = M::union(p, e0, &r1, &r2);
                    set_e(e);
                    out = Some(Some(x));
                }
                "merge" if loops(&reg(&a[1]), &reg(&a[2])) => {
                    text = "loop".into();
                }
                "merge" => {
                    let (r1, r2) = (reg(&a[1]), reg(&a[2]));
                    let (e, x) = M::merge(p, e0, &r1, &r2);
                    set_e(e);
                    out = Some(x);
                }
                "widen" | "union_incr" => {
                    let (r1, r2) = (reg(&a[1]), reg(&a[2]));
                    let (e, (x, b)) = if a[0] == "widen" {
                        M::widen(p, e0, &r1, &r2)
                    } else {
                        M::union_incr(p, e0, &r1, &r2)
                    };
                    set_e(e);
                    out = Some(Some(x));
                    suffix = format!(" {b}");
                }
                "solve_inf" => {
                    let (e, x) = M::solve_inf(p, e0, &reg(&a[1]), &vars_of(&a[2]));
                    set_e(e);
                    out = Some(x);
                }
                "plonge" => {
                    let (e, x) = M::plonge(p, e0, &reg(&a[1]), &vars_of(&a[2]));
                    set_e(e);
                    out = Some(Some(x));
                }
                "abstract_away" => {
                    let (e, x) = M::abstract_away(p, e0, &reg(&a[1]), &vars_of(&a[2]));
                    set_e(e);
                    out = Some(Some(x));
                }
                "interval" => {
                    let (e, x) = M::interval_of_pro(p, e0, &reg(&a[1]), var_of(&a[2]));
                    set_e(e);
                    text = match x {
                        None => "none".into(),
                        Some((a, b)) => format!("{} {}", string_of_ff(a), string_of_ff(b)),
                    };
                }
                "string" => {
                    let (e, s) = M::string_of_pro(p, e0, &reg(&a[1]), var_of(&a[2]));
                    set_e(e);
                    text = s;
                }
                "is_vide" => text = M::is_vide(&reg(&a[1]), var_of(&a[2])).to_string(),
                "is_infinite" => text = M::is_infinite(&reg(&a[1]), var_of(&a[2])).to_string(),
                "list_var" => {
                    text = M::list_var(p, &reg(&a[1])).iter().map(string_of_trans).collect::<Vec<_>>().join(",")
                }
                "affiche" => {
                    let e = M::affiche_mat(p, e0, &reg(&a[1]));
                    set_e(e);
                    text = "ok".into();
                }
                _ => panic!("bad op"),
            }
            (out, suffix, text)
        });
        let s = match s {
            Ok((Some(Some(x)), suffix, _)) => {
                regs.push(x);
                format!("r{}{}", regs.len() - 1, suffix)
            }
            Ok((Some(None), _, _)) => "none".into(),
            Ok((None, _, text)) => text,
            Err(e) => format!("exn: {}", e.to_printexc()),
        };
        flush_logger(get_logger(p));
        flush_std();
        res.push(Value::String(s));
    }
    res
}

fn rust_num(domain: &str, trace: bool, ops: &[Value]) -> Value {
    config::update(|c| c.trace = trace);
    let p = get_parameters(None, CalledFrom::KaSa).unwrap();
    let mut error = ewp::empty_exceptions_caught_and_uncaught();
    flush_std();
    stdio::capture(true);
    let results = match domain {
        "oct" => run_domain::<Octo>(&p, &mut error, ops, &|_, _| false),
        "nr" => run_domain::<NonRel>(&p, &mut error, ops, &|_, _| false),
        _ => run_domain::<MatInt>(&p, &mut error, ops, &merge_loops),
    };
    flush_std();
    let (out, err) = stdio::capture(false).unwrap();
    let j: Value = serde_json::from_str(&ewp::to_json(&error).to_compact_string()).unwrap();
    json!({"results": results, "out": ostr(&out), "err": ostr(&err), "errors": j})
}

fn env(name: &str, d: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| d.to_string())
}

#[test]
fn numerical_vs_oracle_kasa_numerical() {
    // the oracle (KaSa's parameters) writes output/profiling.html in the
    // current directory: work outside the source tree
    let dir = std::env::var("KAPPA_NUM_OUT")
        .map_or_else(|_| std::env::temp_dir().join("kappa-numerical-oracle"), std::path::PathBuf::from);
    std::fs::create_dir_all(dir.join("output")).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    let mut oracle = match Oracle::spawn_named("oracle_kasa_numerical") {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let seed: u64 = env("KAPPA_NUM_SEED", "1").parse().unwrap();
    let n: u64 = env("KAPPA_NUM_N", "30").parse().unwrap();
    let len: usize = env("KAPPA_NUM_LEN", "25").parse().unwrap();
    let domains = env("KAPPA_NUM_DOMAINS", "mi,oct,nr");
    let (mut runs, mut failures) = (0, 0);
    for domain in domains.split(',') {
        for k in 0..n {
            let s = seed.wrapping_mul(1_000_003).wrapping_add(k).wrapping_mul(2_654_435_761) | 1;
            let mut r = Rng(s);
            let trace = r.below(4) == 0;
            let ops = gen_ops(&mut r, len);
            let req = json!({"cmd": "num", "domain": domain, "trace": trace, "ops": ops});
            let verbose = std::env::var("KAPPA_NUM_VERBOSE").is_ok();
            if verbose {
                eprintln!("start {domain} k {k}");
            }
            let o = oracle.call(&req).unwrap();
            if verbose {
                eprintln!("oracle done {domain} k {k}");
            }
            let rs = rust_num(domain, trace, &ops);
            if verbose {
                eprintln!("rust done {domain} k {k}");
            }
            runs += 1;
            if o != rs {
                failures += 1;
                if failures <= 5 {
                    let ol = o["results"].as_array().cloned().unwrap_or_default();
                    let rl = rs["results"].as_array().cloned().unwrap_or_default();
                    let i = (0..ol.len().max(rl.len())).find(|&i| ol.get(i) != rl.get(i));
                    eprintln!("FAIL domain {domain} seed {seed} k {k} first differing op {i:?}");
                    if let Some(i) = i {
                        eprintln!("  op {}\n  ocaml {:?}\n  rust  {:?}", ops[i], ol.get(i), rl.get(i));
                    }
                    if o["out"] != rs["out"] {
                        let (a, b) = (o["out"].as_str().unwrap_or(""), rs["out"].as_str().unwrap_or(""));
                        let j = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
                        let lo = j.saturating_sub(200);
                        eprintln!("  out differs at {j}:\n  ocaml {:?}\n  rust  {:?}", &a[lo..(j + 200).min(a.len())], &b[lo..(j + 200).min(b.len())]);
                    }
                    if o["errors"] != rs["errors"] {
                        eprintln!("  errors ocaml {}\n  errors rust  {}", o["errors"], rs["errors"]);
                    }
                    if o["err"] != rs["err"] {
                        eprintln!("  err ocaml {}\n  err rust  {}", o["err"], rs["err"]);
                    }
                    eprintln!("  request {}", req);
                }
            }
        }
    }
    eprintln!("numerical_vs_oracle_kasa_numerical: {runs} runs, {failures} failures");
    assert_eq!(failures, 0);
}
