//! Port of core/dataStructures/hashed_list.ml (`Hashed_list.Make`):
//! hash-consing of lists. A hashed list is an `int` (`0` = the empty
//! list); elements get ids from 1 in order of first appearance, lists get
//! ids from 1 in order of first construction (tail first).
//!
//! OCaml's `cache` is a record whose `cons` table is a mutable
//! `DynArray` shared by every copy; all callers thread the cache
//! linearly, so it is a plain mutable struct here.

use ocaml_compat::format::Formatter;
use kappa_ds::fxhash::FxHashMap;
use std::hash::Hash;

pub type HashedList = usize;

/// `empty`
pub const EMPTY: HashedList = 0;

#[derive(Debug, Clone)]
pub struct Cache<A: Ord + Hash> {
    dictionary: FxHashMap<A, usize>,
    next_elt_id: usize,
    /// per element id, per tail list id: the list id (0: none; list ids
    /// start at 1)
    cons: Vec<Vec<u32>>,
    next_list_id: HashedList,
}

impl<A: Ord + Hash + Clone> Default for Cache<A> {
    fn default() -> Self {
        Self::init()
    }
}

impl<A: Ord + Hash + Clone> Cache<A> {
    /// `init ()`
    pub fn init() -> Self {
        Cache { dictionary: FxHashMap::default(), next_elt_id: 1, cons: Vec::new(), next_list_id: 1 }
    }

    fn hash_elt(&mut self, elt: &A) -> usize {
        if let Some(i) = self.dictionary.get(elt) {
            return *i;
        }
        let id = self.next_elt_id;
        self.next_elt_id += 1;
        self.dictionary.insert(elt.clone(), id);
        id
    }

    /// `cons cache head tail`
    pub fn cons(&mut self, head: &A, tail: HashedList) -> HashedList {
        let hash_head = self.hash_elt(head);
        if self.cons.len() <= hash_head {
            self.cons.resize_with(hash_head + 1, Vec::new);
        }
        let subtab = &mut self.cons[hash_head];
        if let Some(&h) = subtab.get(tail) {
            if h != 0 {
                return h as HashedList;
            }
        }
        if subtab.len() <= tail {
            subtab.resize(tail + 1, 0);
        }
        let h = self.next_list_id;
        subtab[tail] = h as u32;
        self.next_list_id += 1;
        h
    }

    /// `hash cache list` (tail first)
    pub fn hash(&mut self, list: &[A]) -> HashedList {
        let mut t = EMPTY;
        for h in list.iter().rev() {
            t = self.cons(h, t);
        }
        t
    }

    /// `print_cache` with `A.print`
    pub fn print_cache(&self, f: &mut Formatter, pr: &dyn Fn(&mut Formatter, &A)) {
        f.print_string(format!(
            "Cache\n next_fresh_list_id: {}; next_fresh_elt_id: {}\n",
            self.next_list_id, self.next_elt_id
        ));
        let mut dic: Vec<(&A, &usize)> = self.dictionary.iter().collect();
        dic.sort();
        for (a, i) in dic {
            f.print_string("DIC:");
            pr(f, a);
            f.print_string(format!(":{i}\n"));
        }
        for (a, opt) in self.cons.iter().enumerate() {
            for (b, k) in opt.iter().enumerate() {
                if *k != 0 {
                    f.print_string(format!("({a},{b})->{k} \n"));
                }
            }
        }
    }
}
