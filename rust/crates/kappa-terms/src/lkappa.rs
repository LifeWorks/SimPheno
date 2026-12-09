//! The parts of `LKappa` (core/term/lKappa.ml) the AST needs: `link`,
//! `guard` and their JSON.

use kappa_ds::json::{of_option, Json};
use kappa_ds::json_read::{annoted_of_yojson, to_option, type_error, JResult};
use kappa_ds::loc::{yojson_of_annoted, Annoted};
use kappa_ds::logical_formulae::{formula_of_json, formula_to_json, Formula};
use std::rc::Rc;

/// `('a, 'annot) LKappa.link`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Link<A, Annot> {
    AnyFree,
    LnkValue(i64, Annot),
    LnkFree,
    LnkAny,
    LnkSome,
    /// port * agent_type
    LnkType(A, A),
}

/// `'id LKappa.guard = 'id Loc.annoted Logical_formulae.formula`.
pub type Guard<Id> = Formula<Annoted<Id>>;

/// `LKappa.link_to_json port_to_json type_to_json annot_to_json`;
/// `port_to_json` receives the agent type first, like OCaml.
pub fn link_to_json<A, An>(
    port_to_json: &dyn Fn(&A, &A) -> Json,
    type_to_json: &dyn Fn(&A) -> Json,
    annot_to_json: &dyn Fn(&An) -> Vec<Json>,
    l: &Link<A, An>,
) -> Json {
    match l {
        Link::AnyFree => Json::str("ANY_FREE"),
        Link::LnkFree => Json::str("FREE"),
        Link::LnkType(p, a) => Json::List(vec![port_to_json(a, p), type_to_json(a)]),
        Link::LnkAny => Json::Null,
        Link::LnkSome => Json::str("SOME"),
        Link::LnkValue(i, a) => {
            let mut v = vec![Json::Int(*i)];
            v.extend(annot_to_json(a));
            Json::List(v)
        }
    }
}

/// `LKappa.link_of_json port_of_json type_of_json annoted_of_json`. A
/// two-element list is always `LNK_TYPE` (so `LNK_VALUE` annotations must
/// serialise to 0 or >= 2 items).
pub fn link_of_json<A, An>(
    port_of_json: &dyn Fn(&A, &Json) -> JResult<A>,
    type_of_json: &dyn Fn(&Json) -> JResult<A>,
    annot_of_json: &dyn Fn(&[Json]) -> JResult<An>,
    j: &Json,
) -> JResult<Link<A, An>> {
    match j {
        Json::String(s) if s == "ANY_FREE" => Ok(Link::AnyFree),
        Json::String(s) if s == "FREE" => Ok(Link::LnkFree),
        Json::List(l) if l.len() == 2 => {
            let x = type_of_json(&l[1])?;
            let p = port_of_json(&x, &l[0])?;
            Ok(Link::LnkType(p, x))
        }
        Json::Null => Ok(Link::LnkAny),
        Json::String(s) if s == "SOME" => Ok(Link::LnkSome),
        Json::List(l) if !l.is_empty() && l.len() != 2 => match &l[0] {
            Json::Int(i) => Ok(Link::LnkValue(*i, annot_of_json(&l[1..])?)),
            _ => Err(type_error("Uncorrect link", j)),
        },
        x => Err(type_error("Uncorrect link", x)),
    }
}

/// `LKappa.string_guard_option_to_json ~filenames`.
pub fn string_guard_option_to_json(files: &[String], g: &Option<Guard<String>>) -> Json {
    of_option(g, |g| formula_to_json(&|x| yojson_of_annoted(files, x, |s: &String| Json::str(s.as_str())), g))
}

/// `LKappa.string_guard_option_of_json ~filenames`.
pub fn string_guard_option_of_json(filenames: &[Rc<str>], j: &Json) -> JResult<Option<Guard<String>>> {
    let string_of_json = |x: &Json| match x {
        Json::String(s) => Ok(s.clone()),
        x => Err(type_error("Not a correct string", x)),
    };
    to_option(j, |j| formula_of_json(&|x| annoted_of_yojson(filenames, x, string_of_json), j))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kappa_ds::json_read::to_string;
    use kappa_ds::loc::Loc;

    #[test]
    fn link_roundtrip() {
        let pt = |_: &String, p: &String| Json::str(p.as_str());
        let ty = |a: &String| Json::str(a.as_str());
        let an = |_: &()| Vec::new();
        let pr = |_: &String, j: &Json| to_string(j);
        let ar = |_: &[Json]| Ok(());
        for l in [
            Link::AnyFree,
            Link::LnkValue(3, ()),
            Link::LnkFree,
            Link::LnkAny,
            Link::LnkSome,
            Link::LnkType("p".to_string(), "A".to_string()),
        ] {
            let j = link_to_json(&pt, &ty, &an, &l);
            assert_eq!(link_of_json(&pr, &to_string, &ar, &j).unwrap(), l);
        }
    }

    #[test]
    fn guard_roundtrip() {
        let g: Option<Guard<String>> =
            Some(Formula::And(Box::new(Formula::P(("@rule-1".into(), Loc::dummy()))), Box::new(Formula::True)));
        let j = string_guard_option_to_json(&[], &g);
        assert_eq!(string_guard_option_of_json(&[], &j).unwrap(), g);
        assert_eq!(string_guard_option_to_json(&[], &None), Json::Null);
    }
}
