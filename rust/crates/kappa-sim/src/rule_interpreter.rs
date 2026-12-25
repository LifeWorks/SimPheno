//! Port of `Generic_rule_interpreter.Make (Instances)` (=
//! `Rule_interpreter`, core/simulation/generic_rule_interpreter.ml): the
//! simulation state (site graph, instances, rule activities, variables,
//! tokens) and the application of rules.
//!
//! Exact-port notes:
//! * The OCaml state is a record of persistent fields around a shared
//!   mutable part (`imp`). KaSim never reuses a state after it has been
//!   updated, so the port is one mutable [`Graph`]; functions that return a
//!   new state in OCaml mutate it in place, and failures (`Clash`,
//!   `Corrected`) leave it untouched as OCaml discards the would-be state.
//! * D2: the activity tree assigns slots on first `find`/`add`, so every
//!   `store_activity` (a `find` then an `add`) happens in OCaml's order:
//!   `DepSet.fold` in increasing order, with the recursion of `ALG`
//!   reverse dependencies inside the fold.
//! * D7: `changed_connectivity` is the bucket-exact OCaml `Hashtbl`; its
//!   fold order shapes the per-rule `ValMap` of rectangular unary instances.
//! * OCaml lists are kept as `Vec`s *in OCaml list order* (head first)
//!   wherever `List_util.random` reads them (`matchings_of_rule`,
//!   `unary_candidates`, `force_rule`'s injection list).
//! * `events_to_block` is always `None` in KaSim (only `Replay`/KaSa set
//!   it), so `is_blocked` is constantly false and `Blocked` never occurs.

use crate::counter::Counter;
use crate::data::{Data, Outputs, Snapshot};
use crate::expr_interpreter::{self, Getters};
use crate::instances::Instances;
use crate::lockstep;
use crate::roots::ModCcsCache;
use kappa_ds::error::{get, KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::RevDep;
use kappa_ds::random_tree::{RandomTree, TreeError};
use kappa_ds::renaming::Renaming;
use kappa_ds::set::Set;
use kappa_ds::val_map::{ValMap, ValMapError};
use kappa_sitegraph::agent::Agent as SAgent;
use kappa_sitegraph::edges::{Edges, Path};
use kappa_terms::alg_expr::AlgExpr;
use kappa_terms::instantiation::{self, Test};
use crate::trace::{self, EventKind, Step};
use kappa_terms::matching::{self, Matching, ObsAcc, Place};
use kappa_terms::model::Model;
use kappa_terms::pattern::{compare_canonicals, is_equal_canonicals, DepSet, Env, Id};
use kappa_terms::primitives::transformation::Transformation;
use kappa_terms::primitives::{ElementaryRule, PAlgExpr, PBoolExpr};
use ocaml_compat::format::{Arg, Formatter};
use ocaml_compat::int63;
use ocaml_compat::lockstep::{rng_fingerprint, Hasher};
use ocaml_compat::random::{RandomError, State};
use std::collections::{BTreeMap, VecDeque};

/// The `Assert_failure` of the `assert` at `line` of
/// `core/simulation/generic_rule_interpreter.ml`, as `Printexc.to_string`
/// prints it
fn gri_assert(line: u32) -> KappaError {
    let col = match line {
        645 => 27,
        1056 | 1107 | 1165 => 15,
        1199 => 31,
        1240 => 16,
        1311 => 18,
        _ => 13,
    };
    kappa_ds::error::ocaml_assert_failure("core/simulation/generic_rule_interpreter.ml", line, col, col + 6)
}

/// `(name, patterns, tests)` registered on a pattern (`$TRACK`, `$SPECIES`)
pub type TrackedEntry = (String, Vec<Id>, Vec<Vec<Test<Place>>>);
/// An OCaml list of [`TrackedEntry`] (head first): a deque, so that a
/// model adding one at every event (`repeat` of `$TRACK`/`$SPECIES_OF`)
/// stays linear, as in OCaml
pub type TrackedList = VecDeque<TrackedEntry>;

/// `Format.printf fmt args` (debug mode prints)
pub(crate) fn debug_out(fmt: &str, args: &mut [Arg<'_>]) {
    ocaml_compat::stdio::with_out(|f| {
        let _ = f.printf(fmt, args);
    });
}

/// `path_tests path tests`
fn path_tests(path: &Path, tests: &[Vec<Test<SAgent>>]) -> Vec<Test<SAgent>> {
    let mut known: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for l in tests {
        for t in l {
            if let Test::IsHere((id, _)) = t {
                known.insert(*id);
            }
        }
    }
    // OCaml list, head first: the `Is_Here`s are consed in front of the
    // pretests, so they come out in reverse order of discovery
    let pretests: Vec<Test<SAgent>> = path
        .iter()
        .filter(|(x, y)| {
            tests.iter().all(|l| {
                l.iter().all(|t| match t {
                    Test::IsBoundTo(a, b) => x != a && x != b && y != a && y != b,
                    _ => true,
                })
            })
        })
        .map(|(x, y)| Test::IsBoundTo(*x, *y))
        .collect();
    let mut heres: Vec<Test<SAgent>> = Vec::new();
    for ((a, _), (a2, _)) in path {
        if known.insert(a.0) {
            heres.push(Test::IsHere(*a));
        }
        if known.insert(a2.0) {
            heres.push(Test::IsHere(*a2));
        }
    }
    heres.reverse();
    heres.extend(pretests);
    heres
}

/// a new instance of a tracked observable: name, concrete tests
type TrackedObs = (String, Vec<Vec<Test<SAgent>>>);

/// `precomputed`
#[derive(Debug, Clone)]
pub struct Precomputed {
    pub unary_patterns: Set<Id>,
    pub always_outdated: DepSet,
}

/// `imperative_fields`
#[derive(Debug, Clone)]
pub struct Imp {
    pub precomputed: Precomputed,
    pub instances: Instances,
    pub variables_cache: Vec<Nbr>,
    pub variables_overwrite: Vec<Option<PAlgExpr>>,
    pub tokens: Vec<Nbr>,
    /// slot `2i`: rule `i`; slot `2i+1`: its unary instances
    pub activities: RandomTree,
    pub random_state: State,
    /// `Pattern.ObsMap` of currently tracked ccs
    pub story_machinery: Option<Vec<TrackedList>>,
    pub species: Vec<TrackedList>,
    /// set of graph ccs whose connectivity changed
    pub changed_connectivity: ModCcsCache,
}

/// A picked instance: the matching, the roots in OCaml list order
/// (*last* cc first) and, for unary candidates, the path.
#[derive(Debug, Clone)]
pub struct Picked {
    pub inj: Matching,
    pub rev_roots: Vec<usize>,
    pub path: Option<Path>,
}

/// `instance = bool * int * (...) option`: is unary, rule id, instance
pub type Instance = (bool, usize, Option<Picked>);

/// the instances of a rule kept without rectangular approximation
pub type RuleMatchings = Injections;

/// `result` (without the state, which [`Graph`] holds)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Clash,
    Corrected,
    Blocked,
    Success,
}

/// `Rule_interpreter.t`
#[derive(Debug, Clone)]
pub struct Graph {
    pub outdated: bool,
    /// without rectangular approximation: rule -> instances (OCaml order)
    pub matchings_of_rule: BTreeMap<usize, RuleMatchings>,
    /// rule -> unary instances (OCaml order)
    pub unary_candidates: BTreeMap<usize, Vec<Picked>>,
    /// rule -> graph cc -> number of instances
    pub nb_rectangular_instances_by_cc: BTreeMap<usize, ValMap>,
    pub edges: Edges,
    pub imp: Imp,
    pub outdated_elements: DepSet,
    /// the `~debug_mode` of `update_outdated_activities`, `adjust_*` (for
    /// `store_activity`), constant in a run
    pub debug_mode: bool,
    /// what is needed to go back to the record an operation started from
    pub journal: Journal,
}

/// When an exception escapes an operation (a simulation step, an
/// intervention, a pause criteria), OCaml's callers go on with the graph
/// *record* the operation started from (`Rule_interpreter.t` is a record
/// that operations copy with `{ state with ... }`). Of that record:
/// - the imperative parts (`imp`: instances, activity tree, tokens,
///   variables, random state, tracked patterns) carry the updates made
///   before the exception;
/// - the functional fields (`matchings_of_rule`, `unary_candidates`,
///   `nb_rectangular_instances_by_cc`, `outdated_elements`) are those of
///   before;
/// - `edges` is outdated (`tables = None`: every later use fails on
///   `assert false`) once an `Edges` mutation was applied to it;
/// - `outdated` is set if the operation set it on that record itself (the
///   tracking functions do, before copying it).
///
/// The Rust graph is updated in place: [`Graph::checkpoint`] starts
/// recording the old values of the functional fields (the first one of
/// each key), [`Graph::commit`] forgets them and [`Graph::rollback`] makes
/// the graph OCaml's record again.
#[derive(Debug, Clone, Default)]
pub struct Journal {
    active: bool,
    /// the operation has not copied the record yet
    fresh: bool,
    outdated: bool,
    outdated_elements: DepSet,
    edges_writes: u64,
    matchings_of_rule: BTreeMap<usize, Option<RuleMatchings>>,
    unary_candidates: BTreeMap<usize, Option<Vec<Picked>>>,
    nb_rectangular_instances_by_cc: BTreeMap<usize, Option<ValMap>>,
}

/// The `store` callback of `update_outdated_activities`:
/// `syntactic rule id -> old activity -> new activity`.
pub type Store<'a> = dyn FnMut(usize, f64, f64) + 'a;

pub fn tree_err(e: TreeError) -> KappaError {
    match e {
        TreeError::NegativeWeight(_) => KappaError::Failure("Negative value forbidden in Random_tree".into()),
        TreeError::OutOfSlots => KappaError::index_out_of_bounds(),
        TreeError::IncoherentHash => KappaError::InvalidArgument("Random_tree: incoherent hash".into()),
        TreeError::NotFound => KappaError::NotFound,
    }
}

pub fn rand_err(e: RandomError) -> KappaError {
    match e {
        RandomError::InvalidBound(s) => KappaError::InvalidArgument(s.into()),
    }
}

fn valmap_err(e: ValMapError) -> KappaError {
    match e {
        ValMapError::InvalidArgument(s) => KappaError::InvalidArgument(s.into()),
        ValMapError::NotFound => KappaError::NotFound,
    }
}

fn root_of(r: i64) -> KResult<usize> {
    usize::try_from(r).map_err(|_| KappaError::index_out_of_bounds())
}

fn rule_of(env: &Model, i: usize) -> KResult<&ElementaryRule> {
    get(&env.rules, i)
}

/// `Pattern.ObsMap.get` (a missing slot is `[]`), in list order
fn obs_get(m: &[TrackedList], id: Id) -> impl Iterator<Item = &TrackedEntry> {
    m.get(id).into_iter().flatten()
}

/// `Pattern.ObsMap.get`/`set` of one slot, in place (`get` of a missing
/// slot is `[]`, `set` grows the map)
fn obs_slot(m: &mut Vec<TrackedList>, id: Id) -> &mut TrackedList {
    if id >= m.len() {
        let n = m.len();
        let n2 = (n + 1).max(2 * n).max(id + 1);
        m.resize(n2, VecDeque::new());
    }
    &mut m[id]
}

/// `Matching.Agent.concretize` for a place of `rule.inserted`
fn concretize_place(dm: bool, inj: &Matching, fresh: &Map<usize, usize>, p: &Place) -> KResult<SAgent> {
    p.concretize(dm, inj, fresh)
}

/// `obs_from_transformation ~debug_mode domain edges acc t`
fn obs_from_transformation(
    dm: bool,
    domain: &Env,
    edges: &Edges,
    acc: &mut ObsAcc,
    t: &Transformation<SAgent>,
) -> KResult<()> {
    match t {
        Transformation::Agent(nc) => matching::observables_from_agent(domain, edges, acc, *nc),
        Transformation::Freed((nc, s)) => matching::observables_from_free(dm, domain, edges, acc, *nc, *s),
        Transformation::Linked((nc, s), (nc2, s2)) => {
            matching::observables_from_link(dm, domain, edges, acc, *nc, *s, *nc2, *s2)
        }
        Transformation::PositiveInternalized(nc, s, i) => {
            matching::observables_from_internal(dm, domain, edges, acc, *nc, *s, *i)
        }
        Transformation::NegativeInternalized((nc, s)) => {
            let i = edges.get_internal(nc.0, *s)?;
            matching::observables_from_internal(dm, domain, edges, acc, *nc, *s, i)
        }
        Transformation::NegativeWhatEver((nc, s)) => match edges.link_destination(nc.0, *s)? {
            None => matching::observables_from_free(dm, domain, edges, acc, *nc, *s),
            Some((nc2, s2)) => matching::observables_from_link(dm, domain, edges, acc, *nc, *s, nc2, s2),
        },
    }
}

/// The unary-rate filter of `all_injections`: `None` no filter,
/// `Some None` not in the same cc, `Some (Some d)` farther than `d`.
pub type UnaryFilter = Option<Option<i64>>;

/// The result of `all_injections`: OCaml's `(Matching.t * int list) list`
/// (in OCaml list order) without the matchings.
///
/// An injection is stored as one index per CC into that CC's candidate
/// roots; the renaming of every candidate root that was reconstructed during
/// the enumeration is kept once, shared by the injections. [`Self::matching`]
/// rebuilds an injection's matching with the very `disjoint_union`/`add`
/// steps of `instance_to_matching` on these renamings: it is the value OCaml
/// stored (same renamings, same tree shapes), obtained without the graph,
/// which may have changed since (OCaml reads `matchings_of_rule` later). This
/// keeps the memory at a few bytes per injection where OCaml (and the
/// previous port) kept ~0.8 kB (millions of injections for rules of several
/// CCs on big mixtures).
#[derive(Debug, Clone, Default)]
pub struct Injections {
    levels: std::rc::Rc<Vec<Level>>,
    len: usize,
    /// `len * levels.len()` indices, injection after injection
    idx: Vec<u32>,
}

/// The candidate roots of one CC of `all_injections` (enumeration order) and
/// their renamings (`None`: not reconstructed).
#[derive(Debug, Default)]
struct Level {
    roots: Vec<usize>,
    rens: Vec<Option<Renaming>>,
}

impl Injections {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn entry(&self, k: usize) -> &[u32] {
        let n = self.levels.len();
        &self.idx[k * n..(k + 1) * n]
    }

    /// The `int list` of injection `k` (roots, last CC first).
    pub fn rev_roots(&self, k: usize) -> Vec<usize> {
        self.entry(k).iter().zip(self.levels.iter()).rev().map(|(&j, l)| l.roots[j as usize]).collect()
    }

    /// The `Matching.t` of injection `k` (`instance_to_matching`).
    pub fn matching(&self, k: usize) -> KResult<Matching> {
        let lost = || KappaError::internal("all_injections: injection lost", &Loc::dummy());
        let mut m = Matching::empty();
        for (i, (&j, l)) in self.entry(k).iter().zip(self.levels.iter()).enumerate() {
            let ren = l.rens[j as usize].clone().ok_or_else(lost)?;
            let co = Set::disjoint_union(&ren.image(), &m.co).ok_or_else(lost)?;
            m = Matching { map: m.map.add(i, ren), co };
        }
        Ok(m)
    }

    /// `List_util.random rs l`: the index drawn.
    pub fn random(&self, rs: &mut State) -> Result<usize, RandomError> {
        let i = rs.int(self.len as i64)? as usize;
        if i < self.len {
            Ok(i)
        } else {
            Err(RandomError::InvalidBound("List.nth"))
        }
    }

    /// Keep the injections `keep` says yes to, called in list order.
    fn retain(&mut self, mut keep: impl FnMut(&Injections, usize) -> KResult<bool>) -> KResult<()> {
        let mut idx = Vec::new();
        let mut len = 0;
        for k in 0..self.len {
            if keep(self, k)? {
                idx.extend_from_slice(self.entry(k));
                len += 1;
            }
        }
        self.idx = idx;
        self.len = len;
        Ok(())
    }
}

/// The enumeration of `Instances.fold_instances` (first CC outermost, each
/// CC's roots in `IntCollection.fold` order) fused with
/// `instance_to_matching`. Reconstruction only depends on the root and
/// `disjoint_union` on the prefix, so the renaming of a root is
/// reconstructed once, when the first complete instance using it is checked
/// (when OCaml first reconstructs it: an error is raised at the same point),
/// and the codomain of a prefix is computed once for all the instances that
/// share it. Instances whose matching is `None` are dropped.
#[allow(clippy::too_many_arguments)]
fn enumerate_injections(
    dm: bool,
    domain: &Env,
    edges: &Edges,
    patterns: &[Id],
    levels: &mut [Level],
    i: usize,
    co: &Set<usize>,
    cur: &mut [u32],
    out: &mut Vec<u32>,
    count: &mut usize,
) -> KResult<()> {
    let last = i + 1 == levels.len();
    for k in 0..levels[i].roots.len() {
        let ren = match &levels[i].rens[k] {
            Some(r) => r.clone(),
            None => {
                let r = matching::reconstruct_renaming(dm, domain, edges, patterns[i], levels[i].roots[k])?;
                levels[i].rens[k] = Some(r.clone());
                r
            }
        };
        cur[i] = k as u32;
        if last {
            if Set::disjoint_union_is_some(&ren.image(), co) {
                out.extend_from_slice(cur);
                *count += 1;
            }
        } else if let Some(co2) = Set::disjoint_union(&ren.image(), co) {
            enumerate_injections(dm, domain, edges, patterns, levels, i + 1, &co2, cur, out, count)?;
        }
    }
    Ok(())
}

/// `all_injections ~debug_mode ?excp ?unary_rate ?rule_id insts domain edges
/// patterns`: the list in OCaml order (last enumerated first).
pub fn all_injections(
    dm: bool,
    excp: Option<(Id, usize)>,
    unary_rate: UnaryFilter,
    instances: &Instances,
    domain: &Env,
    edges: &mut Edges,
    patterns: &[Id],
) -> KResult<Injections> {
    let n = patterns.len();
    let mut levels = Vec::with_capacity(n);
    for &pat in patterns {
        let roots: Vec<usize> = match excp {
            Some((p, r)) if is_equal_canonicals(p, pat) => vec![r],
            _ => instances.roots.of_pattern(pat).as_slice().iter().rev().map(|r| root_of(*r)).collect::<KResult<_>>()?,
        };
        let rens = vec![None; roots.len()];
        levels.push(Level { roots, rens });
    }
    let mut idx = Vec::new();
    let mut len = 0;
    if n == 0 {
        // the one empty instance, whose matching is `Matching.empty`
        len = 1;
    } else if levels.iter().all(|l| !l.roots.is_empty()) {
        let mut cur = vec![0u32; n];
        enumerate_injections(dm, domain, edges, patterns, &mut levels, 0, &Set::empty(), &mut cur, &mut idx, &mut len)?;
        // OCaml list order: last enumerated first
        for k in 0..len / 2 {
            let (a, b) = idx.split_at_mut((len - 1 - k) * n);
            a[k * n..(k + 1) * n].swap_with_slice(&mut b[..n]);
        }
    }
    let mut out = Injections { levels: std::rc::Rc::new(levels), len, idx };
    match unary_rate {
        None => {}
        Some(None) => out.retain(|injs, k| match injs.rev_roots(k).as_slice() {
            [r1, r2] => Ok(!edges.in_same_connected_component(*r1, *r2)?),
            _ => Ok(false),
        })?,
        Some(Some(max_distance)) => out.retain(|injs, k| {
            let inj = injs.matching(k)?;
            let nodes = matching::elements_with_types(domain, patterns, &inj)?;
            let n0 = get(&nodes, 0)?;
            let n1 = get(&nodes, 1)?;
            Ok(edges.are_connected(Some(max_distance), n0, n1)?.is_none())
        })?,
    }
    Ok(out)
}

impl Graph {
    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    /// Start recording what OCaml keeps if the coming operation raises
    /// (see [`Journal`])
    pub fn checkpoint(&mut self) {
        let j = &mut self.journal;
        j.active = true;
        j.fresh = true;
        j.outdated = self.outdated;
        j.outdated_elements = self.outdated_elements.clone();
        j.edges_writes = self.edges.writes();
        j.matchings_of_rule.clear();
        j.unary_candidates.clear();
        j.nb_rectangular_instances_by_cc.clear();
    }

    /// The operation went through: forget the record
    pub fn commit(&mut self) {
        let j = &mut self.journal;
        if j.active {
            j.active = false;
            j.outdated_elements = DepSet::default();
            j.matchings_of_rule.clear();
            j.unary_candidates.clear();
            j.nb_rectangular_instances_by_cc.clear();
        }
    }

    /// The operation raised: go back to the record it started from
    pub fn rollback(&mut self) {
        if !self.journal.active {
            return;
        }
        let mut j = std::mem::take(&mut self.journal);
        self.outdated = j.outdated;
        self.outdated_elements = std::mem::take(&mut j.outdated_elements);
        for (k, v) in std::mem::take(&mut j.matchings_of_rule) {
            match v {
                Some(v) => self.matchings_of_rule.insert(k, v),
                None => self.matchings_of_rule.remove(&k),
            };
        }
        for (k, v) in std::mem::take(&mut j.unary_candidates) {
            match v {
                Some(v) => self.unary_candidates.insert(k, v),
                None => self.unary_candidates.remove(&k),
            };
        }
        for (k, v) in std::mem::take(&mut j.nb_rectangular_instances_by_cc) {
            match v {
                Some(v) => self.nb_rectangular_instances_by_cc.insert(k, v),
                None => self.nb_rectangular_instances_by_cc.remove(&k),
            };
        }
        if self.edges.writes() != j.edges_writes {
            self.edges.poison();
        }
    }

    /// The operation makes a new record (`{ state with ... }`)
    fn new_record(&mut self) {
        self.journal.fresh = false;
    }

    /// `state.outdated <- true` followed by `{ state with outdated = false }`
    fn outdate_and_copy(&mut self) {
        if self.journal.active && self.journal.fresh {
            self.journal.outdated = true;
        }
        self.journal.fresh = false;
    }

    fn set_matchings_of_rule(&mut self, k: usize, v: Option<RuleMatchings>) {
        let old = match v {
            Some(v) => self.matchings_of_rule.insert(k, v),
            None => self.matchings_of_rule.remove(&k),
        };
        if self.journal.active {
            self.journal.matchings_of_rule.entry(k).or_insert(old);
        }
    }

    fn set_unary_candidates(&mut self, k: usize, v: Option<Vec<Picked>>) {
        let old = match v {
            Some(v) => self.unary_candidates.insert(k, v),
            None => self.unary_candidates.remove(&k),
        };
        if self.journal.active {
            self.journal.unary_candidates.entry(k).or_insert(old);
        }
    }

    fn set_nb_rectangular_instances_by_cc(&mut self, k: usize, v: Option<ValMap>) {
        let old = match v {
            Some(v) => self.nb_rectangular_instances_by_cc.insert(k, v),
            None => self.nb_rectangular_instances_by_cc.remove(&k),
        };
        if self.journal.active {
            self.journal.nb_rectangular_instances_by_cc.entry(k).or_insert(old);
        }
    }

    fn sum_instances_numbers(&self, l: &[Vec<Id>]) -> i64 {
        l.iter().fold(0, |ac, x| int63::add(ac, self.imp.instances.number_of_instances(x)))
    }

    /// `value_alg counter state alg` (with an optional fake time, as
    /// `Counter.fake_time`)
    pub fn value_alg_at(&self, counter: &Counter, time: Option<f64>, alg: &PAlgExpr) -> KResult<Nbr> {
        if self.outdated {
            return Err(gri_assert(94));
        }
        let ga = |i: usize| -> KResult<PAlgExpr> { Ok(AlgExpr::Const(*get(&self.imp.variables_cache, i)?)) };
        let gm = |p: &[Vec<Id>]| -> KResult<Nbr> { Ok(Nbr::I(self.sum_instances_numbers(p))) };
        let gt = |i: usize| -> KResult<Nbr> { Ok(*get(&self.imp.tokens, i)?) };
        expr_interpreter::value_alg(counter, time, &Getters { get_alg: &ga, get_mix: &gm, get_tok: &gt }, alg)
    }

    /// `value_alg counter state alg`
    pub fn value_alg(&self, counter: &Counter, alg: &PAlgExpr) -> KResult<Nbr> {
        self.value_alg_at(counter, None, alg)
    }

    /// `value_bool counter state expr`
    pub fn value_bool(&self, counter: &Counter, expr: &PBoolExpr) -> KResult<bool> {
        if self.outdated {
            return Err(gri_assert(85));
        }
        let ga = |i: usize| -> KResult<PAlgExpr> { Ok(AlgExpr::Const(*get(&self.imp.variables_cache, i)?)) };
        let gm = |p: &[Vec<Id>]| -> KResult<Nbr> { Ok(Nbr::I(self.sum_instances_numbers(p))) };
        let gt = |i: usize| -> KResult<Nbr> { Ok(*get(&self.imp.tokens, i)?) };
        expr_interpreter::value_bool(counter, None, &Getters { get_alg: &ga, get_mix: &gm, get_tok: &gt }, expr)
    }

    /// `recompute env counter state i`
    fn recompute(&mut self, env: &Model, counter: &Counter, i: usize) -> KResult<()> {
        let v = match get(&self.imp.variables_overwrite, i)? {
            None => self.value_alg(counter, env.get_alg(i)?)?,
            Some(e) => self.value_alg(counter, e)?,
        };
        *self.imp.variables_cache.get_mut(i).ok_or_else(KappaError::index_out_of_bounds)? = v;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Activities
    // ------------------------------------------------------------------

    /// `activity state` (`Random_tree.total`)
    pub fn activity(&mut self) -> f64 {
        self.imp.activities.total()
    }

    fn get_activity(&mut self, i: usize) -> KResult<f64> {
        self.imp.activities.find(i as i64).map_err(tree_err)
    }

    fn set_activity(&mut self, i: usize, v: f64) -> KResult<()> {
        self.imp.activities.add(i as i64, v).map_err(tree_err)
    }

    /// `initial_activity ~outputs env counter state`
    fn initial_activity(&mut self, outputs: &mut Outputs, env: &Model, counter: &Counter) -> KResult<()> {
        for (i, rule) in env.rules.iter().enumerate() {
            if rule.connected_components.is_empty() {
                match self.value_alg(counter, &rule.rate.0)?.to_float() {
                    None => {
                        let mut r = Ok(());
                        let w = crate::data::render_warning(Some(&rule.rate.1), &mut |f| {
                            f.print_string("Problematic rule rate replaced by 0");
                            r = kappa_terms::kappa_printer::elementary_rule(f, false, Some(env), rule);
                        });
                        r?;
                        outputs(Data::Warning(w))
                    }
                    Some(rate) => self.set_activity(2 * i, rate)?,
                }
            }
        }
        Ok(())
    }

    /// `empty ~outputs ~with_trace random_state env counter`
    pub fn empty(
        outputs: &mut Outputs,
        with_trace: bool,
        random_state: State,
        env: &Model,
        counter: &Counter,
    ) -> KResult<Graph> {
        let activity_tree = RandomTree::create(2 * env.nb_rules());
        let unary_patterns = env.unary_patterns()?;
        let always_outdated = Set::union(&env.dependencies_in_time, &env.dependencies_in_event);
        let with_connected_components = !unary_patterns.is_empty();
        let nb_algs = env.algs.size();
        let domain = env.domain();
        let mut cand = Graph {
            imp: Imp {
                activities: activity_tree,
                precomputed: Precomputed { unary_patterns, always_outdated: always_outdated.clone() },
                instances: Instances::empty(domain),
                variables_overwrite: vec![None; nb_algs],
                variables_cache: vec![Nbr::I(0); nb_algs],
                tokens: vec![Nbr::I(0); env.tokens.size()],
                random_state,
                story_machinery: if with_trace { Some(domain.new_obs_map(|_| VecDeque::new())) } else { None },
                species: domain.new_obs_map(|_| VecDeque::new()),
                changed_connectivity: ModCcsCache::create(32),
            },
            outdated: false,
            debug_mode: false,
            matchings_of_rule: BTreeMap::new(),
            unary_candidates: BTreeMap::new(),
            nb_rectangular_instances_by_cc: BTreeMap::new(),
            edges: Edges::empty(with_connected_components),
            outdated_elements: always_outdated,
            journal: Journal::default(),
        };
        for i in 0..nb_algs {
            cand.recompute(env, counter, i)?;
        }
        cand.initial_activity(outputs, env, counter)?;
        Ok(cand)
    }

    // ------------------------------------------------------------------
    // Picking instances
    // ------------------------------------------------------------------

    /// `pick_a_rule_instance ~debug_mode state random_state domain edges
    /// ?rule_id rule`
    fn pick_a_rule_instance(
        &mut self,
        dm: bool,
        domain: &Env,
        rule_id: Option<usize>,
        rule: &ElementaryRule,
    ) -> KResult<Option<Picked>> {
        if let Some(id) = rule_id {
            match self.matchings_of_rule.get(&id) {
                Some(l) if l.is_empty() => return Ok(None),
                Some(l) => {
                    let k = l.random(&mut self.imp.random_state).map_err(rand_err)?;
                    return Ok(Some(Picked { inj: l.matching(k)?, rev_roots: l.rev_roots(k), path: None }));
                }
                None => {}
            }
        }
        let edges = &self.edges;
        let r = self.imp.instances.fold_picked_instance(
            &mut self.imp.random_state,
            &rule.connected_components,
            (Matching::empty(), Vec::new()),
            |id, pattern, root, (inj, mut rev_roots)| {
                Ok(matching::reconstruct(dm, domain, edges, &inj, id, pattern, root)?.map(|inj2| {
                    rev_roots.insert(0, root);
                    (inj2, rev_roots)
                }))
            },
        )?;
        Ok(r.map(|(inj, rev_roots)| Picked { inj, rev_roots, path: None }))
    }

    /// `pick_a_unary_rule_instance ~debug_mode state random_state domain
    /// edges ~rule_id rule`
    fn pick_a_unary_rule_instance(
        &mut self,
        dm: bool,
        domain: &Env,
        rule_id: usize,
        rule: &ElementaryRule,
    ) -> KResult<Option<Picked>> {
        if let Some(l) = self.unary_candidates.get(&rule_id) {
            let p = kappa_ds::list_util::random(&mut self.imp.random_state, l).map_err(rand_err)?;
            return Ok(Some(p.clone()));
        }
        let pat1 = *get(&rule.connected_components, 0)?;
        let pat2 = *get(&rule.connected_components, 1)?;
        let empty = ValMap::empty();
        let vm = self.nb_rectangular_instances_by_cc.get(&rule_id).unwrap_or(&empty);
        let cc_id = vm.random(&mut self.imp.random_state).map_err(valmap_err)?;
        let (root1, root2) =
            self.imp.instances.pick_unary_instance_in_cc(&mut self.imp.random_state, (pat1, pat2), root_of(cc_id)?);
        if dm {
            debug_out("@[On roots:@ %i@ %i@]@.", &mut [Arg::I(root1), Arg::I(root2)]);
        }
        match matching::reconstruct(dm, domain, &self.edges, &Matching::empty(), 0, pat1, root_of(root1)?)? {
            None => Ok(None),
            Some(inj) => {
                match matching::reconstruct(dm, domain, &self.edges, &inj, 1, pat2, root_of(root2)?)? {
                    None => Ok(None),
                    Some(inj_out) => Ok(Some(Picked {
                        inj: inj_out,
                        rev_roots: vec![root_of(root2)?, root_of(root1)?],
                        path: None,
                    })),
                }
            }
        }
    }

    /// `pick_an_instance ~debug_mode env state`
    pub fn pick_an_instance(&mut self, dm: bool, env: &Model) -> KResult<Instance> {
        let (choice, _) = self.imp.activities.random(&mut self.imp.random_state).map_err(tree_err)?;
        let choice = usize::try_from(choice).map_err(|_| KappaError::index_out_of_bounds())?;
        let rule_id = choice / 2;
        let rule = rule_of(env, rule_id)?;
        let domain = env.domain();
        let instance = if choice % 2 == 1 {
            self.pick_a_unary_rule_instance(dm, domain, rule_id, rule)?
        } else {
            self.pick_a_rule_instance(dm, domain, Some(rule_id), rule)?
        };
        if lockstep::enabled() {
            lockstep::set_pick(
                rule_id,
                choice % 2 == 1,
                instance.as_ref().map(|p| p.rev_roots.iter().rev().copied().collect()),
            );
        }
        Ok((choice % 2 == 1, rule_id, instance))
    }

    /// `is_correct_instance env graph instance`
    pub fn is_correct_instance(&self, env: &Model, inst: &Instance) -> KResult<bool> {
        let (is_unary, rule_id, instance) = inst;
        let Some(p) = instance else { return Ok(true) };
        let rule = rule_of(env, *rule_id)?;
        let pats = &rule.connected_components;
        if pats.len() != p.rev_roots.len() {
            return Err(KappaError::InvalidArgument("array_fold_left2i".into()));
        }
        let mut b = true;
        for (cc, r) in pats.iter().zip(p.rev_roots.iter().rev()) {
            b = b && self.imp.instances.is_valid(*cc, *r);
        }
        Ok(b && (!*is_unary
            || match &p.path {
                Some(path) => self.edges.is_valid_path(path)?,
                None => match p.rev_roots.as_slice() {
                    [x, y] => self.edges.in_same_connected_component(*x, *y)?,
                    _ => return Err(gri_assert(1311)),
                },
            }))
    }

    // ------------------------------------------------------------------
    // Rule application
    // ------------------------------------------------------------------

    /// `apply_negative_transformation ?mod_connectivity_store instances
    /// (side_effects, edges) t` (side effects in OCaml list order)
    fn apply_negative_transformation(
        &mut self,
        side_effects: &mut Vec<(SAgent, usize)>,
        t: &Transformation<SAgent>,
    ) -> KResult<()> {
        match t {
            Transformation::Agent((id, _)) => self.edges.remove_agent(*id),
            Transformation::Freed(((id, _), s)) => self.edges.remove_free(*id, *s),
            Transformation::Linked(((id, _), s), ((id2, _), s2)) => {
                let cc_modif = self.edges.remove_link(*id, *s, *id2, *s2)?;
                self.imp.instances.break_apart_cc(&self.edges, Some(&mut self.imp.changed_connectivity), cc_modif)
            }
            Transformation::NegativeWhatEver(n) => {
                if side_effects.contains(n) {
                    side_effects.retain(|x| x != n);
                    return Ok(());
                }
                let ((id, _), s) = *n;
                match self.edges.link_destination(id, s)? {
                    None => self.edges.remove_free(id, s),
                    Some((nc2, s2)) => {
                        let cc_modif = self.edges.remove_link(id, s, nc2.0, s2)?;
                        self.imp.instances.break_apart_cc(
                            &self.edges,
                            Some(&mut self.imp.changed_connectivity),
                            cc_modif,
                        )?;
                        side_effects.insert(0, (nc2, s2));
                        Ok(())
                    }
                }
            }
            Transformation::PositiveInternalized(..) => {
                Err(KappaError::internal("PositiveInternalized in negative update", &Loc::dummy()))
            }
            Transformation::NegativeInternalized(((id, _), s)) => self.edges.remove_internal(*id, *s).map(|_| ()),
        }
    }

    /// `apply_positive_transformation ~debug_mode sigs
    /// ?mod_connectivity_store instances (inj2graph, side_effects, edges) t`
    fn apply_positive_transformation(
        &mut self,
        dm: bool,
        env: &Model,
        inj_nodes: &Matching,
        inj_fresh: &mut Map<usize, usize>,
        side_effects: &mut Vec<(SAgent, usize)>,
        t: &Transformation<Place>,
    ) -> KResult<Transformation<SAgent>> {
        match t {
            Transformation::Agent(n) => {
                let ty = n.get_type();
                let id = self.edges.add_agent(None, env.signatures(), ty)?;
                match n {
                    Place::Existing(..) => return Err(KappaError::Failure("Rule_interpreter.new_place".into())),
                    Place::Fresh(_, fid) => *inj_fresh = inj_fresh.add(*fid, id),
                }
                Ok(Transformation::Agent((id, ty)))
            }
            Transformation::Freed((n, s)) => {
                let nc = concretize_place(dm, inj_nodes, inj_fresh, n)?;
                self.edges.add_free(nc.0, *s)?;
                side_effects.retain(|x| *x != (nc, *s));
                Ok(Transformation::Freed((nc, *s)))
            }
            Transformation::Linked((n, s), (n2, s2)) => {
                let nc = concretize_place(dm, inj_nodes, inj_fresh, n)?;
                let nc2 = concretize_place(dm, inj_nodes, inj_fresh, n2)?;
                let modif_cc = self.edges.add_link(nc, *s, nc2, *s2)?;
                side_effects.retain(|x| *x != (nc, *s) && *x != (nc2, *s2));
                self.imp.instances.merge_cc(Some(&mut self.imp.changed_connectivity), modif_cc);
                Ok(Transformation::Linked((nc, *s), (nc2, *s2)))
            }
            Transformation::NegativeWhatEver(_) => {
                Err(KappaError::internal("NegativeWhatEver in positive update", &Loc::dummy()))
            }
            Transformation::PositiveInternalized(n, s, i) => {
                let nc = concretize_place(dm, inj_nodes, inj_fresh, n)?;
                self.edges.add_internal(nc.0, *s, *i)?;
                Ok(Transformation::PositiveInternalized(nc, *s, *i))
            }
            Transformation::NegativeInternalized(_) => {
                Err(KappaError::internal("NegativeInternalized in positive update", &Loc::dummy()))
            }
        }
    }

    fn update_roots_of(&mut self, is_add: bool, obs: &ObsAcc) -> KResult<()> {
        for (pat, (root, _)) in obs.obs_in_list_order() {
            self.imp.instances.update_roots(
                is_add,
                &self.imp.precomputed.unary_patterns,
                &self.edges,
                &mut self.imp.changed_connectivity,
                *pat,
                *root,
            )?;
        }
        Ok(())
    }

    /// `store_obs`: the new instances of tracked observables, in OCaml list
    /// order
    fn store_obs(&mut self, dm: bool, domain: &Env, new_obs: &ObsAcc) -> KResult<Vec<TrackedObs>> {
        let Some(tracked) = &self.imp.story_machinery else { return Ok(Vec::new()) };
        let mut acc = Vec::new();
        let empty = Map::empty();
        for (pattern, (root, _)) in new_obs.obs_in_list_order() {
            for (ev, patterns, tests) in obs_get(tracked, *pattern) {
                let injs = all_injections(
                    dm,
                    Some((*pattern, *root)),
                    None,
                    &self.imp.instances,
                    domain,
                    &mut self.edges,
                    patterns,
                )?;
                for k in 0..injs.len() {
                    let inj = injs.matching(k)?;
                    let f = |p: &Place| p.concretize(dm, &inj, &empty);
                    let tests2 = tests
                        .iter()
                        .map(|l| l.iter().map(|t| instantiation::concretize_test(&f, t)).collect::<KResult<Vec<_>>>())
                        .collect::<KResult<Vec<_>>>()?;
                    acc.push((ev.clone(), tests2));
                }
            }
        }
        acc.reverse();
        Ok(acc)
    }

    /// `store_event ~debug_mode counter inj2graph new_tracked_obs_instances
    /// event_kind ?path extra_side_effects rule outputs` (story machinery
    /// on); `extra` is `remaining_side_effects` in OCaml list order
    #[allow(clippy::too_many_arguments)]
    fn store_event(
        &self,
        dm: bool,
        counter: &mut Counter,
        inj_nodes: &Matching,
        inj_fresh: &Map<usize, usize>,
        new_tracked: Vec<TrackedObs>,
        ek: &EventKind,
        path: Option<Option<&Path>>,
        extra: &[(SAgent, usize)],
        rule: &ElementaryRule,
        outputs: &mut Outputs,
    ) -> KResult<()> {
        let f = |p: &Place| p.concretize(dm, inj_nodes, inj_fresh);
        let cevent = instantiation::concretize_event(&f, &rule.instantiations)?;
        let connectivity_tests = match path {
            None => Vec::new(),
            Some(None) => return Err(gri_assert(645)),
            Some(Some(path)) => path_tests(path, &cevent.tests),
        };
        let mut side_effects_dst: Vec<(SAgent, usize)> = extra.iter().rev().copied().collect();
        side_effects_dst.extend(cevent.side_effects_dst);
        let full = instantiation::Event {
            tests: cevent.tests,
            actions: cevent.actions,
            side_effects_src: cevent.side_effects_src,
            side_effects_dst,
            connectivity_tests,
        };
        let step = match ek {
            EventKind::Init(_) => Step::Init(full.actions),
            EventKind::Rule(r) => Step::Rule(*r, full, counter.next_step_simulation_info()),
            EventKind::Pert(p) => Step::Pert(p.clone(), full, counter.current_simulation_info()),
        };
        outputs(Data::TraceStep(trace::write_step(&step)));
        for (i, x) in new_tracked {
            let info = counter.next_story();
            outputs(Data::TraceStep(trace::write_step(&Step::Obs(i, x, info))));
        }
        Ok(())
    }

    /// `get_species_obs` + the `Species` outputs of `update_edges`
    fn output_species(&mut self, dm: bool, env: &Model, counter: &Counter, new_obs: &ObsAcc, outputs: &mut Outputs) -> KResult<()> {
        let mut acc = Vec::new();
        for (pattern, (root, _)) in new_obs.obs_in_list_order() {
            for (fname, patterns, _) in obs_get(&self.imp.species, *pattern) {
                let found = patterns.iter().any(|pid| compare_canonicals(*pid, *pattern).is_eq());
                if found {
                    let spec = self.edges.species(dm, env.signatures(), *root)?;
                    acc.push((fname.clone(), spec));
                }
            }
        }
        for (file, mixture) in acc.into_iter().rev() {
            crate::data::emit(outputs, Data::Species(file, counter.current_time(), mixture))?;
        }
        Ok(())
    }

    /// `update_edges ~debug_mode outputs counter domain inj_nodes state
    /// event_kind ?path rule sigs`
    #[allow(clippy::too_many_arguments)]
    fn update_edges(
        &mut self,
        dm: bool,
        outputs: &mut Outputs,
        counter: &mut Counter,
        env: &Model,
        inj_nodes: &Matching,
        ek: &EventKind,
        path: Option<Option<&Path>>,
        rule: &ElementaryRule,
    ) -> KResult<()> {
        if self.outdated {
            return Err(gri_assert(709));
        }
        self.outdated = true;
        let domain = env.domain();
        // negative update
        let empty = Map::empty();
        let concrete_removed =
            rule.removed.iter().map(|t| t.concretize(dm, inj_nodes, &empty)).collect::<KResult<Vec<_>>>()?;
        let mut del = ObsAcc::empty();
        for t in &concrete_removed {
            obs_from_transformation(dm, domain, &self.edges, &mut del, t)?;
        }
        let mut side_effects: Vec<(SAgent, usize)> = Vec::new();
        for t in &concrete_removed {
            self.apply_negative_transformation(&mut side_effects, t)?;
        }
        self.update_roots_of(false, &del)?;
        // positive update; `inserted` in push order (OCaml list: reversed)
        let mut inj_fresh = Map::empty();
        let mut inserted = Vec::with_capacity(rule.inserted.len() + side_effects.len());
        for t in &rule.inserted {
            inserted.push(self.apply_positive_transformation(
                dm,
                env,
                inj_nodes,
                &mut inj_fresh,
                &mut side_effects,
                t,
            )?);
        }
        for (nc, s) in &side_effects {
            self.edges.add_free(nc.0, *s)?;
            inserted.push(Transformation::Freed((*nc, *s)));
        }
        let mut new = ObsAcc::empty();
        for t in inserted.iter().rev() {
            obs_from_transformation(dm, domain, &self.edges, &mut new, t)?;
        }
        self.update_roots_of(true, &new)?;
        // store event
        let new_tracked = self.store_obs(dm, domain, &new)?;
        if self.imp.story_machinery.is_some() {
            self.store_event(dm, counter, inj_nodes, &inj_fresh, new_tracked, ek, path, &side_effects, rule, outputs)?;
        }
        self.output_species(dm, env, counter, &new, outputs)?;
        let deps = Set::union(&del.deps, &new.deps);
        self.outdated_elements = Set::union(&self.outdated_elements, &deps);
        self.outdated = false;
        Ok(())
    }

    fn max_dist_to_int(&self, counter: &Counter, d: &PAlgExpr) -> KResult<i64> {
        Ok(self.value_alg(counter, d)?.to_int())
    }

    /// `store_activity ~debug_mode store env counter state id syntax_id
    /// rate cc_va`
    #[allow(clippy::too_many_arguments)]
    fn store_activity(
        &mut self,
        store: &mut Store,
        env: &Model,
        counter: &Counter,
        id: usize,
        syntax_id: usize,
        rate: &PAlgExpr,
        cc_va: i64,
    ) -> KResult<()> {
        if self.debug_mode {
            let mut r = Ok(());
            let mut rule = |f: &mut Formatter| r = kappa_terms::model::print_rule(f, true, Some(env), id / 2);
            debug_out(
                "@[%sule %a has now %i instances.@]@.",
                &mut [Arg::s(if id % 2 == 1 { "Unary r" } else { "R" }), Arg::A(&mut rule), Arg::I(cc_va)],
            );
            r?;
        }
        let act = match self.value_alg(counter, rate)?.to_float() {
            None => {
                if cc_va == 0 {
                    0.
                } else {
                    f64::INFINITY
                }
            }
            Some(rate) => rate * cc_va as f64,
        };
        if act < 0. {
            let unary = id % 2 == 1;
            // `Model.get_ast_rule_rate_pos ~unary env syntax_id`, evaluated
            // first (OCaml tuples: right to left)
            let ast = get(&env.ast_rules, syntax_id.wrapping_sub(1))?;
            let pos = if unary {
                match &ast.2 .0.r_un_rate {
                    None => return Err(KappaError::Failure("No unary rate to get position of".into())),
                    Some((k, _)) => k.1.clone(),
                }
            } else {
                ast.2 .0.r_rate.1.clone()
            };
            // the rule `id / 2` of the activity slot `id` (2 * rule (+ 1)),
            // "Activity"/"Unary activity" (UB-21 fixed: OCaml printed the
            // rule `id`, or died on `index out of bounds`, and "ctivity")
            let mut r = Ok(());
            let msg = ocaml_compat::format::asprint(|f| {
                f.print_string(format!(
                    "At t={} {} of rule ",
                    ocaml_compat::printf::format_f(counter.current_time(), 2),
                    if unary { "Unary activity" } else { "Activity" }
                ));
                r = kappa_terms::model::print_rule(f, self.debug_mode, Some(env), id / 2);
                f.print_string(format!(" has become negative ({})", ocaml_compat::printf::format_f(act, 6)));
            });
            r?;
            return Err(KappaError::malformed(msg, &pos));
        }
        let old_act = self.get_activity(id)?;
        self.set_activity(id, act)?;
        store(syntax_id, old_act, act);
        Ok(())
    }

    /// `compute_unary_number` + the `store_activity` of `unary_rule_update`
    /// `changed`: the keys of `changed_connectivity` in `Hashtbl.fold` order.
    fn unary_rule_update(
        &mut self,
        env: &Model,
        counter: &Counter,
        i: usize,
        rule: &ElementaryRule,
        changed: &[i64],
        store: &mut Store,
    ) -> KResult<()> {
        let Some((unrate, _)) = &rule.unary_rate else { return Ok(()) };
        let pat1 = *get(&rule.connected_components, 0)?;
        let pat2 = *get(&rule.connected_components, 1)?;
        let old_pack = self.nb_rectangular_instances_by_cc.get(&i).cloned().unwrap_or_else(ValMap::empty);
        let instances = &self.imp.instances;
        let new_pack = changed.iter().fold(old_pack, |i_inst, &cc| {
            let new_v = instances.number_of_unary_instances_in_cc((pat1, pat2), cc as usize);
            if new_v == 0 {
                i_inst.remove(cc)
            } else {
                i_inst.add(cc, new_v)
            }
        });
        let va = new_pack.total();
        self.set_nb_rectangular_instances_by_cc(i, if va == 0 { None } else { Some(new_pack) });
        self.set_unary_candidates(i, None);
        self.store_activity(store, env, counter, 2 * i + 1, rule.syntactic_rule, &unrate.0, int63::of_int64(va))
    }

    fn update_aux(
        &mut self,
        env: &Model,
        counter: &Counter,
        deps: &DepSet,
        perts: &mut Vec<usize>,
        store: &mut Store,
    ) -> KResult<()> {
        for dep in deps.elements() {
            match dep {
                RevDep::Alg(j) => {
                    let j = usize::try_from(j).map_err(|_| KappaError::index_out_of_bounds())?;
                    self.recompute(env, counter, j)?;
                    let d = get(&env.algs_reverse_dependencies, j)?;
                    self.update_aux(env, counter, d, perts, store)?;
                }
                RevDep::Modif(p) => perts.insert(0, usize::try_from(p).map_err(|_| KappaError::index_out_of_bounds())?),
                RevDep::Rule(i) => {
                    let i = usize::try_from(i).map_err(|_| KappaError::index_out_of_bounds())?;
                    let rule = rule_of(env, i)?;
                    let pattern_va = self.imp.instances.number_of_instances(&rule.connected_components);
                    self.store_activity(store, env, counter, 2 * i, rule.syntactic_rule, &rule.rate.0, pattern_va)?;
                    self.set_matchings_of_rule(i, None);
                }
            }
        }
        Ok(())
    }

    /// `update_outdated_activities ~debug_mode store env counter state
    /// known_perts`: the perturbations to test, in OCaml list order
    pub fn update_outdated_activities(
        &mut self,
        store: &mut Store,
        env: &Model,
        counter: &Counter,
        known_perts: Vec<usize>,
    ) -> KResult<Vec<usize>> {
        if self.outdated {
            return Err(gri_assert(939));
        }
        let mut perts = known_perts;
        let deps = self.outdated_elements.clone();
        self.update_aux(env, counter, &deps, &mut perts, store)?;
        if !self.imp.changed_connectivity.is_empty() {
            // the table does not change during the loop: fold it once
            let changed: Vec<i64> = self.imp.changed_connectivity.iter().map(|(k, ())| k).collect();
            for (i, rule) in env.rules.iter().enumerate() {
                self.unary_rule_update(env, counter, i, rule, &changed, store)?;
            }
            self.imp.changed_connectivity.reset();
        }
        self.outdated_elements = self.imp.precomputed.always_outdated.clone();
        self.new_record();
        Ok(perts)
    }

    /// `overwrite_var i counter state expr`
    pub fn overwrite_var(&mut self, i: usize, counter: &Counter, expr: &PAlgExpr) -> KResult<()> {
        let v = self.value_alg(counter, expr)?;
        *self.imp.variables_overwrite.get_mut(i).ok_or_else(KappaError::index_out_of_bounds)? = Some(AlgExpr::Const(v));
        self.outdated_elements = self.outdated_elements.add(RevDep::Alg(i as i64));
        self.new_record();
        Ok(())
    }

    /// `update_tokens env counter state injected`
    fn update_tokens(&mut self, env: &Model, counter: &Counter, injected: &[(kappa_ds::loc::Annoted<PAlgExpr>, usize)]) -> KResult<()> {
        // List.rev_map evaluates in order and returns the reversed list
        let mut vals = Vec::with_capacity(injected.len());
        for ((expr, _), i) in injected {
            vals.push((self.value_alg(counter, expr)?, *i));
        }
        let mut rdeps = self.outdated_elements.clone();
        for (va, i) in vals.into_iter().rev() {
            let t = self.imp.tokens.get_mut(i).ok_or_else(KappaError::index_out_of_bounds)?;
            *t = t.add(va).map_err(expr_interpreter::nbr_error)?;
            let deps2 = get(&env.tokens_reverse_dependencies, i)?;
            if !deps2.is_empty() {
                rdeps = Set::union(&rdeps, deps2);
            }
        }
        self.outdated_elements = rdeps;
        self.new_record();
        Ok(())
    }

    /// `transform_by_a_rule` (never `Blocked` in KaSim)
    #[allow(clippy::too_many_arguments)]
    fn transform_by_a_rule(
        &mut self,
        dm: bool,
        outputs: &mut Outputs,
        env: &Model,
        counter: &mut Counter,
        ek: &EventKind,
        path: Option<Option<&Path>>,
        rule: &ElementaryRule,
        inj: &Matching,
    ) -> KResult<Outcome> {
        self.update_tokens(env, counter, &rule.delta_tokens)?;
        self.update_edges(dm, outputs, counter, env, inj, ek, path, rule)?;
        Ok(Outcome::Success)
    }

    /// `apply_given_unary_instance ~debug_mode ~outputs ~rule_id env
    /// counter state event_kind rule instance`
    #[allow(clippy::too_many_arguments)]
    fn apply_given_unary_instance(
        &mut self,
        dm: bool,
        outputs: &mut Outputs,
        rule_id: usize,
        env: &Model,
        counter: &mut Counter,
        ek: &EventKind,
        rule: &ElementaryRule,
        instance: &Option<Picked>,
    ) -> KResult<Outcome> {
        let Some(p) = instance else { return Ok(Outcome::Clash) };
        if self.outdated {
            return Err(gri_assert(1056));
        }
        let add_rule = |g: &mut Graph| {
            g.outdated_elements = g.outdated_elements.add(RevDep::Rule(rule_id as i64));
            g.new_record();
        };
        if p.path.is_some() {
            add_rule(self);
            return self.transform_by_a_rule(dm, outputs, env, counter, ek, Some(p.path.as_ref()), rule, &p.inj);
        }
        let max_distance = match &rule.unary_rate {
            None => None,
            Some((_, None)) => None,
            Some((_, Some(d))) => Some(self.max_dist_to_int(counter, d)?),
        };
        let domain = env.domain();
        let nodes = matching::elements_with_types(domain, &rule.connected_components, &p.inj)?;
        let hd = |i: usize| -> KResult<SAgent> {
            get(&nodes, i)?.first().copied().ok_or_else(|| KappaError::Failure("hd".into()))
        };
        if max_distance.is_none() && self.imp.story_machinery.is_none() {
            let (a, b) = (hd(0)?, hd(1)?);
            if self.edges.in_same_connected_component(a.0, b.0)? {
                add_rule(self);
                self.transform_by_a_rule(dm, outputs, env, counter, ek, Some(None), rule, &p.inj)
            } else {
                Ok(Outcome::Corrected)
            }
        } else {
            match self.edges.are_connected(max_distance, get(&nodes, 0)?, get(&nodes, 1)?)? {
                None => Ok(Outcome::Corrected),
                Some(path) => {
                    add_rule(self);
                    self.transform_by_a_rule(dm, outputs, env, counter, ek, Some(Some(&path)), rule, &p.inj)
                }
            }
        }
    }

    /// `apply_given_instance ~debug_mode ~outputs ?rule_id env counter state
    /// event_kind rule instance`
    #[allow(clippy::too_many_arguments)]
    fn apply_given_instance(
        &mut self,
        dm: bool,
        outputs: &mut Outputs,
        env: &Model,
        counter: &mut Counter,
        ek: &EventKind,
        rule: &ElementaryRule,
        instance: &Option<Picked>,
    ) -> KResult<Outcome> {
        let Some(p) = instance else { return Ok(Outcome::Clash) };
        if self.outdated {
            return Err(gri_assert(1107));
        }
        if dm {
            let mut roots = |f: &mut Formatter| {
                for (i, r) in p.rev_roots.iter().rev().enumerate() {
                    if i > 0 {
                        f.print_space();
                    }
                    f.print_int(*r as i64);
                }
            };
            debug_out("@[On roots:@ @[%a@]@]@.", &mut [Arg::A(&mut roots)]);
        }
        match &rule.unary_rate {
            None => self.transform_by_a_rule(dm, outputs, env, counter, ek, None, rule, &p.inj),
            Some((_, None)) => match p.rev_roots.as_slice() {
                [root1, root0] => {
                    if self.edges.in_same_connected_component(*root0, *root1)? {
                        Ok(Outcome::Corrected)
                    } else {
                        self.transform_by_a_rule(dm, outputs, env, counter, ek, None, rule, &p.inj)
                    }
                }
                _ => Err(KappaError::Failure("apply_given_rule unary rule without 2 patterns".into())),
            },
            Some((_, Some(dist))) => {
                let dist2 = Some(self.max_dist_to_int(counter, dist)?);
                let nodes = matching::elements_with_types(env.domain(), &rule.connected_components, &p.inj)?;
                match self.edges.are_connected(dist2, get(&nodes, 0)?, get(&nodes, 1)?)? {
                    None => self.transform_by_a_rule(dm, outputs, env, counter, ek, None, rule, &p.inj),
                    Some(_) => Ok(Outcome::Corrected),
                }
            }
        }
    }

    /// `apply_given_rule ~debug_mode ~outputs ?rule_id env counter state
    /// event_kind rule`
    #[allow(clippy::too_many_arguments)]
    pub fn apply_given_rule(
        &mut self,
        dm: bool,
        outputs: &mut Outputs,
        rule_id: Option<usize>,
        env: &Model,
        counter: &mut Counter,
        ek: &EventKind,
        rule: &ElementaryRule,
    ) -> KResult<Outcome> {
        let inst = self.pick_a_rule_instance(dm, env.domain(), rule_id, rule)?;
        self.apply_given_instance(dm, outputs, env, counter, ek, rule, &inst)
    }

    fn unary_filter(&self, counter: &Counter, rule: &ElementaryRule) -> KResult<UnaryFilter> {
        Ok(match &rule.unary_rate {
            None => None,
            Some((_, None)) => Some(None),
            Some((_, Some(d))) => Some(Some(self.max_dist_to_int(counter, d)?)),
        })
    }

    /// `force_rule ~debug_mode ~outputs env counter state event_kind
    /// ?rule_id rule`: `true` if the rule was applied
    #[allow(clippy::too_many_arguments)]
    pub fn force_rule(
        &mut self,
        dm: bool,
        outputs: &mut Outputs,
        env: &Model,
        counter: &mut Counter,
        rule_id: Option<usize>,
        ek: &EventKind,
        rule: &ElementaryRule,
    ) -> KResult<bool> {
        match self.apply_given_rule(dm, outputs, rule_id, env, counter, ek, rule)? {
            Outcome::Success => Ok(true),
            Outcome::Corrected | Outcome::Blocked | Outcome::Clash => {
                if self.outdated {
                    return Err(gri_assert(1165));
                }
                let unary_rate = self.unary_filter(counter, rule)?;
                let l = all_injections(
                    dm,
                    None,
                    unary_rate,
                    &self.imp.instances,
                    env.domain(),
                    &mut self.edges,
                    &rule.connected_components,
                )?;
                if l.is_empty() {
                    // the time of the moment it is emitted (UB-22 fixed)
                    let w = crate::data::CounterWarning::NotApply(trace::print_event_kind(ek));
                    outputs(Data::Warning(w.render(counter.current_time(), counter.current_event())));
                    Ok(false)
                } else {
                    let k = l.random(&mut self.imp.random_state).map_err(rand_err)?;
                    let h = l.matching(k)?;
                    match self.transform_by_a_rule(dm, outputs, env, counter, ek, None, rule, &h)? {
                        Outcome::Success => Ok(true),
                        Outcome::Blocked => Ok(false),
                        Outcome::Clash | Outcome::Corrected => Err(gri_assert(1199)),
                    }
                }
            }
        }
    }

    /// `adjust_rule_instances ~debug_mode ~rule_id env counter state rule`
    fn adjust_rule_instances(&mut self, dm: bool, rule_id: usize, env: &Model, counter: &Counter, rule: &ElementaryRule) -> KResult<()> {
        if self.outdated {
            return Err(gri_assert(1202));
        }
        let unary_rate = self.unary_filter(counter, rule)?;
        let matches = all_injections(
            dm,
            None,
            unary_rate,
            &self.imp.instances,
            env.domain(),
            &mut self.edges,
            &rule.connected_components,
        )?;
        let act = matches.len() as i64;
        self.set_matchings_of_rule(rule_id, Some(matches));
        self.new_record();
        self.store_activity(&mut |_, _, _| (), env, counter, 2 * rule_id, rule.syntactic_rule, &rule.rate.0, act)
    }

    /// `adjust_unary_rule_instances ~debug_mode ~rule_id env counter state
    /// rule`
    fn adjust_unary_rule_instances(
        &mut self,
        dm: bool,
        rule_id: usize,
        env: &Model,
        counter: &Counter,
        rule: &ElementaryRule,
    ) -> KResult<()> {
        if self.outdated {
            return Err(gri_assert(1226));
        }
        let domain = env.domain();
        let max_distance = match &rule.unary_rate {
            None | Some((_, None)) => None,
            Some((_, Some(d))) => Some(self.max_dist_to_int(counter, d)?),
        };
        let pats = &rule.connected_components;
        let pattern1 = *get(pats, 0)?;
        let pattern2 = *get(pats, 1)?;
        let edges = &mut self.edges;
        let mut cands = self.imp.instances.fold_unary_instances(
            (pattern1, pattern2),
            Vec::new(),
            &mut |(root1, root2), mut list| {
                let Some(inj) = matching::reconstruct(dm, domain, edges, &Matching::empty(), 0, pattern1, root1)? else {
                    return Ok(list);
                };
                let Some(inj2) = matching::reconstruct(dm, domain, edges, &inj, 1, pattern2, root2)? else {
                    return Ok(list);
                };
                match max_distance {
                    None => list.push(Picked { inj: inj2, rev_roots: vec![root2, root1], path: None }),
                    Some(_) => {
                        let nodes = matching::elements_with_types(domain, pats, &inj2)?;
                        if let Some(p) = edges.are_connected(max_distance, get(&nodes, 0)?, get(&nodes, 1)?)? {
                            list.push(Picked { inj: inj2, rev_roots: vec![root2, root1], path: Some(p) });
                        }
                    }
                }
                Ok(list)
            },
        )?;
        cands.reverse();
        let len = cands.len() as i64;
        self.set_unary_candidates(rule_id, if len == 0 { None } else { Some(cands) });
        self.new_record();
        let Some((unrate, _)) = &rule.unary_rate else { return Err(gri_assert(1240)) };
        self.store_activity(&mut |_, _, _| (), env, counter, 2 * rule_id + 1, rule.syntactic_rule, &unrate.0, len)
    }

    /// `apply_instance ~debug_mode ~outputs ?maxConsecutiveBlocked
    /// ~maxConsecutiveClash env counter graph instance`: the applied rule's
    /// syntactic id (if any) and whether the simulation must stop
    pub fn apply_instance(
        &mut self,
        dm: bool,
        outputs: &mut Outputs,
        max_consecutive_clash: i64,
        env: &Model,
        counter: &mut Counter,
        instance: &Instance,
    ) -> KResult<(Option<usize>, bool)> {
        let (is_unary, rule_id, inst) = instance;
        let (is_unary, rule_id) = (*is_unary, *rule_id);
        let ek = EventKind::Rule(rule_id);
        let rule = rule_of(env, rule_id)?;
        if dm {
            let mut r = Ok(());
            let mut unary = |f: &mut Formatter| {
                if is_unary {
                    f.print_string("unary");
                    f.print_space();
                }
            };
            let mut pr = |f: &mut Formatter| r = kappa_terms::kappa_printer::decompiled_rule(f, true, true, env, rule);
            debug_out(
                "@[<v>@[Applied@ %t%i:@]@ @[%a@]@]@.",
                &mut [Arg::A(&mut unary), Arg::I(rule_id as i64), Arg::A(&mut pr)],
            );
            r?;
        }
        let res = if is_unary {
            self.apply_given_unary_instance(dm, outputs, rule_id, env, counter, &ek, rule, inst)?
        } else {
            self.apply_given_instance(dm, outputs, env, counter, &ek, rule, inst)?
        };
        lockstep::set_outcome(match res {
            Outcome::Success => "success",
            Outcome::Clash => "clash",
            Outcome::Corrected => "corrected",
            Outcome::Blocked => "blocked",
        });
        match res {
            Outcome::Success => {
                let final_step = !counter.one_constructive_event(rule_id)?;
                Ok((Some(rule.syntactic_rule), final_step))
            }
            out => {
                let cont = match out {
                    Outcome::Clash => counter.one_clashing_instance_event(rule_id)?,
                    Outcome::Blocked => counter.one_blocked_event(),
                    _ if is_unary => counter.one_no_more_unary_event(rule_id)?,
                    _ => counter.one_no_more_binary_event(rule_id)?,
                };
                if counter.consecutive_null_event(rule_id)? < max_consecutive_clash {
                    Ok((None, !cont))
                } else {
                    if is_unary {
                        self.adjust_unary_rule_instances(dm, rule_id, env, counter, rule)?;
                    } else {
                        self.adjust_rule_instances(dm, rule_id, env, counter, rule)?;
                    }
                    Ok((None, !cont))
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Tracking
    // ------------------------------------------------------------------

    /// `add_tracked ~outputs patterns name tests state`
    pub fn add_tracked(&mut self, outputs: &mut Outputs, patterns: &[Id], name: &str, tests: &[Vec<Test<Place>>]) -> KResult<()> {
        if self.outdated {
            return Err(gri_assert(1385));
        }
        if self.imp.story_machinery.is_some() {
            self.outdate_and_copy();
        }
        match &mut self.imp.story_machinery {
            None => outputs(crate::data::warning(
                None,
                &format!("Observable {name} should be tracked but the trace is not stored"),
            )),
            Some(tp) => {
                for &pattern in patterns {
                    obs_slot(tp, pattern).push_front((name.to_string(), patterns.to_vec(), tests.to_vec()));
                }
            }
        }
        Ok(())
    }

    /// `remove_tracked patterns name state`
    pub fn remove_tracked(&mut self, patterns: &[Id], name: Option<&str>) -> KResult<()> {
        if self.outdated {
            return Err(gri_assert(1401));
        }
        if self.imp.story_machinery.is_none() {
            return Ok(());
        }
        self.outdate_and_copy();
        let Some(tp) = &mut self.imp.story_machinery else { return Ok(()) };
        match name {
            None => {
                let tester = |(_, el, _): &TrackedEntry| {
                    !patterns.iter().enumerate().fold(true, |b, (i, x)| b && el.get(i).is_some_and(|y| is_equal_canonicals(*x, *y)))
                };
                for &pattern in patterns {
                    obs_slot(tp, pattern).retain(|e| tester(e));
                }
            }
            Some(name) => {
                for l in tp.iter_mut() {
                    l.retain(|(n, _, _)| n != name);
                }
            }
        }
        Ok(())
    }

    /// `add_tracked_species patterns name tests state`
    pub fn add_tracked_species(&mut self, patterns: &[Id], name: &str, tests: &[Vec<Test<Place>>]) {
        self.outdate_and_copy();
        for &pattern in patterns {
            obs_slot(&mut self.imp.species, pattern).push_front((name.to_string(), patterns.to_vec(), tests.to_vec()));
        }
    }

    /// `remove_tracked_species name state`
    pub fn remove_tracked_species(&mut self, name: &str) {
        self.outdate_and_copy();
        for l in self.imp.species.iter_mut() {
            l.retain(|(n, _, _)| n != name);
        }
    }

    // ------------------------------------------------------------------
    // Snapshots, fingerprints
    // ------------------------------------------------------------------

    /// `snapshot ~debug_mode ~raw env counter state`
    pub fn snapshot(&mut self, dm: bool, raw: bool, env: &Model, counter: &Counter) -> KResult<Snapshot> {
        let agents = self.edges.build_user_snapshot(dm, raw, env.signatures())?;
        let tokens = self
            .imp
            .tokens
            .iter()
            .enumerate()
            .map(|(i, x)| Ok((env.tokens.elt_name(i)?.to_string(), *x)))
            .collect::<KResult<Vec<_>>>()?;
        Ok(Snapshot { event: counter.current_event(), time: counter.current_time(), agents, tokens })
    }

    /// `lockstep_fingerprints env state`: (rng, graph, activities)
    pub fn lockstep_fingerprints(&self, env: &Model) -> (String, String, String) {
        let rng = rng_fingerprint(&self.imp.random_state);
        let mut h = Hasher::new();
        h.feed_str(&self.edges.lockstep_hash());
        h.feed_str("tokens:");
        for t in &self.imp.tokens {
            match t {
                Nbr::F(f) => {
                    h.feed_str("F");
                    h.feed_float(*f);
                }
                Nbr::I(i) => {
                    h.feed_str("I");
                    h.feed_int(*i);
                }
                Nbr::I64(i) => {
                    h.feed_str("L");
                    h.feed_str(&format!("{i};"));
                }
            }
        }
        let activities = self.imp.activities.lockstep_hash(2 * env.nb_rules() as i64);
        (rng, h.hex(), activities)
    }

    /// `incorporate_extra_pattern ~debug_mode domain state pattern`
    pub fn incorporate_extra_pattern(&mut self, dm: bool, domain: &Env, pattern: Id) -> KResult<()> {
        if self.outdated {
            return Err(gri_assert(1251));
        }
        let roots = matching::roots_of(dm, domain, &self.edges, pattern)?;
        self.imp.instances.incorporate_extra_pattern(pattern, roots);
        self.new_record();
        Ok(())
    }
}
