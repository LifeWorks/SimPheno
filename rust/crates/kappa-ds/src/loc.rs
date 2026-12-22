//! Port of `Loc` and of the `Lexing.position` it is built from.

use crate::json::Json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{LazyLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

thread_local! {
    /// The empty file name of the dummy positions, shared: `Pos::dummy()`
    /// would otherwise allocate each time.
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

/// `Loc.t`, compact: 20 B (was 48 B: an `Rc<str>` and four
/// i64). The file name is interned in a process-wide append-only table and
/// the four positions are stored as i32. A loc whose positions do not fit
/// in i32 (agent JSON can carry any 63-bit int) is stored "wide": `file`
/// has the high bit set and indexes a side table of full `(file, from, to)`
/// triples. Both tables deduplicate, so the representation is canonical
/// and the derived `Eq`/`Hash` agree with equality of `(file, from, to)`.
/// The accessors `file()`, `from()`, `to()` return the values of the old
/// public fields.
/// (`Clone` only, not `Copy`: every port of an OCaml loc copy is a `.clone()`.)
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Loc {
    /// narrow: file table index + 1; wide: `WIDE | (wide table index + 1)`
    file: NonZeroU32,
    from_chr: i32,
    from_line: i32,
    to_chr: i32,
    to_line: i32,
}

pub type Annoted<T> = (T, Loc);

const WIDE: u32 = 1 << 31;

type WideKey = (&'static str, Position, Position);

#[derive(Default)]
struct Tables {
    files: Vec<&'static str>,
    file_ids: HashMap<&'static str, u32>,
    wide: Vec<WideKey>,
    wide_ids: HashMap<WideKey, u32>,
}

/// Interned file names and wide locs. Names are leaked: one per distinct
/// file name the process ever sees (wide locs only come from hand-written
/// or fuzzed agent JSON).
static TABLES: LazyLock<RwLock<Tables>> = LazyLock::new(|| {
    let mut t = Tables::default();
    t.files.push("");
    t.file_ids.insert("", 0);
    RwLock::new(t)
});

fn tables_read() -> RwLockReadGuard<'static, Tables> {
    TABLES.read().unwrap_or_else(PoisonError::into_inner)
}

fn tables_write() -> RwLockWriteGuard<'static, Tables> {
    TABLES.write().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// The last `Rc<str>` file name interned by `Loc::of_pos`, kept alive so
    /// that its address cannot be reused: the lexer builds every loc of a
    /// file from the same `Rc`, so this skips the table lookup.
    static LAST_FILE: RefCell<Option<(Rc<str>, u32)>> = const { RefCell::new(None) };
}

fn intern_file(name: &str) -> u32 {
    if name.is_empty() {
        return 0;
    }
    if let Some(&i) = tables_read().file_ids.get(name) {
        return i;
    }
    let mut t = tables_write();
    if let Some(&i) = t.file_ids.get(name) {
        return i;
    }
    let i = t.files.len() as u32;
    assert!(i < WIDE - 1, "Loc: file table full");
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    t.files.push(leaked);
    t.file_ids.insert(leaked, i);
    i
}

fn intern_file_rc(name: &Rc<str>) -> u32 {
    LAST_FILE.with(|c| {
        if let Some((rc, i)) = &*c.borrow() {
            if Rc::ptr_eq(rc, name) {
                return *i;
            }
        }
        let i = intern_file(name);
        *c.borrow_mut() = Some((name.clone(), i));
        i
    })
}

fn file_name(i: u32) -> &'static str {
    if i == 0 {
        ""
    } else {
        tables_read().files[i as usize]
    }
}

impl Loc {
    fn from_id(file: u32, from: Position, to: Position) -> Loc {
        let narrow = |x: i64| i32::try_from(x).ok();
        if let (Some(fc), Some(fl), Some(tc), Some(tl)) =
            (narrow(from.chr), narrow(from.line), narrow(to.chr), narrow(to.line))
        {
            return Loc {
                file: NonZeroU32::MIN.saturating_add(file),
                from_chr: fc,
                from_line: fl,
                to_chr: tc,
                to_line: tl,
            };
        }
        let key = (file_name(file), from, to);
        let found = tables_read().wide_ids.get(&key).copied();
        let i = match found {
            Some(i) => i,
            None => {
                let mut t = tables_write();
                match t.wide_ids.get(&key) {
                    Some(&i) => i,
                    None => {
                        let i = t.wide.len() as u32;
                        assert!(i < WIDE - 1, "Loc: wide table full");
                        t.wide.push(key);
                        t.wide_ids.insert(key, i);
                        i
                    }
                }
            }
        };
        Loc { file: NonZeroU32::MIN.saturating_add(i) | WIDE, from_chr: 0, from_line: 0, to_chr: 0, to_line: 0 }
    }

    /// The loc `{file; from; to}` (the old struct literal).
    pub fn new(file: &str, from: Position, to: Position) -> Loc {
        Loc::from_id(intern_file(file), from, to)
    }

    fn wide(&self) -> Option<WideKey> {
        let f = self.file.get();
        if f & WIDE == 0 {
            None
        } else {
            Some(tables_read().wide[((f & !WIDE) - 1) as usize])
        }
    }

    /// The file name (`""` for none).
    pub fn file(&self) -> &'static str {
        match self.wide() {
            Some(w) => w.0,
            None => file_name(self.file.get() - 1),
        }
    }

    pub fn from(&self) -> Position {
        match self.wide() {
            Some(w) => w.1,
            None => Position { chr: self.from_chr as i64, line: self.from_line as i64 },
        }
    }

    pub fn to(&self) -> Position {
        match self.wide() {
            Some(w) => w.2,
            None => Position { chr: self.to_chr as i64, line: self.to_line as i64 },
        }
    }

    /// `{self with loc_end = to}` (for `Loc.merge`).
    pub fn with_to(&self, to: Position) -> Loc {
        Loc::new(self.file(), self.from(), to)
    }

    /// `Loc.of_pos` (OCaml asserts both positions are in the same file).
    pub fn of_pos(start: &Pos, end: &Pos) -> Loc {
        debug_assert_eq!(start.fname, end.fname);
        Loc::from_id(
            intern_file_rc(&start.fname),
            Position { chr: start.cnum - start.bol, line: start.lnum },
            Position { chr: end.cnum - end.bol, line: end.lnum },
        )
    }

    /// `Loc.dummy`.
    pub fn dummy() -> Loc {
        Loc { file: NonZeroU32::MIN, from_chr: -1, from_line: 0, to_chr: -1, to_line: 0 }
    }

    /// `= Loc::dummy()` (the representation is canonical: one compare)
    pub fn is_dummy(&self) -> bool {
        *self == Loc::dummy()
    }

    /// `Loc.to_string` (`Loc.print` in an `@[<h>` box; no breaks inside).
    pub fn to_ocaml_string(&self) -> String {
        let (file, from, to) = (self.file(), self.from(), self.to());
        let mut s = String::new();
        if !file.is_empty() {
            s.push_str(&format!("File \"{}\", ", file));
        }
        if from.line == to.line {
            s.push_str(&format!("line {}", from.line));
        } else {
            s.push_str(&format!("lines {}-{}", from.line, to.line));
        }
        s.push_str(&format!(", characters {}-{}:", from.chr, to.chr));
        s
    }

    /// `Loc.to_compact_yojson` where `files` maps file names to indices
    /// (first match wins, like the `StringMap` built in `compil_to_json`:
    /// later indices overwrite earlier ones, so the *last* index of a name).
    pub fn to_compact_yojson(&self, files: &[String]) -> Json {
        if self.is_dummy() {
            return Json::Null;
        }
        let (fname, from, to) = (self.file(), self.from(), self.to());
        let file = match files.iter().rposition(|f| f == fname) {
            Some(i) => Json::Int(i as i64),
            None => Json::str(fname),
        };
        let mut l = Vec::new();
        if from.line != to.line {
            l.push(("eline", Json::Int(to.line)));
        }
        l.push(("file", file));
        l.push(("bline", Json::Int(from.line)));
        l.push(("bchr", Json::Int(from.chr)));
        l.push(("echr", Json::Int(to.chr)));
        Json::assoc(l)
    }
}

/// Same output as the old `#[derive(Debug)]` on `{file: Rc<str>, from, to}`.
impl fmt::Debug for Loc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Loc").field("file", &self.file()).field("from", &self.from()).field("to", &self.to()).finish()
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
        assert!(Loc::new("", p, p).is_dummy());
        assert!(!Loc::new("a", p, p).is_dummy());
        assert!(!Loc::new("", Position { chr: 0, line: 0 }, p).is_dummy());
        assert!(!Loc::new("", p, Position { chr: -1, line: 1 }).is_dummy());
    }

    #[test]
    fn compact_layout_and_wide_locs() {
        assert_eq!(std::mem::size_of::<Loc>(), 20);
        assert_eq!(std::mem::size_of::<Option<Loc>>(), 20);
        let a = Position { chr: 3, line: 7 };
        let big = Position { chr: i64::MAX, line: i64::MIN };
        let n = Loc::new("w.ka", a, a);
        assert_eq!((n.file(), n.from(), n.to()), ("w.ka", a, a));
        let w = Loc::new("w.ka", a, big);
        assert_eq!((w.file(), w.from(), w.to()), ("w.ka", a, big));
        assert_eq!(w, Loc::new("w.ka", a, big));
        assert_ne!(w, Loc::new("v.ka", a, big));
        assert_ne!(w, n);
        let edge = Position { chr: i32::MAX as i64 + 1, line: i32::MIN as i64 };
        let e = Loc::new("", edge, edge);
        assert_eq!((e.file(), e.from(), e.to()), ("", edge, edge));
        assert!(!e.is_dummy());
        assert_eq!(n.with_to(big), w);
        let rc: Rc<str> = Rc::from("w.ka");
        let p = Pos { fname: rc.clone(), lnum: 7, bol: 10, cnum: 13 };
        assert_eq!(Loc::of_pos(&p, &p), n);
        assert_eq!(
            format!("{:?}", n),
            "Loc { file: \"w.ka\", from: Position { chr: 3, line: 7 }, to: Position { chr: 3, line: 7 } }"
        );
    }
}
