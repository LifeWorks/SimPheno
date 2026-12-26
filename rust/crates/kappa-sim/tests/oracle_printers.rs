//! Phase 5a: the model printers KaSim uses for its outputs vs the oracle's
//! `printers` command (dev/oracle/kappa_oracle.ml): `Kappa_printer.env`
//! (noCounters false/true), `env_kappa`, `decompiled_env`, plot legends,
//! `Model.print_ast_rule`/`print_rule`, `decompiled_rule`, `modification`,
//! `Contact_map.print_cycles`, `Pattern.Env.print`,
//! `Data.print_initial_inputs`, `Rule_interpreter.print` of the initial
//! state, and the `--compile` stderr of `Eval.compile ~compile_mode_on`.
//! All byte-identical on the corpus (both syntaxes, debug on a sample) and
//! on compile-fuzz mutants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../../kappa-grammar/tests/common/mod.rs"]
mod gcommon;

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::{esc_bytes, Json};
use kappa_ds::json_read::parse;
use kappa_ds::loc::Loc;
use kappa_grammar::configuration::Period;
use kappa_grammar::driver::{parse_files_compil, Syntax};
use kappa_grammar::pipeline::{compile, Options};
use kappa_sim::counter::Counter;
use kappa_sim::model_print::{print_graph, print_initial_inputs};
use kappa_sim::state_interpreter::build_initial_state;
use kappa_terms::kappa_printer;
use kappa_terms::model::{self, Model};
use kappa_terms::contact_map;
use ocaml_compat::format::Formatter;
use oracle_client::{skip_requested, Oracle};
use serde_json::json;
use std::collections::BTreeMap;

fn loc_json(l: &Loc) -> Json {
    Json::String(esc_bytes(&ocaml_compat::ostr::to_bytes(&l.to_ocaml_string())))
}

fn pexn(e: &KappaError) -> Json {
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

fn txt(f: impl FnOnce() -> KResult<Vec<u8>>) -> Json {
    match f() {
        Ok(b) => Json::String(esc_bytes(&b)),
        Err(e) => pexn(&e),
    }
}

/// `Format.asprintf "%a" pr x`
fn asprint(pr: impl FnOnce(&mut Formatter) -> KResult<()>) -> KResult<Vec<u8>> {
    let mut f = Formatter::new();
    pr(&mut f)?;
    f.print_flush();
    Ok(f.take_buffer())
}

fn rust_answer(files: &[String], opts: &Options, debug: bool, with_graph: bool) -> Option<Vec<(String, Json)>> {
    ocaml_compat::stdio::reset();
    ocaml_compat::stdio::capture(true);
    let st = compile(files, opts);
    ocaml_compat::stdio::with_err(|f| f.print_flush());
    let (_, err) = ocaml_compat::stdio::capture(false).unwrap();
    if st.abort.is_some() {
        return None;
    }
    let mut out: Vec<(String, Json)> = Vec::new();
    let Some(env) = &st.model else {
        if st.ast_compiled.is_some() {
            out.push(("compile_stderr".into(), Json::String(esc_bytes(&err))));
        }
        out.push(("error".into(), pexn(st.error.as_ref().unwrap())));
        return Some(out);
    };
    out.push(("compile_stderr".into(), Json::String(esc_bytes(&err))));
    let mut put = |k: &str, v: Json| out.push((k.to_string(), v));
    put("env0", txt(|| asprint(|f| kappa_printer::env(f, false, env))));
    put("env1", txt(|| asprint(|f| kappa_printer::env(f, true, env))));
    put("env_kappa", txt(|| asprint(|f| kappa_printer::env_kappa(f, false, env))));
    put("decompiled_env", txt(|| asprint(|f| kappa_printer::decompiled_env(f, false, env))));
    for (k, nc) in [("legend0", false), ("legend1", true)] {
        put(k, txt(|| Ok(kappa_printer::plot_legend(nc, env)?.join(&b'\n'))));
    }
    for (k, nc) in [("ast_rules0", false), ("ast_rules1", true)] {
        put(
            k,
            Json::List(
                (0..=env.nb_syntactic_rules())
                    .map(|i| txt(|| asprint(|f| model::print_ast_rule(f, nc, Some(env), i))))
                    .collect(),
            ),
        );
    }
    put(
        "rules",
        Json::List((0..env.nb_rules()).map(|i| txt(|| asprint(|f| model::print_rule(f, false, Some(env), i)))).collect()),
    );
    put(
        "decompiled_rules",
        Json::List(
            env.rules.iter().map(|r| txt(|| asprint(|f| kappa_printer::decompiled_rule(f, false, true, env, r)))).collect(),
        ),
    );
    put(
        "mods",
        Json::List(
            env.interventions
                .iter()
                .map(|p| {
                    Json::List(
                        p.effect
                            .iter()
                            .map(|m| txt(|| asprint(|f| kappa_printer::modification(f, false, Some(env), m))))
                            .collect(),
                    )
                })
                .collect(),
        ),
    );
    let d = st.ast_compiled.as_ref().unwrap();
    put("cycles", txt(|| asprint(|f| contact_map::print_cycles(f, env.signatures(), &d.contact_map))));
    put("domain", txt(|| asprint(|f| env.domain().print(f, debug))));
    let mut conf = st.conf.clone().unwrap();
    conf.seed = Some(42);
    conf.plot_period = Some(conf.plot_period.unwrap_or(Period::DT(1.)));
    conf.output_file_name = Some(conf.output_file_name.clone().unwrap_or_else(|| "data.csv".into()));
    let init = st.init.as_ref().unwrap();
    put("inputs", txt(|| asprint(|f| print_initial_inputs(f, None, &conf, env, init))));
    if with_graph {
        put("graph", txt(|| graph(env, init)));
    }
    Some(out)
}

fn graph(env: &Model, init: &[kappa_grammar::eval::Init]) -> KResult<Vec<u8>> {
    let counter = Counter::create(None, None, None, None, Period::DT(1.), env.nb_rules());
    let mut outputs = |_| {};
    let (mut sim, _) = build_initial_state(
        &mut outputs,
        false,
        counter,
        env,
        false,
        false,
        ocaml_compat::random::State::make(&[42]),
        init,
        3,
        true,
    )?;
    asprint(|f| print_graph(f, env, &mut sim.graph))
}

struct Checker {
    oracle: Oracle,
    stats: BTreeMap<String, usize>,
}

impl Checker {
    fn new() -> Checker {
        Checker { oracle: Oracle::spawn_path(gcommon::oracle_bin().0).unwrap_or_else(|e| panic!("{e}")), stats: BTreeMap::new() }
    }

    fn bump(&mut self, k: String) {
        *self.stats.entry(k).or_insert(0) += 1;
    }

    /// Compare one case; `Some(true)` if the model compiled.
    /// `with_graph`: also build and print the initial state (off for mutants
    /// whose initial quantities may have been mutated: they can be huge).
    fn check(&mut self, files: &[String], syntax: Syntax, debug: bool, with_graph: bool, what: &str) -> Option<bool> {
        let opts = Options { compile_mode_on: true, debug_mode: debug, ..Options::new(syntax) };
        let Some(got) = rust_answer(files, &opts, debug, with_graph) else {
            self.bump("diverges (not sent)".into());
            return None;
        };
        let s = if syntax == Syntax::V4 { 4 } else { 3 };
        let req = json!({"cmd": "printers", "syntax": s, "files": files, "debug": debug, "graph": with_graph});
        let line = self.oracle.call_raw(&req).unwrap_or_else(|e| panic!("{what}: oracle: {e}"));
        let Json::Assoc(exp) = parse(&line).unwrap_or_else(|e| panic!("{what}: {e}")) else { panic!() };
        let ek: Vec<&str> = exp.iter().map(|(k, _)| k.as_str()).collect();
        let gk: Vec<&str> = got.iter().map(|(k, _)| k.as_str()).collect();
        for ((k, e), (_, g)) in exp.iter().zip(got.iter()) {
            let (e, g) = (e.to_compact_string(), g.to_compact_string());
            if e != g {
                let at = e.bytes().zip(g.bytes()).take_while(|(a, b)| a == b).count();
                let cut = |s: &str| {
                    let mut lo = at.saturating_sub(300).min(s.len());
                    let mut hi = (at + 300).min(s.len());
                    while !s.is_char_boundary(lo) {
                        lo -= 1;
                    }
                    while !s.is_char_boundary(hi) {
                        hi += 1;
                    }
                    s[lo..hi].to_string()
                };
                panic!("{what}: key {k} differs at byte {at}\n ocaml: {}\n rust:  {}", cut(&e), cut(&g));
            }
        }
        assert_eq!(ek, gk, "{what}: keys");
        let ok = !ek.contains(&"error");
        if !ok {
            self.oracle = Oracle::spawn_path(gcommon::oracle_bin().0).unwrap();
        }
        let errs = exp
            .iter()
            .filter(|(k, v)| {
                let v = v.to_compact_string();
                k != "error"
                    && ["[\"exn\"", "[\"Internal_Error\"", "[\"Malformed_Decl\"", "[\"Syntax_Error\""]
                        .iter()
                        .any(|p| v.contains(p))
            })
            .count();
        self.bump(format!("{syntax:?} {}{}", if ok { "ok" } else { "error" }, if errs > 0 { " (some printer raised)" } else { "" }));
        Some(ok)
    }
}

fn big_stack(f: fn()) {
    std::thread::Builder::new().stack_size(512 << 20).spawn(f).unwrap().join().unwrap();
}

fn n_rules(syntax: Syntax, f: &str) -> usize {
    parse_files_compil(syntax, &[f.to_string()]).map(|c| c.rules.len() + c.init.len()).unwrap_or(0)
}

#[test]
fn printers_match_ocaml_on_corpus() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = gcommon::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let mut c = Checker::new();
        let files = gcommon::corpus();
        let mut skipped = Vec::new();
        for (i, f) in files.iter().enumerate() {
            for syntax in [Syntax::V4, Syntax::V3] {
                // the generated counter models (> 2000 rules) take minutes
                if n_rules(syntax, f) > 2000 {
                    skipped.push(f.clone());
                    continue;
                }
                c.check(std::slice::from_ref(f), syntax, false, true, &format!("{f} ({syntax:?})"));
                if i % 4 == 0 {
                    c.check(std::slice::from_ref(f), syntax, true, true, &format!("{f} ({syntax:?}) debug"));
                }
            }
        }
        eprintln!("corpus: {} files; skipped {skipped:?}; {:?}", files.len(), c.stats);
    });
}

#[test]
fn printers_match_ocaml_on_fuzz() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = gcommon::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let files: Vec<String> = gcommon::corpus()
            .into_iter()
            .filter(|f| std::fs::metadata(f).map(|m| m.len() < 20_000).unwrap_or(false))
            .collect();
        let tmp = std::env::temp_dir().join(format!("kappa-printfuzz-{}", oracle_client::golden::run_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut c = Checker::new();
        let mut g = gcommon::SplitMix(0x9E1);
        let want: usize = std::env::var("KAPPA_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
        let (mut kept, mut tried) = (0, 0);
        while kept < want {
            tried += 1;
            assert!(tried < want * 50, "too few mutants compile");
            let f = &files[g.below(files.len())];
            let src = std::fs::read(f).unwrap();
            let m = gcommon::mutate(&mut g, &src);
            let path = tmp.join(format!("case{tried}.ka"));
            std::fs::write(&path, &m).unwrap();
            let p = path.to_string_lossy().to_string();
            let syntax = if g.below(4) == 0 { Syntax::V3 } else { Syntax::V4 };
            let debug = g.below(4) == 0;
            // the initial state is only built when no line mentioning an
            // initial quantity or a variable was touched by the mutation
            let key_lines = |b: &[u8]| -> Vec<Vec<u8>> {
                b.split(|&c| c == b'\n')
                    .filter(|l| l.windows(5).any(|w| w == b"%init" || w == b"%var:" || w == b"%toke"))
                    .map(<[u8]>::to_vec)
                    .collect()
            };
            let with_graph = key_lines(&src) == key_lines(&m);
            // UB-3..UB-6: mutants the unpatched lexers handle differently
            // need the patched oracle
            if (gcommon::oracle_bin().1 || !gcommon::lexer_fix_affected(&m))
                && parse_files_compil(syntax, std::slice::from_ref(&p)).is_ok()
                && c.check(std::slice::from_ref(&p), syntax, debug, with_graph, &format!("case {tried} from {f} ({syntax:?}), at {p}"))
                    == Some(true)
            {
                kept += 1;
                if std::str::from_utf8(&m).is_err() {
                    c.bump("kept, not UTF-8".into());
                }
                if with_graph {
                    c.bump("with graph".into());
                }
            }
            std::fs::remove_file(&path).unwrap();
        }
        eprintln!("fuzz: {kept} compiling cases out of {tried} mutants; {:?}", c.stats);
    });
}
