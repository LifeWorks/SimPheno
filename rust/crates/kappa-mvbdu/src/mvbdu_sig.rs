//! Port of mvbdu_sig.ml: multi-valued BDUs (`bool` leaves only; that is
//! the one instance KaSa uses).
//!
//! An `mvbdu` is a hash-consed node `{id; value}`: [`Mvbdu`] is an `Rc`, so
//! OCaml's physical equality `==` is [`Rc::ptr_eq`] ([`crate::mvbdu_core::mvbdu_equal`]).

use std::cmp::Ordering;
use std::rc::Rc;

/// `variable = int`
pub type Variable = i64;
/// `upper_bound = int`
pub type UpperBound = i64;
/// `hash_key = int`
pub type HashKey = i64;

/// `bool mvbdu = {id; value}`
pub type Mvbdu = Rc<MvbduNode>;

#[derive(Debug)]
pub struct MvbduNode {
    pub id: HashKey,
    pub value: Cell,
}

/// `(bool mvbdu, bool) precell`
#[derive(Debug, Clone)]
pub struct Precell {
    pub variable: Variable,
    pub upper_bound: UpperBound,
    pub branch_true: Mvbdu,
    pub branch_false: Mvbdu,
}

/// `bool cell = Leaf of bool | Node of precell`
#[derive(Debug, Clone)]
pub enum Cell {
    Leaf(bool),
    Node(Precell),
}

/// `bool skeleton`: the cell with the sons replaced by their ids. The
/// derived order is OCaml's `compare` (`Leaf _` < `Node _`, the record
/// fields in declaration order).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skeleton {
    Leaf(bool),
    Node {
        variable: Variable,
        upper_bound: UpperBound,
        branch_true: HashKey,
        branch_false: HashKey,
    },
}

/// OCaml's polymorphic `compare` on two mvbdus (physically equal values
/// are equal without being visited, as `compare_val` does)
pub fn compare_mvbdu(a: &Mvbdu, b: &Mvbdu) -> Ordering {
    if Rc::ptr_eq(a, b) {
        return Ordering::Equal;
    }
    a.id.cmp(&b.id)
        .then_with(|| compare_cell(&a.value, &b.value))
}

/// OCaml's polymorphic `compare` on two cells
pub fn compare_cell(a: &Cell, b: &Cell) -> Ordering {
    match (a, b) {
        (Cell::Leaf(x), Cell::Leaf(y)) => x.cmp(y),
        (Cell::Leaf(_), Cell::Node(_)) => Ordering::Less,
        (Cell::Node(_), Cell::Leaf(_)) => Ordering::Greater,
        (Cell::Node(x), Cell::Node(y)) => x
            .variable
            .cmp(&y.variable)
            .then(x.upper_bound.cmp(&y.upper_bound))
            .then_with(|| compare_mvbdu(&x.branch_true, &y.branch_true))
            .then_with(|| compare_mvbdu(&x.branch_false, &y.branch_false)),
    }
}

/// `compare` as an int (`-1`, `0`, `1`)
pub fn compare_cell_int(a: &Cell, b: &Cell) -> i64 {
    match compare_cell(a, b) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

impl kappa_toolset::dictionary::PhysEq for Cell {
    /// a freshly built cell is never physically equal to a stored one
    /// (both paths of `allocate` give the same result when they are equal)
    fn phys_eq(&self, _other: &Self) -> bool {
        false
    }
}
