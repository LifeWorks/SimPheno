//! Port of `core/grammar/kappaLexer.mll` (syntax 3 lexer).
//!
//! Same ocamllex conventions as `lexer4` (longest match, earliest rule on
//! ties, `eof` as a pseudo-character). Actions that call `token lexbuf`
//! recursively restart the lexeme, so the returned token's start position is
//! that of the last lexeme, as in OCaml.

use crate::lexbuf::{eol, integer, is_blank, is_digit, span, LexBuf, LexError};
use crate::tokens3::Token;
use kappa_ds::loc::{Loc, Pos};
use ocaml_compat::parse::{float_of_string, int_of_string};

fn is_id_tail(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+')
}

/// `id = '_'* ['a'-'z' 'A'-'Z'] ['a'-'z' 'A'-'Z' '0'-'9' '_' '-' '+']*`
pub fn id(s: &[u8]) -> Option<usize> {
    let u = span(s, |c| c == b'_');
    if s.get(u).is_some_and(u8::is_ascii_alphabetic) {
        Some(u + 1 + span(&s[u + 1..], is_id_tail))
    } else {
        None
    }
}

/// `real = (((digits ('.' digits*)?) | ('.' digits+)) ['e' 'E'] ['+' '-']? digits)
///        | ((digits '.' digits*) | (digits* '.' digits+))`
pub fn real(s: &[u8]) -> Option<usize> {
    let d = span(s, is_digit);
    let mut mantissas: Vec<usize> = Vec::new(); // lengths of possible mantissas
    if d > 0 {
        mantissas.push(d);
        if s.get(d) == Some(&b'.') {
            mantissas.push(d + 1 + span(&s[d + 1..], is_digit));
        }
    }
    if s.get(d) == Some(&b'.') {
        let f = span(&s[d + 1..], is_digit);
        if f > 0 {
            mantissas.push(d + 1 + f);
        }
    }
    let mut best: Option<usize> = None;
    for &m in &mantissas {
        // exponent form: mantissa (digits ('.' digits*)? | '.' digits+) then exponent
        let mant_ok = (d > 0 && (m == d || s.get(d) == Some(&b'.'))) || (d == 0 && m > 1);
        if mant_ok && matches!(s.get(m), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(s.get(m + 1), Some(b'+' | b'-')));
            let e = span(&s[(m + 1 + sign).min(s.len())..], is_digit);
            if e > 0 {
                best = best.max(Some(m + 1 + sign + e));
            }
        }
        // plain decimal form needs a '.'
        if (m > d || (d == 0 && m > 0)) && s[..m].contains(&b'.') {
            best = best.max(Some(m));
        }
    }
    best
}

fn keyword_or_id(x: &str) -> Token {
    match x {
        "do" => Token::Do,
        "set" => Token::Set,
        "repeat" => Token::Repeat,
        "until" => Token::Until,
        "INF" | "inf" => Token::Infinity,
        "alarm" => Token::Alarm,
        _ => Token::Id(x.to_string()),
    }
}

fn st(b: &[u8]) -> String {
    ocaml_compat::ostr::of_bytes(b)
}

fn err(lb: &LexBuf, parts: &[&[u8]]) -> LexError {
    LexError::Syntax(parts.concat(), lb.lexeme_loc())
}

/// `'\\' blank* eol`
fn continuation(s: &[u8]) -> Option<usize> {
    if s.first() != Some(&b'\\') {
        return None;
    }
    let b = span(&s[1..], is_blank);
    eol(&s[1 + b..]).map(|e| 1 + b + e)
}

/// `'[' blank* (id as lab) blank* ']'` -> (len, id start, id len)
fn bracketed_id(s: &[u8]) -> Option<(usize, usize, usize)> {
    if s.first() != Some(&b'[') {
        return None;
    }
    let i0 = 1 + span(&s[1..], is_blank);
    let n = id(&s[i0..])?;
    let close = i0 + n + span(&s[i0 + n..], is_blank);
    (s.get(close) == Some(&b']')).then_some((close + 1, i0, n))
}

type Fixed = (&'static [u8], fn() -> Token);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum R {
    Continuation,
    Fixed(usize),
    Pert,
    Primitive,
    Type,
    Semicolon,
    Quote,
    Eol,
    Sharp,
    BlockComment,
    Integer,
    Real,
    Label,
    Id,
    Fixed2(usize),
    Directive,
    Lnk,
    InternalState,
    Wld,
    Semi,
    Blank,
    Eof,
    Any,
}

const FIXED: [Fixed; 6] = [
    (b"&&", || Token::And),
    (b"||", || Token::Or),
    (b"<->", || Token::KappaLrar),
    (b"->", || Token::KappaRar),
    (b"<-", || Token::Lar),
    (b"<>", || Token::Diff),
];

const FIXED2: [Fixed; 16] = [
    (b"@", || Token::At),
    (b",", || Token::Comma),
    (b"(", || Token::OpPar),
    (b")", || Token::ClPar),
    (b"{", || Token::OpCur),
    (b"}", || Token::ClCur),
    (b"|", || Token::Pipe),
    (b".", || Token::Dot),
    (b"+", || Token::Plus),
    (b"*", || Token::Mult),
    (b"-", || Token::Minus),
    (b"^", || Token::Pow),
    (b"/", || Token::Div),
    (b"<", || Token::Smaller),
    (b">", || Token::Greater),
    (b"=", || Token::Equal),
];

fn longest<T: Copy>(cands: Vec<(usize, T)>) -> Option<(usize, T)> {
    let mut best: Option<(usize, T)> = None;
    for c in cands {
        if best.is_none_or(|b| c.0 > b.0) {
            best = Some(c);
        }
    }
    best
}

/// One call of the OCaml `token` rule (recursive calls become a loop).
pub fn token(lb: &mut LexBuf) -> Result<Token, LexError> {
    loop {
        lb.begin();
        let s = lb.rest_owned();
        let mut c: Vec<(usize, R)> = Vec::new();
        let mut push = |len: Option<usize>, r: R| {
            if let Some(l) = len {
                c.push((l, r));
            }
        };
        push(continuation(&s), R::Continuation);
        for (i, (lit, _)) in FIXED.iter().enumerate() {
            push(((lit.is_empty() || s.first() == lit.first()) && s.starts_with(lit)).then_some(lit.len()), R::Fixed(i));
        }
        if s.first() == Some(&b'$') {
            push(id(&s[1..]).map(|n| n + 1), R::Pert);
        }
        push(bracketed_id(&s).map(|t| t.0), R::Primitive);
        push((s.first() == Some(&b':')).then_some(1), R::Type);
        push((s.first() == Some(&b';')).then_some(1), R::Semicolon);
        push((s.first() == Some(&b'"')).then_some(1), R::Quote);
        push(eol(&s), R::Eol);
        push((s.first() == Some(&b'#')).then_some(1), R::Sharp);
        push(s.starts_with(b"/*").then_some(2), R::BlockComment);
        push(integer(&s), R::Integer);
        push(real(&s), R::Real);
        if s.first() == Some(&b'\'') {
            let n = span(&s[1..], |c| c != b'\n' && c != b'\'');
            push((n > 0 && s.get(1 + n) == Some(&b'\'')).then_some(n + 2), R::Label);
        }
        push(id(&s), R::Id);
        for (i, (lit, _)) in FIXED2.iter().enumerate() {
            push(((lit.is_empty() || s.first() == lit.first()) && s.starts_with(lit)).then_some(lit.len()), R::Fixed2(i));
        }
        if s.first() == Some(&b'%') {
            if let Some(n) = id(&s[1..]) {
                push((s.get(1 + n) == Some(&b':')).then_some(n + 2), R::Directive);
            }
        }
        push((s.first() == Some(&b'!')).then_some(1), R::Lnk);
        if s.first() == Some(&b'~') {
            let n = span(&s[1..], |c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+'));
            push((n > 0).then_some(n + 1), R::InternalState);
        }
        push((s.first() == Some(&b'?')).then_some(1), R::Wld);
        push((s.first() == Some(&b'_')).then_some(1), R::Semi);
        push(s.first().is_some_and(|&c| is_blank(c)).then_some(1), R::Blank);
        push(s.is_empty().then_some(0), R::Eof);
        push((!s.is_empty()).then_some(1), R::Any);

        let Some((len, rule)) = longest(c) else {
            return Err(LexError::Failure("lexing: empty token".into()));
        };
        let lex = s[..len].to_vec();
        lb.advance(len);
        return Ok(match rule {
            R::Continuation => {
                lb.new_line();
                continue;
            }
            R::Fixed(i) => (FIXED[i].1)(),
            R::Pert => match lex.as_slice() {
                b"$DEL" => Token::Delete,
                b"$ADD" => Token::Intro,
                b"$APPLY" => Token::Apply,
                b"$SNAPSHOT" => Token::Snapshot,
                b"$STOP" => Token::Stop,
                b"$FLUX" => Token::Flux,
                b"$TRACK" => Token::Track,
                b"$UPDATE" => Token::Assign,
                b"$PRINT" | b"$PRINTF" => Token::Printf,
                b"$PLOTENTRY" => Token::Plotentry,
                b"$RUN" => Token::Run,
                b"$SPECIES_OF" => Token::SpeciesOf,
                other => return Err(err(lb, &[b"Perturbation effect \"", other, b"\" is not defined"])),
            },
            R::Primitive => {
                let (_, i0, n) = bracketed_id(&lex).ok_or_else(|| LexError::Failure("lexer3: primitive".into()))?;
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
                    b"mod" => Token::Modulo,
                    b"sqrt" => Token::Sqrt,
                    b"true" => Token::True,
                    b"false" => Token::False,
                    b"pi" => Token::Float(PI_KAPPA),
                    b"max" => Token::Max,
                    b"min" => Token::Min,
                    b"Emax" => Token::Emax,
                    b"Tmax" => Token::Tmax,
                    b"not" => Token::Not,
                    other => return Err(err(lb, &[b"Symbol \"", other, b"\" is not defined"])),
                }
            }
            R::Type => Token::Type,
            R::Semicolon => Token::Semicolon,
            R::Quote => Token::String(read_label(lb, b'"')?),
            R::Eol => {
                lb.new_line();
                Token::Newline
            }
            R::Sharp => match comment(lb)? {
                Some(t) => t,
                None => continue,
            },
            R::BlockComment => {
                let start = lb.start_p.clone();
                inline_comment(lb, start)?;
                continue;
            }
            R::Integer => match int_of_string(&st(&lex)) {
                Ok(i) => Token::Int(i),
                Err(_) => return Err(err(lb, &[&lex, b" is a incorrect integer"])),
            },
            R::Real => Token::Float(float_of_string(&st(&lex)).map_err(|e| LexError::Failure(e.0.into()))?),
            R::Label => Token::Label(st(&lex[1..len - 1])),
            R::Id => keyword_or_id(&st(&lex)),
            R::Fixed2(i) => (FIXED2[i].1)(),
            R::Directive => match &lex[1..len - 1] {
                b"agent" => Token::Signature,
                b"init" => Token::Init,
                b"var" => Token::Let,
                b"plot" => Token::Plot,
                b"mod" => Token::Pert,
                b"obs" => Token::Obs,
                b"def" => Token::Config,
                b"token" => Token::Token,
                other => return Err(err(lb, &[b"Instruction \"", other, b"\" not recognized"])),
            },
            R::Lnk => Token::KappaLnk,
            R::InternalState => Token::KappaMrk(st(&lex[1..])),
            R::Wld => Token::KappaWld,
            R::Semi => Token::KappaSemi,
            R::Blank => continue,
            R::Eof => Token::Eof,
            R::Any => return Err(err(lb, &[b"invalid use of character ", &lex])),
        });
    }
}

/// `read_label acc [stop]`: chars up to `stop` (excluded), `\`-newline
/// continuations skipped; ends silently at eof.
fn read_label(lb: &mut LexBuf, stop: u8) -> Result<String, LexError> {
    let mut acc = Vec::new();
    loop {
        lb.begin();
        let s = lb.rest_owned();
        if s.is_empty() {
            return Ok(st(&acc));
        }
        if let Some(n) = continuation(&s) {
            lb.advance(n);
            lb.new_line();
            continue;
        }
        lb.advance(1);
        if s[0] == stop {
            return Ok(st(&acc));
        }
        acc.push(s[0]);
    }
}

/// The `comment` rule (after `#`): `Some(token)` to return, `None` when
/// the action is `token lexbuf` (a `\`-newline continuation).
fn comment(lb: &mut LexBuf) -> Result<Option<Token>, LexError> {
    loop {
        lb.begin();
        let s = lb.rest_owned();
        let mut c: Vec<(usize, u8)> = Vec::new();
        if let Some(n) = eol(&s) {
            c.push((n, 0));
        }
        if let Some(n) = continuation(&s) {
            c.push((n, 1));
        }
        if s.is_empty() {
            c.push((0, 2));
        } else {
            c.push((1, 3));
        }
        let Some((len, r)) = longest(c) else {
            return Err(LexError::Failure("lexing: empty token".into()));
        };
        lb.advance(len);
        match r {
            0 => {
                lb.new_line();
                return Ok(Some(Token::Newline));
            }
            1 => {
                lb.new_line();
                return Ok(None);
            }
            2 => return Ok(Some(Token::Eof)),
            _ => {}
        }
    }
}

/// The `inline_comment start` rule (after the `/*` starting at `start`),
/// nested comments included. UB-5 (fixed): end of input raises
/// "Unterminated comment" located from `start` (OCaml had no `eof` case and
/// failed with "lexing: empty token").
fn inline_comment(lb: &mut LexBuf, start: Pos) -> Result<(), LexError> {
    loop {
        lb.begin();
        let s = lb.rest_owned();
        if s.is_empty() {
            return Err(LexError::Syntax(b"Unterminated comment".to_vec(), Loc::of_pos(&start, &lb.curr_p)));
        }
        let mut c: Vec<(usize, u8)> = Vec::new();
        if let Some(n) = eol(&s) {
            c.push((n, 0));
        }
        if s.starts_with(b"*/") {
            c.push((2, 1));
        }
        if s[0] == b'"' {
            c.push((1, 2));
        }
        if s.starts_with(b"/*") {
            c.push((2, 3));
        }
        c.push((1, 4));
        let Some((len, r)) = longest(c) else {
            return Err(LexError::Failure("lexing: empty token".into()));
        };
        lb.advance(len);
        match r {
            0 => lb.new_line(),
            1 => return Ok(()),
            2 => {
                read_label(lb, b'"')?;
            }
            3 => inline_comment(lb, lb.start_p.clone())?,
            _ => {}
        }
    }
}

/// `[pi]` is the literal `3.14159265` in the OCaml lexer (not `Float.pi`).
#[allow(clippy::approx_constant)]
const PI_KAPPA: f64 = 3.14159265;
