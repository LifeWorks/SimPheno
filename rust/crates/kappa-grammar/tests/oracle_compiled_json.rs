//! Phase 3a shared types vs OCaml: for every `*.ka` file of the repository,
//! in syntax 4 and 3, the oracle's `compile` command runs
//! `LKappa_compiler.compil_of_ast` (then `Eval.compile`, `Model`) and dumps
//! each stage as JSON. On the raw response line:
//! * `ast_compiled`: Rust `AstCompiledData::of_json` then `to_json` must give
//!   the oracle's text byte for byte (Signature, Contact_map, Counters_info,
//!   NamedDecls, LKappa rules, Raw_mixture, compiled Ast).
//! * `model`: `contact_map` (plus the OCaml reader's reversal quirk),
//!   `update.signatures`, `tokens` and every `ast_rules` entry
//!   (`LKappa.rule_to_json`) must round-trip byte for byte as well.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_ds::json::Json;
use kappa_ds::json_read::{member, parse, to_string};
use kappa_ds::named_decls::NamedDecls;
use kappa_grammar::compiled::AstCompiledData;
use kappa_sitegraph::signature::Signatures;
use kappa_terms::contact_map;
use kappa_terms::lkappa::{rule_of_json, rule_of_json_fixed, rule_to_json};
use oracle_client::{skip_requested, Oracle};
use serde_json::json;
use std::rc::Rc;

fn diff(what: &str, ocaml: &str, rust: &str) -> String {
    let at = rust.bytes().zip(ocaml.bytes()).take_while(|(a, b)| a == b).count();
    let lo = at.saturating_sub(100);
    let ctx = |s: &str| s.get(lo..(at + 100).min(s.len())).unwrap_or("<non-char-boundary>").to_string();
    format!("{what}: differs at byte {at}\n  ocaml: {}\n  rust:  {}", ctx(ocaml), ctx(rust))
}

fn check(what: &str, ocaml: &Json, rust: Result<Json, String>, failures: &mut Vec<String>) -> bool {
    let o = ocaml.to_compact_string();
    match rust {
        Ok(r) => {
            let r = r.to_compact_string();
            if r == o {
                return true;
            }
            failures.push(diff(what, &o, &r));
        }
        Err(e) => failures.push(format!("{what}: reader failed: {e}")),
    }
    false
}

/// Model stage: contact map, signatures, tokens, LKappa rules.
fn check_model(tag: &str, model: &Json, failures: &mut Vec<String>, stats: &mut [usize; 4]) {
    let cm = member("contact_map", model).unwrap();
    // exact inverse
    if check(
        &format!("{tag} model.contact_map"),
        cm,
        contact_map::of_yojson_fixed(cm).map(|c| contact_map::to_yojson(&c)),
        failures,
    ) {
        stats[0] += 1;
    }
    // OCaml's reader keeps the reversed order: twice is the identity
    let twice = contact_map::of_yojson(cm)
        .map(|c| contact_map::to_yojson(&c))
        .and_then(|j| contact_map::of_yojson(&j))
        .map(|c| contact_map::to_yojson(&c));
    check(&format!("{tag} model.contact_map (of_yojson quirk)"), cm, twice, failures);
    let sigs = member("signatures", member("update", model).unwrap()).unwrap();
    if check(&format!("{tag} model.update.signatures"), sigs, Signatures::of_json(sigs).map(|s| s.to_json()), failures) {
        stats[1] += 1;
    }
    let toks = member("tokens", model).unwrap();
    check(
        &format!("{tag} model.tokens"),
        toks,
        NamedDecls::of_json(toks, |x| if *x == Json::Null { Ok(()) } else { Err("not null".into()) })
            .map(|t| t.to_json(|()| Json::Null)),
        failures,
    );
    let Json::List(fnames) = member("filenames", model).unwrap() else { panic!("filenames") };
    let files: Vec<String> = fnames.iter().map(|f| to_string(f).unwrap()).collect();
    let names: Vec<Rc<str>> = files.iter().map(|s| Rc::from(s.as_str())).collect();
    let Json::List(rules) = member("ast_rules", model).unwrap() else { panic!("ast_rules") };
    for (i, r) in rules.iter().enumerate() {
        let Json::List(p) = r else { panic!("ast_rule") };
        let rj = &p[1];
        let ok = check(
            &format!("{tag} model.ast_rules[{i}]"),
            rj,
            rule_of_json_fixed(&names, rj).map(|(g, r)| rule_to_json(&files, &g, &r)),
            failures,
        );
        if ok {
            stats[2] += 1;
        }
        // the faithful reader agrees unless the UB-14 radius quirk bites
        match rule_of_json(&names, rj) {
            Ok((g, r)) => {
                assert_eq!(rule_to_json(&files, &g, &r).to_compact_string(), rj.to_compact_string());
            }
            Err(_) => stats[3] += 1,
        }
    }
}

fn run() {
    let spawn = || match Oracle::spawn_path(common::oracle_bin().0) {
        Ok(o) => Some(o),
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            None
        }
        Err(e) => panic!("{e} (build it with `dune build dev/oracle/kappa_oracle.exe`, or set KAPPA_SKIP_ORACLE=1)"),
    };
    let Some(mut oracle) = spawn() else { return };
    let root = common::repo_root();
    let files = common::corpus();
    assert!(files.len() > 100, "found only {} .ka files", files.len());
    let mut failures = Vec::new();
    for syntax in [4, 3] {
        let (mut compiled, mut identical, mut errors, mut bad_line) = (0, 0, 0, 0);
        let mut stats = [0usize; 4];
        for rel in &files {
            let path = root.join(rel);
            let tag = format!("v{syntax} {rel}");
            let line = match oracle.call_raw(&json!({"cmd": "compile", "syntax": syntax, "files": [path]})) {
                Ok(l) => l,
                Err(e) => {
                    // non-UTF-8 output or a crash: restart
                    bad_line += 1;
                    eprintln!("{tag}: oracle: {e}");
                    oracle = spawn().unwrap();
                    continue;
                }
            };
            let resp = parse(&line).unwrap_or_else(|e| panic!("{tag}: {e}"));
            // the Rust writer must reproduce the whole line
            assert_eq!(resp.to_compact_string(), line, "{tag}: JSON writer");
            if member("error", &resp).unwrap() != &Json::Null {
                errors += 1;
                // an escaped exception can leave parser state behind
                oracle = spawn().unwrap();
            }
            let x = member("ast_compiled", &resp).unwrap();
            if *x != Json::Null {
                compiled += 1;
                if check(&format!("{tag} ast_compiled"), x, AstCompiledData::of_json(x).map(|d| d.to_json()), &mut failures) {
                    identical += 1;
                }
            }
            let model = member("model", &resp).unwrap();
            if *model != Json::Null {
                check_model(&tag, model, &mut failures, &mut stats);
            }
        }
        eprintln!(
            "syntax {syntax}: {} files, {compiled} with ast_compiled ({identical} byte-identical), \
             {errors} stopped by an error, {bad_line} unreadable responses; model: {} contact maps, \
             {} signatures, {} ast_rules identical, {} rules hit the rule_of_json radius quirk",
            files.len(),
            stats[0],
            stats[1],
            stats[2],
            stats[3]
        );
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn compiled_json_roundtrip_matches_ocaml() {
    std::thread::Builder::new().stack_size(512 << 20).spawn(run).unwrap().join().unwrap();
}
