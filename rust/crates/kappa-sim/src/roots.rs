//! Port of `Roots` (core/simulation/roots.ml): for every connected
//! component of the domain, the agents that are roots of an embedding
//! (an [`IntCollection`], D4), and for the CCs of unary rules the same roots
//! grouped by graph connected component (`IntMap` of `IntSet`, D3).
//!
//! D7: `mod_ccs_cache` is an OCaml `(int, unit) Hashtbl.t` that
//! `Generic_rule_interpreter` later folds over (order-sensitive). Roots
//! only calls `Hashtbl.replace` on it, in OCaml's order; the table is the
//! bucket-exact [`Hashtbl`] port, so its fold order is reproduced.
//!
//! `Pattern.ObsMap` is a `DynArray` initialised with `f`: reads past
//! `max_obs` give a fresh default (lost on update), writes grow it.

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::int_collection::IntCollection;
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_sitegraph::edges::Edges;
use kappa_terms::pattern::{Env, Id};
use ocaml_compat::hashtbl::Hashtbl;

/// `Roots.mod_ccs_cache = (int, unit) Hashtbl.t`
pub type ModCcsCache = Hashtbl<()>;

/// `Mods.IntSet.t`
pub type IntSet = Set<usize>;

/// graph cc id -> roots in that cc
pub type UnaryRoots = Map<usize, IntSet>;

/// `Roots.t`
#[derive(Debug, Clone)]
pub struct Roots {
    /// pat -> set of roots
    of_patterns: Vec<IntCollection>,
    /// pat -> cc -> set of roots
    of_unary_patterns: Vec<UnaryRoots>,
    empty_coll: IntCollection,
    empty_map: UnaryRoots,
}

fn add_intset_in_intmap(id: usize, set: IntSet, map: &UnaryRoots) -> UnaryRoots {
    if set.is_empty() {
        map.remove(&id)
    } else {
        map.add(id, set)
    }
}

impl Roots {
    /// `empty env` (one slot per domain point)
    pub fn empty(domain: &Env) -> Roots {
        Roots {
            of_patterns: domain.new_obs_map(|_| IntCollection::create(64)),
            of_unary_patterns: domain.new_obs_map(|_| Map::empty()),
            empty_coll: IntCollection::create(1),
            empty_map: Map::empty(),
        }
    }

    fn set_unary(&mut self, pattern: Id, m: UnaryRoots) {
        if pattern >= self.of_unary_patterns.len() {
            let n = self.of_unary_patterns.len();
            let n2 = (n + 1).max(2 * n).max(pattern + 1);
            self.of_unary_patterns.resize(n2, Map::empty());
        }
        self.of_unary_patterns[pattern] = m;
    }

    fn set_pattern(&mut self, pattern: Id, c: IntCollection) {
        if pattern >= self.of_patterns.len() {
            let n = self.of_patterns.len();
            let n2 = (n + 1).max(2 * n).max(pattern + 1);
            self.of_patterns.resize_with(n2, || IntCollection::create(64));
        }
        self.of_patterns[pattern] = c;
    }

    /// `incorporate_extra_pattern state pattern matchings`
    pub fn incorporate_extra_pattern(&mut self, pattern: Id, matchings: IntCollection) {
        if self.of_pattern(pattern).is_empty() {
            self.set_pattern(pattern, matchings);
        }
    }

    /// `break_apart_cc state edges ?mod_connectivity_store (origin_cc, new_cc)`
    pub fn break_apart_cc(
        &mut self,
        edges: &Edges,
        mod_connectivity_store: Option<&mut ModCcsCache>,
        ccs: Option<(usize, usize)>,
    ) -> KResult<()> {
        let Some((origin_cc, new_cc)) = ccs else { return Ok(()) };
        if let Some(mc) = mod_connectivity_store {
            mc.replace(new_cc as i64, ());
            mc.replace(origin_cc as i64, ());
        }
        for cc_id in 0..self.of_unary_patterns.len() {
            let cc_map = self.of_unary_patterns[cc_id].clone();
            let oset = cc_map.find_default(Set::empty(), &origin_cc);
            if !oset.is_empty() {
                let mut err = None;
                let (nset, oset2) = oset.partition(&mut |x| match edges.get_connected_component(*x) {
                    Ok(c) => c == Some(new_cc),
                    Err(e) => {
                        err.get_or_insert(e);
                        false
                    }
                });
                if let Some(e) = err {
                    return Err(e);
                }
                let m = add_intset_in_intmap(new_cc, nset, &add_intset_in_intmap(origin_cc, oset2, &cc_map));
                self.set_unary(cc_id, m);
            }
        }
        Ok(())
    }

    /// `merge_cc state ?mod_connectivity_store (cc1, cc2)`
    pub fn merge_cc(&mut self, mod_connectivity_store: Option<&mut ModCcsCache>, ccs: Option<(usize, usize)>) {
        let Some((cc1, cc2)) = ccs else { return };
        if let Some(mc) = mod_connectivity_store {
            mc.replace(cc2 as i64, ());
            mc.replace(cc1 as i64, ());
        }
        for cc_id in 0..self.of_unary_patterns.len() {
            let cc_map = self.of_unary_patterns[cc_id].clone();
            if let (Some(set2), cc_map2) = cc_map.pop(&cc2) {
                let set1 = cc_map.find_default(Set::empty(), &cc1);
                let m = add_intset_in_intmap(cc1, Set::union(&set1, &set2), &cc_map2);
                self.set_unary(cc_id, m);
            }
        }
    }

    /// `update_roots state is_add unary_ccs edges mod_connectivity pattern root`
    pub fn update_roots(
        &mut self,
        is_add: bool,
        unary_ccs: &Set<Id>,
        edges: &Edges,
        mod_connectivity: &mut ModCcsCache,
        pattern: Id,
        root: usize,
    ) -> KResult<()> {
        if let Some(va) = self.of_patterns.get_mut(pattern) {
            if is_add {
                va.add(root as i64);
            } else {
                va.remove(root as i64);
            }
        }
        if unary_ccs.mem(&pattern) {
            let cc_map = self.of_unary_pattern(pattern).clone();
            // The only case where get_connected_component is None is when
            // [not is_add] and [root] has just been erased: it was alone in
            // its connected component.
            let cc_id = edges.get_connected_component(root)?.unwrap_or(root);
            mod_connectivity.replace(cc_id as i64, ());
            let set = cc_map.find_default(Set::empty(), &cc_id);
            let set2 = if is_add { set.add(root) } else { set.remove(&root) };
            let m = add_intset_in_intmap(cc_id, set2, &cc_map);
            self.set_unary(pattern, m);
        }
        Ok(())
    }

    /// `number r pat`
    pub fn number(&self, pat: Id) -> usize {
        self.of_pattern(pat).size()
    }

    /// `of_pattern pat_id state`
    pub fn of_pattern(&self, pat: Id) -> &IntCollection {
        self.of_patterns.get(pat).unwrap_or(&self.empty_coll)
    }

    /// `of_unary_pattern pat_id state`
    pub fn of_unary_pattern(&self, pat: Id) -> &UnaryRoots {
        self.of_unary_patterns.get(pat).unwrap_or(&self.empty_map)
    }

    /// Number of slots (`max_obs` unless grown).
    pub fn nb_patterns(&self) -> usize {
        self.of_patterns.len()
    }
}

/// The `Internal_Error` an untracked-cc graph gives (helper for callers).
pub fn not_tracking() -> KappaError {
    KappaError::internal("get_connected_component while not tracking ccs", &Loc::dummy())
}
