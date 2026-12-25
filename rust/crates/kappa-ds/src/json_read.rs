//! Reading direction of the JSON layer: a `Yojson.Basic` text parser into
//! [`Json`], the `JsonUtil.to_*` / `Yojson.Basic.Util` readers and the `Loc`
//! readers (`Loc.of_compact_yojson`, `Loc.annoted_of_yojson`, ...).
//!
//! OCaml raises exceptions; here every reader returns `Err(String)`, the
//! exception as `Printexc.to_string` prints it, after [`EXN`]
//! (`Yojson.Basic.Util.Type_error("msg", _)`, `Not_found`,
//! `Invalid_argument("index out of bounds")`, ...). The readers follow
//! OCaml's evaluation order (native code: the components of a tuple, a
//! record or a constructor and the arguments of an application right to
//! left; `JsonUtil.to_list` from the last element to the first) and where
//! `Not_found` is caught, so that the first error met is OCaml's
//! (`KaSimAgent` dies with it).

use crate::json::Json;
use crate::loc::{Annoted, Loc, Position};
use std::collections::BTreeMap;
use std::rc::Rc;

pub type JResult<T> = Result<T, String>;

/// The first character of an error string of the readers
pub const EXN: char = '\u{1}';

/// The exception `Not_found`
pub const NOT_FOUND: &str = "\u{1}Not_found";

/// OCaml's `%S` (`String.escaped` between quotes)
pub fn ocaml_quoted(s: &str) -> String {
    let mut o = String::from("\"");
    for &c in s.as_bytes() {
        match c {
            b'"' => o.push_str("\\\""),
            b'\\' => o.push_str("\\\\"),
            b'\n' => o.push_str("\\n"),
            b'\t' => o.push_str("\\t"),
            b'\r' => o.push_str("\\r"),
            8 => o.push_str("\\b"),
            b' '..=b'~' => o.push(c as char),
            _ => o.push_str(&format!("\\{c:03}")),
        }
    }
    o.push('"');
    o
}

/// `Yojson.Basic.Util.Type_error (msg, x)`: `Printexc` prints `` `Null ``
/// (an immediate value) as its hash, the other values as `_`
pub fn type_error(msg: &str, x: &Json) -> String {
    let arg = if matches!(x, Json::Null) { "870828711" } else { "_" };
    let e = format!("{EXN}Yojson.Basic.Util.Type_error({}, {arg})", ocaml_quoted(msg));
    LAST_TYPE_ERROR.with(|l| *l.borrow_mut() = Some((e.clone(), msg.to_string(), x.clone())));
    e
}

thread_local! {
    /// The last `Type_error` built by [`type_error`]: its error string, its
    /// message and its value (KaStor prints both: `Json error: "msg" in
    /// <value>`)
    static LAST_TYPE_ERROR: std::cell::RefCell<Option<(String, String, Json)>> =
        const { std::cell::RefCell::new(None) };
}

/// The message and the JSON value of the `Type_error` whose error string
/// is `e` (`with Type_error (s, x) -> ... s ... x`): the last one built,
/// when its string is `e`. The readers stop at the first error they build
/// that is not caught, so the error a caller receives is the last one built.
pub fn type_error_payload(e: &str) -> Option<(String, Json)> {
    LAST_TYPE_ERROR.with(|l| match &*l.borrow() {
        Some((s, m, x)) if s == e => Some((m.clone(), x.clone())),
        _ => None,
    })
}

/// The error is a `Yojson.Basic.Util.Type_error` (`with Type_error _ ->`)
pub fn is_type_error(e: &str) -> bool {
    e.starts_with("\u{1}Yojson.Basic.Util.Type_error(")
}

/// `Invalid_argument msg`
pub fn invalid_argument(msg: &str) -> String {
    format!("{EXN}Invalid_argument({})", ocaml_quoted(msg))
}

/// `Failure msg`
pub fn failure(msg: &str) -> String {
    format!("{EXN}Failure({})", ocaml_quoted(msg))
}

/// The message of a `Failure msg`, `Invalid_argument msg` or
/// `Malformed_Decl (msg, _)` error string of the readers (as [`failure`] /
/// [`invalid_argument`] build them, or as a `KappaError`'s text), for
/// `with Failure msg | Invalid_argument msg | Malformed_Decl (msg, _) ->`
pub fn exn_message(e: &str) -> Option<String> {
    let e2 = e.strip_prefix(EXN).unwrap_or(e);
    for k in ["Failure(", "Invalid_argument("] {
        if let Some(q) = e2.strip_prefix(k).and_then(|r| r.strip_suffix(')')) {
            return unquote(q);
        }
    }
    // `Malformed_Decl(msg, loc)` (`KappaError`'s `Display`: the message as
    // is, then the location as OCaml prints it)
    let r = e.strip_prefix("Malformed_Decl(")?.strip_suffix(')')?;
    let dummy = format!(", {}", Loc::dummy().to_ocaml_string());
    match r.strip_suffix(dummy.as_str()) {
        Some(m) => Some(m.to_string()),
        None => r.rfind(", File \"").or_else(|| r.rfind(", line")).map(|i| r[..i].to_string()),
    }
}

/// The contents of a string quoted by [`ocaml_quoted`] or by Rust's `{:?}`
fn unquote(q: &str) -> Option<String> {
    let q = q.strip_prefix('"')?.strip_suffix('"')?;
    let mut b: Vec<u8> = Vec::with_capacity(q.len());
    let mut it = q.bytes().peekable();
    while let Some(c) = it.next() {
        if c != b'\\' {
            b.push(c);
            continue;
        }
        match it.next()? {
            b'n' => b.push(b'\n'),
            b't' => b.push(b'\t'),
            b'r' => b.push(b'\r'),
            b'b' => b.push(8),
            // Rust's `\0`; OCaml's `\000` is the next arm
            b'0' if !it.peek().is_some_and(u8::is_ascii_digit) => b.push(0),
            d @ b'0'..=b'9' => {
                let (d2, d3) = (it.next()?, it.next()?);
                let v = [d, d2, d3].iter().try_fold(0u32, |a, &x| x.is_ascii_digit().then(|| a * 10 + u32::from(x - b'0')))?;
                b.push(u8::try_from(v).ok()?);
            }
            b'u' => {
                // Rust's `\u{..}`
                if it.next()? != b'{' {
                    return None;
                }
                let mut h = String::new();
                loop {
                    match it.next()? {
                        b'}' => break,
                        x => h.push(char::from(x)),
                    }
                }
                let c = char::from_u32(u32::from_str_radix(&h, 16).ok()?)?;
                b.extend_from_slice(c.to_string().as_bytes());
            }
            c => b.push(c),
        }
    }
    String::from_utf8(b).ok()
}

/// `try r with Not_found -> raise (Type_error (msg, x))`
pub fn catch_nf<T>(r: JResult<T>, msg: &str, x: &Json) -> JResult<T> {
    match r {
        Err(e) if e == NOT_FOUND => Err(type_error(msg, x)),
        r => r,
    }
}

/// `Yojson.Basic.Util`'s `typeof`
pub fn type_of(x: &Json) -> &'static str {
    match x {
        Json::Null => "null",
        Json::Bool(_) => "bool",
        Json::Int(_) => "int",
        Json::Float(_) => "float",
        Json::String(_) => "string",
        Json::Assoc(_) => "object",
        Json::List(_) => "array",
    }
}

/// `Yojson.Basic.Util.typerr`: `Type_error (msg ^ typeof x, x)`
pub fn typerr(msg: &str, x: &Json) -> String {
    type_error(&format!("{msg}{}", type_of(x)), x)
}

/// `Yojson.Basic.Util.to_string`
pub fn yo_to_string(x: &Json) -> JResult<String> {
    match x {
        Json::String(s) => Ok(s.clone()),
        x => Err(typerr("Expected string, got ", x)),
    }
}

/// `Yojson.Basic.Util.to_int`
pub fn yo_to_int(x: &Json) -> JResult<i64> {
    match x {
        Json::Int(i) => Ok(*i),
        x => Err(typerr("Expected int, got ", x)),
    }
}

/// `JsonUtil.exn_msg_cant_import_from_json s`
pub fn cant_import(s: &str) -> String {
    format!("Not a correct `{s}`: couldn't import from json.")
}

static NULL: Json = Json::Null;

// ---------------------------------------------------------------------------
// Parser (Yojson.Basic.from_string)
// ---------------------------------------------------------------------------

struct Parser<'a> {
    b: &'a [u8],
    s: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn err(&self, msg: &str) -> String {
        format!("JSON parse error at byte {}: {msg}", self.i)
    }

    fn skip_space(&mut self) -> JResult<()> {
        loop {
            match self.b.get(self.i) {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.i += 1,
                Some(b'/') if self.b.get(self.i + 1) == Some(&b'/') => {
                    while let Some(&c) = self.b.get(self.i) {
                        self.i += 1;
                        if c == b'\n' {
                            break;
                        }
                    }
                }
                Some(b'/') if self.b.get(self.i + 1) == Some(&b'*') => {
                    self.i += 2;
                    loop {
                        match self.b.get(self.i) {
                            None => return Err(self.err("unterminated comment")),
                            Some(b'*') if self.b.get(self.i + 1) == Some(&b'/') => {
                                self.i += 2;
                                break;
                            }
                            Some(_) => self.i += 1,
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn lit(&mut self, w: &str) -> bool {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> JResult<Json> {
        self.skip_space()?;
        let c = *self.b.get(self.i).ok_or_else(|| self.err("unexpected end of input"))?;
        match c {
            b'{' => {
                self.i += 1;
                let mut l = Vec::new();
                self.skip_space()?;
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Assoc(l));
                }
                loop {
                    self.skip_space()?;
                    if self.b.get(self.i) != Some(&b'"') {
                        return Err(self.err("expected field name"));
                    }
                    let k = self.string()?;
                    self.skip_space()?;
                    if self.b.get(self.i) != Some(&b':') {
                        return Err(self.err("expected ':'"));
                    }
                    self.i += 1;
                    let v = self.value()?;
                    l.push((k, v));
                    self.skip_space()?;
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Assoc(l));
                        }
                        _ => return Err(self.err("expected ',' or '}'")),
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut l = Vec::new();
                self.skip_space()?;
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::List(l));
                }
                loop {
                    l.push(self.value()?);
                    self.skip_space()?;
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::List(l));
                        }
                        _ => return Err(self.err("expected ',' or ']'")),
                    }
                }
            }
            b'"' => Ok(Json::String(self.string()?)),
            b't' if self.lit("true") => Ok(Json::Bool(true)),
            b'f' if self.lit("false") => Ok(Json::Bool(false)),
            b'n' if self.lit("null") => Ok(Json::Null),
            b'N' if self.lit("NaN") => Ok(Json::Float(ocaml_compat::NAN)),
            b'I' if self.lit("Infinity") => Ok(Json::Float(f64::INFINITY)),
            b'-' if self.lit("-Infinity") => Ok(Json::Float(f64::NEG_INFINITY)),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(self.err("invalid token")),
        }
    }

    fn digits(&mut self) -> usize {
        let st = self.i;
        while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - st
    }

    fn number(&mut self) -> JResult<Json> {
        let st = self.i;
        if self.b[self.i] == b'-' {
            self.i += 1;
        }
        let ds = self.i;
        if self.digits() == 0 {
            return Err(self.err("invalid number"));
        }
        if self.b[ds] == b'0' && self.i - ds > 1 {
            return Err(self.err("invalid number (leading zero)"));
        }
        let mut is_float = false;
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            self.digits();
            is_float = true;
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() == 0 {
                return Err(self.err("invalid exponent"));
            }
            is_float = true;
        }
        let lex = &self.s[st..self.i];
        if is_float {
            ocaml_compat::parse::float_of_string(lex)
                .map(Json::Float)
                .map_err(|_| self.err("invalid float"))
        } else {
            // Yojson: 63-bit OCaml int, "Int overflow" otherwise
            let v: i128 = lex.parse().map_err(|_| self.err("Int overflow"))?;
            if !(-(1i128 << 62)..(1i128 << 62)).contains(&v) {
                return Err(self.err("Int overflow"));
            }
            Ok(Json::Int(v as i64))
        }
    }

    fn hex4(&mut self) -> JResult<u32> {
        let h = self.s.get(self.i..self.i + 4).ok_or_else(|| self.err("short \\u escape"))?;
        let v = u32::from_str_radix(h, 16).map_err(|_| self.err("invalid \\u escape"))?;
        self.i += 4;
        Ok(v)
    }

    fn string(&mut self) -> JResult<String> {
        self.i += 1; // opening quote
        let mut out = String::new();
        loop {
            let st = self.i;
            while let Some(&c) = self.b.get(self.i) {
                if c == b'"' || c == b'\\' {
                    break;
                }
                self.i += 1;
            }
            out.push_str(&self.s[st..self.i]);
            match self.b.get(self.i) {
                None => return Err(self.err("unterminated string")),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(_) => {
                    self.i += 1;
                    let e = *self.b.get(self.i).ok_or_else(|| self.err("bad escape"))?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut c = self.hex4()?;
                            if (0xD800..0xDC00).contains(&c) {
                                if !self.lit("\\u") {
                                    return Err(self.err("lone surrogate"));
                                }
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return Err(self.err("bad surrogate pair"));
                                }
                                c = 0x10000 + ((c - 0xD800) << 10) + (lo - 0xDC00);
                            }
                            // Yojson stores the UTF-8 bytes of the code
                            // point; strings are byte strings (ocaml_compat::ostr)
                            let ch = char::from_u32(c).ok_or_else(|| self.err("invalid code point"))?;
                            let mut buf = [0u8; 4];
                            out.extend(ch.encode_utf8(&mut buf).bytes().map(char::from));
                        }
                        _ => return Err(self.err("invalid escape")),
                    }
                }
            }
        }
    }
}

/// `Yojson.Basic.from_string`.
pub fn parse(s: &str) -> JResult<Json> {
    let mut p = Parser { b: s.as_bytes(), s, i: 0 };
    let v = p.value()?;
    p.skip_space()?;
    if p.i != p.b.len() {
        return Err(p.err("junk after end of JSON value"));
    }
    Ok(v)
}

// ---------------------------------------------------------------------------
// Yojson.Basic.Util / JsonUtil readers
// ---------------------------------------------------------------------------

/// `List.assoc key l` (first binding).
pub fn assoc<'a>(l: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    l.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// `List.assoc` raising `Not_found` turned into `Err(msg on x)`.
pub fn assoc_or<'a>(l: &'a [(String, Json)], key: &str, msg: &str, x: &Json) -> JResult<&'a Json> {
    assoc(l, key).ok_or_else(|| type_error(msg, x))
}

/// `List.assoc key l` raising `Not_found`
pub fn assoc_nf<'a>(l: &'a [(String, Json)], key: &str) -> JResult<&'a Json> {
    assoc(l, key).ok_or_else(|| NOT_FOUND.to_string())
}

/// `Yojson.Basic.Util.member`: `Null` when absent, error on non-objects.
pub fn member<'a>(key: &str, j: &'a Json) -> JResult<&'a Json> {
    match j {
        Json::Assoc(l) => Ok(assoc(l, key).unwrap_or(&NULL)),
        x => Err(typerr(&format!("Can't get member '{key}' of non-object type "), x)),
    }
}

/// Matches an object whose keys are exactly `keys` in any order (OCaml
/// matches every permutation explicitly). Returns the values in `keys` order.
pub fn exact_fields<'a, const N: usize>(j: &'a Json, keys: [&str; N]) -> Option<[&'a Json; N]> {
    match j {
        Json::Assoc(l) if l.len() == N => {
            let mut out = [&NULL; N];
            for (o, k) in out.iter_mut().zip(keys) {
                *o = assoc(l, k)?;
            }
            Some(out)
        }
        _ => None,
    }
}

/// `JsonUtil.to_string` / `Yojson.Basic.Util.to_string`.
pub fn to_string(j: &Json) -> JResult<String> {
    match j {
        Json::String(s) => Ok(s.clone()),
        x => Err(type_error("Not a correct `string`: couldn't import from json.", x)),
    }
}

/// `JsonUtil.to_int` / `Yojson.Basic.Util.to_int`.
pub fn to_int(j: &Json) -> JResult<i64> {
    match j {
        Json::Int(i) => Ok(*i),
        x => Err(type_error("Not a correct `int`: couldn't import from json.", x)),
    }
}

/// `Yojson.Basic.Util.to_bool` (a real JSON boolean).
pub fn to_json_bool(j: &Json) -> JResult<bool> {
    match j {
        Json::Bool(b) => Ok(*b),
        x => Err(typerr("Expected bool, got ", x)),
    }
}

/// `JsonUtil.to_bool` (the strings "true"/"false").
pub fn to_bool(j: &Json) -> JResult<bool> {
    match j {
        Json::String(s) if s == "true" => Ok(true),
        Json::String(s) if s == "false" => Ok(false),
        x => Err(type_error("Not a correct `boolean`: couldn't import from json.", x)),
    }
}

/// `JsonUtil.to_option` = `Yojson.Basic.Util.to_option`.
pub fn to_option<T>(j: &Json, f: impl FnOnce(&Json) -> JResult<T>) -> JResult<Option<T>> {
    match j {
        Json::Null => Ok(None),
        x => f(x).map(Some),
    }
}

/// `JsonUtil.to_list` (`Null` is the empty list).
pub fn to_list<T>(j: &Json, f: impl FnMut(&Json) -> JResult<T>) -> JResult<Vec<T>> {
    to_list_msg(j, "Not a correct `list`: couldn't import from json.", f)
}

/// `JsonUtil.to_list ~error_msg`: `List.rev_map f (List.rev l)` (the
/// last element first), `Not_found` caught
pub fn to_list_msg<T>(j: &Json, msg: &str, mut f: impl FnMut(&Json) -> JResult<T>) -> JResult<Vec<T>> {
    match j {
        Json::List(l) => {
            let r: JResult<Vec<T>> = l.iter().rev().map(&mut f).collect();
            let mut v = catch_nf(r, msg, j)?;
            v.reverse();
            Ok(v)
        }
        Json::Null => Ok(Vec::new()),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.to_array` (`Tools.array_map_of_list`: first to last, no
/// `Not_found` handler).
pub fn to_array<T>(j: &Json, f: impl FnMut(&Json) -> JResult<T>) -> JResult<Vec<T>> {
    match j {
        Json::List(l) => l.iter().map(f).collect(),
        Json::Null => Ok(Vec::new()),
        x => Err(type_error("Not a correct `array`: couldn't import from json.", x)),
    }
}

/// `JsonUtil.to_pair` with the default labels.
pub fn to_pair<A, B>(
    j: &Json,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
) -> JResult<(A, B)> {
    to_pair_msg(j, "Not a correct `pair`: couldn't import from json.", f1, f2)
}

/// `JsonUtil.to_pair ~error_msg` (second component first)
pub fn to_pair_msg<A, B>(
    j: &Json,
    msg: &str,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
) -> JResult<(A, B)> {
    match j {
        Json::Assoc(l) if l.len() == 2 => catch_nf(
            (|| {
                let b = f2(assoc_nf(l, "second")?)?;
                let a = f1(assoc_nf(l, "first")?)?;
                Ok((a, b))
            })(),
            msg,
            j,
        ),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.to_triple` with the default labels.
pub fn to_triple<A, B, C>(
    j: &Json,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
    f3: impl FnOnce(&Json) -> JResult<C>,
) -> JResult<(A, B, C)> {
    to_triple_msg(j, "Not a correct `triple`: couldn't import from json.", f1, f2, f3)
}

/// `JsonUtil.to_triple ~error_msg` (third component first)
pub fn to_triple_msg<A, B, C>(
    j: &Json,
    msg: &str,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
    f3: impl FnOnce(&Json) -> JResult<C>,
) -> JResult<(A, B, C)> {
    match j {
        Json::Assoc(l) if l.len() == 3 => catch_nf(
            (|| {
                let c = f3(assoc_nf(l, "third")?)?;
                let b = f2(assoc_nf(l, "second")?)?;
                let a = f1(assoc_nf(l, "first")?)?;
                Ok((a, b, c))
            })(),
            msg,
            j,
        ),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.of_map` over a `BTreeMap` (= `SetMap.Map.to_json`: ascending
/// keys, `{"key":..,"value":..}` objects).
pub fn of_map<K, V>(m: &BTreeMap<K, V>, fk: impl Fn(&K) -> Json, fv: impl Fn(&V) -> Json) -> Json {
    Json::List(m.iter().map(|(k, v)| Json::assoc(vec![("key", fk(k)), ("value", fv(v))])).collect())
}

/// `JsonUtil.to_map` into a `BTreeMap` (later bindings overwrite earlier).
pub fn to_map<K: Ord, V>(
    j: &Json,
    fk: impl Fn(&Json) -> JResult<K>,
    fv: impl Fn(&Json) -> JResult<V>,
) -> JResult<BTreeMap<K, V>> {
    const MSG: &str = "Not a correct `map`: couldn't import from json.";
    // `add (fk (assoc key)) (fv (assoc value)) map`: the value first
    match j {
        Json::List(l) => {
            let mut m = BTreeMap::new();
            for x in l {
                match x {
                    Json::Assoc(f) if f.len() == 2 => {
                        let (k, v) = catch_nf(
                            (|| {
                                let v = fv(assoc_nf(f, "value")?)?;
                                Ok((fk(assoc_nf(f, "key")?)?, v))
                            })(),
                            MSG,
                            x,
                        )?;
                        m.insert(k, v);
                    }
                    x => return Err(type_error(MSG, x)),
                }
            }
            Ok(m)
        }
        x => Err(type_error(MSG, x)),
    }
}

// ---------------------------------------------------------------------------
// Loc readers
// ---------------------------------------------------------------------------

impl Loc {
    /// `Loc.of_compact_yojson ~filenames`.
    pub fn of_compact_yojson(j: &Json, filenames: &[Rc<str>]) -> JResult<Loc> {
        const INV: &str = "Invalid location";
        match j {
            Json::Null => Ok(Loc::dummy()),
            Json::Assoc(l) if l.len() <= 5 => catch_nf(
                (|| {
                    let file: Rc<str> = match assoc_nf(l, "file")? {
                        Json::String(s) => Rc::from(s.as_str()),
                        Json::Int(i) => usize::try_from(*i)
                            .ok()
                            .and_then(|i| filenames.get(i))
                            .cloned()
                            .ok_or_else(|| invalid_argument("index out of bounds"))?,
                        x => return Err(type_error(INV, x)),
                    };
                    let int = |k: &str| -> JResult<i64> {
                        match assoc_nf(l, k)? {
                            Json::Int(i) => Ok(*i),
                            x => Err(type_error(INV, x)),
                        }
                    };
                    let of_line = int("bline")?;
                    let of_chr = int("bchr")?;
                    let to_chr = int("echr")?;
                    let to_line = match assoc(l, "eline") {
                        None | Some(Json::Null) => of_line,
                        Some(Json::Int(i)) => *i,
                        Some(x) => return Err(type_error(INV, x)),
                    };
                    Ok(Loc::new(
                        &file,
                        Position { line: of_line, chr: of_chr },
                        Position { line: to_line, chr: to_chr },
                    ))
                })(),
                "Incorrect AST arrow_notation", // sic
                j,
            ),
            x => Err(type_error(INV, x)),
        }
    }
}

/// `Loc.annoted_of_yojson ~filenames f`: `f x, of_compact_yojson l` (the
/// location first)
pub fn annoted_of_yojson<T>(
    filenames: &[Rc<str>],
    j: &Json,
    f: impl FnOnce(&Json) -> JResult<T>,
) -> JResult<Annoted<T>> {
    match j {
        Json::Assoc(l) if l.len() == 2 => {
            let (v, loc) = match (&l[0], &l[1]) {
                ((k1, v), (k2, loc)) if k1 == "val" && k2 == "loc" => (v, loc),
                ((k1, loc), (k2, v)) if k1 == "loc" && k2 == "val" => (v, loc),
                _ => return Err(type_error("Invalid location", j)),
            };
            let loc = Loc::of_compact_yojson(loc, filenames)?;
            Ok((f(v)?, loc))
        }
        Json::Assoc(l) if l.len() == 1 && l[0].0 == "val" => Ok((f(&l[0].1)?, Loc::dummy())),
        x => Err(type_error("Invalid location", x)),
    }
}

/// `Loc.string_annoted_of_json`.
pub fn string_annoted_of_json(filenames: &[Rc<str>], j: &Json) -> JResult<Annoted<String>> {
    annoted_of_yojson(filenames, j, to_string)
}

/// `Loc.string_option_annoted_of_json`.
pub fn string_option_annoted_of_json(filenames: &[Rc<str>], j: &Json) -> JResult<Annoted<Option<String>>> {
    annoted_of_yojson(filenames, j, |x| to_option(x, to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_roundtrip() {
        let s = r#"{"a":[-3,1.0,null,true,1e+100,-0.0],"s":"q\"\\\n\u0001\u007fé😀","o":{}}"#;
        let j = parse(s).unwrap();
        let back = j.to_compact_string();
        assert_eq!(parse(&back).unwrap(), j);
        assert_eq!(member("s", &j).unwrap(), &Json::str("q\"\\\n\u{1}\u{7f}é😀"));
        assert_eq!(member("zz", &j).unwrap(), &Json::Null);
        assert!(parse("4611686018427387904").is_err());
        assert_eq!(parse("-4611686018427387904").unwrap(), Json::Int(-(1 << 62)));
        assert!(parse("[1,]").is_err());
        assert!(parse("01").is_err());
    }

    #[test]
    fn loc_roundtrip() {
        let files: Vec<String> = vec!["".into(), "a.ka".into()];
        let rc: Vec<Rc<str>> = files.iter().map(|s| Rc::from(s.as_str())).collect();
        let l = Loc::new(&rc[1], Position { chr: 3, line: 2 }, Position { chr: 1, line: 4 });
        let j = l.to_compact_yojson(&files);
        assert_eq!(Loc::of_compact_yojson(&j, &rc).unwrap(), l);
        assert_eq!(Loc::of_compact_yojson(&Json::Null, &rc).unwrap(), Loc::dummy());
        let a = crate::loc::string_annoted_to_json(&files, &("x".to_string(), l.clone()));
        assert_eq!(string_annoted_of_json(&rc, &a).unwrap(), ("x".to_string(), l));
    }
}
