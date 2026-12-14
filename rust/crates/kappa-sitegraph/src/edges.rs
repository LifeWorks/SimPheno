//! Port of `Edges` (core/siteGraphs/edges.ml): the mutable site graph of
//! the simulation.
//!
//! Exact-port notes:
//! * The tables are `Mods.DynArray`s ([`DynArray`]): reads past the end
//!   give the default (`[||]`, `None`), writes grow the arrays, and their
//!   length is observable (iteration in `all_agents_where`,
//!   `build_snapshot`, `lockstep_hash`).
//! * Connected-component ids are agent ids (the agent that started the
//!   component). Merging (`glue_connected_component`) and splitting
//!   (`separate_connected_component`, an alternating breadth-first search
//!   from both ends) use the two bitset caches exactly as OCaml does.
//! * OCaml marks the *previous* graph value as outdated (`tables <- None`)
//!   before every mutation. A mutation that raises therefore leaves the
//!   graph outdated: every later operation fails with `Assert_failure`
//!   and `lockstep_hash` reports `OUTDATED`. [`Edges`] methods take
//!   `&mut self` and reproduce this (the tables are dropped on error).
//! * Functions that raise in the middle of a cache traversal
//!   (`one_connected_component`) leave the cache marked, as in OCaml.
//! * The free-id list is kept in OCaml list order (head first). Invalid
//!   operations can put duplicates in it (`remove_agent` of a dead agent),
//!   which is reproduced.
//! * Not ported: `debug_print`, `print_path` (printers, Phase 5).
//!   `copy` does not reproduce the `DynArray.map` default quirk (the copy's
//!   growth reads the *original* array); `Edges.copy` is unused in KaSim.

use crate::agent::Agent;
use crate::signature::Signatures;
use crate::snapshot::{self, Snapshot};
use crate::user_graph;
use kappa_ds::dyn_array::DynArray;
use kappa_ds::error::{assert_failure, KResult, KappaError};
use kappa_ds::int_collection::IntCollection;
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use ocaml_compat::lockstep::Hasher;
use std::collections::{BTreeSet, VecDeque};

/// `Edge.t`: agent * site
pub type Edge = (Agent, usize);

const INT_L: usize = 31;

/// `Edges.Cache`: a bitset over agent ids with the list of touched words.
#[derive(Debug, Clone)]
struct Cache {
    tests: DynArray<i64>,
    bag: DynArray<usize>,
    limit: usize,
}

impl Cache {
    fn create() -> Cache {
        Cache { tests: DynArray::make(1, 0), bag: DynArray::make(1, 0), limit: 0 }
    }

    fn mark(&mut self, i: usize) {
        let x = i / INT_L;
        let old = *self.tests.get(x);
        if old == 0 {
            self.bag.set(self.limit, x);
            self.limit += 1;
        }
        self.tests.set(x, old | (1 << (i % INT_L)));
    }

    fn test(&self, i: usize) -> bool {
        *self.tests.get(i / INT_L) & (1 << (i % INT_L)) != 0
    }

    fn reset(&mut self) {
        for i in 0..self.limit {
            let b = *self.bag.get(i);
            self.tests.set(b, 0);
        }
        self.limit = 0;
    }

    fn iteri_reset(&mut self, mut f: impl FnMut(usize)) {
        for k in 0..self.limit {
            let i = *self.bag.get(k);
            let v = *self.tests.get(i);
            if v != 0 {
                let acc = INT_L * i;
                for j in 0..INT_L {
                    if v & (1 << j) != 0 {
                        f(acc + j);
                    }
                }
                self.tests.set(i, 0);
            }
        }
        self.limit = 0;
    }
}

/// A site's link (`(Agent.t * int) option`) in two words: `ag == NONE`
/// is `None`. The tables are kept compact (OCaml's are one word per
/// slot plus shared blocks): models with millions of agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    ag: usize,
    ty: u32,
    site: u32,
}

const NONE: usize = usize::MAX;
const FREE: Slot = Slot { ag: NONE, ty: 0, site: 0 };
/// `None` in the `u32` tables (internal states, sorts)
const NONE32: u32 = u32::MAX;

impl Slot {
    #[inline]
    fn of(((ag, ty), site): Edge) -> Slot {
        Slot { ag, ty: ty as u32, site: site as u32 }
    }

    #[inline]
    fn edge(self) -> Option<Edge> {
        if self.ag == NONE {
            None
        } else {
            Some(((self.ag, self.ty as usize), self.site as usize))
        }
    }

    /// the agent at the other end
    #[inline]
    fn dst(self) -> Option<usize> {
        if self.ag == NONE {
            None
        } else {
            Some(self.ag)
        }
    }
}

#[inline]
fn opt32(x: u32) -> Option<usize> {
    if x == NONE32 {
        None
    } else {
        Some(x as usize)
    }
}

/// A type or internal state id as stored (they are small: signature
/// indices).
fn to32(x: usize) -> KResult<u32> {
    u32::try_from(x).ok().filter(|&y| y != NONE32).ok_or_else(oob)
}

type Links = DynArray<Box<[Slot]>>;
/// connected component of each agent (`NONE`: none)
type Ccs = DynArray<usize>;

#[inline]
fn cc_of(ccs: &Ccs, i: usize) -> Option<usize> {
    let c = *ccs.get(i);
    if c == NONE {
        None
    } else {
        Some(c)
    }
}

fn neighbours(links: &Links, id: usize) -> &[Slot] {
    links.get(id)
}

fn glue_connected_component(links: &Links, cache: &mut Cache, ccs: &mut Ccs, node1: usize, node2: usize) {
    let cc_id_op = cc_of(ccs, node2);
    cache.mark(node1);
    let mut todos: Vec<usize> = vec![node1];
    loop {
        // `next` is built by prepending: keep it as an OCaml list (head first)
        let mut next: VecDeque<usize> = VecDeque::new();
        for &id in &todos {
            let l = neighbours(links, id);
            for site in (0..l.len()).rev() {
                if let Some(id2) = l[site].dst() {
                    if cc_of(ccs, id2) == cc_id_op || cache.test(id2) {
                        continue;
                    }
                    cache.mark(id2);
                    next.push_front(id2);
                }
            }
        }
        if next.is_empty() {
            cache.iteri_reset(|i| ccs.set(i, cc_id_op.unwrap_or(NONE)));
            return;
        }
        todos = next.into_iter().collect();
    }
}

/// `inspect_site cache ?dst_cache id site next`: `None` when a neighbour is
/// in `dst_cache`.
fn inspect_site(
    links: &Links,
    cache: &mut Cache,
    dst_cache: Option<&Cache>,
    id: usize,
    next: &mut VecDeque<usize>,
) -> bool {
    let l = neighbours(links, id);
    for site in (0..l.len()).rev() {
        if let Some(id2) = l[site].dst() {
            if dst_cache.is_some_and(|dc| dc.test(id2)) {
                return false;
            }
            if cache.test(id2) {
                continue;
            }
            cache.mark(id2);
            next.push_front(id2);
        }
    }
    true
}

fn separate_connected_component(
    links: &Links,
    caches: &mut (Cache, Cache),
    ccs: &mut Ccs,
    node1: usize,
    node2: usize,
) -> KResult<Option<(usize, usize)>> {
    let old_cc_id = cc_of(ccs, node1).ok_or_else(|| assert_failure("edges.ml", 112))?;
    let (c1, c2) = (&mut caches.0, &mut caches.1);
    c1.mark(node1);
    c2.mark(node2);
    // in_same_cc other_orig other_cache other_next this_orig this_cache this_next todos
    // `which`: false = side 1 (cache1) is "other", true = side 1 is "this"
    let mut this_is_1 = false;
    let (mut other_orig, mut this_orig) = (node1, node2);
    let mut other_next: VecDeque<usize> = VecDeque::from([node1]);
    let mut this_next: VecDeque<usize> = VecDeque::new();
    let mut todos: VecDeque<usize> = VecDeque::from([node2]);
    loop {
        let (this_cache, other_cache): (&mut Cache, &mut Cache) =
            if this_is_1 { (&mut *c1, &mut *c2) } else { (&mut *c2, &mut *c1) };
        if let Some(id) = todos.pop_front() {
            if !inspect_site(links, this_cache, Some(other_cache), id, &mut this_next) {
                this_cache.reset();
                other_cache.reset();
                return Ok(None);
            }
            continue;
        }
        if this_next.is_empty() {
            if this_cache.test(old_cc_id) {
                this_cache.reset();
                // mark_new_cc other_orig other_cache [] other_next
                let mut todos = other_next;
                loop {
                    let mut next = VecDeque::new();
                    while let Some(id) = todos.pop_front() {
                        inspect_site(links, other_cache, None, id, &mut next);
                    }
                    if next.is_empty() {
                        other_cache.iteri_reset(|i| ccs.set(i, other_orig));
                        return Ok(Some((old_cc_id, other_orig)));
                    }
                    todos = next;
                }
            } else {
                other_cache.reset();
                this_cache.iteri_reset(|i| ccs.set(i, this_orig));
                return Ok(Some((old_cc_id, this_orig)));
            }
        }
        // in_same_cc this_orig this_cache this_next other_orig other_cache [] other_next
        std::mem::swap(&mut other_orig, &mut this_orig);
        todos = std::mem::take(&mut other_next);
        other_next = std::mem::take(&mut this_next);
        this_is_1 = !this_is_1;
    }
}

#[derive(Debug, Clone)]
struct Tables {
    connect: Links,
    /// internal state of each site (`NONE32`: none)
    state: DynArray<Box<[u32]>>,
    /// type of each agent (`NONE32`: no agent)
    sort: DynArray<u32>,
    connected_component: Option<Ccs>,
    caches: (Cache, Cache),
}

/// `Edges.t`
#[derive(Debug, Clone)]
pub struct Edges {
    /// `None`: outdated (a mutation raised)
    tables: Option<Tables>,
    missings: BTreeSet<(usize, usize)>,
    /// (top id, free ids in OCaml list order)
    free_id: (usize, VecDeque<usize>),
    /// number of mutations so far (OCaml: each one makes the value it was
    /// applied to outdated, see [`Edges::poison`])
    writes: u64,
}

/// `Edges.stats`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub nb_agents: i64,
}

/// `Edges.path`: `((agent, site), (agent, site))` steps.
pub type Path = Vec<((Agent, usize), (Agent, usize))>;

/// The `assert false` of `match graph.tables with None -> assert false`
/// in `core/siteGraphs/edges.ml` at `line` (the function that met an
/// outdated graph)
fn outdated(line: u32) -> KappaError {
    kappa_ds::error::ocaml_assert_failure("core/siteGraphs/edges.ml", line, 12, 18)
}

fn oob() -> KappaError {
    KappaError::index_out_of_bounds()
}

/// An `assert` of `core/siteGraphs/edges.ml` (its text names the line and
/// the column of the `assert` keyword)
fn edges_assert(line: u32, col: u32) -> KappaError {
    kappa_ds::error::ocaml_assert_failure("core/siteGraphs/edges.ml", line, col, col + 6)
}

/// `assert (Mods.Int2Set.is_empty graph.missings)` at `line`
fn missings_assert(m: &BTreeSet<(usize, usize)>, line: u32) -> KResult<()> {
    if m.is_empty() {
        Ok(())
    } else {
        Err(edges_assert(line, 13))
    }
}

impl Edges {
    /// `empty ~with_connected_components`
    pub fn empty(with_connected_components: bool) -> Edges {
        Edges {
            tables: Some(Tables {
                connect: DynArray::make(1, Box::default()),
                state: DynArray::make(1, Box::default()),
                sort: DynArray::make(1, NONE32),
                connected_component: if with_connected_components { Some(DynArray::make(1, NONE)) } else { None },
                caches: (Cache::create(), Cache::create()),
            }),
            missings: BTreeSet::new(),
            free_id: (0, VecDeque::new()),
            writes: 0,
        }
    }

    /// `copy` (fresh caches)
    pub fn copy(&self) -> KResult<Edges> {
        let t = self.tables.as_ref().ok_or_else(|| outdated(224))?;
        Ok(Edges {
            tables: Some(Tables {
                connect: t.connect.clone(),
                state: t.state.clone(),
                sort: t.sort.clone(),
                connected_component: t.connected_component.clone(),
                caches: (Cache::create(), Cache::create()),
            }),
            missings: self.missings.clone(),
            free_id: self.free_id.clone(),
            writes: 0,
        })
    }

    fn tables(&self, line: u32) -> KResult<&Tables> {
        self.tables.as_ref().ok_or_else(|| outdated(line))
    }

    /// Run a mutation: the tables are taken out first (OCaml
    /// `graph.tables <- None`) and only put back on success.
    fn mutate<R>(&mut self, line: u32, f: impl FnOnce(&mut Tables) -> KResult<R>) -> KResult<R> {
        let mut t = self.tables.take().ok_or_else(|| outdated(line))?;
        self.writes += 1;
        let r = f(&mut t)?;
        self.tables = Some(t);
        Ok(r)
    }

    /// Whether a mutation raised earlier (OCaml: the value is outdated).
    pub fn is_outdated(&self) -> bool {
        self.tables.is_none()
    }

    /// The number of mutations made so far
    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// Make the graph outdated: OCaml's `Edges.t` value an operation
    /// started from, once a mutation was applied to it (`graph.tables <-
    /// None`), when that operation raised and the value is used again
    /// (every later operation fails on `assert false`)
    pub fn poison(&mut self) {
        self.tables = None;
    }

    /// `stats`
    pub fn stats(&self) -> Stats {
        Stats { nb_agents: self.free_id.0 as i64 - self.free_id.1.len() as i64 }
    }

    /// `add_agent ?id sigs ty graph`
    pub fn add_agent(&mut self, id: Option<usize>, sigs: &Signatures, ty: usize) -> KResult<usize> {
        let ar = sigs.arity(ty)?;
        let mut tables = self.tables.take().ok_or_else(|| outdated(254))?;
        self.writes += 1;
        let (h, free_id) = match id {
            Some(id) => {
                let (new_id, l) = &self.free_id;
                if id < *new_id {
                    let n = l.iter().filter(|&&i| i == id).count();
                    if n != 1 {
                        return Err(KappaError::internal(
                            format!("Try to add an agent with a the free id {id}"),
                            &Loc::dummy(),
                        ));
                    }
                    (id, (*new_id, l.iter().copied().filter(|&i| i != id).collect()))
                } else {
                    let mut l2: VecDeque<usize> = (*new_id..id).collect();
                    l2.extend(l.iter().copied());
                    (id, (id + 1, l2))
                }
            }
            None => {
                // (in place: nothing below can fail)
                let mut f = std::mem::take(&mut self.free_id);
                match f.1.pop_front() {
                    Some(h) => (h, f),
                    None => {
                        let h = f.0;
                        f.0 += 1;
                        (h, f)
                    }
                }
            }
        };
        for s in 0..ar {
            self.missings.insert((h, s));
        }
        let ty32 = to32(ty)?;
        tables.connect.set(h, vec![FREE; ar].into_boxed_slice());
        tables.state.set(h, vec![NONE32; ar].into_boxed_slice());
        tables.sort.set(h, ty32);
        if let Some(ccs) = &mut tables.connected_component {
            ccs.set(h, h);
        }
        self.tables = Some(tables);
        self.free_id = free_id;
        Ok(h)
    }

    /// `add_free ag s graph`
    pub fn add_free(&mut self, ag: usize, s: usize) -> KResult<()> {
        self.mutate(294, |t| {
            let slot = t.connect.get_mut(ag).and_then(|a| a.get_mut(s)).ok_or_else(oob)?;
            *slot = FREE;
            Ok(())
        })?;
        self.missings.remove(&(ag, s));
        Ok(())
    }

    /// `add_internal ag s i graph`
    pub fn add_internal(&mut self, ag: usize, s: usize, i: usize) -> KResult<()> {
        self.mutate(306, |t| {
            let slot = t.state.get_mut(ag).and_then(|a| a.get_mut(s)).ok_or_else(oob)?;
            *slot = to32(i)?;
            Ok(())
        })
    }

    /// `add_link (ag, ty) s (ag', ty') s' graph`: `Some (i, j)` means cc `j`
    /// is now merged into cc `i`.
    pub fn add_link(&mut self, (ag, ty): Agent, s: usize, (ag2, ty2): Agent, s2: usize) -> KResult<Option<(usize, usize)>> {
        let out = self.mutate(314, |t| {
            *t.connect.get_mut(ag).and_then(|a| a.get_mut(s)).ok_or_else(oob)? = Slot::of(((ag2, ty2), s2));
            *t.connect.get_mut(ag2).and_then(|a| a.get_mut(s2)).ok_or_else(oob)? = Slot::of(((ag, ty), s));
            match &mut t.connected_component {
                None => Ok(None),
                Some(ccs) => {
                    let i = cc_of(ccs, ag).ok_or_else(|| assert_failure("edges.ml", 268))?;
                    let j = cc_of(ccs, ag2).ok_or_else(|| assert_failure("edges.ml", 269))?;
                    if i == j {
                        Ok(None)
                    } else {
                        glue_connected_component(&t.connect, &mut t.caches.0, ccs, ag, ag2);
                        Ok(Some((j, i)))
                    }
                }
            }
        })?;
        self.missings.remove(&(ag2, s2));
        self.missings.remove(&(ag, s));
        Ok(out)
    }

    /// `remove_agent ag graph`
    pub fn remove_agent(&mut self, ag: usize) -> KResult<()> {
        self.mutate(350, |t| {
            t.connect.set(ag, Box::default());
            t.state.set(ag, Box::default());
            t.sort.set(ag, NONE32);
            if let Some(ccs) = &mut t.connected_component {
                ccs.set(ag, NONE);
            }
            Ok(())
        })?;
        self.missings.retain(|(a, _)| *a != ag);
        self.free_id.1.push_front(ag);
        Ok(())
    }

    /// `remove_free ag s graph` (asserts the site is free)
    pub fn remove_free(&mut self, ag: usize, s: usize) -> KResult<()> {
        self.mutate(371, |t| {
            if t.connect.get(ag).get(s).ok_or_else(oob)?.ag != NONE {
                return Err(edges_assert(374, 13));
            }
            Ok(())
        })?;
        self.missings.insert((ag, s));
        Ok(())
    }

    /// `get_internal ag s graph`
    pub fn get_internal(&self, ag: usize, s: usize) -> KResult<usize> {
        let t = self.tables(383)?;
        match opt32(*t.state.get(ag).get(s).ok_or_else(oob)?) {
            Some(i) => Ok(i),
            None => Err(KappaError::Failure(format!(
                "Site {s} of agent {ag} has no internal state in the current graph."
            ))),
        }
    }

    /// `get_sites ag graph`
    pub fn get_sites(&self, ag: usize) -> KResult<usize> {
        Ok(self.tables(394)?.state.get(ag).len())
    }

    /// `get_sort ag graph`
    pub fn get_sort(&self, ag: usize) -> KResult<usize> {
        match opt32(*self.tables(401)?.sort.get(ag)) {
            Some(ty) => Ok(ty),
            None => Err(KappaError::Failure(format!("Agent {ag} has no type in the current graph."))),
        }
    }

    /// `remove_internal ag s graph`: the previous state
    pub fn remove_internal(&mut self, ag: usize, s: usize) -> KResult<usize> {
        self.mutate(411, |t| {
            let slot = t.state.get_mut(ag).and_then(|a| a.get_mut(s)).ok_or_else(oob)?;
            let i = opt32(std::mem::replace(slot, NONE32));
            i.ok_or_else(|| edges_assert(417, 14))
        })
    }

    /// `remove_link ag s ag' s' graph`: `Some (i, j)` means the "new" cc `j`
    /// was separated from cc `i`.
    pub fn remove_link(&mut self, ag: usize, s: usize, ag2: usize, s2: usize) -> KResult<Option<(usize, usize)>> {
        let out = self.mutate(428, |t| {
            *t.connect.get_mut(ag).and_then(|a| a.get_mut(s)).ok_or_else(oob)? = FREE;
            *t.connect.get_mut(ag2).and_then(|a| a.get_mut(s2)).ok_or_else(oob)? = FREE;
            match &mut t.connected_component {
                None => Ok(None),
                Some(ccs) => separate_connected_component(&t.connect, &mut t.caches, ccs, ag, ag2),
            }
        })?;
        self.missings.insert((ag2, s2));
        self.missings.insert((ag, s));
        Ok(out)
    }

    /// `is_agent (ag, ty) graph`
    pub fn is_agent(&self, (ag, ty): Agent) -> KResult<bool> {
        let t = self.tables(449)?;
        missings_assert(&self.missings, 451)?;
        match opt32(*t.sort.get(ag)) {
            Some(ty2) => {
                if ty != ty2 {
                    return Err(edges_assert(454, 15));
                }
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// `is_agent_id ag graph`
    pub fn is_agent_id(&self, ag: usize) -> KResult<bool> {
        let t = self.tables(460)?;
        missings_assert(&self.missings, 462)?;
        Ok(*t.sort.get(ag) != NONE32)
    }

    /// `is_free ag s graph`
    pub fn is_free(&self, ag: usize, s: usize) -> KResult<bool> {
        let t = self.tables(467)?;
        missings_assert(&self.missings, 469)?;
        let a = t.connect.get(ag);
        Ok(!a.is_empty() && a.get(s).ok_or_else(oob)?.ag == NONE)
    }

    /// `is_internal i ag s graph`
    pub fn is_internal(&self, i: usize, ag: usize, s: usize) -> KResult<bool> {
        let t = self.tables(475)?;
        missings_assert(&self.missings, 477)?;
        let a = t.state.get(ag);
        Ok(!a.is_empty() && opt32(*a.get(s).ok_or_else(oob)?) == Some(i))
    }

    /// `link_exists ag s ag' s' graph`
    pub fn link_exists(&self, ag: usize, s: usize, ag2: usize, s2: usize) -> KResult<bool> {
        let t = self.tables(487)?;
        missings_assert(&self.missings, 489)?;
        let a = t.connect.get(ag);
        Ok(!a.is_empty()
            && match a.get(s).ok_or_else(oob)?.edge() {
                Some(((ag3, _), s3)) => ag2 == ag3 && s2 == s3,
                None => false,
            })
    }

    /// `exists_fresh ag s ty s' graph`
    pub fn exists_fresh(&self, ag: usize, s: usize, ty: usize, s2: usize) -> KResult<Option<usize>> {
        let t = self.tables(499)?;
        missings_assert(&self.missings, 501)?;
        let a = t.connect.get(ag);
        if a.is_empty() {
            return Ok(None);
        }
        Ok(match a.get(s).ok_or_else(oob)?.edge() {
            Some(((ag2, ty2), s3)) if ty2 == ty && s2 == s3 => Some(ag2),
            _ => None,
        })
    }

    /// `link_destination ag site graph`
    pub fn link_destination(&self, ag: usize, s: usize) -> KResult<Option<Edge>> {
        Ok(self.tables(517)?.connect.get(ag).get(s).ok_or_else(oob)?.edge())
    }

    /// `iter_neighbors f ag graph`
    pub fn iter_neighbors(&self, ag: usize, mut f: impl FnMut(Agent)) -> KResult<()> {
        for x in self.tables(522)?.connect.get(ag).iter().filter_map(|l| l.edge()) {
            f(x.0);
        }
        Ok(())
    }

    /// `all_agents_where f graph` (increasing ids)
    pub fn all_agents_where(&self, mut f: impl FnMut(Agent) -> KResult<bool>) -> KResult<IntCollection> {
        let t = self.tables(533)?;
        let mut out = IntCollection::create(0);
        for (id, ty) in t.sort.as_slice().iter().enumerate() {
            if let Some(ty) = opt32(*ty) {
                if f((id, ty))? {
                    out.add(id as i64);
                }
            }
        }
        Ok(out)
    }

    /// `in_same_connected_component ag ag' graph`
    pub fn in_same_connected_component(&self, ag: usize, ag2: usize) -> KResult<bool> {
        match &self.tables(547)?.connected_component {
            None => Err(KappaError::internal("in_same_connected_component while not tracking ccs", &Loc::dummy())),
            Some(ccs) => Ok(cc_of(ccs, ag) == cc_of(ccs, ag2)),
        }
    }

    /// `get_connected_component ag graph`
    pub fn get_connected_component(&self, ag: usize) -> KResult<Option<usize>> {
        match &self.tables(559)?.connected_component {
            None => Err(KappaError::internal("get_connected_component while not tracking ccs", &Loc::dummy())),
            Some(ccs) => Ok(cc_of(ccs, ag)),
        }
    }

    /// `species ~debug_mode sigs root graph`
    pub fn species(&mut self, debug_mode: bool, sigs: &Signatures, root: usize) -> KResult<user_graph::ConnectedComponent> {
        let t = self.tables.as_mut().ok_or_else(|| outdated(627))?;
        let specie = match opt32(*t.sort.get(root)) {
            None => {
                return Err(KappaError::internal(format!("Sort of node unavailable {root}"), &Loc::dummy()));
            }
            Some(ty) => {
                let cc = one_connected_component(sigs, ty, root, t)?;
                snapshot::cc_to_user_cc(false, debug_mode, true, sigs, &cc)?
            }
        };
        t.caches.0.reset();
        Ok(specie)
    }

    /// `build_snapshot ~raw sigs graph`
    pub fn build_snapshot(&mut self, raw: bool, sigs: &Signatures) -> KResult<Snapshot> {
        let t = self.tables.as_mut().ok_or_else(|| outdated(664))?;
        let mut ccs = Snapshot::builder(raw);
        let mut node = 0;
        while node != t.sort.length() {
            if !t.caches.0.test(node) {
                if let Some(ty) = opt32(*t.sort.get(node)) {
                    let out = one_connected_component(sigs, ty, node, t)?;
                    ccs.increment(sigs, out)?;
                }
            }
            node += 1;
        }
        t.caches.0.reset();
        Ok(ccs.finish())
    }

    /// `build_user_snapshot ~debug_mode ~raw sigs graph`
    pub fn build_user_snapshot(
        &mut self,
        debug_mode: bool,
        raw: bool,
        sigs: &Signatures,
    ) -> KResult<Vec<(i64, user_graph::ConnectedComponent)>> {
        self.build_snapshot(raw, sigs)?.export(debug_mode, raw, sigs)
    }

    /// `lockstep_hash` (docs/rust-rewrite/LOCKSTEP.md)
    pub fn lockstep_hash(&self) -> String {
        let mut h = Hasher::new();
        h.feed_str("free:");
        h.feed_int(self.free_id.0 as i64);
        for &i in &self.free_id.1 {
            h.feed_int(i as i64);
        }
        match &self.tables {
            None => h.feed_str("OUTDATED"),
            Some(t) => {
                for (ag, sites) in t.connect.as_slice().iter().enumerate() {
                    let Some(ty) = opt32(*t.sort.get(ag)) else { continue };
                    h.feed_str("A");
                    h.feed_int(ag as i64);
                    h.feed_int(ty as i64);
                    let states = t.state.get(ag);
                    for (s, link) in sites.iter().enumerate() {
                        match states.get(s).copied().and_then(opt32) {
                            Some(i) => h.feed_int(i as i64),
                            None => h.feed_str("_;"),
                        }
                        match link.edge() {
                            None => h.feed_str(".;"),
                            Some(((ag2, _), s2)) => {
                                h.feed_int(ag2 as i64);
                                h.feed_int(s2 as i64);
                            }
                        }
                    }
                }
            }
        }
        h.hex()
    }

    /// `is_valid_path p graph`
    pub fn is_valid_path(&self, p: &Path) -> KResult<bool> {
        for (((ag, _), s), ((ag2, _), s2)) in p {
            if !self.link_exists(*ag, *s, *ag2, *s2)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `are_connected ?max_distance graph nodes_x nodes_y`
    pub fn are_connected(&mut self, max_distance: Option<i64>, nodes_x: &[Agent], nodes_y: &[Agent]) -> KResult<Option<Path>> {
        if self.tables.is_none() {
            return Err(outdated(832));
        }
        let hx = nodes_x.first().ok_or_else(|| KappaError::Failure("hd".into()))?;
        let hy = nodes_y.first().ok_or_else(|| KappaError::Failure("hd".into()))?;
        if !self.in_same_connected_component(hx.0, hy.0)? {
            return Ok(None);
        }
        let t = self.tables.as_mut().ok_or_else(|| outdated(832))?;
        let mut prepare: Vec<(Agent, Path)> = Vec::new();
        for ag in nodes_x {
            t.caches.0.mark(ag.0);
            prepare.insert(0, (*ag, Vec::new()));
        }
        let is_in_nodes_y = |z: &Agent| nodes_y.contains(z);
        let out = breadth_first_traversal(max_distance, true, &is_in_nodes_y, &t.connect, &mut t.caches.0, prepare);
        match out.len() {
            0 => {
                t.caches.0.reset();
                Ok(None)
            }
            1 => {
                t.caches.0.reset();
                Ok(out.into_iter().next().map(|(_, p)| p))
            }
            _ => Err(KappaError::Failure("Edges.are_they_connected completely broken".into())),
        }
    }
}

/// `breadth_first_traversal ~looping:((-1,-1),-1) ?max_distance stop_on_find
/// is_interesting links cache [] todos` (the `looping` test never fires:
/// agent ids are non-negative). Paths are OCaml lists (head first).
fn breadth_first_traversal(
    max_distance: Option<i64>,
    stop_on_find: bool,
    is_interesting: &dyn Fn(&Agent) -> bool,
    links: &Links,
    cache: &mut Cache,
    todos: Vec<(Agent, Path)>,
) -> Vec<(usize, Path)> {
    let mut out: Vec<(usize, Path)> = Vec::new();
    let mut todos: VecDeque<(Agent, Path)> = todos.into();
    let mut next: VecDeque<(Agent, Path)> = VecDeque::new();
    let mut depth: i64 = 1;
    loop {
        if let Some((ag, path)) = todos.pop_front() {
            let l = neighbours(links, ag.0);
            for site in (0..l.len()).rev() {
                let Some(y @ (ag2, _)) = l[site].edge() else { continue };
                if cache.test(ag2.0) {
                    continue;
                }
                cache.mark(ag2.0);
                let mut path2 = Vec::with_capacity(path.len() + 1);
                path2.push((y, (ag, site)));
                path2.extend(path.iter().copied());
                let store = is_interesting(&ag2);
                if store {
                    out.insert(0, (ag2.0, path2.clone()));
                }
                next.push_front((ag2, path2));
                if store && stop_on_find {
                    return out;
                }
            }
            continue;
        }
        if next.is_empty() {
            return out;
        }
        match max_distance {
            Some(d) if d <= depth => return out,
            Some(_) => depth += 1,
            None => {}
        }
        todos = std::mem::take(&mut next);
    }
}

/// (node, type, (link, internal state) per site)
type Visited = (usize, usize, Vec<(Option<Edge>, Option<usize>)>);

/// `one_connected_component sigs ty node graph` (marks the first cache)
fn one_connected_component(sigs: &Signatures, ty: usize, node: usize, t: &mut Tables) -> KResult<snapshot::ConnectedComponent> {
    let mut id = 0usize;
    // acc: OCaml list, head = most recent
    let mut acc: Vec<Visited> = Vec::new();
    let mut known: Map<usize, usize> = Map::empty();
    let mut todos: VecDeque<(usize, usize)> = VecDeque::from([(node, ty)]);
    while let Some((node, ty)) = todos.pop_front() {
        if t.caches.0.test(node) {
            continue;
        }
        if *t.sort.get(node) == NONE32 {
            return Err(KappaError::Failure("Edges.one_connected_component".into()));
        }
        t.caches.0.mark(node);
        known = known.add(node, id);
        let arity = sigs.arity(ty)?;
        let mut ports = Vec::with_capacity(arity);
        for i in (0..arity).rev() {
            let link = t.connect.get(node).get(i).ok_or_else(oob)?.edge();
            if let Some((p, _)) = link {
                if !known.mem(&p.0) {
                    todos.push_front(p);
                }
            }
            let st = opt32(*t.state.get(node).get(i).ok_or_else(oob)?);
            ports.push((link, st));
        }
        ports.reverse();
        acc.push((node, ty, ports));
        id += 1;
    }
    // array_rev_map_of_list over the OCaml list = insertion order
    let mut out = Vec::with_capacity(acc.len());
    for (node_id_in_witness, node_type, sites) in acc {
        out.push(snapshot::CcNode {
            node_id_in_witness,
            node_type,
            node_sites: sites
                .into_iter()
                .map(|(link, site_state)| snapshot::CcSite {
                    site_link: link.map(|((n, _), s)| (known.find_default(usize::MAX, &n), s)),
                    site_state,
                })
                .collect(),
        });
    }
    Ok(out)
}
