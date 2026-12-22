//! Persistent AVL set: exact port of `SetMap.Make(Ord).Set` (determinism item D3).
//!
//! The *shape* of the tree is observable: `random` indexes elements in
//! post-order (left subtree, right subtree, node), see `find_acc`. So
//! `balance`, `add`, `remove`, `merge` and `join` follow the OCaml code line by
//! line, including its physical-equality shortcuts (`o == l` → `SRc::ptr_eq`).
//!
//! Persistence: OCaml code freely keeps old versions of sets. `Set` is an
//! `Rc`-shared immutable tree, so `clone` is O(1) and old versions stay valid.

use ocaml_compat::random::State;
use std::cmp::Ordering;
use crate::src_rc::SRc;

#[derive(Debug)]
struct Node<T> {
    left: Set<T>,
    value: T,
    right: Set<T>,
    /// height (top 8 bits) and size (low 56 bits): one word, so that a
    /// node is as small as OCaml's (`Node of {l; v; r; h; s}`)
    hs: u64,
}

const SIZE_BITS: u32 = 56;

impl<T> Node<T> {
    #[inline]
    fn height(&self) -> i64 {
        (self.hs >> SIZE_BITS) as i64
    }

    #[inline]
    fn size(&self) -> i64 {
        (self.hs & ((1u64 << SIZE_BITS) - 1)) as i64
    }
}

#[inline]
fn pack_hs(height: i64, size: i64) -> u64 {
    debug_assert!((0..256).contains(&height) && (0..1i64 << SIZE_BITS).contains(&size));
    ((height as u64) << SIZE_BITS) | size as u64
}

#[derive(Debug)]
pub struct Set<T>(Option<SRc<Node<T>>>);

impl<T> Clone for Set<T> {
    fn clone(&self) -> Self {
        Set(self.0.clone())
    }
}

impl<T> Default for Set<T> {
    fn default() -> Self {
        Set(None)
    }
}

impl<T: Ord + Clone> PartialEq for Set<T> {
    /// structural equality of contents (OCaml `Set.equal`), not of shape
    fn eq(&self, other: &Self) -> bool {
        self.elements() == other.elements()
    }
}

impl<T: Ord + Clone> Eq for Set<T> {}

fn same<T>(a: &Set<T>, b: &Set<T>) -> bool {
    match (&a.0, &b.0) {
        (None, None) => true,
        (Some(x), Some(y)) => SRc::ptr_eq(x, y),
        _ => false,
    }
}

impl<T: Ord + Clone> Set<T> {
    pub fn empty() -> Self {
        Set(None)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn height(&self) -> i64 {
        self.0.as_ref().map_or(0, |n| n.height())
    }

    pub fn size(&self) -> i64 {
        self.0.as_ref().map_or(0, |n| n.size())
    }

    fn node(left: Set<T>, value: T, right: Set<T>) -> Self {
        let hl = left.height();
        let hr = right.height();
        let size = left.size() + right.size() + 1;
        Set(Some(SRc::new(Node {
            left,
            value,
            right,
            hs: pack_hs((if hl > hr { hl } else { hr }) + 1, size),
        })))
    }

    pub fn singleton(value: T) -> Self {
        Self::node(Self::empty(), value, Self::empty())
    }

    /// OCaml `balance`. The OCaml version raises `DeadCodeIsNotDead` on
    /// impossible shapes; here those shapes are unreachable for the same
    /// reasons (heights), and fall back to `node` like `balance_with_logs`.
    fn balance(left: Set<T>, value: T, right: Set<T>) -> Self {
        let hl = left.height();
        let hr = right.height();
        if hl > hr + 2 {
            if let Some(l) = &left.0 {
                if l.left.height() >= l.right.height() {
                    return Self::node(
                        l.left.clone(),
                        l.value.clone(),
                        Self::node(l.right.clone(), value, right),
                    );
                } else if let Some(lr) = &l.right.0 {
                    return Self::node(
                        Self::node(l.left.clone(), l.value.clone(), lr.left.clone()),
                        lr.value.clone(),
                        Self::node(lr.right.clone(), value, right),
                    );
                }
            }
            debug_assert!(false, "SetMap balance: invariant broken (left)");
            Self::node(left, value, right)
        } else if hr > hl + 2 {
            if let Some(r) = &right.0 {
                if r.right.height() >= r.left.height() {
                    return Self::node(
                        Self::node(left, value, r.left.clone()),
                        r.value.clone(),
                        r.right.clone(),
                    );
                } else if let Some(rl) = &r.left.0 {
                    return Self::node(
                        Self::node(left, value, rl.left.clone()),
                        rl.value.clone(),
                        Self::node(rl.right.clone(), r.value.clone(), r.right.clone()),
                    );
                }
            }
            debug_assert!(false, "SetMap balance: invariant broken (right)");
            Self::node(left, value, right)
        } else {
            Self::node(left, value, right)
        }
    }

    /// `add x s` returns `s` itself (same Rc) iff `x` is already in `s`.
    /// `add x set` on a set the caller owns: the same result (and shape)
    /// as [`Set::add`] (the set itself when `x` is already there, as
    /// OCaml's physical-equality shortcut gives), but the nodes of the
    /// path that nobody else references are reused instead of copied
    pub fn add_owned(self, x: T) -> Self {
        if self.mem(&x) {
            return self;
        }
        self.add_absent(x)
    }

    /// [`Set::add_owned`] of an element not in the set: every node of the
    /// path changes, so no shortcut applies
    fn add_absent(self, x: T) -> Self {
        match self.0 {
            None => Self::singleton(x),
            Some(rc) => match SRc::try_unwrap(rc) {
                Err(rc) => Set(Some(rc)).add(x),
                Ok(n) => {
                    let Node { left, value, right, hs: _ } = n;
                    if x < value {
                        Self::balance(left.add_absent(x), value, right)
                    } else {
                        Self::balance(left, value, right.add_absent(x))
                    }
                }
            },
        }
    }

    pub fn add(&self, x: T) -> Self {
        match &self.0 {
            None => Self::singleton(x),
            Some(n) => match x.cmp(&n.value) {
                Ordering::Equal => self.clone(),
                Ordering::Less => {
                    let o = n.left.add(x);
                    if same(&o, &n.left) {
                        self.clone()
                    } else {
                        Self::balance(o, n.value.clone(), n.right.clone())
                    }
                }
                Ordering::Greater => {
                    let o = n.right.add(x);
                    if same(&o, &n.right) {
                        self.clone()
                    } else {
                        Self::balance(n.left.clone(), n.value.clone(), o)
                    }
                }
            },
        }
    }

    /// OCaml `join`
    pub fn join(left: &Set<T>, value: T, right: &Set<T>) -> Self {
        match (&left.0, &right.0) {
            (None, _) => right.add(value),
            (_, None) => left.add(value),
            (Some(l), Some(r)) => {
                if l.height() > r.height() + 2 {
                    let right2 = Self::join(&l.right, value, right);
                    Self::balance(l.left.clone(), l.value.clone(), right2)
                } else if r.height() > l.height() + 2 {
                    let left2 = Self::join(left, value, &r.left);
                    Self::balance(left2, r.value.clone(), r.right.clone())
                } else {
                    Self::node(left.clone(), value, right.clone())
                }
            }
        }
    }

    /// OCaml `safe_extract_min_elt left value right`
    fn safe_extract_min_elt(left: &Set<T>, value: &T, right: &Set<T>) -> (T, Set<T>) {
        match &left.0 {
            None => (value.clone(), right.clone()),
            Some(l) => {
                let (min, left2) = Self::safe_extract_min_elt(&l.left, &l.value, &l.right);
                (min, Self::balance(left2, value.clone(), right.clone()))
            }
        }
    }

    /// OCaml `merge`
    fn merge(s1: &Set<T>, s2: &Set<T>) -> Set<T> {
        match (&s1.0, &s2.0) {
            (None, _) => s2.clone(),
            (_, None) => s1.clone(),
            (Some(_), Some(n2)) => {
                let (min2, s2b) = Self::safe_extract_min_elt(&n2.left, &n2.value, &n2.right);
                Self::balance(s1.clone(), min2, s2b)
            }
        }
    }

    /// `remove x s` returns `s` itself (same Rc) iff `x` is not in `s`.
    pub fn remove(&self, x: &T) -> Self {
        match &self.0 {
            None => self.clone(),
            Some(n) => match x.cmp(&n.value) {
                Ordering::Equal => Self::merge(&n.left, &n.right),
                Ordering::Less => {
                    let l2 = n.left.remove(x);
                    if same(&l2, &n.left) {
                        self.clone()
                    } else {
                        Self::balance(l2, n.value.clone(), n.right.clone())
                    }
                }
                Ordering::Greater => {
                    let r2 = n.right.remove(x);
                    if same(&r2, &n.right) {
                        self.clone()
                    } else {
                        Self::balance(n.left.clone(), n.value.clone(), r2)
                    }
                }
            },
        }
    }

    pub fn mem(&self, x: &T) -> bool {
        let mut cur = self;
        while let Some(n) = &cur.0 {
            match x.cmp(&n.value) {
                Ordering::Equal => return true,
                Ordering::Less => cur = &n.left,
                Ordering::Greater => cur = &n.right,
            }
        }
        false
    }

    /// Physical equality (OCaml `==`).
    pub fn ptr_eq(&self, other: &Set<T>) -> bool {
        same(self, other)
    }

    /// OCaml `split x s`: `(elements < x, mem x s, elements > x)`, rebuilt
    /// with `join`.
    pub fn split(&self, x: &T) -> (Set<T>, bool, Set<T>) {
        match &self.0 {
            None => (Self::empty(), false, Self::empty()),
            Some(n) => match x.cmp(&n.value) {
                Ordering::Equal => (n.left.clone(), true, n.right.clone()),
                Ordering::Less => {
                    let (ll, b, rl) = n.left.split(x);
                    let rr = Self::join(&rl, n.value.clone(), &n.right);
                    (ll, b, rr)
                }
                Ordering::Greater => {
                    let (lr, b, rr) = n.right.split(x);
                    let ll = Self::join(&n.left, n.value.clone(), &lr);
                    (ll, b, rr)
                }
            },
        }
    }

    /// OCaml `union` (shape-exact).
    pub fn union(s1: &Set<T>, s2: &Set<T>) -> Set<T> {
        match (&s1.0, &s2.0) {
            (None, _) => s2.clone(),
            (_, None) => s1.clone(),
            (Some(n1), Some(n2)) => {
                if n1.height() > n2.height() {
                    if n2.height() == 1 {
                        s1.add(n2.value.clone())
                    } else {
                        let (l2, _, r2) = s2.split(&n1.value);
                        let l = Self::union(&n1.left, &l2);
                        let r = Self::union(&n1.right, &r2);
                        Self::join(&l, n1.value.clone(), &r)
                    }
                } else if n1.height() == 1 {
                    s2.add(n1.value.clone())
                } else {
                    let (l1, _, r1) = s1.split(&n2.value);
                    let l = Self::union(&l1, &n2.left);
                    let r = Self::union(&r1, &n2.right);
                    Self::join(&l, n2.value.clone(), &r)
                }
            }
        }
    }

    /// OCaml `disjoint_union`: `None` iff the sets intersect, else
    /// `Some (union s1 s2)`.
    ///
    /// **Upstream bug UB-18, fixed here:** OCaml ignores the `bool` of the
    /// `split` at the root of the other set, so an element shared at a split
    /// point was merged silently and the result was `Some` although the sets
    /// intersect (shape-dependent; KaSim then applied a clashing instance as
    /// a real event). The fix tests that flag (the patched OCaml oracle,
    /// dev/oracle/known_diffs/UB-18.patch, does the same); the tree shapes
    /// of the `Some` results are unchanged.
    pub fn disjoint_union(s1: &Set<T>, s2: &Set<T>) -> Option<Set<T>> {
        match (&s1.0, &s2.0) {
            (None, _) => Some(s2.clone()),
            (_, None) => Some(s1.clone()),
            (Some(n1), Some(n2)) => {
                if n1.height() > n2.height() {
                    if n2.height() == 1 {
                        let out = s1.add(n2.value.clone());
                        if same(&out, s1) {
                            None
                        } else {
                            Some(out)
                        }
                    } else {
                        let (l2, mem, r2) = s2.split(&n1.value);
                        if mem {
                            return None;
                        }
                        match (Self::disjoint_union(&n1.left, &l2), Self::disjoint_union(&n1.right, &r2)) {
                            (Some(l), Some(r)) => Some(Self::join(&l, n1.value.clone(), &r)),
                            _ => None,
                        }
                    }
                } else if n1.height() == 1 {
                    let out = s2.add(n1.value.clone());
                    if same(s2, &out) {
                        None
                    } else {
                        Some(out)
                    }
                } else {
                    let (l1, mem, r1) = s1.split(&n2.value);
                    if mem {
                        return None;
                    }
                    match (Self::disjoint_union(&l1, &n2.left), Self::disjoint_union(&r1, &n2.right)) {
                        (Some(l), Some(r)) => Some(Self::join(&l, n2.value.clone(), &r)),
                        _ => None,
                    }
                }
            }
        }
    }

    /// `disjoint_union s1 s2 <> None`, without building the union when one
    /// of the sets is a singleton (then `disjoint_union` is an `add`, which
    /// gives back the same set iff the element is already in).
    pub fn disjoint_union_is_some(s1: &Set<T>, s2: &Set<T>) -> bool {
        match (&s1.0, &s2.0) {
            (None, _) | (_, None) => true,
            (Some(n1), Some(n2)) => {
                if n1.height() > n2.height() {
                    if n2.height() == 1 {
                        return !s1.mem(&n2.value);
                    }
                } else if n1.height() == 1 {
                    return !s2.mem(&n1.value);
                }
                Self::disjoint_union(s1, s2).is_some()
            }
        }
    }

    /// OCaml `partition p s`: elements are added node first, then the left
    /// subtree, then the right one (pre-order), which fixes the shapes.
    pub fn partition(&self, p: &mut dyn FnMut(&T) -> bool) -> (Set<T>, Set<T>) {
        fn part<T: Ord + Clone>(acc: (Set<T>, Set<T>), s: &Set<T>, p: &mut dyn FnMut(&T) -> bool) -> (Set<T>, Set<T>) {
            match &s.0 {
                None => acc,
                Some(n) => {
                    let (t, f) = acc;
                    let acc = if p(&n.value) { (t.add(n.value.clone()), f) } else { (t, f.add(n.value.clone())) };
                    part(part(acc, &n.left, p), &n.right, p)
                }
            }
        }
        part((Self::empty(), Self::empty()), self, p)
    }

    /// OCaml `filter p s` (pre-order insertion, like `partition`).
    pub fn filter(&self, p: &mut dyn FnMut(&T) -> bool) -> Set<T> {
        fn filt<T: Ord + Clone>(acc: Set<T>, s: &Set<T>, p: &mut dyn FnMut(&T) -> bool) -> Set<T> {
            match &s.0 {
                None => acc,
                Some(n) => {
                    let acc = if p(&n.value) { acc.add(n.value.clone()) } else { acc };
                    filt(filt(acc, &n.left, p), &n.right, p)
                }
            }
        }
        filt(Self::empty(), self, p)
    }

    /// Pre-order `(element, height)` list: the tree shape, for tests.
    pub fn shape(&self) -> Vec<(T, i64)> {
        fn go<T: Clone>(s: &Set<T>, out: &mut Vec<(T, i64)>) {
            if let Some(n) = &s.0 {
                out.push((n.value.clone(), n.height()));
                go(&n.left, out);
                go(&n.right, out);
            }
        }
        let mut v = Vec::new();
        go(self, &mut v);
        v
    }

    /// OCaml `choose`: the **root** element (shape-dependent, not the minimum).
    pub fn choose(&self) -> Option<&T> {
        self.0.as_ref().map(|n| &n.value)
    }

    pub fn min_elt(&self) -> Option<&T> {
        let mut n = self.0.as_ref()?;
        while let Some(l) = n.left.0.as_ref() {
            n = l;
        }
        Some(&n.value)
    }

    pub fn max_elt(&self) -> Option<&T> {
        let mut n = self.0.as_ref()?;
        while let Some(r) = n.right.0.as_ref() {
            n = r;
        }
        Some(&n.value)
    }

    /// increasing order
    pub fn elements(&self) -> Vec<T> {
        let mut v = Vec::with_capacity(self.size() as usize);
        self.iter_in_order(&mut |x| v.push(x.clone()));
        v
    }

    /// OCaml `iter` / `fold`: increasing order
    pub fn iter_in_order<F: FnMut(&T)>(&self, f: &mut F) {
        if let Some(n) = &self.0 {
            n.left.iter_in_order(f);
            f(&n.value);
            n.right.iter_in_order(f);
        }
    }

    pub fn fold<A, F: FnMut(&T, A) -> A>(&self, mut f: F, acc: A) -> A {
        fn go<T, A, F: FnMut(&T, A) -> A>(s: &Set<T>, f: &mut F, acc: A) -> A {
            match &s.0 {
                None => acc,
                Some(n) => {
                    let acc = go(&n.left, f, acc);
                    let acc = f(&n.value, acc);
                    go(&n.right, f, acc)
                }
            }
        }
        go(self, &mut f, acc)
    }

    /// OCaml `find_acc`: **post-order** index (left, right, node).
    fn find_acc(&self, aim: i64) -> Option<&T> {
        let n = self.0.as_ref()?;
        if aim >= n.size() {
            return None;
        }
        let acc_l = n.left.size();
        let acc_r = n.right.size();
        if acc_l > aim {
            n.left.find_acc(aim)
        } else if acc_r + acc_l > aim {
            n.right.find_acc(aim - acc_l)
        } else {
            Some(&n.value)
        }
    }

    /// OCaml `random`: one `Random.State.int rs size` draw, shape-dependent pick.
    pub fn random(&self, rs: &mut State) -> Option<&T> {
        let s = self.size();
        if s == 0 {
            return None;
        }
        // size <= 2^30 always holds for in-memory sets; mirror OCaml's
        // invalid_arg by returning None if it ever does not.
        let i = rs.int(s).ok()?;
        self.find_acc(i)
    }

    /// Debug: (height, size) invariants hold everywhere and the tree is AVL(+2)-balanced.
    pub fn check_invariants(&self) -> bool {
        fn go<T: Ord + Clone>(s: &Set<T>, lo: Option<&T>, hi: Option<&T>) -> Option<(i64, i64)> {
            match &s.0 {
                None => Some((0, 0)),
                Some(n) => {
                    if lo.is_some_and(|l| n.value <= *l) || hi.is_some_and(|h| n.value >= *h) {
                        return None;
                    }
                    let (hl, sl) = go(&n.left, lo, Some(&n.value))?;
                    let (hr, sr) = go(&n.right, Some(&n.value), hi)?;
                    let h = hl.max(hr) + 1;
                    if n.height() != h || n.size() != sl + sr + 1 || (hl - hr).abs() > 2 {
                        return None;
                    }
                    Some((h, n.size()))
                }
            }
        }
        go(self, None, None).is_some()
    }
}

/// Structural access for the `SetMap` `*_with_logs` functions (ported in
/// `kappa-toolset::map_wrapper`, Phase 7): they follow the OCaml code on
/// the tree itself.
impl<T: Ord + Clone> Set<T> {
    /// `Private.Node (left, value, right, _, _)`: the root, if any
    pub fn view(&self) -> Option<(&Set<T>, &T, &Set<T>)> {
        self.0.as_deref().map(|n| (&n.left, &n.value, &n.right))
    }

    /// `Private.node left value right` (no balancing)
    pub fn make_node(left: Set<T>, value: T, right: Set<T>) -> Self {
        Self::node(left, value, right)
    }

    /// OCaml `balance`
    pub fn make_balance(left: Set<T>, value: T, right: Set<T>) -> Self {
        Self::balance(left, value, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    #[derive(Debug, Clone)]
    enum Op {
        Add(i64),
        Remove(i64),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![(0i64..64).prop_map(Op::Add), (0i64..64).prop_map(Op::Remove)]
    }

    proptest! {
        /// `add_owned` = `add` (elements, shape, the same set when present)
        /// on sets built by unions/removals (whose subtrees may be
        /// unbalanced), shared or not
        #[test]
        fn add_owned_is_add(a in proptest::collection::vec(0i64..80, 0..60),
                            b in proptest::collection::vec(0i64..80, 0..60),
                            rm in proptest::collection::vec(0i64..80, 0..20),
                            adds in proptest::collection::vec((0i64..80, any::<bool>()), 0..60)) {
            let sa = a.iter().fold(Set::empty(), |s, x| s.add(*x));
            let sb = b.iter().fold(Set::empty(), |s, x| s.add(*x));
            let mut s = rm.iter().fold(Set::union(&sa, &sb), |s, x| s.remove(x));
            for (x, share) in adds {
                let expected = s.add(x);
                let held = if share { Some(s.clone()) } else { None };
                let before = held.as_ref().map(|h| h.shape());
                s = s.add_owned(x);
                prop_assert_eq!(s.shape(), expected.shape());
                if let Some(h) = held {
                    prop_assert_eq!(Some(h.shape()), before);
                }
            }
        }

        #[test]
        fn behaves_like_btreeset(ops in proptest::collection::vec(op(), 0..300)) {
            let mut s = Set::empty();
            let mut m = BTreeSet::new();
            for o in ops {
                match o {
                    Op::Add(x) => { s = s.add(x); m.insert(x); }
                    Op::Remove(x) => { s = s.remove(&x); m.remove(&x); }
                }
                prop_assert!(s.check_invariants());
                prop_assert_eq!(s.size() as usize, m.len());
            }
            prop_assert_eq!(s.elements(), m.iter().copied().collect::<Vec<_>>());
            for x in 0..64 { prop_assert_eq!(s.mem(&x), m.contains(&x)); }
            prop_assert_eq!(s.min_elt().copied(), m.first().copied());
            prop_assert_eq!(s.max_elt().copied(), m.last().copied());
        }

        #[test]
        fn add_existing_and_remove_missing_are_physically_identity(
            xs in proptest::collection::vec(0i64..50, 1..50), y in 50i64..100)
        {
            let s = xs.iter().fold(Set::empty(), |s, x| s.add(*x));
            prop_assert!(same(&s.add(xs[0]), &s));
            prop_assert!(same(&s.remove(&y), &s));
        }

        #[test]
        fn persistence(xs in proptest::collection::vec(0i64..100, 0..100), y in 0i64..100) {
            let s = xs.iter().fold(Set::empty(), |s, x| s.add(*x));
            let before = s.elements();
            let _t = s.add(y).remove(&xs.first().copied().unwrap_or(0));
            prop_assert_eq!(s.elements(), before);
        }
    }

    #[test]
    fn random_covers_every_element() {
        let s = (0..37).fold(Set::empty(), |s, x| s.add(x));
        let mut rs = State::make(&[3]);
        let mut seen = BTreeSet::new();
        for _ in 0..5000 {
            seen.insert(*s.random(&mut rs).unwrap());
        }
        assert_eq!(seen.len(), 37);
        assert!(Set::<i64>::empty().random(&mut rs).is_none());
    }

    #[test]
    fn find_acc_is_post_order() {
        // add 1,2,3 -> balanced? heights differ by <=2 so no rotation: 1 -> (.,1,2) -> (.,1,(.,2,3))
        let s = Set::empty().add(1).add(2).add(3);
        let order: Vec<i64> = (0..3).map(|i| *s.find_acc(i).unwrap()).collect();
        // post-order of 1(right: 2(right: 3)) = 3,2,1
        assert_eq!(order, vec![3, 2, 1]);
    }
}
