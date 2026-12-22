//! Port of `ValMap` (determinism item D5): a persistent AVL of `int` keys
//! carrying integer weights, with weighted random pick by `Int64`.
//!
//! Exact-port notes (all observable through `random`):
//! * `create` sets the height to `1 + max(hl, hr)` (UB-9 fixed in Rust and in
//!   the patched OCaml oracle; upstream OCaml uses **min**, so trees
//!   degenerate).
//! * `find_acc` searches left subtree, then right subtree, then the node
//!   (post-order over cumulative weights).
//! * `add` on an existing key keeps the old height and subtrees.
//! * weights are OCaml `int` converted with `Int64.of_int`; sums use
//!   wrapping `Int64` arithmetic.
//! * UB-1 fixed (in Rust and in the patched OCaml oracle,
//!   dev/oracle/known_diffs/UB-1.patch): upstream OCaml's double rotations
//!   of `bal` moved weight from the promoted key to the demoted one; here
//!   every rotated node is rebuilt from its own weight (`node`).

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
        let h = 1 + l.height().max(r.height()); // UB-9 fixed: OCaml had min
        Self::mk(l, key, r, h, acc)
    }

    /// `node l k w r = create l k (accval l + w + accval r) r`: a node built
    /// from its own weight (UB-1 fix: accumulators are never derived by
    /// subtraction).
    fn node(l: ValMap, key: i64, w: i64, r: ValMap) -> Self {
        let acc = add64(add64(l.accval(), w), r.accval());
        Self::create(l, key, acc, r)
    }

    fn bal(l: ValMap, x: i64, w: i64, r: ValMap) -> Self {
        let hl = l.height();
        let hr = r.height();
        if hl > hr + 2 {
            if let Some(ln) = &l.0 {
                let (ll, lv, lr) = (&ln.left, ln.key, &ln.right);
                let wl = l.weight();
                if ll.height() >= lr.height() {
                    return Self::node(ll.clone(), lv, wl, Self::node(lr.clone(), x, w, r));
                } else if let Some(lrn) = &lr.0 {
                    let wlr = lr.weight();
                    return Self::node(
                        Self::node(ll.clone(), lv, wl, lrn.left.clone()),
                        lrn.key,
                        wlr,
                        Self::node(lrn.right.clone(), x, w, r),
                    );
                }
            }
            debug_assert!(false, "Val_map.bal (left)");
            Self::node(l, x, w, r)
        } else if hr > hl + 2 {
            if let Some(rn) = &r.0 {
                let (rl, rv, rr) = (&rn.left, rn.key, &rn.right);
                let wr = r.weight();
                if rr.height() >= rl.height() {
                    return Self::node(Self::node(l, x, w, rl.clone()), rv, wr, rr.clone());
                } else if let Some(rln) = &rl.0 {
                    let wrl = rl.weight();
                    return Self::node(
                        Self::node(l, x, w, rln.left.clone()),
                        rln.key,
                        wrl,
                        Self::node(rln.right.clone(), rv, wr, rr.clone()),
                    );
                }
            }
            debug_assert!(false, "Val_map.bal (right)");
            Self::node(l, x, w, r)
        } else {
            Self::node(l, x, w, r)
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

    /// Every node: `acc = accval l + weight + accval r` (by construction of
    /// `weight`), `weight >= 0`, and the height is the AVL height.
    fn check(m: &ValMap) -> i64 {
        match &m.0 {
            None => 0,
            Some(n) => {
                let hl = check(&n.left);
                let hr = check(&n.right);
                assert!(m.weight() >= 0, "negative weight at key {}", n.key);
                assert_eq!(n.height, 1 + hl.max(hr), "height at key {}", n.key);
                n.height
            }
        }
    }

    /// UB-1 regression (repro of the entry): upstream OCaml's double rotations
    /// stored `acc_l - acc_lrr` (resp. `acc_r - acc_rll`) for the demoted
    /// node, leaving key 22 with weight 0 and key 40 with 110.
    #[test]
    fn ub1_double_rotation_keeps_weights() {
        let seq = [(8, 10), (40, 10), (46, 100), (22, 100), (13, 1), (9, 1), (30, 100), (50, 10), (26, 100), (37, 10), (16, 1), (42, 10)];
        let m = seq.iter().fold(ValMap::empty(), |m, (k, w)| m.add(*k, *w));
        let b: BTreeMap<i64, i64> = m.bindings().into_iter().collect();
        assert_eq!(b[&22], 100);
        assert_eq!(b[&40], 10);
        assert_eq!(b, seq.iter().copied().collect::<BTreeMap<i64, i64>>());
        assert_eq!(m.total(), seq.iter().map(|(_, w)| w).sum::<i64>());
        check(&m);
    }

    /// UB-1 property: random add/update/remove sequences keep every binding's
    /// weight equal to a reference map, all weights >= 0 and the total right.
    #[test]
    fn ub1_random_ops_match_reference() {
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for _round in 0..200 {
            let mut m = ValMap::empty();
            let mut r: BTreeMap<i64, i64> = BTreeMap::new();
            for _ in 0..300 {
                let k = next(64) as i64;
                if next(4) == 0 {
                    m = m.remove(k);
                    r.remove(&k);
                } else {
                    let w = next(1000) as i64;
                    m = m.add(k, w);
                    r.insert(k, w);
                }
                assert_eq!(m.bindings().into_iter().collect::<BTreeMap<_, _>>(), r);
                assert_eq!(m.total(), r.values().sum::<i64>());
                check(&m);
            }
        }
    }

    /// UB-9 regression: in-order insertion gives a logarithmic tree (upstream
    /// OCaml's `min` height gave a chain of depth n).
    #[test]
    fn ub9_sorted_insertion_height_is_logarithmic() {
        let m = (1..=10_000).fold(ValMap::empty(), |m, k| m.add(k, 1));
        let h = m.height();
        assert!(h <= 2 * 14 + 2, "height {h}");
        assert_eq!(m.total(), 10_000);
        check(&m);
        let m = (1..=10_000).rev().fold(m, |m, k| if k % 2 == 0 { m.remove(k) } else { m });
        assert!(m.height() <= 2 * 13 + 2, "height {}", m.height());
        assert_eq!(m.total(), 5_000);
        check(&m);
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
