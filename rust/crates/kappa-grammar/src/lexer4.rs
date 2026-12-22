//! Port of `core/grammar/klexer4.mll` (syntax 4 lexer).
//!
//! ocamllex semantics: at each position every rule is tried, the longest
//! match wins, ties go to the earliest rule. Each rule below carries the
//! OCaml text it ports.

use crate::lexbuf::{eol, integer, is_blank, real, span, LexBuf, LexError};
use crate::tokens4::Token;
use kappa_ds::loc::{Loc, Pos};
use ocaml_compat::parse::{float_of_string, int_of_string};

fn is_id_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'~' | b'-' | b'+')
}

/// `id = ['_' '~'] [alnum '_' '~' '-' '+']+ | ['a'-'z' 'A'-'Z'] [alnum '_' '~' '-' '+']*`
pub fn id(s: &[u8]) -> Option<usize> {
    match s.first() {
        Some(b'_' | b'~') => {
            let n = span(&s[1..], is_id_char);
            (n > 0).then_some(1 + n)
        }
        Some(c) if c.is_ascii_alphabetic() => Some(1 + span(&s[1..], is_id_char)),
        _ => None,
    }
}

fn keyword_or_id(x: &str) -> Token {
    match x {
        "do" => Token::Do,
        "repeat" => Token::Repeat,
        "INF" | "inf" => Token::Infinity,
        "alarm" => Token::Alarm,
        _ => Token::Id(x.to_string()),
    }
}

fn s(b: &[u8]) -> String {
    ocaml_compat::ostr::of_bytes(b)
}

fn syntax_error(lb: &LexBuf, msg: &[u8]) -> LexError {
    LexError::Syntax(msg.to_vec(), lb.lexeme_loc())
}

/// Candidate rules of `token`, in OCaml rule order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum R {
    LineComment,
    BlockComment,
    Eol,
    Blank,
    Fixed(usize), // index in FIXED
    Integer,
    Real,
    Label,
    Str,
    UnterminatedLabel,
    UnterminatedStr,
    Id,
    Directive,
    Then,
    Else,
    Primitive,
    Intervention,
    SharpOpBra,
    Eof,
    Any,
}

/// The single-literal rules, in rule order (`'#'` is before `"#["`).
type Fixed = (&'static [u8], fn() -> Token);

const FIXED: [Fixed; 30] = [
    (b"#", || Token::Sharp),
    (b"&&", || Token::And),
    (b"||", || Token::Or),
    (b"<->", || Token::Lrar),
    (b"<-", || Token::Lar),
    (b"->", || Token::Rar),
    (b"<>", || Token::Diff),
    (b":", || Token::Colon),
    (b";", || Token::Semicolon),
    (b"@", || Token::At),
    (b",", || Token::Comma),
    (b"\\", || Token::Backslash),
    (b"(", || Token::OpPar),
    (b")", || Token::ClPar),
    (b"[", || Token::OpBra),
    (b"]", || Token::ClBra),
    (b"{", || Token::OpCur),
    (b"}", || Token::ClCur),
    (b"|", || Token::Pipe),
    (b".", || Token::Dot),
    (b"_", || Token::Underscore),
    (b"+", || Token::Plus),
    (b"*", || Token::Mult),
    (b"-", || Token::Minus),
    (b"^", || Token::Pow),
    (b"/", || Token::Div),
    (b"<", || Token::Smaller),
    (b">", || Token::Greater),
    (b"=", || Token::Equal),
    (b"", || Token::Eof), // placeholder, never matched (empty literal)
];

/// `'[' blank* X blank* ']'` where X is matched by `inner`; returns
/// (total length, inner start, inner length).
fn bracketed(s: &[u8], inner: impl Fn(&[u8]) -> Option<usize>) -> Option<(usize, usize, usize)> {
    if s.first() != Some(&b'[') {
        return None;
    }
    let b1 = span(&s[1..], is_blank);
    let i0 = 1 + b1;
    let n = inner(&s[i0..])?;
    let b2 = span(&s[i0 + n..], is_blank);
    let close = i0 + n + b2;
    (s.get(close) == Some(&b']')).then_some((close + 1, i0, n))
}

fn quoted(s: &[u8], q: u8, min: usize) -> (Option<usize>, Option<usize>) {
    // returns (terminated length, unterminated length) for
    // q ([^'\n' q]{min,} as x) q   and   q ([^'\n' q]+ as s) (eof | '\n')
    if s.first() != Some(&q) {
        return (None, None);
    }
    let n = span(&s[1..], |c| c != b'\n' && c != q);
    let term = (n >= min && s.get(1 + n) == Some(&q)).then_some(2 + n);
    let unterm = if n >= 1 {
        match s.get(1 + n) {
            None => Some(1 + n),
            Some(b'\n') => Some(2 + n),
            _ => None,
        }
    } else {
        None
    };
    (term, unterm)
}

/// The indices of the non-empty `FIXED` literals by first byte
fn fixed_by_first_byte() -> &'static [Vec<usize>] {
    static T: std::sync::OnceLock<Vec<Vec<usize>>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = vec![Vec::new(); 256];
        for (i, (lit, _)) in FIXED.iter().enumerate() {
            if let Some(&c) = lit.first() {
                t[c as usize].push(i);
            }
        }
        t
    })
}

/// One call of the OCaml `token` rule.
pub fn token(lb: &mut LexBuf) -> Result<Token, LexError> {
    lb.begin();
    let s = lb.rest_owned();
    let mut cands: Vec<(usize, R)> = Vec::new();
    let mut push = |len: Option<usize>, r: R| {
        if let Some(l) = len {
            cands.push((l, r));
        }
    };
    // '/' '/' ([^'\r''\n']* as s) (eol | eof)
    if s.starts_with(b"//") {
        let n = span(&s[2..], |c| c != b'\r' && c != b'\n');
        let end = 2 + n;
        push(if end == s.len() { Some(end) } else { eol(&s[end..]).map(|e| end + e) }, R::LineComment);
    }
    push(s.starts_with(b"/*").then_some(2), R::BlockComment);
    push(eol(&s), R::Eol);
    let b = span(&s, is_blank);
    push((b > 0).then_some(b), R::Blank);
    // the literals that can match: those starting with the first byte (in
    // FIXED order, so the candidates are pushed in the same order)
    if let Some(&c) = s.first() {
        for &i in &fixed_by_first_byte()[c as usize] {
            let lit = FIXED[i].0;
            if s.starts_with(lit) {
                push(Some(lit.len()), R::Fixed(i));
            }
        }
    }
    push(integer(&s), R::Integer);
    push(real(&s), R::Real);
    let (lt, lu) = quoted(&s, b'\'', 1);
    let (st, su) = quoted(&s, b'"', 0);
    push(lt, R::Label);
    push(st, R::Str);
    push(lu, R::UnterminatedLabel);
    push(su, R::UnterminatedStr);
    push(id(&s), R::Id);
    // '%' (id as lab) ':'
    if s.first() == Some(&b'%') {
        if let Some(n) = id(&s[1..]) {
            push((s.get(1 + n) == Some(&b':')).then_some(2 + n), R::Directive);
        }
    }
    push(bracketed(&s, |x| (x.first() == Some(&b'?')).then_some(1)).map(|t| t.0), R::Then);
    push(bracketed(&s, |x| (x.first() == Some(&b':')).then_some(1)).map(|t| t.0), R::Else);
    push(bracketed(&s, id).map(|t| t.0), R::Primitive);
    if s.first() == Some(&b'$') {
        push(id(&s[1..]).map(|n| 1 + n), R::Intervention);
    }
    push(s.starts_with(b"#[").then_some(2), R::SharpOpBra);
    push(s.is_empty().then_some(0), R::Eof);
    push((!s.is_empty()).then_some(1), R::Any);

    // longest match, earliest rule on ties (cands are in rule order)
    let mut best: Option<(usize, R)> = None;
    for c in cands {
        if best.is_none_or(|b| c.0 > b.0) {
            best = Some(c);
        }
    }
    let Some((len, rule)) = best else {
        return Err(LexError::Failure("lexing: empty token".into()));
    };
    let lex = &s[..len];
    lb.advance(len);
    Ok(match rule {
        R::LineComment => {
            let n = span(&lex[2..], |c| c != b'\r' && c != b'\n');
            lb.new_line();
            Token::Comment(self::s(&lex[2..2 + n]))
        }
        R::BlockComment => {
            let start = lb.start_p.clone();
            Token::Comment(self::s(&inline_comment(lb, start, Vec::new())?))
        }
        R::Eol => {
            lb.new_line();
            Token::Newline
        }
        R::Blank => Token::Space(self::s(lex)),
        R::Fixed(i) => (FIXED[i].1)(),
        R::Integer => {
            let t = self::s(lex);
            // UB-4 (fixed): a located syntax error, not an uncaught Failure
            Token::Int(int_of_string(&t).map_err(|_| syntax_error(lb, format!("{t} is an incorrect integer").as_bytes()))?)
        }
        R::Real => {
            let t = self::s(lex);
            Token::Float(float_of_string(&t).map_err(|e| LexError::Failure(e.0.into()))?)
        }
        R::Label => Token::Label(self::s(&lex[1..len - 1])),
        R::Str => Token::String(self::s(&lex[1..len - 1])),
        R::UnterminatedLabel | R::UnterminatedStr => {
            let body_end = if lex.last() == Some(&b'\n') { len - 1 } else { len };
            let what: &[u8] = if rule == R::UnterminatedLabel { b"Unterminated label: " } else { b"Unterminated string: " };
            return Err(syntax_error(lb, &[what, &lex[1..body_end]].concat()));
        }
        R::Id => keyword_or_id(&self::s(lex)),
        R::Directive => match &lex[1..len - 1] {
            b"agent" => Token::Signature,
            b"init" => Token::Init,
            b"var" => Token::Let,
            b"plot" => Token::Plot,
            b"mod" => Token::Pert,
            b"obs" => Token::Obs,
            b"def" => Token::Config,
            b"token" => Token::Token,
            b"guard_param" => Token::GuardParam,
            b"working_set" => Token::WorkingSet,
            b"conflict" => Token::Conflict,
            b"sequential_bond" => Token::SequentialBond,
            other => return Err(syntax_error(lb, &[b"Unknown directive: ".as_slice(), other].concat())),
        },
        R::Then => Token::Then,
        R::Else => Token::Else,
        R::Primitive => {
            let (_, i0, n) = bracketed(lex, id).ok_or_else(|| LexError::Failure("lexer4: primitive".into()))?;
            match &lex[i0..i0 + n] {
                b"E" => Token::Event,
                b"E-" => Token::NullEvent,
                b"T" => Token::Time,
                b"Tsim" => Token::Cputime,
                b"log" => Token::Log,
                b"sin" => Token::Sinus,
                b"cos" => Token::Cosinus,
                b"tan" => Token::Tan,
                b"exp" => Token::Exponent,
                b"int" => Token::Abs,
                b"mod" => Token::Mod,
                b"sqrt" => Token::Sqrt,
                b"true" => Token::True,
                b"false" => Token::False,
                b"pi" => Token::Float(PI_KAPPA),
                b"max" => Token::Max,
                b"min" => Token::Min,
                b"Emax" => Token::Emax,
                b"Tmax" => Token::Tmax,
                b"not" => Token::Not,
                other => return Err(syntax_error(lb, &[b"Unknown primitive: ".as_slice(), other].concat())),
            }
        }
        R::Intervention => match &lex[1..] {
            b"APPLY" => Token::Apply,
            b"DEL" => Token::Delete,
            b"ADD" => Token::Intro,
            b"SNAPSHOT" => Token::Snapshot,
            b"STOP" => Token::Stop,
            b"DIN" => Token::Flux,
            b"TRACK" => Token::Track,
            b"UPDATE" => Token::Assign,
            b"PRINT" | b"PRINTF" => Token::Printf,
            b"PLOTENTRY" => Token::Plotentry,
            b"RUN" => Token::Run,
            b"SPECIES_OF" => Token::SpeciesOf,
            other => return Err(syntax_error(lb, &[b"Unknown intervention: ".as_slice(), other].concat())),
        },
        R::SharpOpBra => Token::SharpOpBra,
        R::Eof => Token::Eof,
        R::Any => return Err(syntax_error(lb, &[b"Unknown character: ".as_slice(), lex].concat())),
    })
}

/// Candidate rules of `inline_comment`, in OCaml rule order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum C {
    Plain,
    LineComment,
    Eol,
    StarOther,
    SlashOther,
    End,
    Eof,
    StarNewline,
    QuotedStr,
    UnterminatedStr,
    Nested,
    SlashNewline,
    Any,
}

/// The OCaml `inline_comment start acc` rule (after the `/*` starting at
/// `start`): returns the comment text, without the final `*/`.
/// UB-3 (fixed): the first rule needs one char (OCaml looped on its empty
/// match), the string rules accept `""`, and a final catch-all takes any
/// other char. UB-6 (fixed): end of input raises "Unterminated comment"
/// located from `start` (OCaml silently ended the comment there).
fn inline_comment(lb: &mut LexBuf, start: Pos, mut acc: Vec<u8>) -> Result<Vec<u8>, LexError> {
    loop {
        lb.begin();
        let s = lb.rest_owned();
        let mut cands: Vec<(usize, C)> = Vec::new();
        let mut push = |len: Option<usize>, r: C| {
            if let Some(l) = len {
                cands.push((l, r));
            }
        };
        // ([^'\n' '*' '\"' '/'] +) as x
        let n = span(&s, |c| !matches!(c, b'\n' | b'*' | b'"' | b'/'));
        push((n > 0).then_some(n), C::Plain);
        // ('/' '/' [^'\r''\n']* as x) eol
        if s.starts_with(b"//") {
            let n = 2 + span(&s[2..], |c| c != b'\r' && c != b'\n');
            push(eol(&s[n..]).map(|e| n + e), C::LineComment);
        }
        push(eol(&s), C::Eol);
        // ('*' [^'/' '\n' '\"']) as x
        push((s.first() == Some(&b'*') && s.get(1).is_some_and(|c| !matches!(c, b'/' | b'\n' | b'"'))).then_some(2), C::StarOther);
        // ('/' [^'*' '\n' '\"']) as x
        push((s.first() == Some(&b'/') && s.get(1).is_some_and(|c| !matches!(c, b'*' | b'\n' | b'"'))).then_some(2), C::SlashOther);
        push(s.starts_with(b"*/").then_some(2), C::End);
        push(s.is_empty().then_some(0), C::Eof);
        push(s.starts_with(b"*\n").then_some(2), C::StarNewline);
        // (('*' | '/')? '\"' [^'\n' '\"']* '\"') as x  / unterminated variant
        let q = usize::from(matches!(s.first(), Some(b'*' | b'/')));
        if s.get(q) == Some(&b'"') {
            let n = span(&s[q + 1..], |c| c != b'\n' && c != b'"');
            let after = q + 1 + n;
            push((s.get(after) == Some(&b'"')).then_some(after + 1), C::QuotedStr);
            push(match s.get(after) {
                None => Some(after),
                Some(b'\n') => Some(after + 1),
                _ => None,
            }, C::UnterminatedStr);
        }
        push(s.starts_with(b"/*").then_some(2), C::Nested);
        push(s.starts_with(b"/\n").then_some(2), C::SlashNewline);
        // _ as c
        push((!s.is_empty()).then_some(1), C::Any);

        let mut best: Option<(usize, C)> = None;
        for c in cands {
            if best.is_none_or(|b| c.0 > b.0) {
                best = Some(c);
            }
        }
        let Some((len, rule)) = best else {
            return Err(LexError::Failure("lexing: empty token".into()));
        };
        let lex = s[..len].to_vec();
        lb.advance(len);
        match rule {
            C::Plain | C::StarOther | C::SlashOther | C::QuotedStr | C::Any => acc.extend_from_slice(&lex),
            C::LineComment => {
                let n = 2 + span(&lex[2..], |c| c != b'\r' && c != b'\n');
                lb.new_line();
                acc.extend_from_slice(&lex[..n]);
            }
            C::Eol => {
                lb.new_line();
                acc.extend_from_slice(&lex);
            }
            C::End => return Ok(acc),
            C::Eof => return Err(LexError::Syntax(b"Unterminated comment".to_vec(), Loc::of_pos(&start, &lb.curr_p))),
            C::StarNewline => {
                lb.new_line();
                acc.extend_from_slice(b"*\n");
            }
            C::UnterminatedStr => {
                return Err(syntax_error(lb, &[b"Unterminated string in comment: ".as_slice(), &lex].concat()));
            }
            C::Nested => {
                let inner = inline_comment(lb, lb.start_p.clone(), b"/*".to_vec())?;
                acc.extend_from_slice(&inner);
                acc.extend_from_slice(b"*/");
            }
            C::SlashNewline => {
                lb.new_line();
                acc.extend_from_slice(b"/\n");
            }
        }
    }
}

/// The OCaml `recovery` rule: `[^'\r''\n']* (eol | eof)`, then `new_line`.
pub fn recovery(lb: &mut LexBuf) -> Result<(), LexError> {
    lb.begin();
    let s = lb.rest();
    let n = span(s, |c| c != b'\r' && c != b'\n');
    let len = if n == s.len() { n } else { n + eol(&s[n..]).ok_or_else(|| LexError::Failure("lexing: empty token".into()))? };
    lb.advance(len);
    lb.new_line();
    Ok(())
}

/// `[pi]` is the literal `3.14159265` in the OCaml lexer (not `Float.pi`).
#[allow(clippy::approx_constant)]
const PI_KAPPA: f64 = 3.14159265;
