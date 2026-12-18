//! Port of list_sig.ml: hash-consed association lists `(variable, 'a)`.

use std::cmp::Ordering;
use std::rc::Rc;

pub use crate::mvbdu_sig::{HashKey, Variable};

/// `'a list = {id; value}`
pub type List<A> = Rc<ListNode<A>>;

#[derive(Debug)]
pub struct ListNode<A> {
    pub id: HashKey,
    pub value: ListCell<A>,
}

/// `'a cell = Empty | Cons of {variable; association; tail}`
#[derive(Debug, Clone)]
pub enum ListCell<A> {
    Empty,
    Cons {
        variable: Variable,
        association: A,
        tail: List<A>,
    },
}

/// `'a skeleton` (the tail replaced by its id); the derived order is
/// OCaml's `compare` (`Empty` < `Cons _`)
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ListSkeleton<A> {
    Empty,
    Cons {
        variable: Variable,
        association: A,
        tail: HashKey,
    },
}

/// OCaml's `compare` on two lists (physically equal values are equal)
pub fn compare_list<A: Ord>(a: &List<A>, b: &List<A>) -> Ordering {
    if Rc::ptr_eq(a, b) {
        return Ordering::Equal;
    }
    a.id.cmp(&b.id)
        .then_with(|| compare_list_cell(&a.value, &b.value))
}

/// OCaml's `compare` on two list cells
pub fn compare_list_cell<A: Ord>(a: &ListCell<A>, b: &ListCell<A>) -> Ordering {
    match (a, b) {
        (ListCell::Empty, ListCell::Empty) => Ordering::Equal,
        (ListCell::Empty, ListCell::Cons { .. }) => Ordering::Less,
        (ListCell::Cons { .. }, ListCell::Empty) => Ordering::Greater,
        (
            ListCell::Cons {
                variable: v1,
                association: a1,
                tail: t1,
            },
            ListCell::Cons {
                variable: v2,
                association: a2,
                tail: t2,
            },
        ) => v1
            .cmp(v2)
            .then_with(|| a1.cmp(a2))
            .then_with(|| compare_list(t1, t2)),
    }
}

impl<A> kappa_toolset::dictionary::PhysEq for ListCell<A> {
    fn phys_eq(&self, _other: &Self) -> bool {
        false
    }
}
