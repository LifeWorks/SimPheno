//! Layer 2: token streams (kind, payload, start/end positions) of every
//! `.ka` file, and the lexer error if any, vs the OCaml lexers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_ds::json::esc_bytes;
use kappa_ds::loc::Pos;
use kappa_grammar::lexbuf::{LexBuf, LexError};
use kappa_grammar::{lexer3, lexer4, tokens3, tokens4};
use oracle_client::{fbits, skip_requested, Oracle};
use serde_json::{json, Value};

fn pos(p: &Pos) -> Value {
    json!([p.lnum, p.bol, p.cnum])
}

fn describe4(t: &tokens4::Token) -> Value {
    use tokens4::Token::*;
    let payload = match t {
        Int(i) => json!(i),
        Float(f) => fbits(*f),
        Id(s) | Label(s) | String(s) | Space(s) | Comment(s) => json!(s),
        _ => Value::Null,
    };
    json!([t.name(), payload])
}

fn describe3(t: &tokens3::Token) -> Value {
    use tokens3::Token::*;
    let payload = match t {
        Int(i) => json!(i),
        Float(f) => fbits(*f),
        Id(s) | Label(s) | String(s) | KappaMrk(s) => json!(s),
        _ => Value::Null,
    };
    json!([t.name(), payload])
}

pub fn lex4(file: &str, src: Vec<u8>) -> (Vec<Value>, Value) {
    lex(4, file, src)
}

/// Lex a whole file like the oracle's `lex` command.
pub fn lex(syntax: u8, file: &str, src: Vec<u8>) -> (Vec<Value>, Value) {
    let mut lb = LexBuf::new(file, src);
    let mut out = Vec::new();
    loop {
        let r = if syntax == 4 {
            lexer4::token(&mut lb).map(|t| (t == tokens4::Token::Eof, describe4(&t)))
        } else {
            lexer3::token(&mut lb).map(|t| (t == tokens3::Token::Eof, describe3(&t)))
        };
        match r {
            Ok((eof, d)) => {
                out.push(json!([d, pos(&lb.start_p), pos(&lb.curr_p)]));
                if eof {
                    return (out, Value::Null);
                }
            }
            Err(LexError::Syntax(msg, loc)) => {
                return (out, json!([esc_bytes(&msg), esc_bytes(&ocaml_compat::ostr::to_bytes(&loc.to_ocaml_string()))]));
            }
            Err(LexError::Failure(f)) => return (out, json!({"failure": f})),
            Err(e) => return (out, json!(format!("{e:?}"))),
        }
    }
}

#[test]
fn lexer4_matches_ocaml_on_corpus() {
    corpus_test(4);
}

#[test]
fn lexer3_matches_ocaml_on_corpus() {
    corpus_test(3);
}

fn corpus_test(syntax: u8) {
    if skip_requested() {
        return;
    }
    let root = common::repo_root();
    std::env::set_current_dir(&root).unwrap();
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let files = common::corpus();
    assert!(files.len() > 400, "corpus too small: {}", files.len());
    let mut n_err = 0;
    for f in &files {
        let exp = o.call(&json!({"cmd":"lex","syntax":syntax,"file":f})).unwrap_or_else(|e| panic!("{f}: {e}"));
        let (toks, err) = lex(syntax, f, std::fs::read(f).unwrap());
        let et = exp["tokens"].as_array().unwrap();
        for (i, (a, b)) in toks.iter().zip(et.iter()).enumerate() {
            assert_eq!(a, b, "{f}: token #{i}");
        }
        assert_eq!(toks.len(), et.len(), "{f}: token count");
        assert_eq!(err, exp["lex_error"], "{f}: lexer error");
        n_err += usize::from(!err.is_null());
    }
    eprintln!("syntax {syntax}: {} files lexed identically ({} end in a lexer error)", files.len(), n_err);
}

#[test]
fn lexer4_fuzz_matches_ocaml() {
    fuzz_test(4);
}

#[test]
fn lexer3_fuzz_matches_ocaml() {
    fuzz_test(3);
}

fn fuzz_test(syntax: u8) {
    if skip_requested() {
        return;
    }
    let root = common::repo_root();
    std::env::set_current_dir(&root).unwrap();
    let files = common::corpus();
    let tmp = std::env::temp_dir().join(format!("kappa-lexfuzz{syntax}-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = common::SplitMix(0x1E8 + u64::from(syntax));
    let cases: usize = std::env::var("KAPPA_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let (mut diverged, mut errors) = (0, 0);
    for case in 0..cases {
        let f = &files[g.below(files.len())];
        let src = std::fs::read(f).unwrap();
        // keep cases small: a window of the file
        let a = g.below(src.len().max(1));
        let w = &src[a.min(src.len())..(a + 1 + g.below(600)).min(src.len())];
        let m = common::mutate(&mut g, w);
        let path = tmp.join(format!("case{case}.ka"));
        std::fs::write(&path, &m).unwrap();
        let p = path.to_string_lossy().to_string();
        let (toks, err) = lex(syntax, &p, m);
        let req = json!({"cmd":"lex","syntax":syntax,"file":p});
        if err.as_str().is_some_and(|e| e.starts_with("Diverges")) {
            assert!(common::oracle_with_timeout(&req, 3).is_none(), "case {case}: Rust says OCaml hangs, but it answered");
            diverged += 1;
            continue;
        }
        let exp = o.call(&req).unwrap_or_else(|e| panic!("case {case}: {e}"));
        assert_eq!(json!(toks), exp["tokens"], "case {case} ({f}): tokens; file kept at {p}");
        assert_eq!(err, exp["lex_error"], "case {case} ({f}): error; file kept at {p}");
        errors += usize::from(!err.is_null());
        std::fs::remove_file(&path).unwrap();
    }
    eprintln!("syntax {syntax}: {cases} fuzz cases identical ({errors} lexer errors, {diverged} confirmed OCaml hangs)");
}
