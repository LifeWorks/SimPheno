//! Differential tests of `graph_closure`, `causal` (part 2) and `dag`
//! against OCaml (`oracle_causal`, see dev/oracle/oracle_causal.ml; the
//! patched one of `$KNOWN_DIFFS_PATCHED_BIN` when it exists, since the
//! story table has UB-61 and UB-62 fixed).
//!
//! * `closure_match`: every closure algorithm and configuration, the top
//!   down closure with delta 1 and 2, the transitive reduction and the
//!   interruptible bottom-up fold, on random graphs (some over 300 nodes,
//!   with the progress bar; some with predecessors out of range, which
//!   raise), output and error log included.
//! * `stories_match`: on stories (causal pasts of the observables of real
//!   traces, uncompressed, weakly and strongly compressed): the grids
//!   (OCaml's, rebuilt here with the same `Hashtbl` layout; for the
//!   uncompressed ones also `build_grid`), `debug_print_grid`, `cut` with
//!   and without reduction, `enrich_grid` for three closure configs,
//!   `print_stat`, `fold_over_causal_past_of_obs`, the canonical form
//!   order of every pair, the bucket and list story tables (adds of every
//!   story twice, `count_stories`, `hash_list`, `sort_list`, `fold_table`)
//!   and `pretty_print` in the three formats (every file byte for byte;
//!   only the `Dot generation time` value is masked).
//!
//! Traces: `KAPPA_CAUSAL_TRACES=DIR` uses every `DIR/*/t.json`
//! (`KAPPA_CAUSAL_SHARD=i/n` keeps every n-th from the i-th); otherwise a
//! few are generated with the OCaml `KaSim`. `KAPPA_CAUSAL_OUT` is the work
//! directory, `KAPPA_CAUSAL_MAX` the number of observables per trace
//! (default 6), `KAPPA_CAUSAL_GRAPHS` the number of random graphs (default
//! 60).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_cflow::causal::{self, Atom, Config, EnrichedGrid, EventKind, FormatCflow, Grid};
use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::dag::{self, StoryInfo};
use kappa_cflow::graph_closure::{self as gc, AlgoType, Order, Stop};
use kappa_cflow::kappa_instantiation as k;
use kappa_ds::json::Json;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_logging::exn::Exn;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::kappa_files;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use kappa_params::story_profiling::{self as sp, LogInfo, StepKind};
use kappa_terms::model::Model;
use kappa_trace::read::{fold_trace_file, step_of_string, TraceError};
use kappa_trace::{EventKind as TEK, SimulationInfo, Step};
use ocaml_compat::stdio;
use oracle_client::{has_unary_radius, patched_oracle_path, skip_requested, Oracle};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// The patched `oracle_causal` of `$KNOWN_DIFFS_PATCHED_BIN`
/// (dev/oracle/known_diffs/build_patched.sh), when there is one: the story
/// table has UB-61 and UB-62 fixed, so the bucket table is compared with
/// the patched OCaml `Dag`.
fn patched_oracle() -> Option<PathBuf> {
    oracle_client::golden::patched_bin()
        .map(|p| p.join("oracle_causal"))
        .filter(|p| p.exists() && !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0"))
}

fn spawn() -> Option<Oracle> {
    let o = match patched_oracle() {
        Some(p) => Oracle::spawn_path(p),
        None => Oracle::spawn_named("oracle_causal"),
    };
    match o {
        Ok(o) => Some(o),
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn out_dir(sub: &str) -> PathBuf {
    let base = match std::env::var("KAPPA_CAUSAL_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("causal-tests"),
    };
    let d = base.join(sub);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A fresh empty directory (story files are opened with fresh names)
fn fresh_dir(sub: &str) -> PathBuf {
    let d = out_dir(sub);
    if d.exists() {
        std::fs::remove_dir_all(&d).unwrap();
    }
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn env_num(key: &str, d: usize) -> usize {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn traces() -> Vec<PathBuf> {
    if let Ok(d) = std::env::var("KAPPA_CAUSAL_TRACES") {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.path().join("t.json"))
            .filter(|p| p.exists())
            .collect();
        v.sort();
        if let Ok(sh) = std::env::var("KAPPA_CAUSAL_SHARD") {
            let (i, n) = sh.split_once('/').unwrap();
            let (i, n): (usize, usize) = (i.parse().unwrap(), n.parse().unwrap());
            v = v.into_iter().enumerate().filter(|(j, _)| j % n == i).map(|(_, p)| p).collect();
        }
        return v;
    }
    // tests run in parallel threads: one generates the traces at a time
    static GEN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = GEN.lock().unwrap_or_else(|e| e.into_inner());
    let kasim = repo().join("_build/install/default/bin/KaSim");
    let models = [("abc", "abc/abc.ka", 200), ("side1", "side-effects1/side-effects.ka", 150), ("create", "create/create.ka", 150)];
    let mut v = Vec::new();
    for (name, m, l) in models {
        let model = repo().join("tests/integration/cflows").join(m);
        if !model.exists() {
            continue;
        }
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

fn load_env(file: &Path) -> Rc<Model> {
    let (env, _) = fold_trace_file::<(), TraceError>(file.to_str().unwrap(), |_, (), _| Ok(()), |_| Ok(()))
        .unwrap_or_else(|e| panic!("{}: {}", file.display(), e.to_ocaml()));
    Rc::new(env)
}

fn jv(j: &Json) -> Value {
    serde_json::from_str(&j.to_compact_string()).unwrap()
}

fn ostr(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

/// OCaml strings in the oracle's JSON (one char per byte)
fn vstr(v: &Value) -> String {
    v.as_str().unwrap().to_string()
}

fn flush_std() {
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
}

fn capture<R>(f: impl FnOnce() -> R) -> (R, String, String) {
    flush_std();
    stdio::capture(true);
    let r = f();
    flush_std();
    let (o, e) = stdio::capture(false).unwrap();
    (r, ostr(&o), ostr(&e))
}

/// A tiny deterministic generator
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % (n.max(1) as u64)) as usize
    }
}

fn build_parameter(dir: &Path) -> Parameter {
    kappa_files::set_dir(dir.to_str().unwrap());
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    let p = h::set_log_step(&p, false);
    let p = h::set_debugging_mode(&p, false);
    let p = h::do_not_bound_itterations(&p);
    let p = h::use_bucket_sort(&p);
    h::set_compression_none(&p)
}

// ---------------------------------------------------------------------------
// dumps (the oracle's formats)
// ---------------------------------------------------------------------------

fn ints(l: &[i64]) -> Value {
    Value::Array(l.iter().map(|i| json!(i)).collect())
}

fn set_v(s: &Set<i64>) -> Value {
    ints(&s.elements())
}

fn map_v<V: Clone>(m: &Map<i64, V>, f: impl Fn(&V) -> Value) -> Value {
    Value::Array(m.bindings().iter().map(|(k, v)| json!([k, f(v)])).collect())
}

fn kind_v(k: &EventKind) -> Value {
    match k {
        EventKind::Obs(s) => json!(["OBS", s]),
        EventKind::Event(TEK::Rule(i)) => json!(["RULE", i]),
        EventKind::Event(TEK::Init(l)) => json!(["INIT", l]),
        EventKind::Event(TEK::Pert(s)) => json!(["PERT", s]),
    }
}

fn kind_of_v(v: &Value) -> EventKind {
    let a = v.as_array().unwrap();
    match a[0].as_str().unwrap() {
        "OBS" => EventKind::Obs(vstr(&a[1])),
        "RULE" => EventKind::Event(TEK::Rule(a[1].as_u64().unwrap() as usize)),
        "INIT" => EventKind::Event(TEK::Init(a[1].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect())),
        "PERT" => EventKind::Event(TEK::Pert(vstr(&a[1]))),
        s => panic!("kind {s}"),
    }
}

fn quark_v(q: &(i64, i64, i64)) -> Value {
    json!([q.0, q.1, q.2])
}

fn quark_of_v(v: &Value) -> (i64, i64, i64) {
    let a = v.as_array().unwrap();
    (a[0].as_i64().unwrap(), a[1].as_i64().unwrap(), a[2].as_i64().unwrap())
}

fn i64s(v: &Value) -> Vec<i64> {
    v.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect()
}

fn grid_v(g: &Grid) -> Value {
    json!({
        "flow": g.flow.iter().map(|(k, att)| json!([quark_v(k), att.iter().map(|a| json!([a.causal_impact, a.eid, kind_v(&a.kind)])).collect::<Vec<_>>()])).collect::<Vec<_>>(),
        "pid_to_init": g.pid_to_init.iter().map(|(k, v)| json!([quark_v(k), v])).collect::<Vec<_>>(),
        "obs": g.obs.iter().copied().collect::<Vec<_>>(),
        "init_tbl": g.init_tbl.iter().map(|(k, v)| json!([k, set_v(v)])).collect::<Vec<_>>(),
        "init_to_eidmax": g.init_to_eidmax.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
    })
}

/// The OCaml grid, rebuilt with the same `Hashtbl` layout (bindings added
/// in the reverse of the iteration order)
fn grid_of_v(v: &Value) -> Grid {
    let mut g = causal::empty_grid();
    for b in v["flow"].as_array().unwrap().iter().rev() {
        let q = quark_of_v(&b[0]);
        let atoms: Vec<Atom> = b[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| Atom { causal_impact: a[0].as_i64().unwrap(), eid: a[1].as_i64().unwrap(), kind: Rc::new(kind_of_v(&a[2])) })
            .collect();
        g.flow.add(q, PList::of_slice(&atoms));
    }
    for b in v["pid_to_init"].as_array().unwrap().iter().rev() {
        g.pid_to_init.add(quark_of_v(&b[0]), b[1].as_i64().unwrap());
    }
    g.obs = PList::of_slice(&i64s(&v["obs"]));
    for b in v["init_tbl"].as_array().unwrap().iter().rev() {
        let mut s = Set::empty();
        for x in i64s(&b[1]) {
            s = s.add(x);
        }
        g.init_tbl.add(b[0].as_i64().unwrap(), s);
    }
    for b in v["init_to_eidmax"].as_array().unwrap().iter().rev() {
        g.init_to_eidmax.add(b[0].as_i64().unwrap(), b[1].as_i64().unwrap());
    }
    g
}

fn config_v(c: &Config) -> Value {
    json!({
        "events_kind": map_v(&c.events_kind, |k| kind_v(k)),
        "prec_1": map_v(&c.prec_1, set_v),
        "conflict": map_v(&c.conflict, set_v),
    })
}

fn order_v(o: Order) -> Value {
    match o {
        Order::IncreasingWithLastEvent => json!("inc"),
        Order::DecreasingWithoutLastEvent => json!("dec"),
    }
}

fn array_v(a: &[kappa_params::plist::PList<i64>]) -> Value {
    Value::Array(a.iter().map(|l| ints(&l.to_vec())).collect())
}

fn enriched_v(e: &EnrichedGrid) -> Value {
    json!({
        "config": config_v(&e.config),
        "prec_star": array_v(&e.prec_star.0),
        "order": order_v(e.prec_star.1),
        "depth": e.depth,
        "depth_of_event": map_v(&e.depth_of_event, |i| json!(i)),
        "size": e.size,
    })
}

type Collect = (i64, Vec<Value>);
type CollectOut = Result<(Errors, LogInfo, Stop<Collect, Collect>), Exn>;
type StoryIn = (Rc<Grid>, Rc<Vec<Step>>, Value);

fn fold_collect<H>(stop_after: i64) -> impl FnMut(&Parameters, &H, LogInfo, Errors, i64, &kappa_params::plist::PList<i64>, Collect) -> CollectOut {
    move |_p, _h, l, e, succ, pred_star, (n, mut acc)| {
        acc.push(json!([succ, pred_star.to_vec()]));
        if stop_after > 0 && n + 1 >= stop_after {
            Ok((e, l, Stop::Stop((n + 1, acc))))
        } else {
            Ok((e, l, Stop::Success((n + 1, acc))))
        }
    }
}

type FoldOut = Stop<(Errors, LogInfo, Collect), (Errors, LogInfo, Collect)>;

fn fold_v(o: &FoldOut) -> Value {
    match o {
        Stop::Success((_, _, (_, acc))) => json!({"visited": acc, "stopped": false}),
        Stop::Stop((_, _, (_, acc))) => json!({"visited": acc, "stopped": true}),
    }
}

fn fold_errors(o: FoldOut) -> (Errors, LogInfo) {
    match o {
        Stop::Success((e, l, _)) | Stop::Stop((e, l, _)) => (e, l),
    }
}

fn check_eq(what: &str, ours: &Value, theirs: &Value) {
    if ours != theirs {
        let a = ours.to_string();
        let b = theirs.to_string();
        let i = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        let lo = i.saturating_sub(200);
        panic!(
            "{what} differs at byte {i}\nrust : {}\nocaml: {}",
            &a[lo..(i + 300).min(a.len())],
            &b[lo..(i + 300).min(b.len())]
        );
    }
}

// ---------------------------------------------------------------------------
// closure
// ---------------------------------------------------------------------------

fn config_of(do_tick: bool, keep_all_nodes: bool, cut: bool, algo: AlgoType) -> (gc::Config, Value) {
    let a = match algo {
        AlgoType::BottomUp => "bottom_up",
        AlgoType::TopDown => "top_down",
        AlgoType::Check => "check",
    };
    (
        gc::Config {
            do_tick,
            keep_all_nodes,
            cut_transitive_path: cut,
            max_index: 300,
            algo,
        },
        json!({"do_tick": do_tick, "keep_all_nodes": keep_all_nodes, "cut_transitive_path": cut, "algo": a}),
    )
}

fn rust_closure(dir: &Path, prec_l: &[(i64, Vec<i64>)], obs: &[i64], config: &gc::Config, stop_after: i64) -> Value {
    let p = build_parameter(dir);
    let kasa = h::get_kasa_parameters(&p).clone();
    let mut prec: Map<i64, Set<i64>> = Map::empty();
    for (i, l) in prec_l {
        let mut s = Set::empty();
        for x in l {
            s = s.add(*x);
        }
        prec = prec.add(*i, s);
    }
    let mut obs_s = Set::empty();
    for x in obs {
        obs_s = obs_s.add(*x);
    }
    let is_obs = |i: i64| obs_s.mem(&i);
    let mut error = ewp::empty_exceptions_caught_and_uncaught();
    let mut log_info = sp::init_log_info();
    let (r, out, err) = capture(|| -> Result<Vec<(&str, Value)>, Exn> {
        let (e, l, (a, order)) = gc::closure(&kasa, &(), log_info.clone(), error.clone(), Some(StepKind::TransitiveClosure), config, &prec, &is_obs)?;
        error = e.clone();
        log_info = l.clone();
        let mut lists = Vec::new();
        for i in 0..a.len() {
            lists.push(ints(&gc::get_list_in_increasing_order_with_last_event(i as i64, &(a.clone(), order))?));
        }
        let (e, l, (d1, _)) = gc::closure_top_down(&kasa, &(), l, e, None, config, &prec, &is_obs, 1)?;
        let (e, l, (d2, _)) = gc::closure_top_down(&kasa, &(), l, e, None, config, &prec, &is_obs, 2)?;
        let (e, l, red) = gc::reduction(&kasa, &(), l, e, &prec)?;
        let mut f = fold_collect::<()>(stop_after);
        let output = gc::closure_bottom_up_with_fold(&kasa, &(), l, e, Some(StepKind::CollectTraces), config, &prec, &is_obs, &mut f, (0, Vec::new()))?;
        let fv = fold_v(&output);
        let (e, l) = fold_errors(output);
        error = e;
        log_info = l;
        Ok(vec![
            ("closure", array_v(&a)),
            ("order", order_v(order)),
            ("lists", Value::Array(lists)),
            ("delta1", array_v(&d1)),
            ("delta2", array_v(&d2)),
            ("reduction", map_v(&red, set_v)),
            ("fold", fv),
        ])
    });
    let _ = log_info;
    match r {
        Ok(l) => {
            let mut m = serde_json::Map::new();
            for (k, v) in l {
                m.insert(k.to_string(), v);
            }
            m.insert("out".into(), json!(out));
            m.insert("err".into(), json!(err));
            m.insert("errors".into(), jv(&ewp::to_json(&error)));
            Value::Object(m)
        }
        Err(e) => json!({"exn": e.to_printexc(), "out": out, "err": err}),
    }
}

#[test]
fn closure_match() {
    let Some(mut o) = spawn() else { return };
    let dir = out_dir("closure");
    let n_graphs = env_num("KAPPA_CAUSAL_GRAPHS", 60);
    let mut rng = Lcg(0x5eed);
    let configs = [
        config_of(false, true, false, AlgoType::BottomUp),
        config_of(false, false, true, AlgoType::BottomUp),
        config_of(true, false, true, AlgoType::BottomUp),
        config_of(false, true, true, AlgoType::BottomUp),
        config_of(false, false, false, AlgoType::BottomUp),
        config_of(false, true, false, AlgoType::TopDown),
        config_of(true, false, true, AlgoType::TopDown),
    ];
    let (mut n_exn, mut n_out, mut n_nodes) = (0, 0, 0);
    for g in 0..n_graphs {
        let n = match rng.next(10) {
            0 => 301 + rng.next(150),
            1 => rng.next(3),
            _ => 1 + rng.next(40),
        };
        let density = 1 + rng.next(4);
        let bad = rng.next(12) == 0;
        let mut prec_l: Vec<(i64, Vec<i64>)> = Vec::new();
        for i in 0..n {
            if i > 0 && rng.next(15) == 0 {
                continue; // a node without entry
            }
            let mut preds = Vec::new();
            for j in 0..i {
                if rng.next(i.max(1) * 2) < density {
                    preds.push(j as i64);
                }
            }
            if bad && i + 1 == n {
                preds.push(n as i64 + 3);
            }
            prec_l.push((i as i64, preds));
        }
        // insertion order: shuffled
        for i in (1..prec_l.len()).rev() {
            let j = rng.next(i + 1);
            prec_l.swap(i, j);
        }
        let obs: Vec<i64> = (0..n as i64).filter(|_| rng.next(4) == 0).collect();
        let (config, cv) = &configs[g % configs.len()];
        let stop_after = if rng.next(3) == 0 { 1 + rng.next(5) as i64 } else { 0 };
        let req = json!({
            "cmd": "closure", "dir": dir.to_str().unwrap(),
            "prec": prec_l.iter().map(|(i, l)| json!([i, l])).collect::<Vec<_>>(),
            "obs": obs, "config": cv, "stop_after": stop_after,
        });
        let theirs = o.call(&req).unwrap();
        let ours = rust_closure(&dir, &prec_l, &obs, config, stop_after);
        check_eq(&format!("closure graph {g} (n={n}, config {cv})"), &ours, &theirs);
        if theirs.get("exn").is_some() {
            n_exn += 1;
        }
        if theirs["out"].as_str().is_some_and(|s| !s.is_empty()) || theirs["err"].as_str().is_some_and(|s| !s.is_empty()) {
            n_out += 1;
        }
        n_nodes += n;
    }
    eprintln!("{n_graphs} graphs ({n_nodes} nodes), {n_exn} raising, {n_out} with output");
}

// ---------------------------------------------------------------------------
// stories
// ---------------------------------------------------------------------------

fn info_of_v(v: &Value, log_info: &LogInfo, shift: i64) -> StoryInfo {
    v.as_array()
        .unwrap()
        .iter()
        .map(|i| SimulationInfo {
            story_id: i[0].as_i64().unwrap() + shift,
            story_time: f64::from_bits(u64::from_str_radix(i[1].as_str().unwrap(), 16).unwrap()),
            story_event: i[2].as_i64().unwrap(),
            profiling_info: log_info.clone(),
        })
        .collect()
}

fn steps_of_v(v: &Value) -> Vec<Step> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let txt = vstr(s);
            step_of_string(&ocaml_compat::ostr::to_bytes(&txt)).unwrap_or_else(|e| panic!("step {txt}: {}", e.to_ocaml()))
        })
        .collect()
}

fn ids_v(info: &StoryInfo) -> Value {
    Value::Array(info.iter().map(|i| json!(i.story_id)).collect())
}

/// mask the value after "Dot generation time: "
fn mask_time(s: &[u8]) -> Vec<u8> {
    let pat = b"Dot generation time: ";
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(pat) {
            out.extend_from_slice(pat);
            i += pat.len();
            while i < s.len() && (s[i].is_ascii_digit() || matches!(s[i], b'.' | b'-' | b'e' | b'+')) {
                i += 1;
            }
            out.extend_from_slice(b"<T>");
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

fn compare_dirs(ours: &Path, theirs: &Path, what: &str) -> usize {
    let list = |d: &Path| {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    let (a, b) = (list(ours), list(theirs));
    assert_eq!(a, b, "{what}: files");
    for f in &a {
        let x = mask_time(&std::fs::read(ours.join(f)).unwrap());
        let y = mask_time(&std::fs::read(theirs.join(f)).unwrap());
        if x != y {
            let i = x.iter().zip(y.iter()).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
            let lo = i.saturating_sub(200);
            panic!(
                "{what}: {f} differs at byte {i}\nrust : {}\nocaml: {}",
                ostr(&x[lo..(i + 300).min(x.len())]),
                ostr(&y[lo..(i + 300).min(y.len())])
            );
        }
    }
    a.len()
}

#[allow(clippy::too_many_arguments)]
fn fill_table(
    p: &Parameter,
    hd: &Handler,
    stories: &[StoryIn],
    log_info: &mut LogInfo,
    error: &mut Errors,
) -> (Value, Vec<dag::SortedStory>) {
    let (e, l, mut table) = dag::init_table(p, hd, log_info.clone(), error.clone()).unwrap();
    let (mut e, mut l) = (e, l);
    let order: Vec<(usize, i64)> = (0..stories.len()).map(|i| (i, 0)).chain((0..stories.len()).rev().map(|i| (i, 1000))).collect();
    for (i, shift) in order {
        let (g, t, info) = &stories[i];
        let info = info_of_v(info, &l, shift);
        let (e2, l2, t2) = dag::add_story(p, hd, l, e, g.clone(), t.clone(), info, table).unwrap();
        e = e2;
        l = l2;
        table = t2;
    }
    let count = dag::count_stories(&table);
    let (e, l, table) = dag::hash_list(p, hd, l, e, table).unwrap();
    let (e, l, sorted) = dag::sort_list(p, hd, l, e, &table).unwrap();
    let mut g = |_p: &Parameter, _h: &Handler, l: LogInfo, e: Errors, t: &Rc<Vec<Step>>, info: &StoryInfo, mut acc: Vec<Value>| {
        acc.push(json!([t.len(), ids_v(info)]));
        Ok((e, l, acc))
    };
    let (e, l, folded) = dag::fold_table(p, hd, l, e, &mut g, &table, Vec::new()).unwrap();
    *error = e;
    *log_info = l;
    (
        json!({
            "count": count,
            "sorted": sorted.iter().map(|(t, _, info)| json!([t.len(), ids_v(info)])).collect::<Vec<_>>(),
            "fold": folded,
            "count2": dag::count_stories(&table),
        }),
        sorted,
    )
}

fn check_trace(o: &mut Oracle, file: &Path, mode: &str, max: usize, stop_after: i64) -> usize {
    let name = file.parent().unwrap().file_name().unwrap().to_string_lossy().to_string();
    let base = fresh_dir(&format!("stories/{name}_{mode}"));
    let od = base.join("ocaml");
    let rd = base.join("rust");
    std::fs::create_dir_all(&od).unwrap();
    std::fs::create_dir_all(&rd).unwrap();
    let req = json!({"cmd": "stories", "trace": file.to_str().unwrap(), "dir": od.to_str().unwrap(), "mode": mode, "max": max, "stop_after": stop_after});
    let theirs = o.call(&req).unwrap();
    if let Some(e) = theirs.get("exn") {
        // Reading the trace itself may raise in OCaml: the Rust reader must
        // fail the same way, except on traces with a unary-rate radius when
        // the oracle does not hold UB-14 (dev/oracle/known_diffs/UB-14.patch;
        // the unpatched OCaml cannot read them, Rust can): skipped.
        if theirs["phase"] == "pipeline"
            && patched_oracle_path("oracle_causal", "UB-14").is_none()
            && std::fs::read(file).is_ok_and(|b| has_unary_radius(&b))
        {
            eprintln!("{name} {mode}: UB-14 skipped (radius rule, oracle without UB-14)");
            return 0;
        }
        if theirs["phase"] == "pipeline" {
            let ours = fold_trace_file::<(), TraceError>(file.to_str().unwrap(), |_, (), _| Ok(()), |_| Ok(()));
            match ours {
                Err(r) => {
                    let r = r.to_ocaml();
                    assert_eq!(json!(r), *e, "{name} {mode}: trace reading error");
                    eprintln!("{name} {mode}: trace unreadable in both ({r})");
                    return 0;
                }
                Ok(_) => panic!("{name} {mode}: oracle raised {e} reading the trace, Rust read it"),
            }
        }
        panic!("{name} {mode}: oracle raised {e}");
    }
    let what = format!("{name} {mode}");
    let env = load_env(file);
    let hd = h::init_handler(env.clone()).unwrap();
    let p = build_parameter(&rd);
    let kasa = h::get_kasa_parameters(&p).clone();
    let mut error = ewp::empty_exceptions_caught_and_uncaught();
    let mut log_info = sp::init_log_info();
    let top = gc::Config { algo: AlgoType::TopDown, ..gc::CONFIG_SMALL_GRAPH };
    let mut stories: Vec<StoryIn> = Vec::new();
    for (si, s) in theirs["stories"].as_array().unwrap().iter().enumerate() {
        let w = format!("{what} story {si}");
        let steps = steps_of_v(&s["steps"]);
        let grid = grid_of_v(&s["grid"]);
        check_eq(&format!("{w}: rebuilt grid"), &grid_v(&grid), &s["grid"]);
        if mode == "causal" {
            let list: Vec<(Step, k::SideEffect)> = steps.iter().map(|st| (st.clone(), k::empty_side_effect())).collect();
            let g2 = k::build_grid(&list, true, &hd).unwrap();
            check_eq(&format!("{w}: build_grid"), &grid_v(&g2), &s["grid"]);
        }
        let dbg = ocaml_compat::format::asprint(|f| causal::debug_print_grid(f, &grid).unwrap());
        assert_eq!(ostr(&dbg), vstr(&s["debug"]), "{w}: debug_print_grid");
        let ids = causal::ids_of_grid(&grid);
        let (e, l, cut) = causal::cut(true, &kasa, &hd, log_info.clone(), error.clone(), &ids, &grid).unwrap();
        check_eq(&format!("{w}: cut"), &config_v(&cut), &s["cut"]);
        let (e, l, cut2) = causal::cut(false, &kasa, &hd, l, e, &ids, &grid).unwrap();
        check_eq(&format!("{w}: cut_noreduc"), &config_v(&cut2), &s["cut_noreduc"]);
        let (e, l, small) = causal::enrich_grid(&kasa, &hd, l, e, &gc::CONFIG_SMALL_GRAPH, &grid).unwrap();
        check_eq(&format!("{w}: small"), &enriched_v(&small), &s["small"]);
        let (e, l, big) = causal::enrich_grid(&kasa, &hd, l, e, &gc::CONFIG_BIG_GRAPH_WITHOUT_PROGRESS_BAR, &grid).unwrap();
        check_eq(&format!("{w}: big"), &enriched_v(&big), &s["big"]);
        let (e, l, topg) = causal::enrich_grid(&kasa, &hd, l, e, &top, &grid).unwrap();
        check_eq(&format!("{w}: top"), &enriched_v(&topg), &s["top"]);
        let stat = ocaml_compat::format::asprint(|f| causal::print_stat(f, &small));
        assert_eq!(ostr(&stat), vstr(&s["stat"]), "{w}: print_stat");
        let mut f = fold_collect::<Handler>(stop_after);
        let output = causal::fold_over_causal_past_of_obs(
            &kasa,
            &hd,
            l,
            e,
            &gc::CONFIG_BIG_GRAPH_WITHOUT_PROGRESS_BAR,
            &grid,
            &mut f,
            (0, Vec::new()),
        )
        .unwrap();
        check_eq(&format!("{w}: fold"), &fold_v(&output), &s["fold"]);
        let (e, l) = fold_errors(output);
        error = e;
        log_info = l;
        stories.push((Rc::new(grid), Rc::new(steps), s["info"].clone()));
    }
    // canonical forms
    let mut forms = Vec::new();
    for (g, _, _) in &stories {
        let (e, l, graph) = dag::graph_of_grid(&p, &hd, log_info.clone(), error.clone(), g).unwrap();
        let (e, l, c) = dag::canonicalize(&p, &hd, l, e, &graph);
        error = e;
        log_info = l;
        forms.push(c);
    }
    let mut cmp = Vec::new();
    for i in 0..forms.len() {
        for j in i + 1..forms.len() {
            cmp.push(json!(dag::compare_canonic(&forms[i], &forms[j]) as i64));
        }
    }
    check_eq(&format!("{what}: canonical order"), &Value::Array(cmp), &theirs["cmp"]);
    // tables
    let (bucket, sorted) = fill_table(&p, &hd, &stories, &mut log_info, &mut error);
    check_eq(&format!("{what}: bucket table"), &bucket, &theirs["tables"]["bucket"]);
    let p_list = h::use_fusion_sort(&p);
    let (list, _) = fill_table(&p_list, &hd, &stories, &mut log_info, &mut error);
    check_eq(&format!("{what}: list table"), &list, &theirs["tables"]["list"]);
    // pretty printing
    let (ct, label) = match mode {
        "weak" => ("weak", "Weakly"),
        "strong" => ("strong", "Strongly"),
        _ => ("", ""),
    };
    let mut files = 0;
    for (name, fmt) in [("dot", FormatCflow::Dot), ("html", FormatCflow::Html), ("json", FormatCflow::Json)] {
        let d = rd.join(format!("pp_{name}"));
        kappa_files::set_dir(d.to_str().unwrap());
        let (r, out, err) = capture(|| {
            causal::pretty_print(fmt, &kasa, &hd, log_info.clone(), error.clone(), &env, &gc::CONFIG_SMALL_GRAPH, ct, label, &sorted)
        });
        kappa_files::set_dir(rd.to_str().unwrap());
        let mut v = json!({"out": out, "err": err});
        match r {
            Ok((e, l)) => {
                error = e;
                log_info = l;
            }
            Err(x) => {
                v["exn"] = json!(x.to_printexc());
            }
        }
        check_eq(&format!("{what}: pretty_print {name} output"), &v, &theirs["pretty"][name]);
        files += compare_dirs(&d, &od.join(format!("pp_{name}")), &format!("{what}: pretty_print {name}"));
    }
    check_eq(&format!("{what}: error log"), &jv(&ewp::to_json(&error)), &theirs["errors"]);
    eprintln!("{what}: {} stories, {files} files", stories.len());
    stories.len()
}

#[test]
fn stories_match() {
    let Some(mut o) = spawn() else { return };
    let max = env_num("KAPPA_CAUSAL_MAX", 6);
    let mut rng = Lcg(42);
    let mut n = 0;
    for t in traces() {
        for mode in ["causal", "weak", "strong"] {
            let stop_after = if rng.next(2) == 0 { 0 } else { 1 + rng.next(4) as i64 };
            n += check_trace(&mut o, &t, mode, max, stop_after);
        }
    }
    eprintln!("{n} stories");
}
