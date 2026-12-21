//! Port of `Renaming` (core/dataStructures/renaming.ml): partial injections
//! on node ids, with lazily evaluated composition.
//!
//! OCaml's `Renaming.t` is a mutable record shared by reference: `compose`
//! keeps pointers to its two arguments and `compute` caches results in place,
//! `imperative_add` mutates. [`Renaming`] is therefore an `Rc<RefCell<..>>`;
//! `clone` shares (like an OCaml value), [`Renaming::copy`] does not exist on
//! purpose.
//!
//! Faithful quirks:
//! * `empty ()` is flagged `is_identity`, and `apply` on an identity
//!   renaming returns its argument without looking (unless `debug_mode`),
//!   even for an unmapped id.
//! * `add` answers `None` iff the image is already used (the injectivity
//!   test is `dsts == dsts'`), and silently overwrites an existing mapping of
//!   `x` when not in `debug_mode` (`Clashing` otherwise).
//! * `compose` puts `special_val` (`max_int`) in the image when an image of
//!   the first renaming is unmapped by the second.
//! * Out-of-bounds reads raise `Invalid_argument "index out of bounds"`
//!   (e.g. `apply` on an id past the array), reproduced as errors.

use crate::error::{KResult, KappaError};
use crate::json::Json;
use crate::json_read::{type_error, JResult};
use crate::set::Set;
use ocaml_compat::format::Formatter;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

/// `special_val = max_int` (OCaml 63-bit).
pub const SPECIAL_VAL: usize = (1usize << 62) - 1;

#[derive(Debug)]
struct Inner {
    immediate: Vec<usize>,
    delayed: Option<(Renaming, Renaming)>,
    is_identity: bool,
    dsts: Set<usize>,
}

/// `Renaming.t` (shared, see module docs).
#[derive(Debug, Clone)]
pub struct Renaming(Rc<RefCell<Inner>>);

/// `Renaming.Undefined`
pub fn undefined() -> KappaError {
    KappaError::Exn("Renaming.Undefined".to_string())
}

/// `Renaming.Clashing`
pub fn clashing() -> KappaError {
    KappaError::Exn("Renaming.Clashing".to_string())
}

/// `Renaming.NotBijective`
pub fn not_bijective() -> KappaError {
    KappaError::Exn("Renaming.NotBijective".to_string())
}

impl Renaming {
    fn of_inner(i: Inner) -> Renaming {
        Renaming(Rc::new(RefCell::new(i)))
    }

    /// `empty ()`
    pub fn empty() -> Renaming {
        Renaming::of_inner(Inner { immediate: Vec::new(), delayed: None, is_identity: true, dsts: Set::empty() })
    }

    /// Physical equality (OCaml `==`).
    pub fn ptr_eq(&self, other: &Renaming) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// `identity l`
    pub fn identity(l: &[usize]) -> Renaming {
        let max = l.iter().fold(0, |m, &x| m.max(x));
        let mut immediate = vec![SPECIAL_VAL; max + 1];
        for &x in l {
            immediate[x] = x;
        }
        let dsts = l.iter().fold(Set::empty(), |s, &x| s.add(x));
        Renaming::of_inner(Inner { immediate, delayed: None, is_identity: true, dsts })
    }

    pub fn is_identity(&self) -> bool {
        self.0.borrow().is_identity
    }

    fn len(&self) -> usize {
        self.0.borrow().immediate.len()
    }

    /// `compute k i` (caches in place).
    fn compute(&self, k: usize) -> KResult<usize> {
        let (v, delayed) = {
            let b = self.0.borrow();
            let v = *b.immediate.get(k).ok_or_else(KappaError::index_out_of_bounds)?;
            (v, b.delayed.clone())
        };
        if v != SPECIAL_VAL {
            return Ok(v);
        }
        match delayed {
            None => Ok(SPECIAL_VAL),
            Some((x, y)) => {
                if k >= x.len() {
                    return Ok(SPECIAL_VAL);
                }
                let v1 = x.compute(k)?;
                if v1 == SPECIAL_VAL {
                    return Ok(SPECIAL_VAL);
                }
                let v2 = y.compute(v1)?;
                let o = if v2 == SPECIAL_VAL { v1 } else { v2 };
                self.0.borrow_mut().immediate[k] = o;
                Ok(o)
            }
        }
    }

    fn force(&self) -> KResult<()> {
        if self.0.borrow().delayed.is_some() {
            for k in 0..self.len() {
                self.compute(k)?;
            }
            self.0.borrow_mut().delayed = None;
        }
        Ok(())
    }

    /// `to_list` (ascending sources).
    pub fn to_list(&self) -> KResult<Vec<(usize, usize)>> {
        self.force()?;
        let b = self.0.borrow();
        Ok(b.immediate.iter().enumerate().filter(|(_, &v)| v != SPECIAL_VAL).map(|(i, &v)| (i, v)).collect())
    }

    /// `image`
    pub fn image(&self) -> Set<usize> {
        self.0.borrow().dsts.clone()
    }

    fn unsafe_functionnal_add(&self, x: usize, y: usize) -> Renaming {
        let b = self.0.borrow();
        let l = b.immediate.len().max(x + 1);
        let mut immediate = vec![SPECIAL_VAL; l];
        immediate[..b.immediate.len()].copy_from_slice(&b.immediate);
        immediate[x] = y;
        Renaming::of_inner(Inner {
            immediate,
            delayed: b.delayed.clone(),
            is_identity: b.is_identity && x == y,
            dsts: b.dsts.add(y),
        })
    }

    fn clashes(&self, debug_mode: bool, x: usize) -> bool {
        let b = self.0.borrow();
        debug_mode && x < b.immediate.len() && b.immediate[x] != SPECIAL_VAL
    }

    /// `add ~debug_mode x y i`: `None` when `y` is already in the image.
    pub fn add(&self, debug_mode: bool, x: usize, y: usize) -> KResult<Option<Renaming>> {
        if self.clashes(debug_mode, x) {
            return Err(clashing());
        }
        if self.0.borrow().dsts.mem(&y) {
            Ok(None)
        } else {
            Ok(Some(self.unsafe_functionnal_add(x, y)))
        }
    }

    fn unsafe_imperative_add(&self, x: usize, y: usize) {
        let mut b = self.0.borrow_mut();
        if x >= b.immediate.len() {
            b.immediate.resize(x + 1, SPECIAL_VAL);
        }
        b.immediate[x] = y;
        b.is_identity = b.is_identity && x == y;
        b.dsts = b.dsts.add(y);
    }

    /// `imperative_add ~debug_mode x y i`: false when `y` was already in the image.
    pub fn imperative_add(&self, debug_mode: bool, x: usize, y: usize) -> KResult<bool> {
        if self.clashes(debug_mode, x) {
            return Err(clashing());
        }
        let fresh = !self.0.borrow().dsts.mem(&y);
        self.unsafe_imperative_add(x, y);
        Ok(fresh)
    }

    /// `cyclic_permutation_from_list ~stop_at l`
    pub fn cyclic_permutation_from_list(stop_at: usize, l: &[usize]) -> KResult<Renaming> {
        let Some((&h, t)) = l.split_first() else {
            return Err(KappaError::Failure("Renaming.cyclic_permutation_from_list".into()));
        };
        let out = Renaming::empty();
        let (max, id) = (h, stop_at);
        let mut pre = h;
        let mut rest = t.iter();
        loop {
            if pre == id {
                out.unsafe_imperative_add(pre, max);
                return Ok(out);
            }
            match rest.next() {
                None => return Err(crate::error::ocaml_assert_failure("core/dataStructures/renaming.ml", 147, 10, 16)),
                Some(&h) => {
                    out.unsafe_imperative_add(pre, h);
                    pre = h;
                }
            }
        }
    }

    /// `mem x i`
    pub fn mem(&self, x: usize) -> KResult<bool> {
        Ok(x < self.len() && self.compute(x)? != SPECIAL_VAL)
    }

    /// `fold f i acc` (ascending sources).
    pub fn fold<A>(&self, acc: A, mut f: impl FnMut(usize, usize, A) -> A) -> KResult<A> {
        Ok(self.to_list()?.into_iter().fold(acc, |acc, (i, v)| f(i, v, acc)))
    }

    /// `apply ~debug_mode i x`
    pub fn apply(&self, debug_mode: bool, x: usize) -> KResult<usize> {
        if !self.is_identity() || debug_mode {
            let c = self.compute(x)?;
            if c == SPECIAL_VAL {
                Err(undefined())
            } else {
                Ok(c)
            }
        } else {
            Ok(x)
        }
    }

    /// `compose ~debug_mode extensible i i'`
    pub fn compose(debug_mode: bool, extensible: bool, i: &Renaming, i2: &Renaming) -> KResult<Renaming> {
        if !i.is_identity() || extensible || debug_mode {
            let mut dsts = Set::empty();
            for v in i.image().elements() {
                dsts = dsts.add(i2.compute(v)?);
            }
            Ok(Renaming::of_inner(Inner {
                immediate: vec![SPECIAL_VAL; i.len()],
                delayed: Some((i.clone(), i2.clone())),
                is_identity: i.is_identity() && i2.is_identity(),
                dsts,
            }))
        } else {
            Ok(i2.clone())
        }
    }

    /// `inverse i`
    pub fn inverse(&self) -> KResult<Renaming> {
        if self.is_identity() {
            return Ok(self.clone());
        }
        let out = Renaming::empty();
        self.force()?;
        let imm = self.0.borrow().immediate.clone();
        for (x, &y) in imm.iter().enumerate() {
            if y != SPECIAL_VAL {
                let clash = {
                    let o = out.0.borrow();
                    y < o.immediate.len() && o.immediate[y] != SPECIAL_VAL
                };
                if clash {
                    return Err(not_bijective());
                }
                out.unsafe_imperative_add(y, x);
            }
        }
        Ok(out)
    }

    /// `compare i i'` (`Tools.array_compare`: length first)
    pub fn compare(&self, other: &Renaming) -> KResult<Ordering> {
        self.force()?;
        other.force()?;
        let a = self.0.borrow().immediate.clone();
        let b = other.0.borrow().immediate.clone();
        Ok(a.len().cmp(&b.len()).then_with(|| a.cmp(&b)))
    }

    /// OCaml's polymorphic `compare` on the record as it is (nothing is
    /// forced): `immediate` (length first), `delayed` (`None` first),
    /// `is_identity`, then the tree of `dsts` (Phase 9: KaDE sorts lists of
    /// `(cc, renaming)` with `compare`)
    pub fn poly_compare(&self, other: &Renaming) -> Ordering {
        if self.ptr_eq(other) {
            return Ordering::Equal;
        }
        let a = self.0.borrow();
        let b = other.0.borrow();
        a.immediate
            .len()
            .cmp(&b.immediate.len())
            .then_with(|| a.immediate.cmp(&b.immediate))
            .then_with(|| match (&a.delayed, &b.delayed) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (Some((x, y)), Some((x2, y2))) => x.poly_compare(x2).then_with(|| y.poly_compare(y2)),
            })
            .then_with(|| a.is_identity.cmp(&b.is_identity))
            .then_with(|| poly_compare_set(&a.dsts, &b.dsts))
    }

    pub fn equal(&self, other: &Renaming) -> KResult<bool> {
        Ok(self.compare(other)? == Ordering::Equal)
    }

    /// `min_elt`
    pub fn min_elt(&self) -> KResult<Option<(usize, usize)>> {
        for k in 0..self.len() {
            let o = self.compute(k)?;
            if o != SPECIAL_VAL {
                return Ok(Some((k, o)));
            }
        }
        Ok(None)
    }

    /// `print f i`: non-identity pairs `src->dst` separated by `Pp.comma`.
    pub fn print(&self, f: &mut Formatter) -> KResult<()> {
        self.force()?;
        let imm = self.0.borrow().immediate.clone();
        let mut b = false;
        for (src, &dst) in imm.iter().enumerate() {
            if src != dst && dst != SPECIAL_VAL {
                if b {
                    f.print_string(",");
                    f.print_space();
                }
                f.print_string(format!("{src}->{dst}"));
                b = true;
            }
        }
        Ok(())
    }

    /// `to_yojson`: pairs `[src,dst]`, **descending** sources.
    pub fn to_yojson(&self) -> KResult<Json> {
        self.force()?;
        let b = self.0.borrow();
        let mut l = Vec::new();
        for (src, &dst) in b.immediate.iter().enumerate().rev() {
            if dst != SPECIAL_VAL {
                l.push(Json::List(vec![Json::Int(src as i64), Json::Int(dst as i64)]));
            }
        }
        Ok(Json::List(l))
    }

    /// `of_yojson`
    pub fn of_yojson(j: &Json) -> JResult<Renaming> {
        let Json::List(l) = j else { return Err(type_error("Incorrect renaming", j)) };
        let out = Renaming::empty();
        for x in l {
            match x {
                Json::List(p) if p.len() == 2 => match (&p[0], &p[1]) {
                    (Json::Int(src), Json::Int(dst)) if *src >= 0 && *dst >= 0 => {
                        if !out.imperative_add(false, *src as usize, *dst as usize).map_err(|e| e.to_string())? {
                            return Err(type_error("Incorrect renaming item", x));
                        }
                    }
                    _ => return Err(type_error("Incorrect renaming item", x)),
                },
                _ => return Err(type_error("Incorrect renaming item", x)),
            }
        }
        Ok(out)
    }
}

/// OCaml's `compare` on a `SetMap` set: the tree (`Empty` first; nodes
/// compare left, element, right, height, size)
fn poly_compare_set(a: &Set<usize>, b: &Set<usize>) -> Ordering {
    match (a.view(), b.view()) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some((l1, v1, r1)), Some((l2, v2, r2))) => poly_compare_set(l1, l2)
            .then_with(|| v1.cmp(v2))
            .then_with(|| poly_compare_set(r1, r2))
            .then_with(|| a.height().cmp(&b.height()))
            .then_with(|| a.size().cmp(&b.size())),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn identity_quirks() {
        let r = Renaming::empty();
        let r = r.add(false, 3, 3).unwrap().unwrap();
        assert!(r.is_identity());
        // unmapped, but identity: returns the argument
        assert_eq!(r.apply(false, 5).unwrap(), 5);
        assert_eq!(r.apply(true, 2), Err(undefined()));
        let r2 = r.add(false, 1, 3).unwrap();
        assert!(r2.is_none());
        let r3 = r.add(false, 1, 4).unwrap().unwrap();
        assert!(!r3.is_identity());
        assert_eq!(r3.to_list().unwrap(), vec![(1, 4), (3, 3)]);
        assert_eq!(r3.to_yojson().unwrap().to_compact_string(), "[[3,3],[1,4]]");
        let c = Renaming::compose(false, false, &r3, &Renaming::identity(&[4])).unwrap();
        // 3 is not mapped by the second renaming: max_int enters the image
        assert!(c.image().mem(&SPECIAL_VAL));
        assert_eq!(c.apply(false, 1).unwrap(), 4);
        assert_eq!(c.apply(false, 3).unwrap(), 3);
        assert_eq!(c.inverse().unwrap().to_list().unwrap(), vec![(3, 3), (4, 1)]);
    }
}

