//! `propagation_heuristics` (PH) and `generic_branch_and_cut_solver` (S)
//! vs OCaml (`dev/oracle/oracle_heuristics.ml`, protocol in its header).
//!
//! For every trace of the list, the story inputs are obtained from
//! `oracle_blackboard`'s `stories` command (OCaml Utilities:
//! remove_events_after_last_obs, split_init, make_unambiguous, causal
//! prefixes of the observable hits, cut, remove_pseudo_inverse_events);
//! each one is compressed weakly and strongly (first story per observable,
//! and all stories per observable) by
//! - a replica of `Utilities.compress` (utilities.ml 616-735, ported later
//!   by another agent): the resulting traces, the bytes written on
//!   stdout/stderr, the error log, `Priority.n_branch`;
//! - the solver stack directly (`B.import`, `PH.forced_events`,
//!   `S.compress`): failure, every story with its side effects, the error
//!   log, `n_branch` and the propagation counters of the profiling
//!   information (a fingerprint of the search path),
//!
//! and the two sides must agree exactly. Also on mutants of the stories
//! (`KAPPA_HEUR_MUTANTS`, default 4 per trace: 1 to 3 non-observable steps
//! dropped), which give failing compressions.
//!
//! Env: `KAPPA_HEUR_TRACES` = a file listing `t.json` paths (default: the
//! blackboard agent's list /data/fengs/kappa-hpc/runs/7/blackboard/traces/
//! list.txt), `KAPPA_HEUR_LIMIT` = number of traces (default 4),
//! `KAPPA_HEUR_SKIP` = traces to skip first, `KAPPA_HEUR_STORIES` = stories
//! per stage (default 4), `KAPPA_HEUR_ALL` = also the all-stories mode
//! (default 1; exhaustive, so only on stories of at most
//! `KAPPA_HEUR_ALL_MAX` (default 16) steps), `KAPPA_HEUR_OUT` = work
//! directory.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_cflow::blackboard::{self as b, BResult};
use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::generic_branch_and_cut_solver as s;
use kappa_cflow::kappa_instantiation as k;
use kappa_cflow::priority;
use kappa_cflow::propagation_heuristics as ph;
use kappa_logging::channel::Fmt;
use kappa_logging::exn::Exn;
use kappa_logging::loggers;
use kappa_params::exception;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::kappa_files;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use kappa_params::story_profiling::{self as sp, LogInfo, StepKind};
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::Site;
use kappa_trace::Step;
use ocaml_compat::stdio;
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
    let limit = env_num("KAPPA_HEUR_LIMIT", 4);
    let skip = env_num("KAPPA_HEUR_SKIP", 0);
    // golden replay (oracle_client::golden): the traces frozen at recording
    if let Some(v) = frozen_traces(skip, limit) {
        return v;
    }
    let list = std::env::var("KAPPA_HEUR_TRACES")
        .unwrap_or_else(|_| "/data/fengs/kappa-hpc/runs/7/blackboard/traces/list.txt".to_string());
    let v: Vec<String> = match std::fs::read_to_string(&list) {
        Ok(s) => s.lines().filter(|l| !l.is_empty()).skip(skip).take(limit).map(String::from).collect(),
        Err(_) => panic!("no trace list {list}"),
    };
    freeze_traces(skip, v)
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
    let base = match std::env::var("KAPPA_HEUR_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("heur-tests"),
    };
    let d = base.join(sub);
    std::fs::create_dir_all(&d).unwrap();
    d.to_str().unwrap().to_string()
}

fn kjson(j: &kappa_ds::json::Json) -> Value {
    let mut s = String::new();
    j.write(&mut s);
    let bytes = ocaml_compat::ostr::to_bytes(&s);
    serde_json::from_slice(&bytes).unwrap()
}

fn step_json(s: &Step) -> Value {
    kjson(&kappa_trace::step_to_yojson(s))
}

fn steps_json(l: &[Step]) -> Value {
    Value::Array(l.iter().map(step_json).collect())
}

fn side_json(l: &[Site<Agent>]) -> Value {
    Value::Array(l.iter().map(|((id, name), site)| json!([id, name, site])).collect())
}

fn errors_json(e: &Errors) -> Value {
    kjson(&ewp::to_json(e))
}

fn parse_step(s: &str) -> Step {
    kappa_trace::read::step_of_string(&ocaml_compat::ostr::to_bytes(s))
        .unwrap_or_else(|e| panic!("step {s}: {}", e.to_ocaml()))
}

fn bytes_string(v: &[u8]) -> Value {
    Value::String(v.iter().map(|&b| char::from(b)).collect())
}

fn flush_std() {
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
}

/// Runs `f` with stdout/stderr captured
fn capture<T>(f: impl FnOnce() -> T) -> (T, Value, Value) {
    flush_std();
    stdio::capture(true);
    let r = f();
    flush_std();
    let (o, e) = stdio::capture(false).unwrap();
    (r, bytes_string(&o), bytes_string(&e))
}

fn setup(trace: &str, dir: &str, all: bool) -> (Parameter, Handler) {
    kappa_files::set_dir(dir);
    kappa_cflow::parameter::set_time_independent(true);
    let (env, ()) = kappa_trace::fold_trace_file::<(), kappa_trace::TraceError>(trace, |_, a, _| Ok(a), |_| Ok(())).unwrap();
    let handler = h::init_handler(Rc::new(env)).unwrap();
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    let p = h::set_log_step(&p, true);
    let p = h::set_debugging_mode(&p, false);
    let p = h::do_not_bound_itterations(&p);
    let p = h::use_bucket_sort(&p);
    let p = h::set_compression_none(&p);
    let p = if all { h::set_all_stories_per_obs(&p) } else { p };
    (p, handler)
}

type Res<T> = Result<(Errors, LogInfo, T), Exn>;

/// Replica of `Utilities.compress` (weak/strong case, no heuristic,
/// not in server mode)
fn utilities_compress(p: &Parameter, hd: &Handler, log_info: LogInfo, error: Errors, trace: Vec<Step>) -> Res<Vec<Vec<Step>>> {
    let weak = p.current_compression_mode == Some(kappa_cflow::story_json::CurrentCompressionMode::Weak);
    let kind = if weak { StepKind::WeakCompression } else { StepKind::StrongCompression };
    let kasa = h::get_kasa_parameters(p);
    let size = trace.len() as i64;
    let (error, log_info) = sp::add_event(kasa, error, kind.clone(), Some(&mut || size), log_info);
    let (error, log_info, blackboard) = b::import(None, p, hd, log_info, error, &trace)?;
    let (error, log_info, list) = ph::forced_events(p, hd, log_info, error, &blackboard);
    let list_order = list.first().map(|x| x.0.clone()).unwrap_or_default();
    let (error, log_info, (_blackboard, output, list)) = s::compress(p, hd, log_info, error, blackboard, list_order)?;
    // List.rev_map
    let list: Vec<Vec<Step>> = list.iter().rev().map(|pre| k::clean_events(s::translate_result(pre))).collect();
    let log_info = sp::set_story_research_time(log_info);
    let (error, log_info) = sp::close_event(kasa, error, kind, Some(&mut || size), log_info);
    let (error, ()) = if b::is_failed(output) {
        exception::warn(kasa, error, ("core/cflow/utilities.ml", 692), "One compression has failed", Exn::Exit, ())
    } else {
        (error, ())
    };
    Ok((error, log_info, list))
}

/// The propagation counters (`dump_complete_log` without the times)
fn counters(p: &Parameter, log_info: &LogInfo) -> Value {
    let fmt = Fmt::buffer();
    let logger = loggers::open_logger_from_formatter(None, &fmt);
    let kasa = Parameters { compression_status: logger, ..h::get_kasa_parameters(p).clone() };
    sp::dump_complete_log(&kasa, log_info);
    fmt.print_flush();
    let s: String = fmt.contents().iter().map(|&b| char::from(b)).collect();
    Value::Array(
        s.split('\n')
            .filter(|l| !(l.len() >= 4 && (l.starts_with("Ella") || l.starts_with("Stor"))))
            .map(|l| Value::String(l.to_string()))
            .collect(),
    )
}

fn story_json(story: &BResult) -> Value {
    Value::Array(story.iter().map(|(s, se)| json!([step_json(s), side_json(se)])).collect())
}

fn rust_side(trace: &str, dir: &str, steps: &[Step], weak: bool, all: bool, n_story: i64, n_branch: i64) -> Value {
    let (p, hd) = setup(trace, dir, all);
    let reset = || {
        priority::set_n_story(n_story);
        priority::set_n_branch(n_branch);
    };
    // utilities
    reset();
    let pw = if weak { h::set_compression_weak(&p) } else { h::set_compression_strong(&p) };
    let (r, out, err) = capture(|| {
        utilities_compress(&pw, &hd, sp::init_log_info(), ewp::empty_exceptions_caught_and_uncaught(), steps.to_vec())
    });
    let utilities = match r {
        Ok((error, _, traces)) => json!({
            "traces": traces.iter().map(|t| steps_json(t)).collect::<Vec<_>>(),
            "out": out, "err": err, "errors": errors_json(&error), "n_branch": priority::n_branch(),
        }),
        Err(e) => json!({"exn": e.to_printexc(), "out": out, "err": err}),
    };
    // raw
    reset();
    let (r, out, err) = capture(|| -> Res<(b::AssignResult, Vec<BResult>)> {
        let p = &pw;
        let (e, l, bb) = b::import(None, p, &hd, sp::init_log_info(), ewp::empty_exceptions_caught_and_uncaught(), steps)?;
        let (e, l, list) = ph::forced_events(p, &hd, l, e, &bb);
        let list_order = list.first().map(|x| x.0.clone()).unwrap_or_default();
        let (e, l, (_bb, output, list)) = s::compress(p, &hd, l, e, bb, list_order)?;
        Ok((e, l, (output, list)))
    });
    let raw = match r {
        Ok((error, log_info, (output, list))) => json!({
            "failed": b::is_failed(output),
            "stories": list.iter().map(story_json).collect::<Vec<_>>(),
            "out": out, "err": err, "errors": errors_json(&error), "n_branch": priority::n_branch(),
            "counters": counters(&pw, &log_info),
        }),
        Err(e) => json!({"exn": e.to_printexc(), "out": out, "err": err}),
    };
    // extras
    reset();
    let (r, out, err) = capture(|| -> Res<Value> {
        let p = &pw;
        let ints = |l: &[i64]| json!(l);
        let (e, l, bb) = s::sub(p, &hd, sp::init_log_info(), ewp::empty_exceptions_caught_and_uncaught(), steps)?;
        let n0 = b::get_n_unresolved_events(&bb);
        let (e, l, list) = ph::forced_events(p, &hd, l, e, &bb);
        let hits: Vec<Value> = list.iter().map(|(_, x, _)| ints(x)).collect();
        let Some((_, first, _)) = list.first() else {
            return Ok((e, l, json!({"n0": n0, "hits": hits})));
        };
        let (e, l, keep) = s::detect_independent_events(p, &hd, l, e, bb.clone(), first);
        let inc: Vec<i64> = keep.iter().map(|x| x + 1).collect();
        let (e, l, (steps_, result)) = s::translate(p, &hd, l, e, &bb, &inc);
        let (e, l, bb2) = s::filter(p, &hd, l, e, bb, &keep)?;
        let n2 = b::get_n_unresolved_events(&bb2);
        let (e, l, bb3) = s::clean(p, &hd, l, e, bb2);
        let n3 = b::get_n_unresolved_events(&bb3);
        let j = json!({"n0": n0, "hits": hits, "keep": ints(&keep), "translated": steps_json(&steps_),
            "result": result.iter().map(|(s, se)| json!([step_json(s), side_json(se)])).collect::<Vec<_>>(),
            "n2": n2, "n3": n3, "errors": errors_json(&e)});
        Ok((e, l, j))
    });
    let extras = match r {
        Ok((_, _, j)) => json!({"r": j, "out": out, "err": err}),
        Err(e) => json!({"exn": e.to_printexc(), "out": out, "err": err}),
    };
    json!({"utilities": utilities, "raw": raw, "extras": extras})
}

fn compare(what: &str, o: &Value, r: &Value) -> Result<(), String> {
    if o == r {
        return Ok(());
    }
    match (o, r) {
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
                if s.len() > 1500 {
                    format!("{}...", &s[..1500])
                } else {
                    s
                }
            };
            Err(format!("{what}:\n  ocaml: {}\n  rust:  {}", s(o), s(r)))
        }
    }
}

fn stories(oracle: &mut Oracle, trace: &str, dir: &str, per_stage: usize) -> Option<Vec<Value>> {
    let req = json!({"cmd": "stories", "trace": trace, "dir": dir, "per_stage": per_stage});
    match oracle.call(&req) {
        Ok(ans) => match ans["stories"].as_array() {
            Some(l) => Some(l.clone()),
            None => panic!("{trace}: stories: {ans}"),
        },
        Err(e) => {
            // a trace whose model OCaml cannot load (e.g. UB-14 without a
            // patched oracle holding the fix): skipped
            eprintln!("SKIP {trace}: {e:?}");
            None
        }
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

#[test]
fn heuristics_vs_ocaml() {
    let Some(mut bb_oracle) = spawn("oracle_blackboard") else { return };
    let Some(mut oracle) = spawn("oracle_heuristics") else { return };
    let per_stage = env_num("KAPPA_HEUR_STORIES", 4);
    let with_all = env_num("KAPPA_HEUR_ALL", 1) != 0;
    let all_max = env_num("KAPPA_HEUR_ALL_MAX", 16);
    let n_mutants = env_num("KAPPA_HEUR_MUTANTS", 4);
    let mut failures = Vec::new();
    let (mut n_runs, mut n_stories_found, mut n_failed, mut n_skipped) = (0usize, 0usize, 0usize, 0usize);
    for (ti, trace) in traces().iter().enumerate() {
        let kdir = out_dir(&format!("kastor{ti}"));
        let Some(stories) = stories(&mut bb_oracle, trace, &kdir, per_stage) else {
            n_skipped += 1;
            // a new process: the oracle died on the trace
            bb_oracle = spawn("oracle_blackboard").unwrap();
            continue;
        };
        // the stories, then mutants (a few non-observable steps dropped:
        // failing compressions, unusual propagations)
        let mut inputs: Vec<Vec<String>> = stories
            .iter()
            .map(|story| story.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect())
            .collect();
        let mut rng = Lcg(0x9e37 + ti as u64);
        for _ in 0..n_mutants {
            if stories.is_empty() {
                break;
            }
            let mut m = inputs[rng.next(stories.len())].clone();
            for _ in 0..1 + rng.next(3) {
                let cands: Vec<usize> = (0..m.len()).filter(|&i| !parse_step(&m[i]).is_obs()).collect();
                if cands.is_empty() {
                    break;
                }
                m.remove(cands[rng.next(cands.len())]);
            }
            inputs.push(m);
        }
        for (si, step_strings) in inputs.iter().enumerate() {
            let steps: Vec<Step> = step_strings.iter().map(|s| parse_step(s)).collect();
            for (ri, (weak, all)) in [(true, false), (false, false), (true, true), (false, true)].into_iter().enumerate() {
                if all && (!with_all || steps.len() > all_max) {
                    continue;
                }
                let mode = if weak { "weak" } else { "strong" };
                let tag = format!("{trace} story {si} ({mode}, all={all})");
                let (n_story, n_branch) = (1 + si as i64, 1 + 7 * ri as i64);
                let odir = out_dir(&format!("o{ti}_{si}_{ri}"));
                let rdir = out_dir(&format!("r{ti}_{si}_{ri}"));
                let mine = rust_side(trace, &rdir, &steps, weak, all, n_story, n_branch);
                let req = json!({"cmd": "compress", "trace": trace, "dir": odir, "steps": step_strings,
                    "mode": mode, "all": all, "n_story": n_story, "n_branch": n_branch});
                let theirs = match oracle.call(&req) {
                    Ok(t) => t,
                    Err(e) => {
                        failures.push(format!("{tag}: oracle failed {e:?}"));
                        oracle = spawn("oracle_heuristics").unwrap();
                        continue;
                    }
                };
                n_runs += 1;
                if let Some(l) = theirs["raw"]["stories"].as_array() {
                    n_stories_found += l.len();
                }
                if theirs["raw"]["failed"] == json!(true) {
                    n_failed += 1;
                }
                if let Some(e) = theirs.get("error") {
                    failures.push(format!("{tag}: ocaml error {e}"));
                    continue;
                }
                if let Err(d) = compare("answer", &theirs, &mine) {
                    eprintln!("FAIL {tag}: {d}");
                    failures.push(format!("{tag}: {d}"));
                }
            }
        }
    }
    eprintln!(
        "heuristics_vs_ocaml: {n_runs} runs, {n_stories_found} stories, {n_failed} failed compressions, {n_skipped} skipped traces, {} failures",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n"));
}
