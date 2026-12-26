//! Differential tests of `Exception_without_parameter`, `Exception` and
//! `StoryProfiling` against the OCaml oracle (`dev/oracle/oracle_infra.ml`,
//! commands `exn`, `errors`, `profiling`). Times (CPU clock) are masked:
//! every decimal number with a `.` or an exponent becomes `F`.
//!
//! `INFRA_ORACLE_ROUNDS` (default 20) rounds of `INFRA_ORACLE_OPS` ops
//! (default 500).
//!
//! Fixed upstream bugs: UB-38 (`Scanf.Scan_failure(x)`, `Stream.Error(x)`
//! in `stringlist_of_exception`), UB-34 (the "Interrupted" cell of
//! `close_event` on the profiler). Strict against the patched `oracle_infra`
//! of `$KNOWN_DIFFS_PATCHED_BIN`; with the unpatched oracle the values and
//! rounds that show either bug in OCaml's output are skipped (counted).
//! UB-36 (`int_of_json` says "Not a correct int"): strict against an
//! `oracle_infra` whose `PATCHES` lists UB-36; with another oracle the Rust
//! text is mapped back to "Not a correct float" before the comparison.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_ds::json::{esc_bytes, Json};
use kappa_ds::loc::{Loc, Position};
use kappa_logging::channel::Fmt;
use kappa_logging::exn::{CaughtException, Exn, UncaughtException, UnixErrorCode};
use kappa_logging::loggers::{self, Encoding};
use kappa_params::exception as ex;
use kappa_params::exception_without_parameter as ewp;
use kappa_params::remanent_parameters as rp;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use kappa_params::story_profiling as sp;
use oracle_client::Oracle;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// The `oracle_infra` executable: the patched one of
/// `$KNOWN_DIFFS_PATCHED_BIN` when its `PATCHES` lists `ub` (fixes of
/// batch b2: UB-34, UB-38, UB-39; dev/oracle/known_diffs/build_patched.sh),
/// else the unpatched one; the flag says which
fn infra_oracle(ub: &str) -> (Oracle, bool) {
    match oracle_client::patched_oracle_path("oracle_infra", ub) {
        Some(p) => (Oracle::spawn_path(p).expect("patched oracle_infra"), true),
        None => (Oracle::spawn_named("oracle_infra").expect("oracle"), false),
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn int(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.int(v.len())]
    }
}

fn env_usize(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

const WORDS: [&str; 10] = ["a", "file.ml", "x y", "\"q\"", "", "line\nbreak", "msg", "<b>", "@", "12"];

fn word(r: &mut Rng) -> String {
    let n = 1 + r.int(2);
    (0..n).map(|_| *r.pick(&WORDS)).collect::<Vec<_>>().join("")
}

fn opt_word(r: &mut Rng) -> Value {
    if r.int(3) == 0 {
        Value::Null
    } else {
        json!(word(r))
    }
}

fn rand_json(r: &mut Rng, d: usize) -> Value {
    match r.int(if d == 0 { 4 } else { 6 }) {
        0 => Value::Null,
        1 => json!(r.int(100)),
        2 => json!(word(r)),
        3 => json!(true),
        4 => Value::Array((0..r.int(3)).map(|_| rand_json(r, d - 1)).collect()),
        _ => {
            let mut m = serde_json::Map::new();
            for _ in 0..r.int(3) {
                m.insert(word(r), rand_json(r, d - 1));
            }
            Value::Object(m)
        }
    }
}

fn rand_exn(r: &mut Rng, d: usize) -> Value {
    match r.int(if d == 0 { 22 } else { 24 }) {
        0 => json!(["Exit"]),
        1 => json!(["Not_found"]),
        2 => json!(["Failure", word(r)]),
        3 => json!(["Invalid_argument", word(r)]),
        4 => json!(["Sys.Break"]),
        5 => json!(["Sys_error", word(r)]),
        6 => json!(["Stack_overflow"]),
        7 => json!(["Out_of_memory"]),
        8 => json!(["End_of_file"]),
        9 => json!(["Division_by_zero"]),
        10 => json!(["Arg.Bad", word(r)]),
        11 => json!(["Arg.Help", word(r)]),
        12 => json!(["Stack.Empty"]),
        13 => json!(["Queue.Empty"]),
        14 => json!(["Stream.Error", word(r)]),
        15 => json!(["Stream.Failure"]),
        16 => json!(["Parse_error"]),
        17 => json!(["Scan_failure", word(r)]),
        18 => json!(["Lazy.Undefined"]),
        19 => {
            let e = if r.int(4) == 0 { json!(r.int(200)) } else { json!(*r.pick(&ewp::UNIX_ERRORS)) };
            json!(["Unix_error", e, word(r), word(r)])
        }
        20 | 21 => json!(["Type_error", word(r), rand_json(r, 2)]),
        22 => json!(["Uncaught", opt_word(r), opt_word(r), rand_exn(r, d - 1)]),
        _ => {
            let st: Vec<String> = (0..r.int(3)).map(|_| word(r)).collect();
            json!(["Caught", opt_word(r), opt_word(r), rand_exn(r, d - 1), st])
        }
    }
}

fn json_of_value(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Number(n) => Json::Int(n.as_i64().unwrap()),
        Value::String(s) => Json::String(s.clone()),
        Value::Array(a) => Json::List(a.iter().map(json_of_value).collect()),
        Value::Object(m) => Json::Assoc(m.iter().map(|(k, v)| (k.clone(), json_of_value(v))).collect()),
    }
}

fn s_opt(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn exn_of_spec(v: &Value) -> Exn {
    let a = v.as_array().unwrap();
    let s = |k: usize| a[k].as_str().unwrap().to_string();
    match a[0].as_str().unwrap() {
        "Exit" => Exn::Exit,
        "Not_found" => Exn::NotFound,
        "Failure" => Exn::Failure(s(1)),
        "Invalid_argument" => Exn::InvalidArgument(s(1)),
        "Sys.Break" => Exn::SysBreak,
        "Sys_error" => Exn::SysError(s(1)),
        "Stack_overflow" => Exn::StackOverflow,
        "Out_of_memory" => Exn::OutOfMemory,
        "End_of_file" => Exn::EndOfFile,
        "Division_by_zero" => Exn::DivisionByZero,
        "Arg.Bad" => Exn::ArgBad(s(1)),
        "Arg.Help" => Exn::ArgHelp(s(1)),
        "Stack.Empty" => Exn::StackEmpty,
        "Queue.Empty" => Exn::QueueEmpty,
        "Stream.Error" => Exn::StreamError(s(1)),
        "Stream.Failure" => Exn::StreamFailure,
        "Parse_error" => Exn::ParseError,
        "Scan_failure" => Exn::ScanFailure(s(1)),
        "Lazy.Undefined" => Exn::LazyUndefined,
        "Unix_error" => {
            let e = match &a[1] {
                Value::Number(n) => UnixErrorCode::Unknown(n.as_i64().unwrap()),
                Value::String(x) => UnixErrorCode::Named(x.clone()),
                _ => panic!(),
            };
            Exn::UnixError(e, s(2), s(3))
        }
        "Type_error" => Exn::TypeError(s(1), json_of_value(&a[2])),
        "Uncaught" => Exn::Uncaught(Box::new(UncaughtException {
            file_name: s_opt(&a[1]),
            message: s_opt(&a[2]),
            alarm: exn_of_spec(&a[3]),
        })),
        "Caught" => Exn::Caught(Box::new(CaughtException {
            uncaught_exception: UncaughtException {
                file_name: s_opt(&a[1]),
                message: s_opt(&a[2]),
                alarm: exn_of_spec(&a[3]),
            },
            calling_stack: a[4].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(),
        })),
        o => panic!("{o}"),
    }
}

fn esc(s: &str) -> Value {
    json!(esc_bytes(&ocaml_compat::ostr::to_bytes(s)))
}

fn exn_info(e: &Exn) -> Value {
    let mut sl = Vec::new();
    ewp::stringlist_of_exception(e, &mut sl);
    sl.push("<stack>".into());
    let errs = ewp::add_uncaught_error(
        None,
        ewp::build_uncaught_exception(None, None, e.clone()),
        &ewp::empty_exceptions_caught_and_uncaught(),
    );
    let j = ewp::to_json(&errs);
    let back = match ewp::of_json(&j) {
        Ok(e2) => {
            let l: Vec<_> = ewp::get_uncaught_exception_list(&e2).iter().cloned().collect();
            if l.len() == 1 {
                let mut s = Vec::new();
                ewp::stringlist_of_uncaught(&l[0], &mut s);
                format!("{}/{}", Exn::Uncaught(Box::new(l[0].clone())).to_printexc(), s.join("|"))
            } else {
                "?".into()
            }
        }
        Err(e) => format!("raised {}", e.trim_start_matches('\u{1}')),
    };
    json!([esc(&e.to_printexc()), esc(&j.to_compact_string()), esc(&sl.join("|")), esc(&back)])
}

#[test]
fn exn_vs_oracle() {
    if oracle_client::skip_requested() {
        return;
    }
    let (mut oracle, patched) = infra_oracle("UB-38");
    let rounds = env_usize("INFRA_ORACLE_ROUNDS", 20);
    let n = env_usize("INFRA_ORACLE_OPS", 500);
    let mut total = 0;
    let mut skipped = 0;
    for round in 0..rounds {
        let mut r = Rng(0x1234_5678 + round as u64 * 7919);
        let exns: Vec<Value> = (0..n).map(|_| rand_exn(&mut r, 3)).collect();
        // JSON for Exception_without_parameter.of_json: valid ones (from
        // random exceptions), mutated ones, and random values
        let mut jsons = Vec::new();
        for e in exns.iter().take(n / 2) {
            let errs = ewp::add_uncaught_error(
                Some(r.int(2) == 0),
                ewp::build_uncaught_exception(None, Some("m".into()), exn_of_spec(e)),
                &ewp::empty_exceptions_caught_and_uncaught(),
            );
            let txt = ewp::to_json(&errs).to_compact_string();
            let mut v: Value = serde_json::from_str(&txt).unwrap();
            match r.int(6) {
                0 => {
                    v["uncaught"][0]["exn"] = rand_json(&mut r, 2);
                }
                1 => {
                    v["caught"] = rand_json(&mut r, 2);
                }
                2 => {
                    v.as_object_mut().unwrap().remove("uncaught_to_ui");
                    v["extra"] = json!(1);
                }
                3 => {
                    v["uncaught"][0]["message"] = rand_json(&mut r, 1);
                }
                _ => {}
            }
            jsons.push(v);
        }
        for _ in 0..n / 10 {
            jsons.push(rand_json(&mut r, 3));
        }
        let o = oracle.call(&json!({"cmd": "exn", "exns": exns, "jsons": jsons})).unwrap();
        let rex: Vec<Value> = exns.iter().map(|e| exn_info(&exn_of_spec(e))).collect();
        let rjs: Vec<Value> = jsons
            .iter()
            .map(|j| {
                let s = match ewp::of_json(&json_of_value(j)) {
                    Ok(e) => format!("ok {}", ewp::to_json(&e).to_compact_string()),
                    Err(e) => format!("raised {}", e.trim_start_matches('\u{1}')),
                };
                esc(&s)
            })
            .collect();
        for (i, (a, b)) in o["exns"].as_array().unwrap().iter().zip(rex.iter()).enumerate() {
            let spec = exns[i].to_string();
            if !patched && (spec.contains("\"Scan_failure\"") || spec.contains("\"Stream.Error\"")) {
                skipped += 1; // UB-38 in the unpatched oracle
                continue;
            }
            assert_eq!(a, b, "exn {}", exns[i]);
        }
        for (i, (a, b)) in o["jsons"].as_array().unwrap().iter().zip(rjs.iter()).enumerate() {
            assert_eq!(a, b, "json {}", jsons[i]);
        }
        total += exns.len() + jsons.len();
    }
    eprintln!("exn_vs_oracle: {total} values compared ({skipped} skipped: KNOWN(UB-38), unpatched oracle)");
}

/// Parameters as the oracle's `buffer_parameters`: logger (TXT), profiler
/// (HTML_Tabular) and compression status (TXT) on buffers
struct BufParams {
    p: Parameters,
    bufs: Vec<Fmt>,
    saves: Rc<RefCell<Vec<i64>>>,
    phases: Rc<RefCell<Vec<String>>>,
}

fn buffer_parameters() -> BufParams {
    let p = rp::get_parameters(None, CalledFrom::Server).unwrap();
    let bufs = vec![Fmt::buffer(), Fmt::buffer(), Fmt::buffer()];
    let saves = Rc::new(RefCell::new(Vec::new()));
    let phases = Rc::new(RefCell::new(Vec::new()));
    let (s2, p2) = (saves.clone(), phases.clone());
    let p = Parameters {
        logger: loggers::open_logger_from_formatter(None, &bufs[0]),
        profiler: loggers::open_logger_from_formatter(Some(Encoding::HtmlTabular), &bufs[1]),
        compression_status: loggers::open_logger_from_formatter(None, &bufs[2]),
        save_error_list: Rc::new(move |e| s2.borrow_mut().push(ewp::get_uncaught_exception_list(e).len() as i64)),
        save_current_phase_title: Rc::new(move |s| p2.borrow_mut().push(s.to_string())),
        ..p
    };
    BufParams { p, bufs, saves, phases }
}

fn finish_buffers(bufs: &[Fmt]) -> Value {
    Value::Array(
        bufs.iter()
            .map(|b| {
                b.print_flush();
                json!(esc_bytes(&b.contents()))
            })
            .collect(),
    )
}

fn set_unsafe(p: &Parameters, b: bool) -> Parameters {
    let mut m = (*p.marshalisable_parameters).clone();
    m.unsafe_ = b;
    Parameters { marshalisable_parameters: Rc::new(m), ..p.clone() }
}

fn loc_of(v: &Value) -> Loc {
    let a = v.as_array().unwrap();
    let i = |k: usize| a[k].as_i64().unwrap();
    Loc::new(a[0].as_str().unwrap(), Position { line: i(1), chr: i(2) }, Position { line: i(3), chr: i(4) })
}

fn gen_error_ops(r: &mut Rng, n: usize) -> Vec<Value> {
    let mut ops = Vec::new();
    for _ in 0..n {
        let op = match r.int(24) {
            0..=9 => {
                let pos = if r.int(3) == 0 {
                    json!([word(r), r.int(9), r.int(9), r.int(9), r.int(9)])
                } else {
                    Value::Null
                };
                let to_ui = match r.int(3) {
                    0 => Value::Null,
                    1 => json!(true),
                    _ => json!(false),
                };
                let msg = if r.int(3) == 0 { String::new() } else { word(r) };
                json!(["warn", word(r), r.int(2000), msg, pos, rand_exn(r, 2), to_ui])
            }
            10 => json!(["print_for_kasim"]),
            11 => json!(["print"]),
            12 => json!(["print_light"]),
            13 | 14 => json!(["wrap", word(r), opt_word(r), rand_exn(r, 1)]),
            15 | 16 => json!(["check_point", r.int(2) == 0, word(r), r.int(500), word(r), rand_exn(r, 1)]),
            17 | 18 => json!(["to_json"]),
            19 => json!(["is_empty"]),
            20 => json!(["update_prefix", word(r)]),
            21 => json!(["set_unsafe", r.int(4) != 0]),
            _ => json!(["reset"]),
        };
        ops.push(op);
    }
    ops
}

fn run_errors_rust(ops: &[Value]) -> Value {
    let bp = buffer_parameters();
    let mut p = bp.p.clone();
    let mut error = ex::empty_exceptions_caught_and_uncaught();
    let mut outs: Vec<Value> = Vec::new();
    for op in ops {
        let a = op.as_array().unwrap();
        let st = |k: usize| a[k].as_str().unwrap();
        match a[0].as_str().unwrap() {
            "warn" => {
                let pos = if a[4].is_null() { None } else { Some(loc_of(&a[4])) };
                let to_ui = a[6].as_bool();
                let r = ex::try_warn_with_exn(
                    &p,
                    error.clone(),
                    to_ui,
                    (st(1), a[2].as_i64().unwrap()),
                    st(3),
                    pos.as_ref(),
                    exn_of_spec(&a[5]),
                    || (),
                );
                match r {
                    Ok((e, ())) => error = e,
                    Err(e) => outs.push(esc(&format!("raised {}", e.to_printexc()))),
                }
            }
            "print_for_kasim" => ex::print_for_KaSim(&p, &error),
            "print" => ex::print(&p, &error),
            "print_light" => ex::print_errors_light_for_kasim(&p, &error),
            "wrap" => {
                if rp::get_unsafe(&p) {
                    error = ex::wrap(&p, error.clone(), st(1), a[2].as_str(), exn_of_spec(&a[3]));
                } else {
                    // safe mode: prints and raises
                    let mut l = Vec::new();
                    let u = ewp::build_uncaught_exception(Some(st(1).into()), a[2].as_str().map(Into::into), exn_of_spec(&a[3]));
                    ewp::stringlist_of_uncaught(&u, &mut l);
                    l.push(rp::get_prefix(&p).to_string());
                    for s in &l {
                        loggers::print_string(rp::get_logger(&p), s.as_str());
                    }
                    loggers::print_newline(rp::get_logger(&p));
                    outs.push(esc(&format!("raised {}", Exn::Uncaught(Box::new(u)).to_printexc())));
                }
            }
            "check_point" => {
                let same = a[1].as_bool().unwrap();
                let pos = (st(2), a[3].as_i64().unwrap());
                let r: Result<Errors, Exn> = (|| {
                    let error2 = if same {
                        error.clone()
                    } else {
                        ex::try_warn(&p, error.clone(), pos, "", Exn::Failure("cp".into()), ())?.0
                    };
                    if error.ptr_eq(&error2) {
                        Ok(error.clone())
                    } else {
                        Ok(ex::try_warn(&p, error2, pos, st(4), exn_of_spec(&a[5]), ())?.0)
                    }
                })();
                match r {
                    Ok(e) => error = e,
                    Err(e) => outs.push(esc(&format!("raised {}", e.to_printexc()))),
                }
            }
            "to_json" => {
                let j = ewp::to_json(&error);
                let back = match ewp::of_json(&j) {
                    Ok(e) => ewp::to_json(&e).to_compact_string(),
                    Err(e) => e,
                };
                outs.push(esc(&format!("{}#{back}", j.to_compact_string())));
            }
            "is_empty" => outs.push(esc(&ex::is_empty_exceptions_caught_and_uncaught(&error).to_string())),
            "update_prefix" => p = rp::update_prefix(&p, st(1)),
            "set_unsafe" => p = set_unsafe(&p, a[1].as_bool().unwrap()),
            "reset" => error = ex::empty_exceptions_caught_and_uncaught(),
            o => panic!("{o}"),
        }
    }
    let saves = bp.saves.borrow().clone();
    json!({ "bufs": finish_buffers(&bp.bufs), "outs": outs, "saves": saves })
}

use kappa_params::exception_without_parameter::Errors;

#[test]
fn errors_vs_oracle() {
    if oracle_client::skip_requested() {
        return;
    }
    let (mut oracle, patched) = infra_oracle("UB-38");
    let rounds = env_usize("INFRA_ORACLE_ROUNDS", 20);
    let n = env_usize("INFRA_ORACLE_OPS", 500);
    let mut total = 0;
    let mut skipped = 0;
    for round in 0..rounds {
        let mut r = Rng(0xABCD_0001 + round as u64 * 104_729);
        let ops = gen_error_ops(&mut r, n);
        let o = oracle.call(&json!({"cmd": "errors", "ops": ops})).unwrap();
        let os = o.to_string();
        if !patched && (os.contains("Scanf.Scan.failure(") || os.contains("Stream.Error")) {
            skipped += 1; // UB-38 in the unpatched oracle
            continue;
        }
        let rr = run_errors_rust(&ops);
        assert_eq!(o["outs"], rr["outs"], "round {round}: outs");
        assert_eq!(o["saves"], rr["saves"], "round {round}: saves");
        assert_eq!(o["bufs"], rr["bufs"], "round {round}: bufs");
        total += ops.len();
    }
    eprintln!("errors_vs_oracle: {total} ops compared ({skipped} rounds skipped: KNOWN(UB-38), unpatched oracle)");
}

// ---------------- profiling ----------------

/// Mask times: decimal numbers containing `.` or an exponent become `F`
fn mask(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
            let st = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let mut float = false;
            if i < b.len() && b[i] == b'.' {
                float = true;
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i + 1 < b.len() && b[i] == b'e' && (b[i + 1] == b'-' || b[i + 1] == b'+' || b[i + 1].is_ascii_digit()) {
                float = true;
                i += 2;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if float {
                // the sign of a time difference is time-dependent too
                if out.ends_with('-') {
                    out.pop();
                }
                out.push('F');
            } else {
                out.push_str(&s[st..i]);
            }
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

fn mask_value(v: &Value) -> Value {
    match v {
        Value::String(s) => json!(mask(s)),
        Value::Array(a) => Value::Array(a.iter().map(mask_value).collect()),
        Value::Object(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), mask_value(v))).collect()),
        x => x.clone(),
    }
}

const KINDS0: [&str; 34] = [
    "Dummy",
    "Beginning",
    "Collect_traces",
    "Causal_compression",
    "Weak_compression",
    "Strong_compression",
    "Partial_order_reduction",
    "Siphon_detection",
    "Decompose_initial_state",
    "Agent_ids_disambiguation",
    "Pseudo_inverse_deletion",
    "Remove_events_after_last_observable",
    "Compression",
    "Build_grid",
    "Build_configuration",
    "Transitive_closure",
    "Graph_reduction",
    "Graph_conversion",
    "Cannonic_form_computation",
    "Store_trace",
    "Removing_blacklisted_events",
    "Blacklisting_events",
    "Global_initialization",
    "Domains_initialization",
    "Regular_influences",
    "Side_effects_influences",
    "Merge_influences",
    "KaSim_compilation",
    "KaSa_precompilation",
    "KaSa_lexing",
    "KaSa_linking",
    "LKappa_signature",
    "Compression",
    "Story",
];
const KINDS_I: [&str; 6] = ["Iteration", "Story", "Apply_rule", "Initial_state", "Scan_rule_static", "Scan_rule_dynamic"];
const KINDS_S: [&str; 3] = ["Domain_initialization", "Influence_map", "Internal_influence_map"];

fn rand_kind(r: &mut Rng) -> Value {
    match r.int(4) {
        0 => {
            let k = *r.pick(&KINDS0);
            if k == "Story" {
                json!(["Story", r.int(3)])
            } else {
                json!([k])
            }
        }
        1 | 2 => json!([*r.pick(&KINDS_I), r.int(4)]),
        _ => json!([*r.pick(&KINDS_S), *r.pick(&["a", "b c"])]),
    }
}

fn kind_of(v: &Value) -> sp::StepKind {
    use sp::StepKind::*;
    let a = v.as_array().unwrap();
    let i = || a[1].as_i64().unwrap();
    let s = || a[1].as_str().unwrap().to_string();
    match a[0].as_str().unwrap() {
        "Dummy" => Dummy,
        "Beginning" => Beginning,
        "Collect_traces" => CollectTraces,
        "Causal_compression" => CausalCompression,
        "Weak_compression" => WeakCompression,
        "Strong_compression" => StrongCompression,
        "Iteration" => Iteration(i()),
        "Story" => Story(i()),
        "Partial_order_reduction" => PartialOrderReduction,
        "Siphon_detection" => SiphonDetection,
        "Decompose_initial_state" => DecomposeInitialState,
        "Agent_ids_disambiguation" => AgentIdsDisambiguation,
        "Pseudo_inverse_deletion" => PseudoInverseDeletion,
        "Remove_events_after_last_observable" => RemoveEventsAfterLastObservable,
        "Compression" => Compression,
        "Build_grid" => BuildGrid,
        "Build_configuration" => BuildConfiguration,
        "Transitive_closure" => TransitiveClosure,
        "Graph_reduction" => GraphReduction,
        "Graph_conversion" => GraphConversion,
        "Cannonic_form_computation" => CannonicFormComputation,
        "Store_trace" => StoreTrace,
        "Removing_blacklisted_events" => RemovingBlacklistedEvents,
        "Blacklisting_events" => BlacklistingEvents,
        "Global_initialization" => GlobalInitialization,
        "Domains_initialization" => DomainsInitialization,
        "Domain_initialization" => DomainInitialization(s()),
        "Apply_rule" => ApplyRule(i()),
        "Initial_state" => InitialState(i()),
        "Scan_rule_static" => ScanRuleStatic(i()),
        "Scan_rule_dynamic" => ScanRuleDynamic(i()),
        "Regular_influences" => RegularInfluences,
        "Side_effects_influences" => SideEffectsInfluences,
        "Merge_influences" => MergeInfluences,
        "KaSim_compilation" => KaSimCompilation,
        "KaSa_precompilation" => KaSaPrecompilation,
        "KaSa_lexing" => KaSaLexing,
        "KaSa_linking" => KaSaLinking,
        "Influence_map" => InfluenceMap(s()),
        "Internal_influence_map" => InternalInfluenceMap(s()),
        "LKappa_signature" => LKappaSignature,
        o => panic!("{o}"),
    }
}

fn gen_prof_ops(r: &mut Rng, n: usize) -> Vec<Value> {
    let mut ops = Vec::new();
    let mut open: Vec<Value> = Vec::new();
    for _ in 0..n {
        let size = |r: &mut Rng| if r.int(3) == 0 { Value::Null } else { json!(r.int(1000)) };
        let op = match r.int(30) {
            0..=7 => {
                let k = rand_kind(r);
                open.push(k.clone());
                json!(["add", k, size(r)])
            }
            8..=14 => {
                // mostly close an open task (possibly not the innermost)
                let k = if !open.is_empty() && r.int(5) != 0 {
                    let i = open.len() - 1 - r.int(open.len().min(3));
                    let k = open[i].clone();
                    open.truncate(i);
                    k
                } else {
                    rand_kind(r)
                };
                json!(["close", k, size(r)])
            }
            15 => json!(["add_opt", if r.int(2) == 0 { Value::Null } else { rand_kind(r) }]),
            16 => json!(["close_opt", if r.int(2) == 0 { Value::Null } else { rand_kind(r) }]),
            17 => json!(["dump_complete"]),
            18 => json!(["dump_short"]),
            19 => json!(["inc_branch"]),
            20 => json!(["inc_cut"]),
            21 => json!(["case", *r.pick(&["up", "down", "look_up", "look_down"]), r.int(20) as i64 - 1]),
            22 => json!([*r.pick(&["reset_log", "save", "restore", "copy", "save", "restore"])]),
            23 => json!(["to_json"]),
            24 => {
                let mut j = json!({"global_time": 1.5, "story_time": 2.5, "step_time": 0.25, "next_depth": r.int(4), "branch": r.int(9), "cut": r.int(9)});
                match r.int(5) {
                    0 => j["cut"] = json!(1.5),
                    1 => j["step_time"] = json!(3),
                    2 => {
                        j.as_object_mut().unwrap().remove("branch");
                        j["x"] = json!(0);
                    }
                    3 => j = rand_json(r, 2),
                    _ => {}
                }
                json!(["of_json", j])
            }
            25 => json!([*r.pick(&["set_time", "set_step_time", "set_story_research_time", "tick"])]),
            26 => json!([*r.pick(&["close_logger", "flush_logger"])]),
            27 => json!(["noop", *r.pick(&["a", "b", "c", "d"])]),
            _ => json!(["string_of", rand_kind(r)]),
        };
        ops.push(op);
    }
    ops
}

fn json_floats_of_value(v: &Value) -> Json {
    match v {
        Value::Number(n) if n.is_f64() => Json::Float(n.as_f64().unwrap()),
        Value::Number(n) => Json::Int(n.as_i64().unwrap()),
        Value::Array(a) => Json::List(a.iter().map(json_floats_of_value).collect()),
        Value::Object(m) => Json::Assoc(m.iter().map(|(k, v)| (k.clone(), json_floats_of_value(v))).collect()),
        x => json_of_value(x),
    }
}

fn run_prof_rust(ops: &[Value]) -> Value {
    let bp = buffer_parameters();
    let p = &bp.p;
    let mut error = ex::empty_exceptions_caught_and_uncaught();
    let mut log = sp::init_log_info();
    let mut saved: Vec<sp::LogInfo> = Vec::new();
    let mut outs: Vec<Value> = Vec::new();
    for op in ops {
        let a = op.as_array().unwrap();
        let mut sz = a.get(2).and_then(|v| v.as_i64()).map(|i| move || i);
        let f: Option<&mut dyn FnMut() -> i64> = sz.as_mut().map(|c| c as &mut dyn FnMut() -> i64);
        match a[0].as_str().unwrap() {
            "add" => (error, log) = sp::add_event(p, error.clone(), kind_of(&a[1]), f, log.clone()),
            "close" => (error, log) = sp::close_event(p, error.clone(), kind_of(&a[1]), f, log.clone()),
            "add_opt" => {
                let k = if a[1].is_null() { None } else { Some(kind_of(&a[1])) };
                (error, log) = sp::add_event_opt(p, error.clone(), k, None, log.clone())
            }
            "close_opt" => {
                let k = if a[1].is_null() { None } else { Some(kind_of(&a[1])) };
                (error, log) = sp::close_event_opt(p, error.clone(), k, None, log.clone())
            }
            "dump_complete" => sp::dump_complete_log(p, &log),
            "dump_short" => sp::dump_short_log(p, &log),
            "inc_branch" => log = sp::inc_branch(log.clone()),
            "inc_cut" => log = sp::inc_cut(log.clone()),
            "case" => {
                let i = a[2].as_i64().unwrap();
                let r = match a[1].as_str().unwrap() {
                    "up" => sp::add_propagation_case_up(i, log.clone()),
                    "down" => sp::add_propagation_case_down(i, log.clone()),
                    "look_up" => sp::add_look_up_case(i, log.clone()),
                    _ => sp::add_look_down_case(i, log.clone()),
                };
                match r {
                    Ok(l) => log = l,
                    Err(e) => outs.push(esc(&format!("raised {}", e.to_printexc()))),
                }
            }
            "reset_log" => log = sp::reset_log(log.clone()),
            "save" => saved.push(log.clone()),
            "restore" => {
                if let Some(l) = saved.pop() {
                    log = l
                }
            }
            "copy" => log = sp::copy(&log),
            "to_json" => outs.push(esc(&sp::log_info_to_json(&log).to_compact_string())),
            "of_json" => match sp::log_info_of_json(&json_floats_of_value(&a[1])) {
                Ok(l) => log = l,
                Err(e) => outs.push(esc(&format!("raised {}", e.trim_start_matches('\u{1}')))),
            },
            "set_time" => log = sp::set_time(log.clone()),
            "set_step_time" => log = sp::set_step_time(log.clone()),
            "set_story_research_time" => log = sp::set_story_research_time(log.clone()),
            "tick" => {
                let (b, l) = sp::tick(log.clone());
                log = l;
                outs.push(esc(&b.to_string()));
            }
            "close_logger" => sp::close_logger(p),
            "flush_logger" => sp::flush_logger(p),
            "noop" => {
                log = match a[1].as_str().unwrap() {
                    "a" => sp::inc_n_kasim_events(log.clone()),
                    "b" => sp::set_global_cut(3, log.clone()),
                    "c" => sp::set_grid_generation(log.clone()),
                    _ => sp::inc_k_cut_events(2, log.clone()),
                }
            }
            "string_of" => outs.push(esc(&sp::string_of_step_kind(&kind_of(&a[1])))),
            o => panic!("{o}"),
        }
    }
    let saves = bp.saves.borrow().clone();
    let phases = bp.phases.borrow().clone();
    json!({
        "bufs": finish_buffers(&bp.bufs),
        "outs": outs,
        "saves": saves,
        "phases": phases,
        "errors": esc(&ewp::to_json(&error).to_compact_string()),
    })
}

#[test]
fn profiling_vs_oracle() {
    if oracle_client::skip_requested() {
        return;
    }
    let (mut oracle, patched) = infra_oracle("UB-34");
    let ub36 = oracle_client::patched_oracle_path("oracle_infra", "UB-36").is_some();
    let rounds = env_usize("INFRA_ORACLE_ROUNDS", 20);
    let n = env_usize("INFRA_ORACLE_OPS", 500);
    let mut total = 0;
    let mut skipped = 0;
    let mut mapped36 = 0;
    for round in 0..rounds {
        let mut r = Rng(0x5EED_0003 + round as u64 * 15_485_863);
        let ops = gen_prof_ops(&mut r, n);
        let o = mask_value(&oracle.call(&json!({"cmd": "profiling", "ops": ops})).unwrap());
        if !patched && o["bufs"][0].as_str().is_some_and(|l| l.contains("Interrupted")) {
            skipped += 1; // UB-34 in the unpatched oracle: the cell on the logger
            continue;
        }
        let mut rr = mask_value(&run_prof_rust(&ops));
        if !ub36 && rr["outs"].to_string().contains("Not a correct int") {
            // UB-36 not in this oracle
            mapped36 += 1;
            rr["outs"] = serde_json::from_str(&rr["outs"].to_string().replace("Not a correct int", "Not a correct float")).unwrap();
        }
        for k in ["outs", "saves", "phases", "errors", "bufs"] {
            if o[k] != rr[k] {
                let (a, b) = (o[k].to_string(), rr[k].to_string());
                let i = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
                let lo = i.saturating_sub(300);
                panic!("round {round}: {k} differ at {i}\nocaml ...{}\nrust  ...{}", &a[lo..(i + 200).min(a.len())], &b[lo..(i + 200).min(b.len())]);
            }
        }
        total += ops.len();
    }
    eprintln!(
        "profiling_vs_oracle: {total} ops compared ({skipped} rounds skipped: KNOWN(UB-34), unpatched oracle; \
         oracle with UB-36: {ub36}, {mapped36} rounds mapped back)"
    );
}

#[test]
fn ub36_int_field_message() {
    let j = Json::Assoc(
        [
            ("global_time", Json::Float(1.5)),
            ("story_time", Json::Float(2.5)),
            ("step_time", Json::Float(0.25)),
            ("next_depth", Json::String("x".into())),
            ("branch", Json::Int(1)),
            ("cut", Json::Int(2)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect(),
    );
    let e = sp::log_info_of_json(&j).unwrap_err();
    assert!(e.contains("Not a correct int"), "{e}");
    assert!(!e.contains("Not a correct float"), "{e}");
}

#[test]
fn ub38_exception_names() {
    let mut sl = Vec::new();
    ewp::stringlist_of_exception(&Exn::ScanFailure("bad input".into()), &mut sl);
    assert_eq!(sl, ["Scanf.Scan_failure(", "bad input", ")"]);
    let mut sl = Vec::new();
    ewp::stringlist_of_exception(&Exn::StreamError("x".into()), &mut sl);
    assert_eq!(sl, ["Stream.Error(", "x", ")"]);
}

#[test]
fn ub34_interrupted_cell_on_the_profiler() {
    let bp = buffer_parameters();
    let p = &bp.p;
    let error = ex::empty_exceptions_caught_and_uncaught();
    let log = sp::init_log_info();
    let (error, log) = sp::add_event(p, error, sp::StepKind::GraphConversion, None, log);
    let (error, log) = sp::add_event(p, error, sp::StepKind::BuildConfiguration, None, log);
    let (_, log) = sp::close_event(p, error, sp::StepKind::GraphConversion, None, log);
    assert_eq!(log.next_depth(), sp::init_log_info().next_depth());
    let bufs = finish_buffers(&bp.bufs);
    assert_eq!(bufs[0], json!(""), "main logger");
    let prof = bufs[1].as_str().unwrap();
    assert!(prof.contains("<TD>Interrupted</TD><TD>Build configuration</TD>"), "{prof}");
}
