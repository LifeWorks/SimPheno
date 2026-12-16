//! `SRc`: a reference-counted pointer like `std::rc::Rc` without the weak
//! count (one word less per allocation). The nodes of the persistent trees
//! (`Set`, `Map`, `ValMap`) are its only users: they are many (OCaml's own
//! nodes are 6-7 words) and never need weak references.

use std::cell::Cell;
use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;
use std::ptr::NonNull;

struct Inner<T> {
    count: Cell<usize>,
    value: T,
}

pub struct SRc<T> {
    ptr: NonNull<Inner<T>>,
    _owns: PhantomData<Inner<T>>,
}

impl<T> SRc<T> {
    #[inline]
    pub fn new(value: T) -> Self {
        let b = Box::new(Inner { count: Cell::new(1), value });
        SRc { ptr: NonNull::from(Box::leak(b)), _owns: PhantomData }
    }

    /// Physical equality (`==` in OCaml).
    #[inline]
    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        a.ptr == b.ptr
    }

    #[inline]
    fn inner(&self) -> &Inner<T> {
        // SAFETY: the allocation lives as long as a pointer to it (count > 0)
        unsafe { self.ptr.as_ref() }
    }
}

impl<T> SRc<T> {
    /// The value if this is the only reference (`Rc::try_unwrap`), else
    /// the pointer back.
    #[inline]
    pub fn try_unwrap(this: Self) -> Result<T, Self> {
        if this.inner().count.get() == 1 {
            let p = this.ptr.as_ptr();
            std::mem::forget(this);
            // SAFETY: last reference (count 1, forgotten above); the
            // pointer comes from `Box::leak`
            let b = unsafe { Box::from_raw(p) };
            Ok(b.value)
        } else {
            Err(this)
        }
    }
}

impl<T> Clone for SRc<T> {
    #[inline]
    fn clone(&self) -> Self {
        let c = &self.inner().count;
        let n = c.get().wrapping_add(1);
        if n == 0 {
            std::process::abort();
        }
        c.set(n);
        SRc { ptr: self.ptr, _owns: PhantomData }
    }
}

impl<T> Drop for SRc<T> {
    #[inline]
    fn drop(&mut self) {
        let c = &self.inner().count;
        let n = c.get() - 1;
        if n == 0 {
            // SAFETY: last reference; the pointer comes from `Box::leak`
            drop(unsafe { Box::from_raw(self.ptr.as_ptr()) });
        } else {
            c.set(n);
        }
    }
}

impl<T> Deref for SRc<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        &self.inner().value
    }
}

impl<T: fmt::Debug> fmt::Debug for SRc<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_drops() {
        let a = SRc::new(vec![1, 2, 3]);
        let b = a.clone();
        assert!(SRc::ptr_eq(&a, &b));
        assert_eq!(b.len(), 3);
        drop(a);
        assert_eq!(b[2], 3);
        let c = SRc::new(vec![1, 2, 3]);
        assert!(!SRc::ptr_eq(&b, &c));
        assert_eq!(std::mem::size_of::<Option<SRc<u8>>>(), 8);
    }
}
