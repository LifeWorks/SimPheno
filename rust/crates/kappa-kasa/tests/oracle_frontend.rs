//! Differential test of the KaSa frontend (`kappa_kasa::frontend`) against
//! the stage oracle `oracle_kasa_frontend` (dev/oracle/oracle_kasa_frontend.ml;
//! its header documents the requests):
//! the same requests on both sides, comparing for every stage (`parse`,
//! `ckappa`, `handler`, `c_compil`, `contact_map`) the bytes written on
//! stdout/stderr, the contact map file, and the final error log (or the
//! exception, e.g. the safe-mode `Uncaught_exception`).
//!
//! The oracle's dump of the refined (ckappa) compil is mirrored by
//! [`dump_ckappa`]: keep the two in step.
//!
//! Models: `KAPPA_KASA_MODELS=FILE` (lines "SYNTAX<TAB>FILE1 FILE2 ...", as
//! written by dev/oracle/kasa_models.py and dev/oracle/kasa_fuzz_models.py),
//! otherwise every model set of tests/integration and every
//! examples/**/*.ka (kasa_models.py). `KAPPA_KASA_SHARD=i/n` takes every
//! n-th set; `KAPPA_KASA_VARIANTS` (default "0,1,2,3") the option sets:
//! 0 default (unsafe, DOT), 1 `--debugging-mode` (trace), 2 GEPHI contact
//! map, 3 safe mode (`--no-unsafe-mode`). `KAPPA_KASA_OUT` is the work
//! directory. Model sets that do not parse (Rust parser, which earlier
//! phases keep identical to OCaml's) are skipped: KaSa exits there, the
//! oracle would too. An example that does not parse in syntax 4 is tried
//! in syntax 3.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_grammar::ast::InitT;
use kappa_grammar::driver::{parse_files_logged, Syntax};
use kappa_kasa::frontend::ckappa_sig::CkCompil;
use kappa_kasa::frontend::{
    list_tokens, prepreprocess, preprocess, print_cckappa, print_ckappa, print_handler,
};
use kappa_logging::channel::OutChannel;
use kappa_logging::loggers;
use kappa_params::config;
use kappa_params::exception::catch;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::remanent_parameters::{get_logger, get_parameters, update_prefix};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters, Tm};
use kappa_terms::alg_expr::AlgExpr;
use ocaml_compat::stdio;
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::rc::Rc;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn out_dir(sub: &str) -> PathBuf {
    let base = match std::env::var("KAPPA_KASA_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kasa-frontend-tests"),
    };
    let d = base.join(sub);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// (syntax, files) model sets
fn model_sets() -> Vec<(String, Vec<String>)> {
    let parse = |text: &str| -> Vec<(String, Vec<String>)> {
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let (s, f) = l.split_once('\t').unwrap();
                (s.to_string(), f.split(' ').map(str::to_string).collect())
            })
            .collect()
    };
    match std::env::var("KAPPA_KASA_MODELS") {
        Ok(f) => parse(&std::fs::read_to_string(f).unwrap()),
        Err(_) => {
            let mut v = Vec::new();
            for what in ["integration", "examples"] {
                let o = std::process::Command::new("python3")
                    .arg("-I")
                    .arg(repo().join("dev/oracle/kasa_models.py"))
                    .arg(what)
                    .output()
                    .unwrap();
                v.extend(parse(&String::from_utf8_lossy(&o.stdout)));
            }
            v
        }
    }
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

fn syntax_of(s: &str) -> Syntax {
    if s == "3" {
        Syntax::V3
    } else {
        Syntax::V4
    }
}

/// Does the model set parse (Rust parser, no output)?
fn parses(syntax: &str, files: &[String]) -> bool {
    parse_files_logged(
        syntax_of(syntax),
        files,
        |f| std::fs::read(f).map_err(|e| e.to_string()),
        &mut |_| (),
    )
    .is_ok()
}

/// `dump_ckappa` of oracle_kasa_frontend.ml
fn dump_ckappa(p: &Parameters, mut error: Errors, compil: &CkCompil) -> Errors {
    let log = get_logger(p).clone();
    let line = |s: &str| {
        loggers::print_string(&log, s);
        loggers::print_newline(&log);
    };
    for (label, _guard, (rule, _)) in &compil.rules {
        line(&format!(
            "rule {} prefix={} delta={} {} bidir={}",
            label.as_ref().map(|(l, _)| l.as_str()).unwrap_or("_"),
            rule.prefix,
            rule.delta,
            match rule.interprete_delta {
                kappa_kasa::frontend::ckappa_sig::Direction::Direct => "Direct",
                kappa_kasa::frontend::ckappa_sig::Direction::Reverse => "Reverse",
            },
            rule.from_a_biderectional_rule
        ));
        line(&format!("ast: {}", rule.ast));
        line(&format!("ast_no_rate: {}", rule.ast_no_rate));
        line(&format!("original_ast: {}", rule.original_ast));
        line(&format!(
            "original_ast_no_rate: {}",
            rule.original_ast_no_rate
        ));
        error = print_ckappa::print_rule(p, error, rule);
        loggers::print_newline(&log);
        error = print_ckappa::print_alg(p, error, &rule.k_def.0);
        loggers::print_newline(&log);
        if let Some((k, _)) = &rule.k_un {
            error = print_ckappa::print_alg(p, error, k);
            loggers::print_newline(&log);
        }
    }
    for ((name, _), (alg, _)) in &compil.variables {
        loggers::print_string(&log, format!("var {name}: "));
        error = print_ckappa::print_alg(p, error, alg);
        loggers::print_newline(&log);
    }
    for (alg, _) in &compil.observables {
        loggers::print_string(&log, "obs: ");
        error = print_ckappa::print_alg(p, error, alg);
        loggers::print_newline(&log);
    }
    for (_guard, (alg, _), init) in &compil.init {
        loggers::print_string(&log, "init: ");
        error = print_ckappa::print_alg(p, error, alg);
        loggers::print_string(&log, " ");
        match init {
            InitT::InitMix((m, _)) => {
                error = print_ckappa::print_alg(p, error, &AlgExpr::KappaInstance(m.clone()));
            }
            InitT::InitTok(l) => {
                for (t, _) in l {
                    loggers::print_string(&log, format!("{t} "));
                }
            }
        }
        loggers::print_newline(&log);
    }
    error
}

struct Req<'a> {
    files: &'a [String],
    syntax: &'a str,
    unsafe_: bool,
    trace: bool,
    cm_format: &'a str,
}

/// `frontend` of oracle_kasa_frontend.ml
fn rust_frontend(r: &Req<'_>, dir: &std::path::Path) -> Value {
    let dir_s = dir.to_str().unwrap().to_string();
    config::update(|c| {
        c.syntax_version = r.syntax.to_string();
        c.unsafe_ = r.unsafe_;
        c.trace = r.trace;
        c.contact_map_format = r.cm_format.to_string();
        c.contact_map_file = "contact".into();
        c.output_directory = dir_s.clone();
        c.output_cm_directory = dir_s.clone();
    });
    let mut p = get_parameters(None, CalledFrom::KaSa).unwrap();
    {
        let m = Rc::make_mut(&mut p.marshalisable_parameters);
        m.command_line = Rc::from(vec!["KaSa".to_string(), "oracle".to_string()]);
        m.launching_date = Tm {
            tm_year: 70,
            tm_mday: 1,
            ..Tm::default()
        };
        m.time_shift = 0;
        m.hostname = "host".into();
        m.version = "VERSION".into();
        m.tk_interface = false;
    }
    let mut error = ewp::empty_exceptions_caught_and_uncaught();
    let mut stages = Vec::new();
    let mut run = |name: &str, f: &mut dyn FnMut() -> Result<(), String>| -> Result<(), String> {
        flush_std();
        stdio::capture(true);
        let r = f();
        flush_std();
        let (out, err) = stdio::capture(false).unwrap();
        stages.push(json!({"stage": name, "out": ostr(&out), "err": ostr(&err)}));
        r
    };
    let mut compil = None;
    let mut refined: Option<CkCompil> = None;
    let mut handler = None;
    let outcome: Result<(), String> = (|| {
        run("parse", &mut || {
            let c = parse_files_logged(
                syntax_of(r.syntax),
                r.files,
                |f| std::fs::read(f).map_err(|e| e.to_string()),
                &mut |s| {
                    stdio::with_out(|f| {
                        f.print_string(s);
                        f.print_newline();
                    })
                },
            )
            .map_err(|e| format!("parse failure {e:?}"))?;
            compil = Some(c);
            Ok(())
        })?;
        run("ckappa", &mut || {
            let c = compil.as_ref().unwrap();
            let x = catch(|| {
                let (e, rc) = prepreprocess::translate_compil(&p, error.clone(), c);
                let e = dump_ckappa(&p, e, &rc);
                (e, rc)
            })
            .map_err(|e| e.to_printexc())?;
            error = x.0;
            refined = Some(x.1);
            Ok(())
        })?;
        run("handler", &mut || {
            let ps = update_prefix(&p, "Signature:");
            let rc = refined.as_ref().unwrap();
            let x = catch(|| {
                let (e, h) = list_tokens::scan_compil(&ps, error.clone(), rc);
                let e = print_handler::print_handler(&ps, e, &h);
                (e, h)
            })
            .map_err(|e| e.to_printexc())?;
            error = x.0;
            handler = Some(x.1);
            Ok(())
        })?;
        run("c_compil", &mut || {
            let pc = update_prefix(&p, "Compilation:");
            let rc = refined.as_ref().unwrap();
            let h = handler.as_ref().unwrap();
            let x = catch(|| {
                let (e, h, cc) = preprocess::translate_c_compil(&pc, error.clone(), h, rc);
                let e = print_cckappa::print_compil(&pc, e, &h, &cc);
                (e, h)
            })
            .map_err(|e| e.to_printexc())?;
            error = x.0;
            handler = Some(x.1);
            Ok(())
        })?;
        run("contact_map", &mut || {
            let h = handler.as_ref().unwrap();
            let gephi = r.cm_format == "GEPHI";
            let e = catch(|| {
                let (e, cm) = preprocess::export_contact_map(&p, error.clone(), h);
                let scc: preprocess::SccMap<i64> = kappa_toolset::map_wrapper::map::empty();
                let name = dir.join(if gephi { "contact.gexf" } else { "contact.dot" });
                let ch = OutChannel::open_out(name.to_str().unwrap()).unwrap();
                let logger = loggers::open_logger_from_channel(None, &ch);
                let e = if gephi {
                    preprocess::gexf_of_contact_map(Some(&logger), &p, e, h, &scc, &cm)
                } else {
                    preprocess::dot_of_contact_map(Some(&logger), &p, e, h, &scc, &cm)
                };
                ch.close_out();
                e
            })
            .map_err(|e| e.to_printexc())?;
            error = e;
            Ok(())
        })
    })();
    if let Some(ch) = loggers::channel_of_logger(&p.profiler) {
        ch.close_out();
    }
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut files = serde_json::Map::new();
    for n in names {
        if n != "profiling.html" {
            files.insert(
                n.clone(),
                json!(ostr(&std::fs::read(dir.join(&n)).unwrap())),
            );
        }
    }
    match outcome {
        Ok(()) => {
            let j: Value = serde_json::from_str(&ewp::to_json(&error).to_compact_string()).unwrap();
            json!({"stages": stages, "files": files, "errors": j})
        }
        Err(x) => json!({"stages": stages, "files": files, "exn": x}),
    }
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
        (Value::String(x), Value::String(y)) => {
            // first differing line
            for (i, (l1, l2)) in x.split('\n').zip(y.split('\n')).enumerate() {
                if l1 != l2 {
                    return format!("{path} line {}: OCaml {l1:?} / Rust {l2:?}", i + 1);
                }
            }
            format!(
                "{path}: OCaml {} lines / Rust {} lines",
                x.split('\n').count(),
                y.split('\n').count()
            )
        }
        _ => {
            let s = |v: &Value| v.to_string().chars().take(400).collect::<String>();
            format!("{path}: OCaml {} / Rust {}", s(a), s(b))
        }
    }
}

const VARIANTS: [(bool, bool, &str); 4] = [
    (true, false, "DOT"),
    (true, true, "DOT"),
    (true, false, "GEPHI"),
    (false, false, "DOT"),
];

#[test]
fn frontend_vs_oracle_kasa_frontend() {
    // KaSa's parameters (and the oracles) write output/profiling.html in
    // the current directory: work outside the source tree
    let wd = std::env::temp_dir().join("kappa-kasa-tests");
    std::fs::create_dir_all(wd.join("output")).unwrap();
    std::env::set_current_dir(&wd).unwrap();
    // the ported recursions are deep (the KaSa binary runs on a 1 GiB stack)
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(run_all)
        .unwrap()
        .join()
        .unwrap();
}

fn run_all() {
    let mut oracle = match Oracle::spawn_kasa("oracle_kasa_frontend") {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let variants: Vec<usize> = std::env::var("KAPPA_KASA_VARIANTS")
        .unwrap_or_else(|_| "0,1,2,3".into())
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    let (mut n, mut skipped) = (0, 0);
    let mut failures = Vec::new();
    // KAPPA_KASA_SHARD=i/n: every n-th model set from the i-th; the work
    // directories keep the set's index in the full list (golden records of
    // a sharded recording serve the full run)
    let shard: Option<(usize, usize)> = std::env::var("KAPPA_KASA_SHARD").ok().map(|sh| {
        let (i, n) = sh.split_once('/').unwrap();
        (i.parse().unwrap(), n.parse().unwrap())
    });
    for (mi, (syntax, files)) in model_sets().into_iter().enumerate() {
        if shard.is_some_and(|(i, n)| mi % n != i) {
            continue;
        }
        let syntax = if parses(&syntax, &files) {
            syntax
        } else if syntax == "4" && parses("3", &files) {
            "3".to_string()
        } else {
            skipped += 1;
            continue;
        };
        for &v in &variants {
            let (unsafe_, trace, cm_format) = VARIANTS[v];
            let dir_o = out_dir(&format!("{mi}_{v}_ocaml"));
            let dir_r = out_dir(&format!("{mi}_{v}_rust"));
            let req = json!({"cmd": "frontend", "files": files, "syntax": syntax, "dir": dir_o,
                             "unsafe": unsafe_, "trace": trace, "cm_format": cm_format});
            let expected = match oracle.call(&req) {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!("{files:?} variant {v}: oracle failed: {e}"));
                    oracle = Oracle::spawn_kasa("oracle_kasa_frontend").unwrap();
                    continue;
                }
            };
            let got = rust_frontend(
                &Req {
                    files: &files,
                    syntax: &syntax,
                    unsafe_,
                    trace,
                    cm_format,
                },
                &dir_r,
            );
            n += 1;
            if expected != got {
                failures.push(format!(
                    "{files:?} syntax {syntax} variant {v}: {}",
                    first_diff(&expected, &got, "")
                ));
            } else {
                let _ = std::fs::remove_dir_all(&dir_o);
                let _ = std::fs::remove_dir_all(&dir_r);
            }
        }
    }
    eprintln!("frontend_vs_oracle_kasa_frontend: {n} runs, {skipped} model sets skipped (do not parse), {} failures", failures.len());
    for f in &failures {
        eprintln!("FAIL {f}");
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
