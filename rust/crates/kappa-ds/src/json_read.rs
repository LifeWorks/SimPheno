//! Reading direction of the JSON layer: a `Yojson.Basic` text parser into
//! [`Json`], the `JsonUtil.to_*` / `Yojson.Basic.Util` readers and the `Loc`
//! readers (`Loc.of_compact_yojson`, `Loc.annoted_of_yojson`, ...).
//!
//! OCaml raises `Yojson.Basic.Util.Type_error`; here every reader returns
//! `Err(String)`. Messages are informative only (not byte-exact with OCaml).

use crate::json::Json;
use crate::loc::{Annoted, Loc, Position};
use std::collections::BTreeMap;
use std::rc::Rc;

pub type JResult<T> = Result<T, String>;

/// `Yojson.Basic.Util.Type_error (msg, x)` rendered as a string (the JSON
/// value is truncated).
pub fn type_error(msg: &str, x: &Json) -> String {
    let mut s = x.to_compact_string();
    if s.len() > 200 {
        let mut cut = 200;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        s.push_str("...");
    }
    format!("{msg}: {s}")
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

/// `Yojson.Basic.Util.member`: `Null` when absent, error on non-objects.
pub fn member<'a>(key: &str, j: &'a Json) -> JResult<&'a Json> {
    match j {
        Json::Assoc(l) => Ok(assoc(l, key).unwrap_or(&NULL)),
        x => Err(type_error(&format!("Can't get member '{key}' of non-object type"), x)),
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
        x => Err(type_error("Expected bool", x)),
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
    match j {
        Json::List(l) => l.iter().map(f).collect(),
        Json::Null => Ok(Vec::new()),
        x => Err(type_error("Not a correct `list`: couldn't import from json.", x)),
    }
}

/// `JsonUtil.to_array` (same shape as `to_list`).
pub fn to_array<T>(j: &Json, f: impl FnMut(&Json) -> JResult<T>) -> JResult<Vec<T>> {
    to_list(j, f)
}

/// `JsonUtil.to_pair` with the default labels.
pub fn to_pair<A, B>(
    j: &Json,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
) -> JResult<(A, B)> {
    const MSG: &str = "Not a correct `pair`: couldn't import from json.";
    match j {
        Json::Assoc(l) if l.len() == 2 => {
            let a = assoc_or(l, "first", MSG, j)?;
            let b = assoc_or(l, "second", MSG, j)?;
            Ok((f1(a)?, f2(b)?))
        }
        x => Err(type_error(MSG, x)),
    }
}

/// `JsonUtil.to_triple` with the default labels.
pub fn to_triple<A, B, C>(
    j: &Json,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
    f3: impl FnOnce(&Json) -> JResult<C>,
) -> JResult<(A, B, C)> {
    const MSG: &str = "Not a correct `triple`: couldn't import from json.";
    match j {
        Json::Assoc(l) if l.len() == 3 => {
            let a = assoc_or(l, "first", MSG, j)?;
            let b = assoc_or(l, "second", MSG, j)?;
            let c = assoc_or(l, "third", MSG, j)?;
            Ok((f1(a)?, f2(b)?, f3(c)?))
        }
        x => Err(type_error(MSG, x)),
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
    match j {
        Json::List(l) => {
            let mut m = BTreeMap::new();
            for x in l {
                match x {
                    Json::Assoc(f) if f.len() == 2 => {
                        let k = assoc_or(f, "key", MSG, x)?;
                        let v = assoc_or(f, "value", MSG, x)?;
                        m.insert(fk(k)?, fv(v)?);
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
        const NF: &str = "Incorrect AST arrow_notation"; // sic (OCaml's Not_found message)
        const INV: &str = "Invalid location";
        match j {
            Json::Null => Ok(Loc::dummy()),
            Json::Assoc(l) if l.len() <= 5 => {
                let file: Rc<str> = match assoc_or(l, "file", NF, j)? {
                    Json::String(s) => Rc::from(s.as_str()),
                    Json::Int(i) => usize::try_from(*i)
                        .ok()
                        .and_then(|i| filenames.get(i))
                        .cloned()
                        .ok_or_else(|| format!("Invalid_argument(\"index out of bounds\") for file {i}"))?,
                    x => return Err(type_error(INV, x)),
                };
                let int = |k: &str| -> JResult<i64> {
                    match assoc_or(l, k, NF, j)? {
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
                Ok(Loc {
                    file,
                    from: Position { line: of_line, chr: of_chr },
                    to: Position { line: to_line, chr: to_chr },
                })
            }
            x => Err(type_error(INV, x)),
        }
    }
}

/// `Loc.annoted_of_yojson ~filenames f`.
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
            Ok((f(v)?, Loc::of_compact_yojson(loc, filenames)?))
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
        let l = Loc { file: rc[1].clone(), from: Position { chr: 3, line: 2 }, to: Position { chr: 1, line: 4 } };
        let j = l.to_compact_yojson(&files);
        assert_eq!(Loc::of_compact_yojson(&j, &rc).unwrap(), l);
        assert_eq!(Loc::of_compact_yojson(&Json::Null, &rc).unwrap(), Loc::dummy());
        let a = crate::loc::string_annoted_to_json(&files, &("x".to_string(), l.clone()));
        assert_eq!(string_annoted_of_json(&rc, &a).unwrap(), ("x".to_string(), l));
    }
}
