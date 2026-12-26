//! Layer 2 / Phase 2 gate: the parsing AST (`Ast.compil_to_json`, byte
//! for byte) or the list of syntax errors (message bytes + location) of
//! every `.ka` file in both syntaxes, of the multi-file invocations found in
//! the integration tests, and of mutated files (fuzz), vs OCaml.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_ds::json::esc_bytes;
use kappa_grammar::driver::{parse_files_with_stale, ParseOutcome, Syntax};
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};

/// The Rust result in the oracle's response format.
fn rust_response(syntax: Syntax, files: &[String]) -> (Value, bool) {
    let (r, stale) = parse_files_with_stale(syntax, files);
    let v = match r {
        ParseOutcome::Ok(compil) => json!({"ok": esc_bytes(&ocaml_compat::ostr::to_bytes(&compil))}),
        ParseOutcome::Errors(errs) => json!({"errors": errs
            .iter()
            .map(|(m, l)| json!([esc_bytes(m), esc_bytes(&ocaml_compat::ostr::to_bytes(&l.to_ocaml_string()))]))
            .collect::<Vec<_>>()}),
        ParseOutcome::InternalError(m, l) => {
            json!({"internal_error": [[esc_bytes(&m), esc_bytes(&ocaml_compat::ostr::to_bytes(&l.to_ocaml_string()))]]})
        }
        ParseOutcome::Escaped(e) => json!({"escaped": e}),
        ParseOutcome::Diverges => json!({"diverges": true}),
    };
    (v, stale)
}

/// Compare one case; returns a short tag for statistics.
fn check(o: &mut Oracle, syntax: Syntax, files: &[String], what: &str) -> &'static str {
    let (mut got, stale) = rust_response(syntax, files);
    if !common::oracle_has("UB-10") {
        // UB-10: the unpatched OCaml writes an absent agent as `null`
        if let Some(Value::String(t)) = got.get_mut("ok") {
            *t = common::ub10_absent_as_null(t);
        }
    }
    // UB-7 fixed: Rust no longer reads above the parser stack top
    assert!(!stale, "{what}: stale parser stack read in Rust");
    if !common::oracle_has("UB-7") && got.to_string().contains(common::UB7_MESSAGE) {
        // UB-7: the unpatched OCaml locates this error at a stale slot
        return "skipped (no patched oracle with UB-7)";
    }
    let req = json!({"cmd":"parse","syntax": if syntax == Syntax::V4 { 4 } else { 3 },"files":files});
    if got.get("diverges").is_some() {
        assert!(common::oracle_with_timeout(&req, 3).is_none(), "{what}: Rust says OCaml hangs, but it answered");
        return "diverges";
    }
    // a read above the parser stack top depends on the OCaml process'
    // history: compare with a fresh process
    let answer = if stale {
        match common::oracle_with_timeout(&req, 60) {
            None => Err("fresh oracle timed out".to_string()),
            Some(v) => match v.get("error") {
                Some(e) => Err(e.to_string()),
                None => Ok(v),
            },
        }
    } else {
        o.call(&req).map_err(|e| e.to_string())
    };
    match answer {
        Ok(mut exp) => {
            // OCaml's own JSON round trip is lossy (Absent locations, ...):
            // only the JSON text is compared
            if let Some(m) = exp.as_object_mut() {
                m.remove("roundtrip");
            }
            assert_eq!(got, exp, "{what}");
            if stale {
                "stale-read"
            } else if got.get("ok").is_some() {
                "ok"
            } else {
                "errors"
            }
        }
        Err(e) => {
            // an exception escaped the OCaml parser (e.g. Failure from the
            // lexer): the OCaml process state is now stale, respawn
            *o = Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}"));
            let msg = e;
            let esc = got.get("escaped").and_then(Value::as_str).unwrap_or_else(|| panic!("{what}: OCaml raised {msg}, Rust gave {got}"));
            assert!(msg.contains(esc), "{what}: OCaml raised {msg}, Rust escaped {esc}");
            "escaped"
        }
    }
}

#[test]
fn parse_matches_ocaml_on_corpus() {
    if skip_requested() {
        return;
    }
    let root = common::repo_root();
    std::env::set_current_dir(&root).unwrap();
    let mut o = Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}"));
    let mut stats = std::collections::BTreeMap::new();
    for f in common::corpus() {
        for syntax in [Syntax::V4, Syntax::V3] {
            let tag = check(&mut o, syntax, std::slice::from_ref(&f), &format!("{f} ({syntax:?})"));
            *stats.entry((format!("{syntax:?}"), tag)).or_insert(0) += 1;
        }
    }
    eprintln!("corpus: {stats:?}");
}

/// The file lists of the integration tests' KaSim invocations (several
/// files are concatenated in order).
#[test]
fn parse_matches_ocaml_on_test_invocations() {
    if skip_requested() {
        return;
    }
    let root = common::repo_root();
    std::env::set_current_dir(&root).unwrap();
    let mut o = Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}"));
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
            check(&mut o, syntax, &files, &format!("{} ({syntax:?})", readme.display()));
            n += 1;
        }
    }
    eprintln!("{n} invocations identical");
    assert!(n >= 111, "expected all 111 KaSim invocations naming .ka files");
}

#[test]
fn parse_fuzz_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let root = common::repo_root();
    std::env::set_current_dir(&root).unwrap();
    let files = common::corpus();
    let tmp = std::env::temp_dir().join(format!("kappa-parsefuzz-{}", oracle_client::golden::run_id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut o = Oracle::spawn_path(common::oracle_bin().0).unwrap_or_else(|e| panic!("{e}"));
    let mut g = common::SplitMix(0x9A55);
    let patched = common::oracle_bin().1;
    let cases: usize = std::env::var("KAPPA_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let mut stats = std::collections::BTreeMap::new();
    for case in 0..cases {
        let f = &files[g.below(files.len())];
        let src = std::fs::read(f).unwrap();
        let m = common::mutate(&mut g, &src);
        if !patched && common::lexer_fix_affected(&m) {
            // UB-3..UB-6: needs the patched oracle
            *stats.entry(("any".to_string(), "skipped (no patched oracle with UB-3)")).or_insert(0) += 1;
            continue;
        }
        let path = tmp.join(format!("case{case}.ka"));
        std::fs::write(&path, &m).unwrap();
        let p = path.to_string_lossy().to_string();
        let syntax = if g.below(4) == 0 { Syntax::V3 } else { Syntax::V4 };
        let tag = check(&mut o, syntax, std::slice::from_ref(&p), &format!("case {case} from {f} ({syntax:?}), file kept at {p}"));
        *stats.entry((format!("{syntax:?}"), tag)).or_insert(0) += 1;
        std::fs::remove_file(&path).unwrap();
    }
    eprintln!("fuzz: {stats:?}");
}
