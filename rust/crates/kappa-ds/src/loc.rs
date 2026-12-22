//! Port of `Loc` and of the `Lexing.position` it is built from.

use crate::json::Json;
use std::rc::Rc;

thread_local! {
    /// The empty file name of the dummy positions, shared: `Loc::dummy()`
    /// is called for every node an algebraic rewriting builds (KaDE's
    /// derivatives), and `Rc::from("")` allocates each time.
    static EMPTY_FILE: Rc<str> = Rc::from("");
}

fn empty_file() -> Rc<str> {
    EMPTY_FILE.with(Rc::clone)
}

/// `Lexing.position`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pos {
    pub fname: Rc<str>,
    pub lnum: i64,
    pub bol: i64,
    pub cnum: i64,
}

impl Pos {
    /// `Lexing.dummy_pos`.
    pub fn dummy() -> Pos {
        Pos { fname: empty_file(), lnum: 0, bol: 0, cnum: -1 }
    }

    /// Position at the start of a file (`Lexing.from_channel` + `pos_fname`).
    pub fn start(fname: &str) -> Pos {
        Pos { fname: Rc::from(fname), lnum: 1, bol: 0, cnum: 0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Position {
    pub chr: i64,
    pub line: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Loc {
    pub file: Rc<str>,
    pub from: Position,
    pub to: Position,
}

pub type Annoted<T> = (T, Loc);

impl Loc {
    /// `Loc.of_pos` (OCaml asserts both positions are in the same file).
    pub fn of_pos(start: &Pos, end: &Pos) -> Loc {
        debug_assert_eq!(start.fname, end.fname);
        Loc {
            file: start.fname.clone(),
            from: Position { chr: start.cnum - start.bol, line: start.lnum },
            to: Position { chr: end.cnum - end.bol, line: end.lnum },
        }
    }

    /// `Loc.dummy`.
    pub fn dummy() -> Loc {
        let p = Position { chr: -1, line: 0 };
        Loc { file: empty_file(), from: p, to: p }
    }

    /// `= Loc::dummy()`, field by field (no `Rc` clone; called for every
    /// loc the JSON writers see)
    pub fn is_dummy(&self) -> bool {
        let p = Position { chr: -1, line: 0 };
        self.from == p && self.to == p && self.file.is_empty()
    }

    /// `Loc.to_string` (`Loc.print` in an `@[<h>` box; no breaks inside).
    pub fn to_ocaml_string(&self) -> String {
        let mut s = String::new();
        if !self.file.is_empty() {
            s.push_str(&format!("File \"{}\", ", self.file));
        }
        if self.from.line == self.to.line {
            s.push_str(&format!("line {}", self.from.line));
        } else {
            s.push_str(&format!("lines {}-{}", self.from.line, self.to.line));
        }
        s.push_str(&format!(", characters {}-{}:", self.from.chr, self.to.chr));
        s
    }

    /// `Loc.to_compact_yojson` where `files` maps file names to indices
    /// (first match wins, like the `StringMap` built in `compil_to_json`:
    /// later indices overwrite earlier ones, so the *last* index of a name).
    pub fn to_compact_yojson(&self, files: &[String]) -> Json {
        if self.is_dummy() {
            return Json::Null;
        }
        let file = match files.iter().rposition(|f| **f == *self.file) {
            Some(i) => Json::Int(i as i64),
            None => Json::str(&*self.file),
        };
        let mut l = Vec::new();
        if self.from.line != self.to.line {
            l.push(("eline", Json::Int(self.to.line)));
        }
        l.push(("file", file));
        l.push(("bline", Json::Int(self.from.line)));
        l.push(("bchr", Json::Int(self.from.chr)));
        l.push(("echr", Json::Int(self.to.chr)));
        Json::assoc(l)
    }
}

/// `Loc.yojson_of_annoted`.
pub fn yojson_of_annoted<T>(files: &[String], x: &Annoted<T>, f: impl FnOnce(&T) -> Json) -> Json {
    let jp = x.1.to_compact_yojson(files);
    if jp == Json::Null {
        Json::assoc(vec![("val", f(&x.0))])
    } else {
        Json::assoc(vec![("val", f(&x.0)), ("loc", jp)])
    }
}

/// `Loc.string_annoted_to_json`.
pub fn string_annoted_to_json(files: &[String], x: &Annoted<String>) -> Json {
    yojson_of_annoted(files, x, |s| Json::str(s.as_str()))
}

/// `Loc.string_option_annoted_to_json`.
pub fn string_option_annoted_to_json(files: &[String], x: &Annoted<Option<String>>) -> Json {
    yojson_of_annoted(files, x, |s| crate::json::of_option(s, |s| Json::str(s.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_dummy_fieldwise() {
        assert!(Loc::dummy().is_dummy());
        let p = Position { chr: -1, line: 0 };
        assert!(Loc { file: Rc::from(""), from: p, to: p }.is_dummy());
        assert!(!Loc { file: Rc::from("a"), from: p, to: p }.is_dummy());
        assert!(!Loc { file: Rc::from(""), from: Position { chr: 0, line: 0 }, to: p }.is_dummy());
        assert!(!Loc { file: Rc::from(""), from: p, to: Position { chr: -1, line: 1 } }.is_dummy());
    }
}
