//! Port of counting_engine.ml (`Count (E)`): the species are built by
//! induction on the interfaces (the multisets of free holes), joining the
//! pieces whose holes are dual.
//!
//! The interfaces are `SetMap` maps compared with OCaml's polymorphic
//! `compare`, i.e. on the shape of their AVL trees ([`InterfaceKey`]): the
//! order of the species (and so the regular formula printed) depends on it.

use super::counting_algebrae::Enumeration;
use super::LinearCombination;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::map_wrapper::{map as lmap, set as lset};
use std::cmp::Ordering;

const FILE: &str = "core/KaSa_rep/counting_enumerating_species/counting_engine.ml";

/// `verbose_mode`
pub const VERBOSE_MODE: bool = false;

/// `('hole, 'brick) hole_handler` (holes and bricks are ints)
pub struct HoleHandler<'a> {
    pub dual: &'a dyn Fn(Errors, i64) -> (Errors, Vec<i64>),
    pub dual_and_self: &'a dyn Fn(Errors, i64) -> (Errors, Vec<i64>, bool),
    pub interface_of_brick: &'a dyn Fn(Errors, i64) -> (Errors, Vec<i64>),
    pub print_hole: &'a dyn Fn(&mut dyn FnMut(&str), i64),
}

/// `hole_multiset`
pub type HoleMultiset = Map<i64, i64>;

/// OCaml's polymorphic `compare` on a `SetMap` map: `Empty` first, then
/// `Node (left, key, data, right, height, size)` field by field
pub fn poly_compare_map(a: &HoleMultiset, b: &HoleMultiset) -> Ordering {
    match (a.view(), b.view()) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some((l1, k1, v1, r1)), Some((l2, k2, v2, r2))) => poly_compare_map(l1, l2)
            .then_with(|| k1.cmp(k2))
            .then_with(|| v1.cmp(v2))
            .then_with(|| poly_compare_map(r1, r2))
            .then_with(|| a.height().cmp(&b.height()))
            .then_with(|| a.size().cmp(&b.size())),
    }
}

/// an interface `(other, self)`, ordered as OCaml's `compare`
#[derive(Clone, Debug)]
pub struct InterfaceKey(pub HoleMultiset, pub HoleMultiset);

impl PartialEq for InterfaceKey {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for InterfaceKey {}
impl PartialOrd for InterfaceKey {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for InterfaceKey {
    fn cmp(&self, o: &Self) -> Ordering {
        poly_compare_map(&self.0, &o.0).then_with(|| poly_compare_map(&self.1, &o.1))
    }
}

/// `dependence_graph`
#[derive(Clone)]
pub struct DependenceGraph {
    pub dependences: Map<i64, Vec<InterfaceKey>>,
    pub interfaces: Set<InterfaceKey>,
}

/// an element of `to_visit`: (hole, species, forbidden holes, self holes)
pub type ToVisit<S> = (i64, S, Set<i64>, HoleMultiset);

/// `induction_state`
#[derive(Clone)]
pub struct InductionState<S: Clone> {
    pub exceptions_caught_and_uncaught: Errors,
    pub dependence_graph: DependenceGraph,
    /// OCaml list, head first
    pub to_visit: Vec<ToVisit<S>>,
    pub species: Map<InterfaceKey, (S, Set<i64>)>,
}

fn ok<T>(r: Result<T, Exn>) -> T {
    crate::ok(r)
}

/// `find_dependence`
fn find_dependence(parameters: &Parameters, error: Errors, hole: i64, graph: &Map<i64, Vec<InterfaceKey>>) -> (Errors, Vec<InterfaceKey>) {
    lmap::find_default(parameters, error, Vec::new(), &hole, graph)
}

/// `add_dependence`
fn add_dependence(
    parameters: &Parameters,
    error: Errors,
    hole: i64,
    interface: &InterfaceKey,
    graph: &Map<i64, Vec<InterfaceKey>>,
) -> (Errors, Map<i64, Vec<InterfaceKey>>) {
    let (error, mut old) = find_dependence(parameters, error, hole, graph);
    old.insert(0, interface.clone());
    lmap::add(parameters, error, hole, old, graph)
}

/// The engine over the algebra `E`
pub struct Count<E: Enumeration>(std::marker::PhantomData<E>);

impl<E: Enumeration> Count<E> {
    /// `add_species`
    fn add_species(
        parameters: &Parameters,
        error: Errors,
        species: &E::Set,
        holeset: &Set<i64>,
        interface: &InterfaceKey,
        map: &Map<InterfaceKey, (E::Set, Set<i64>)>,
    ) -> (Errors, Map<InterfaceKey, (E::Set, Set<i64>)>) {
        let (error, (old, old_holeset)) = lmap::find_default_without_logs(parameters, error, (E::nil(), Set::empty()), interface, map);
        let new_species = E::sum(&old, species);
        let (error, new_hole_set) = lset::union(parameters, error, &old_holeset, holeset);
        lmap::add(parameters, error, interface.clone(), (new_species, new_hole_set), map)
    }

    /// `remove_species`
    fn remove_species(parameters: &Parameters, hole: i64, self_: &HoleMultiset, state: InductionState<E::Set>) -> (InductionState<E::Set>, (E::Set, Set<i64>)) {
        let error = state.exceptions_caught_and_uncaught.clone();
        let (error, interface_other) = lmap::add(parameters, error, hole, 1, &Map::empty());
        let key = InterfaceKey(interface_other, self_.clone());
        let (error, k) = lmap::find_option(parameters, error, &key, &state.species);
        match k {
            None => {
                let (error, state) =
                    warn(parameters, state.exceptions_caught_and_uncaught.clone(), (FILE, 150), "unknown interface in remove_species", Exn::Exit, state);
                (InductionState { exceptions_caught_and_uncaught: error, ..state }, (E::nil(), Set::empty()))
            }
            Some(k) => {
                let (error, species) = ok(lmap::remove(parameters, error, &key, &state.species));
                (InductionState { species, exceptions_caught_and_uncaught: error, ..state }, k)
            }
        }
    }

    /// `add_interface`
    fn add_interface(
        parameters: &Parameters,
        interface: &InterfaceKey,
        species: &E::Set,
        holeset: &Set<i64>,
        state: InductionState<E::Set>,
    ) -> InductionState<E::Set> {
        let error = state.exceptions_caught_and_uncaught.clone();
        let InterfaceKey(interface_other, interface_self) = interface;
        let empty_interface_other = interface_other.for_all(&mut |_, x| *x == 0);
        let is_singleton_interface_other = match interface_other.filter_one(&mut |_, i| *i != 0) {
            None => false,
            Some((hole, _)) => {
                let hole = *hole;
                interface_other.for_all(&mut |x, y| (*y == 1 && *x == hole) || *y == 0)
            }
        };
        if empty_interface_other {
            let (error, species) = Self::add_species(parameters, error, species, holeset, interface, &state.species);
            return InductionState { exceptions_caught_and_uncaught: error, species, ..state };
        }
        let state = if is_singleton_interface_other {
            match interface_other.filter_one(&mut |_, i| *i != 0) {
                None => {
                    let (error, state) = warn(parameters, state.exceptions_caught_and_uncaught.clone(), (FILE, 205), "", Exn::Exit, state);
                    InductionState { exceptions_caught_and_uncaught: error, ..state }
                }
                Some((hole, _)) => {
                    let mut to_visit = state.to_visit.clone();
                    to_visit.insert(0, (*hole, species.clone(), holeset.clone(), interface_self.clone()));
                    InductionState { to_visit, ..state }
                }
            }
        } else {
            state
        };
        if state.dependence_graph.interfaces.mem(interface) {
            let (error, species) = Self::add_species(parameters, error, species, holeset, interface, &state.species);
            InductionState { species, exceptions_caught_and_uncaught: error, ..state }
        } else {
            let (error, dependences) = interface_other.fold(
                (error, state.dependence_graph.dependences.clone()),
                &mut |hole, n, (error, graph)| {
                    if *n == 0 {
                        (error, graph)
                    } else {
                        add_dependence(parameters, error, *hole, interface, &graph)
                    }
                },
            );
            let (error, interfaces) = lset::add(parameters, error, interface.clone(), &state.dependence_graph.interfaces);
            let (error, species) = Self::add_species(parameters, error, species, holeset, interface, &state.species);
            InductionState {
                exceptions_caught_and_uncaught: error,
                species,
                dependence_graph: DependenceGraph { dependences, interfaces },
                ..state
            }
        }
    }

    /// `empty_state`
    pub fn empty_state(error: Errors) -> InductionState<E::Set> {
        InductionState {
            exceptions_caught_and_uncaught: error,
            dependence_graph: DependenceGraph { dependences: Map::empty(), interfaces: Set::empty() },
            to_visit: Vec::new(),
            species: Map::empty(),
        }
    }

    /// `infinite_state`
    fn infinite_state(parameters: &Parameters, error: Errors) -> InductionState<E::Set> {
        let empty_state = Self::empty_state(error.clone());
        let (error, species) =
            lmap::add(parameters, error, InterfaceKey(Map::empty(), Map::empty()), (E::infinity(), Set::empty()), &Map::empty());
        InductionState { species, exceptions_caught_and_uncaught: error, ..empty_state }
    }

    /// `inc`
    fn inc(parameters: &Parameters, error: Errors, x: i64, delta: i64, map: &HoleMultiset) -> (Errors, HoleMultiset) {
        let (error, old) = lmap::find_default_without_logs(parameters, error, 0, &x, map);
        let output = old + delta;
        if output == 0 {
            ok(lmap::remove(parameters, error, &x, map))
        } else {
            lmap::add(parameters, error, x, output, map)
        }
    }

    /// `init`
    fn init(parameters: &Parameters, hh: &HoleHandler<'_>, empty_state: InductionState<E::Set>, lc: &LinearCombination<i64>) -> InductionState<E::Set> {
        let error = empty_state.exceptions_caught_and_uncaught.clone();
        let mut error = error;
        let mut state = empty_state;
        for &(n, i) in lc {
            let (e, interface) = (hh.interface_of_brick)(error.clone(), i);
            // aux: the partition of the holes
            let mut e = e;
            let mut other = Map::empty();
            let mut self_other: Vec<i64> = Vec::new();
            let mut self_ = Map::empty();
            let mut partition = true;
            for &elt in &interface {
                let (e2, dual_other, can_self) = (hh.dual_and_self)(e, elt);
                e = e2;
                let can_other = !dual_other.is_empty();
                match (can_other, can_self) {
                    (false, false) => {
                        partition = false;
                        break;
                    }
                    (true, false) => {
                        let (e2, o) = Self::inc(parameters, e, elt, 1, &other);
                        e = e2;
                        other = o;
                    }
                    (false, true) => {
                        let (e2, s) = Self::inc(parameters, e, elt, 1, &self_);
                        e = e2;
                        self_ = s;
                    }
                    (true, true) => self_other.insert(0, elt),
                }
            }
            error = e;
            if !partition {
                state = InductionState { exceptions_caught_and_uncaught: error.clone(), ..state };
                continue;
            }
            let mut interface_list: Vec<(HoleMultiset, HoleMultiset)> = vec![(other, self_)];
            for &elt in &self_other {
                let mut list = Vec::new();
                for (prefix1, prefix2) in &interface_list {
                    let (e2, sol1) = Self::inc(parameters, error, elt, 1, prefix1);
                    let (e2, sol2) = Self::inc(parameters, e2, elt, 1, prefix2);
                    error = e2;
                    // (sol1, prefix2) :: (prefix1, sol2) :: list
                    list.insert(0, (prefix1.clone(), sol2));
                    list.insert(0, (sol1, prefix2.clone()));
                }
                interface_list = list;
            }
            state = InductionState { exceptions_caught_and_uncaught: error.clone(), ..state };
            for (a, b) in interface_list {
                state = Self::add_interface(parameters, &InterfaceKey(a, b), &E::promote(&vec![(n, i)]), &Set::empty(), state);
            }
            error = state.exceptions_caught_and_uncaught.clone();
        }
        state
    }

    /// `conclude`
    fn conclude(state: &InductionState<E::Set>) -> E::Set {
        state.species.fold(E::nil(), &mut |InterfaceKey(other, x), (new_abstract_species, _), abstract_species| {
            if other.for_all(&mut |_, x| *x == 0) {
                let nhole = x.fold(0, &mut |_, x, y| x + y);
                match nhole {
                    0 => E::sum(&abstract_species, new_abstract_species),
                    1 => E::sum(&abstract_species, &E::square(new_abstract_species)),
                    _ => E::infinity(),
                }
            } else {
                abstract_species
            }
        })
    }

    /// `induction`
    fn induction(parameters: &Parameters, hh: &HoleHandler<'_>, state: InductionState<E::Set>) -> InductionState<E::Set> {
        let mut state = state;
        loop {
            if state.to_visit.is_empty() {
                return state;
            }
            let (hole, formula, forbidden, self_) = state.to_visit[0].clone();
            let q: Vec<ToVisit<E::Set>> = state.to_visit[1..].to_vec();
            let (error, dual_list) = (hh.dual)(state.exceptions_caught_and_uncaught.clone(), hole);
            state = InductionState { exceptions_caught_and_uncaught: error, ..state };
            let (s, _) = Self::remove_species(parameters, hole, &self_, state);
            state = InductionState { to_visit: q, ..s };
            for dual in dual_list {
                let (error, partner_set) =
                    find_dependence(parameters, state.exceptions_caught_and_uncaught.clone(), dual, &state.dependence_graph.dependences);
                state = InductionState { exceptions_caught_and_uncaught: error.clone(), ..state };
                // aux3 (its error is the one find_dependence returned)
                let mut error = error;
                for interface in partner_set {
                    match lmap::find_option_without_logs(parameters, error.clone(), &interface, &state.species) {
                        (e, None) => {
                            error = e;
                            state = InductionState { exceptions_caught_and_uncaught: error.clone(), ..state };
                        }
                        (e, Some((abstract_species_set, hole_set))) => {
                            error = e;
                            if hole_set.mem(&hole) || forbidden.mem(&dual) {
                                state = Self::infinite_state(parameters, error.clone());
                                break;
                            }
                            let new_abstract_species = E::combine(&formula, hole, dual, &abstract_species_set);
                            let (e, new_other) = Self::inc(parameters, error.clone(), dual, -1, &interface.0);
                            let (e, new_self) = lmap::map2z(parameters, e, &mut |_, e, x: &i64, y: &i64| (e, x + y), &interface.1, &self_);
                            let (e, new_hole_set) = lset::add(parameters, e, dual, &hole_set);
                            error = e;
                            state = Self::add_interface(
                                parameters,
                                &InterfaceKey(new_other, new_self),
                                &new_abstract_species,
                                &new_hole_set,
                                InductionState { exceptions_caught_and_uncaught: error.clone(), ..state },
                            );
                        }
                    }
                }
            }
        }
    }

    /// `count parameters error kappa_handler hole_handler print_handler
    /// linear_combination`: prints the result (`E.print`) with `out`
    pub fn count(
        parameters: &Parameters,
        error: Errors,
        hh: &HoleHandler<'_>,
        lc: &LinearCombination<i64>,
        out: &mut dyn FnMut(&str),
    ) -> E::Set {
        let empty_state = Self::empty_state(error);
        if VERBOSE_MODE {
            super::counting_print::dump_state::<E>(out, " ", hh.print_hole, &empty_state);
        }
        let init_state = Self::init(parameters, hh, empty_state, lc);
        let final_state = Self::induction(parameters, hh, init_state);
        let sol = Self::conclude(&final_state);
        E::print(out, hh.print_hole, &sol);
        sol
    }
}
