//! Port of `ValMap` (determinism item D5): a persistent AVL of `int` keys
//! carrying integer weights, with weighted random pick by `Int64`.
//!
//! Exact-port notes (all observable through `random`):
//! * `create` sets the height to `1 + min(hl, hr)` (sic, **min** not max), so
//!   rebalancing does not follow textbook AVL; the shapes are reproduced.
//! * `find_acc` searches left subtree, then right subtree, then the node
//!   (post-order over cumulative weights).
//! * `add` on an existing key keeps the old height and subtrees.
//! * weights are OCaml `int` converted with `Int64.of_int`; sums use
//!   wrapping `Int64` arithmetic.
//! * **upstream bug**: the double rotations of `bal` move weight from the
//!   promoted key to the demoted one (see the test
//!   `ocaml_double_rotation_weight_drift_is_reproduced`). Reproduced on
//!   purpose; a corrected variant belongs behind an explicit non-bit-exact
//!   option (PLAN.md §11).

use ocaml_compat::random::{RandomError, State};
use crate::src_rc::SRc;

#[derive(Debug)]
struct Node {
    left: ValMap,
    key: i64,
    right: ValMap,
    height: i64,
    acc: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ValMap(Option<SRc<Node>>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValMapError {
    /// OCaml `Invalid_argument "Val_map.random_val"` (total weight <= 0)
    InvalidArgument(&'static str),
    /// OCaml `Not_found` from `find_acc` (inconsistent negative weights)
    NotFound,
}

impl std::fmt::Display for ValMapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValMapError::InvalidArgument(s) => write!(f, "Invalid_argument({s})"),
            ValMapError::NotFound => write!(f, "Not_found"),
        }
    }
}

impl std::error::Error for ValMapError {}

impl From<RandomError> for ValMapError {
    fn from(_: RandomError) -> Self {
        ValMapError::InvalidArgument("Val_map.random_val")
    }
}

fn add64(a: i64, b: i64) -> i64 {
    a.wrapping_add(b)
}

fn sub64(a: i64, b: i64) -> i64 {
    a.wrapping_sub(b)
}

impl ValMap {
    pub fn empty() -> Self {
        ValMap(None)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    fn height(&self) -> i64 {
        self.0.as_ref().map_or(0, |n| n.height)
    }

    fn accval(&self) -> i64 {
        self.0.as_ref().map_or(0, |n| n.acc)
    }

    /// Total weight.
    pub fn total(&self) -> i64 {
        self.accval()
    }

    /// Weight of the root binding (OCaml `weight`).
    fn weight(&self) -> i64 {
        match &self.0 {
            None => 0,
            Some(n) => sub64(sub64(n.acc, n.left.accval()), n.right.accval()),
        }
    }

    fn mk(left: ValMap, key: i64, right: ValMap, height: i64, acc: i64) -> Self {
        ValMap(Some(SRc::new(Node { left, key, right, height, acc })))
    }

    fn create(l: ValMap, key: i64, acc: i64, r: ValMap) -> Self {
        let h = 1 + l.height().min(r.height()); // sic: min
        Self::mk(l, key, r, h, acc)
    }

    fn bal(l: ValMap, x: i64, w: i64, r: ValMap) -> Self {
        let hl = l.height();
        let hr = r.height();
        if hl > hr + 2 {
            if let Some(ln) = &l.0 {
                let (ll, lv, lr, acc_l) = (&ln.left, ln.key, &ln.right, ln.acc);
                let acc_r = r.accval();
                if ll.height() >= lr.height() {
                    return Self::create(
                        ll.clone(),
                        lv,
                        add64(add64(acc_l, w), acc_r),
                        Self::create(lr.clone(), x, add64(add64(w, lr.accval()), acc_r), r),
                    );
                } else if let Some(lrn) = &lr.0 {
                    let acc_lrr = lrn.right.accval();
                    return Self::create(
                        Self::create(ll.clone(), lv, sub64(acc_l, acc_lrr), lrn.left.clone()),
                        lrn.key,
                        add64(add64(acc_l, w), acc_r),
                        Self::create(lrn.right.clone(), x, add64(add64(acc_lrr, w), acc_r), r),
                    );
                }
            }
            debug_assert!(false, "Val_map.bal (left)");
            let acc = add64(add64(l.accval(), w), r.accval());
            Self::create(l, x, acc, r)
        } else if hr > hl + 2 {
            if let Some(rn) = &r.0 {
                let (rl, rv, rr, acc_r) = (&rn.left, rn.key, &rn.right, rn.acc);
                let acc_l = l.accval();
                if rr.height() >= rl.height() {
                    let racc = rl.accval();
                    return Self::create(
                        Self::create(l, x, add64(add64(acc_l, w), racc), rl.clone()),
                        rv,
                        add64(add64(acc_l, w), acc_r),
                        rr.clone(),
                    );
                } else if let Some(rln) = &rl.0 {
                    let acc_rll = rln.left.accval();
                    return Self::create(
                        Self::create(l, x, add64(add64(acc_l, w), acc_rll), rln.left.clone()),
                        rln.key,
                        add64(add64(acc_l, w), acc_r),
                        Self::create(rln.right.clone(), rv, sub64(acc_r, acc_rll), rr.clone()),
                    );
                }
            }
            debug_assert!(false, "Val_map.bal (right)");
            let acc = add64(add64(l.accval(), w), r.accval());
            Self::create(l, x, acc, r)
        } else {
            let acc = add64(add64(l.accval(), w), r.accval());
            Self::create(l, x, acc, r)
        }
    }

    pub fn add(&self, key: i64, weight: i64) -> Self {
        match &self.0 {
            None => Self::mk(ValMap::empty(), key, ValMap::empty(), 1, weight),
            Some(n) => {
                if key == n.key {
                    Self::mk(
                        n.left.clone(),
                        key,
                        n.right.clone(),
                        n.height,
                        add64(add64(weight, n.left.accval()), n.right.accval()),
                    )
                } else {
                    let w2 = sub64(sub64(n.acc, n.left.accval()), n.right.accval());
                    if key < n.key {
                        Self::bal(n.left.add(key, weight), n.key, w2, n.right.clone())
                    } else {
                        Self::bal(n.left.clone(), n.key, w2, n.right.add(key, weight))
                    }
                }
            }
        }
    }

    pub fn mem(&self, key: i64) -> bool {
        let mut m = self;
        while let Some(n) = &m.0 {
            if key == n.key {
                return true;
            }
            m = if key < n.key { &n.left } else { &n.right };
        }
        false
    }

    fn min_binding(&self) -> Option<(i64, i64)> {
        let n = self.0.as_ref()?;
        if n.left.is_empty() {
            Some((n.key, sub64(n.acc, n.right.accval())))
        } else {
            n.left.min_binding()
        }
    }

    fn remove_min_binding(&self) -> Self {
        match &self.0 {
            None => {
                debug_assert!(false, "Val_map.remove_min_elt");
                ValMap::empty()
            }
            Some(n) if n.left.is_empty() => n.right.clone(),
            Some(n) => {
                let w = sub64(sub64(n.acc, n.left.accval()), n.right.accval());
                Self::bal(n.left.remove_min_binding(), n.key, w, n.right.clone())
            }
        }
    }

    fn merge(t1: &Self, t2: &Self) -> Self {
        match (&t1.0, &t2.0) {
            (None, _) => t2.clone(),
            (_, None) => t1.clone(),
            _ => match t2.min_binding() {
                Some((x, w)) => Self::bal(t1.clone(), x, w, t2.remove_min_binding()),
                None => t1.clone(),
            },
        }
    }

    pub fn remove(&self, key: i64) -> Self {
        match &self.0 {
            None => ValMap::empty(),
            Some(n) => {
                if key == n.key {
                    Self::merge(&n.left, &n.right)
                } else {
                    let w = sub64(sub64(n.acc, n.left.accval()), n.right.accval());
                    if key < n.key {
                        Self::bal(n.left.remove(key), n.key, w, n.right.clone())
                    } else {
                        Self::bal(n.left.clone(), n.key, w, n.right.remove(key))
                    }
                }
            }
        }
    }

    fn find_acc(&self, aim: i64) -> Result<i64, ValMapError> {
        let mut m = self;
        let mut aim = aim;
        loop {
            let n = m.0.as_ref().ok_or(ValMapError::NotFound)?;
            if aim >= n.acc {
                return Err(ValMapError::NotFound);
            }
            let acc_l = n.left.accval();
            let acc_r = n.right.accval();
            if acc_l > aim {
                m = &n.left;
            } else if add64(acc_r, acc_l) > aim {
                aim = sub64(aim, acc_l);
                m = &n.right;
            } else {
                return Ok(n.key);
            }
        }
    }

    /// OCaml `random`: `Random.State.int64 rs total`, then `find_acc`.
    pub fn random(&self, rs: &mut State) -> Result<i64, ValMapError> {
        let r = rs.int64(self.accval())?;
        self.find_acc(r)
    }

    /// Pre-order `(key, height, acc)` dump for shape tests.
    pub fn shape(&self) -> Vec<(i64, i64, i64)> {
        fn go(m: &ValMap, out: &mut Vec<(i64, i64, i64)>) {
            if let Some(n) = &m.0 {
                out.push((n.key, n.height, n.acc));
                go(&n.left, out);
                go(&n.right, out);
            }
        }
        let mut out = Vec::new();
        go(self, &mut out);
        out
    }

    /// In-order `(key, weight)` bindings.
    pub fn bindings(&self) -> Vec<(i64, i64)> {
        fn go(m: &ValMap, out: &mut Vec<(i64, i64)>) {
            if let Some(n) = &m.0 {
                go(&n.left, out);
                out.push((n.key, m.weight()));
                go(&n.right, out);
            }
        }
        let mut out = Vec::new();
        go(self, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Upstream OCaml bug, reproduced on purpose (bit-exact mode): the double
    /// rotations in `bal` compute `acc_l - acc_lrr` (resp. `acc_r - acc_rll`)
    /// for the demoted node, which still includes the promoted node's own
    /// weight. Weight thus moves between keys. Totals stay right until a key
    /// with a corrupted weight is removed. This exact sequence was found by
    /// shrinking against the oracle; OCaml gives the same `bindings`.
    #[test]
    fn ocaml_double_rotation_weight_drift_is_reproduced() {
        let seq = [(8, 10), (40, 10), (46, 100), (22, 100), (13, 1), (9, 1), (30, 100), (50, 10), (26, 100), (37, 10), (16, 1), (42, 10)];
        let m = seq.iter().fold(ValMap::empty(), |m, (k, w)| m.add(*k, *w));
        let b: BTreeMap<i64, i64> = m.bindings().into_iter().collect();
        assert_eq!(b[&22], 0, "OCaml stores 0 instead of 100");
        assert_eq!(b[&40], 110, "OCaml stores 110 instead of 10");
        assert_eq!(m.total(), seq.iter().map(|(_, w)| w).sum::<i64>());
        // only additions, no rotation: weights stay exact
        let m2 = [(1, 5), (2, 7)].iter().fold(ValMap::empty(), |m, (k, w)| m.add(*k, *w));
        assert_eq!(m2.bindings(), vec![(1, 5), (2, 7)]);
    }

    #[test]
    fn empty_random_is_invalid_argument() {
        let mut rs = State::make(&[1]);
        assert_eq!(
            ValMap::empty().random(&mut rs),
            Err(ValMapError::InvalidArgument("Val_map.random_val"))
        );
    }
}
