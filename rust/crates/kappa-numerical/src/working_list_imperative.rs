//! Port of numerical_domains/working_list_imperative.ml: a FIFO queue
//! without duplicates (the OCaml membership `Hashtbl` is not iterated, so
//! a `HashSet` gives the same behaviour).
//!
//! Not ported (unreachable from KaSa): `clean` (an infinite loop in
//! OCaml: `pop` never raises), `not_empty`, `exists`, `_wmap`.

use std::collections::{HashSet, VecDeque};
use std::hash::Hash;

#[derive(Debug, Clone)]
pub struct WorkingList<T: Eq + Hash + Clone> {
    indice: i64,
    queue: VecDeque<T>,
    set: HashSet<T>,
}

impl<T: Eq + Hash + Clone> WorkingList<T> {
    pub fn make(n: i64) -> Self {
        WorkingList { indice: n, queue: VecDeque::new(), set: HashSet::new() }
    }

    pub fn indice(&self) -> i64 {
        self.indice
    }

    pub fn push(&mut self, a: T) {
        if !self.set.contains(&a) {
            self.queue.push_back(a.clone());
            self.set.insert(a);
        }
    }

    pub fn pop(&mut self) -> Option<T> {
        let k = self.queue.pop_front()?;
        self.set.remove(&k);
        Some(k)
    }

    /// `list`: the queue in reverse order
    pub fn list(&self) -> Vec<T> {
        self.queue.iter().rev().cloned().collect()
    }

    pub fn member(&self, x: &T) -> bool {
        self.set.contains(x)
    }

    /// `copy`: a fresh list (`make indice`) with the same pushes
    pub fn copy(&self) -> Self {
        self.clone()
    }
}
