//! Differential test of the KaSa influence map and flow (Phase 8b:
//! `kappa_kasa::influence_map`, `flow`, `reachability_analysis::
//! stochastic_classes`) against the oracle `oracle_kasa_influence`
//! (dev/oracle/oracle_kasa_influence.ml; its header documents the
//! requests and stages): the same requests on both sides, comparing for
//! every stage (`frontend`, `quarks`, `low`, `medium`, `bidirectional`,
//! `local`, `ode_flow`, `ctmc_flow`) the bytes written on stdout/stderr,
//! the influence map files, and the final error log (or the exception).
//!
//! Models and sharding as tests/oracle_frontend.rs (`KAPPA_KASA_MODELS`,
//! `KAPPA_KASA_SHARD`, `KAPPA_KASA_OUT`); `KAPPA_KASA_VARIANTS` (default
//! "0,1,2,3,4") picks the option sets: 0 default (DOT), 1 trace
//! (`--debugging-mode`), 2 HTML, 3 DIM, 4 DOT with
//! `--prompt-full-rule-def --prompt-full-var-def`. `KAPPA_KASA_STAGES`
//! (comma-separated) runs only these stages on the Rust side ("frontend" is
//! always run; a stage needs the ones it reads: low needs quarks, medium
//! low, bidirectional medium, local bidirectional; ode_flow and ctmc_flow
//! need only the frontend); the oracle answer is cut to the same stages,
//! and the error log is compared only when every stage runs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_grammar::driver::{parse_files_logged, Syntax};
use kappa_kasa::flow::ode_fragmentation;
use kappa_kasa::frontend::cckappa_sig::{Compil, KappaHandler};
use kappa_kasa::frontend::{handler, list_tokens, prepreprocess, preprocess};
use kappa_kasa::influence_map::{
    algebraic_construction, bidirectional_influence_map, influence_map, local_influence_map,
    print_quarks, quark,
};
use kappa_kasa::reachability_analysis::stochastic_classes;
use kappa_kasa::remanent_state::InternalInfluenceMap;
use kappa_logging::channel::OutChannel;
use kappa_logging::loggers::{self, Encoding};
use kappa_params::config;
use kappa_params::exception::catch;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::remanent_parameters::{get_parameters, set_prefix, update_prefix};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters, Tm};
use ocaml_compat::stdio;
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const STAGES: [&str; 8] = [
    "frontend",
    "quarks",
    "low",
    "medium",
    "bidirectional",
    "local",
    "ode_flow",
    "ctmc_flow",
];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn out_dir(sub: &str) -> PathBuf {
    let base = match std::env::var("KAPPA_KASA_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kasa-influence-tests"),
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
        // dev/oracle/kasa_models.py integration + examples (in Rust: no
        // Python, Phase 12)
        Err(_) => {
            let mut v = oracle_client::harness::kasa_models_integration(&repo());
            v.extend(oracle_client::harness::kasa_models_examples(&repo()));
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

fn parses(syntax: &str, files: &[String]) -> bool {
    parse_files_logged(
        syntax_of(syntax),
        files,
        |f| std::fs::read(f).map_err(|e| e.to_string()),
        &mut |_| (),
    )
    .is_ok()
}

struct Req<'a> {
    files: &'a [String],
    syntax: &'a str,
    trace: bool,
    im_format: &'a str,
    full_def: bool,
    local: &'a [(i64, Option<i64>, Option<i64>, i64)],
    selected: &'a [bool; 8],
}

/// the `local` requests of a model with `n` nodes
fn local_requests(n: i64) -> Vec<(i64, Option<i64>, Option<i64>, i64)> {
    let mut v = Vec::new();
    for k in 0..n.min(6) {
        v.push((k, None, None, 2));
        v.push((k, Some(1), Some(1), 3));
    }
    if n > 6 {
        v.push((n - 1, Some(0), None, 4));
    }
    v.push((n, None, None, 1));
    v
}

/// `influence` of oracle_kasa_influence.ml
fn rust_influence(r: &Req<'_>, dir: &Path) -> Value {
    let dir_s = dir.to_str().unwrap().to_string();
    config::update(|c| {
        c.syntax_version = r.syntax.to_string();
        c.trace = r.trace;
        c.influence_map_format = r.im_format.to_string();
        c.prompt_full_var_def = r.full_def;
        c.prompt_full_rule_def = r.full_def;
        c.do_ode_flow_of_information = true;
        c.do_stochastic_flow_of_information = true;
        c.influence_map_file = "influence".into();
        c.output_directory = dir_s.clone();
        c.output_cm_directory = dir_s.clone();
        c.output_im_directory = dir_s.clone();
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
    let (ext, mode) = match r.im_format {
        "HTML" => (".html", Encoding::HtmlGraph),
        "DIM" => (".dim.json", Encoding::Matrix),
        _ => (".dot", Encoding::Dot),
    };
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
    let dot = |p: &Parameters,
               error: Errors,
               h: &KappaHandler,
               c: &Compil,
               name: &str,
               im: &InternalInfluenceMap| {
        let path = dir.join(format!("{name}{ext}"));
        let ch = OutChannel::open_out(path.to_str().unwrap()).unwrap();
        let logger = loggers::open_logger_from_channel(Some(mode), &ch);
        let e = print_quarks::dot_of_influence_map(Some(&logger), p, error, h, c, im);
        loggers::close_logger(&logger);
        ch.close_out();
        e
    };
    let txt_maps =
        |p: &Parameters, error: Errors, h: &KappaHandler, c: &Compil, im: &InternalInfluenceMap| {
            let e = print_quarks::print_wake_up_map(p, error, h, c, &im.1);
            print_quarks::print_inhibition_map(p, e, h, c, &im.2)
        };
    let mut hc: Option<(KappaHandler, Compil)> = None;
    let mut quarks = None;
    let mut low: Option<InternalInfluenceMap> = None;
    let mut medium: Option<InternalInfluenceMap> = None;
    let mut bmap = None;
    let p_im = set_prefix(&p, "Influence_map:");
    let outcome: Result<(), String> = (|| {
        run("frontend", &mut || {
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
            let x = catch(|| {
                let (e, rc) = prepreprocess::translate_compil(&p, error.clone(), &c);
                let (e, h) = list_tokens::scan_compil(&update_prefix(&p, "Signature:"), e, &rc);
                let (e, h, cc) =
                    preprocess::translate_c_compil(&update_prefix(&p, "Compilation:"), e, &h, &rc);
                (e, h, cc)
            })
            .map_err(|e| e.to_printexc())?;
            error = x.0;
            hc = Some((x.1, x.2));
            Ok(())
        })?;
        let (h, c) = hc.as_ref().unwrap();
        let nrules = handler::nrules(&p, &error, h);
        let nvars = handler::nvars(&p, &error, h);
        let nodes: Vec<i64> = (0..nrules + nvars).collect();
        let sel = |k: usize| r.selected[k];
        if sel(1) {
            run("quarks", &mut || {
                let pq = set_prefix(&p, "Quarks:");
                let x = catch(|| {
                    let (e, q) = quark::quarkify(&pq, error.clone(), h, c);
                    let e = print_quarks::print_quarks(&pq, e, h, &q);
                    (e, q)
                })
                .map_err(|e| e.to_printexc())?;
                error = x.0;
                quarks = Some(x.1);
                Ok(())
            })?;
        }
        if sel(2) {
            run("low", &mut || {
                let q = quarks.as_ref().unwrap();
                let x = catch(|| {
                    let (e, wake, inhib) =
                        influence_map::compute_influence_map(&p_im, error.clone(), h, q, nrules);
                    let im = (nodes.clone(), wake, inhib);
                    let e = txt_maps(&p_im, e, h, c, &im);
                    let e = dot(&p, e, h, c, "low", &im);
                    (e, im)
                })
                .map_err(|e| e.to_printexc())?;
                error = x.0;
                low = Some(x.1);
                Ok(())
            })?;
        }
        if sel(3) {
            run("medium", &mut || {
                let l = low.as_ref().unwrap();
                let x = catch(|| {
                    let (e, wake) = algebraic_construction::filter_influence(
                        &p_im,
                        error.clone(),
                        h,
                        c,
                        &l.1,
                        true,
                    );
                    let (e, inhib) =
                        algebraic_construction::filter_influence(&p_im, e, h, c, &l.2, false);
                    let im = (nodes.clone(), wake, inhib);
                    let e = txt_maps(&p_im, e, h, c, &im);
                    let e = dot(&p, e, h, c, "medium", &im);
                    (e, im)
                })
                .map_err(|e| e.to_printexc())?;
                error = x.0;
                medium = Some(x.1);
                Ok(())
            })?;
        }
        if sel(4) {
            run("bidirectional", &mut || {
                let m = medium.as_ref().unwrap();
                let x = catch(|| {
                    let b = bidirectional_influence_map::convert(nrules, nvars, m);
                    let e = bidirectional_influence_map::dump(&p, h, error.clone(), &b);
                    (e, b)
                })
                .map_err(|e| e.to_printexc())?;
                error = x.0;
                bmap = Some(x.1);
                Ok(())
            })?;
        }
        if sel(5) {
            run("local", &mut || {
                let b = bmap.as_ref().unwrap();
                let e = catch(|| {
                    let mut bb = local_influence_map::init_blackboard(nrules, nvars);
                    let mut e = error.clone();
                    for (k, &(node, fwd, bwd, total)) in r.local.iter().enumerate() {
                        let (e2, im, bb2) = local_influence_map::explore_influence_map(
                            fwd, bwd, total, &p, e, bb, node, b,
                        );
                        bb = bb2;
                        e = dot(&p, e2, h, c, &format!("local_{k}"), &im);
                    }
                    e
                })
                .map_err(|e| e.to_printexc())?;
                error = e;
                Ok(())
            })?;
        }
        if sel(6) {
            run("ode_flow", &mut || {
                let e = catch(|| ode_fragmentation::scan_rule_set(&p, error.clone(), h, c).0)
                    .map_err(|e| e.to_printexc())?;
                error = e;
                Ok(())
            })?;
        }
        if sel(7) {
            run("ctmc_flow", &mut || {
                let e = catch(|| stochastic_classes::stochastic_classes(&p, error.clone(), h, c).0)
                    .map_err(|e| e.to_printexc())?;
                error = e;
                Ok(())
            })?;
        }
        Ok(())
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

/// the oracle answer cut to the selected stages (the error log is only
/// comparable when every stage runs; the files of unselected stages are
/// dropped)
fn cut(mut v: Value, selected: &[bool; 8]) -> Value {
    if selected.iter().all(|&b| b) {
        return v;
    }
    let keep: Vec<&str> = STAGES
        .iter()
        .zip(selected)
        .filter(|(_, &b)| b)
        .map(|(s, _)| *s)
        .collect();
    if let Some(Value::Array(st)) = v.get_mut("stages") {
        st.retain(|s| keep.contains(&s["stage"].as_str().unwrap_or("")));
    }
    if let Some(Value::Object(f)) = v.get_mut("files") {
        f.retain(|k, _| {
            keep.iter()
                .any(|a| k.starts_with(&format!("{a}.")) || k.starts_with(&format!("{a}_")))
        });
    }
    if let Some(o) = v.as_object_mut() {
        o.remove("errors");
    }
    v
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

/// Phase 12: `n_nodes` (the local requests) does not depend on the model
/// sets analysed before in the same thread
#[test]
fn n_nodes_does_not_depend_on_earlier_models() {
    let wd = std::env::temp_dir().join("kappa-kasa-tests");
    std::fs::create_dir_all(wd.join("output")).unwrap();
    std::env::set_current_dir(&wd).unwrap();
    let file = |f: &str| vec![repo().join(f).to_str().unwrap().to_string()];
    let protein = file("tests/integration/CMSB_paper/protein2x5.ka");
    let dimer = file("tests/integration/CMSB_paper/dimer.ka");
    let in_thread = |f: &(dyn Fn() -> (i64, i64) + Sync)| {
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .stack_size(1 << 30)
                .spawn_scoped(s, f)
                .unwrap()
                .join()
                .unwrap()
        })
    };
    let (fresh, _) = in_thread(&|| (n_nodes("3", &protein), 0));
    let (after, syntax3) = in_thread(&|| {
        let local = local_requests(n_nodes("3", &dimer));
        let dir = out_dir("thread_state");
        let _ = rust_influence(
            &Req {
                files: &dimer,
                syntax: "3",
                trace: true,
                im_format: "DOT",
                full_def: true,
                local: &local,
                selected: &[true; 8],
            },
            &dir,
        );
        let after = n_nodes("3", &protein);
        // what the count was before the reset: the configuration of the
        // last influence request (syntax 3)
        let _ = rust_influence(
            &Req {
                files: &dimer,
                syntax: "3",
                trace: false,
                im_format: "DOT",
                full_def: false,
                local: &local,
                selected: &[true; 8],
            },
            &dir,
        );
        (after, n_nodes_current_config("3", &protein))
    });
    eprintln!("protein2x5.ka: {fresh} nodes fresh, {after} after dimer.ka, {syntax3} with the syntax-3 configuration");
    assert_eq!(fresh, after);
    assert_eq!((fresh, syntax3), (22, 23));
}

/// (trace, im_format, full_def)
const VARIANTS: [(bool, &str, bool); 5] = [
    (false, "DOT", false),
    (true, "DOT", false),
    (false, "HTML", false),
    (false, "DIM", false),
    (false, "DOT", true),
];

#[test]
fn influence_vs_oracle_kasa_influence() {
    // KaSa's parameters (and the oracles) write output/profiling.html in
    // the current directory: work outside the source tree
    let wd = std::env::temp_dir().join("kappa-kasa-tests");
    std::fs::create_dir_all(wd.join("output")).unwrap();
    std::env::set_current_dir(&wd).unwrap();
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(run_all)
        .unwrap()
        .join()
        .unwrap();
}

/// the number of rules + variables of a model set (Rust frontend), for the
/// local requests. Counted with the default configuration (syntax V4 for
/// KaSa's link semantics, whatever the parse syntax), as when it ran in a
/// fresh thread (11b): the requests recorded in the golden set stay valid.
/// It used to run with the configuration the previous `rust_influence`
/// left (its `syntax_version`: protein2x5.ka, parsed as syntax 3, has 23
/// rules with KaSa's syntax-3 links, 22 with V4's, where `-> A()` creates
/// an agent whose sites are all missing): the "thread-local leak" of 11b
/// was this test's configuration, not the frontend (Phase 12).
fn n_nodes(syntax: &str, files: &[String]) -> i64 {
    config::reset();
    n_nodes_current_config(syntax, files)
}

fn n_nodes_current_config(syntax: &str, files: &[String]) -> i64 {
    let c = match parse_files_logged(
        syntax_of(syntax),
        files,
        |f| std::fs::read(f).map_err(|e| e.to_string()),
        &mut |_| (),
    ) {
        Ok(c) => c,
        Err(_) => return 0,
    };
    flush_std();
    stdio::capture(true);
    let n = catch(|| {
        let p = get_parameters(None, CalledFrom::KaSa).unwrap();
        let e = ewp::empty_exceptions_caught_and_uncaught();
        let (e, rc) = prepreprocess::translate_compil(&p, e, &c);
        let (e, h) = list_tokens::scan_compil(&p, e, &rc);
        let (e, h, _) = preprocess::translate_c_compil(&p, e, &h, &rc);
        handler::nrules(&p, &e, &h) + handler::nvars(&p, &e, &h)
    })
    .unwrap_or(0);
    flush_std();
    let _ = stdio::capture(false);
    n
}

fn run_all() {
    let mut oracle = match Oracle::spawn_kasa("oracle_kasa_influence") {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let variants: Vec<usize> = std::env::var("KAPPA_KASA_VARIANTS")
        .unwrap_or_else(|_| "0,1,2,3,4".into())
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    let mut selected = [true; 8];
    if let Ok(s) = std::env::var("KAPPA_KASA_STAGES") {
        selected = [false; 8];
        selected[0] = true;
        for x in s.split(',') {
            selected[STAGES
                .iter()
                .position(|y| *y == x.trim())
                .expect("KAPPA_KASA_STAGES: stage names")] = true;
        }
    }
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
        let nodes = n_nodes(&syntax, &files);
        let local = local_requests(nodes);
        let local_json: Vec<Value> = local
            .iter()
            .map(|&(a, b, c, d)| json!([a, b, c, d]))
            .collect();
        for &v in &variants {
            let (trace, im_format, full_def) = VARIANTS[v];
            let dir_o = out_dir(&format!("{mi}_{v}_ocaml"));
            let dir_r = out_dir(&format!("{mi}_{v}_rust"));
            let req = json!({"cmd": "influence", "files": files, "syntax": syntax, "dir": dir_o,
                             "trace": trace, "im_format": im_format, "full_def": full_def, "local": local_json});
            let expected = match oracle.call(&req) {
                Ok(v) => cut(v, &selected),
                Err(e) => {
                    failures.push(format!("{files:?} variant {v}: oracle failed: {e}"));
                    oracle = Oracle::spawn_kasa("oracle_kasa_influence").unwrap();
                    continue;
                }
            };
            let got = rust_influence(
                &Req {
                    files: &files,
                    syntax: &syntax,
                    trace,
                    im_format,
                    full_def,
                    local: &local,
                    selected: &selected,
                },
                &dir_r,
            );
            let got = cut(got, &selected);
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
    eprintln!("influence_vs_oracle_kasa_influence: {n} runs, {skipped} model sets skipped (do not parse), {} failures", failures.len());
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
