//! Port of core/dataStructures/cache.ml (`Cache.Cache (O)`), the part
//! `Blackboard_generation` uses: `create`, `add`, `last`, `fold`, `iter`.
//!
//! Faithfulness points:
//! - A finite cache keeps its ring buffer in an OCaml array that is
//!   mutated in place and shared by every copy of the record (`{t with
//!   ..}`): here an `Rc<RefCell<Vec<_>>>`, so old versions see the writes
//!   of newer ones exactly as in OCaml.
//! - `fold`/`iter` go over the bag (a `SetMap` set) in increasing order.
//! - `create (Some n)` with `n < 0` raises `Invalid_argument "Array.make"`;
//!   with `n = 0` the first `add` of a new key raises
//!   `Invalid_argument "index out of bounds"` (the ring index is 1).
//!   (`Parameter.cache_size` is always `None` in KaStor.)

use kappa_ds::set::Set;
use kappa_logging::exn::Exn;
use std::cell::RefCell;
use std::rc::Rc;

/// `finite_cache`
#[derive(Debug, Clone)]
pub struct FiniteCache<T> {
    size: i64,
    offset: i64,
    cache: Rc<RefCell<Vec<Option<T>>>>,
    bag: Set<T>,
    last: Option<T>,
}

/// `t`
#[derive(Debug, Clone)]
pub enum Cache<T> {
    Finite(FiniteCache<T>),
    Infinite { inf_bag: Set<T>, last: Option<T> },
}

impl<T: Ord + Clone> FiniteCache<T> {
    fn create_finite(n: i64) -> Result<Self, Exn> {
        let len = usize::try_from(n).map_err(|_| Exn::InvalidArgument("Array.make".into()))?;
        Ok(FiniteCache { size: n, offset: 0, cache: Rc::new(RefCell::new(vec![None; len])), bag: Set::empty(), last: None })
    }

    fn next(mut self) -> Self {
        if self.offset == self.size - 1 {
            self.offset = 0
        } else {
            self.offset += 1
        }
        self
    }

    fn add_finite(&self, key: T) -> Result<Self, Exn> {
        let mut t = FiniteCache { last: Some(key.clone()), ..self.clone() };
        if t.bag.mem(&key) {
            return Ok(t);
        }
        t.bag = t.bag.add(key.clone());
        let mut t = t.next();
        let idx = usize::try_from(t.offset).ok().filter(|&i| i < t.cache.borrow().len());
        let idx = idx.ok_or_else(|| Exn::InvalidArgument("index out of bounds".into()))?;
        let overwritten = t.cache.borrow()[idx].clone();
        if let Some(v) = overwritten {
            t.bag = t.bag.remove(&v)
        }
        t.cache.borrow_mut()[idx] = Some(key);
        Ok(t)
    }
}

impl<T: Ord + Clone> Cache<T> {
    /// `create size`
    pub fn create(size: Option<i64>) -> Result<Self, Exn> {
        match size {
            None => Ok(Cache::Infinite { inf_bag: Set::empty(), last: None }),
            Some(a) => Ok(Cache::Finite(FiniteCache::create_finite(a)?)),
        }
    }

    /// `last`
    pub fn last(&self) -> Option<&T> {
        match self {
            Cache::Finite(t) => t.last.as_ref(),
            Cache::Infinite { last, .. } => last.as_ref(),
        }
    }

    /// `add key t`
    pub fn add(&self, key: T) -> Result<Self, Exn> {
        match self {
            Cache::Finite(t) => Ok(Cache::Finite(t.add_finite(key)?)),
            Cache::Infinite { inf_bag, .. } => Ok(Cache::Infinite { inf_bag: inf_bag.add(key.clone()), last: Some(key) }),
        }
    }

    fn bag(&self) -> &Set<T> {
        match self {
            Cache::Finite(t) => &t.bag,
            Cache::Infinite { inf_bag, .. } => inf_bag,
        }
    }

    /// `fold f t a` (increasing order)
    pub fn fold<A>(&self, f: impl FnMut(&T, A) -> A, a: A) -> A {
        self.bag().fold(f, a)
    }

    /// `iter f t` (increasing order)
    pub fn iter(&self, mut f: impl FnMut(&T)) {
        self.bag().iter_in_order(&mut |x| f(x))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    fn elems(c: &Cache<i64>) -> Vec<i64> {
        c.fold(
            |x, mut v: Vec<i64>| {
                v.push(*x);
                v
            },
            Vec::new(),
        )
    }

    #[test]
    fn finite_ring() {
        let c = Cache::create(Some(2)).unwrap();
        let c = c.add(5).unwrap().add(3).unwrap();
        assert_eq!(elems(&c), vec![3, 5]);
        let c = c.add(5).unwrap();
        assert_eq!(c.last(), Some(&5));
        let c = c.add(9).unwrap();
        // offsets: 5 -> 1, 3 -> 0, 9 -> 1 (overwrites 5)
        assert_eq!(elems(&c), vec![3, 9]);
        assert!(Cache::<i64>::create(Some(-1)).is_err());
        assert!(Cache::<i64>::create(Some(0)).unwrap().add(1).is_err());
        let i = Cache::create(None).unwrap().add(4).unwrap().add(1).unwrap();
        assert_eq!(elems(&i), vec![1, 4]);
        assert_eq!(i.last(), Some(&1));
    }
}
