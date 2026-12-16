//! A persistent (immutable, shared-tail) cons list: OCaml's `'a list` where
//! old versions stay in use after a `x :: l`, and physical equality of the
//! records holding them is observable.

use std::rc::Rc;

#[derive(Debug)]
struct Node<T> {
    head: T,
    tail: PList<T>,
}

/// `'a list`
#[derive(Debug)]
pub struct PList<T>(Option<Rc<Node<T>>>);

impl<T> Clone for PList<T> {
    fn clone(&self) -> Self {
        PList(self.0.clone())
    }
}

impl<T> Default for PList<T> {
    fn default() -> Self {
        PList(None)
    }
}

impl<T> PList<T> {
    /// `[]`
    pub fn new() -> Self {
        PList(None)
    }

    /// `x :: l`
    pub fn cons(&self, x: T) -> Self {
        PList(Some(Rc::new(Node { head: x, tail: self.clone() })))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn head(&self) -> Option<&T> {
        self.0.as_deref().map(|n| &n.head)
    }

    pub fn tail(&self) -> Option<&PList<T>> {
        self.0.as_deref().map(|n| &n.tail)
    }

    /// Elements from the head
    pub fn iter(&self) -> Iter<'_, T> {
        Iter(self.0.as_deref())
    }

    pub fn len(&self) -> usize {
        self.iter().count()
    }

    /// Same list (physical equality)
    pub fn ptr_eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl<T: Clone> PList<T> {
    /// The elements from the head
    pub fn to_vec(&self) -> Vec<T> {
        self.iter().cloned().collect()
    }

    /// The list with the elements of `v` (`v[0]` at the head)
    pub fn of_slice(v: &[T]) -> Self {
        let mut l = PList::new();
        for x in v.iter().rev() {
            l = l.cons(x.clone());
        }
        l
    }
}

impl<T> Drop for PList<T> {
    fn drop(&mut self) {
        // iterative drop: long lists must not overflow the stack
        let mut cur = self.0.take();
        while let Some(rc) = cur {
            match Rc::try_unwrap(rc) {
                Ok(mut node) => cur = node.tail.0.take(),
                Err(_) => break,
            }
        }
    }
}

pub struct Iter<'a, T>(Option<&'a Node<T>>);

impl<T> Iter<'_, T> {
    /// The iterator over `[]`
    pub fn empty() -> Self {
        Iter(None)
    }
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        let n = self.0?;
        self.0 = n.tail.0.as_deref();
        Some(&n.head)
    }
}

impl<'a, T> IntoIterator for &'a PList<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Iter<'a, T> {
        self.iter()
    }
}
