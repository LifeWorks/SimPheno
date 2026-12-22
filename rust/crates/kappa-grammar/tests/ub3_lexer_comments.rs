//! Regression tests of the lexer fixes UB-3, UB-4, UB-5, UB-6
//! (docs/rust-rewrite/UPSTREAM_BUGS.md): inline comments that made the
//! OCaml syntax-4 lexer loop forever, unterminated comments (silently
//! accepted in syntax 4, an uncaught `Failure` in syntax 3) and integer
//! literals out of range (an uncaught `Failure` in syntax 4). The OCaml side
//! of the fix is dev/oracle/known_diffs/UB-3.patch.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_grammar::lexbuf::{LexBuf, LexError};
use kappa_grammar::{lexer3, lexer4, tokens3, tokens4};

/// Lex a syntax-4 source to the end: the comment texts, or the error.
fn lex4(src: &str) -> Result<Vec<String>, LexError> {
    let mut lb = LexBuf::new("t.ka", src.as_bytes().to_vec());
    let mut comments = Vec::new();
    loop {
        match lexer4::token(&mut lb)? {
            tokens4::Token::Eof => return Ok(comments),
            tokens4::Token::Comment(c) => comments.push(c),
            _ => {}
        }
    }
}

fn lex3(src: &str) -> Result<usize, LexError> {
    let mut lb = LexBuf::new("t.ka", src.as_bytes().to_vec());
    let mut n = 0;
    loop {
        if lexer3::token(&mut lb)? == tokens3::Token::Eof {
            return Ok(n);
        }
        n += 1;
    }
}

/// `(message, (line, chr) from, (line, chr) to)` of a syntax error.
fn syntax_error(e: LexError) -> (String, (i64, i64), (i64, i64)) {
    match e {
        LexError::Syntax(m, l) => {
            (String::from_utf8(m).unwrap(), (l.from().line, l.from().chr), (l.to().line, l.to().chr))
        }
        other => panic!("expected a syntax error, got {other:?}"),
    }
}

#[test]
fn ub3_comments_that_made_ocaml_loop_terminate() {
    // the entry's repro and the cases derived from the rules
    assert_eq!(lex4("/* \"\" */\n").unwrap(), vec![" \"\" ".to_string()]);
    assert_eq!(lex4("/* *\"\" /\"\" */").unwrap(), vec![" *\"\" /\"\" ".to_string()]);
    assert_eq!(lex4("/* a \"b\" c */").unwrap(), vec![" a \"b\" c ".to_string()]);
    // a quote before a newline: the unterminated-string error (no hang)
    let (m, _, _) = syntax_error(lex4("/* \"\n */").unwrap_err());
    assert_eq!(m, "Unterminated string in comment: \"\n");
    let (m, _, _) = syntax_error(lex4("/* \"").unwrap_err());
    assert_eq!(m, "Unterminated string in comment: \"");
    // an unclosed comment ending in `*` or `/`: the UB-6 error (no hang)
    for src in ["/* x *", "/* x /"] {
        assert_eq!(syntax_error(lex4(src).unwrap_err()).0, "Unterminated comment", "{src:?}");
    }
    // terminated comments are unchanged (nested ones included)
    assert_eq!(lex4("/* a /* b */ c */").unwrap(), vec![" a /* b */ c ".to_string()]);
    assert_eq!(lex4("/* a *b /c\n// d\n*/").unwrap(), vec![" a *b /c\n// d".to_string()]);
}

#[test]
fn ub6_unterminated_comment_is_a_located_error_in_syntax_4() {
    let src = "%init: 10 A()\n/* never closed\n%obs: 'a' |A()|\n";
    let (m, from, to) = syntax_error(lex4(src).unwrap_err());
    assert_eq!(m, "Unterminated comment");
    assert_eq!(from, (2, 0));
    assert_eq!(to, (4, 0));
    // nested: located at the innermost unclosed `/*`
    let (m, from, _) = syntax_error(lex4("/* a\n  /* b */ /* c").unwrap_err());
    assert_eq!(m, "Unterminated comment");
    assert_eq!(from, (2, 10));
}

#[test]
fn ub5_unterminated_comment_is_a_located_error_in_syntax_3() {
    let (m, from, to) = syntax_error(lex3("%init: 10 A()\n/* never closed").unwrap_err());
    assert_eq!(m, "Unterminated comment");
    assert_eq!(from, (2, 0));
    assert_eq!(to, (2, 15));
    // a string left open inside the comment reaches the end of input too
    assert_eq!(syntax_error(lex3("/* \"open").unwrap_err()).0, "Unterminated comment");
    // nested
    let (_, from, _) = syntax_error(lex3("/* /* x */").unwrap_err());
    assert_eq!(from, (1, 0));
    assert!(lex3("/* a /* b */ */\n").is_ok());
}

#[test]
fn ub4_out_of_range_integer_is_a_located_error_in_syntax_4() {
    let (m, from, to) = syntax_error(lex4("%var: 'x' 99999999999999999999").unwrap_err());
    assert_eq!(m, "99999999999999999999 is an incorrect integer");
    assert_eq!(from, (1, 10));
    assert_eq!(to, (1, 30));
    // max_int still lexes
    assert!(lex4("4611686018427387903").is_ok());
}
