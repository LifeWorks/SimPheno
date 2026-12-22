//! Persistent AVL map: exact port of `SetMap.Make(Ord).Map`.
//!
//! Most results only depend on contents (iteration is in key order), but the
//! tree *shape* is observable through `filter_one` (pre-order search) and
//! through the quirky `union` (see below), so `balance`, `add`, `remove`,
//! `merge`, `join` and `split` follow the OCaml code line by line. Shape is
//! checked against the oracle in `tests/oracle_map.rs`.
//!
//! The `*_with_logs` variants are only used by KaSa (Tier B) and are not
//! ported here.

use crate::set::Set;
use std::cmp::Ordering;
use crate::src_rc::SRc;

#[derive(Debug)]
struct Node<K, V> {
    left: Map<K, V>,
    key: K,
    data: V,
    right: Map<K, V>,
    /// height (top 8 bits) and size (low 56 bits): one word, so that a
    /// node is as small as OCaml's (`Node of {l; v; r; h; s}`)
    hs: u64,
}

const SIZE_BITS: u32 = 56;

impl<K, V> Node<K, V> {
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
pub struct Map<K, V>(Option<SRc<Node<K, V>>>);

impl<K, V> Clone for Map<K, V> {
    fn clone(&self) -> Self {
        Map(self.0.clone())
    }
}

impl<K, V> Default for Map<K, V> {
    fn default() -> Self {
        Map(None)
    }
}

fn same<K, V>(a: &Map<K, V>, b: &Map<K, V>) -> bool {
    match (&a.0, &b.0) {
        (None, None) => true,
        (Some(x), Some(y)) => SRc::ptr_eq(x, y),
        _ => false,
    }
}

impl<K: Ord + Clone, V: Clone> Map<K, V> {
    pub fn empty() -> Self {
        Map(None)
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

    fn node(left: Self, key: K, data: V, right: Self) -> Self {
        let hl = left.height();
        let hr = right.height();
        let size = 1 + left.size() + right.size();
        Map(Some(SRc::new(Node {
            left,
            key,
            data,
            right,
            hs: pack_hs(1 + if hl > hr { hl } else { hr }, size),
        })))
    }

    /// `root`: the binding stored at the root (shape-dependent).
    pub fn root(&self) -> Option<(&K, &V)> {
        self.0.as_ref().map(|n| (&n.key, &n.data))
    }

    pub fn max_key(&self) -> Option<&K> {
        let mut m = self;
        loop {
            let n = m.0.as_ref()?;
            if n.right.is_empty() {
                return Some(&n.key);
            }
            m = &n.right;
        }
    }

    pub fn min_elt(&self) -> Option<(&K, &V)> {
        let mut m = self;
        loop {
            let n = m.0.as_ref()?;
            if n.left.is_empty() {
                return Some((&n.key, &n.data));
            }
            m = &n.left;
        }
    }

    fn balance(left: Self, key: K, data: V, right: Self) -> Self {
        let hl = left.height();
        let hr = right.height();
        if hl > hr + 2 {
            if let Some(l) = &left.0 {
                if l.left.height() >= l.right.height() {
                    return Self::node(
                        l.left.clone(),
                        l.key.clone(),
                        l.data.clone(),
                        Self::node(l.right.clone(), key, data, right),
                    );
                } else if let Some(lr) = &l.right.0 {
                    return Self::node(
                        Self::node(l.left.clone(), l.key.clone(), l.data.clone(), lr.left.clone()),
                        lr.key.clone(),
                        lr.data.clone(),
                        Self::node(lr.right.clone(), key, data, right),
                    );
                }
            }
            debug_assert!(false, "SetMap.Map balance: invariant broken (left)");
            Self::node(left, key, data, right)
        } else if hr > hl + 2 {
            if let Some(r) = &right.0 {
                if r.right.height() >= r.left.height() {
                    return Self::node(
                        Self::node(left, key, data, r.left.clone()),
                        r.key.clone(),
                        r.data.clone(),
                        r.right.clone(),
                    );
                } else if let Some(rl) = &r.left.0 {
                    return Self::node(
                        Self::node(left, key, data, rl.left.clone()),
                        rl.key.clone(),
                        rl.data.clone(),
                        Self::node(rl.right.clone(), r.key.clone(), r.data.clone(), r.right.clone()),
                    );
                }
            }
            debug_assert!(false, "SetMap.Map balance: invariant broken (right)");
            Self::node(left, key, data, right)
        } else {
            Self::node(left, key, data, right)
        }
    }

    /// OCaml `add`: on an existing key the node keeps the *old* key value
    /// (`key_map`) and replaces the data; no rebalancing.
    pub fn add(&self, key: K, data: V) -> Self {
        match &self.0 {
            None => Self::node(Self::empty(), key, data, Self::empty()),
            Some(n) => match key.cmp(&n.key) {
                Ordering::Equal => Self::node(n.left.clone(), n.key.clone(), data, n.right.clone()),
                Ordering::Less => Self::balance(n.left.add(key, data), n.key.clone(), n.data.clone(), n.right.clone()),
                Ordering::Greater => Self::balance(n.left.clone(), n.key.clone(), n.data.clone(), n.right.add(key, data)),
            },
        }
    }

    /// `add key data map` on a map the caller owns: the same result (and
    /// shape) as [`Map::add`], but the nodes of the path that nobody else
    /// references are reused instead of copied (for maps updated linearly,
    /// where OCaml's allocation is cheap and Rust's is not)
    pub fn add_owned(self, key: K, data: V) -> Self {
        match self.0 {
            None => Self::node(Self::empty(), key, data, Self::empty()),
            Some(rc) => match SRc::try_unwrap(rc) {
                Err(rc) => Map(Some(rc)).add(key, data),
                Ok(n) => {
                    let Node { left, key: k, data: d, right, hs: _ } = n;
                    match key.cmp(&k) {
                        Ordering::Equal => Self::node(left, k, data, right),
                        Ordering::Less => Self::balance(left.add_owned(key, data), k, d, right),
                        Ordering::Greater => Self::balance(left, k, d, right.add_owned(key, data)),
                    }
                }
            },
        }
    }

    /// OCaml `extract_min_binding map key data map'` where the tree being
    /// dismantled is `Node(map, key, data, map')`.
    fn extract_min_binding(map: &Self, key: K, data: V, map2: Self) -> ((K, V), Self) {
        match &map.0 {
            None => ((key, data), map2),
            Some(n) => {
                let (min, left2) = Self::extract_min_binding(&n.left, n.key.clone(), n.data.clone(), n.right.clone());
                (min, Self::balance(left2, key, data, map2))
            }
        }
    }

    pub fn merge(map1: &Self, map2: &Self) -> Self {
        match (&map1.0, &map2.0) {
            (None, _) => map2.clone(),
            (Some(_), None) => map1.clone(),
            (Some(_), Some(n2)) => {
                let ((k3, d3), left2) =
                    Self::extract_min_binding(&n2.left, n2.key.clone(), n2.data.clone(), n2.right.clone());
                Self::balance(map1.clone(), k3, d3, left2)
            }
        }
    }

    /// OCaml `remove`: always rebuilds the path (no physical-equality
    /// shortcut, unlike `Set.remove`).
    pub fn remove(&self, key: &K) -> Self {
        match &self.0 {
            None => Self::empty(),
            Some(n) => match key.cmp(&n.key) {
                Ordering::Equal => Self::merge(&n.left, &n.right),
                Ordering::Less => Self::balance(n.left.remove(key), n.key.clone(), n.data.clone(), n.right.clone()),
                Ordering::Greater => Self::balance(n.left.clone(), n.key.clone(), n.data.clone(), n.right.remove(key)),
            },
        }
    }

    /// OCaml `pop`: returns the map itself (same Rc) when the key is absent.
    pub fn pop(&self, key: &K) -> (Option<V>, Self) {
        match &self.0 {
            None => (None, self.clone()),
            Some(n) => match key.cmp(&n.key) {
                Ordering::Equal => (Some(n.data.clone()), Self::merge(&n.left, &n.right)),
                Ordering::Less => match n.left.pop(key) {
                    (None, _) => (None, self.clone()),
                    (o, t) => (o, Self::balance(t, n.key.clone(), n.data.clone(), n.right.clone())),
                },
                Ordering::Greater => match n.right.pop(key) {
                    (None, _) => (None, self.clone()),
                    (o, t) => (o, Self::balance(n.left.clone(), n.key.clone(), n.data.clone(), t)),
                },
            },
        }
    }

    pub fn join(left: Self, key: K, data: V, right: Self) -> Self {
        let m = Self::balance(left, key, data, right);
        match &m.0 {
            Some(n) => {
                let h = n.left.height() - n.right.height();
                if !(-2..=2).contains(&h) {
                    Self::join(n.left.clone(), n.key.clone(), n.data.clone(), n.right.clone())
                } else {
                    m
                }
            }
            // unreachable: balance never returns Empty
            None => m,
        }
    }

    pub fn split(&self, key: &K) -> (Self, Option<V>, Self) {
        match &self.0 {
            None => (Self::empty(), None, Self::empty()),
            Some(n) => match key.cmp(&n.key) {
                Ordering::Equal => (n.left.clone(), Some(n.data.clone()), n.right.clone()),
                Ordering::Less => {
                    let (l2, d2, r2) = n.left.split(key);
                    (l2, d2, Self::join(r2, n.key.clone(), n.data.clone(), n.right.clone()))
                }
                Ordering::Greater => {
                    let (l2, d2, r2) = n.right.split(key);
                    (Self::join(n.left.clone(), n.key.clone(), n.data.clone(), l2), d2, r2)
                }
            },
        }
    }

    pub fn find_option(&self, key: &K) -> Option<&V> {
        let mut m = self;
        loop {
            let n = m.0.as_ref()?;
            match key.cmp(&n.key) {
                Ordering::Equal => return Some(&n.data),
                Ordering::Less => m = &n.left,
                Ordering::Greater => m = &n.right,
            }
        }
    }

    pub fn find_default(&self, default: V, key: &K) -> V {
        self.find_option(key).cloned().unwrap_or(default)
    }

    pub fn mem(&self, key: &K) -> bool {
        self.find_option(key).is_some()
    }

    /// OCaml `diff_pred`: returns the bindings of each map that are not
    /// "equal" (per `pred map2_data map1_data`) in the other.
    pub fn diff_pred(&self, other: &Self, pred: &dyn Fn(&V, &V) -> bool) -> (Self, Self) {
        match &self.0 {
            None => (Self::empty(), other.clone()),
            Some(n) => {
                let (l2, d2, r2) = other.split(&n.key);
                let (ol1, ol2) = n.left.diff_pred(&l2, pred);
                let (or1, or2) = n.right.diff_pred(&r2, pred);
                match d2 {
                    Some(x) if pred(&x, &n.data) => (Self::merge(&ol1, &or1), Self::merge(&ol2, &or2)),
                    Some(x) => (
                        Self::join(ol1, n.key.clone(), n.data.clone(), or1),
                        Self::join(ol2, n.key.clone(), x, or2),
                    ),
                    None => (Self::join(ol1, n.key.clone(), n.data.clone(), or1), Self::merge(&ol2, &or2)),
                }
            }
        }
    }

    /// OCaml `diff` (structural equality on data).
    pub fn diff(&self, other: &Self) -> (Self, Self)
    where
        V: PartialEq,
    {
        self.diff_pred(other, &|a, b| a == b)
    }

    /// OCaml `union`: the bindings of both maps, `other`'s data winning on a
    /// shared key.
    ///
    /// **Upstream bug UB-8, fixed here:** when `map1` is lower than `map2`,
    /// OCaml re-inserts `map1`'s root key (`value1`) where `map2`'s root key
    /// belongs (the result can be a non-search tree with a missing key), and
    /// on a shared key `map1` wins in that branch. The fix uses `map2`'s root
    /// key and data there (map2 wins in both branches; the branch where
    /// `map1` is at least as tall is unchanged). `union` has no caller in the
    /// tools (latent); `tests/oracle_map.rs` compares with OCaml where the
    /// fixed branch is not reached and checks the fixed semantics elsewhere.
    pub fn union(&self, other: &Self) -> Self {
        match (&self.0, &other.0) {
            (None, _) => other.clone(),
            (_, None) => self.clone(),
            (Some(n1), Some(n2)) => {
                if n1.height() >= n2.height() {
                    let (l2, od2, r2) = other.split(&n1.key);
                    Self::join(
                        n1.left.union(&l2),
                        n1.key.clone(),
                        od2.unwrap_or_else(|| n1.data.clone()),
                        n1.right.union(&r2),
                    )
                } else {
                    let (l1, _, r1) = self.split(&n2.key);
                    Self::join(l1.union(&n2.left), n2.key.clone(), n2.data.clone(), r1.union(&n2.right))
                }
            }
        }
    }

    /// OCaml `update map1 map2`: bindings of map2 override those of map1.
    pub fn update(&self, other: &Self) -> Self {
        if same(self, other) {
            return other.clone();
        }
        match &self.0 {
            None => other.clone(),
            Some(n) => {
                let (l2, d2, r2) = other.split(&n.key);
                Self::join(
                    n.left.update(&l2),
                    n.key.clone(),
                    d2.unwrap_or_else(|| n.data.clone()),
                    n.right.update(&r2),
                )
            }
        }
    }

    /// OCaml `map2 f m m'`: union where common keys get `f d d'`.
    pub fn map2(&self, other: &Self, f: &dyn Fn(&V, &V) -> V) -> Self {
        match &self.0 {
            None => other.clone(),
            Some(n) => {
                let (l2, d2, r2) = other.split(&n.key);
                Self::join(
                    n.left.map2(&l2, f),
                    n.key.clone(),
                    match d2 {
                        None => n.data.clone(),
                        Some(d2) => f(&n.data, &d2),
                    },
                    n.right.map2(&r2, f),
                )
            }
        }
    }

    /// Pre-order search (node, then left, then right): shape-dependent.
    pub fn filter_one(&self, p: &mut dyn FnMut(&K, &V) -> bool) -> Option<(&K, &V)> {
        let n = self.0.as_ref()?;
        if p(&n.key, &n.data) {
            return Some((&n.key, &n.data));
        }
        match n.left.filter_one(p) {
            None => n.right.filter_one(p),
            out => out,
        }
    }

    /// OCaml evaluates `p key data && for_all p right && for_all p left`.
    pub fn for_all(&self, p: &mut dyn FnMut(&K, &V) -> bool) -> bool {
        match &self.0 {
            None => true,
            Some(n) => p(&n.key, &n.data) && n.right.for_all(p) && n.left.for_all(p),
        }
    }

    /// In-order (ascending keys).
    pub fn iter(&self, f: &mut dyn FnMut(&K, &V)) {
        if let Some(n) = &self.0 {
            n.left.iter(f);
            f(&n.key, &n.data);
            n.right.iter(f);
        }
    }

    /// In-order (ascending keys).
    pub fn fold<A>(&self, acc: A, f: &mut dyn FnMut(&K, &V, A) -> A) -> A {
        match &self.0 {
            None => acc,
            Some(n) => {
                let acc = n.left.fold(acc, f);
                let acc = f(&n.key, &n.data, acc);
                n.right.fold(acc, f)
            }
        }
    }

    /// Ascending-key fold that stops at the first `Err` (OCaml monadic folds
    /// thread an error value; callers that need to stop use `Result`).
    pub fn try_fold<A, E>(&self, acc: A, f: &mut dyn FnMut(&K, &V, A) -> Result<A, E>) -> Result<A, E> {
        match &self.0 {
            None => Ok(acc),
            Some(n) => {
                let acc = n.left.try_fold(acc, f)?;
                let acc = f(&n.key, &n.data, acc)?;
                n.right.try_fold(acc, f)
            }
        }
    }

    /// Shape-preserving map (OCaml `mapi`: left, then data, then right).
    pub fn mapi<W: Clone>(&self, f: &mut dyn FnMut(&K, &V) -> W) -> Map<K, W> {
        match &self.0 {
            None => Map(None),
            Some(n) => {
                let l = n.left.mapi(f);
                let d = f(&n.key, &n.data);
                let r = n.right.mapi(f);
                Map::<K, W>::node(l, n.key.clone(), d, r)
            }
        }
    }

    pub fn map<W: Clone>(&self, f: &mut dyn FnMut(&V) -> W) -> Map<K, W> {
        self.mapi(&mut |_, v| f(v))
    }

    pub fn bindings(&self) -> Vec<(K, V)> {
        let mut out = Vec::with_capacity(self.size().max(0) as usize);
        self.iter(&mut |k, v| out.push((k.clone(), v.clone())));
        out
    }

    pub fn keys(&self) -> Vec<K> {
        let mut out = Vec::with_capacity(self.size().max(0) as usize);
        self.iter(&mut |k, _| out.push(k.clone()));
        out
    }

    /// OCaml `compare cmp`: lexicographic on (key, data) in key order.
    pub fn compare_with(&self, other: &Self, cmp: &mut dyn FnMut(&V, &V) -> Ordering) -> Ordering {
        let a = self.bindings();
        let b = other.bindings();
        for ((k1, d1), (k2, d2)) in a.iter().zip(b.iter()) {
            match k1.cmp(k2) {
                Ordering::Equal => {}
                c => return c,
            }
            match cmp(d1, d2) {
                Ordering::Equal => {}
                c => return c,
            }
        }
        a.len().cmp(&b.len())
    }

    pub fn equal_with(&self, other: &Self, eq: &mut dyn FnMut(&V, &V) -> bool) -> bool {
        self.compare_with(other, &mut |a, b| if eq(a, b) { Ordering::Equal } else { Ordering::Greater })
            == Ordering::Equal
    }

    /// OCaml `fold_restriction` / `monadic_fold_restriction` without logs:
    /// fold over the keys of `set` that are bound in `self`, ascending.
    pub fn fold_restriction<A>(&self, set: &Set<K>, acc: A, f: &mut dyn FnMut(&K, &V, A) -> A) -> A {
        let mut acc = acc;
        for k in set.elements() {
            if let Some(v) = self.find_option(&k) {
                acc = f(&k, v, acc);
            }
        }
        acc
    }

    pub fn from_bindings(it: impl IntoIterator<Item = (K, V)>) -> Self {
        it.into_iter().fold(Self::empty(), |m, (k, v)| m.add(k, v))
    }

    /// Pre-order dump `(key, height)` of the tree, for shape tests.
    pub fn shape(&self) -> Vec<(K, i64)> {
        fn go<K: Clone, V>(m: &Map<K, V>, out: &mut Vec<(K, i64)>) {
            if let Some(n) = &m.0 {
                out.push((n.key.clone(), n.height()));
                go(&n.left, out);
                go(&n.right, out);
            }
        }
        let mut out = Vec::new();
        go(self, &mut out);
        out
    }

    /// Search-tree + cached size/height invariants, plus, when `strict`, the
    /// AVL balance (height difference of at most 2). Trees built by `add`,
    /// `remove` and `pop` are strict; `split`, `update`, `diff`, `map2` go
    /// through OCaml's `join`, which only rebalances the root, so their
    /// subtrees can be off by 3 or more (confirmed against the oracle).
    pub fn check_invariants(&self, strict: bool) -> Result<(), String> {
        fn go<K: Ord + Clone, V: Clone>(m: &Map<K, V>, lo: Option<&K>, hi: Option<&K>, strict: bool) -> Result<(i64, i64), String> {
            match &m.0 {
                None => Ok((0, 0)),
                Some(n) => {
                    if lo.is_some_and(|lo| n.key <= *lo) || hi.is_some_and(|hi| n.key >= *hi) {
                        return Err("search order violated".into());
                    }
                    let (hl, sl) = go(&n.left, lo, Some(&n.key), strict)?;
                    let (hr, sr) = go(&n.right, Some(&n.key), hi, strict)?;
                    if strict && (hl - hr).abs() > 2 {
                        return Err(format!("unbalanced: {hl} vs {hr}"));
                    }
                    let h = 1 + hl.max(hr);
                    if h != n.height() || 1 + sl + sr != n.size() {
                        return Err("cached height/size wrong".into());
                    }
                    Ok((h, 1 + sl + sr))
                }
            }
        }
        go(self, None, None, strict).map(|_| ())
    }
}

impl<K: Ord + Clone, V: Clone + PartialEq> PartialEq for Map<K, V> {
    /// contents equality (OCaml `equal (=)`), not shape
    fn eq(&self, other: &Self) -> bool {
        self.bindings() == other.bindings()
    }
}

/// Structural access for the `SetMap` `*_with_logs` functions (ported in
/// `kappa-toolset::map_wrapper`, Phase 7): they follow the OCaml code on
/// the tree itself.
impl<K: Ord + Clone, V: Clone> Map<K, V> {
    /// `Private.Node (left, key, data, right, _, _)`: the root, if any
    #[allow(clippy::type_complexity)]
    pub fn view(&self) -> Option<(&Map<K, V>, &K, &V, &Map<K, V>)> {
        self.0.as_deref().map(|n| (&n.left, &n.key, &n.data, &n.right))
    }

    /// `Private.node left key data right` (no balancing)
    pub fn make_node(left: Self, key: K, data: V, right: Self) -> Self {
        Self::node(left, key, data, right)
    }

    /// OCaml `balance`
    pub fn make_balance(left: Self, key: K, data: V, right: Self) -> Self {
        Self::balance(left, key, data, right)
    }

    /// Physical equality (`==`)
    pub fn ptr_eq(&self, other: &Self) -> bool {
        same(self, other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    #[derive(Debug, Clone)]
    enum Op {
        Add(i64, i64),
        Remove(i64),
        Pop(i64),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (0i64..64, any::<i64>()).prop_map(|(k, v)| Op::Add(k, v)),
            (0i64..64).prop_map(Op::Remove),
            (0i64..64).prop_map(Op::Pop),
        ]
    }

    proptest! {
        #[test]
        fn behaves_like_btreemap(ops in prop::collection::vec(op(), 0..300)) {
            let mut m: Map<i64, i64> = Map::empty();
            let mut r = BTreeMap::new();
            for o in ops {
                match o {
                    Op::Add(k, v) => { m = m.add(k, v); r.insert(k, v); }
                    Op::Remove(k) => { m = m.remove(&k); r.remove(&k); }
                    Op::Pop(k) => {
                        let (got, m2) = m.pop(&k);
                        prop_assert_eq!(got, r.remove(&k));
                        m = m2;
                    }
                }
                prop_assert_eq!(m.check_invariants(true), Ok(()));
                prop_assert_eq!(m.size() as usize, r.len());
            }
            prop_assert_eq!(m.bindings(), r.into_iter().collect::<Vec<_>>());
        }

        #[test]
        fn split_update_diff_map2(a in prop::collection::btree_map(0i64..50, 0i64..4, 0..40),
                                  b in prop::collection::btree_map(0i64..50, 0i64..4, 0..40),
                                  pivot in 0i64..50) {
            let ma = Map::from_bindings(a.clone());
            let mb = Map::from_bindings(b.clone());
            let (l, d, r) = ma.split(&pivot);
            prop_assert_eq!(l.check_invariants(false).and(r.check_invariants(false)), Ok(()));
            prop_assert_eq!(d, a.get(&pivot).copied());
            prop_assert!(l.keys().iter().all(|k| *k < pivot) && r.keys().iter().all(|k| *k > pivot));
            prop_assert_eq!(l.size() + r.size() + i64::from(d.is_some()), ma.size());

            let u = ma.update(&mb);
            let mut ru = a.clone();
            ru.extend(b.iter().map(|(k, v)| (*k, *v)));
            prop_assert_eq!(u.check_invariants(false), Ok(()));
            prop_assert_eq!(u.bindings(), ru.into_iter().collect::<Vec<_>>());

            let (d1, d2) = ma.diff(&mb);
            let e1: Vec<_> = a.iter().filter(|(k, v)| b.get(k) != Some(v)).map(|(k, v)| (*k, *v)).collect();
            let e2: Vec<_> = b.iter().filter(|(k, v)| a.get(k) != Some(v)).map(|(k, v)| (*k, *v)).collect();
            prop_assert_eq!(d1.bindings(), e1);
            prop_assert_eq!(d2.bindings(), e2);

            let s = ma.map2(&mb, &|x, y| x * 10 + y);
            let mut rs = b.clone();
            for (k, v) in &a { let w = b.get(k).map_or(*v, |y| v * 10 + y); rs.insert(*k, w); }
            prop_assert_eq!(s.bindings(), rs.into_iter().collect::<Vec<_>>());
        }
    }

    proptest! {
        /// `add_owned` = `add` (bindings and shape), whether or not the
        /// nodes are shared, and the shared version is not modified
        #[test]
        fn add_owned_is_add(ops in prop::collection::vec((0i64..64, any::<i64>(), any::<bool>()), 0..300)) {
            let mut m: Map<i64, i64> = Map::empty();
            let mut keep = Vec::new();
            for (k, v, share) in ops {
                let expected = m.add(k, v);
                let before = (m.bindings(), m.shape());
                let held = if share { Some(m.clone()) } else { None };
                m = m.add_owned(k, v);
                prop_assert_eq!(m.bindings(), expected.bindings());
                prop_assert_eq!(m.shape(), expected.shape());
                if let Some(h) = held {
                    prop_assert_eq!((h.bindings(), h.shape()), before);
                    keep.push(h);
                }
            }
        }
    }

    #[test]
    fn pop_absent_returns_same_tree() {
        let m = Map::from_bindings((0..20).map(|i| (i * 2, i)));
        let (o, m2) = m.pop(&3);
        assert_eq!(o, None);
        assert!(same(&m, &m2));
    }

    #[test]
    fn add_existing_keeps_shape() {
        let m = Map::from_bindings((0..50).map(|i| (i, i)));
        let m2 = m.add(17, -1);
        assert_eq!(m.shape(), m2.shape());
        assert_eq!(m2.find_option(&17), Some(&-1));
    }
}
