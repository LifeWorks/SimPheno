//! Differential tests of the lower layer of core/cflow against OCaml.
//!
//! * `stages_match`: the `Utilities` stage wrappers (`remove_after_last_obs`,
//!   `split_init`, `make_unambiguous`, `cut`, `fill_siphon`,
//!   `remove_pseudo_inverse`) of `kappa_cflow::utilities`,
//!   vs `oracle_kastor` (`pipeline`): resulting traces, stdout, stderr and
//!   the final error log, byte for byte, on fixed pipelines and random op
//!   sequences.
//! * `kfun_match`: `split_init`, `fill_siphon`, `disambiguate`,
//!   `clean_events`, `Po_cut.cut`, `Pseudo_inverse.cut` applied directly in
//!   random sequences (one handler: the shared predicate map is dumped
//!   after each function) on traces and on mutants (inserted `Subs`/`Dummy`
//!   steps, merged/duplicated/garbled `Init` steps, dropped steps), vs
//!   `oracle_cflow1` (exceptions included).
//! * `grid_level_handler_match`: `build_grid` (both modes, with and without
//!   side effects: every table in `Hashtbl` order), `level_of_event` for
//!   every priority/mode, `agent_id_in_obs`, `init_handler`'s caches.
//! * `tick_match`: `tick_stories`.
//!
//! Traces: `KAPPA_CFLOW_TRACES=DIR` uses every `DIR/*/t.json`; otherwise a
//! few are generated with the OCaml `KaSim` (`_build/install/default/bin`)
//! from tests/integration/cflows models. `KAPPA_CFLOW_OUT` is the work
//! directory, `KAPPA_CFLOW_RANDOM` the number of random sequences per trace
//! (default 6), `KAPPA_CFLOW_SHARD=i/n` keeps every n-th trace from the
//! i-th.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::kappa_instantiation as k;
use kappa_cflow::utilities as u;
use kappa_cflow::{causal, parameter, po_cut, pseudo_inverse, tick_stories};
use kappa_ds::json::Json;
use kappa_logging::exn::Exn;
use kappa_logging::loggers;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::kappa_files;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_params::story_profiling::{self as sp, LogInfo};
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::{Action, Site};
use kappa_terms::model::Model;
use kappa_trace::read::{fold_trace_file, TraceError};
use kappa_trace::{step_to_yojson, Step};
use ocaml_compat::stdio;
use oracle_client::{has_unary_radius, patched_oracle_path, patched_or_named, skip_requested, Oracle};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// The patched oracle `name` of `$KNOWN_DIFFS_PATCHED_BIN` when it holds
/// the trace reader fix UB-14 (dev/oracle/known_diffs/UB-14.patch: models
/// with a unary-rate radius readable), else the unpatched one.
fn spawn(name: &str) -> Option<Oracle> {
    match Oracle::spawn_path(patched_or_named(name, "UB-14")) {
        Ok(o) => Some(o),
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn out_dir(sub: &str) -> PathBuf {
    let base = match std::env::var("KAPPA_CFLOW_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cflow1-tests"),
    };
    let d = base.join(sub);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn env_num(key: &str, d: usize) -> usize {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

/// The trace files to test
fn traces() -> Vec<PathBuf> {
    if let Ok(d) = std::env::var("KAPPA_CFLOW_TRACES") {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.path().join("t.json"))
            .filter(|p| p.exists())
            .collect();
        v.sort();
        // KAPPA_CFLOW_SHARD=i/n: every n-th trace from the i-th
        if let Ok(sh) = std::env::var("KAPPA_CFLOW_SHARD") {
            let (i, n) = sh.split_once('/').unwrap();
            let (i, n): (usize, usize) = (i.parse().unwrap(), n.parse().unwrap());
            v = v.into_iter().enumerate().filter(|(j, _)| j % n == i).map(|(_, p)| p).collect();
        }
        // UB-14: an oracle without the fix cannot read the traces of models
        // with a unary-rate radius (dev/oracle/known_diffs/UB-14.patch)
        if patched_oracle_path("oracle_cflow1", "UB-14").is_none() {
            let n = v.len();
            v.retain(|p| !std::fs::read(p).is_ok_and(|b| has_unary_radius(&b)));
            if v.len() < n {
                eprintln!("{} traces UB-14 skipped (radius rule, oracle without UB-14)", n - v.len());
            }
        }
        return v;
    }
    // the tests run in parallel threads: one generates the traces, the
    // others wait (concurrent KaSims writing the same file garble it)
    static GEN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = GEN.lock().unwrap_or_else(|e| e.into_inner());
    let kasim = repo().join("_build/install/default/bin/KaSim");
    let models = [
        ("abc", "abc/abc.ka", 200),
        ("side1", "side-effects1/side-effects.ka", 150),
        ("pseudo", "pseudo_inverse/pseudo_inverse.ka", 150),
        ("create", "create/create.ka", 150),
        ("bonds_init", "bonds_in_init/bonds_in_init.ka", 150),
        ("link_passing", "link_passing/link_passing.ka", 150),
    ];
    let mut v = Vec::new();
    for (name, m, l) in models {
        let model = repo().join("tests/integration/cflows").join(m);
        let Some(model) = find_ka(&model) else { continue };
        let d = out_dir(&format!("traces/{name}"));
        let t = d.join("t.json");
        // golden mode (oracle_client::golden): the OCaml trace is recorded
        let key = serde_json::json!({"run": "KaSim", "trace": name, "model": oracle_client::golden::file_key(&model), "seed": 7, "l": l});
        let ok = oracle_client::golden::ocaml_file(&key, &t, || {
            if !t.exists() {
                let _ = std::process::Command::new(&kasim)
                    .arg(&model)
                    .args(["-mode", "batch", "-seed", "7", "-l", &l.to_string(), "-u", "event", "-trace", "t.json", "-d"])
                    .arg(&d)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        });
        if ok {
            v.push(t);
        } else {
            // as live: a model OCaml makes no trace of is left out (golden: the absence is recorded)
            eprintln!("no OCaml trace for {name} (OCaml KaSim {})", kasim.display());
        }
    }
    v
}

/// `p` if it exists, else the first `.ka` of its directory
fn find_ka(p: &Path) -> Option<PathBuf> {
    if p.exists() {
        return Some(p.to_path_buf());
    }
    let d = p.parent()?;
    let mut v: Vec<PathBuf> = std::fs::read_dir(d)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ka"))
        .collect();
    v.sort();
    v.into_iter().next()
}

fn load(file: &Path) -> (Rc<Model>, Vec<Step>) {
    let (env, steps) = fold_trace_file::<Vec<Step>, TraceError>(
        file.to_str().unwrap(),
        |_, mut acc, s| {
            acc.push(s);
            Ok(acc)
        },
        |_| Ok(Vec::new()),
    )
    .unwrap_or_else(|e| panic!("{}: {}", file.display(), e.to_ocaml()));
    (Rc::new(env), steps)
}

fn json_value(j: &Json) -> Value {
    serde_json::from_str(&j.to_compact_string()).unwrap()
}

fn steps_value(l: &[Step]) -> Value {
    Value::Array(l.iter().map(|s| json_value(&step_to_yojson(s))).collect())
}

/// An oracle call; `None` (case skipped, reported on stderr) when the OCaml
/// side overflows its stack (non-tail-recursive list functions of the
/// oracle/OCaml library on very long traces)
fn call_or_skip(oracle: &mut Oracle, req: &Value) -> Option<Value> {
    match oracle.call(req) {
        Ok(v) => Some(v),
        Err(e) if e.to_string().contains("Stack overflow") => {
            eprintln!("SKIPPED (OCaml Stack_overflow): {}", req.get("trace").map(|t| t.to_string()).unwrap_or_default());
            None
        }
        Err(e) => panic!("{e}"),
    }
}

/// A tiny deterministic generator
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % (n.max(1) as u64)) as usize
    }
}

// ---------------------------------------------------------------------------
// test replica of the Utilities wrappers
// the Utilities stage wrappers (kappa_cflow::utilities)
// ---------------------------------------------------------------------------

fn apply_op(op: &str, p: &Parameter, hd: &Handler, l: LogInfo, e: Errors, t: u::Trace) -> Result<(Errors, LogInfo, u::Trace), Exn> {
    match op {
        "remove_after_last_obs" => u::remove_events_after_last_obs(p, hd, l, e, t),
        "split_init" => u::split_init(p, hd, l, e, t),
        "make_unambiguous" => u::make_unambiguous(p, hd, l, e, t),
        "cut" => u::cut(p, hd, l, e, t),
        "fill_siphon" => u::fill_siphon(p, hd, l, e, t),
        "remove_pseudo_inverse" => u::remove_pseudo_inverse_events(p, hd, l, e, t),
        _ => panic!("op {op}"),
    }
}

fn build_parameter(dir: &Path) -> Parameter {
    kappa_files::set_dir(dir.to_str().unwrap());
    parameter::set_time_independent(true);
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    let p = h::set_log_step(&p, true);
    let p = h::set_debugging_mode(&p, false);
    let p = h::do_not_bound_itterations(&p);
    let p = h::use_bucket_sort(&p);
    h::set_compression_none(&p)
}

fn flush_std() {
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
}

/// The Rust answer to an `oracle_kastor` pipeline request
fn rust_pipeline(file: &Path, dir: &Path, ops: &[&str]) -> Value {
    let p = build_parameter(dir);
    let (env, steps) = load(file);
    let hd = h::init_handler(env).unwrap();
    let mut error = ewp::empty_exceptions_caught_and_uncaught();
    let mut log_info = sp::init_log_info();
    let mut current = u::trace_of_pretrace(steps);
    let mut results = Vec::new();
    for op in ops {
        flush_std();
        stdio::capture(true);
        let r = apply_op(op, &p, &hd, log_info.clone(), error.clone(), current.clone());
        flush_std();
        let (out, err) = stdio::capture(false).unwrap();
        let r = match r {
            Ok((e, l, t)) => {
                error = e;
                log_info = l;
                current = t;
                None
            }
            Err(x) => Some(x),
        };
        let o: String = out.iter().map(|&b| char::from(b)).collect();
        let e: String = err.iter().map(|&b| char::from(b)).collect();
        // on an exception the oracle answers the traces as they were
        results.push(json!({
            "op": op,
            "traces": [{"size": current.pretrace.len(), "steps": steps_value(&current.pretrace)}],
            "out": o,
            "err": e,
        }));
        if let Some(x) = r {
            return json!({"exn": x.to_printexc(), "steps": results});
        }
    }
    json!({"steps": results, "errors": json_value(&ewp::to_json(&error))})
}

const OPS: [&str; 6] = ["remove_after_last_obs", "split_init", "make_unambiguous", "cut", "fill_siphon", "remove_pseudo_inverse"];

fn first_diff(a: &Value, b: &Value, path: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) if v != w => return first_diff(v, w, &format!("{path}.{k}")),
                    None => return format!("{path}.{k} missing on the Rust side"),
                    _ => {}
                }
            }
            for k in y.keys() {
                if !x.contains_key(k) {
                    return format!("{path}.{k} only on the Rust side");
                }
            }
            format!("{path}: ?")
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if v != w {
                    return first_diff(v, w, &format!("{path}[{i}]"));
                }
            }
            format!("{path}: lengths {} vs {}", x.len(), y.len())
        }
        _ => {
            let s = |v: &Value| {
                let t = v.to_string();
                if t.len() > 400 {
                    format!("{}...", &t[..400])
                } else {
                    t
                }
            };
            format!("{path}: OCaml {} / Rust {}", s(a), s(b))
        }
    }
}

#[test]
fn stages_match() {
    let Some(mut oracle) = spawn("oracle_kastor") else { return };
    let n_random = env_num("KAPPA_CFLOW_RANDOM", 6);
    let fixed: Vec<Vec<&str>> = vec![
        vec!["remove_after_last_obs", "split_init", "make_unambiguous", "cut", "fill_siphon", "cut", "remove_pseudo_inverse", "cut"],
        vec!["split_init", "fill_siphon", "remove_pseudo_inverse", "remove_pseudo_inverse", "cut"],
        vec!["remove_pseudo_inverse", "split_init", "remove_pseudo_inverse", "fill_siphon", "fill_siphon"],
        vec!["cut", "split_init", "cut", "make_unambiguous", "remove_after_last_obs"],
    ];
    let mut n = 0;
    let mut failures = Vec::new();
    for (ti, file) in traces().iter().enumerate() {
        let mut rng = Lcg(0x5eed + ti as u64);
        let mut pipelines = fixed.clone();
        for _ in 0..n_random {
            let len = 1 + rng.next(7);
            pipelines.push((0..len).map(|_| OPS[rng.next(OPS.len())]).collect());
        }
        for (pi, ops) in pipelines.iter().enumerate() {
            let dir_o = out_dir(&format!("stages/{ti}_{pi}_ocaml"));
            let dir_r = out_dir(&format!("stages/{ti}_{pi}_rust"));
            let req = json!({"cmd": "pipeline", "trace": file, "dir": dir_o, "time_independent": true, "ops": ops});
            let expected = match call_or_skip(&mut oracle, &req) {
                Some(v) => v,
                None => continue,
            };
            let got = rust_pipeline(file, &dir_r, ops);
            n += 1;
            if expected != got {
                failures.push(format!("{} {:?}: {}", file.display(), ops, first_diff(&expected, &got, "")));
            }
        }
    }
    eprintln!("stages_match: {n} pipelines, {} failures", failures.len());
    assert!(failures.is_empty(), "{}", failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}

// ---------------------------------------------------------------------------
// kfun
// ---------------------------------------------------------------------------

fn columns_value(hd: &Handler) -> Value {
    let mut v = Vec::new();
    hd.steps_by_column.borrow().iter(&mut |p, l| {
        v.push(json!([
            kappa_cflow::predicate_maps::string_of_predicate_info(p),
            l.iter()
                .map(|(e, val, b)| json!([e, pseudo_inverse::string_of_predicate_value(val), b]))
                .collect::<Vec<_>>()
        ]));
    });
    Value::Array(v)
}

fn rust_kfun(file: &Path, steps: Option<&[Step]>, dir: &Path, funs: &[&str]) -> Value {
    let p = build_parameter(dir);
    let (env, s0) = load(file);
    let hd = h::init_handler(env).unwrap();
    let mut steps = steps.map(|s| s.to_vec()).unwrap_or(s0);
    let mut results = Vec::new();
    for f in funs {
        let l = sp::init_log_info();
        let e = ewp::empty_exceptions_caught_and_uncaught();
        let r: Result<(Vec<Step>, i64), Exn> = match *f {
            "split_init" => k::split_init(steps.clone()).map(|s| (s, 0)),
            "fill_siphon" => k::fill_siphon(steps.clone()).map(|s| (s, 0)),
            "disambiguate" => Ok((k::disambiguate(steps.clone()), 0)),
            "clean_events" => Ok((k::clean_events(steps.clone()), 0)),
            "po_cut" => Ok(po_cut::cut(&p, &hd, l, e, steps.clone()).2),
            "pseudo_inverse" => pseudo_inverse::cut(&p, &hd, l, e, steps.clone()).map(|r| r.2),
            _ => panic!(),
        };
        match r {
            Ok((s, n)) => {
                results.push(json!({"steps": steps_value(&s), "n": n, "columns": columns_value(&hd)}));
                steps = s;
            }
            Err(x) => return json!({"results": results, "exn": x.to_printexc()}),
        }
    }
    json!({"results": results})
}

fn agent_of(s: &Step) -> Option<Agent> {
    match s {
        Step::Init(a) => a.iter().find_map(|x| if let Action::Create(ag, _) = x { Some(*ag) } else { None }),
        _ => None,
    }
}

/// A random mutant of a trace
fn mutate(steps: &[Step], rng: &mut Lcg) -> Vec<Step> {
    let mut v = steps.to_vec();
    let n_mut = 1 + rng.next(3);
    for _ in 0..n_mut {
        let len = v.len();
        if len == 0 {
            break;
        }
        let i = rng.next(len);
        match rng.next(8) {
            0 => v.insert(i, Step::Subs(rng.next(20), rng.next(20))),
            1 => v.insert(i, Step::Dummy("d".into())),
            2 => {
                // merge two Init steps
                let inits: Vec<usize> = (0..len).filter(|&j| matches!(v[j], Step::Init(_))).collect();
                if inits.len() >= 2 {
                    let a = inits[rng.next(inits.len())];
                    let b = inits[rng.next(inits.len())];
                    if a != b {
                        let Step::Init(x) = v[b].clone() else { unreachable!() };
                        if let Step::Init(y) = &mut v[a] {
                            std::rc::Rc::make_mut(y).extend(x.iter().cloned());
                        }
                        v.remove(b);
                    }
                }
            }
            3 => {
                // a Bind or a Remove in an Init
                if let Some(j) = (0..len).find(|&j| agent_of(&v[j]).is_some()) {
                    let ag = agent_of(&v[j]).unwrap();
                    if let Step::Init(y) = &mut v[j] {
                        if rng.next(2) == 0 {
                            std::rc::Rc::make_mut(y).push(Action::Bind((ag, 0), (ag, 1)));
                        } else {
                            std::rc::Rc::make_mut(y).push(Action::Remove(ag));
                        }
                    }
                }
            }
            4 => {
                // duplicate an Init (an agent id created twice)
                if let Some(j) = (0..len).filter(|&j| matches!(v[j], Step::Init(_))).nth(rng.next(4)) {
                    let s = v[j].clone();
                    v.insert(i.max(j), s);
                }
            }
            5 | 6 => {
                v.remove(i);
            }
            _ => {
                // an Init with only non-creating actions on an agent
                if let Some(ag) = v.iter().find_map(agent_of) {
                    let site: Site<Agent> = (ag, 0);
                    v.insert(i, Step::Init(std::rc::Rc::new(vec![Action::Free(site), Action::ModInternal(site, 1)])));
                }
            }
        }
    }
    v
}

const KFUNS: [&str; 6] = ["split_init", "fill_siphon", "disambiguate", "clean_events", "po_cut", "pseudo_inverse"];

#[test]
fn kfun_match() {
    let Some(mut oracle) = spawn("oracle_cflow1") else { return };
    let n_random = env_num("KAPPA_CFLOW_RANDOM", 6);
    let mut n = 0;
    let mut failures = Vec::new();
    for (ti, file) in traces().iter().enumerate() {
        let (_, steps) = load(file);
        let mut rng = Lcg(0xcf10 + ti as u64);
        let mut cases: Vec<(Option<Vec<Step>>, Vec<&str>)> = vec![
            (None, vec!["pseudo_inverse", "pseudo_inverse", "split_init", "pseudo_inverse", "pseudo_inverse"]),
            (None, vec!["split_init", "disambiguate", "fill_siphon", "po_cut", "pseudo_inverse", "po_cut"]),
            (None, vec!["clean_events", "split_init", "fill_siphon", "disambiguate", "pseudo_inverse"]),
        ];
        for _ in 0..n_random {
            let len = 1 + rng.next(6);
            let funs: Vec<&str> = (0..len).map(|_| KFUNS[rng.next(KFUNS.len())]).collect();
            cases.push((None, funs.clone()));
            cases.push((Some(mutate(&steps, &mut rng)), funs));
        }
        for (ci, (st, funs)) in cases.iter().enumerate() {
            let dir_o = out_dir(&format!("kfun/{ti}_{ci}_ocaml"));
            let dir_r = out_dir(&format!("kfun/{ti}_{ci}_rust"));
            let mut req = json!({"cmd": "kfun", "trace": file, "dir": dir_o, "funs": funs});
            if let Some(st) = st {
                req["steps"] = Value::Array(st.iter().map(|s| Value::String(kappa_trace::string_of_step(s))).collect());
            }
            let expected = match call_or_skip(&mut oracle, &req) {
                Some(v) => v,
                None => continue,
            };
            let got = rust_kfun(file, st.as_deref(), &dir_r, funs);
            n += 1;
            if expected != got {
                failures.push(format!("{} case {ci} {:?}: {}", file.display(), funs, first_diff(&expected, &got, "")));
            }
        }
    }
    eprintln!("kfun_match: {n} cases, {} failures", failures.len());
    assert!(failures.is_empty(), "{}", failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}

// ---------------------------------------------------------------------------
// grid, level, handler
// ---------------------------------------------------------------------------

fn kind_value(k: &causal::EventKind) -> Value {
    match k {
        causal::EventKind::Obs(s) => json!(["OBS", s]),
        causal::EventKind::Event(kappa_trace::EventKind::Rule(i)) => json!(["RULE", i]),
        causal::EventKind::Event(kappa_trace::EventKind::Init(l)) => json!(["INIT", l]),
        causal::EventKind::Event(kappa_trace::EventKind::Pert(s)) => json!(["PERT", s]),
    }
}

fn rust_grid(hd: &Handler, steps: &[Step], bool: bool, own: bool) -> Value {
    let list: Vec<(Step, k::SideEffect)> = steps
        .iter()
        .map(|s| (s.clone(), if own { kappa_trace::side_effects_of_step(s).to_vec() } else { Vec::new() }))
        .collect();
    match k::build_grid(&list, bool, hd) {
        Err(e) => json!({"exn": e.to_printexc()}),
        Ok(g) => {
            let q = |k: &(i64, i64, i64)| json!([k.0, k.1, k.2]);
            let flow: Vec<Value> = g
                .flow
                .iter()
                .map(|(k, att)| {
                    json!([q(k), att.iter().map(|a| json!([a.causal_impact, a.eid, kind_value(&a.kind)])).collect::<Vec<_>>()])
                })
                .collect();
            let ids: Vec<Value> = causal::ids_of_grid(&g).iter().map(q).collect();
            let mut rev: Vec<Value> = flow.iter().map(|f| f[0].clone()).collect();
            rev.reverse();
            assert_eq!(ids, rev);
            json!({
                "flow": flow,
                "pid_to_init": g.pid_to_init.iter().map(|(k, v)| json!([q(k), v])).collect::<Vec<_>>(),
                "obs": g.obs.iter().copied().collect::<Vec<i64>>(),
                "init_tbl": g.init_tbl.iter().map(|(k, v)| json!([k, v.elements()])).collect::<Vec<_>>(),
                "init_to_eidmax": g.init_to_eidmax.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            })
        }
    }
}

fn rust_levels(p: &Parameter, hd: &Handler, steps: &[Step]) -> Value {
    let params = [p.clone(), h::set_compression_weak(p), h::set_compression_strong(p), h::set_compression_none(p)];
    let prios = [None, Some(kappa_cflow::priority::WEAK), Some(kappa_cflow::priority::STRONG), Some(kappa_cflow::priority::CAUSAL)];
    let set = |id: usize| id.is_multiple_of(3);
    let levels: Vec<Value> = steps
        .iter()
        .map(|s| {
            let mut v = Vec::new();
            for prio in &prios {
                for pp in &params {
                    let (_, _, l) = k::level_of_event(
                        prio.as_ref(),
                        pp,
                        hd,
                        sp::init_log_info(),
                        ewp::empty_exceptions_caught_and_uncaught(),
                        s,
                        &set,
                    );
                    v.push(json!(kappa_cflow::priority::string_of_level(l)));
                }
            }
            Value::Array(v)
        })
        .collect();
    let obs: Vec<Value> = steps
        .iter()
        .map(|s| {
            let (_, _, set) =
                k::agent_id_in_obs(p, hd, sp::init_log_info(), ewp::empty_exceptions_caught_and_uncaught(), s);
            json!(set.elements())
        })
        .collect();
    json!({"levels": levels, "obs": obs})
}

#[test]
fn grid_level_handler_match() {
    let Some(mut oracle) = spawn("oracle_cflow1") else { return };
    let mut failures = Vec::new();
    let mut n = 0;
    for (ti, file) in traces().iter().enumerate() {
        let (env, steps) = load(file);
        let mut rng = Lcg(0x9e1d + ti as u64);
        let dir_o = out_dir(&format!("grid/{ti}_ocaml"));
        let dir_r = out_dir(&format!("grid/{ti}_rust"));
        let p = build_parameter(&dir_r);
        let hd = h::init_handler(env.clone()).unwrap();
        // handler caches
        let expected = oracle.call(&json!({"cmd": "handler", "trace": file, "dir": dir_o})).unwrap();
        let got = json!({"rules": hd.rule_name_cache.to_vec(), "agents": hd.agent_name_cache.to_vec()});
        n += 1;
        if expected != got {
            failures.push(format!("{} handler: {}", file.display(), first_diff(&expected, &got, "")));
        }
        // variants of the trace: raw, split, mutants
        let mut variants: Vec<Vec<Step>> = vec![steps.clone()];
        if let Ok(s) = k::split_init(steps.clone()) {
            variants.push(s.clone());
            if let Ok(f) = k::fill_siphon(k::disambiguate(s)) {
                variants.push(f);
            }
        }
        for _ in 0..3 {
            variants.push(mutate(&steps, &mut rng));
        }
        for (vi, st) in variants.iter().enumerate() {
            let strs: Vec<Value> = st.iter().map(|s| Value::String(kappa_trace::string_of_step(s))).collect();
            for (bool, own) in [(true, false), (false, false), (true, true), (false, true)] {
                let req = json!({"cmd": "grid", "trace": file, "dir": dir_o, "steps": strs, "bool": bool, "side": if own {"own"} else {"none"}});
                let expected = match call_or_skip(&mut oracle, &req) {
                Some(v) => v,
                None => continue,
            };
                let got = rust_grid(&hd, st, bool, own);
                n += 1;
                if expected != got {
                    failures.push(format!("{} grid v{vi} {bool} {own}: {}", file.display(), first_diff(&expected, &got, "")));
                }
            }
            let req = json!({"cmd": "level", "trace": file, "dir": dir_o, "steps": strs});
            let expected = match call_or_skip(&mut oracle, &req) {
                Some(v) => v,
                None => continue,
            };
            let got = rust_levels(&p, &hd, st);
            n += 1;
            if expected != got {
                failures.push(format!("{} level v{vi}: {}", file.display(), first_diff(&expected, &got, "")));
            }
        }
    }
    eprintln!("grid_level_handler_match: {n} cases, {} failures", failures.len());
    assert!(failures.is_empty(), "{}", failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn tick_match() {
    let Some(mut oracle) = spawn("oracle_cflow1") else { return };
    let Some(file) = traces().into_iter().next() else { return };
    let dir = out_dir("tick");
    let mut rng = Lcg(42);
    for case in 0..60 {
        let size = rng.next(12) as i64 - 1;
        let ch = b"#*."[rng.next(3)];
        let calls: Vec<(bool, i64, i64, i64)> = (0..1 + rng.next(5))
            .map(|_| (rng.next(2) == 0, rng.next(6) as i64 - 1, rng.next(8) as i64 - 1, rng.next(7) as i64 - 1))
            .collect();
        let req = json!({"cmd": "tick", "trace": file, "dir": dir, "conf": [size, (ch as char).to_string()],
            "calls": calls.iter().map(|c| json!([c.0, c.1, c.2, c.3])).collect::<Vec<_>>()});
        let expected = oracle.call(&req).unwrap();
        let fmt = kappa_logging::channel::Fmt::buffer();
        let logger = loggers::open_logger_from_formatter(None, &fmt);
        let conf = kappa_grammar::configuration::Configuration {
            progress_size: size,
            progress_char: ch,
            ..Default::default()
        };
        let mut bars = Vec::new();
        let mut exn = None;
        for c in &calls {
            match tick_stories::tick_stories(&logger, &conf, &|_| {}, *c) {
                Ok(b) => bars.push(json!([b.0, b.1, b.2, b.3])),
                Err(e) => {
                    exn = Some(e.to_printexc());
                    break;
                }
            }
        }
        fmt.print_flush();
        let out: String = fmt.contents().iter().map(|&b| char::from(b)).collect();
        let mut got = json!({"out": out, "bars": bars});
        if let Some(e) = exn {
            got["exn"] = json!(e);
        }
        assert_eq!(expected, got, "tick case {case}: {req}");
    }
}
