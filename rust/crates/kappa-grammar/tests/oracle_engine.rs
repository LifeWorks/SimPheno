//! Layer 2: the LALR engine port. With dummy semantic actions (error
//! productions raise, entry rules exit), the sequence of shifts, reductions,
//! token reads and error recoveries must equal OCaml's `Parsing.set_trace`
//! output on every corpus file, across the restart-after-error loop of
//! `Klexer4.model`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_grammar::engine::{yyparse, Act, Env, Grammar, ParseFailure, Tables, TraceEvent};
use kappa_grammar::lexbuf::{LexBuf, LexError};
use kappa_grammar::{lexer3, lexer4, tables3, tables4, tokens3, tokens4};
use oracle_client::skip_requested;
use serde_json::json;

static T4: Tables = Tables {
    lhs: &tables4::YYLHS,
    len: &tables4::YYLEN,
    defred: &tables4::YYDEFRED,
    dgoto: &tables4::YYDGOTO,
    sindex: &tables4::YYSINDEX,
    rindex: &tables4::YYRINDEX,
    gindex: &tables4::YYGINDEX,
    table: &tables4::YYTABLE,
    check: &tables4::YYCHECK,
    tablesize: tables4::YYTABLESIZE,
    transl_const: &tables4::YYTRANSL_CONST,
    transl_block: &tables4::YYTRANSL_BLOCK,
    rules: &tables4::RULES,
};

static T3: Tables = Tables {
    lhs: &tables3::YYLHS,
    len: &tables3::YYLEN,
    defred: &tables3::YYDEFRED,
    dgoto: &tables3::YYDGOTO,
    sindex: &tables3::YYSINDEX,
    rindex: &tables3::YYRINDEX,
    gindex: &tables3::YYGINDEX,
    table: &tables3::YYTABLE,
    check: &tables3::YYCHECK,
    tablesize: tables3::YYTABLESIZE,
    transl_const: &tables3::YYTRANSL_CONST,
    transl_block: &tables3::YYTRANSL_BLOCK,
    rules: &tables3::RULES,
};

struct Dummy3;

impl Grammar for Dummy3 {
    type Token = tokens3::Token;
    type Value = ();
    type Error = ();
    fn tables(&self) -> &'static Tables {
        &T3
    }
    fn token_repr(&self, t: &tokens3::Token) -> Result<usize, usize> {
        t.ocaml_repr()
    }
    fn token_name(&self, t: &tokens3::Token) -> &'static str {
        t.name()
    }
    fn token_value(&self, _t: tokens3::Token) {}
    fn lex(&mut self, lb: &mut LexBuf) -> Result<tokens3::Token, LexError> {
        lexer3::token(lb)
    }
    fn action(&mut self, rule: usize, _env: &mut Env<()>) -> Act<(), ()> {
        let (lhs, rhs) = tables3::RULES[rule];
        if lhs == "%entry%" {
            Act::Exit(())
        } else if rhs.contains(&"error") {
            Act::Raise(())
        } else {
            Act::Value(())
        }
    }
}

/// `KappaParser.start_rule` with dummy actions (no restart after errors).
fn start_rule_trace(file: &str, src: Vec<u8>) -> Vec<String> {
    let mut lb = LexBuf::new(file, src);
    let mut tr = Vec::new();
    let _ = yyparse(&mut Dummy3, 1, &mut lb, Some(&mut tr));
    tr.iter().map(TraceEvent::ocaml_line).collect()
}

struct Dummy4;

impl Grammar for Dummy4 {
    type Token = tokens4::Token;
    type Value = ();
    type Error = ();
    fn tables(&self) -> &'static Tables {
        &T4
    }
    fn token_repr(&self, t: &tokens4::Token) -> Result<usize, usize> {
        t.ocaml_repr()
    }
    fn token_name(&self, t: &tokens4::Token) -> &'static str {
        t.name()
    }
    fn token_value(&self, _t: tokens4::Token) {}
    fn lex(&mut self, lb: &mut LexBuf) -> Result<tokens4::Token, LexError> {
        lexer4::token(lb)
    }
    fn action(&mut self, rule: usize, _env: &mut Env<()>) -> Act<(), ()> {
        let (lhs, rhs) = tables4::RULES[rule];
        if lhs == "%entry%" {
            Act::Exit(())
        } else if rhs.contains(&"error") {
            Act::Raise(())
        } else {
            Act::Value(())
        }
    }
}

/// `Klexer4.model` with dummy actions; returns the trace lines.
fn model_trace(file: &str, src: Vec<u8>) -> Vec<String> {
    let mut lb = LexBuf::new(file, src);
    let mut tr = Vec::new();
    loop {
        match yyparse(&mut Dummy4, 1, &mut lb, Some(&mut tr)) {
            Ok(()) => break,
            Err(ParseFailure::Action(()) | ParseFailure::Lex(LexError::Syntax(..))) => {
                if lexer4::recovery(&mut lb).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    tr.iter().map(TraceEvent::ocaml_line).collect()
}

/// OCaml trace lines with token payloads stripped; payload continuation
/// lines (multi-line comments) are dropped.
fn normalize(stderr: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in stderr.lines() {
        if let Some(rest) = l.strip_prefix("State ") {
            if let Some((st, tok)) = rest.split_once(": read token ") {
                let name = tok.split('(').next().unwrap();
                out.push(format!("State {st}: read token {name}"));
            } else {
                out.push(l.to_string());
            }
        } else if l.starts_with("Recovering in state ") || l.starts_with("Discarding ") || l == "No more states to discard" {
            out.push(l.to_string());
        }
    }
    out
}

fn ocaml_trace(file: &str) -> Vec<String> {
    ocaml_trace_s(4, file)
}

fn ocaml_trace_s(syntax: u8, file: &str) -> Vec<String> {
    let req = json!({"cmd":"parse_trace","syntax":syntax,"file":file});
    let stderr = match oracle_client::golden::store() {
        None => ocaml_trace_live(&req),
        Some(st) => {
            let k = st.request_key("stderr/dev/kappa_oracle", &req, &[]);
            let v = st.call(&k, || serde_json::Value::String(st.norm(&ocaml_trace_live(&req))));
            st.denorm(v.as_str().unwrap())
        }
    };
    normalize(&stderr)
}

/// The OCaml oracle's stderr on one `parse_trace` request
fn ocaml_trace_live(req: &serde_json::Value) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(oracle_client::oracle_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{req}").unwrap();
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stderr).to_string()
}

#[test]
fn engine4_trace_matches_ocaml_on_corpus() {
    if skip_requested() {
        return;
    }
    let root = common::repo_root();
    std::env::set_current_dir(&root).unwrap();
    let mut steps = 0usize;
    let files = common::corpus();
    for f in &files {
        let exp = ocaml_trace(f);
        let got = model_trace(f, std::fs::read(f).unwrap());
        for (i, (a, b)) in got.iter().zip(exp.iter()).enumerate() {
            assert_eq!(a, b, "{f}: trace line {i}");
        }
        assert_eq!(got.len(), exp.len(), "{f}: trace length");
        steps += got.len();
    }
    eprintln!("{} files, {steps} engine steps identical", files.len());
}

#[test]
fn engine3_trace_matches_ocaml_on_corpus() {
    if skip_requested() {
        return;
    }
    let root = common::repo_root();
    std::env::set_current_dir(&root).unwrap();
    let mut steps = 0usize;
    let files = common::corpus();
    for f in &files {
        let exp = ocaml_trace_s(3, f);
        let got = start_rule_trace(f, std::fs::read(f).unwrap());
        for (i, (a, b)) in got.iter().zip(exp.iter()).enumerate() {
            assert_eq!(a, b, "{f}: trace line {i}");
        }
        assert_eq!(got.len(), exp.len(), "{f}: trace length");
        steps += got.len();
    }
    eprintln!("syntax 3: {} files, {steps} engine steps identical", files.len());
}
