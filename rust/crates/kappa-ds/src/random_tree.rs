//! Exact port of `core/dataStructures/random_tree.ml` (determinism item D2):
//! the sum tree from which the simulator picks the next rule.
//!
//! Faithfully reproduced quirks (do not "fix" without a DEVIATIONS.md entry):
//! * ids are mapped to tree slots **lazily, on first access** by `add`,
//!   `find` or `is_infinite` (`mask`), so the layout depends on access order;
//! * `find` is therefore not read-only. Use `peek`/`lockstep_hash` for inspection;
//! * a node's own weight is tested before its left/right subtrees in `random`;
//! * `copy` drops the set of infinite-weight slots (`inf_list = empty`), and
//!   `copy_in` copies neither the mask nor `inf_list`, exactly like OCaml.

use crate::set::Set;
use ocaml_compat::lockstep::Hasher;
use ocaml_compat::random::State;
use crate::fxhash::{map_with_capacity, FxHashMap};

#[derive(Debug, Clone, PartialEq)]
pub enum TreeError {
    /// `failwith "Negative value forbidden in Random_tree"`
    NegativeWeight(f64),
    /// more distinct ids than slots (OCaml: Invalid_argument "index out of bounds")
    OutOfSlots,
    /// `invalid_arg "Random_tree: incoherent hash"`
    IncoherentHash,
    /// `raise Not_found` from `random`
    NotFound,
}

#[derive(Debug, Clone)]
pub struct RandomTree {
    mask: FxHashMap<i64, usize>,
    unmask: FxHashMap<usize, i64>,
    new_mask: usize,
    inf_list: Set<i64>,
    size: usize,
    weight_of_nodes: Vec<f64>,
    weight_of_subtrees: Vec<f64>,
    unbalanced_events_by_layer: Vec<Vec<usize>>, // OCaml lists: head = last pushed
    unbalanced_events: Vec<bool>,
    layer: Vec<usize>,
    consistent: bool,
}

impl RandomTree {
    pub fn create(n: usize) -> Self {
        let mut layer = vec![0usize; n + 1];
        // aux k current_layer layer_end, starting at aux 1 1 1
        let (mut k, mut current_layer, mut layer_end) = (1usize, 1usize, 1usize);
        while k <= n {
            if k > layer_end {
                current_layer += 1;
                layer_end = 2 * layer_end + 1;
            } else {
                layer[k] = current_layer;
                k += 1;
            }
        }
        RandomTree {
            mask: map_with_capacity(n + 1),
            unmask: map_with_capacity(n + 1),
            new_mask: 1,
            inf_list: Set::empty(),
            size: n,
            weight_of_nodes: vec![0.; n + 1],
            weight_of_subtrees: vec![0.; n + 1],
            unbalanced_events_by_layer: vec![Vec::new(); layer[n] + 1],
            unbalanced_events: vec![false; n + 1],
            layer,
            consistent: true,
        }
    }

    fn mask(&mut self, i: i64) -> Result<usize, TreeError> {
        if let Some(&m) = self.mask.get(&i) {
            return Ok(m);
        }
        let m = self.new_mask;
        if m > self.size {
            // OCaml would fail later on the array access; fail early here
            return Err(TreeError::OutOfSlots);
        }
        self.new_mask = m + 1;
        self.mask.insert(i, m);
        self.unmask.insert(m, i);
        Ok(m)
    }

    fn unmask(&self, m: usize) -> Result<i64, TreeError> {
        self.unmask.get(&m).copied().ok_or(TreeError::IncoherentHash)
    }

    pub fn is_infinite(&mut self, i: i64) -> Result<bool, TreeError> {
        let m = self.mask(i)?;
        Ok(self.inf_list.mem(&(m as i64)))
    }

    /// OCaml `find`: **allocates a slot on first access**.
    pub fn find(&mut self, i: i64) -> Result<f64, TreeError> {
        let m = self.mask(i)?;
        Ok(self.weight_of_nodes[m])
    }

    /// Side-effect-free read: `None` if `i` has no slot yet.
    pub fn peek(&self, i: i64) -> Option<f64> {
        self.mask.get(&i).map(|&m| self.weight_of_nodes[m])
    }

    fn declare_unbalanced(&mut self, i: usize) {
        if !self.unbalanced_events[i] {
            let l = self.layer[i];
            self.unbalanced_events[i] = true;
            self.unbalanced_events_by_layer[l].push(i);
        }
        self.consistent = false;
    }

    fn update_structure(&mut self) {
        if self.consistent {
            return;
        }
        let n_layer = self.layer[self.size];
        let mut k = n_layer;
        while k != 0 {
            let l = std::mem::take(&mut self.unbalanced_events_by_layer[k]);
            // OCaml List.iter over a list built by prepending: most recent first
            for &i in l.iter().rev() {
                let left = if 2 * i > self.size { 0. } else { self.weight_of_subtrees[2 * i] };
                let right = if 2 * i + 1 > self.size { 0. } else { self.weight_of_subtrees[2 * i + 1] };
                // same association as OCaml: (node +. left) +. right
                self.weight_of_subtrees[i] = self.weight_of_nodes[i] + left + right;
                self.unbalanced_events[i] = false;
                if i != 1 {
                    self.declare_unbalanced(i / 2);
                }
            }
            k -= 1;
        }
        self.consistent = true;
    }

    pub fn add(&mut self, i: i64, w: f64) -> Result<(), TreeError> {
        let m = self.mask(i)?;
        if w < 0. {
            return Err(TreeError::NegativeWeight(w));
        }
        let w = if w == f64::INFINITY {
            self.inf_list = self.inf_list.add(m as i64);
            0.
        } else {
            self.inf_list = self.inf_list.remove(&(m as i64));
            w
        };
        self.weight_of_nodes[m] = w;
        self.declare_unbalanced(m);
        Ok(())
    }

    pub fn total(&mut self) -> f64 {
        if self.inf_list.is_empty() {
            self.update_structure();
            if self.size == 0 {
                0.
            } else {
                self.weight_of_subtrees[1]
            }
        } else {
            f64::INFINITY
        }
    }

    /// OCaml `random`: returns (id, weight).
    pub fn random(&mut self, rs: &mut State) -> Result<(i64, f64), TreeError> {
        if let Some(&x) = self.inf_list.random(rs) {
            return Ok((self.unmask(x as usize)?, f64::INFINITY));
        }
        self.update_structure();
        let a = self.total();
        if a <= 0. {
            return Err(TreeError::NotFound);
        }
        let mut r = rs.float(a);
        let mut i = 1usize;
        loop {
            let node = self.weight_of_nodes[i];
            if r < node {
                return Ok((self.unmask(i)?, node));
            } else if 2 * i > self.size {
                return Err(TreeError::NotFound);
            }
            let r2 = r - node;
            let lson = 2 * i;
            let rson = 2 * i + 1;
            let left = self.weight_of_subtrees[lson];
            if r2 < left {
                i = lson;
                r = r2;
            } else if rson > self.size {
                return Err(TreeError::NotFound);
            } else {
                i = rson;
                r = r2 - left;
            }
        }
    }

    /// OCaml `copy` (note: `inf_list` is reset to empty, as in OCaml).
    pub fn copy(&self) -> Self {
        let mut t = self.clone();
        t.inf_list = Set::empty();
        t
    }

    /// OCaml `copy_in t1 t2`: copies weights/layout bookkeeping of `self` into
    /// `t2` (not the mask nor `inf_list`).
    pub fn copy_in(&self, t2: &mut RandomTree) {
        t2.weight_of_nodes.clone_from(&self.weight_of_nodes);
        t2.weight_of_subtrees.clone_from(&self.weight_of_subtrees);
        t2.layer.clone_from(&self.layer);
        t2.unbalanced_events.clone_from(&self.unbalanced_events);
        t2.unbalanced_events_by_layer.clone_from(&self.unbalanced_events_by_layer);
        t2.consistent = self.consistent;
    }

    /// Same as OCaml `Random_tree.lockstep_hash n t`.
    pub fn lockstep_hash(&self, n: i64) -> String {
        let mut h = Hasher::new();
        for i in 0..n {
            match self.mask.get(&i) {
                None => {
                    h.feed_int(-1);
                    h.feed_float(0.);
                }
                Some(&m) => {
                    h.feed_int(m as i64);
                    h.feed_float(self.weight_of_nodes[m]);
                }
            }
        }
        h.hex()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_is_sum_and_pick_follows_weights() {
        let mut t = RandomTree::create(10);
        let w = [1.0, 2.0, 0.0, 4.0, 3.0];
        for (i, x) in w.iter().enumerate() {
            t.add(i as i64, *x).unwrap();
        }
        assert_eq!(t.total(), 10.0);
        let mut rs = State::make(&[1]);
        let mut counts = [0usize; 5];
        let n = 200_000;
        for _ in 0..n {
            let (i, _) = t.random(&mut rs).unwrap();
            counts[i as usize] += 1;
        }
        assert_eq!(counts[2], 0, "zero weight never picked");
        for (i, x) in w.iter().enumerate() {
            let p = counts[i] as f64 / n as f64;
            assert!((p - x / 10.0).abs() < 0.005, "id {i}: {p}");
        }
    }

    #[test]
    fn infinite_weights_win() {
        let mut t = RandomTree::create(4);
        t.add(0, 5.0).unwrap();
        t.add(3, f64::INFINITY).unwrap();
        assert_eq!(t.total(), f64::INFINITY);
        let mut rs = State::make(&[1]);
        assert_eq!(t.random(&mut rs).unwrap(), (3, f64::INFINITY));
        t.add(3, 1.0).unwrap();
        assert_eq!(t.total(), 6.0);
    }

    #[test]
    fn errors() {
        let mut t = RandomTree::create(1);
        assert_eq!(t.add(0, -1.0), Err(TreeError::NegativeWeight(-1.0)));
        let mut rs = State::make(&[1]);
        assert_eq!(t.random(&mut rs), Err(TreeError::NotFound));
        assert_eq!(t.add(1, 1.0), Err(TreeError::OutOfSlots));
    }

    #[test]
    fn find_allocates_slot_peek_does_not() {
        let mut t = RandomTree::create(3);
        assert_eq!(t.peek(2), None);
        assert_eq!(t.find(2).unwrap(), 0.0);
        assert_eq!(t.peek(2), Some(0.0));
        t.add(0, 1.0).unwrap();
        // id 2 got slot 1 (root), id 0 got slot 2
        assert_eq!(t.mask.get(&2), Some(&1));
        assert_eq!(t.mask.get(&0), Some(&2));
    }
}
