//! Port of the parts of OCaml `Lexing` the Kappa lexers rely on: a byte
//! buffer with `lex_start_p` / `lex_curr_p` positions and `new_line`.

use kappa_ds::loc::{Loc, Pos};

#[derive(Debug, Clone)]
pub struct LexBuf {
    /// shared, so that [`LexBuf::rest_owned`] is O(1)
    pub src: std::rc::Rc<[u8]>,
    /// byte offset of the next unread char (= `lex_curr_p.pos_cnum`)
    pub off: usize,
    pub start_p: Pos,
    pub curr_p: Pos,
}

/// Errors a Kappa lexer can raise.
#[derive(Debug, Clone, PartialEq)]
pub enum LexError {
    /// `ExceptionDefn.Syntax_Error (msg, loc)`; `msg` is raw bytes (it can
    /// contain a single non-ASCII byte, e.g. "Unknown character: \xC3").
    Syntax(Vec<u8>, Loc),
    /// an uncaught OCaml `Failure` (e.g. `int_of_string` on an integer
    /// literal that does not fit in 63 bits, or ocamllex's
    /// "lexing: empty token"): KaSim dies with this exception.
    Failure(String),
    /// the OCaml lexer would loop forever here (an ocamllex rule matching the
    /// empty string, e.g. `/* "" */`); KaSim hangs. Reported instead.
    Diverges(Loc),
}

impl LexBuf {
    pub fn new(fname: &str, src: Vec<u8>) -> LexBuf {
        let p = Pos::start(fname);
        LexBuf { src: src.into(), off: 0, start_p: p.clone(), curr_p: p }
    }

    pub fn peek(&self, k: usize) -> Option<u8> {
        self.src.get(self.off + k).copied()
    }

    pub fn rest(&self) -> &[u8] {
        &self.src[self.off.min(self.src.len())..]
    }

    /// The unread input, detached from the buffer (no copy).
    pub fn rest_owned(&self) -> Rest {
        Rest { src: self.src.clone(), off: self.off.min(self.src.len()) }
    }

    /// Start a new lexeme at the current position.
    pub fn begin(&mut self) {
        self.start_p = self.curr_p.clone();
    }

    /// Consume `n` bytes of the current lexeme.
    pub fn advance(&mut self, n: usize) {
        self.off += n;
        self.curr_p.cnum += n as i64;
    }

    /// `Lexing.new_line`.
    pub fn new_line(&mut self) {
        self.curr_p.lnum += 1;
        self.curr_p.bol = self.curr_p.cnum;
    }

    /// `Loc.of_pos (lexeme_start_p) (lexeme_end_p)`.
    pub fn lexeme_loc(&self) -> Loc {
        Loc::of_pos(&self.start_p, &self.curr_p)
    }

    pub fn at_eof(&self) -> bool {
        self.off >= self.src.len()
    }
}

/// Length of the longest prefix of `s` whose bytes satisfy `p`.
pub fn span(s: &[u8], p: impl Fn(u8) -> bool) -> usize {
    s.iter().take_while(|&&c| p(c)).count()
}

pub fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

pub fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// `eol = '\r'? '\n'`: length of an eol at the start of `s`.
pub fn eol(s: &[u8]) -> Option<usize> {
    match s {
        [b'\n', ..] => Some(1),
        [b'\r', b'\n', ..] => Some(2),
        _ => None,
    }
}

/// `integer = ['0'-'9']+`
pub fn integer(s: &[u8]) -> Option<usize> {
    let n = span(s, is_digit);
    (n > 0).then_some(n)
}

/// `['e' 'E'] ['+' '-']? ['0'-'9']+`
fn exponent(s: &[u8]) -> Option<usize> {
    if !matches!(s.first(), Some(b'e' | b'E')) {
        return None;
    }
    let sign = usize::from(matches!(s.get(1), Some(b'+' | b'-')));
    let d = span(&s[1 + sign..], is_digit);
    (d > 0).then_some(1 + sign + d)
}

/// `real = (['0'-'9']+ ['e' 'E'] ['+' '-']? ['0'-'9']+)
///        | ((['0'-'9']+ '.' ['0'-'9']*) | ('.' ['0'-'9']+)) (exponent)?`
/// (longest of the alternatives)
pub fn real(s: &[u8]) -> Option<usize> {
    let mut best = None;
    let d = span(s, is_digit);
    if d > 0 {
        if let Some(e) = exponent(&s[d..]) {
            best = Some(d + e);
        }
        if s.get(d) == Some(&b'.') {
            let f = span(&s[d + 1..], is_digit);
            let base = d + 1 + f;
            let len = base + exponent(&s[base..]).unwrap_or(0);
            best = best.max(Some(len));
        }
    } else if s.first() == Some(&b'.') {
        let f = span(&s[1..], is_digit);
        if f > 0 {
            let base = 1 + f;
            best = Some(base + exponent(&s[base..]).unwrap_or(0));
        }
    }
    best
}

/// An owned view of the unread input (see [`LexBuf::rest_owned`]).
pub struct Rest {
    src: std::rc::Rc<[u8]>,
    off: usize,
}

impl std::ops::Deref for Rest {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.src[self.off..]
    }
}
