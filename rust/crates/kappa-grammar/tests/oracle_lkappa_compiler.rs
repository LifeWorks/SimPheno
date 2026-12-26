//! Phase 3b gate: `LKappa_compiler.compil_of_ast` (with
//! `Counters_compiler`) vs OCaml. For every `.ka` file in both syntaxes,
//! every KaSim invocation of the integration tests, a `var_overwrite`
//! sample and mutated files (fuzz), the oracle's `compile` command stopped
//! after `ast_compiled` gives either the `AstCompiledData` JSON (compared
//! byte for byte with the Rust writer's) or the exception (kind, message,
//! location); the warnings must be identical too. Cases where OCaml did not
//! get to `compil_of_ast` (no `configured` mark: parse or `Configuration`
//! errors) are counted and skipped.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_ds::error::KappaError;
use kappa_ds::json::{esc_bytes, Json};
use kappa_ds::json_read::{member, parse};
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_grammar::ast::SyntaxVersion;
use kappa_grammar::driver::{parse_files_compil, Syntax};
use kappa_grammar::lkappa_compiler::compil_of_ast;
use ocaml_compat::format::Formatter;
use oracle_client::{skip_requested, Oracle};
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

/// Rust result as `(ast_compiled or error, warnings)`; `None` if the Rust
/// parser rejects the input.
fn rust_result(syntax: Syntax, files: &[String], overwrite: &[(String, Nbr)]) -> Option<(Result<Json, Json>, Json)> {
    let compil = parse_files_compil(syntax, files).ok()?;
    let sv = if syntax == Syntax::V4 { SyntaxVersion::V4 } else { SyntaxVersion::V3 };
    let mut warnings = Vec::new();
    let mut warning = |pos: &Loc, pr: &mut dyn FnMut(&mut Formatter)| {
        let mut f = Formatter::new();
        f.set_margin(1_000_000);
        f.set_max_indent(999_999);
        pr(&mut f);
        f.print_flush();
        warnings.push(Json::List(vec![Json::String(esc_bytes(&f.take_buffer())), loc_json(pos)]));
    };
    let r = compil_of_ast(&mut warning, false, sv, overwrite, compil);
    let r = r.map(|d| d.to_json()).map_err(|e| error_json(&e));
    Some((r, Json::List(warnings)))
}

struct Checker {
    oracle: Oracle,
    stats: BTreeMap<String, usize>,
}

impl Checker {
    fn new() -> Checker {
        Checker { oracle: Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}")), stats: BTreeMap::new() }
    }

    /// Compare one case; `None` when OCaml stopped before `compil_of_ast`, or
    /// when the case was skipped (UB-11 without an oracle holding it).
    fn check(&mut self, syntax: Syntax, files: &[String], overwrite: &[(String, Nbr)], what: &str) -> Option<&'static str> {
        let s = if syntax == Syntax::V4 { 4 } else { 3 };
        let ow: Vec<_> = overwrite.iter().map(|(n, v)| json!([n, v.to_ocaml_string()])).collect();
        let req = json!({"cmd": "compile", "syntax": s, "files": files, "stop_after": "ast_compiled", "var_overwrite": ow});
        let line = self.oracle.call_raw(&req).unwrap_or_else(|e| panic!("{what}: oracle: {e}"));
        let resp = parse(&line).unwrap_or_else(|e| panic!("{what}: {e}"));
        let tag = if member("configured", &resp).unwrap() == &Json::Null {
            "not configured"
        } else {
            let (got, warnings) = rust_result(syntax, files, overwrite)
                .unwrap_or_else(|| panic!("{what}: OCaml parsed it, Rust did not"));
            let err = member("error", &resp).unwrap();
            let exp_r = member("ast_compiled", &resp).unwrap().to_compact_string();
            let (got_r, got_e) = match &got {
                Ok(j) => (j.to_compact_string(), String::new()),
                Err(e) => (String::new(), e.to_compact_string()),
            };
            let same = err.to_compact_string() == (if got.is_ok() { "null".to_string() } else { got_e.clone() })
                && (got.is_err() || exp_r == got_r)
                && member("warnings", &resp).unwrap().to_compact_string() == warnings.to_compact_string();
            if !same
                && !common::oracle_has("UB-11")
                && (common::ub11_ocaml_crash(&err.to_compact_string())
                    || common::ub11_rust_error(&got_e)
                    || common::ub11_implicit_counters(syntax, files))
            {
                // UB-11/UB-12: needs an oracle holding the fix
                "UB-11 affected, skipped (no patched oracle with UB-11)"
            } else {
                let tag = match got {
                    Ok(j) => {
                        assert_eq!(err, &Json::Null, "{what}: OCaml raised, Rust compiled");
                        let exp = member("ast_compiled", &resp).unwrap().to_compact_string();
                        let got = j.to_compact_string();
                        if exp != got {
                            let at = exp.bytes().zip(got.bytes()).take_while(|(a, b)| a == b).count();
                            let lo = at.saturating_sub(150);
                            panic!(
                                "{what}: ast_compiled differs at byte {at}\n ocaml: {}\n rust:  {}",
                                exp.get(lo..(at + 150).min(exp.len())).unwrap_or("?"),
                                got.get(lo..(at + 150).min(got.len())).unwrap_or("?")
                            );
                        }
                        "ok"
                    }
                    Err(e) => {
                        assert_eq!(err.to_compact_string(), e.to_compact_string(), "{what}: error");
                        "error"
                    }
                };
                assert_eq!(
                    member("warnings", &resp).unwrap().to_compact_string(),
                    warnings.to_compact_string(),
                    "{what}: warnings"
                );
                tag
            }
        };
        if member("error", &resp).unwrap() != &Json::Null {
            // an escaped exception can leave state behind: restart
            self.oracle = Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}"));
        }
        *self.stats.entry(format!("{syntax:?} {tag}")).or_insert(0) += 1;
        (tag != "not configured" && !tag.starts_with("UB-11")).then_some(tag)
    }
}

fn big_stack(f: fn()) {
    std::thread::Builder::new().stack_size(512 << 20).spawn(f).unwrap().join().unwrap();
}

#[test]
fn lkappa_compiler_matches_ocaml_on_corpus() {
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
                c.check(syntax, std::slice::from_ref(f), &[], &format!("{f} ({syntax:?})"));
            }
        }
        // var_overwrite: the first declared variable of a sample of files
        let mut n_ow = 0;
        for f in files.iter().step_by(3) {
            let Ok(compil) = parse_files_compil(Syntax::V4, std::slice::from_ref(f)) else { continue };
            let Some(((x, _), _)) = compil.variables.first() else { continue };
            let ow = [(x.clone(), Nbr::I(42))];
            if c.check(Syntax::V4, std::slice::from_ref(f), &ow, &format!("{f} overwrite {x}")).is_some() {
                n_ow += 1;
            }
            // twice the same variable, and an undeclared one
            let ow = [(x.clone(), Nbr::I(1)), ("__undeclared".to_string(), Nbr::F(2.5)), (x.clone(), Nbr::I(2))];
            c.check(Syntax::V4, std::slice::from_ref(f), &ow, &format!("{f} overwrite twice {x}"));
        }
        eprintln!("corpus: {} files, {n_ow} overwrite cases; {:?}", files.len(), c.stats);
        assert!(n_ow > 20);
    });
}

#[test]
fn lkappa_compiler_matches_ocaml_on_test_invocations() {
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
                c.check(syntax, &files, &[], &format!("{} ({syntax:?}): {files:?}", readme.display()));
                n += 1;
            }
        }
        eprintln!("{n} invocations; {:?}", c.stats);
        assert!(n >= 111);
    });
}

#[test]
fn lkappa_compiler_fuzz_matches_ocaml() {
    if skip_requested() {
        return;
    }
    big_stack(|| {
        let root = common::repo_root();
        std::env::set_current_dir(&root).unwrap();
        let files = common::corpus();
        let tmp = std::env::temp_dir().join(format!("kappa-lkcfuzz-{}", oracle_client::golden::run_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut c = Checker::new();
        let mut g = common::SplitMix(0x1CA9);
        let patched = common::oracle_bin().1;
        let want: usize = std::env::var("KAPPA_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
        let (mut kept, mut tried) = (0, 0);
        while kept < want {
            tried += 1;
            assert!(tried < want * 50, "too few mutants parse");
            let f = &files[g.below(files.len())];
            let src = std::fs::read(f).unwrap();
            let m = common::mutate(&mut g, &src);
            let path = tmp.join(format!("case{tried}.ka"));
            std::fs::write(&path, &m).unwrap();
            let p = path.to_string_lossy().to_string();
            let syntax = if g.below(4) == 0 { Syntax::V3 } else { Syntax::V4 };
            // UB-3..UB-6: mutants the unpatched lexers handle differently
            // need the patched oracle
            if (patched || !common::lexer_fix_affected(&m))
                && parse_files_compil(syntax, std::slice::from_ref(&p)).is_ok()
                && c.check(syntax, std::slice::from_ref(&p), &[], &format!("case {tried} from {f} ({syntax:?}), kept at {p}"))
                    .is_some()
            {
                kept += 1;
                if std::str::from_utf8(&m).is_err() {
                    *c.stats.entry("kept, not UTF-8".into()).or_insert(0) += 1;
                }
            }
            std::fs::remove_file(&path).unwrap();
        }
        eprintln!("fuzz: {kept} compiled cases out of {tried} mutants; {:?}", c.stats);
    });
}
