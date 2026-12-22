//! The part of `Yojson` 2.1.0 (`lib/read.mll`, the `Safe` and `Basic`
//! variants) and of `Atdgen_runtime.Oj_run` 2.15.0 that the agent's
//! request readers use, rule by rule, so that a request that cannot be
//! read fails with OCaml's exception and message (`Line 1, bytes 7-34:
//! Expected ',' or '}' but found '...'`).
//!
//! [`Lb`] is the `Lexing.lexbuf` of `Lexing.from_string` (absolute
//! position 0) with the `Yojson.lexer_state` (`lnum`, `bol`, `buf`). Each
//! rule takes the longest match of its regular expressions (the first rule
//! on a tie), as ocamllex does, and sets `start`/`curr` as the lexing
//! engine does: the error positions are computed from them.

use kappa_ds::json::Json;
use std::convert::Infallible;

/// The exceptions of the readers
#[derive(Debug)]
pub enum Exn {
    /// `Yojson.Json_error msg`
    Json(Vec<u8>),
    /// `Atdgen_runtime.Oj_run.Error msg`
    Atd(Vec<u8>),
    /// `Yojson.Basic.Util.Type_error (msg, _)`
    Type(String),
    /// another exception, as `Printexc.to_string` prints it
    Raw(String),
    /// `Yojson.End_of_input`
    EndOfInput,
    /// `Yojson.End_of_object`, `End_of_array`, `End_of_tuple`: caught by
    /// the readers
    EndOfObject,
    EndOfArray,
    EndOfTuple,
}

pub type R<T> = Result<T, Exn>;

impl Exn {
    /// `Printexc.to_string`
    pub fn to_ocaml(&self) -> String {
        let q = |b: &[u8]| crate::cli_init::ocaml_string(&ocaml_compat::ostr::of_bytes(b));
        match self {
            Exn::Json(m) => format!("Yojson.Json_error({})", q(m)),
            Exn::Atd(m) => format!("Atdgen_runtime.Oj_run.Error({})", q(m)),
            Exn::Type(m) => format!("Yojson.Basic.Util.Type_error({}, _)", crate::cli_init::ocaml_string(m)),
            Exn::Raw(m) => m.clone(),
            Exn::EndOfInput => "Yojson.End_of_input".into(),
            Exn::EndOfObject => "Yojson.End_of_object".into(),
            Exn::EndOfArray => "Yojson.End_of_array".into(),
            Exn::EndOfTuple => "Yojson.End_of_tuple".into(),
        }
    }
}

const MAX_INT: i128 = (1 << 62) - 1;
const MIN_INT: i128 = -(1 << 62);

fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

fn is_hex(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

fn hex(c: u8) -> u32 {
    (c as char).to_digit(16).unwrap_or(0)
}

/// `Lexing.lexbuf` + `Yojson.lexer_state`
pub struct Lb<'a> {
    s: &'a [u8],
    start: usize,
    curr: usize,
    lnum: i64,
    bol: i64,
    buf: Vec<u8>,
}

/// The alternatives of a rule: the lengths of their matches (0: none,
/// except for the `""` rules, handled by the callers)
fn longest(c: &[usize]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, &l) in c.iter().enumerate() {
        if l > 0 && best.is_none_or(|b| l > c[b]) {
            best = Some(i);
        }
    }
    best
}

impl<'a> Lb<'a> {
    pub fn new(s: &'a [u8]) -> Lb<'a> {
        Lb { s, start: 0, curr: 0, lnum: 1, bol: 0, buf: Vec::new() }
    }

    fn at(&self, k: usize) -> Option<u8> {
        self.s.get(self.curr + k).copied()
    }

    fn eof(&self) -> bool {
        self.curr >= self.s.len()
    }

    fn starts(&self, lit: &[u8]) -> usize {
        if self.s[self.curr..].starts_with(lit) {
            lit.len()
        } else {
            0
        }
    }

    /// a match of `n` bytes
    fn mat(&mut self, n: usize) {
        self.start = self.curr;
        self.curr += n;
    }

    fn lexeme(&self) -> &'a [u8] {
        &self.s[self.start..self.curr]
    }

    fn newline(&mut self) {
        self.lnum += 1;
        self.bol = self.curr as i64;
    }

    fn custom_error(&self, descr: &[u8]) -> Exn {
        let offs = -1i64;
        let pos1 = offs + self.start as i64 - self.bol - 1;
        let pos2 = pos1.max(offs + self.curr as i64 - self.bol);
        let bytes = if pos1 == pos2 { format!("byte {}", pos1 + 1) } else { format!("bytes {}-{}", pos1 + 1, pos2 + 1) };
        let mut m = format!("Line {}, {}:\n", self.lnum, bytes).into_bytes();
        m.extend_from_slice(descr);
        Exn::Json(m)
    }

    fn lexer_error(&self, descr: &str) -> Exn {
        let mut m = descr.as_bytes().to_vec();
        m.extend_from_slice(b" '");
        m.extend_from_slice(self.lexeme());
        m.push(b'\'');
        self.custom_error(&m)
    }

    /// `long_error`: the lexeme and up to 32 more bytes (`junk`)
    fn long_error(&mut self, descr: &str) -> Exn {
        let junk = self.lexeme();
        let n = (self.s.len() - self.curr).min(32);
        self.mat(n);
        let extra = self.lexeme();
        let mut m = descr.as_bytes().to_vec();
        m.extend_from_slice(b" '");
        m.extend_from_slice(junk);
        m.extend_from_slice(extra);
        m.push(b'\'');
        self.custom_error(&m)
    }

    /// The `_ { long_error descr }` and `eof { custom_error "Unexpected end
    /// of input" }` alternatives
    fn fail(&mut self, descr: &str) -> Exn {
        if self.eof() {
            self.mat(0);
            self.custom_error(b"Unexpected end of input")
        } else {
            self.mat(1);
            self.long_error(descr)
        }
    }

    /// One-character rule: `c { () } | _ | eof`
    fn char_rule(&mut self, c: u8, descr: &str) -> R<()> {
        if self.at(0) == Some(c) {
            self.mat(1);
            Ok(())
        } else {
            Err(self.fail(descr))
        }
    }

    // --- regular expressions: the length of the match at `curr + k` ---

    fn positive_int(&self, k: usize) -> usize {
        match self.at(k) {
            Some(b'0') => 1,
            Some(b'1'..=b'9') => {
                let mut n = 1;
                while self.at(k + n).is_some_and(is_digit) {
                    n += 1;
                }
                n
            }
            _ => 0,
        }
    }

    /// `'-' positive_int` (the `-` is at `curr`)
    fn neg_int(&self) -> usize {
        let p = self.positive_int(1);
        if p > 0 {
            p + 1
        } else {
            0
        }
    }

    fn digits(&self, k: usize) -> usize {
        let mut n = 0;
        while self.at(k + n).is_some_and(is_digit) {
            n += 1;
        }
        n
    }

    /// `(frac | exp | frac exp)` at `k`, `optional`: also the empty match
    fn frac_exp(&self, k: usize) -> Option<usize> {
        let frac = if self.at(k) == Some(b'.') {
            let d = self.digits(k + 1);
            if d > 0 {
                d + 1
            } else {
                0
            }
        } else {
            0
        };
        let exp = |k: usize| -> usize {
            if matches!(self.at(k), Some(b'e' | b'E')) {
                let sign = usize::from(matches!(self.at(k + 1), Some(b'+' | b'-')));
                let d = self.digits(k + 1 + sign);
                if d > 0 {
                    1 + sign + d
                } else {
                    0
                }
            } else {
                0
            }
        };
        let e2 = exp(k + frac);
        if frac + e2 > 0 {
            Some(frac + e2)
        } else {
            None
        }
    }

    /// `'-'? positive_int (frac | exp | frac exp)` (`number`: the suffix is
    /// optional)
    fn float_re(&self, number: bool) -> usize {
        let m = usize::from(self.at(0) == Some(b'-'));
        let p = self.positive_int(m);
        if p == 0 {
            return 0;
        }
        match self.frac_exp(m + p) {
            Some(f) => m + p + f,
            None if number => m + p,
            None => 0,
        }
    }

    fn ident(&self) -> usize {
        match self.at(0) {
            Some(c) if c.is_ascii_alphabetic() || c == b'_' => {
                let mut n = 1;
                while self.at(n).is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
                    n += 1;
                }
                n
            }
            _ => 0,
        }
    }

    fn space(&self) -> usize {
        let mut n = 0;
        while matches!(self.at(n), Some(b' ' | b'\t' | b'\r')) {
            n += 1;
        }
        n
    }

    /// `"//"[^'\n']*`
    fn line_comment(&self) -> usize {
        if self.starts(b"//") == 0 {
            return 0;
        }
        let mut n = 2;
        while self.at(n).is_some_and(|c| c != b'\n') {
            n += 1;
        }
        n
    }

    // --- rules ---

    fn finish_comment(&mut self) -> R<()> {
        loop {
            if self.starts(b"*/") > 0 {
                self.mat(2);
                return Ok(());
            }
            match self.at(0) {
                None => {
                    self.mat(0);
                    return Err(self.long_error("Unterminated comment"));
                }
                Some(b'\n') => {
                    self.mat(1);
                    self.newline();
                }
                Some(_) => self.mat(1),
            }
        }
    }

    pub fn read_space(&mut self) -> R<()> {
        loop {
            let lc = self.line_comment();
            if lc > 0 {
                let n = lc + usize::from(self.at(lc) == Some(b'\n'));
                self.mat(n);
                self.newline();
            } else if self.starts(b"/*") > 0 {
                self.mat(2);
                self.finish_comment()?;
            } else if self.at(0) == Some(b'\n') {
                self.mat(1);
                self.newline();
            } else {
                let sp = self.space();
                if sp > 0 {
                    self.mat(sp);
                } else {
                    self.mat(0);
                    return Ok(());
                }
            }
        }
    }

    /// `read_eof`
    fn read_eof(&mut self) -> bool {
        self.mat(0);
        self.eof()
    }

    fn add_utf8(&mut self, x: u32) {
        let b = &mut self.buf;
        if x >> 7 == 0 {
            b.push(x as u8);
        } else if x >> 11 == 0 {
            b.push(0b1100_0000 | ((x >> 6) & 0b1_1111) as u8);
            b.push(0b1000_0000 | (x & 0b11_1111) as u8);
        } else if x >> 16 == 0 {
            b.push(0b1110_0000 | ((x >> 12) & 0b1111) as u8);
            b.push(0b1000_0000 | ((x >> 6) & 0b11_1111) as u8);
            b.push(0b1000_0000 | (x & 0b11_1111) as u8);
        } else {
            b.push(0b1111_0000 | ((x >> 18) & 0b111) as u8);
            b.push(0b1000_0000 | ((x >> 12) & 0b11_1111) as u8);
            b.push(0b1000_0000 | ((x >> 6) & 0b11_1111) as u8);
            b.push(0b1000_0000 | (x & 0b11_1111) as u8);
        }
    }

    fn hex4(&self, k: usize) -> Option<u32> {
        let mut x = 0;
        for i in 0..4 {
            let c = self.at(k + i).filter(|c| is_hex(*c))?;
            x = (x << 4) | hex(c);
        }
        Some(x)
    }

    fn finish_escaped_char(&mut self) -> R<()> {
        match self.at(0) {
            None => {
                self.mat(0);
                Err(self.custom_error(b"Unexpected end of input"))
            }
            Some(c @ (b'"' | b'\\' | b'/')) => {
                self.mat(1);
                self.buf.push(c);
                Ok(())
            }
            Some(c @ (b'b' | b'f' | b'n' | b'r' | b't')) => {
                self.mat(1);
                self.buf.push(match c {
                    b'b' => 8,
                    b'f' => 12,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    _ => b'\t',
                });
                Ok(())
            }
            Some(b'u') if self.hex4(1).is_some() => {
                let x = self.hex4(1).unwrap_or(0);
                self.mat(5);
                if (0xD800..=0xDBFF).contains(&x) {
                    self.finish_surrogate_pair(x)
                } else {
                    self.add_utf8(x);
                    Ok(())
                }
            }
            Some(_) => {
                self.mat(1);
                Err(self.long_error("Invalid escape sequence"))
            }
        }
    }

    fn finish_surrogate_pair(&mut self, x: u32) -> R<()> {
        if self.starts(b"\\u") > 0 {
            if let Some(y) = self.hex4(2) {
                self.mat(6);
                if (0xDC00..=0xDFFF).contains(&y) {
                    self.add_utf8((((x - 0xD800) << 10) | (y - 0xDC00)) + 0x10000);
                    return Ok(());
                }
                return Err(self.long_error("Invalid low surrogate for code point beyond U+FFFF"));
            }
        }
        Err(self.fail("Missing escape sequence representing low surrogate for code point beyond U+FFFF"))
    }

    /// `finish_string` (the opening `"` was read; `buf` is cleared)
    fn finish_string(&mut self) -> R<Vec<u8>> {
        loop {
            match self.at(0) {
                None => {
                    self.mat(0);
                    return Err(self.custom_error(b"Unexpected end of input"));
                }
                Some(b'"') => {
                    self.mat(1);
                    return Ok(std::mem::take(&mut self.buf));
                }
                Some(b'\\') => {
                    self.mat(1);
                    self.finish_escaped_char()?;
                }
                Some(_) => {
                    let mut n = 0;
                    while self.at(n).is_some_and(|c| c != b'"' && c != b'\\') {
                        n += 1;
                    }
                    self.mat(n);
                    self.buf.extend_from_slice(&self.s[self.start..self.curr]);
                }
            }
        }
    }

    /// `finish_skip_stringlit`
    fn finish_skip_stringlit(&mut self) -> R<()> {
        let mut n = 0;
        loop {
            match self.at(n) {
                Some(b'"') => {
                    self.mat(n + 1);
                    return Ok(());
                }
                Some(b'\\') => match self.at(n + 1) {
                    Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => n += 2,
                    Some(b'u') if self.hex4(n + 2).is_some() => n += 6,
                    _ => break,
                },
                Some(_) => n += 1,
                None => break,
            }
        }
        Err(self.fail("Invalid string literal"))
    }

    pub fn read_lcurl(&mut self) -> R<()> {
        self.char_rule(b'{', "Expected '{' but found")
    }

    pub fn read_colon(&mut self) -> R<()> {
        self.char_rule(b':', "Expected ':' but found")
    }

    pub fn read_gt(&mut self) -> R<()> {
        self.char_rule(b'>', "Expected '>' but found")
    }

    pub fn read_comma(&mut self) -> R<()> {
        self.char_rule(b',', "Expected ',' but found")
    }

    /// The offset of the next byte to read (Phase 10: the raw text of a
    /// value read with [`Lb::skip_json`])
    pub fn pos(&self) -> usize {
        self.curr
    }

    /// The input bytes `a..b` (Phase 10)
    pub fn slice(&self, a: usize, b: usize) -> &'a [u8] {
        &self.s[a.min(self.s.len())..b.min(self.s.len())]
    }

    /// `read_lbr` (Phase 10: `JsonUtil.read_variant`)
    pub fn read_lbr(&mut self) -> R<()> {
        self.char_rule(b'[', "Expected '[' but found")
    }

    pub fn read_rbr(&mut self) -> R<()> {
        self.char_rule(b']', "Expected ']' but found")
    }

    /// `read_object_end`, `read_array_end`, `read_tuple_end`
    fn read_end(&mut self, c: u8, e: Exn) -> R<()> {
        if self.at(0) == Some(c) {
            self.mat(1);
            Err(e)
        } else {
            self.mat(0);
            Ok(())
        }
    }

    /// `read_object_sep` and the like: `',' | close -> End | _ | eof`
    fn read_sep(&mut self, close: u8, e: Exn, descr: &str) -> R<()> {
        match self.at(0) {
            Some(b',') => {
                self.mat(1);
                Ok(())
            }
            Some(c) if c == close => {
                self.mat(1);
                Err(e)
            }
            _ => Err(self.fail(descr)),
        }
    }

    pub fn read_object_sep(&mut self) -> R<()> {
        self.read_sep(b'}', Exn::EndOfObject, "Expected ',' or '}' but found")
    }

    fn read_array_sep(&mut self) -> R<()> {
        self.read_sep(b']', Exn::EndOfArray, "Expected ',' or ']' but found")
    }

    fn read_tuple_sep(&mut self) -> R<()> {
        self.read_sep(b')', Exn::EndOfTuple, "Expected ',' or ')' but found")
    }

    /// `read_ident` (also the keys of `Basic.read_json`)
    fn read_ident(&mut self) -> R<Vec<u8>> {
        if self.at(0) == Some(b'"') {
            self.mat(1);
            self.buf.clear();
            return self.finish_string();
        }
        let n = self.ident();
        if n > 0 {
            self.mat(n);
            return Ok(self.lexeme().to_vec());
        }
        Err(self.fail("Expected string or identifier but found"))
    }

    /// `map_ident` (the key as it is)
    pub fn map_ident(&mut self) -> R<Vec<u8>> {
        self.read_ident()
    }

    fn skip_ident(&mut self) -> R<()> {
        if self.at(0) == Some(b'"') {
            self.mat(1);
            return self.finish_skip_stringlit();
        }
        let n = self.ident();
        if n > 0 {
            self.mat(n);
            return Ok(());
        }
        Err(self.fail("Expected string or identifier but found"))
    }

    pub fn read_string(&mut self) -> R<Vec<u8>> {
        if self.at(0) == Some(b'"') {
            self.mat(1);
            self.buf.clear();
            return self.finish_string();
        }
        Err(self.fail("Expected '\"' but found"))
    }

    /// `extract_positive_int`/`extract_negative_int` of the lexeme
    fn extract_int(&self) -> Option<i64> {
        let l = self.lexeme();
        let (neg, d) = if l.first() == Some(&b'-') { (true, &l[1..]) } else { (false, l) };
        let mut n: i128 = 0;
        for &c in d {
            n = n * 10 + i128::from(c - b'0');
            if n > MAX_INT + 1 {
                return None;
            }
        }
        let n = if neg { -n } else { n };
        if (MIN_INT..=MAX_INT).contains(&n) {
            Some(n as i64)
        } else {
            None
        }
    }

    /// `Safe.read_int`
    pub fn read_int(&mut self) -> R<i64> {
        let pi = self.positive_int(0);
        let ni = if self.at(0) == Some(b'-') { self.neg_int() } else { 0 };
        if pi > 0 || ni > 0 {
            self.mat(pi.max(ni));
            return self.extract_int().ok_or_else(|| self.lexer_error("Int overflow"));
        }
        if self.at(0) == Some(b'"') {
            self.mat(1);
            self.buf.clear();
            let s = self.finish_string()?;
            return ocaml_int_of_string(&s).ok_or_else(|| {
                self.custom_error(b"Expected an integer but found a string that doesn't even represent an integer")
            });
        }
        Err(self.fail("Expected integer but found"))
    }

    /// `Safe.read_number`
    pub fn read_number(&mut self) -> R<f64> {
        let c = [self.starts(b"NaN"), self.starts(b"Infinity"), self.starts(b"-Infinity"), self.float_re(true)];
        match longest(&c) {
            Some(0) => {
                self.mat(3);
                return Ok(f64::NAN);
            }
            Some(1) => {
                self.mat(8);
                return Ok(f64::INFINITY);
            }
            Some(2) => {
                self.mat(9);
                return Ok(f64::NEG_INFINITY);
            }
            Some(_) => {
                self.mat(c[3]);
                let l = std::str::from_utf8(self.lexeme()).unwrap_or("");
                return Ok(l.parse().unwrap_or(f64::NAN));
            }
            None => {}
        }
        if self.at(0) == Some(b'"') {
            self.mat(1);
            self.buf.clear();
            let s = self.finish_string()?;
            return match ocaml_float_of_string(&s) {
                Some(f) => Ok(f),
                None => match &s[..] {
                    b"NaN" => Ok(f64::NAN),
                    b"Infinity" => Ok(f64::INFINITY),
                    b"-Infinity" => Ok(f64::NEG_INFINITY),
                    _ => Err(self.custom_error(b"Expected a number but found a string that doesn't even represent a number")),
                },
            };
        }
        Err(self.fail("Expected number but found"))
    }

    /// `Safe.read_bool`
    pub fn read_bool(&mut self) -> R<bool> {
        let c = [self.starts(b"true"), self.starts(b"false"), self.starts(b"\"true\""), self.starts(b"\"false\"")];
        match longest(&c) {
            Some(i) => {
                self.mat(c[i]);
                Ok(i % 2 == 0)
            }
            None => Err(self.fail("Expected 'true' or 'false' but found")),
        }
    }

    /// `read_null_if_possible`
    pub fn read_null_if_possible(&mut self) -> bool {
        if self.starts(b"null") > 0 {
            self.mat(4);
            true
        } else {
            self.mat(0);
            false
        }
    }

    pub fn start_any_variant(&mut self) -> R<u8> {
        match self.at(0) {
            Some(c @ (b'<' | b'"' | b'[')) => {
                self.mat(1);
                if c == b'"' {
                    self.buf.clear();
                }
                Ok(c)
            }
            _ => Err(self.fail("Expected '<', '\"' or '[' but found")),
        }
    }

    pub fn finish_string_pub(&mut self) -> R<Vec<u8>> {
        self.finish_string()
    }

    /// `start_any_tuple`: `true` for `[`
    fn start_any_tuple(&mut self) -> R<bool> {
        match self.at(0) {
            Some(c @ (b'(' | b'[')) => {
                self.mat(1);
                Ok(c == b'[')
            }
            _ => Err(self.fail("Expected '(' or '[' but found")),
        }
    }

    fn read_tuple_sep2(&mut self, std: bool) -> R<()> {
        match self.at(0) {
            Some(b',') => {
                self.mat(1);
                Ok(())
            }
            Some(b')') => {
                self.mat(1);
                if std {
                    Err(self.long_error("Expected ',' or ']' but found"))
                } else {
                    Err(Exn::EndOfTuple)
                }
            }
            Some(b']') => {
                self.mat(1);
                if std {
                    Err(Exn::EndOfTuple)
                } else {
                    Err(self.long_error("Expected ',' or ')' but found"))
                }
            }
            _ => Err(self.fail("Expected ',' or ')' but found")),
        }
    }

    /// The alternatives shared by `read_json` and `skip_json`: which one
    /// matches (index in `LITS`, then 6: string, 7: -?positive_int,
    /// 8: float, 9-12: `{[(<`, 13: line comment, 14: `/*`, 15: newline,
    /// 16: space) and its length; `None`: `eof` or `_`
    fn json_token(&self) -> Option<(usize, usize)> {
        const LITS: [&[u8]; 6] = [b"true", b"false", b"null", b"NaN", b"Infinity", b"-Infinity"];
        let mut c = [0usize; 17];
        for (i, l) in LITS.iter().enumerate() {
            c[i] = self.starts(l);
        }
        c[6] = usize::from(self.at(0) == Some(b'"'));
        // read_json: positive_int | '-' positive_int (two rules with the
        // same action); skip_json: '-'? positive_int
        let pi = self.positive_int(0);
        let ni = if self.at(0) == Some(b'-') { self.neg_int() } else { 0 };
        c[7] = pi.max(ni);
        c[8] = self.float_re(false);
        for (i, ch) in b"{[(<".iter().enumerate() {
            c[9 + i] = usize::from(self.at(0) == Some(*ch));
        }
        c[13] = self.line_comment();
        c[14] = self.starts(b"/*");
        c[15] = usize::from(self.at(0) == Some(b'\n'));
        c[16] = self.space();
        longest(&c).map(|i| (i, c[i]))
    }

    /// `Basic.read_json`
    pub fn read_json(&mut self) -> R<Json> {
        loop {
            let Some((i, n)) = self.json_token() else {
                return Err(self.fail("Invalid token"));
            };
            self.mat(n);
            match i {
                0 => return Ok(Json::Bool(true)),
                1 => return Ok(Json::Bool(false)),
                2 => return Ok(Json::Null),
                3 => return Ok(Json::Float(f64::NAN)),
                4 => return Ok(Json::Float(f64::INFINITY)),
                5 => return Ok(Json::Float(f64::NEG_INFINITY)),
                6 => {
                    self.buf.clear();
                    let s = self.finish_string()?;
                    return Ok(Json::String(ocaml_compat::ostr::of_bytes(&s)));
                }
                7 => return self.extract_int().map(Json::Int).ok_or_else(|| self.lexer_error("Int overflow")),
                8 => {
                    let l = std::str::from_utf8(self.lexeme()).unwrap_or("");
                    return Ok(Json::Float(l.parse().unwrap_or(f64::NAN)));
                }
                9 => return self.read_json_object(),
                10 => return self.read_json_list(),
                11 | 12 => return Err(self.long_error("Invalid token")),
                13 => {}
                14 => self.finish_comment()?,
                15 => self.newline(),
                _ => {}
            }
        }
    }

    fn read_json_object(&mut self) -> R<Json> {
        let mut acc = Vec::new();
        let r: R<Infallible> = (|| {
            self.read_space()?;
            self.read_end(b'}', Exn::EndOfObject)?;
            loop {
                let k = self.read_ident()?;
                self.read_space()?;
                self.read_colon()?;
                self.read_space()?;
                acc.push((ocaml_compat::ostr::of_bytes(&k), self.read_json()?));
                self.read_space()?;
                self.read_object_sep()?;
                self.read_space()?;
            }
        })();
        match r {
            Ok(n) => match n {},
            Err(Exn::EndOfObject) => Ok(Json::Assoc(acc)),
            Err(e) => Err(e),
        }
    }

    fn read_json_list(&mut self) -> R<Json> {
        let mut acc = Vec::new();
        let r: R<Infallible> = (|| {
            self.read_space()?;
            self.read_end(b']', Exn::EndOfArray)?;
            loop {
                acc.push(self.read_json()?);
                self.read_space()?;
                self.read_array_sep()?;
                self.read_space()?;
            }
        })();
        match r {
            Ok(n) => match n {},
            Err(Exn::EndOfArray) => Ok(Json::List(acc)),
            Err(e) => Err(e),
        }
    }

    /// `Safe.skip_json`
    pub fn skip_json(&mut self) -> R<()> {
        loop {
            let Some((i, n)) = self.json_token() else {
                return Err(self.fail("Invalid token"));
            };
            self.mat(n);
            match i {
                0..=5 | 7 | 8 => return Ok(()),
                6 => return self.finish_skip_stringlit(),
                9 => return self.skip_seq(Some(b'}')),
                10 => return self.skip_seq(None),
                11 => {
                    let r: R<Infallible> = (|| {
                        self.read_space()?;
                        self.read_end(b')', Exn::EndOfTuple)?;
                        loop {
                            self.skip_json()?;
                            self.read_space()?;
                            self.read_tuple_sep()?;
                            self.read_space()?;
                        }
                    })();
                    return match r {
                        Ok(n) => match n {},
                        Err(Exn::EndOfTuple) => Ok(()),
                        Err(e) => Err(e),
                    };
                }
                12 => {
                    self.read_space()?;
                    self.skip_ident()?;
                    self.read_space()?;
                    return match self.at(0) {
                        Some(b':') => {
                            self.mat(1);
                            self.skip_json()?;
                            self.read_space()?;
                            self.read_gt()
                        }
                        Some(b'>') => {
                            self.mat(1);
                            Ok(())
                        }
                        _ => Err(self.fail("Expected ':' or '>' but found")),
                    };
                }
                13 => {}
                14 => self.finish_comment()?,
                15 => self.newline(),
                _ => {}
            }
        }
    }

    /// The object (`Some '}'`) or array of `skip_json`
    fn skip_seq(&mut self, obj: Option<u8>) -> R<()> {
        let r: R<Infallible> = (|| {
            self.read_space()?;
            match obj {
                Some(_) => self.read_end(b'}', Exn::EndOfObject)?,
                None => self.read_end(b']', Exn::EndOfArray)?,
            }
            loop {
                if obj.is_some() {
                    self.skip_ident()?;
                    self.read_space()?;
                    self.read_colon()?;
                    self.read_space()?;
                }
                self.skip_json()?;
                self.read_space()?;
                match obj {
                    Some(_) => self.read_object_sep()?,
                    None => self.read_array_sep()?,
                }
                self.read_space()?;
            }
        })();
        match r {
            Ok(n) => match n {},
            Err(Exn::EndOfObject | Exn::EndOfArray) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// `Basic.from_string` (`from_lexbuf ~stream:false`): the value must be
    /// followed by spaces only
    pub fn basic_from_string(&mut self) -> R<Json> {
        let x = self.basic_from_lexbuf()?;
        self.read_space()?;
        if self.read_eof() {
            Ok(x)
        } else {
            Err(self.fail("Junk after end of JSON value"))
        }
    }

    /// `Basic.from_lexbuf ~stream:true`
    pub fn basic_from_lexbuf(&mut self) -> R<Json> {
        self.read_space()?;
        if self.read_eof() {
            return Err(Exn::EndOfInput);
        }
        self.read_json()
    }

    /// `Safe.read_list read_cell` (after `Oj_run.read_list`'s `read_space`)
    pub fn read_list<T>(&mut self, mut cell: impl FnMut(&mut Self) -> R<T>) -> R<Vec<T>> {
        if self.at(0) != Some(b'[') {
            return Err(self.fail("Expected '[' but found"));
        }
        self.mat(1);
        let mut acc = Vec::new();
        let r: R<Infallible> = (|| {
            self.read_space()?;
            self.read_end(b']', Exn::EndOfArray)?;
            loop {
                acc.push(cell(self)?);
                self.read_space()?;
                self.read_array_sep()?;
                self.read_space()?;
            }
        })();
        match r {
            Ok(n) => match n {},
            Err(Exn::EndOfArray) => Ok(acc),
            Err(e) => Err(e),
        }
    }

    /// A pair read as atdgen reads `(a * b)` (from `[a, b]` or `(a, b)`)
    pub fn read_pair<A, B>(
        &mut self,
        ra: impl FnOnce(&mut Self) -> R<A>,
        rb: impl FnOnce(&mut Self) -> R<B>,
    ) -> R<(A, B)> {
        self.read_space()?;
        let std = self.start_any_tuple()?;
        let mut len = 0;
        let r: R<(A, B)> = (|| {
            let x0 = ra(self)?;
            len += 1;
            self.read_space()?;
            self.read_tuple_sep2(std)?;
            let x1 = rb(self)?;
            len += 1;
            let mut end = false;
            match self.read_space().and_then(|()| self.read_tuple_sep2(std)) {
                Ok(()) => {}
                Err(Exn::EndOfTuple) => end = true,
                Err(e) => return Err(e),
            }
            if !end {
                loop {
                    let r = self.skip_json().and_then(|()| self.read_space()).and_then(|()| self.read_tuple_sep2(std));
                    match r {
                        Ok(()) => {}
                        Err(Exn::EndOfTuple) => break,
                        Err(e) => return Err(e),
                    }
                }
            }
            Ok((x0, x1))
        })();
        match r {
            Err(Exn::EndOfTuple) => {
                let missing: Vec<String> = [0, 1].iter().filter(|&&i| i >= len).map(|i| i.to_string()).collect();
                Err(self.atd(&format!(
                    "Missing tuple field{} {}",
                    if missing.len() > 1 { "s" } else { "" },
                    missing.join(", ")
                )))
            }
            r => r,
        }
    }

    /// `Oj_run.error_with_line`
    pub fn atd(&self, s: &str) -> Exn {
        Exn::Atd(format!("Line {}:\n{}", self.lnum, s).into_bytes())
    }

    /// `Oj_run.invalid_variant_tag`
    pub fn invalid_variant_tag(&self, s: &[u8]) -> Exn {
        let q = crate::cli_init::ocaml_string(&ocaml_compat::ostr::of_bytes(s));
        let mut m = format!("Line {}:\nUnsupported variant ", self.lnum).into_bytes();
        m.extend_from_slice(&ocaml_compat::ostr::to_bytes(&q));
        Exn::Atd(m)
    }

    /// An atdgen record: `field(lb, key)` reads the value of a known key
    /// (`false`: unknown, the value is skipped)
    pub fn read_record(&mut self, mut field: impl FnMut(&mut Self, &[u8]) -> R<bool>) -> R<()> {
        self.read_space()?;
        self.read_lcurl()?;
        let r: R<Infallible> = (|| {
            self.read_space()?;
            self.read_end(b'}', Exn::EndOfObject)?;
            self.read_space()?;
            loop {
                let k = self.map_ident()?;
                self.read_space()?;
                self.read_colon()?;
                self.read_space()?;
                if !field(self, &k)? {
                    self.skip_json()?;
                }
                self.read_space()?;
                self.read_object_sep()?;
                self.read_space()?;
            }
        })();
        match r {
            Ok(n) => match n {},
            Err(Exn::EndOfObject) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// `Oj_run.read_until_field_value`
    pub fn read_until_field_value(&mut self) -> R<()> {
        self.read_space()?;
        self.read_colon()?;
        self.read_space()
    }
}

/// OCaml's `int_of_string` (63-bit `int`)
pub fn ocaml_int_of_string(s: &[u8]) -> Option<i64> {
    let mut p = 0;
    let mut neg = false;
    match s.first() {
        Some(b'-') => {
            neg = true;
            p += 1;
        }
        Some(b'+') => p += 1,
        _ => {}
    }
    let mut base: u64 = 10;
    let mut signed = true;
    if s.get(p) == Some(&b'0') {
        match s.get(p + 1) {
            Some(b'x' | b'X') => {
                base = 16;
                signed = false;
                p += 2;
            }
            Some(b'o' | b'O') => {
                base = 8;
                signed = false;
                p += 2;
            }
            Some(b'b' | b'B') => {
                base = 2;
                signed = false;
                p += 2;
            }
            Some(b'u' | b'U') => {
                signed = false;
                p += 2;
            }
            _ => {}
        }
    }
    let digit = |c: u8| -> u64 { (c as char).to_digit(36).map_or(u64::MAX, u64::from) };
    let d = digit(*s.get(p)?);
    if d >= base {
        return None;
    }
    let mut res: u64 = d;
    p += 1;
    while p < s.len() {
        let c = s[p];
        if c == b'_' {
            p += 1;
            continue;
        }
        let d = digit(c);
        if d >= base {
            break;
        }
        if res > u64::MAX / base {
            return None;
        }
        res = base * res + d;
        if res < d {
            return None;
        }
        p += 1;
    }
    if p != s.len() {
        return None;
    }
    if signed {
        if (!neg && res >= 1 << 62) || (neg && res > 1 << 62) {
            return None;
        }
    } else if res >= 1 << 63 {
        return None;
    }
    let v = if neg { res.wrapping_neg() } else { res };
    // the 63-bit OCaml int
    Some(((v << 1) as i64) >> 1)
}

/// OCaml's `float_of_string`
pub fn ocaml_float_of_string(s: &[u8]) -> Option<f64> {
    let b: Vec<u8> = s.iter().copied().filter(|&c| c != b'_').collect();
    if b.is_empty() {
        return None;
    }
    let (neg, rest) = match b[0] {
        b'-' => (true, &b[1..]),
        b'+' => (false, &b[1..]),
        _ => (false, &b[..]),
    };
    if rest.len() >= 2 && rest[0] == b'0' && (rest[1] == b'x' || rest[1] == b'X') {
        let d = float_of_hex(&rest[2..])?;
        return Some(if neg { -d } else { d });
    }
    // strtod: leading white space, then the whole rest
    let t: &[u8] = {
        let mut i = 0;
        while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | 11 | 12 | b'\r') {
            i += 1;
        }
        &b[i..]
    };
    std::str::from_utf8(t).ok()?.parse::<f64>().ok()
}

/// `caml_float_of_hex` (approximation beyond 30 hexadecimal digits)
fn float_of_hex(s: &[u8]) -> Option<f64> {
    let mut m: u128 = 0;
    let mut exp: i64 = 0;
    let mut dot = false;
    let mut any = false;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b'.' && !dot {
            dot = true;
        } else if is_hex(c) {
            any = true;
            if m >> 120 == 0 {
                m = (m << 4) | u128::from(hex(c));
                if dot {
                    exp -= 4;
                }
            } else if !dot {
                exp += 4;
            }
        } else {
            break;
        }
        i += 1;
    }
    if !any {
        return None;
    }
    if i < s.len() {
        if s[i] != b'p' && s[i] != b'P' {
            return None;
        }
        let e = std::str::from_utf8(&s[i + 1..]).ok()?;
        if e.is_empty() {
            return None;
        }
        exp += e.parse::<i64>().ok()?;
    }
    Some((m as f64) * 2f64.powi(exp.clamp(-2000, 2000) as i32))
}
