//! Port of `IntCollection` (determinism item D4): an imperative int set with
//! O(1) uniform random pick. The *positions* in the bag are observable through
//! `random` and `fold`, so `remove` reproduces OCaml's swap-with-last.
//! The OCaml `Hashtbl` is only used for lookups (never iterated), so a Rust
//! `HashMap` (with the deterministic [`crate::fxhash`] hasher) is safe here.

use ocaml_compat::random::{RandomError, State};
use crate::fxhash::{map_with_capacity, FxHashMap};

#[derive(Debug, Clone, Default)]
pub struct IntCollection {
    bag: Vec<i64>,
    dict: FxHashMap<i64, usize>,
}

impl IntCollection {
    pub fn create(size_hint: usize) -> Self {
        IntCollection { bag: Vec::with_capacity(size_hint), dict: map_with_capacity(size_hint) }
    }

    pub fn is_empty(&self) -> bool {
        self.bag.is_empty()
    }

    pub fn size(&self) -> usize {
        self.bag.len()
    }

    pub fn mem(&self, x: i64) -> bool {
        self.dict.contains_key(&x)
    }

    pub fn add(&mut self, x: i64) {
        if !self.dict.contains_key(&x) {
            self.dict.insert(x, self.bag.len());
            self.bag.push(x);
        }
    }

    pub fn remove(&mut self, x: i64) {
        if let Some(pos) = self.dict.remove(&x) {
            let last_pos = self.bag.len() - 1;
            if pos < last_pos {
                let last = self.bag[last_pos];
                self.dict.insert(last, pos);
                self.bag[pos] = last;
            }
            self.bag.pop();
        }
    }

    /// `Random.State.int rs size`, then the element at that position.
    pub fn random(&self, rs: &mut State) -> Result<Option<i64>, RandomError> {
        if self.bag.is_empty() {
            return Ok(None);
        }
        let i = rs.int(self.bag.len() as i64)?;
        Ok(Some(self.bag[i as usize]))
    }

    /// OCaml `fold` goes through `Tools.recti`: positions size-1 down to 0.
    pub fn fold<A>(&self, acc: A, mut f: impl FnMut(i64, A) -> A) -> A {
        self.bag.iter().rev().fold(acc, |a, x| f(*x, a))
    }

    /// Elements in bag order (position 0 first).
    pub fn as_slice(&self) -> &[i64] {
        &self.bag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_remove_and_reverse_fold() {
        let mut c = IntCollection::create(4);
        for x in [10, 20, 30, 40] {
            c.add(x);
        }
        c.add(20);
        c.remove(20);
        assert_eq!(c.as_slice(), &[10, 40, 30]);
        assert_eq!(c.fold(Vec::new(), |x, mut v| { v.push(x); v }), vec![30, 40, 10]);
        c.remove(99);
        assert_eq!(c.size(), 3);
        assert!(c.mem(40) && !c.mem(20));
    }
}
