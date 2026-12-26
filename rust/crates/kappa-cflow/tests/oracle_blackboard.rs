//! `blackboard_generation` (PB) and `blackboard` (B) vs OCaml
//! (`dev/oracle/oracle_blackboard.ml`, protocol in its header).
//!
//! For every trace of the list, the stories are obtained from the OCaml
//! oracle's `stories` command (OCaml Utilities: remove_events_after_last_obs,
//! split_init, make_unambiguous, causal prefixes of observable hits, then
//! cut, remove_pseudo_inverse_events); each
//! story is given, in several modes (weak, strong, causal, none; finite
//! caches; heuristics), to `oracle_blackboard` and to the Rust port: the
//! printed pre-blackboard, its interface (columns, mandatory events,
//! levels, side effects, events), the imported blackboard and a random
//! sequence of B operations (refine/set/overwrite/dec/branch/reset/... and
//! all the readers, with `print_blackboard` every few ops) must give the
//! same results, the same printed bytes and the same error log.
//!
//! Env: `KAPPA_BB_TRACES` = a file listing `t.json` paths (default: the
//! list of /data/fengs/kappa-hpc/runs/7/blackboard/traces, its first
//! `KAPPA_BB_LIMIT` (default 6) traces), `KAPPA_BB_OUT` = work directory,
//! `KAPPA_BB_OPS` = ops per run (default 150), `KAPPA_BB_STORIES` = stories
//! per stage (default 3).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_cflow::blackboard::{self as b, Blackboard, CaseAddress, CaseValue, EventCaseAddress};
use kappa_cflow::blackboard_generation::{self as pb, PredicateValue as PV};
use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::priority::{self, Level, Priorities};
use kappa_cflow::story_json::CurrentCompressionMode;
use kappa_logging::channel::Fmt;
use kappa_logging::loggers;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::kappa_files;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_params::story_profiling::{self as sp, LogInfo};
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::Site;
use kappa_trace::{SimulationInfo, Step};
use oracle_client::{patched_or_named, skip_requested, Oracle};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::rc::Rc;

fn env_num(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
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

fn traces() -> Vec<String> {
    let limit = env_num("KAPPA_BB_LIMIT", 6);
    // golden replay (oracle_client::golden): the traces frozen at recording
    if let Some(v) = frozen_traces(0, limit) {
        return v;
    }
    let list = std::env::var("KAPPA_BB_TRACES")
        .unwrap_or_else(|_| "/data/fengs/kappa-hpc/runs/7/blackboard/traces/list.txt".to_string());
    let v: Vec<String> = match std::fs::read_to_string(&list) {
        Ok(s) => s.lines().filter(|l| !l.is_empty()).take(limit).map(String::from).collect(),
        Err(_) => panic!("no trace list {list}"),
    };
    freeze_traces(0, v)
}

/// Golden record mode: copy the traces (made by the OCaml KaSim, outside
/// the repository) to `files/traces/<index>/t.json` and use the copies;
/// live: the traces as they are
fn freeze_traces(skip: usize, v: Vec<String>) -> Vec<String> {
    let Some(dir) = oracle_client::golden::files("traces") else { return v };
    v.iter()
        .enumerate()
        .map(|(i, t)| {
            let d = dir.join((skip + i).to_string());
            std::fs::create_dir_all(&d).unwrap();
            std::fs::copy(t, d.join("t.json")).unwrap();
            d.join("t.json").to_string_lossy().to_string()
        })
        .collect()
}

/// Golden replay: the frozen traces `skip..skip+limit` (all must exist)
fn frozen_traces(skip: usize, limit: usize) -> Option<Vec<String>> {
    if !oracle_client::golden::replaying() {
        return None;
    }
    let dir = oracle_client::golden::files("traces")?;
    let n = std::fs::read_dir(&dir).map(|r| r.count()).unwrap_or(0);
    let v: Vec<String> = (skip..(skip + limit).min(n))
        .map(|i| {
            let t = dir.join(i.to_string()).join("t.json");
            assert!(t.exists(), "golden: no frozen trace {}", t.display());
            t.to_string_lossy().to_string()
        })
        .collect();
    assert!(!v.is_empty(), "golden: no frozen traces in {}", dir.display());
    Some(v)
}

fn out_dir(sub: &str) -> String {
    let base = match std::env::var("KAPPA_BB_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bb-tests"),
    };
    let d = base.join(sub);
    std::fs::create_dir_all(&d).unwrap();
    d.to_str().unwrap().to_string()
}

// ---------------------------------------------------------------------------
// JSON encodings (as in the oracle)
// ---------------------------------------------------------------------------

fn kjson(j: &kappa_ds::json::Json) -> Value {
    let mut s = String::new();
    j.write(&mut s);
    let bytes = ocaml_compat::ostr::to_bytes(&s);
    serde_json::from_slice(&bytes).unwrap()
}

fn pv_json(x: PV) -> Value {
    match x {
        PV::Counter(i) => json!(["Counter", i]),
        PV::PointerToAgent(i) => json!(["PointerToAgent", i]),
        PV::InternalStateIs(i) => json!(["InternalStateIs", i]),
        PV::Defined => json!("Defined"),
        PV::Undefined => json!("Undefined"),
        PV::Present => json!("Present"),
        PV::Free => json!("Free"),
        PV::Bound => json!("Bound"),
        PV::BoundTo(a, b, c, d) => json!(["BoundTo", a, b, c, d]),
        PV::BoundToType(a, b) => json!(["BoundToType", a, b]),
        PV::Unknown => json!("Unknown"),
    }
}

fn pv_of_json(j: &Value) -> PV {
    if let Some(s) = j.as_str() {
        return match s {
            "Defined" => PV::Defined,
            "Undefined" => PV::Undefined,
            "Present" => PV::Present,
            "Free" => PV::Free,
            "Bound" => PV::Bound,
            _ => PV::Unknown,
        };
    }
    let a = j.as_array().unwrap();
    let i = |k: usize| a[k].as_i64().unwrap();
    match a[0].as_str().unwrap() {
        "Counter" => PV::Counter(i(1)),
        "PointerToAgent" => PV::PointerToAgent(i(1) as usize),
        "InternalStateIs" => PV::InternalStateIs(i(1) as usize),
        "BoundTo" => PV::BoundTo(i(1), i(2) as usize, i(3) as usize, i(4) as usize),
        "BoundToType" => PV::BoundToType(i(1) as usize, i(2) as usize),
        x => panic!("pv {x}"),
    }
}

fn cv_json(x: &CaseValue) -> Value {
    match *x {
        CaseValue::State(p) => json!(["State", pv_json(p)]),
        CaseValue::Counter(i) => json!(["Counter", i]),
        CaseValue::Pointer(i) => json!(["Pointer", i]),
        CaseValue::Boolean(b) => json!(["Bool", b]),
    }
}

fn cv_of_json(j: &Value) -> CaseValue {
    let a = j.as_array().unwrap();
    match a[0].as_str().unwrap() {
        "State" => CaseValue::State(pv_of_json(&a[1])),
        "Counter" => CaseValue::Counter(a[1].as_i64().unwrap()),
        "Pointer" => CaseValue::Pointer(a[1].as_i64().unwrap()),
        _ => CaseValue::Boolean(a[1].as_bool()),
    }
}

const LEVELS: [Level; 7] = [
    Level::Highest,
    Level::High,
    Level::AboveAverage,
    Level::Average,
    Level::BellowAverage,
    Level::Low,
    Level::Lowest,
];

fn ca_of_json(j: &Value) -> CaseAddress {
    let a = j.as_array().unwrap();
    let i = |k: usize| a[k].as_i64().unwrap();
    let eca = |p: i64, s: i64| b::build_event_case_address(p, s);
    match a[0].as_str().unwrap() {
        "NUECL" => CaseAddress::NUnresolvedEventsInColumnAtLevel(i(1), LEVELS[i(2) as usize]),
        "NUEC" => CaseAddress::NUnresolvedEventsInColumn(i(1)),
        "Next" => CaseAddress::PointerToNext(eca(i(1), i(2))),
        "After" => CaseAddress::ValueAfter(eca(i(1), i(2))),
        "Before" => CaseAddress::ValueBefore(eca(i(1), i(2))),
        "Prev" => CaseAddress::PointerToPrevious(eca(i(1), i(2))),
        "NUE" => CaseAddress::NUnresolvedEvents,
        "NUEL" => CaseAddress::NUnresolvedEventsAtLevel(LEVELS[i(1) as usize]),
        "Exist" => CaseAddress::Exist(eca(i(1), i(2))),
        "Keep" => CaseAddress::KeepEvent(i(1)),
        x => panic!("addr {x}"),
    }
}

fn eca_json(x: &EventCaseAddress) -> Value {
    json!([x.column_predicate_id, x.row_short_event_id])
}

fn info_json(i: &Option<SimulationInfo<()>>) -> Value {
    match i {
        None => Value::Null,
        Some(i) => json!([i.story_id, i.story_event, format!("{:x}", i.story_time.to_bits())]),
    }
}

fn side_json(l: &[Site<Agent>]) -> Value {
    Value::Array(l.iter().map(|((id, name), site)| json!([id, name, site])).collect())
}

fn step_json(s: &Step) -> Value {
    kjson(&kappa_trace::step_to_yojson(s))
}

fn errors_json(e: &Errors) -> Value {
    kjson(&ewp::to_json(e))
}

fn parse_step(s: &str) -> Step {
    kappa_trace::read::step_of_string(&ocaml_compat::ostr::to_bytes(s))
        .unwrap_or_else(|e| panic!("step {s}: {}", e.to_ocaml()))
}

// ---------------------------------------------------------------------------
// the Rust side of a request
// ---------------------------------------------------------------------------

struct Ctx {
    p: Parameter,
    h: Handler,
    fmt: Fmt,
    last: usize,
    error: Errors,
    log: LogInfo,
}

impl Ctx {
    fn out(&mut self) -> Value {
        self.fmt.print_flush();
        let c = self.fmt.contents();
        let s: String = c[self.last..].iter().map(|&b| b as char).collect();
        self.last = c.len();
        Value::String(s)
    }
}

struct Run {
    mode: &'static str,
    cache: Option<i64>,
    heuristic: Option<&'static str>,
}

fn heuristic_of(h: Option<&str>) -> Option<Priorities> {
    match h {
        Some("weak") => Some(priority::WEAK),
        Some("strong") => Some(priority::STRONG),
        Some("causal") => Some(priority::CAUSAL),
        _ => None,
    }
}

fn setup(trace: &str, dir: &str, run: &Run) -> Ctx {
    kappa_files::set_dir(dir);
    let (env, ()) = kappa_trace::fold_trace_file::<(), kappa_trace::TraceError>(trace, |_, a, _| Ok(a), |_| Ok(())).unwrap();
    let handler = h::init_handler(Rc::new(env)).unwrap();
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    let p = h::set_log_step(&p, true);
    let p = h::set_debugging_mode(&p, false);
    let p = h::do_not_bound_itterations(&p);
    let p = h::use_bucket_sort(&p);
    let p = match run.mode {
        "weak" => h::set_compression_weak(&p),
        "strong" => h::set_compression_strong(&p),
        "causal" => Parameter { current_compression_mode: Some(CurrentCompressionMode::Causal), ..p.clone() },
        _ => h::set_compression_none(&p),
    };
    let p = match run.cache {
        Some(n) => Parameter { cache_size: Some(n), ..p },
        None => p,
    };
    let fmt = Fmt::buffer();
    let logger = loggers::open_logger_from_formatter(None, &fmt);
    let p = h::set_debugging_channel(&p, logger.clone());
    let p = h::set_logger(&p, logger);
    Ctx { p, h: handler, fmt, last: 0, error: ewp::empty_exceptions_caught_and_uncaught(), log: sp::init_log_info() }
}

/// the "pre" part of the answer
fn rust_pre(ctx: &mut Ctx, steps: &[Step], run: &Run) -> Value {
    let heuristic = heuristic_of(run.heuristic);
    let (p, hd) = (&ctx.p.clone(), &ctx.h.clone());
    let (e, l, mut bb) = pb::init(p, hd, ctx.log.clone(), ctx.error.clone());
    let (mut e, mut l, mut i) = (e, l, pb::ZERO_STEP_ID);
    for s in steps {
        let r = match run.mode {
            "strong" => pb::add_step_up_to_iso(p, hd, l, e, s, bb, i),
            "weak" | "causal" => pb::add_step(p, hd, l, e, s, bb, i),
            _ => Ok((e, l, (bb, i))),
        };
        let (e2, l2, (bb2, i2)) = r.unwrap();
        e = e2;
        l = l2;
        bb = bb2;
        i = i2;
    }
    let (e, l, bb) = pb::finalize(heuristic.as_ref(), p, hd, l, e, bb);
    let (e, l, ()) = pb::print_preblackboard(p, hd, l, e, &bb);
    let print = ctx.out();
    let (e, l, n_events) = pb::n_events(p, hd, l, e, &bb);
    let (mut e, mut l, n_predicates) = pb::n_predicates(p, hd, l, e, &bb);
    let mut columns = Vec::new();
    for pid in 0..n_predicates {
        let (e2, l2, n) = pb::n_events_per_predicate(p, hd, l, e, &bb, pid);
        let (e2, l2, list) = pb::event_list_of_predicate(p, hd, l2, e2, &bb, pid);
        e = e2;
        l = l2;
        let list: Vec<Value> =
            list.iter().map(|&(eid, seid, t, a)| json!([eid, seid, pv_json(t), pv_json(a)])).collect();
        columns.push(json!([n, list]));
    }
    let (e, l, mandatory) = pb::mandatory_events(p, hd, l, e, &bb);
    let (e, l, fict) = pb::get_fictitious_observable(p, hd, l, e, &bb);
    let levels: Vec<Value> =
        pb::levels(&bb).as_slice().iter().map(|x| json!(priority::string_of_level(*x))).collect();
    let side_effects: Vec<Value> = bb.pre_side_effect_of_event.as_slice().iter().map(|x| side_json(x)).collect();
    let events: Vec<Value> = bb.pre_event.as_slice().iter().map(step_json).collect();
    ctx.error = e.clone();
    ctx.log = l;
    json!({
        "print": print,
        "n_events": n_events,
        "n_predicates": n_predicates,
        "columns": columns,
        "mandatory": mandatory.iter().map(|(l, i)| json!([l, info_json(i)])).collect::<Vec<_>>(),
        "fict": fict,
        "levels": levels,
        "side_effects": side_effects,
        "events": events,
        "errors": errors_json(&e),
    })
}

fn rust_import(ctx: &mut Ctx, steps: &[Step], run: &Run) -> (Value, Blackboard) {
    let heuristic = heuristic_of(run.heuristic);
    let (e, l, bb) = b::import(heuristic.as_ref(), &ctx.p, &ctx.h, ctx.log.clone(), ctx.error.clone(), steps).unwrap();
    let (e, l, ()) = b::print_blackboard(&ctx.p, &ctx.h, l, e, &bb);
    let v = json!({"print": ctx.out(), "errors": errors_json(&e)});
    ctx.error = e;
    ctx.log = l;
    (v, bb)
}

fn rust_op(ctx: &mut Ctx, bb: &mut Blackboard, op: &Value) -> Value {
    let a = op.as_array().unwrap();
    let name = a[0].as_str().unwrap();
    let i = |k: usize| a[k].as_i64().unwrap();
    let eca = |p: i64, s: i64| b::build_event_case_address(p, s);
    let (p, hd) = (ctx.p.clone(), ctx.h.clone());
    let (p, hd) = (&p, &hd);
    let e = ctx.error.clone();
    let l = ctx.log.clone();
    macro_rules! upd {
        ($e:expr, $l:expr) => {{
            ctx.error = $e;
            ctx.log = $l;
        }};
    }
    let r = match name {
        "get" => {
            let (e, l, v) = b::get(p, hd, l, e, &ca_of_json(&a[1]), bb);
            upd!(e, l);
            cv_json(&v)
        }
        "set" | "overwrite" => {
            let f = if name == "set" { b::set } else { b::overwrite };
            let (e, l, b2) = f(p, hd, l, e, &ca_of_json(&a[1]), &cv_of_json(&a[2]), bb.clone());
            upd!(e, l);
            *bb = b2;
            Value::Null
        }
        "refine" => {
            let (e, l, (b2, r)) = b::refine(p, hd, l, e, &ca_of_json(&a[1]), &cv_of_json(&a[2]), bb.clone());
            upd!(e, l);
            *bb = b2;
            json!(if b::is_failed(r) {
                "Fail"
            } else if b::is_succeeded(r) {
                "Success"
            } else {
                "Ignore"
            })
        }
        "dec" => {
            let (e, l, b2) = b::dec(p, hd, l, e, &ca_of_json(&a[1]), bb.clone());
            upd!(e, l);
            *bb = b2;
            Value::Null
        }
        "branch" | "reset" | "reset_init" => {
            let f = match name {
                "branch" => b::branch,
                "reset" => b::reset_last_branching,
                _ => b::reset_init,
            };
            let (e, l, b2) = f(p, hd, l, e, bb.clone());
            upd!(e, l);
            *bb = b2;
            Value::Null
        }
        "is_selected" => {
            let (e, l, r) = b::is_selected_event(p, hd, l, e, i(1), bb);
            upd!(e, l);
            json!(r)
        }
        "case_list" => {
            let (e, l, r) = b::case_list_of_eid(p, hd, l, e, bb, i(1));
            upd!(e, l);
            Value::Array(r.iter().map(eca_json).collect())
        }
        "up" | "down" => {
            let f = if name == "up" { b::follow_pointer_up } else { b::follow_pointer_down };
            let (e, l, r) = f(p, hd, l, e, bb, &eca(i(1), i(2)));
            upd!(e, l);
            eca_json(&r)
        }
        "exist_case" => {
            let (e, l, r) = b::exist_case(p, hd, l, e, bb, &eca(i(1), i(2)));
            upd!(e, l);
            json!(r)
        }
        "static" => {
            let (e, l, (s, eid, t, ac)) = b::get_static(p, hd, l, e, bb, &eca(i(1), i(2)));
            upd!(e, l);
            json!([s, eid, pv_json(t), pv_json(ac)])
        }
        "boundary" => {
            let (e, l, r) = b::is_boundary(p, hd, l, e, bb, &eca(i(1), i(2)));
            upd!(e, l);
            json!(r)
        }
        "translate" => {
            let (e, l, r) = b::translate_blackboard(p, hd, l, e, bb);
            upd!(e, l);
            Value::Array(r.iter().map(|(s, se)| json!([step_json(s), side_json(se)])).collect())
        }
        "maximal" => {
            let (e, l, r) = b::is_maximal_solution(p, hd, l, e, bb);
            upd!(e, l);
            json!(r)
        }
        "cut" => {
            let li: Vec<i64> = a[1].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
            let (e, l, (b2, r)) = b::cut(p, hd, l, e, bb.clone(), &li);
            upd!(e, l);
            *bb = b2;
            json!(r)
        }
        "print" => {
            let (e, l, ()) = b::print_blackboard(p, hd, l, e, bb);
            upd!(e, l);
            Value::Null
        }
        "print_stack" => {
            let (e, l, ()) = b::print_stack(p, hd, l, e, bb);
            upd!(e, l);
            Value::Null
        }
        "print_eca" => {
            let (e, l, ()) = b::print_event_case_address(p, hd, l, e, bb, &eca(i(1), i(2)));
            upd!(e, l);
            Value::Null
        }
        "level" => {
            let (e, l, r) = b::level_of_event(p, hd, l, e, bb, i(1));
            upd!(e, l);
            json!(priority::string_of_level(r))
        }
        "nue_pid" => json!(b::get_n_unresolved_events_of_pid(bb, i(1))),
        "nue_pid_level" => json!(b::get_n_unresolved_events_of_pid_by_level(bb, i(1), LEVELS[i(2) as usize])),
        "first" => json!(b::get_first_linked_event(bb, i(1))),
        "last" => json!(b::get_last_linked_event(bb, i(1))),
        "depth" => json!(b::get_stack_depth(bb)),
        "forced" => Value::Array(b::forced_events(bb).iter().map(|(l, inf)| json!([l, info_json(inf)])).collect()),
        "side_effect" => side_json(&b::side_effect_of_event(bb, i(1))),
        "event" => step_json(&b::get_event(bb, i(1))),
        "nue" => json!(b::get_n_unresolved_events(bb)),
        "pvcv" => {
            let (e, l, r) = b::predicate_value_of_case_value(p, hd, l, e, &cv_of_json(&a[1]));
            upd!(e, l);
            pv_json(r)
        }
        "xls" => {
            let prefix = a[1].as_str().unwrap();
            let (e, l, ()) = b::export_blackboard_to_xls(p, hd, l, e, prefix, i(2), i(3), bb).unwrap();
            upd!(e, l);
            let f = kappa_files::path(&format!("{prefix}_{}_{}.sxw", i(2), i(3)));
            let bytes = std::fs::read(ocaml_compat::ostr::to_bytes(&f).iter().map(|&c| c as char).collect::<String>())
                .unwrap_or_default();
            Value::String(bytes.iter().map(|&b| b as char).collect())
        }
        x => panic!("op {x}"),
    };
    json!({"r": r, "out": ctx.out()})
}

// ---------------------------------------------------------------------------
// random operations
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: i64) -> i64 {
        if n <= 0 {
            0
        } else {
            (self.next() % n as u64) as i64
        }
    }
    fn chance(&mut self, k: u64) -> bool {
        self.next().is_multiple_of(k)
    }
}

fn gen_ops(ctx: &Ctx, bb: &Blackboard, n: usize, seed: u64) -> Vec<Value> {
    let mut r = Rng(seed.wrapping_mul(2654435761).wrapping_add(88172645463325252));
    let npred = b::get_npredicate_id(bb);
    let neid = b::get_n_eid(bb);
    let mut pool: Vec<PV> = vec![PV::Defined, PV::Undefined, PV::Unknown, PV::Free, PV::Bound, PV::Present];
    for pid in 0..npred.min(60) {
        let last = b::get_last_linked_event(bb, pid).unwrap_or(0);
        for s in 0..=last.min(6) {
            let (_, _, (_, _, t, a)) =
                b::get_static(&ctx.p, &ctx.h, ctx.log.clone(), ctx.error.clone(), bb, &b::build_event_case_address(pid, s));
            pool.push(t);
            pool.push(a);
            for w in pb::weakening(t) {
                pool.push(w)
            }
        }
    }
    let mut ops = Vec::new();
    let mut xls_done = false;
    for k in 0..n {
        let pid = if npred > 0 && !r.chance(40) { r.below(npred) } else { npred + r.below(2) };
        let last = b::get_last_linked_event(bb, pid).unwrap_or(0);
        let seid = r.below(last + 1);
        let eid = if r.chance(30) { neid + r.below(3) } else { r.below(neid.max(1)) };
        let lvl = r.below(7);
        let pv = pool[r.below(pool.len() as i64) as usize];
        let state = json!(["State", pv_json(pv)]);
        let boolv = match r.below(3) {
            0 => json!(["Bool", null]),
            1 => json!(["Bool", true]),
            _ => json!(["Bool", false]),
        };
        let counter = json!(["Counter", r.below(5)]);
        let any_value = |r: &mut Rng| match r.below(4) {
            0 => state.clone(),
            1 => boolv.clone(),
            2 => counter.clone(),
            _ => json!(["Pointer", seid]),
        };
        let wrong = r.chance(12);
        let op = match r.below(30) {
            0..=5 => {
                // refine a value or a selection
                if r.chance(2) {
                    let v = if wrong { any_value(&mut r) } else { state.clone() };
                    json!(["refine", ["After", pid, seid], v])
                } else if r.chance(2) {
                    let v = if wrong { any_value(&mut r) } else { boolv.clone() };
                    json!(["refine", ["Exist", pid, seid], v])
                } else {
                    let v = if wrong { any_value(&mut r) } else { boolv.clone() };
                    json!(["refine", ["Keep", eid], v])
                }
            }
            6..=7 => {
                // counters
                let addr = match r.below(4) {
                    0 => json!(["NUE"]),
                    1 => json!(["NUEL", lvl]),
                    2 => json!(["NUEC", pid]),
                    _ => json!(["NUECL", pid, lvl]),
                };
                if r.chance(2) {
                    json!(["dec", if wrong { json!(["After", pid, seid]) } else { addr }])
                } else {
                    let v = if wrong { any_value(&mut r) } else { counter.clone() };
                    json!([if r.chance(2) { "set" } else { "overwrite" }, addr, v])
                }
            }
            8 => {
                // pointers (forward next / backward previous only)
                if r.chance(2) {
                    let v = json!(["Pointer", seid + 1 + r.below((last - seid).max(0))]);
                    let v = if seid >= last { json!(["Pointer", last]) } else { v };
                    json!(["overwrite", ["Next", pid, seid], v])
                } else {
                    json!(["overwrite", ["Prev", pid, seid], ["Pointer", r.below(seid.max(1))]])
                }
            }
            9 => {
                let v = if wrong { any_value(&mut r) } else { state.clone() };
                json!([if r.chance(2) { "set" } else { "overwrite" }, ["After", pid, seid], v])
            }
            10 => {
                if wrong {
                    json!(["set", ["Before", pid, seid], state.clone()])
                } else {
                    json!(["overwrite", ["Exist", pid, seid], boolv.clone()])
                }
            }
            11..=12 => json!(["branch"]),
            13..=14 => json!(["reset"]),
            15 => {
                if r.chance(4) {
                    json!(["reset_init"])
                } else {
                    json!(["print_stack"])
                }
            }
            16 => {
                let addr = match r.below(10) {
                    0 => json!(["NUECL", pid, lvl]),
                    1 => json!(["NUEC", pid]),
                    2 => json!(["Next", pid, seid]),
                    3 => json!(["After", pid, seid]),
                    4 => json!(["Before", pid, seid]),
                    5 => json!(["Prev", pid, seid]),
                    6 => json!(["NUE"]),
                    7 => json!(["NUEL", lvl]),
                    8 => json!(["Exist", pid, seid]),
                    _ => json!(["Keep", eid]),
                };
                json!(["get", addr])
            }
            17 => json!(["is_selected", eid]),
            18 => json!(["case_list", eid.min(neid.max(1) - 1).max(0)]),
            19 => json!([if r.chance(2) { "up" } else { "down" }, pid, seid]),
            20 => json!([if r.chance(2) { "exist_case" } else { "static" }, pid, seid]),
            21 => json!([if r.chance(2) { "boundary" } else { "print_eca" }, pid, seid]),
            22 => json!([if r.chance(2) { "translate" } else { "maximal" }]),
            23 => {
                let forced = b::forced_events(bb);
                let li: Vec<i64> = if !forced.is_empty() && r.chance(2) {
                    forced[0].0.clone()
                } else {
                    (0..1 + r.below(3)).map(|_| r.below(neid.max(1))).filter(|&x| x < neid).collect()
                };
                json!(["cut", li])
            }
            24 => json!(["level", eid]),
            25 => {
                if r.chance(2) {
                    json!(["nue_pid", pid])
                } else {
                    json!(["nue_pid_level", pid, lvl])
                }
            }
            26 => {
                let name = ["first", "last", "depth", "forced", "nue"][r.below(5) as usize];
                json!([name, pid])
            }
            27 => json!([if r.chance(2) { "side_effect" } else { "event" }, eid]),
            28 => json!(["pvcv", any_value(&mut r)]),
            _ => {
                if !xls_done && r.chance(3) {
                    xls_done = true;
                    json!(["xls", "bbtest", seed as i64 % 1000, k as i64])
                } else {
                    json!(["print"])
                }
            }
        };
        // ops without arguments
        let op = match op[0].as_str().unwrap() {
            "depth" | "forced" | "nue" => json!([op[0]]),
            _ => op,
        };
        ops.push(op);
        if k % 8 == 7 {
            ops.push(json!(["print"]));
        }
    }
    ops
}

// ---------------------------------------------------------------------------
// comparison
// ---------------------------------------------------------------------------

fn first_diff(a: &str, b: &str) -> String {
    let i = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let lo = i.saturating_sub(300);
    let ctx = |s: &str| s.get(lo..(i + 200).min(s.len())).unwrap_or("").to_string();
    format!("at byte {i}:\n--- ocaml:\n{}\n--- rust:\n{}", ctx(a), ctx(b))
}

fn compare(what: &str, o: &Value, r: &Value) -> Result<(), String> {
    if o == r {
        return Ok(());
    }
    match (o, r) {
        (Value::String(a), Value::String(b)) => Err(format!("{what}: {}", first_diff(a, b))),
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in a {
                compare(&format!("{what}.{k}"), v, b.get(k).unwrap_or(&Value::Null))?;
            }
            for k in b.keys() {
                if !a.contains_key(k) {
                    return Err(format!("{what}: extra key {k} in rust"));
                }
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                compare(&format!("{what}[{i}]"), x, y)?;
            }
            Ok(())
        }
        _ => {
            let s = |v: &Value| {
                let s = v.to_string();
                if s.len() > 2000 {
                    format!("{}...", &s[..2000])
                } else {
                    s
                }
            };
            Err(format!("{what}:\n  ocaml: {}\n  rust:  {}", s(o), s(r)))
        }
    }
}

fn stories(oracle: &mut Oracle, trace: &str, dir: &str, per_stage: usize) -> Vec<Value> {
    let req = json!({"cmd": "stories", "trace": trace, "dir": dir, "per_stage": per_stage});
    // a trace whose model OCaml cannot load (Model.of_yojson raises, as in
    // KaStor itself) gives no story: skipped
    match oracle.call(&req) {
        Ok(ans) => match ans["stories"].as_array() {
            Some(l) => l.clone(),
            None => panic!("{trace}: stories: {ans}"),
        },
        Err(e) => {
            eprintln!("SKIP {trace}: {e:?}");
            Vec::new()
        }
    }
}

const RUNS: [Run; 7] = [
    Run { mode: "weak", cache: None, heuristic: None },
    Run { mode: "strong", cache: None, heuristic: None },
    Run { mode: "causal", cache: None, heuristic: None },
    Run { mode: "none", cache: None, heuristic: None },
    Run { mode: "weak", cache: Some(1), heuristic: Some("strong") },
    Run { mode: "strong", cache: Some(2), heuristic: Some("weak") },
    Run { mode: "strong", cache: None, heuristic: Some("causal") },
];

#[test]
fn blackboard_vs_ocaml() {
    let Some(mut oracle) = spawn("oracle_blackboard") else { return };
    let n_ops = env_num("KAPPA_BB_OPS", 150);
    let per_stage = env_num("KAPPA_BB_STORIES", 3);
    let mut failures = Vec::new();
    let mut n_runs = 0;
    let mut stats: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for (ti, trace) in traces().iter().enumerate() {
        let kdir = out_dir(&format!("kastor{ti}"));
        let stories = stories(&mut oracle, trace, &kdir, per_stage);
        for (si, story) in stories.iter().enumerate() {
            let step_strings: Vec<String> =
                story.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
            let steps: Vec<Step> = step_strings.iter().map(|s| parse_step(s)).collect();
            for (ri, run) in RUNS.iter().enumerate() {
                let tag = format!("{trace} story {si} run {ri} ({}, {:?}, {:?})", run.mode, run.cache, run.heuristic);
                let odir = out_dir(&format!("o{ti}_{si}_{ri}"));
                let rdir = out_dir(&format!("r{ti}_{si}_{ri}"));
                let mut ctx = setup(trace, &rdir, run);
                let pre = rust_pre(&mut ctx, &steps, run);
                let (import, mut bb) = rust_import(&mut ctx, &steps, run);
                let seed = (ti * 1000 + si * 10 + ri) as u64 + 1;
                let ops = gen_ops(&ctx, &bb, n_ops, seed);
                let mut rops = Vec::new();
                for op in &ops {
                    let r = rust_op(&mut ctx, &mut bb, op);
                    if op[0] == "refine" {
                        let k = r["r"].as_str().unwrap_or("?").to_string();
                        *stats.entry(k).or_insert(0usize) += 1;
                    } else if op[0] == "xls" && r["r"].as_str().is_some_and(|x| !x.is_empty()) {
                        *stats.entry("xls".to_string()).or_insert(0usize) += 1;
                    } else if op[0] == "reset" {
                        *stats.entry(format!("reset at depth {}", (b::get_stack_depth(&bb) + 1).min(3))).or_insert(0usize) += 1;
                    }
                    rops.push(r);
                }
                let mine = json!({"pre": pre, "import": import, "ops": rops, "errors": errors_json(&ctx.error)});
                let req = json!({"cmd": "bb", "trace": trace, "dir": odir, "steps": step_strings,
                    "mode": run.mode, "cache_size": run.cache, "heuristic": run.heuristic, "ops": ops});
                let theirs = oracle.call(&req).unwrap();
                n_runs += 1;
                if let Some(e) = theirs.get("exn").or_else(|| theirs.get("error")) {
                    failures.push(format!("{tag}: ocaml raised {e}"));
                    continue;
                }
                if let Err(d) = compare("answer", &theirs, &mine) {
                    let op_hint = d
                        .strip_prefix("answer.ops[")
                        .and_then(|s| s.split(']').next())
                        .and_then(|s| s.parse::<usize>().ok())
                        .map(|i| format!(" (op {i} = {})", ops[i]))
                        .unwrap_or_default();
                    failures.push(format!("{tag}{op_hint}: {d}"));
                    eprintln!("FAIL {}", failures.last().unwrap());
                }
            }
        }
    }
    eprintln!("{n_runs} runs, {} failures; op stats {stats:?}", failures.len());
    assert!(failures.is_empty(), "{} failures, first: {}", failures.len(), failures[0]);
}
