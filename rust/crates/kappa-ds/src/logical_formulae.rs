//! Port of `Logical_formulae` (dataStructures/logical_formulae.ml): the
//! formula type, `simplify` and the JSON (de)serialisers.

use crate::json::Json;
use crate::json_read::{assoc, type_error, JResult};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Formula<A> {
    P(A),
    Not(Box<Formula<A>>),
    Imply(Box<Formula<A>>, Box<Formula<A>>),
    And(Box<Formula<A>>, Box<Formula<A>>),
    Or(Box<Formula<A>>, Box<Formula<A>>),
    False,
    True,
}

use Formula::*;

/// `op x y = x = NOT y || y = NOT x`.
fn op<A: PartialEq>(x: &Formula<A>, y: &Formula<A>) -> bool {
    matches!(y, Not(y1) if **y1 == *x) || matches!(x, Not(x1) if **x1 == *y)
}

/// `Logical_formulae.simplify`.
pub fn simplify<A: PartialEq + Clone>(f: &Formula<A>) -> Formula<A> {
    match f {
        Not(x) => match simplify(x) {
            Not(x) => *x,
            True => False,
            False => True,
            x => Not(Box::new(x)),
        },
        Imply(x, y) => simplify(&Or(Box::new(Not(x.clone())), y.clone())),
        Or(x, y) => {
            let x = simplify(x);
            let y = simplify(y);
            match (&x, &y) {
                (True, _) | (_, True) => True,
                (False, _) => y,
                (_, False) => x,
                (_, And(a, z)) if op(&x, a) => Or(Box::new(x.clone()), z.clone()),
                (And(a, z), _) if op(&y, a) => Or(Box::new(y.clone()), z.clone()),
                (_, And(z, a)) if op(&x, a) => Or(Box::new(x.clone()), z.clone()),
                (And(z, a), _) if op(&y, a) => Or(Box::new(y.clone()), z.clone()),
                _ => Or(Box::new(x), Box::new(y)),
            }
        }
        And(x, y) => {
            let x = simplify(x);
            let y = simplify(y);
            match (&x, &y) {
                (False, _) | (_, False) => False,
                (True, _) => y,
                (_, True) => x,
                (_, Or(a, z)) if op(&x, a) => And(Box::new(x.clone()), z.clone()),
                (Or(a, z), _) if op(&y, a) => And(Box::new(y.clone()), z.clone()),
                (_, Or(z, a)) if op(&x, a) => And(Box::new(x.clone()), z.clone()),
                (Or(z, a), _) if op(&y, a) => And(Box::new(y.clone()), z.clone()),
                _ => And(Box::new(x), Box::new(y)),
            }
        }
        True | False | P(_) => f.clone(),
    }
}

/// `Logical_formulae.formula_to_json`.
pub fn formula_to_json<A>(value_to_json: &dyn Fn(&A) -> Json, g: &Formula<A>) -> Json {
    let ty = |s: &str| ("type", Json::str(s));
    let bin = |s: &str, a: &Formula<A>, b: &Formula<A>| {
        Json::assoc(vec![
            ty(s),
            ("left", formula_to_json(value_to_json, a)),
            ("right", formula_to_json(value_to_json, b)),
        ])
    };
    match g {
        True => Json::assoc(vec![ty("True")]),
        False => Json::assoc(vec![ty("False")]),
        P(v) => Json::assoc(vec![ty("Param"), ("value", value_to_json(v))]),
        Not(g1) => Json::assoc(vec![ty("Not"), ("guard", formula_to_json(value_to_json, g1))]),
        And(a, b) => bin("And", a, b),
        Or(a, b) => bin("Or", a, b),
        Imply(a, b) => bin("Imply", a, b),
    }
}

/// `Logical_formulae.formula_of_json`. OCaml wraps *every* exception of the
/// body into `Type_error ("Incorrect guard", json)`.
pub fn formula_of_json<A>(value_of_json: &dyn Fn(&Json) -> JResult<A>, json: &Json) -> JResult<Formula<A>> {
    let bad = || type_error("Incorrect guard", json);
    let Json::Assoc(fields) = json else { return Err(bad()) };
    let get = |k: &str| assoc(fields, k).ok_or_else(bad);
    let sub = |k: &str| -> JResult<Box<Formula<A>>> {
        formula_of_json(value_of_json, get(k)?).map(Box::new).map_err(|_| bad())
    };
    match get("type")? {
        Json::String(s) => match s.as_str() {
            "True" => Ok(True),
            "False" => Ok(False),
            "Param" => value_of_json(get("value")?).map(P).map_err(|_| bad()),
            "Not" => Ok(Not(sub("guard")?)),
            "And" => Ok(And(sub("left")?, sub("right")?)),
            "Or" => Ok(Or(sub("left")?, sub("right")?)),
            "Imply" => Ok(Imply(sub("left")?, sub("right")?)),
            _ => Err(bad()),
        },
        _ => Err(bad()),
    }
}

/// `Logical_formulae.print_formula acc f_print_string formula` (Phase 8c)
pub fn print_formula<A, Acc>(acc: Acc, f_print_string: &mut dyn FnMut(&str, Acc) -> Acc, p: &mut dyn FnMut(&A, Acc) -> Acc, formula: &Formula<A>) -> Acc {
    // `P x -> f_print_string x acc`: the atom printer is `p`
    #[derive(Clone, Copy)]
    enum Scheme {
        Other,
        Or,
        And,
    }
    fn arg<A, Acc>(
        acc: Acc,
        fs: &mut dyn FnMut(&str, Acc) -> Acc,
        p: &mut dyn FnMut(&A, Acc) -> Acc,
        scheme: Scheme,
        f: &Formula<A>,
    ) -> Acc {
        match (f, scheme) {
            (P(_) | True | False, _) | (Or(_, _), Scheme::Or) | (And(_, _), Scheme::And) => go(acc, fs, p, f),
            _ => {
                let acc = fs("(", acc);
                let acc = go(acc, fs, p, f);
                fs(")", acc)
            }
        }
    }
    fn go<A, Acc>(acc: Acc, fs: &mut dyn FnMut(&str, Acc) -> Acc, p: &mut dyn FnMut(&A, Acc) -> Acc, f: &Formula<A>) -> Acc {
        match f {
            P(x) => p(x, acc),
            Not(x) => {
                let acc = fs(".not.", acc);
                arg(acc, fs, p, Scheme::Other, x)
            }
            Or(x1, x2) => {
                let acc = arg(acc, fs, p, Scheme::Or, x1);
                let acc = fs(".or.", acc);
                arg(acc, fs, p, Scheme::Or, x2)
            }
            And(x1, x2) => {
                let acc = arg(acc, fs, p, Scheme::And, x1);
                let acc = fs(".and.", acc);
                arg(acc, fs, p, Scheme::And, x2)
            }
            Imply(x1, x2) => {
                let acc = arg(acc, fs, p, Scheme::Other, x1);
                let acc = fs("=>", acc);
                arg(acc, fs, p, Scheme::Other, x2)
            }
            True => fs(".T.", acc),
            False => fs(".F.", acc),
        }
    }
    go(acc, f_print_string, p, formula)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json_read::to_string;

    #[test]
    fn json_roundtrip() {
        let f: Formula<String> = And(
            Box::new(P("a".into())),
            Box::new(Or(Box::new(Not(Box::new(True))), Box::new(Imply(Box::new(False), Box::new(P("b".into())))))),
        );
        let j = formula_to_json(&|s: &String| Json::str(s.as_str()), &f);
        assert_eq!(formula_of_json(&to_string, &j).unwrap(), f);
        assert!(formula_of_json(&to_string, &Json::Null).is_err());
    }

    #[test]
    fn simplify_basic() {
        let p = || P(1);
        assert_eq!(simplify(&Not(Box::new(Not(Box::new(p()))))), p());
        assert_eq!(simplify(&Imply(Box::new(True), Box::new(p()))), p());
        assert_eq!(simplify(&And(Box::new(p()), Box::new(False))), False);
        // x \/ (not x /\ z) -> x \/ z
        let f = Or(Box::new(p()), Box::new(And(Box::new(Not(Box::new(p()))), Box::new(P(2)))));
        assert_eq!(simplify(&f), Or(Box::new(p()), Box::new(P(2))));
    }
}
