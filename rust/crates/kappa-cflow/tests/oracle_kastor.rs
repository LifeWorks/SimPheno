//! Differential test of `kappa_cflow::utilities` (the real module) against
//! the stage oracle `oracle_kastor` (dev/oracle/oracle_kastor.ml): every
//! pipeline op (`remove_after_last_obs`, `split_init`, `make_unambiguous`,
//! `cut`, `fill_siphon`, `remove_pseudo_inverse`, `weak`, `strong`,
//! `obs_prefixes`, `pick`, `canonical`), comparing after each op the
//! resulting traces, the bytes written on stdout/stderr, the canonical
//! form order, and at the end the error log (or the exception). Weak and
//! strong compressions run on one causal prefix (`pick`); the pairwise
//! canonical-form comparison of all prefixes only on small traces
//! (`KAPPA_KASTOR_SMALL`). Strong compression is replaced by weak on the
//! nasty model (it does not terminate there, in OCaml as in Rust).
//!
//! Traces: `KAPPA_KASTOR_TRACES=FILE` (one trace path per line) or
//! `KAPPA_KASTOR_TRACE_DIR=DIR` (every `DIR/*/t.json`), with
//! `KAPPA_KASTOR_SHARD=i/n`; otherwise a few are generated with the OCaml
//! KaSim. `KAPPA_KASTOR_OUT` is the work directory, `KAPPA_KASTOR_RANDOM`
//! the number of random pipelines per trace (default 4).
//!
//! The oracle is the patched `oracle_kastor` of `$KNOWN_DIFFS_PATCHED_BIN`
//! when its `PATCHES` lists UB-14 (traces of models with a unary-rate
//! radius readable, dev/oracle/known_diffs/UB-14.patch; it holds the story
//! table fix UB-61 too), else the unpatched one; then the traces with a
//! radius rule, which the unpatched OCaml cannot read, are skipped and
//! counted.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::parameter;
use kappa_cflow::utilities::{self as u, Trace};
use kappa_ds::json::Json;
use kappa_logging::exn::Exn;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::kappa_files;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_params::story_profiling::{self as sp, LogInfo};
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

fn env_num(key: &str, d: usize) -> usize {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn out_dir(sub: &str) -> PathBuf {
    let base = match std::env::var("KAPPA_KASTOR_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kastor-stage-tests"),
    };
    let d = base.join(sub);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn shard(v: Vec<PathBuf>) -> Vec<PathBuf> {
    match std::env::var("KAPPA_KASTOR_SHARD") {
        Ok(sh) => {
            let (i, n) = sh.split_once('/').unwrap();
            let (i, n): (usize, usize) = (i.parse().unwrap(), n.parse().unwrap());
            v.into_iter().enumerate().filter(|(j, _)| j % n == i).map(|(_, p)| p).collect()
        }
        Err(_) => v,
    }
}

fn traces() -> Vec<PathBuf> {
    if let Ok(f) = std::env::var("KAPPA_KASTOR_TRACES") {
        let v = std::fs::read_to_string(f).unwrap().lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect();
        return shard(v);
    }
    if let Ok(d) = std::env::var("KAPPA_KASTOR_TRACE_DIR") {
        let mut v: Vec<PathBuf> =
            std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path().join("t.json")).filter(|p| p.exists()).collect();
        v.sort();
        return shard(v);
    }
    let kasim = repo().join("_build/install/default/bin/KaSim");
    let mut v = Vec::new();
    for (name, m, l) in [("abc", "abc/abc.ka", 300), ("side1", "side-effects1/side-effects.ka", 200), ("create", "create/create.ka", 200)] {
        let model = repo().join("tests/integration/cflows").join(m);
        let d = out_dir(&format!("traces/{name}"));
        // golden mode (oracle_client::golden): the OCaml trace is recorded
        let key = serde_json::json!({"run": "KaSim", "trace": name, "model": oracle_client::golden::file_key(&model), "seed": 3, "l": l});
        let ok = oracle_client::golden::ocaml_file(&key, &d.join("t.json"), || {
            let _ = std::process::Command::new(&kasim)
                .arg(&model)
                .args(["-mode", "batch", "-seed", "3", "-l", &l.to_string(), "-u", "event", "-trace", "t.json", "-d"])
                .arg(&d)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
        if ok {
            v.push(d.join("t.json"));
        } else {
            // as live: a model OCaml makes no trace of is left out (golden: the absence is recorded)
            eprintln!("no OCaml trace for {name} (OCaml KaSim {})", kasim.display());
        }
    }
    v
}

fn json_value(j: &Json) -> Value {
    serde_json::from_str(&j.to_compact_string()).unwrap()
}

fn trace_json(t: &Trace) -> Value {
    json!({"size": t.pretrace.len(), "steps": t.pretrace.iter().map(|s| json_value(&step_to_yojson(s))).collect::<Vec<_>>()})
}

fn flush_std() {
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
}

fn ostr(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

type St = (Errors, LogInfo);

/// `obs_prefixes` of oracle_kastor.ml
fn obs_prefixes(p: &Parameter, hd: &Handler, l: LogInfo, e: Errors, t: Trace) -> Result<(Errors, LogInfo, Vec<Trace>), Exn> {
    let (e, l, bb) = u::convert_trace_into_musical_notation(p, hd, l, e, &t)?;
    let (e, l, list) = u::extract_observable_hits_from_musical_notation(p, hd, l, e, &bb);
    let grid = u::convert_trace_into_grid(&t, hd)?;
    let (mut e, mut l, eg) = u::enrich_grid_with_transitive_past_of_each_node_without_a_progress_bar(p, hd, l, e, &grid)?;
    let mut acc = Vec::new();
    for hit in list.iter().rev() {
        let (e2, l2, t) = u::causal_prefix_of_an_observable_hit(p, hd, l, e, "oracle", &bb, &eg, hit)?;
        e = e2;
        l = l2;
        acc.push(t);
    }
    Ok((e, l, acc))
}

fn apply(op: &str, p: &Parameter, hd: &Handler, st: &mut St, t: Trace) -> Result<Vec<Trace>, Exn> {
    let (e, l) = st.clone();
    let (e, l, ts) = match op {
        "remove_after_last_obs" => u::remove_events_after_last_obs(p, hd, l, e, t).map(|(e, l, t)| (e, l, vec![t]))?,
        "split_init" => u::split_init(p, hd, l, e, t).map(|(e, l, t)| (e, l, vec![t]))?,
        "make_unambiguous" => u::make_unambiguous(p, hd, l, e, t).map(|(e, l, t)| (e, l, vec![t]))?,
        "cut" => u::cut(p, hd, l, e, t).map(|(e, l, t)| (e, l, vec![t]))?,
        "fill_siphon" => u::fill_siphon(p, hd, l, e, t).map(|(e, l, t)| (e, l, vec![t]))?,
        "remove_pseudo_inverse" => u::remove_pseudo_inverse_events(p, hd, l, e, t).map(|(e, l, t)| (e, l, vec![t]))?,
        "weak" => u::weakly_compress(None, p, hd, l, e, t)?,
        "strong" => u::strongly_compress(None, p, hd, l, e, t)?,
        "obs_prefixes" => obs_prefixes(p, hd, l, e, t)?,
        _ => panic!("op {op}"),
    };
    *st = (e, l);
    Ok(ts)
}

fn rust_pipeline(file: &Path, dir: &Path, ops: &[Value]) -> Value {
    kappa_files::set_dir(dir.to_str().unwrap());
    parameter::set_time_independent(true);
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    let p = h::set_log_step(&p, true);
    let p = h::set_debugging_mode(&p, false);
    let p = h::do_not_bound_itterations(&p);
    let p = h::use_bucket_sort(&p);
    let p = h::set_compression_none(&p);
    let (env, steps) = fold_trace_file::<Vec<Step>, TraceError>(
        file.to_str().unwrap(),
        |_, mut acc, s| {
            acc.push(s);
            Ok(acc)
        },
        |_| Ok(Vec::new()),
    )
    .unwrap();
    let hd = h::init_handler(Rc::new(env)).unwrap();
    let mut st: St = (ewp::empty_exceptions_caught_and_uncaught(), sp::init_log_info());
    let mut current = vec![u::trace_of_pretrace(steps)];
    let mut results = Vec::new();
    for op in ops {
        let (name, arg) = match op {
            Value::String(s) => (s.as_str(), None),
            Value::Array(l) => (l[0].as_str().unwrap(), l.get(1).and_then(|x| x.as_i64())),
            _ => panic!(),
        };
        flush_std();
        stdio::capture(true);
        let mut cmp = None;
        let r: Result<(), Exn> = (|| {
            match name {
                "pick" => {
                    let t = current.get(arg.unwrap() as usize).cloned().ok_or_else(|| Exn::Failure("nth".into()))?;
                    current = vec![t];
                }
                "canonical" => {
                    let mut forms = Vec::new();
                    for t in &current {
                        let (e, l) = st.clone();
                        let (e, l, c) = u::compute_canonical_form(&p, &hd, l, e, t)?;
                        st = (e, l);
                        forms.push(c);
                    }
                    let mut v = Vec::new();
                    for i in 0..forms.len() {
                        for j in i + 1..forms.len() {
                            v.push(json!(u::compare_canonical_form(&forms[i], &forms[j]) as i64));
                        }
                    }
                    cmp = Some(Value::Array(v));
                }
                _ => {
                    let mut next = Vec::new();
                    for t in current.iter() {
                        next.extend(apply(name, &p, &hd, &mut st, t.clone())?);
                    }
                    current = next;
                }
            }
            Ok(())
        })();
        flush_std();
        let (out, err) = stdio::capture(false).unwrap();
        let mut entry = json!({
            "op": op,
            "traces": current.iter().map(trace_json).collect::<Vec<_>>(),
            "out": ostr(&out),
            "err": ostr(&err),
        });
        if let Some(c) = cmp {
            entry["cmp"] = c;
        }
        results.push(entry);
        if let Err(x) = r {
            return json!({"exn": x.to_printexc(), "steps": results});
        }
    }
    json!({"steps": results, "errors": json_value(&ewp::to_json(&st.0))})
}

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
            let s = |v: &Value| v.to_string().chars().take(400).collect::<String>();
            format!("{path}: OCaml {} / Rust {}", s(a), s(b))
        }
    }
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % (n.max(1) as u64)) as usize
    }
}

const STAGES: [&str; 6] = ["remove_after_last_obs", "split_init", "make_unambiguous", "cut", "fill_siphon", "remove_pseudo_inverse"];

#[test]
fn utilities_vs_oracle_kastor() {
    let spawn = || Oracle::spawn_path(patched_or_named("oracle_kastor", "UB-14"));
    let ub14_patched = patched_oracle_path("oracle_kastor", "UB-14").is_some();
    let mut ub14_skipped = 0;
    let mut oracle = match spawn() {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let n_random = env_num("KAPPA_KASTOR_RANDOM", 4);
    // the compression_main pipeline (causal part, then weak/strong of the
    // first stories)
    let fixed: Vec<Value> = vec![
        json!(["remove_after_last_obs", "split_init", "make_unambiguous", "obs_prefixes", ["pick", 0], "weak", "canonical", "strong", "canonical"]),
        json!(["remove_after_last_obs", "split_init", "fill_siphon", "cut", "remove_pseudo_inverse", "obs_prefixes", ["pick", 0], "remove_pseudo_inverse", "cut", "weak"]),
    ];
    // every causal prefix is compared (canonical forms, pairwise) only on
    // small traces (KAPPA_KASTOR_SMALL bytes, default 150000)
    let small_limit = env_num("KAPPA_KASTOR_SMALL", 150_000) as u64;
    let mut n = 0;
    let mut failures = Vec::new();
    for (ti, file) in traces().iter().enumerate() {
        let small = std::fs::metadata(file).map(|m| m.len() <= small_limit).unwrap_or(false);
        // strong compression does not terminate on the nasty model (both
        // sides): weak only there
        let strong = if file.to_string_lossy().contains("nasty") { "weak" } else { "strong" };
        let mut rng = Lcg(0xca5 + ti as u64);
        let mut pipelines: Vec<Value> = fixed.clone();
        if small {
            pipelines.push(json!(["remove_after_last_obs", "split_init", "make_unambiguous", "obs_prefixes", "canonical", ["pick", 1], "weak", strong]));
        }
        for _ in 0..n_random {
            let mut ops: Vec<Value> = (0..1 + rng.next(4)).map(|_| json!(STAGES[rng.next(STAGES.len())])).collect();
            ops.insert(0, json!("remove_after_last_obs"));
            ops.push(json!("obs_prefixes"));
            if small {
                ops.push(json!("canonical"));
            }
            ops.push(json!(["pick", 0]));
            ops.push(json!(if rng.next(2) == 0 { "weak" } else { "strong" }));
            pipelines.push(Value::Array(ops));
        }
        let pipelines: Vec<Value> = pipelines
            .into_iter()
            .map(|p| Value::Array(p.as_array().unwrap().iter().map(|o| if o == "strong" { json!(strong) } else { o.clone() }).collect()))
            .collect();
        for (pi, ops) in pipelines.iter().enumerate() {
            let dir_o = out_dir(&format!("stages/{ti}_{pi}_ocaml"));
            let dir_r = out_dir(&format!("stages/{ti}_{pi}_rust"));
            let req = json!({"cmd": "pipeline", "trace": file, "dir": dir_o, "time_independent": true, "ops": ops});
            let expected = match oracle.call(&req) {
                Ok(v) => v,
                Err(e) if e.to_string().contains("Stack overflow") => {
                    eprintln!("SKIPPED (OCaml Stack_overflow): {}", file.display());
                    oracle = spawn().unwrap();
                    continue;
                }
                Err(e) if !ub14_patched && e.to_string().contains("oracle error: ") && std::fs::read(file).is_ok_and(|b| has_unary_radius(&b)) => {
                    // UB-14: the unpatched OCaml cannot read the model of a
                    // trace with a unary-rate radius (Rust can)
                    ub14_skipped += 1;
                    oracle = spawn().unwrap();
                    break;
                }
                Err(e) if e.to_string().contains("oracle error: ") => {
                    // the trace cannot be read (an exception escapes the
                    // reader): the Rust reader must raise the same
                    let r = fold_trace_file::<(), TraceError>(file.to_str().unwrap(), |_, (), _| Ok(()), |_| Ok(()));
                    match r {
                        Err(TraceError::Exn(x)) if e.to_string().contains(&format!("{x:?}")) => {}
                        Err(x) => failures.push(format!("{}: OCaml {e}, Rust {}", file.display(), x.to_ocaml())),
                        Ok(_) => failures.push(format!("{}: OCaml {e}, Rust read it", file.display())),
                    }
                    break;
                }
                Err(e) => panic!("{e}"),
            };
            if let Some(err) = expected.get("error") {
                if !ub14_patched && std::fs::read(file).is_ok_and(|b| has_unary_radius(&b)) {
                    // UB-14 without the patched oracle (see above)
                    ub14_skipped += 1;
                    break;
                }
                // the trace cannot be read: the Rust reader must fail alike
                let r = fold_trace_file::<(), TraceError>(file.to_str().unwrap(), |_, (), _| Ok(()), |_| Ok(()));
                match r {
                    Err(x) => assert_eq!(json!(x.to_ocaml()), *err, "{}", file.display()),
                    Ok(_) => failures.push(format!("{}: OCaml failed ({err}), Rust read it", file.display())),
                }
                break;
            }
            let ops_v = ops.as_array().unwrap().clone();
            let got = rust_pipeline(file, &dir_r, &ops_v);
            n += 1;
            if expected != got {
                failures.push(format!("{} {}: {}", file.display(), ops, first_diff(&expected, &got, "")));
            }
        }
    }
    eprintln!(
        "utilities_vs_oracle_kastor: {n} pipelines, {ub14_skipped} traces UB-14 skipped (radius rule, oracle without UB-14), {} failures",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}
