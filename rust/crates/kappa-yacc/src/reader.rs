//! Port of ocamlyacc's `reader.c` and `symtab.c` (OCaml 4.14.2): reads a
//! `.mly` grammar into ocamlyacc's numbered symbols and packed rules
//! (`ritem`, `rlhs`, `rrhs`, `rprec`, `rassoc`).
//!
//! Only what decides the tables is kept: the declarations, the rules and
//! their precedence. Actions, `%{ %}` text and the trailer are skipped with
//! the same lexical rules as ocamlyacc (strings, character literals,
//! nested comments, quoted strings `{id|...|id}`), so the grammar is cut
//! into the same rules.

use std::collections::HashMap;

pub const UNDEFINED: i32 = -1;

/// Keyword and associativity codes of `defs.h`.
pub const TOKEN: u8 = 0;
pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const NONASSOC: u8 = 3;
const MARK: u8 = 4;
const TEXT: u8 = 5;
const TYPE: u8 = 6;
const START: u8 = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Unknown,
    Term,
    NonTerm,
}

#[derive(Clone, Debug)]
struct Bucket {
    name: String,
    tag: Option<String>,
    value: i32,
    index: i32,
    prec: i32,
    class: Class,
    assoc: u8,
    entry: u32,
    true_token: bool,
}

impl Bucket {
    fn new(name: &str) -> Bucket {
        Bucket {
            name: name.to_string(),
            tag: None,
            value: UNDEFINED,
            index: 0,
            prec: 0,
            class: Class::Unknown,
            assoc: TOKEN,
            entry: 0,
            true_token: false,
        }
    }
}

/// The grammar as ocamlyacc numbers it after `pack_symbols` and
/// `pack_grammar`. Symbols `0..ntokens` are tokens (0 is `$end`, 1 is
/// `error`), `start_symbol = ntokens` is `$accept`, then the nonterminals
/// (`start_symbol + 1` is the goal `%entry%`). Rules 0 and 1 are dummies,
/// rule 2 is `$accept : %entry% $end`.
#[derive(Clone, Debug)]
pub struct Grammar {
    pub nsyms: usize,
    pub ntokens: usize,
    pub nvars: usize,
    pub start_symbol: usize,
    pub symbol_name: Vec<String>,
    pub symbol_value: Vec<i32>,
    pub symbol_prec: Vec<i32>,
    pub symbol_assoc: Vec<u8>,
    pub symbol_tag: Vec<Option<String>>,
    pub symbol_true_token: Vec<bool>,
    pub nitems: usize,
    pub nrules: usize,
    pub ritem: Vec<i32>,
    pub rlhs: Vec<i32>,
    pub rrhs: Vec<i32>,
    pub rprec: Vec<i32>,
    pub rassoc: Vec<u8>,
}

/// A grammar the reader refuses (ocamlyacc stops with an error too).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
    pub line: usize,
    pub msg: String,
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

type R<T> = Result<T, ReadError>;

/// `caml_ident_start` / `caml_ident_body` of reader.c.
const IDENT_START: [u8; 32] = [
    0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o376, 0o377, 0o377, 0o207, 0o376,
    0o377, 0o377, 0o007, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o377, 0o377,
    0o177, 0o377, 0o377, 0o377, 0o177, 0o377,
];
const IDENT_BODY: [u8; 32] = [
    0o000, 0o000, 0o000, 0o000, 0o200, 0o000, 0o377, 0o003, 0o376, 0o377, 0o377, 0o207, 0o376,
    0o377, 0o377, 0o007, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o000, 0o377, 0o377,
    0o177, 0o377, 0o377, 0o377, 0o177, 0o377,
];

fn in_bitmap(bm: &[u8; 32], c: u8) -> bool {
    bm[(c >> 3) as usize] & (1 << (c & 7)) != 0
}
fn ident_start(c: u8) -> bool {
    in_bitmap(&IDENT_START, c)
}
fn ident_body(c: u8) -> bool {
    in_bitmap(&IDENT_BODY, c)
}
/// `IS_IDENT` of defs.h (C locale).
fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c == b'$'
}
fn name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'.' || c == b'$'
}
fn is_octal(c: u8) -> bool {
    (b'0'..=b'7').contains(&c)
}

struct Reader {
    /// The input lines, each ending with `\n` (CRLF read as LF, a last
    /// line without newline gets one), as `get_line` makes them.
    lines: Vec<Vec<u8>>,
    /// Index of the current line in `lines`; `lines.len()` = end of file
    /// (`line == 0` in C).
    cur: usize,
    /// The first line has been read (`get_line` called once).
    started: bool,
    cptr: usize,
    lineno: usize,
    syms: Vec<Bucket>,
    table: HashMap<String, usize>,
    goal: Option<usize>,
    prec: i32,
    entry_counter: u32,
    last_was_action: bool,
    at_first: bool,
    /// `pitem`: rule bodies, `None` ends a rule (indices 0..4 are dummies).
    pitem: Vec<Option<usize>>,
    plhs: Vec<Option<usize>>,
    rprec: Vec<i32>,
    rassoc: Vec<u8>,
}

fn split_lines(text: &[u8]) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    let mut cur = Vec::new();
    for &c in text {
        cur.push(c);
        if c == b'\n' {
            let n = cur.len();
            if n >= 2 && cur[n - 2] == b'\r' {
                cur.truncate(n - 2);
                cur.push(b'\n');
            }
            lines.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        cur.push(b'\n');
        lines.push(cur);
    }
    lines
}

impl Reader {
    fn err<T>(&self, msg: &str) -> R<T> {
        Err(ReadError { line: self.lineno, msg: msg.to_string() })
    }

    fn eof(&self) -> bool {
        self.cur >= self.lines.len()
    }

    /// The byte at `cptr + k` of the current line, NUL past its newline
    /// (or at end of file), as in C's line buffer.
    fn at(&self, k: usize) -> u8 {
        match self.lines.get(self.cur) {
            Some(l) => l.get(self.cptr + k).copied().unwrap_or(0),
            None => 0,
        }
    }

    /// Reads the byte at `cptr` and moves past it (`*cptr++`).
    fn next_byte(&mut self) -> u8 {
        let c = self.at(0);
        self.cptr += 1;
        c
    }

    /// `get_line`: moves to the next line (the first one at start).
    fn get_line(&mut self) {
        if self.started {
            self.cur += 1;
        } else {
            self.started = true;
            self.cur = 0;
        }
        self.cptr = 0;
        if !self.eof() {
            self.lineno += 1;
        }
    }

    /// `parse_line_directive`: skips `# N "file"` lines.
    fn parse_line_directive(&mut self) {
        loop {
            if self.eof() {
                return;
            }
            let l = &self.lines[self.cur];
            let mut i = 0;
            if l[i] != b'#' {
                return;
            }
            i += 1;
            while l.get(i) == Some(&b' ') || l.get(i) == Some(&b'\t') {
                i += 1;
            }
            let c = l.get(i).copied().unwrap_or(0);
            if !c.is_ascii_digit() {
                return;
            }
            let mut n = 0usize;
            while let Some(&d) = l.get(i) {
                if !d.is_ascii_digit() {
                    break;
                }
                n = n * 10 + (d - b'0') as usize;
                i += 1;
            }
            self.lineno = n.saturating_sub(1);
            self.get_line();
        }
    }

    fn lookup(&mut self, name: &str) -> usize {
        if let Some(&i) = self.table.get(name) {
            return i;
        }
        let i = self.syms.len();
        self.syms.push(Bucket::new(name));
        self.table.insert(name.to_string(), i);
        i
    }

    fn skip_comment(&mut self) -> R<()> {
        let st_line = self.lineno;
        self.cptr += 2;
        loop {
            if self.at(0) == b'*' && self.at(1) == b'/' {
                self.cptr += 2;
                return Ok(());
            }
            if self.at(0) == b'\n' {
                self.get_line();
                if self.eof() {
                    return Err(ReadError { line: st_line, msg: "unterminated comment".into() });
                }
            } else {
                self.cptr += 1;
            }
        }
    }

    /// `nextc`: the next significant byte (`None` = end of file), with
    /// `cptr` on it; `\` reads as `%`.
    fn nextc(&mut self) -> R<Option<u8>> {
        if !self.started {
            self.get_line();
            self.parse_line_directive();
        }
        if self.eof() {
            return Ok(None);
        }
        loop {
            match self.at(0) {
                b'\n' => {
                    self.get_line();
                    self.parse_line_directive();
                    if self.eof() {
                        return Ok(None);
                    }
                }
                b' ' | b'\t' | 0x0c | b'\r' | 0x0b | b',' | b';' => self.cptr += 1,
                b'\\' => return Ok(Some(b'%')),
                b'/' if self.at(1) == b'*' => self.skip_comment()?,
                b'/' if self.at(1) == b'/' => {
                    self.get_line();
                    self.parse_line_directive();
                    if self.eof() {
                        return Ok(None);
                    }
                }
                c => return Ok(Some(c)),
            }
        }
    }

    fn keyword(&mut self) -> R<u8> {
        self.cptr += 1;
        let mut c = self.at(0);
        if c.is_ascii_alphabetic() {
            let mut cache = String::new();
            loop {
                if c.is_ascii_alphabetic() {
                    cache.push(c.to_ascii_lowercase() as char);
                } else if c.is_ascii_digit() || c == b'_' || c == b'.' || c == b'$' {
                    cache.push(c as char);
                } else {
                    break;
                }
                self.cptr += 1;
                c = self.at(0);
            }
            return match cache.as_str() {
                "token" | "term" => Ok(TOKEN),
                "type" => Ok(TYPE),
                "left" => Ok(LEFT),
                "right" => Ok(RIGHT),
                "nonassoc" | "binary" => Ok(NONASSOC),
                "start" => Ok(START),
                _ => self.err(&format!("syntax error: unknown keyword %{cache}")),
            };
        }
        self.cptr += 1;
        match c {
            b'{' => Ok(TEXT),
            b'%' | b'\\' => Ok(MARK),
            b'<' => Ok(LEFT),
            b'>' => Ok(RIGHT),
            b'0' => Ok(TOKEN),
            b'2' => Ok(NONASSOC),
            _ => self.err("syntax error after %"),
        }
    }

    fn process_quoted_string(&mut self, quote: u8) -> R<()> {
        let s_line = self.lineno;
        loop {
            let c = self.next_byte();
            if c == quote {
                return Ok(());
            }
            if c == b'\n' {
                return Err(ReadError { line: s_line, msg: "unterminated string".into() });
            }
            if c == b'\\' {
                let c = self.next_byte();
                if c == b'\n' {
                    self.get_line();
                    if self.eof() {
                        return Err(ReadError { line: s_line, msg: "unterminated string".into() });
                    }
                }
            }
        }
    }

    fn process_apostrophe(&mut self) -> bool {
        let a = |k| self.at(k);
        let n = if a(0) != 0 && a(0) != b'\\' && a(1) == b'\'' {
            2
        } else if a(0) == b'\\'
            && (a(1).is_ascii_digit() || a(1) == b'x')
            && a(2).is_ascii_digit()
            && a(3).is_ascii_digit()
            && a(4) == b'\''
        {
            5
        } else if a(0) == b'\\'
            && a(1) == b'o'
            && (b'0'..=b'3').contains(&a(2))
            && is_octal(a(3))
            && is_octal(a(4))
            && a(5) == b'\''
        {
            6
        } else if a(0) == b'\\' && a(2) == b'\'' {
            3
        } else {
            return false;
        };
        self.cptr += n;
        true
    }

    fn process_apostrophe_body(&mut self) {
        if !self.process_apostrophe() {
            while ident_body(self.at(0)) {
                self.cptr += 1;
            }
        }
    }

    /// After a `{`: skips a quoted string `{id|...|id}` (leaving `cptr` on
    /// its closing `}`), including the `{%ext id|...|id}` forms.
    fn process_open_curly_bracket(&mut self) -> R<()> {
        let mut id = self.cptr;
        if self.at(0) == b'%' {
            id += 1;
            let line = self.lines[self.cur].clone();
            let b = |i: usize| line.get(i).copied().unwrap_or(0);
            if b(id) == b'%' {
                id += 1;
            }
            if ident_start(b(id)) {
                id += 1;
                while ident_body(b(id)) {
                    id += 1;
                }
                while b(id) == b'.' {
                    id += 1;
                    if ident_start(b(id)) {
                        id += 1;
                        while ident_body(b(id)) {
                            id += 1;
                        }
                    }
                }
                while b(id) == b' ' || b(id) == 9 || b(id) == 12 {
                    id += 1;
                }
            } else {
                return Ok(());
            }
        }
        let line = match self.lines.get(self.cur) {
            Some(l) => l.clone(),
            None => return Ok(()),
        };
        let b = |i: usize| line.get(i).copied().unwrap_or(0);
        if ident_start(b(id)) || b(id) == b'|' {
            let mut new = id;
            while ident_body(b(new)) {
                new += 1;
            }
            if b(new) == b'|' {
                let mut delim: Vec<u8> = line[id..new].to_vec();
                let size = delim.len();
                delim.push(b'}');
                self.cptr = new + 1;
                let s_line = self.lineno;
                loop {
                    let c = self.next_byte();
                    if c == b'|' && (0..=size).all(|i| self.at(i) == delim[i]) {
                        self.cptr += size;
                        return Ok(());
                    }
                    if c == b'\n' {
                        self.get_line();
                        if self.eof() {
                            return Err(ReadError {
                                line: s_line,
                                msg: "unterminated string".into(),
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// After a `(`: skips an OCaml comment if one starts here (`cptr` is
    /// left on its closing `)`).
    fn process_comment(&mut self) -> R<()> {
        if self.at(0) != b'*' {
            return Ok(());
        }
        let c_line = self.lineno;
        let mut depth = 1u32;
        self.cptr += 1;
        loop {
            let c = self.next_byte();
            match c {
                b'*' => {
                    if self.at(0) == b')' {
                        depth -= 1;
                        if depth == 0 {
                            return Ok(());
                        }
                    }
                }
                b'\n' => {
                    self.get_line();
                    if self.eof() {
                        return Err(ReadError { line: c_line, msg: "unterminated comment".into() });
                    }
                }
                b'(' => {
                    if self.at(0) == b'*' {
                        depth += 1;
                    }
                }
                b'\'' => {
                    self.process_apostrophe();
                }
                b'"' => self.process_quoted_string(b'"')?,
                b'{' => self.process_open_curly_bracket()?,
                c => {
                    if ident_start(c) {
                        while ident_body(self.at(0)) {
                            self.cptr += 1;
                        }
                    }
                }
            }
        }
    }

    /// `copy_text` for `%{ ... %}`, without the copy.
    fn skip_text(&mut self) -> R<()> {
        let t_line = self.lineno;
        if self.at(0) == b'\n' {
            self.get_line();
            if self.eof() {
                return Err(ReadError { line: t_line, msg: "unterminated %{ text".into() });
            }
        }
        loop {
            let c = self.next_byte();
            match c {
                b'\n' => {
                    self.get_line();
                    if self.eof() {
                        return Err(ReadError { line: t_line, msg: "unterminated %{ text".into() });
                    }
                }
                b'"' => self.process_quoted_string(c)?,
                b'\'' => self.process_apostrophe_body(),
                b'(' => self.process_comment()?,
                b'%' | b'\\' if self.at(0) == b'}' => {
                    self.cptr += 1;
                    return Ok(());
                }
                b'%' | b'\\' | b'{' => self.process_open_curly_bracket()?,
                c => {
                    if ident_start(c) {
                        while ident_body(self.at(0)) {
                            self.cptr += 1;
                        }
                    }
                }
            }
        }
    }

    fn get_literal(&mut self) -> R<usize> {
        let s_line = self.lineno;
        let quote = self.next_byte();
        let mut s: Vec<u8> = Vec::new();
        loop {
            let mut c = self.next_byte();
            if c == quote {
                break;
            }
            if c == b'\n' {
                return Err(ReadError { line: s_line, msg: "unterminated string".into() });
            }
            if c == b'\\' {
                c = self.next_byte();
                match c {
                    b'\n' => {
                        self.get_line();
                        if self.eof() {
                            return Err(ReadError {
                                line: s_line,
                                msg: "unterminated string".into(),
                            });
                        }
                        continue;
                    }
                    b'0'..=b'7' => {
                        let mut n = (c - b'0') as u32;
                        if is_octal(self.at(0)) {
                            n = (n << 3) + (self.at(0) - b'0') as u32;
                            self.cptr += 1;
                            if is_octal(self.at(0)) {
                                n = (n << 3) + (self.at(0) - b'0') as u32;
                                self.cptr += 1;
                            }
                        }
                        if n > 255 {
                            return self.err("illegal character");
                        }
                        c = n as u8;
                    }
                    b'x' => {
                        let h = self.next_byte();
                        let mut n = match (h as char).to_digit(16) {
                            Some(d) => d,
                            None => return self.err("illegal character"),
                        };
                        while let Some(d) = (self.at(0) as char).to_digit(16) {
                            self.cptr += 1;
                            n = (n << 4) + d;
                            if n > 255 {
                                return self.err("illegal character");
                            }
                        }
                        c = n as u8;
                    }
                    b'a' => c = 7,
                    b'b' => c = 8,
                    b'f' => c = 12,
                    b'n' => c = b'\n',
                    b'r' => c = b'\r',
                    b't' => c = b'\t',
                    b'v' => c = 11,
                    _ => {}
                }
            }
            s.push(c);
        }
        let q = if s.len() == 1 { b'\'' } else { b'"' };
        let mut name = vec![q];
        for &c in &s {
            if c == b'\\' || c == q {
                name.push(b'\\');
                name.push(c);
            } else if (0x20..0x7f).contains(&c) {
                name.push(c);
            } else {
                name.push(b'\\');
                match c {
                    7 => name.push(b'a'),
                    8 => name.push(b'b'),
                    12 => name.push(b'f'),
                    b'\n' => name.push(b'n'),
                    b'\r' => name.push(b'r'),
                    b'\t' => name.push(b't'),
                    11 => name.push(b'v'),
                    _ => {
                        name.push(((c >> 6) & 7) + b'0');
                        name.push(((c >> 3) & 7) + b'0');
                        name.push((c & 7) + b'0');
                    }
                }
            }
        }
        name.push(q);
        let bp = self.lookup(&String::from_utf8_lossy(&name));
        self.syms[bp].class = Class::Term;
        if s.len() == 1 && self.syms[bp].value == UNDEFINED {
            self.syms[bp].value = s[0] as i32;
        }
        Ok(bp)
    }

    fn get_name(&mut self) -> R<usize> {
        let mut name = String::new();
        while is_ident(self.at(0)) {
            name.push(self.at(0) as char);
            self.cptr += 1;
        }
        if is_reserved(&name) {
            return self.err(&format!("illegal use of reserved symbol {name}"));
        }
        Ok(self.lookup(&name))
    }

    fn get_number(&mut self) -> i32 {
        let mut n: i32 = 0;
        while self.at(0).is_ascii_digit() {
            n = n.wrapping_mul(10).wrapping_add((self.at(0) - b'0') as i32);
            self.cptr += 1;
        }
        n
    }

    fn get_tag(&mut self) -> R<String> {
        let mut tag = Vec::new();
        let mut depth: i64 = 0;
        loop {
            self.cptr += 1;
            let c = self.at(0);
            if c == b'\n' || c == 0 {
                return self.err("syntax error in a <type>");
            }
            if c == b'>' && depth == 0 && self.cptr > 0 && self.lines[self.cur][self.cptr - 1] != b'-'
            {
                break;
            }
            if c == b'[' {
                depth += 1;
            }
            if c == b']' {
                depth -= 1;
            }
            tag.push(c);
        }
        self.cptr += 1;
        Ok(String::from_utf8_lossy(&tag).into_owned())
    }

    fn declare_tokens(&mut self, assoc: u8) -> R<()> {
        if assoc != TOKEN {
            self.prec += 1;
        }
        let mut c = match self.nextc()? {
            Some(c) => c,
            None => return self.err("unexpected end of file"),
        };
        let mut tag = None;
        if c == b'<' {
            tag = Some(self.get_tag()?);
            c = match self.nextc()? {
                Some(c) => c,
                None => return self.err("unexpected end of file"),
            };
        }
        loop {
            let bp = if name_start(c) {
                self.get_name()?
            } else if c == b'\'' || c == b'"' {
                self.get_literal()?
            } else {
                return Ok(());
            };
            if Some(bp) == self.goal {
                return self.err("the start symbol has been declared as a token");
            }
            let prec = self.prec;
            let b = &mut self.syms[bp];
            b.class = Class::Term;
            if let Some(t) = &tag {
                b.tag = Some(t.clone());
            }
            if assoc == TOKEN {
                b.true_token = true;
            } else {
                b.assoc = assoc;
                b.prec = prec;
            }
            if b.name == "EOF" {
                b.value = 0;
            }
            c = match self.nextc()? {
                Some(c) => c,
                None => return self.err("unexpected end of file"),
            };
            if c.is_ascii_digit() {
                let v = self.get_number();
                self.syms[bp].value = v;
                c = match self.nextc()? {
                    Some(c) => c,
                    None => return self.err("unexpected end of file"),
                };
            }
        }
    }

    fn declare_types(&mut self) -> R<()> {
        match self.nextc()? {
            Some(b'<') => {}
            Some(_) => return self.err("syntax error: %type without <type>"),
            None => return self.err("unexpected end of file"),
        }
        let tag = self.get_tag()?;
        loop {
            let c = self.nextc()?.unwrap_or(0);
            let bp = if name_start(c) {
                self.get_name()?
            } else if c == b'\'' || c == b'"' {
                self.get_literal()?
            } else {
                return Ok(());
            };
            self.syms[bp].tag = Some(tag.clone());
        }
    }

    fn declare_start(&mut self) -> R<()> {
        loop {
            let c = self.nextc()?.unwrap_or(0);
            if !name_start(c) {
                return Ok(());
            }
            let bp = self.get_name()?;
            if self.syms[bp].class == Class::Term {
                return self.err("a token cannot be an entry point");
            }
            if self.entry_counter >= 255 {
                return self.err("too many entry points");
            }
            self.entry_counter += 1;
            self.syms[bp].entry = self.entry_counter;
        }
    }

    fn read_declarations(&mut self) -> R<()> {
        loop {
            match self.nextc()? {
                None => return self.err("unexpected end of file"),
                Some(b'%') => {}
                Some(_) => return self.err("syntax error in the declarations"),
            }
            match self.keyword()? {
                MARK => return Ok(()),
                TEXT => self.skip_text()?,
                TYPE => self.declare_types()?,
                START => self.declare_start()?,
                k => self.declare_tokens(k)?,
            }
        }
    }

    fn start_rule(&mut self, bp: usize) -> R<()> {
        if self.syms[bp].class == Class::Term {
            return self.err("a token appears on the lhs of a production");
        }
        self.syms[bp].class = Class::NonTerm;
        let n = self.plhs.len();
        self.plhs.push(Some(bp));
        self.rprec.push(UNDEFINED);
        self.rassoc.push(TOKEN);
        debug_assert_eq!(n + 1, self.plhs.len());
        self.at_first = true;
        Ok(())
    }

    fn end_rule(&mut self) -> R<()> {
        if !self.last_was_action {
            return self.err("every rule must have an action");
        }
        self.last_was_action = false;
        self.pitem.push(None);
        Ok(())
    }

    fn advance_to_start(&mut self) -> R<()> {
        let c = loop {
            let c = self.nextc()?;
            if c != Some(b'%') {
                break c;
            }
            match self.keyword()? {
                MARK => return self.err("no grammar has been specified"),
                TEXT => self.skip_text()?,
                START => self.declare_start()?,
                _ => return self.err("syntax error before the first rule"),
            }
        };
        let c = c.unwrap_or(0);
        if !name_start(c) {
            return self.err("syntax error: a rule is expected");
        }
        let bp = self.get_name()?;
        if self.goal.is_none() {
            if self.syms[bp].class == Class::Term {
                return self.err("the start symbol is a token");
            }
            self.goal = Some(bp);
        }
        match self.nextc()? {
            Some(b':') => {}
            None => return self.err("unexpected end of file"),
            Some(_) => return self.err("syntax error: ':' expected"),
        }
        self.start_rule(bp)?;
        self.cptr += 1;
        Ok(())
    }

    fn add_symbol(&mut self) -> R<()> {
        let c = self.at(0);
        let bp = if c == b'\'' || c == b'"' { self.get_literal()? } else { self.get_name()? };
        if self.nextc()? == Some(b':') {
            self.end_rule()?;
            self.start_rule(bp)?;
            self.cptr += 1;
            return Ok(());
        }
        if self.last_was_action {
            return self.err("syntax error: a symbol after an action");
        }
        self.pitem.push(Some(bp));
        Ok(())
    }

    /// `copy_action`, without the copy: skips `{ ... }`.
    fn skip_action(&mut self) -> R<()> {
        let a_line = self.lineno;
        if self.last_was_action {
            return self.err("syntax error: two actions in a row");
        }
        self.last_was_action = true;
        let mut depth = 1u32;
        self.cptr += 1;
        loop {
            let c = self.at(0);
            if c == b'$' && self.at(1).is_ascii_digit() {
                self.cptr += 1;
                self.get_number();
                continue;
            }
            if c == b'_' || c == b'$' || ident_start(c) {
                loop {
                    self.cptr += 1;
                    let c = self.at(0);
                    if !(c == b'_' || c == b'$' || ident_body(c)) {
                        break;
                    }
                }
                continue;
            }
            if c == b'}' && depth == 1 {
                self.cptr += 1;
                return Ok(());
            }
            self.cptr += 1;
            match c {
                b'\n' => {
                    self.get_line();
                    if self.eof() {
                        return Err(ReadError { line: a_line, msg: "unterminated action".into() });
                    }
                }
                b'{' => {
                    self.process_open_curly_bracket()?;
                    depth += 1;
                }
                b'}' => depth -= 1,
                b'"' => self.process_quoted_string(b'"')?,
                b'\'' => self.process_apostrophe_body(),
                b'(' => self.process_comment()?,
                _ => {}
            }
        }
    }

    /// `mark_symbol`: `%%` (returns true) or `%prec SYMBOL`.
    fn mark_symbol(&mut self) -> R<bool> {
        let c = self.at(1);
        if c == b'%' || c == b'\\' {
            self.cptr += 2;
            return Ok(true);
        }
        if c == b'=' {
            self.cptr += 2;
        } else if self.at(1).eq_ignore_ascii_case(&b'p')
            && self.at(2).eq_ignore_ascii_case(&b'r')
            && self.at(3).eq_ignore_ascii_case(&b'e')
            && self.at(4).eq_ignore_ascii_case(&b'c')
            && !is_ident(self.at(5))
        {
            self.cptr += 5;
        } else {
            return self.err("syntax error after % in a rule");
        }
        let c = self.nextc()?.unwrap_or(0);
        let bp = if name_start(c) {
            self.get_name()?
        } else if c == b'\'' || c == b'"' {
            self.get_literal()?
        } else {
            return self.err("syntax error after %prec");
        };
        let n = self.plhs.len() - 1;
        if self.rprec[n] != UNDEFINED && self.syms[bp].prec != self.rprec[n] {
            return self.err("conflicting %prec specifiers");
        }
        self.rprec[n] = self.syms[bp].prec;
        self.rassoc[n] = self.syms[bp].assoc;
        Ok(false)
    }

    fn read_grammar(&mut self) -> R<()> {
        self.advance_to_start()?;
        loop {
            let mut c = self.nextc()?;
            if c == Some(b'|') && self.at_first {
                self.cptr += 1;
                c = self.nextc()?;
            }
            self.at_first = false;
            let c = match c {
                None => break,
                Some(c) => c,
            };
            if name_start(c) || c == b'\'' || c == b'"' {
                self.add_symbol()?;
            } else if c == b'{' || c == b'=' {
                self.skip_action()?;
            } else if c == b'|' {
                self.end_rule()?;
                let lhs = self.plhs.last().copied().flatten();
                match lhs {
                    Some(l) => self.start_rule(l)?,
                    None => return self.err("syntax error: '|' without a rule"),
                }
                self.cptr += 1;
            } else if c == b'%' {
                if self.mark_symbol()? {
                    break;
                }
            } else {
                return self.err(&format!("syntax error: unexpected '{}'", c as char));
            }
        }
        self.end_rule()
    }

    fn make_goal(&mut self) -> R<()> {
        let goal = self.lookup("%entry%");
        self.goal = Some(goal);
        let mut i = 0;
        while i < self.syms.len() {
            let entry = self.syms[i].entry;
            if entry > 0 {
                self.start_rule(goal)?;
                let name = format!("'\\{}{}{}'", (entry >> 6) & 7, (entry >> 3) & 7, entry & 7);
                let bc = self.lookup(&name);
                self.syms[bc].class = Class::Term;
                self.syms[bc].value = entry as i32;
                self.pitem.push(Some(bc));
                self.pitem.push(Some(i));
                if self.syms[i].tag.is_none() {
                    return self.err(&format!("the start symbol {} has no type", self.syms[i].name));
                }
                self.last_was_action = true;
                self.end_rule()?;
            }
            i += 1;
        }
        Ok(())
    }

    fn pack(mut self) -> R<Grammar> {
        let goal = self.goal.unwrap_or(0);
        if self.syms[goal].class == Class::Unknown {
            return self.err("the start symbol is undefined");
        }
        for b in &self.syms {
            if b.class == Class::Unknown {
                return Err(ReadError {
                    line: self.lineno,
                    msg: format!("the symbol {} is undefined", b.name),
                });
            }
        }
        // pack_symbols
        let nsyms = self.syms.len() + 2;
        let ntokens = 1 + self.syms.iter().filter(|b| b.class == Class::Term).count();
        let start_symbol = ntokens;
        let nvars = nsyms - ntokens;
        let mut v: Vec<Option<usize>> = vec![None; nsyms];
        let (mut i, mut j) = (1, start_symbol + 1);
        for (k, b) in self.syms.iter().enumerate() {
            if b.class == Class::Term {
                v[i] = Some(k);
                i += 1;
            } else {
                v[j] = Some(k);
                j += 1;
            }
        }
        let vb = |i: usize| v[i].unwrap_or(0);
        for i in 1..ntokens {
            self.syms[vb(i)].index = i as i32;
        }
        self.syms[goal].index = start_symbol as i32 + 1;
        let mut k = start_symbol as i32 + 2;
        for i in start_symbol + 1..nsyms {
            if vb(i) != goal {
                self.syms[vb(i)].index = k;
                k += 1;
            }
        }
        self.syms[goal].value = 0;
        let mut k = 1;
        for i in start_symbol + 1..nsyms {
            if vb(i) != goal {
                self.syms[vb(i)].value = k;
                k += 1;
            }
        }
        let mut used: Vec<i32> = Vec::new();
        for i in 1..ntokens {
            let n = self.syms[vb(i)].value;
            if n > 256 {
                let pos = used.iter().position(|&x| x > n).unwrap_or(used.len());
                used.insert(pos, n);
            }
        }
        if self.syms[vb(1)].value == UNDEFINED {
            self.syms[vb(1)].value = 256;
        }
        let mut j = 0;
        let mut n = 257;
        for i in 2..ntokens {
            if self.syms[vb(i)].value == UNDEFINED {
                while j < used.len() && n == used[j] {
                    j += 1;
                    while j < used.len() && n == used[j] {
                        j += 1;
                    }
                    n += 1;
                }
                self.syms[vb(i)].value = n;
                n += 1;
            }
        }
        let mut symbol_name = vec![String::new(); nsyms];
        let mut symbol_value = vec![0; nsyms];
        let mut symbol_prec = vec![0; nsyms];
        let mut symbol_assoc = vec![TOKEN; nsyms];
        let mut symbol_tag = vec![None; nsyms];
        let mut symbol_true_token = vec![false; nsyms];
        symbol_name[0] = "$end".to_string();
        for i in 1..ntokens {
            let b = &self.syms[vb(i)];
            symbol_name[i] = b.name.clone();
            symbol_value[i] = b.value;
            symbol_prec[i] = b.prec;
            symbol_assoc[i] = b.assoc;
            symbol_tag[i] = b.tag.clone();
            symbol_true_token[i] = b.true_token;
        }
        symbol_name[start_symbol] = "$accept".to_string();
        symbol_value[start_symbol] = -1;
        for i in start_symbol + 1..nsyms {
            let b = &self.syms[vb(i)];
            let k = b.index as usize;
            symbol_name[k] = b.name.clone();
            symbol_value[k] = b.value;
            symbol_prec[k] = b.prec;
            symbol_assoc[k] = b.assoc;
            symbol_tag[k] = b.tag.clone();
        }
        // pack_grammar
        let nrules = self.plhs.len();
        let nitems = self.pitem.len();
        let mut ritem = vec![0i32; nitems];
        let mut rlhs = vec![0i32; nrules];
        let mut rrhs = vec![0i32; nrules + 1];
        let mut rprec = self.rprec.clone();
        let mut rassoc = self.rassoc.clone();
        ritem[0] = -1;
        ritem[1] = self.syms[goal].index;
        ritem[2] = 0;
        ritem[3] = -2;
        rlhs[2] = start_symbol as i32;
        rrhs[2] = 1;
        let mut j = 4;
        for i in 3..nrules {
            rlhs[i] = self.plhs[i].map(|b| self.syms[b].index).unwrap_or(0);
            rrhs[i] = j as i32;
            let mut assoc = TOKEN;
            let mut prec = 0;
            while let Some(b) = self.pitem[j] {
                let b = &self.syms[b];
                ritem[j] = b.index;
                if b.class == Class::Term {
                    prec = b.prec;
                    assoc = b.assoc;
                }
                j += 1;
            }
            ritem[j] = -(i as i32);
            j += 1;
            if rprec[i] == UNDEFINED {
                rprec[i] = prec;
                rassoc[i] = assoc;
            }
        }
        rrhs[nrules] = j as i32;
        Ok(Grammar {
            nsyms,
            ntokens,
            nvars,
            start_symbol,
            symbol_name,
            symbol_value,
            symbol_prec,
            symbol_assoc,
            symbol_tag,
            symbol_true_token,
            nitems,
            nrules,
            ritem,
            rlhs,
            rrhs,
            rprec,
            rassoc,
        })
    }
}

fn is_reserved(name: &str) -> bool {
    if name == "." || name == "$accept" || name == "$end" {
        return true;
    }
    let b = name.as_bytes();
    b.len() > 2
        && b[0] == b'$'
        && b[1] == b'$'
        && b[2].is_ascii_digit()
        && b[3..].iter().all(|c| c.is_ascii_digit())
}

/// Reads a grammar as ocamlyacc does (`reader()`).
pub fn read(text: &[u8]) -> Result<Grammar, ReadError> {
    let mut error = Bucket::new("error");
    error.index = 1;
    error.class = Class::Term;
    let mut table = HashMap::new();
    table.insert("error".to_string(), 0);
    let mut r = Reader {
        lines: split_lines(text),
        cur: 0,
        started: false,
        cptr: 0,
        lineno: 0,
        syms: vec![error],
        table,
        goal: None,
        prec: 0,
        entry_counter: 0,
        last_was_action: false,
        at_first: false,
        pitem: vec![None; 4],
        plhs: vec![None; 3],
        rprec: vec![0; 3],
        rassoc: vec![TOKEN; 3],
    };
    r.read_declarations()?;
    r.read_grammar()?;
    r.make_goal()?;
    r.pack()
}

/// `(lhs, rhs)` of rules 2.. (as `ocamlyacc -v` lists them: rule `i - 2`).
pub fn rule_list(g: &Grammar) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut k = 1;
    for i in 2..g.nrules {
        let lhs = g.symbol_name[g.rlhs[i] as usize].clone();
        let mut rhs = Vec::new();
        while g.ritem[k] >= 0 {
            rhs.push(g.symbol_name[g.ritem[k] as usize].clone());
            k += 1;
        }
        k += 1;
        out.push((lhs, rhs));
    }
    out
}
