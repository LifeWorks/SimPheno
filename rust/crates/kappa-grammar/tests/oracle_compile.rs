//! Phase 3 gate: the whole compile path (`kappa_grammar::pipeline`) vs the
//! oracle's `compile` command. Every stage (`ast_compiled`, `model`,
//! `model_extra`, `has_tracking`, `init`, `dump_cc`, `model_interactive`,
//! `model_batch`), the `error` (kind, message, location), the `warnings`
//! and the `logs` must be byte-identical, on every corpus file (both
//! syntaxes), every KaSim invocation of the integration tests, samples
//! with `sharing` none/max, `max_time`/`max_events` and `var_overwrite`,
//! and mutated files (fuzz).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_ds::error::KappaError;
use kappa_ds::json::{esc_bytes, Json};
use kappa_ds::json_read::parse;
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_grammar::driver::{parse_files_compil, Syntax};
use kappa_grammar::pipeline::{compile, Options, Stages};
use kappa_terms::pattern::SharingLevel;
use oracle_client::{fbits, skip_requested, Oracle};
use serde_json::json;
use std::collections::BTreeMap;

fn loc_json(l: &Loc) -> Json {
    Json::String(esc_bytes(&ocaml_compat::ostr::to_bytes(&l.to_ocaml_string())))
}

fn error_json(e: &KappaError) -> Json {
    let k = |kind: &str, m: &[u8], l: &Loc| {
        Json::List(vec![Json::String(kind.into()), Json::String(esc_bytes(m)), loc_json(l)])
    };
    match e {
        KappaError::MalformedDecl(m, l) => k("Malformed_Decl", m, l),
        KappaError::InternalError(m, l) => k("Internal_Error", m, l),
        KappaError::SyntaxError(m, l) => k("Syntax_Error", m, l),
        e => Json::List(vec![Json::String("exn".into()), Json::String(esc_bytes(&ocaml_compat::ostr::to_bytes(&e.to_string())))]),
    }
}

/// The oracle answer the Rust pipeline gives.
fn rust_answer(st: &Stages) -> Vec<(String, Json)> {
    let mut out: Vec<(String, Json)> = Vec::new();
    let mut err = st.error.as_ref().map(error_json);
    let mut push = |k: &str, j: Json| out.push((k.to_string(), j));
    if let Some(d) = &st.ast_compiled {
        push("ast_compiled", d.to_json());
    }
    'stages: {
        let Some(m) = &st.model else { break 'stages };
        match m.to_yojson() {
            Ok(j) => push("model", j),
            Err(e) => {
                err = Some(error_json(&e));
                break 'stages;
            }
        }
        push("model_extra", st.model_extra_json().unwrap());
        push("has_tracking", Json::Bool(st.has_tracking.unwrap()));
        push("init", st.init_json().unwrap());
        match st.dump_cc_json().unwrap() {
            Ok(j) => push("dump_cc", j),
            Err(e) => {
                err = Some(error_json(&e));
                break 'stages;
            }
        }
        for (k, m) in [("model_interactive", &st.model_interactive), ("model_batch", &st.model_batch)] {
            let Some(m) = m else { break 'stages };
            match m.to_yojson() {
                Ok(j) => push(k, j),
                Err(e) => {
                    err = Some(error_json(&e));
                    break 'stages;
                }
            }
        }
    }
    if let Some(e) = err {
        push("error", e);
    }
    push(
        "warnings",
        Json::List(st.warnings.iter().map(|(m, l)| Json::List(vec![Json::String(esc_bytes(m)), loc_json(l)])).collect()),
    );
    push("logs", Json::List(st.logs.iter().map(|s| Json::String(esc_bytes(&ocaml_compat::ostr::to_bytes(s)))).collect()));
    out
}

struct Checker {
    oracle: Oracle,
    stats: BTreeMap<String, usize>,
}

impl Checker {
    fn new() -> Checker {
        Checker { oracle: Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}")), stats: BTreeMap::new() }
    }

    fn respawn(&mut self) {
        self.oracle = Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}"));
    }

    fn bump(&mut self, k: String) {
        *self.stats.entry(k).or_insert(0) += 1;
    }

    /// Compare one case. Returns the last stage both reached (`None`: not
    /// comparable). `skip_big_max`: skip max sharing on > 2000 rules.
    fn check(&mut self, files: &[String], opts: &Options, what: &str) -> Option<String> {
        let st = compile(files, opts);
        if st.abort.is_some() {
            self.bump("diverges (not sent)".into());
            return None;
        }
        let s = if opts.syntax == Syntax::V4 { 4 } else { 3 };
        let ow: Vec<_> = opts.var_overwrite.iter().map(|(n, v)| json!([n, v.to_ocaml_string()])).collect();
        let mut req = json!({"cmd": "compile", "syntax": s, "files": files, "var_overwrite": ow});
        match opts.sharing {
            SharingLevel::NoSharing => req["sharing"] = json!("none"),
            SharingLevel::MaxSharing => req["sharing"] = json!("max"),
            SharingLevel::CompatiblePatterns => {}
        }
        if let Some(t) = opts.max_time {
            req["max_time"] = fbits(t);
        }
        if let Some(e) = opts.max_events {
            req["max_events"] = json!(e);
        }
        let line = self.oracle.call_raw(&req).unwrap_or_else(|e| panic!("{what}: oracle: {e}"));
        let resp = parse(&line).unwrap_or_else(|e| panic!("{what}: {e}"));
        let Json::Assoc(exp) = resp else { panic!("{what}: not an object") };
        let mut got = rust_answer(&st);
        if !common::oracle_has("UB-11") {
            // UB-11/UB-12 (counters below their minimum, implicit counter
            // signatures): without an oracle holding the fix, skip the
            // cases where OCaml crashes or Rust answers differently for
            // that reason
            let text = |a: &[(String, Json)]| {
                a.iter().find(|(k, _)| k == "error").map(|(_, v)| v.to_compact_string()).unwrap_or_default()
            };
            let all = |a: &[(String, Json)]| {
                a.iter().map(|(k, v)| format!("{k}:{}", v.to_compact_string())).collect::<Vec<_>>()
            };
            // OCaml's UB-11 stack overflows happen in compil_of_ast, before
            // ast_compiled (later ones: the dump overflow below)
            let e = text(&exp);
            let exp_crash = common::ub11_ocaml_crash(&e)
                && (!e.contains("Stack overflow") || !exp.iter().any(|(k, _)| k == "ast_compiled"));
            if all(&exp) != all(&got)
                && (exp_crash
                    || common::ub11_rust_error(&text(&got))
                    || common::ub11_implicit_counters(opts.syntax, files))
            {
                self.bump("UB-11 affected, skipped (no patched oracle with UB-11)".into());
                if exp.iter().any(|(k, _)| k == "error") {
                    self.respawn();
                }
                return None;
            }
        }
        if !common::oracle_has("UB-15") {
            // UB-15 (shared port arrays in find_implicit_infos): without an
            // oracle holding the fix, skip the differing cases where OCaml
            // stops with the dangling-link internal error
            let e = exp.iter().find(|(k, _)| k == "error").map(|(_, v)| v.to_compact_string()).unwrap_or_default();
            let all = |a: &[(String, Json)]| {
                a.iter().map(|(k, v)| format!("{k}:{}", v.to_compact_string())).collect::<Vec<_>>()
            };
            if common::ub15_ocaml_crash(&e) && all(&exp) != all(&got) {
                self.bump("UB-15 affected, skipped (no patched oracle with UB-15)".into());
                self.respawn();
                return None;
            }
        }
        let overflow = Json::List(vec![Json::String("exn".into()), Json::String("Stack overflow".into())]);
        if exp.iter().any(|(k, v)| k == "error" && *v == overflow) && st.error.is_none() {
            // OCaml's non-tail-recursive `List.map` in a JSON writer of the
            // oracle's dump (e.g. `Instantiation.event_to_json` on the
            // ~10^6 actions of a huge initial mixture) overflows the
            // stack: not KaSim behaviour. Compare the stages OCaml dumped,
            // the logs, and the warnings it had emitted by then.
            let n = exp.iter().position(|(k, _)| k == "error").unwrap_or(0);
            let ew = exp.iter().find(|(k, _)| k == "warnings").map(|(_, v)| v.clone()).unwrap();
            let Json::List(ew) = ew else { panic!() };
            let mut g2: Vec<(String, Json)> = got[..n].to_vec();
            g2.push(("error".into(), overflow));
            for (k, v) in got.iter().filter(|(k, _)| k == "warnings" || k == "logs") {
                let v = match (k.as_str(), v) {
                    ("warnings", Json::List(l)) => Json::List(l[..ew.len().min(l.len())].to_vec()),
                    _ => v.clone(),
                };
                g2.push((k.clone(), v));
            }
            got = g2;
            self.bump("ocaml stack overflow in the dump (prefix compared)".into());
        }
        let ek: Vec<&str> = exp.iter().map(|(k, _)| k.as_str()).collect();
        let gk: Vec<&str> = got.iter().map(|(k, _)| k.as_str()).collect();
        for ((k, e), (_, g)) in exp.iter().zip(got.iter()) {
            let (e, g) = (e.to_compact_string(), g.to_compact_string());
            if e != g {
                let at = e.bytes().zip(g.bytes()).take_while(|(a, b)| a == b).count();
                let lo = at.saturating_sub(200);
                let cut = |s: &str| {
                    let mut hi = (at + 200).min(s.len());
                    let mut lo = lo.min(hi);
                    while !s.is_char_boundary(lo) {
                        lo -= 1;
                    }
                    while !s.is_char_boundary(hi) {
                        hi += 1;
                    }
                    s[lo..hi].to_string()
                };
                panic!(
                    "{what}: stage {k} differs at byte {at} (ocaml stages {ek:?}, rust {gk:?})\n ocaml: {}\n rust:  {}",
                    cut(&e),
                    cut(&g)
                );
            }
        }
        assert_eq!(ek, gk, "{what}: stages");
        let has_error = ek.contains(&"error");
        if has_error {
            // an escaped exception can leave state behind: restart
            self.respawn();
        }
        let last = ek.iter().rev().find(|k| !matches!(**k, "warnings" | "logs" | "error")).copied();
        let tag = match (last, has_error) {
            (None, _) => "error before ast_compiled".to_string(),
            (Some(l), true) => format!("error after {l}"),
            (Some(l), false) => format!("ok ({l})"),
        };
        self.bump(format!("{:?} {tag}", opts.syntax));
        Some(tag)
    }
}

fn big_stack(f: fn()) {
    std::thread::Builder::new().stack_size(512 << 20).spawn(f).unwrap().join().unwrap();
}

fn n_rules(syntax: Syntax, f: &str) -> usize {
    parse_files_compil(syntax, &[f.to_string()]).map(|c| c.rules.len()).unwrap_or(0)
}

#[test]
fn compile_matches_ocaml_on_corpus() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = common::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let mut c = Checker::new();
        let files = common::corpus();
        for f in &files {
            for syntax in [Syntax::V4, Syntax::V3] {
                c.check(std::slice::from_ref(f), &Options::new(syntax), &format!("{f} ({syntax:?})"));
            }
        }
        eprintln!("corpus: {} files; {:?}", files.len(), c.stats);
    });
}

#[test]
fn compile_matches_ocaml_with_options() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = common::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let mut c = Checker::new();
        let files = common::corpus();
        let (mut n_none, mut n_max, mut n_limits, mut n_ow) = (0, 0, 0, 0);
        for (i, f) in files.iter().enumerate() {
            let one = std::slice::from_ref(f);
            let ok = |t: Option<String>| t.is_some_and(|t| t.starts_with("ok"));
            if i % 3 == 0 {
                let o = Options { sharing: SharingLevel::NoSharing, ..Options::new(Syntax::V4) };
                n_none += usize::from(ok(c.check(one, &o, &format!("{f} sharing none"))));
            }
            if i % 3 == 1 && n_rules(Syntax::V4, f) <= 2000 {
                let o = Options { sharing: SharingLevel::MaxSharing, ..Options::new(Syntax::V4) };
                n_max += usize::from(ok(c.check(one, &o, &format!("{f} sharing max"))));
            }
            if i % 3 == 2 {
                let o = Options { max_time: Some(123.25), max_events: Some(4567), ..Options::new(Syntax::V4) };
                n_limits += usize::from(ok(c.check(one, &o, &format!("{f} max_time/max_events"))));
                let o = Options { max_time: Some(0.1), ..Options::new(Syntax::V4) };
                c.check(one, &o, &format!("{f} max_time"));
            }
            if i % 4 == 0 {
                if let Ok(compil) = parse_files_compil(Syntax::V4, one) {
                    // the oracle reads its requests as UTF-8 JSON: a name that
                    // is not ASCII cannot be passed byte for byte (kasim's
                    // non_utf8.rs checks `-var` with such names end to end)
                    let ascii = |x: &String| x.is_ascii();
                    if let Some(((x, _), _)) = compil.variables.first().filter(|((x, _), _)| ascii(x)) {
                        let o = Options { var_overwrite: vec![(x.clone(), Nbr::I(42))], ..Options::new(Syntax::V4) };
                        n_ow += usize::from(ok(c.check(one, &o, &format!("{f} overwrite {x}"))));
                    }
                    if let Some(((x, _), _)) = compil.variables.last().filter(|((x, _), _)| ascii(x)) {
                        let o = Options { var_overwrite: vec![(x.clone(), Nbr::F(0.5))], ..Options::new(Syntax::V4) };
                        c.check(one, &o, &format!("{f} overwrite last {x}"));
                    }
                }
            }
        }
        eprintln!("options: none {n_none}, max {n_max}, limits {n_limits}, overwrite {n_ow} ok; {:?}", c.stats);
        assert!(n_none > 50 && n_max > 50 && n_limits > 50 && n_ow > 20);
    });
}

#[test]
fn compile_matches_ocaml_on_test_invocations() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = common::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let mut c = Checker::new();
        let mut n = 0;
        for readme in common::readmes() {
            let dir = readme.parent().unwrap().to_path_buf();
            for line in std::fs::read_to_string(&readme).unwrap().lines() {
                if !line.contains("KaSim") || line.trim_start().starts_with('#') {
                    continue;
                }
                let words: Vec<&str> = line.split_whitespace().collect();
                let files: Vec<String> = words
                    .iter()
                    .filter(|w| w.ends_with(".ka"))
                    .map(|w| dir.join(w).strip_prefix(&root).unwrap().to_string_lossy().to_string())
                    .collect();
                if files.is_empty() || !files.iter().all(|f| std::path::Path::new(f).exists()) {
                    continue;
                }
                let syntax = if line.contains("-syntax 3") { Syntax::V3 } else { Syntax::V4 };
                c.check(&files, &Options::new(syntax), &format!("{} ({syntax:?}): {files:?}", readme.display()));
                n += 1;
            }
        }
        eprintln!("{n} invocations; {:?}", c.stats);
        assert!(n >= 111);
    });
}

#[test]
fn compile_fuzz_matches_ocaml() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = common::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let files: Vec<String> =
            common::corpus().into_iter().filter(|f| std::fs::metadata(f).map(|m| m.len() < 20_000).unwrap_or(false)).collect();
        let tmp = std::env::temp_dir().join(format!("kappa-compilefuzz-{}", oracle_client::golden::run_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut c = Checker::new();
        let mut g = common::SplitMix(0xC0F1);
        let patched = common::oracle_bin().1;
        let want: usize = std::env::var("KAPPA_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
        let (mut kept, mut tried) = (0, 0);
        while kept < want {
            tried += 1;
            assert!(tried < want * 50, "too few mutants compile");
            let f = &files[g.below(files.len())];
            let src = std::fs::read(f).unwrap();
            let m = common::mutate(&mut g, &src);
            let path = tmp.join(format!("case{tried}.ka"));
            std::fs::write(&path, &m).unwrap();
            let p = path.to_string_lossy().to_string();
            let syntax = if g.below(4) == 0 { Syntax::V3 } else { Syntax::V4 };
            let mut opts = Options::new(syntax);
            match g.below(6) {
                0 => opts.sharing = SharingLevel::NoSharing,
                1 => opts.sharing = SharingLevel::MaxSharing,
                2 => {
                    opts.max_time = Some(10.0);
                    opts.max_events = Some(100);
                }
                _ => {}
            }
            // only mutants that go through every stage count (UB-3..UB-6:
            // mutants the unpatched lexers handle differently need the
            // patched oracle)
            if (patched || !common::lexer_fix_affected(&m)) && parse_files_compil(syntax, std::slice::from_ref(&p)).is_ok() {
                let tag = c.check(std::slice::from_ref(&p), &opts, &format!("case {tried} from {f} ({syntax:?}), at {p}"));
                if tag.is_some_and(|t| t == "ok (model_batch)") {
                    kept += 1;
                    if std::str::from_utf8(&m).is_err() {
                        c.bump("kept, not UTF-8".into());
                    }
                }
            }
            std::fs::remove_file(&path).unwrap();
        }
        eprintln!("fuzz: {kept} compiling cases out of {tried} mutants; {:?}", c.stats);
    });
}

/// Hand-written models for the `Eval`/`Model` errors and warnings.
const EVAL_CASES: &[&str] = &[
    // alarm <= 0
    "%agent: A(x)\n%init: 1 A()\n%mod: alarm 0 [true] do $STOP;\n",
    // label not referring to a Kappa expression
    "%agent: A(x)\n%var: 'v' 1\n%init: 1 A()\n%mod: [true] do $TRACK 'v' [true];\n",
    "%agent: A(x)\n%init: 1 A()\n%mod: [true] do $TRACK 'nolabel' [true];\n",
    // tracking a rule label and a variable
    "%agent: A(x)\n'r' A(x[.]),A(x[.]) -> A(x[1]),A(x[1]) @ 1\n%var: 'v' |A(x[_])|\n%init: 1 A()\n%mod: [true] do $TRACK 'r' [true]; $TRACK 'v' [false];\n",
    // SPECIES_OF on two connected components
    "%agent: A(x)\n%init: 1 A()\n%mod: [true] do $SPECIES_OF A(),A() [true] > \"f\";\n",
    "%agent: A(x)\n%init: 1 A()\n%mod: [true] do $SPECIES_OF A(x[_]) [true] > \"f\"; $SPECIES_OF A() [false] > \"g\";\n",
    // unary rates
    "%agent: A(x,y)\nA(x[.]),A(y[.]) -> A(x[1]),A(y[1]) @ 1 {2}\n%init: 10 A()\n",
    "%agent: A(x,y)\nA(x[.]) -> A(x[.]) @ 1 {2}\n%init: 10 A()\n",
    "%agent: A(x,y)\nA(x[_]),A(y[.]) -> A(x[_]),A(y[.]) @ 1 {2:3}\n%init: 10 A()\n",
    "%agent: A(x,y)\nA(x[.]),A(y[.]),A() -> A(x[1]),A(y[1]),A() @ 1 {2}\n%init: 10 A()\n",
    // initial quantities depending on occurrences / mixtures in rates
    "%agent: A(x)\n%var: 'n' |A()|\n%init: 'n' A()\n",
    "%agent: A(x)\n%token: t\n%init: |t| A()\n",
    "%agent: A(x)\nA() -> . @ |A()|\n%init: 1 A()\n",
    // tokens, $APPLY ambiguity, print/snapshot/din/plot effects
    "%agent: A(x)\n%token: t\n%token: u\nA() -> . | 2 t, (|A()| + 1) u @ 1\n%init: 3 t\n%init: 4 u\n%init: 1 A()\n%mod: [true] do $APPLY 1 A(x[_])-; $PRINT \"a\" > \"b\"; $SNAPSHOT \"s\"; $PLOTENTRY; $DIN \"f\" [true]; $DIN \"f\" [false]; $UPDATE 'x' 2;\n%var: 'x' |t|\n",
    "%agent: A(x)\n%init: 1 A()\n%mod: [E] > 2 do $APPLY 1 A(x[#])-;\n",
    // constant propagation: [Tmax]/[Emax], division by zero, if/bool
    "%agent: A(x)\n%var: 'a' [Tmax] / 2\n%var: 'b' 'a' + [Emax]\n%var: 'c' 3 [mod] 0\n%init: 1 A()\n",
    "%agent: A(x)\n%var: 'a' 3 [mod] 0\n%init: 1 A()\n",
    "%agent: A(x)\n%var: 'a' [true] [?] 1 [:] [Emax]\n%var: 'b' ([T] > 1 || [false]) [?] [Tmax] [:] |A()|\n%obs: 'o' [not] [true] [?] 'a' [:] 'b'\nA() -> . @ 'a' * 'b'\n%init: 1 A()\n%mod: [Tmax] > 1 && [E] > 1 do $STOP; repeat [Emax] < 1 || [T] > 0\n",
    // time-dependent observables, alarms with and without precondition
    "%agent: A(x)\n%var: 't' [T]\n%obs: 'o' 't' + 1\n%init: 1 A()\n%mod: alarm 2.5 do $STOP;\n%mod: alarm 1 [E] > 2 do $PLOTENTRY; repeat [true]\n",
];

#[test]
fn compile_matches_ocaml_on_eval_cases() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = common::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let tmp = std::env::temp_dir().join(format!("kappa-evalcases-{}", oracle_client::golden::run_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut c = Checker::new();
        for (i, src) in EVAL_CASES.iter().enumerate() {
            let p = tmp.join(format!("eval{i}.ka"));
            std::fs::write(&p, src).unwrap();
            let p = p.to_string_lossy().to_string();
            for o in [Options::new(Syntax::V4), Options { max_time: Some(5.0), max_events: Some(7), ..Options::new(Syntax::V4) }] {
                let tag = c.check(std::slice::from_ref(&p), &o, &format!("eval case {i}: {src}"));
                eprintln!("case {i}: {tag:?}");
            }
        }
        eprintln!("{:?}", c.stats);
    });
}
