//! Port of counting_algebrae.ml: the two algebras the engine counts in
//! (`Explicit_enumeration`: a regular formula of the species with its
//! cardinal; `Counting`: the cardinal only).

use super::int_inf::{self, IntInf};
use super::LinearCombination;

/// `Enumeration` (bricks and puzzle holes are ints)
pub trait Enumeration {
    type Set: Clone;
    fn size_of_abstract_species_set(s: &Self::Set) -> IntInf;
    fn promote(l: &LinearCombination<i64>) -> Self::Set;
    fn combine(a: &Self::Set, b: i64, c: i64, d: &Self::Set) -> Self::Set;
    fn sum(a: &Self::Set, b: &Self::Set) -> Self::Set;
    fn square(a: &Self::Set) -> Self::Set;
    fn print(out: &mut dyn FnMut(&str), print_hole: &dyn Fn(&mut dyn FnMut(&str), i64), s: &Self::Set);
    fn print_short(out: &mut dyn FnMut(&str), print_hole: &dyn Fn(&mut dyn FnMut(&str), i64), s: &Self::Set);
    fn nil() -> Self::Set;
    fn infinity() -> Self::Set;
}

/// `Explicit_enumeration.regular_formula`
#[derive(Debug, Clone, PartialEq)]
pub enum RegularFormula {
    Nil,
    Brick(i64),
    Sum(Box<RegularFormula>, Box<RegularFormula>),
    Product(Box<RegularFormula>, i64, i64, Box<RegularFormula>),
    Square(Box<RegularFormula>),
    Infinity,
}

/// `Explicit_enumeration.abstract_species_set`. `is_nil`: the value is the
/// constant `nil` itself (`sum` tests `a == nil` physically)
#[derive(Debug, Clone)]
pub struct ExplicitSet {
    pub regular_formula: RegularFormula,
    pub cardinal: IntInf,
    is_nil: bool,
}

pub struct ExplicitEnumeration;

fn print_regular_formula(out: &mut dyn FnMut(&str), print_hole: &dyn Fn(&mut dyn FnMut(&str), i64), f: &RegularFormula) {
    fn aux(out: &mut dyn FnMut(&str), ph: &dyn Fn(&mut dyn FnMut(&str), i64), f: &RegularFormula) {
        match f {
            RegularFormula::Nil => out("0"),
            RegularFormula::Brick(b) => out(&b.to_string()),
            RegularFormula::Sum(a, b) => {
                aux_sum(out, ph, a);
                out("+");
                aux_sum(out, ph, b);
            }
            RegularFormula::Product(a, b, c, d) => {
                aux_in_paren(out, ph, a);
                out(":");
                ph(out, *b);
                out("-");
                ph(out, *c);
                out(":");
                aux_in_paren(out, ph, d);
            }
            RegularFormula::Square(a) => {
                aux_in_paren(out, ph, a);
                out("^2");
            }
            RegularFormula::Infinity => out("+oo"),
        }
    }
    fn aux_in_paren(out: &mut dyn FnMut(&str), ph: &dyn Fn(&mut dyn FnMut(&str), i64), f: &RegularFormula) {
        match f {
            RegularFormula::Brick(_) | RegularFormula::Nil => aux(out, ph, f),
            _ => {
                out("(");
                aux(out, ph, f);
                out(")");
            }
        }
    }
    fn aux_sum(out: &mut dyn FnMut(&str), ph: &dyn Fn(&mut dyn FnMut(&str), i64), f: &RegularFormula) {
        match f {
            RegularFormula::Nil | RegularFormula::Brick(_) | RegularFormula::Sum(..) => aux(out, ph, f),
            _ => aux_in_paren(out, ph, f),
        }
    }
    aux(out, print_hole, f)
}

impl Enumeration for ExplicitEnumeration {
    type Set = ExplicitSet;

    fn size_of_abstract_species_set(s: &ExplicitSet) -> IntInf {
        s.cardinal.clone()
    }

    fn promote(l: &LinearCombination<i64>) -> ExplicitSet {
        let (regular_formula, cardinal) = match l.split_first() {
            None => (RegularFormula::Nil, int_inf::BI_ZERO),
            Some(((n, t), q)) => q.iter().fold((RegularFormula::Brick(*t), int_inf::bi_of_int(*n)), |(re, c), (n, b)| {
                (RegularFormula::Sum(Box::new(RegularFormula::Brick(*b)), Box::new(re)), int_inf::bi_add(&int_inf::bi_of_int(*n), &c))
            }),
        };
        ExplicitSet { regular_formula, cardinal, is_nil: false }
    }

    fn combine(a: &ExplicitSet, b: i64, c: i64, d: &ExplicitSet) -> ExplicitSet {
        ExplicitSet {
            regular_formula: RegularFormula::Product(
                Box::new(a.regular_formula.clone()),
                b,
                c,
                Box::new(d.regular_formula.clone()),
            ),
            cardinal: int_inf::bi_mult(&a.cardinal, &d.cardinal),
            is_nil: false,
        }
    }

    fn sum(a: &ExplicitSet, b: &ExplicitSet) -> ExplicitSet {
        if a.is_nil {
            b.clone()
        } else if b.is_nil {
            a.clone()
        } else {
            ExplicitSet {
                regular_formula: RegularFormula::Sum(Box::new(a.regular_formula.clone()), Box::new(b.regular_formula.clone())),
                cardinal: int_inf::bi_add(&a.cardinal, &b.cardinal),
                is_nil: false,
            }
        }
    }

    fn square(a: &ExplicitSet) -> ExplicitSet {
        ExplicitSet {
            regular_formula: RegularFormula::Square(Box::new(a.regular_formula.clone())),
            cardinal: int_inf::bi_n_n_plus_1_divided_by_2(&a.cardinal),
            is_nil: false,
        }
    }

    fn print(out: &mut dyn FnMut(&str), print_hole: &dyn Fn(&mut dyn FnMut(&str), i64), s: &ExplicitSet) {
        print_regular_formula(out, print_hole, &s.regular_formula);
        out(&format!("\n\n There are {} chemical species.\n", int_inf::bi_string_of(&s.cardinal)));
    }

    fn print_short(out: &mut dyn FnMut(&str), print_hole: &dyn Fn(&mut dyn FnMut(&str), i64), s: &ExplicitSet) {
        print_regular_formula(out, print_hole, &s.regular_formula);
        out(&format!("({})\n", int_inf::bi_string_of(&s.cardinal)));
    }

    fn nil() -> ExplicitSet {
        ExplicitSet { regular_formula: RegularFormula::Nil, cardinal: int_inf::BI_ZERO, is_nil: true }
    }

    fn infinity() -> ExplicitSet {
        ExplicitSet { regular_formula: RegularFormula::Infinity, cardinal: int_inf::INFTY, is_nil: false }
    }
}

/// `Counting`: the cardinals only
pub struct Counting;

impl Enumeration for Counting {
    type Set = IntInf;

    fn size_of_abstract_species_set(s: &IntInf) -> IntInf {
        s.clone()
    }

    fn promote(l: &LinearCombination<i64>) -> IntInf {
        l.iter().fold(int_inf::BI_ZERO, |c, (n, _)| int_inf::bi_add(&int_inf::bi_of_int(*n), &c))
    }

    fn combine(a: &IntInf, _b: i64, _c: i64, d: &IntInf) -> IntInf {
        int_inf::bi_mult(a, d)
    }

    fn sum(a: &IntInf, b: &IntInf) -> IntInf {
        int_inf::bi_add(a, b)
    }

    fn square(a: &IntInf) -> IntInf {
        int_inf::bi_n_n_plus_1_divided_by_2(a)
    }

    fn print(out: &mut dyn FnMut(&str), _print_hole: &dyn Fn(&mut dyn FnMut(&str), i64), s: &IntInf) {
        out(&format!("\n\n There are {} chemical species.\n", int_inf::bi_string_of(s)));
    }

    fn print_short(out: &mut dyn FnMut(&str), print_hole: &dyn Fn(&mut dyn FnMut(&str), i64), s: &IntInf) {
        Self::print(out, print_hole, s)
    }

    fn nil() -> IntInf {
        int_inf::BI_ZERO
    }

    fn infinity() -> IntInf {
        int_inf::INFTY
    }
}
