//! Port of core/cflow/predicate_maps.ml: predicates (wires) of the
//! blackboards and their values, and the maps indexed by predicates.
//!
//! Faithfulness points:
//! - `QPredicateMap` is a *mutable* `Mods.DynArray` of `PredicateMap`s
//!   indexed by the agent id of the predicate: `add` and `recycle` update
//!   the array in place (OCaml returns the same array), so every holder of
//!   the array sees the change. The handler's `steps_by_column` is such an
//!   array, shared through an `Rc<RefCell<..>>` (see `cflow_handler`).
//! - Reads past the end of the array give the empty map, writes past the
//!   end grow it (`DynArray` semantics, `kappa_ds::dyn_array`).
//! - `predicate_info` is ordered like OCaml's `compare` (constructor, then
//!   fields), which the derived `Ord` gives.

use kappa_ds::dyn_array::DynArray;

/// `predicate_value`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PredicateValue {
    InternalStateIs(usize),
    /// the wire does not exist yet
    Undefined,
    /// for agent presence
    Present,
    /// for binding sites
    Free,
    /// for binding sites: agent id, agent name, site name
    BoundTo(usize, usize, usize),
}

/// `predicate_info`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PredicateInfo {
    Here(usize),
    BoundSite(usize, usize),
    InternalState(usize, usize),
}

/// `string_of_predicate_info`
pub fn string_of_predicate_info(pi: &PredicateInfo) -> String {
    match *pi {
        PredicateInfo::Here(ag) => format!("Here {}", ag as i64),
        PredicateInfo::BoundSite(ag, s) => format!("Bound_state {} {}", ag as i64, s as i64),
        PredicateInfo::InternalState(ag, s) => format!("Internal_state {} {}", ag as i64, s as i64),
    }
}

/// `PredicateMap` (`PredicateSetMap.Map`)
pub type PredicateMap<V> = kappa_ds::map::Map<PredicateInfo, V>;

/// `PredicateSet` (`PredicateSetMap.Set`)
pub type PredicateSet = kappa_ds::set::Set<PredicateInfo>;

/// `'a QPredicateMap.t = 'a PredicateMap.t Mods.DynArray.t` (mutable)
#[derive(Debug, Clone)]
pub struct QPredicateMap<V> {
    tab: DynArray<PredicateMap<V>>,
}

impl<V: Clone> QPredicateMap<V> {
    /// `QPredicateMap.empty n`
    pub fn empty(n: usize) -> Self {
        QPredicateMap { tab: DynArray::make(n, PredicateMap::empty()) }
    }

    /// `QPredicateMap.iter f t`: every slot in index order, each map in key
    /// order
    pub fn iter(&self, f: &mut dyn FnMut(&PredicateInfo, &V)) {
        for m in self.tab.as_slice() {
            m.iter(f);
        }
    }

    /// `QPredicateMap.hash`: the agent id of the predicate
    pub fn hash(predicate: &PredicateInfo) -> usize {
        match *predicate {
            PredicateInfo::Here(ag) | PredicateInfo::BoundSite(ag, _) | PredicateInfo::InternalState(ag, _) => ag,
        }
    }

    fn bucket(&self, p: &PredicateInfo) -> &PredicateMap<V> {
        self.tab.get(Self::hash(p))
    }

    /// `QPredicateMap.find_default def p t`
    pub fn find_default(&self, def: V, p: &PredicateInfo) -> V {
        self.bucket(p).find_default(def, p)
    }

    /// `QPredicateMap.find_option p t`
    pub fn find_option(&self, p: &PredicateInfo) -> Option<&V> {
        self.bucket(p).find_option(p)
    }

    /// `QPredicateMap.mem p t`
    pub fn mem(&self, p: &PredicateInfo) -> bool {
        self.bucket(p).mem(p)
    }

    /// `QPredicateMap.add p x tab` (in place)
    pub fn add(&mut self, p: PredicateInfo, x: V) {
        let h = Self::hash(&p);
        let m = self.tab.get(h).add(p, x);
        self.tab.set(h, m);
    }

    /// `QPredicateMap.recycle tab i` (in place)
    pub fn recycle(&mut self, i: usize) {
        self.tab.set(i, PredicateMap::empty());
    }

    /// The number of slots of the underlying `DynArray`
    pub fn length(&self) -> usize {
        self.tab.length()
    }
}

/// `MPredicateMap` (= `CPredicateMap`): a plain persistent map
pub mod m_predicate_map {
    use super::{PredicateInfo, PredicateMap};

    /// `'a MPredicateMap.t`
    pub type T<V> = PredicateMap<V>;

    /// `MPredicateMap.predicate_max _ _ info error _`: always 0
    pub fn predicate_max<E, I, L>(error: E, info: I, _list: &L) -> (E, I, i64) {
        (error, info, 0)
    }

    /// `MPredicateMap.empty _n`
    pub fn empty<V: Clone>(_n: usize) -> T<V> {
        PredicateMap::empty()
    }

    /// `MPredicateMap.find_default`
    pub fn find_default<V: Clone>(def: V, p: &PredicateInfo, m: &T<V>) -> V {
        m.find_default(def, p)
    }
}
