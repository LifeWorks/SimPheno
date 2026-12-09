//! Port of `NamedDecls` (core/dataStructures/namedDecls.ml): an array of
//! named declarations plus a name -> index finder.
//!
//! `finder` is an `int Mods.StringMap.t`; it is only used for lookups and is
//! never serialised, so a `BTreeMap` (byte-wise order = OCaml
//! `String.compare`) is equivalent.

use crate::error::{KResult, KappaError};
use crate::json::Json;
use crate::json_read::{type_error, JResult};
use crate::loc::{Annoted, Loc};
use std::collections::{BTreeMap, BTreeSet};

/// `'a NamedDecls.t` (the record is `private` in OCaml: read-only here).
#[derive(Debug, Clone, PartialEq)]
pub struct NamedDecls<T> {
    decls: Vec<(String, T)>,
    finder: BTreeMap<String, usize>,
}

impl<T> Default for NamedDecls<T> {
    fn default() -> Self {
        NamedDecls { decls: Vec::new(), finder: BTreeMap::new() }
    }
}

/// `name_map_of_array ?forbidden`: the first name (in index order) that is
/// forbidden or already bound raises
/// `Malformed_Decl ("Label '<x>' already defined", pos)`.
fn name_map_of_array<'a>(
    forbidden: Option<&BTreeSet<String>>,
    names: impl Iterator<Item = &'a Annoted<String>>,
) -> KResult<BTreeMap<String, usize>> {
    let mut map = BTreeMap::new();
    for (i, (x, pos)) in names.enumerate() {
        let bad = forbidden.is_some_and(|s| s.contains(x));
        if bad || map.contains_key(x) {
            return Err(KappaError::malformed(format!("Label '{x}' already defined"), pos));
        }
        map.insert(x.clone(), i);
    }
    Ok(map)
}

impl<T> NamedDecls<T> {
    /// `NamedDecls.create ?forbidden a` (locations are dropped).
    pub fn create(forbidden: Option<&BTreeSet<String>>, a: Vec<(Annoted<String>, T)>) -> KResult<Self> {
        let finder = name_map_of_array(forbidden, a.iter().map(|(n, _)| n))?;
        Ok(NamedDecls { decls: a.into_iter().map(|((x, _), y)| (x, y)).collect(), finder })
    }

    /// `NamedDecls.create_from_list` (same as [`NamedDecls::create`]).
    pub fn create_from_list(forbidden: Option<&BTreeSet<String>>, l: Vec<(Annoted<String>, T)>) -> KResult<Self> {
        Self::create(forbidden, l)
    }

    /// `NamedDecls.create_no_loc`: duplicates are reported at `Loc.dummy`.
    pub fn create_no_loc(forbidden: Option<&BTreeSet<String>>, a: Vec<(String, T)>) -> KResult<Self> {
        Self::create(forbidden, a.into_iter().map(|(x, y)| ((x, Loc::dummy()), y)).collect())
    }

    /// The declarations, in index order.
    pub fn decls(&self) -> &[(String, T)] {
        &self.decls
    }

    /// The name -> index map.
    pub fn finder(&self) -> &BTreeMap<String, usize> {
        &self.finder
    }

    /// `NamedDecls.size`.
    pub fn size(&self) -> usize {
        self.decls.len()
    }

    /// `NamedDecls.elt_name` (`Invalid_argument "index out of bounds"`).
    pub fn elt_name(&self, i: usize) -> KResult<&str> {
        self.decls.get(i).map(|(n, _)| n.as_str()).ok_or_else(KappaError::index_out_of_bounds)
    }

    /// `NamedDecls.elt_val` (`Invalid_argument "index out of bounds"`).
    pub fn elt_val(&self, i: usize) -> KResult<&T> {
        self.decls.get(i).map(|(_, v)| v).ok_or_else(KappaError::index_out_of_bounds)
    }

    /// `NamedDecls.elt_id ~kind nd (s, pos)`; OCaml's default `kind` is
    /// `"element"`. Unknown names raise
    /// `Malformed_Decl ("\"<s>\" is not a declared <kind>.", pos)`.
    pub fn elt_id(&self, kind: &str, s: &str, pos: &Loc) -> KResult<usize> {
        match self.finder.get(s) {
            Some(&x) => Ok(x),
            None => Err(KappaError::malformed(format!("\"{s}\" is not a declared {kind}."), pos)),
        }
    }

    /// `Mods.StringMap.find_option s nd.finder`.
    pub fn find_option(&self, s: &str) -> Option<usize> {
        self.finder.get(s).copied()
    }

    /// `NamedDecls.fold f acc nd` (`f i name acc value`, index order).
    pub fn fold<A>(&self, acc: A, mut f: impl FnMut(usize, &str, A, &T) -> A) -> A {
        self.decls.iter().enumerate().fold(acc, |acc, (i, (n, v))| f(i, n, acc, v))
    }

    /// `NamedDecls.map` (the finder is shared).
    pub fn map<U>(&self, mut f: impl FnMut(&str, &T) -> U) -> NamedDecls<U> {
        NamedDecls {
            decls: self.decls.iter().map(|(s, v)| (s.clone(), f(s, v))).collect(),
            finder: self.finder.clone(),
        }
    }

    /// `NamedDecls.mapi`.
    pub fn mapi<U>(&self, mut f: impl FnMut(usize, &str, &T) -> U) -> NamedDecls<U> {
        NamedDecls {
            decls: self.decls.iter().enumerate().map(|(i, (s, v))| (s.clone(), f(i, s, v))).collect(),
            finder: self.finder.clone(),
        }
    }

    /// `NamedDecls.to_json aux`: `[{"name":..,"decl":..},...]`.
    pub fn to_json(&self, mut aux: impl FnMut(&T) -> Json) -> Json {
        Json::List(
            self.decls
                .iter()
                .map(|(x, a)| Json::assoc(vec![("name", Json::str(x.as_str())), ("decl", aux(a))]))
                .collect(),
        )
    }

    /// `NamedDecls.of_json aux`. Duplicate names make OCaml's `create` raise
    /// `Malformed_Decl`, reported here as its `Display` text.
    pub fn of_json(j: &Json, mut aux: impl FnMut(&Json) -> JResult<T>) -> JResult<Self> {
        match j {
            Json::List(l) => {
                let mut decls = Vec::with_capacity(l.len());
                for x in l {
                    let (name, a) = match x {
                        Json::Assoc(f) if f.len() == 2 => match (&f[0], &f[1]) {
                            ((k1, Json::String(n)), (k2, a)) if k1 == "name" && k2 == "decl" => (n, a),
                            ((k1, a), (k2, Json::String(n))) if k1 == "decl" && k2 == "name" => (n, a),
                            _ => return Err(type_error("Not a valid NamedDecl element", x)),
                        },
                        _ => return Err(type_error("Not a valid NamedDecl element", x)),
                    };
                    decls.push(((name.clone(), Loc::dummy()), aux(a)?));
                }
                Self::create(None, decls).map_err(|e| e.to_string())
            }
            x => Err(type_error("Not a valid NamedDecl", x)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loc::Position;
    use std::rc::Rc;

    fn loc(l: i64) -> Loc {
        Loc { file: Rc::from("f.ka"), from: Position { line: l, chr: 0 }, to: Position { line: l, chr: 3 } }
    }

    #[test]
    fn create_and_lookup() {
        let nd = NamedDecls::create(None, vec![(("a".into(), loc(1)), 10), (("b".into(), loc(2)), 20)]).unwrap();
        assert_eq!(nd.size(), 2);
        assert_eq!(nd.elt_id("element", "b", &Loc::dummy()).unwrap(), 1);
        assert_eq!(nd.elt_name(0).unwrap(), "a");
        assert_eq!(*nd.elt_val(1).unwrap(), 20);
        assert_eq!(nd.elt_name(2), Err(KappaError::InvalidArgument("index out of bounds".into())));
        assert_eq!(
            nd.elt_id("agent", "c", &loc(7)),
            Err(KappaError::MalformedDecl(b"\"c\" is not a declared agent.".to_vec(), loc(7)))
        );
        assert_eq!(nd.fold(0, |i, _, acc, v| acc + i as i32 * v), 20);
    }

    #[test]
    fn duplicates() {
        // the second occurrence is reported, at its own location
        let e = NamedDecls::create(
            None,
            vec![(("a".into(), loc(1)), ()), (("b".into(), loc(2)), ()), (("a".into(), loc(3)), ())],
        );
        assert_eq!(e, Err(KappaError::MalformedDecl(b"Label 'a' already defined".to_vec(), loc(3))));
        // forbidden names are reported with the same message
        let forb: BTreeSet<String> = ["b".to_string()].into_iter().collect();
        let e = NamedDecls::create(Some(&forb), vec![(("a".into(), loc(1)), ()), (("b".into(), loc(2)), ())]);
        assert_eq!(e, Err(KappaError::MalformedDecl(b"Label 'b' already defined".to_vec(), loc(2))));
        let e = NamedDecls::create_no_loc(None, vec![("x".into(), ()), ("x".into(), ())]);
        assert_eq!(e, Err(KappaError::MalformedDecl(b"Label 'x' already defined".to_vec(), Loc::dummy())));
    }

    #[test]
    fn json() {
        let nd = NamedDecls::create_no_loc(None, vec![("a".into(), 1i64), ("b".into(), 2)]).unwrap();
        let j = nd.to_json(|v| Json::Int(*v));
        assert_eq!(j.to_compact_string(), r#"[{"name":"a","decl":1},{"name":"b","decl":2}]"#);
        let back = NamedDecls::of_json(&j, crate::json_read::to_int).unwrap();
        assert_eq!(back, nd);
        let dup = crate::json_read::parse(r#"[{"decl":1,"name":"a"},{"name":"a","decl":2}]"#).unwrap();
        assert!(NamedDecls::of_json(&dup, crate::json_read::to_int).unwrap_err().contains("Label 'a' already defined"));
    }
}
