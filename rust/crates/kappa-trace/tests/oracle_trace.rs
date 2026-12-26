//! `Trace` and `Model.of_yojson` vs OCaml (`dev/oracle/oracle_trace.ml`).
//!
//! * `models_roundtrip`: every corpus `.ka` the OCaml compiler accepts
//!   (syntax 4, else 3) is compiled by the oracle and dumped
//!   (`Model.to_yojson`); `Model.of_yojson` then `to_yojson` and the
//!   printers stories use (`print_rule`, `print_ast_rule`, `print_agent`)
//!   must give OCaml's bytes.
//! * `traces_match`: OCaml `KaSim -trace` on corpus models; every step read
//!   back by `fold_trace_file` must give OCaml's `step_to_yojson`,
//!   `string_of_step`, `print_step` (with and without env, compact),
//!   `print_label_of_step`, event-kind printers and accessors.
//! * `malformed_traces`: truncations and byte mutations of small traces:
//!   the same steps or the same exception (message and `Type_error`
//!   payload).
//!
//! Scope (env): `KAPPA_TRACE_SWEEP=full` runs every corpus model (PBS);
//! otherwise a small subset. `KAPPA_TRACE_OUT` is the work directory
//! (default `$CARGO_TARGET_TMPDIR/trace-tests`), `KAPPA_TRACE_MUTANTS` the
//! number of mutants per trace (default 200), `KAPPA_TRACE_EVENTS` the
//! events per trace (default 300).
//!
//! The oracle is the patched `oracle_trace` of `$KNOWN_DIFFS_PATCHED_BIN`
//! when its `PATCHES` lists UB-14 (the unary-rate radius read with the file
//! names, dev/oracle/known_diffs/UB-14.patch), else the unpatched one; then
//! the models and traces with a radius rule, which the unpatched OCaml
//! cannot read, are skipped and counted ("UB-14 skipped"). Likewise, when
//! the oracle lacks UB-32 (dev/oracle/known_diffs/UB-32.patch: garbled
//! environments give a `Type_error`, UB-31/UB-32), the malformed traces on
//! which OCaml raises another exception and Rust a `Type_error` are skipped
//! and counted ("UB-31/32 skipped").

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::error::KappaError;
use kappa_trace::read::{fold_trace_file, TraceError};
use kappa_trace::{EventKind, Step};
use kappa_terms::model::{self, Model};
use ocaml_compat::format::Formatter;
use oracle_client::{has_unary_radius, patched_oracle_path, patched_or_named, skip_requested, Oracle};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// The oracle holds the UB-14 fix (patched `oracle_trace`).
fn ub14_patched() -> bool {
    patched_oracle_path("oracle_trace", "UB-14").is_some()
}

/// Without the UB-14 fix in the oracle: the OCaml answer is an exception
/// and the file has a unary-rate radius.
fn ub14_skip(ocaml: &Value, file: &Path) -> bool {
    !ub14_patched() && ocaml.get("exn").is_some() && std::fs::read(file).is_ok_and(|b| has_unary_radius(&b))
}

/// Without the UB-31/UB-32 fix in the oracle: OCaml raises one of the
/// exceptions the fixed `Model.of_yojson` turns into a `Type_error`, and
/// Rust a `Type_error`.
fn ub32_skip(ocaml: &Value, rust: &Value) -> bool {
    let kinds = ["Assert_failure", "Invalid_argument", "Failure", "Kappa_data_structures.ExceptionDefn.Malformed_Decl"];
    patched_oracle_path("oracle_trace", "UB-32").is_none()
        && ocaml.get("type_error").is_none()
        && ocaml.get("exn").and_then(|e| e.as_str()).is_some_and(|e| kinds.iter().any(|k| e.starts_with(k)))
        && rust.get("type_error").is_some()
}

fn spawn() -> Option<Oracle> {
    match Oracle::spawn_path(patched_or_named("oracle_trace", "UB-14")) {
        Ok(o) => Some(o),
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn out_dir(sub: &str) -> PathBuf {
    let base = match std::env::var("KAPPA_TRACE_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("trace-tests"),
    };
    let d = base.join(sub);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn full_sweep() -> bool {
    std::env::var("KAPPA_TRACE_SWEEP").map(|v| v == "full").unwrap_or(false)
}

fn env_num(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

/// The corpus: `.ka` files of examples/ and tests/integration/ (not the
/// `output` directories), sorted
fn corpus() -> Vec<PathBuf> {
    fn walk(d: &Path, acc: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "output") {
                    walk(&p, acc);
                }
            } else if p.extension().is_some_and(|x| x == "ka") {
                acc.push(p);
            }
        }
    }
    let mut v = Vec::new();
    walk(&repo().join("examples"), &mut v);
    walk(&repo().join("tests/integration"), &mut v);
    v.sort();
    if !full_sweep() {
        v.retain(|p| p.to_string_lossy().contains("integration/cflows/"));
        v.truncate(12);
    }
    v
}

fn tag_of(p: &Path) -> String {
    let r = repo();
    p.strip_prefix(&r).unwrap_or(p).to_string_lossy().replace('/', "__")
}

// ---------------------------------------------------------------------------
// The Rust twin of the oracle's answers
// ---------------------------------------------------------------------------

fn kexn(e: &KappaError) -> String {
    let q = |s: &str| kappa_trace::yojson::ocaml_quoted_bytes(&ocaml_compat::ostr::to_bytes(s));
    match e {
        KappaError::NotFound => "Not_found".into(),
        KappaError::Failure(s) => format!("Failure({})", q(s)),
        KappaError::InvalidArgument(s) => format!("Invalid_argument({})", q(s)),
        e => e.to_string(),
    }
}

/// `pr`: a printer's output, partial when it fails
fn pr(p: impl FnOnce(&mut Formatter) -> Result<(), KappaError>) -> Value {
    let mut f = Formatter::new();
    let r = p(&mut f);
    f.print_flush();
    let out = ocaml_compat::ostr::of_bytes(&f.take_buffer());
    match r {
        Ok(()) => json!({ "out": out }),
        Err(e) => json!({ "out": out, "exn": kexn(&e) }),
    }
}

fn err_json(e: &TraceError) -> Value {
    match e {
        TraceError::TypeError(m, x) => json!({ "exn": e.to_ocaml(), "type_error": [m, x.to_compact_string()] }),
        _ => json!({ "exn": e.to_ocaml() }),
    }
}

fn quark(((id, ty), s): &kappa_terms::instantiation::Site<(usize, usize)>) -> kappa_ds::json::Json {
    use kappa_ds::json::Json;
    Json::List(vec![Json::List(vec![Json::Int(*id as i64), Json::Int(*ty as i64)]), Json::Int(*s as i64)])
}

fn accessors(s: &Step) -> Value {
    use kappa_ds::json::Json;
    use kappa_terms::instantiation::{action_to_json, test_to_json, BindingState};
    let ag = |a: &(usize, usize)| Json::List(vec![Json::Int(a.0 as i64), Json::Int(a.1 as i64)]);
    let (actions, side) = s.actions();
    let bstate = |b: &BindingState<(usize, usize)>| match b {
        BindingState::Any => Json::List(vec![Json::Int(0)]),
        BindingState::Free => Json::List(vec![Json::Int(1)]),
        BindingState::Bound => Json::List(vec![Json::Int(2)]),
        BindingState::BoundType((t, s)) => {
            Json::List(vec![Json::Int(3), Json::List(vec![Json::Int(*t as i64), Json::Int(*s as i64)])])
        }
        BindingState::BoundTo(q) => Json::List(vec![Json::Int(4), quark(q)]),
    };
    let j = Json::List(vec![
        Json::Bool(s.is_obs()),
        Json::Bool(s.is_init()),
        Json::Bool(s.is_subs()),
        Json::Bool(s.is_rule()),
        Json::Bool(s.is_pert()),
        Json::Bool(s.has_creation()),
        Json::List(s.creation().iter().map(|i| Json::Int(*i as i64)).collect()),
        Json::List(s.tests().iter().map(|t| test_to_json(&ag, t)).collect()),
        Json::List(actions.iter().map(|a| action_to_json(&ag, a)).collect()),
        Json::List(side.iter().map(|(q, b)| Json::List(vec![quark(q), bstate(b)])).collect()),
        Json::List(s.side_effects().iter().map(quark).collect()),
        match s.simulation_info() {
            None => Json::Null,
            Some(i) => i.to_json(|_| Json::Null),
        },
    ]);
    serde_json::from_str(&j.to_compact_string()).unwrap()
}

fn kind_of_step(s: &Step) -> Option<EventKind> {
    match s {
        Step::Rule(r, _, _) => Some(EventKind::Rule(*r)),
        Step::Pert(p, _, _) => Some(EventKind::Pert(p.clone())),
        Step::Init(a) => Some(EventKind::Init(kappa_trace::creation_of_actions(|x: &(usize, usize)| x.1, a))),
        _ => None,
    }
}

fn step_json(full: bool, env: &Model, s: &Step) -> Value {
    let j = kappa_trace::step_to_yojson(s).to_compact_string();
    if !full {
        return json!({ "json": j });
    }
    let e = Some(env);
    json!({
        "json": j,
        "write": kappa_trace::string_of_step(s),
        "print": pr(|f| kappa_trace::print_step(f, false, e, s)),
        "print_compact": pr(|f| kappa_trace::print_step(f, true, e, s)),
        "print_noenv": pr(|f| kappa_trace::print_step(f, false, None, s)),
        "label": pr(|f| kappa_trace::print_label_of_step(f, e, s)),
        "label_noenv": pr(|f| kappa_trace::print_label_of_step(f, None, s)),
        "kind": match kind_of_step(s) {
            None => Value::Null,
            Some(k) => json!([
                pr(|f| kappa_trace::print_event_kind(f, e, &k)),
                pr(|f| kappa_trace::print_event_kind(f, None, &k)),
                pr(|f| kappa_trace::print_event_kind_dot_annot(f, env, &k)),
            ]),
        },
        "acc": accessors(s),
    })
}

fn rust_trace(file: &str, full: bool) -> Value {
    let r = fold_trace_file(
        file,
        |_, mut l: Vec<Step>, s| -> Result<Vec<Step>, TraceError> {
            l.push(s);
            Ok(l)
        },
        |_| Ok(Vec::new()),
    );
    match r {
        Ok((env, steps)) => json!({
            "model": env.to_yojson().unwrap().to_compact_string(),
            "steps": steps.iter().map(|s| step_json(full, &env, s)).collect::<Vec<_>>(),
        }),
        Err(e) => err_json(&e),
    }
}

fn rust_model(file: &Path) -> Value {
    let text = std::fs::read(file).unwrap();
    let mut lb = kappa_trace::yojson::Lb::new(&text, None);
    let j = lb.read_space().and_then(|()| lb.read_json()).unwrap();
    match Model::of_yojson(&j) {
        Err(e) => err_json(&TraceError::of_reader(e)),
        Ok(env) => {
            let e = Some(&env);
            json!({
                "to_yojson": env.to_yojson().unwrap().to_compact_string(),
                "rules": (0..env.nb_rules()).map(|i| pr(|f| model::print_rule(f, false, e, i))).collect::<Vec<_>>(),
                "ast_rules": (0..=env.nb_syntactic_rules()).map(|i| pr(|f| model::print_ast_rule(f, false, e, i))).collect::<Vec<_>>(),
                "agents": (0..env.signatures().size()).map(|i| pr(|f| model::print_agent(f, e, i))).collect::<Vec<_>>(),
            })
        }
    }
}

/// The first difference between two JSON values (path and both sides)
fn first_diff(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return Some(format!("{path}.{k}: missing in rust")),
                    Some(w) => {
                        if let Some(d) = first_diff(&format!("{path}.{k}"), v, w) {
                            return Some(d);
                        }
                    }
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{path}.{k}: extra in rust"))
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_diff(&format!("{path}[{i}]"), v, w) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| format!("{path}: length ocaml {} rust {}", x.len(), y.len()))
        }
        _ => {
            (a != b).then(|| format!("{path}:\n  ocaml: {}\n  rust:  {}", short(a), short(b)))
        }
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 600 {
        format!("{}...", &s[..s.char_indices().nth(600).map_or(s.len(), |(i, _)| i)])
    } else {
        s
    }
}

// ---------------------------------------------------------------------------
// OCaml KaSim
// ---------------------------------------------------------------------------

/// Runs `cmd` with a wall-clock limit; `true` when it ended in time
fn run_with_timeout(cmd: &mut std::process::Command, limit: Duration) -> bool {
    let Ok(mut child) = cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() else {
        return false;
    };
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if t0.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn syntax_of(ka: &Path) -> &'static str {
    // a README next to the model may ask for syntax 3
    let readme = ka.parent().map(|d| d.join("README"));
    if let Some(Ok(t)) = readme.map(std::fs::read_to_string) {
        if t.contains("-syntax 3") {
            return "3";
        }
    }
    "4"
}

/// OCaml `KaSim -trace` on `ka`; the trace file when OCaml wrote one
fn ocaml_trace(ka: &Path, seed: u32, events: usize, dir: &Path) -> Option<PathBuf> {
    let kasim = repo().join("_build/install/default/bin/KaSim");
    let tag = format!("{}_s{seed}", tag_of(ka));
    let d = dir.join(&tag);
    std::fs::create_dir_all(&d).ok()?;
    let t = d.join("trace.json");
    // golden mode (oracle_client::golden): the OCaml trace (or its absence)
    // is recorded
    if oracle_client::golden::store().is_some() {
        let key = json!({"run": "KaSim", "trace": tag, "model": oracle_client::golden::file_key(ka), "events": events, "seed": seed, "syntax": syntax_of(ka)});
        let ok = oracle_client::golden::ocaml_file(&key, &t, || {
            let _ = std::fs::remove_file(&t);
            let _ = ocaml_trace_live(&kasim, ka, seed, events, &d);
        });
        return ok.then_some(t);
    }
    if t.exists() {
        return Some(t);
    }
    ocaml_trace_live(&kasim, ka, seed, events, &d)
}

fn ocaml_trace_live(kasim: &Path, ka: &Path, seed: u32, events: usize, d: &Path) -> Option<PathBuf> {
    let ok = run_with_timeout(
        std::process::Command::new(kasim)
            .arg("-i")
            .arg(ka)
            .args(["-mode", "batch", "-u", "event", "-l", &events.to_string(), "-seed", &seed.to_string()])
            .args(["-syntax", syntax_of(ka), "-d"])
            .arg(d)
            .args(["-trace", "trace.json"])
            .current_dir(ka.parent().unwrap()),
        Duration::from_secs(60),
    );
    let t2 = d.join("trace.json");
    // the trace must be complete (KaSim closes it with "]\n}\n")
    let complete = std::fs::read(&t2).map(|b| b.ends_with(b"]\n}\n")).unwrap_or(false);
    if ok && complete {
        Some(t2)
    } else {
        let _ = std::fs::remove_file(&t2);
        None
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn models_roundtrip() {
    let Some(mut o) = spawn() else { return };
    let dir = out_dir("models");
    let (mut same, mut skipped, mut ub14, mut failures) = (0, 0, 0, Vec::new());
    for ka in corpus() {
        let out = dir.join(format!("{}.json", tag_of(&ka)));
        let mut compiled = false;
        for syntax in [4, 3] {
            let a = o
                .call(&json!({"cmd": "compile", "syntax": syntax, "files": [ka.to_string_lossy()], "out": out.to_string_lossy()}))
                .unwrap();
            if a.get("ok").is_some() {
                compiled = true;
                break;
            }
        }
        if !compiled {
            skipped += 1;
            continue;
        }
        let ocaml = o.call(&json!({"cmd": "model", "file": out.to_string_lossy()})).unwrap();
        let rust = rust_model(&out);
        match first_diff("", &ocaml, &rust) {
            None => same += 1,
            Some(_) if ub14_skip(&ocaml, &out) => ub14 += 1,
            Some(d) => failures.push(format!("{}: {d}", ka.display())),
        }
    }
    eprintln!(
        "models_roundtrip: {same} identical, {skipped} not compiled by OCaml, {ub14} UB-14 skipped (radius rule, oracle without UB-14), {} differ",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn traces_match() {
    let Some(mut o) = spawn() else { return };
    let dir = out_dir("traces");
    let events = env_num("KAPPA_TRACE_EVENTS", 300);
    let (mut same, mut skipped, mut steps, mut ub14, mut failures) = (0, 0, 0, 0, Vec::new());
    let seeds: &[u32] = if full_sweep() { &[1, 2] } else { &[1] };
    for ka in corpus() {
        for &seed in seeds {
            let Some(t) = ocaml_trace(&ka, seed, events, &dir) else {
                skipped += 1;
                continue;
            };
            // huge initial states: the full answers would be hundreds of MB
            if std::fs::metadata(&t).map_or(true, |m| m.len() > 40_000_000) {
                skipped += 1;
                continue;
            }
            let f = t.to_string_lossy().to_string();
            let ocaml = o.call(&json!({"cmd": "trace", "file": f, "full": true})).unwrap();
            let rust = rust_trace(&f, true);
            match first_diff("", &ocaml, &rust) {
                None => {
                    same += 1;
                    steps += ocaml.get("steps").and_then(|s| s.as_array()).map_or(0, |a| a.len());
                }
                Some(_) if ub14_skip(&ocaml, &t) => ub14 += 1,
                Some(d) => failures.push(format!("{f}: {d}")),
            }
        }
    }
    eprintln!(
        "traces_match: {same} traces identical ({steps} steps), {skipped} runs without a trace, {ub14} UB-14 skipped (radius rule, oracle without UB-14), {} differ",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A small deterministic generator (xorshift)
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % (n.max(1) as u64)) as usize
    }
}

/// Mutant `k` of `b`: a truncation, a byte replaced (by a JSON-ish byte or
/// any byte), a byte deleted or inserted, a digit changed, a span
/// duplicated; positions are biased towards the trace part
fn mutate(b: &[u8], rng: &mut Rng, trace_at: usize) -> Vec<u8> {
    const BYTES: &[u8] = b"[]{},:\"0123456789-.eE ntrufalsNI\n\\/x";
    let n = b.len();
    let pos = |rng: &mut Rng| if rng.below(4) == 0 { rng.below(n) } else { trace_at + rng.below(n - trace_at) };
    let mut v = b.to_vec();
    match rng.below(7) {
        0 => v.truncate(pos(rng)),
        1 => {
            let p = pos(rng).min(n - 1);
            v[p] = BYTES[rng.below(BYTES.len())];
        }
        2 => {
            let p = pos(rng).min(n - 1);
            v[p] = rng.below(256) as u8;
        }
        3 => {
            let p = pos(rng).min(n - 1);
            v.remove(p);
        }
        4 => {
            let p = pos(rng);
            v.insert(p, BYTES[rng.below(BYTES.len())]);
        }
        5 => {
            // a digit changed (a valid-looking number with another value)
            let digits: Vec<usize> = (0..n).filter(|&i| b[i].is_ascii_digit()).collect();
            if let Some(&p) = digits.get(rng.below(digits.len())) {
                v[p] = b'0' + rng.below(10) as u8;
            }
        }
        _ => {
            let p = pos(rng).min(n - 1);
            let len = 1 + rng.below(40);
            let span = v[p..(p + len).min(n)].to_vec();
            let q = pos(rng);
            v.splice(q..q, span);
        }
    }
    v
}

#[test]
fn malformed_traces() {
    let Some(mut o) = spawn() else { return };
    let dir = out_dir("malformed");
    let tdir = out_dir("traces_small");
    let per = env_num("KAPPA_TRACE_MUTANTS", 200);
    let mut models: Vec<PathBuf> = corpus();
    if full_sweep() {
        models.retain(|p| p.to_string_lossy().contains("integration/cflows/"));
    } else {
        models.truncate(4);
    }
    let (mut same, mut errors, mut failures, mut skipped) = (0, 0, Vec::new(), 0);
    let mut cats = std::collections::BTreeMap::new();
    for (mi, ka) in models.iter().enumerate() {
        let Some(t) = ocaml_trace(ka, 7, 40, &tdir) else { continue };
        let b = std::fs::read(&t).unwrap();
        let trace_at = b.windows(9).position(|w| w == b"\"trace\":[").unwrap_or(0);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (mi as u64 + 1));
        for k in 0..per {
            let m = mutate(&b, &mut rng, trace_at);
            let f = dir.join(format!("m{mi}_{k}.json"));
            std::fs::write(&f, &m).unwrap();
            let fs = f.to_string_lossy().to_string();
            let ocaml = o.call(&json!({"cmd": "trace", "file": fs, "full": false})).unwrap();
            let rust = rust_trace(&fs, false);
            if ub32_skip(&ocaml, &rust) {
                skipped += 1;
                let _ = std::fs::remove_file(&f);
                continue;
            }
            if let Some(e) = ocaml.get("exn").and_then(|e| e.as_str()) {
                errors += 1;
                let cat = if ocaml.get("type_error").is_some() {
                    "Type_error".to_string()
                } else if e.starts_with("Yojson.Json_error") {
                    // the message without its position
                    let m = e.split_once(":\\n").map_or(e, |(_, m)| m);
                    format!("Json_error {}", m.chars().take(30).collect::<String>())
                } else {
                    e.chars().take(60).collect()
                };
                *cats.entry(cat).or_insert(0usize) += 1;
            }
            match first_diff("", &ocaml, &rust) {
                None => {
                    same += 1;
                    let _ = std::fs::remove_file(&f);
                }
                Some(d) => failures.push(format!("{fs}: {d}")),
            }
        }
    }
    eprintln!("malformed_traces: {same} identical ({errors} errors), {} differ, {skipped} UB-31/32 skipped", failures.len());
    for (c, n) in &cats {
        eprintln!("  {n:6}  {c}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn missing_file() {
    let Some(mut o) = spawn() else { return };
    let dir = out_dir("misc");
    for f in [dir.join("does_not_exist.json"), dir.clone()] {
        let fs = f.to_string_lossy().to_string();
        let ocaml = o.call(&json!({"cmd": "trace", "file": fs, "full": false})).unwrap();
        let rust = rust_trace(&fs, false);
        assert_eq!(ocaml, rust);
    }
}

/// `KAPPA_TRACE_BENCH=file cargo test --release -- --ignored bench_read`:
/// reading time of a (big) trace
#[test]
#[ignore]
fn bench_read() {
    let Ok(f) = std::env::var("KAPPA_TRACE_BENCH") else { return };
    let t0 = Instant::now();
    let (env, n) = fold_trace_file(&f, |_, n: usize, _s| -> Result<usize, TraceError> { Ok(n + 1) }, |_| Ok(0)).unwrap();
    eprintln!("{f}: {n} steps, {} rules, {:?}", env.nb_rules(), t0.elapsed());
    let t0 = Instant::now();
    let (_, steps) = fold_trace_file(
        &f,
        |_, mut l: Vec<Step>, s| -> Result<Vec<Step>, TraceError> {
            l.push(s);
            Ok(l)
        },
        |_| Ok(Vec::new()),
    )
    .unwrap();
    eprintln!("kept {} steps: {:?}", steps.len(), t0.elapsed());
}
