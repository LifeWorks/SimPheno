//! `Yojson.Basic.t` and its compact writer (`Yojson.Basic.to_string`,
//! Yojson 2.1), byte-exact, plus the `JsonUtil` conventions Kappa uses.

use ocaml_compat::printf::yojson_float;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Assoc(Vec<(String, Json)>),
    List(Vec<Json>),
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    // runs of characters that need no escape are copied at once
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let esc: &str = match c {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\u{8}' => "\\b",
            '\u{c}' => "\\f",
            '\n' => "\\n",
            '\r' => "\\r",
            '\t' => "\\t",
            c if (c as u32) < 0x20 || c as u32 == 0x7f => "",
            _ => continue,
        };
        out.push_str(&s[start..i]);
        if esc.is_empty() {
            out.push_str(&format!("\\u00{:02x}", c as u32));
        } else {
            out.push_str(esc);
        }
        start = i + c.len_utf8();
    }
    out.push_str(&s[start..]);
    out.push('"');
}

impl Json {
    pub fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(i) => {
                use std::fmt::Write;
                let _ = write!(out, "{i}");
            }
            Json::Float(f) => out.push_str(&yojson_float(*f)),
            Json::String(s) => write_string(out, s),
            Json::Assoc(l) => {
                out.push('{');
                for (i, (k, v)) in l.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_string(out, k);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
            Json::List(l) => {
                out.push('[');
                for (i, v) in l.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.write(out);
                }
                out.push(']');
            }
        }
    }

    pub fn to_compact_string(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }

    pub fn str(s: impl Into<String>) -> Json {
        Json::String(s.into())
    }

    pub fn assoc(l: Vec<(&str, Json)>) -> Json {
        Json::Assoc(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
}

/// `JsonUtil.of_bool`: booleans are the *strings* "true"/"false".
pub fn of_bool(b: bool) -> Json {
    Json::str(if b { "true" } else { "false" })
}

/// `JsonUtil.of_option`. OCaml fails with "ambiguous JsonUtil.of_option" when
/// `Some x` serialises to `null`; callers never do that for parsed ASTs.
pub fn of_option<T>(o: &Option<T>, f: impl FnOnce(&T) -> Json) -> Json {
    match o {
        None => Json::Null,
        Some(x) => {
            let j = f(x);
            debug_assert!(j != Json::Null, "ambiguous JsonUtil.of_option");
            j
        }
    }
}

pub fn of_list<T>(l: &[T], f: impl FnMut(&T) -> Json) -> Json {
    Json::List(l.iter().map(f).collect())
}

pub fn of_pair(a: Json, b: Json) -> Json {
    Json::assoc(vec![("first", a), ("second", b)])
}

pub fn of_triple(a: Json, b: Json, c: Json) -> Json {
    Json::assoc(vec![("first", a), ("second", b), ("third", c)])
}

/// Escape like the oracle's `esc_bytes` (bytes >= 0x80 and `\` as `\xHH`),
/// used to compare against oracle strings.
pub fn esc_bytes(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s {
        if b >= 0x80 || b == b'\\' {
            out.push_str(&format!("\\x{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer() {
        let j = Json::assoc(vec![
            ("a", Json::List(vec![Json::Int(-3), Json::Float(1.0), Json::Null])),
            ("s", Json::str("q\"\\\n\u{1}\u{7f}é")),
        ]);
        assert_eq!(j.to_compact_string(), r#"{"a":[-3,1.0,null],"s":"q\"\\\n\u0001\u007fé"}"#);
    }
}
