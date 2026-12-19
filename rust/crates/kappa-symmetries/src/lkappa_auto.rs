//! Port of core/symmetries/lKappa_auto.ml: canonical forms of the
//! mixtures of LKappa rules, their number of automorphisms and of
//! connected components.

use crate::assert_false;
use crate::hashed_list::{self, Cache, HashedList};
use crate::ocaml_cmp::compare_set;
use kappa_ds::error::KResult;
use kappa_ds::set::Set;
use kappa_params::remanent_parameters_sig::RateConvention;
use kappa_terms::lkappa::{Link, RuleAgent, RuleInternal, Switching};
use kappa_terms::raw_mixture;
use ocaml_compat::format::Formatter;
use std::cmp::Ordering;
use std::collections::BTreeMap;

const FILE: &str = "lKappa_auto.ml";

/// `binding_id` (derived order = OCaml `compare`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingId {
    Lhs(i64),
    Rhs(i64),
    CopyLhs(i64),
}

/// `(int, unit) LKappa.link` with OCaml's constructor order: the constant
/// constructors (`ANY_FREE`, `LNK_FREE`, `LNK_ANY`, `LNK_SOME`) before the
/// blocks (`LNK_VALUE`, `LNK_TYPE`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ULink {
    AnyFree,
    LnkFree,
    LnkAny,
    LnkSome,
    LnkValue(i64),
    /// port, agent type
    LnkType(usize, usize),
}

impl ULink {
    /// `id`: forget the annotation
    pub fn of_link<A: Copy + Into<usize>, An>(l: &Link<A, An>) -> ULink {
        match l {
            Link::LnkValue(i, _) => ULink::LnkValue(*i),
            Link::LnkFree => ULink::LnkFree,
            Link::AnyFree => ULink::AnyFree,
            Link::LnkAny => ULink::LnkAny,
            Link::LnkSome => ULink::LnkSome,
            Link::LnkType(a, b) => ULink::LnkType((*a).into(), (*b).into()),
        }
    }

    /// `LKappa.print_link` with integer printers
    pub fn print(&self, f: &mut Formatter) {
        match self {
            ULink::AnyFree | ULink::LnkAny => f.print_string("#"),
            ULink::LnkType(p, a) => {
                f.print_int(*p as i64);
                f.print_string(".");
                f.print_int(*a as i64);
            }
            ULink::LnkSome => f.print_string("_"),
            ULink::LnkFree => f.print_string("."),
            ULink::LnkValue(i) => f.print_int(*i),
        }
    }
}

/// `Binding_states.t = int * (int, unit) LKappa.link`
pub type BindingState = (i64, ULink);
/// `Int2.t`
pub type Property = (i64, usize);

/// `cannonic_node` (`Regular` is tag 0, `Back_to` tag 1)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CannonicNode {
    Regular(usize, HashedList, HashedList),
    BackTo(usize),
}

/// `CannonicCache.hashed_list`
pub type CannonicHash = HashedList;
/// `CannonicMap`
pub type CannonicMap<T> = BTreeMap<CannonicHash, T>;
/// `RuleCache.hashed_list`
pub type RuleHash = HashedList;

/// `cache`
#[derive(Debug, Clone, Default)]
pub struct LCache {
    pub internal_state_cache: Cache<Property>,
    pub binding_state_cache: Cache<BindingState>,
    pub cannonic_cache: Cache<CannonicNode>,
    pub rule_cache: Cache<(CannonicHash, i64)>,
}

/// `init_cache ()`
pub fn init_cache() -> LCache {
    LCache::default()
}

/// What `LKappa_auto` reads of an `LKappa.rule`: the tested/modified
/// agents and the created ones.
pub trait RuleView {
    fn mix(&self) -> &[RuleAgent];
    fn created(&self) -> &[raw_mixture::Agent];
}

impl RuleView for kappa_terms::lkappa::Rule {
    fn mix(&self) -> &[RuleAgent] {
        &self.r_mix
    }
    fn created(&self) -> &[raw_mixture::Agent] {
        &self.r_created
    }
}

/// One agent of the translation: name, internal states, binding states,
/// bond sites
/// the bond sites are kept in insertion order (`IntSet.add` order): the
/// set itself (its tree shape decides OCaml's `compare`) is only built
/// when two agents tie on the other components
type TAgent = (usize, HashedList, HashedList, Vec<i64>);

fn set_of(v: &[i64]) -> Set<i64> {
    v.iter().fold(Set::empty(), |s, x| s.add(*x))
}

/// the elements of the interface, in increasing order
fn sorted(v: &[i64]) -> Vec<i64> {
    let mut v = v.to_vec();
    v.sort_unstable();
    v.dedup();
    v
}

fn cmp_tagent(a: &TAgent, b: &TAgent) -> Ordering {
    a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)).then_with(|| compare_set(&set_of(&a.3), &set_of(&b.3)))
}

type BondsMap = kappa_ds::fxhash::FxHashMap<(usize, i64), (usize, i64)>;

fn keeps_rhs(rc: RateConvention) -> bool {
    match rc {
        RateConvention::Common | RateConvention::Biochemist => true,
        RateConvention::NoCorrection | RateConvention::DivideByNbrOfAutosInLhs => false,
    }
}

fn state_of_internal(x: &RuleInternal) -> (Option<usize>, Option<usize>) {
    match x {
        RuleInternal::IAny => (None, None),
        RuleInternal::IAnyChanged(s) => (None, Some(*s)),
        RuleInternal::IAnyErased => (None, None),
        RuleInternal::IValChanged(s, s2) => (Some(*s), Some(*s2)),
        RuleInternal::IValErased(s) => (Some(*s), None),
    }
}

fn find_bond(bonds_map: &BondsMap, k: (usize, i64), line: u32, col: u32) -> KResult<(usize, i64)> {
    bonds_map.get(&k).copied().ok_or_else(|| assert_false(FILE, line, col))
}

/// `translate rate_convention cache rule`
fn translate(rc: RateConvention, cache: &mut LCache, mix: &[RuleAgent], created: &[raw_mixture::Agent]) -> KResult<(Vec<TAgent>, BondsMap)> {
    let keep = keeps_rhs(rc);
    let created: &[raw_mixture::Agent] = if keep { created } else { &[] };
    let n_agents = mix.len() + created.len();
    let mut array_name = vec![0usize; n_agents];
    // the `Binding_idMap` (its lists only matter as pairs)
    let mut scan: Vec<(BindingId, (usize, i64))> = Vec::new();
    let add_map = |i: BindingId, j: (usize, i64), scan: &mut Vec<(BindingId, (usize, i64))>| {
        let take = match i {
            BindingId::Lhs(_) => true,
            BindingId::Rhs(_) | BindingId::CopyLhs(_) => keep,
        };
        if take {
            scan.push((i, j));
        }
    };
    for (agent_id, agent) in mix.iter().enumerate() {
        array_name[agent_id] = agent.ra_type;
        let n_site = agent.ra_ports.len() as i64;
        for (site_id, ((state, _), switch)) in agent.ra_ports.iter().enumerate() {
            let site_id = site_id as i64;
            match (state, switch) {
                (Link::LnkValue(i, _), Switching::Maintained) => {
                    add_map(BindingId::Lhs(*i), (agent_id, site_id), &mut scan);
                    add_map(BindingId::CopyLhs(*i), (agent_id, site_id + n_site), &mut scan);
                }
                (Link::LnkValue(i, _), Switching::Linked(j)) => {
                    add_map(BindingId::Lhs(*i), (agent_id, site_id), &mut scan);
                    add_map(BindingId::Rhs(*j), (agent_id, site_id + n_site), &mut scan);
                }
                (Link::LnkValue(i, _), _) => add_map(BindingId::Lhs(*i), (agent_id, site_id), &mut scan),
                (_, Switching::Linked(j)) => add_map(BindingId::Rhs(*j), (agent_id, site_id + n_site), &mut scan),
                _ => {}
            }
        }
    }
    for (k, agent) in created.iter().enumerate() {
        let agent_id = mix.len() + k;
        array_name[agent_id] = agent.a_type;
        let n_site = agent.a_ports.len() as i64;
        for (site_id, state) in agent.a_ports.iter().enumerate() {
            if let raw_mixture::Link::Val(i) = state {
                add_map(BindingId::Rhs(*i), (agent_id, site_id as i64 + n_site), &mut scan);
            }
        }
    }
    let mut bonds_map: BondsMap = BondsMap::default();
    scan.sort_by_key(|x| x.0);
    let mut k = 0;
    while k < scan.len() {
        let key = scan[k].0;
        let mut e = k;
        while e < scan.len() && scan[e].0 == key {
            e += 1;
        }
        match &scan[k..e] {
            [(_, ab), (_, cd)] => {
                bonds_map.insert(*cd, *ab);
                bonds_map.insert(*ab, *cd);
            }
            _ => return Err(assert_false(FILE, 219, 25)),
        }
        k = e;
    }
    let mut array: Vec<TAgent> = Vec::with_capacity(n_agents);
    for (agent_id, agent) in mix.iter().enumerate() {
        let n_sites = agent.ra_ports.len() as i64;
        // rule_internal: OCaml list, built by prepending
        let mut rule_internal: Vec<Property> = Vec::new();
        for (site_id, state) in agent.ra_ints.iter().enumerate() {
            let site_id = site_id as i64;
            let (fst, snd) = state_of_internal(state);
            if let Some(x) = fst {
                rule_internal.push((site_id, x));
            }
            if keep {
                if let Some(x) = snd {
                    rule_internal.push((site_id + n_sites, x));
                }
            }
        }
        if keep && agent.ra_erased {
            rule_internal.push((-1, 0));
        }
        rule_internal.reverse();
        let mut rule_port: Vec<BindingState> = Vec::new();
        let mut interface: Vec<i64> = Vec::new();
        for (site_id, ((port, _), switch)) in agent.ra_ports.iter().enumerate() {
            let site_id = site_id as i64;
            match port {
                Link::LnkValue(..) => {
                    let (ag_partner, site_partner) = find_bond(&bonds_map, (agent_id, site_id), 272, 26)?;
                    let ag_partner = array_name[ag_partner];
                    rule_port.push((site_id, ULink::LnkType(site_partner as usize, ag_partner)));
                    interface.push(site_id);
                }
                _ => rule_port.push((site_id, ULink::of_link(port))),
            }
            if keep {
                match (port, switch) {
                    (_, Switching::Linked(_)) => {
                        let site_id = site_id + n_sites;
                        let (ag_partner, site_partner) = find_bond(&bonds_map, (agent_id, site_id), 296, 28)?;
                        let ag_partner = array_name[ag_partner];
                        rule_port.push((site_id, ULink::LnkType(site_partner as usize, ag_partner)));
                        interface.push(site_id);
                    }
                    (Link::LnkValue(..), Switching::Maintained) => {
                        let site_id = site_id + n_sites;
                        let (ag_partner, site_partner) = find_bond(&bonds_map, (agent_id, site_id), 308, 28)?;
                        let ag_partner = array_name[ag_partner];
                        rule_port.push((site_id, ULink::LnkType(site_partner as usize, ag_partner)));
                        interface.push(site_id);
                    }
                    (_, Switching::Maintained | Switching::Erased) => {}
                    (_, Switching::Freed) => rule_port.push((site_id + n_sites, ULink::LnkFree)),
                }
            }
        }
        rule_port.reverse();
        let rule_internal = cache.internal_state_cache.hash(&rule_internal);
        let rule_port = cache.binding_state_cache.hash(&rule_port);
        array.push((agent.ra_type, rule_internal, rule_port, interface));
    }
    for (k, agent) in created.iter().enumerate() {
        let agent_id = mix.len() + k;
        let n_sites = agent.a_ports.len() as i64;
        let mut rule_internal: Vec<Property> = Vec::new();
        for (k, state) in agent.a_ints.iter().enumerate() {
            if let Some(x) = state {
                rule_internal.push((k as i64 + n_sites, *x));
            }
        }
        rule_internal.reverse();
        let mut rule_port: Vec<BindingState> = Vec::new();
        let mut interface: Vec<i64> = Vec::new();
        for (k, port) in agent.a_ports.iter().enumerate() {
            let site_id = k as i64 + n_sites;
            match port {
                raw_mixture::Link::Val(_) => {
                    let (ag_partner, site_partner) = find_bond(&bonds_map, (agent_id, site_id), 362, 26)?;
                    let ag_partner = array_name[ag_partner];
                    rule_port.push((site_id, ULink::LnkType(site_partner as usize, ag_partner)));
                    interface.push(site_id);
                }
                raw_mixture::Link::Free => rule_port.push((site_id, ULink::LnkFree)),
            }
        }
        rule_port.reverse();
        let rule_internal = cache.internal_state_cache.hash(&rule_internal);
        let rule_port = cache.binding_state_cache.hash(&rule_port);
        array.push((agent.a_type, rule_internal, rule_port, interface));
    }
    Ok((array, bonds_map))
}

/// `extract_cc n bonds_map array ag_id` (an OCaml list: last visited first)
fn extract_cc(n: usize, bonds_map: &BondsMap, array: &[TAgent], ag_id: usize) -> KResult<Vec<usize>> {
    let mut seen = vec![false; n];
    // to_visit: an OCaml list, head at the end of the Vec
    let mut to_visit: Vec<usize> = vec![ag_id];
    let mut acc: Vec<usize> = Vec::new();
    while let Some(head) = to_visit.pop() {
        if seen[head] {
            continue;
        }
        seen[head] = true;
        for site_id in sorted(&array[head].3) {
            match bonds_map.get(&(head, site_id)) {
                None => return Err(assert_false(FILE, 426, 22)),
                Some((a, _)) => to_visit.push(*a),
            }
        }
        acc.push(head);
    }
    acc.reverse();
    Ok(acc)
}

/// `decompose bonds_map array`: the CCs, the last one found first
fn decompose(bonds_map: &BondsMap, array: &[TAgent]) -> KResult<Vec<Vec<usize>>> {
    let n = array.len();
    let mut set: std::collections::BTreeSet<usize> = (0..n).collect();
    let mut acc: Vec<Vec<usize>> = Vec::new();
    while let Some(min_elt) = set.iter().next().copied() {
        let cc = extract_cc(n, bonds_map, array, min_elt)?;
        for elt in &cc {
            set.remove(elt);
        }
        acc.push(cc);
    }
    acc.reverse();
    Ok(acc)
}

/// `cannonical_of_root bonds_map array ag_id` (an OCaml list: the last
/// node first)
fn cannonical_of_root(bonds_map: &BondsMap, array: &[TAgent], ag_id: usize) -> KResult<Vec<CannonicNode>> {
    let (agent_name, prop, binding, intf) = &array[ag_id];
    // stack: OCaml list, head at the end; each entry: the remaining sites
    // in increasing order (a cursor into a sorted Vec)
    let mut stack: Vec<(usize, Vec<i64>, usize)> = vec![(ag_id, sorted(intf), 0)];
    let mut acc: Vec<CannonicNode> = vec![CannonicNode::Regular(*agent_name, *prop, *binding)];
    let mut node_id = 0usize;
    let mut port_seen: std::collections::BTreeSet<(usize, i64)> = std::collections::BTreeSet::new();
    let mut agent_seen: BTreeMap<usize, usize> = BTreeMap::new();
    while let Some(top) = stack.last_mut() {
        let ag_id = top.0;
        let Some(&s) = top.1.get(top.2) else {
            stack.pop();
            continue;
        };
        top.2 += 1;
        if port_seen.contains(&(ag_id, s)) {
            continue;
        }
        let Some((ag_id2, s2)) = bonds_map.get(&(ag_id, s)).copied() else {
            return Err(assert_false(FILE, 486, 18));
        };
        match agent_seen.get(&ag_id2) {
            None => {
                let (agent_name, prop, binding, intf) = &array[ag_id2];
                let intf: Vec<i64> = sorted(intf).into_iter().filter(|x| *x != s2).collect();
                agent_seen.insert(ag_id2, node_id);
                stack.push((ag_id2, intf, 0));
                acc.push(CannonicNode::Regular(*agent_name, *prop, *binding));
                node_id += 1;
            }
            Some(fst_pos) => {
                port_seen.insert((ag_id2, s2));
                acc.push(CannonicNode::BackTo(*fst_pos));
                node_id += 1;
            }
        }
    }
    acc.reverse();
    Ok(acc)
}

/// `keep_this_cc rate_convention n_agents cc`
fn keep_this_cc(rc: RateConvention, n_agents: usize, cc: &[usize]) -> bool {
    match rc {
        RateConvention::Biochemist => cc.iter().any(|i| *i < n_agents),
        _ => true,
    }
}

/// `mixture_to_species_map rate_convention cache rule`: per canonical CC,
/// (number of occurrences, number of automorphisms)
pub fn mixture_to_species_map(
    rc: RateConvention,
    cache: &mut LCache,
    rule: &dyn RuleView,
) -> KResult<CannonicMap<(i64, i64)>> {
    let mut map: CannonicMap<(i64, i64)> = BTreeMap::new();
    let n_agents = rule.mix().len();
    let (array, bonds_map) = translate(rc, cache, rule.mix(), rule.created())?;
    let cc_list = decompose(&bonds_map, &array)?;
    for cc in &cc_list {
        if !keep_this_cc(rc, n_agents, cc) {
            continue;
        }
        let Some((h, t)) = cc.split_first() else { continue };
        // occs: an OCaml list (head = most recent)
        let mut best = &array[*h];
        let mut occs: Vec<usize> = vec![*h];
        for i in t {
            match cmp_tagent(&array[*i], best) {
                Ordering::Less => {
                    best = &array[*i];
                    occs = vec![*i];
                }
                Ordering::Equal => occs.push(*i),
                Ordering::Greater => {}
            }
        }
        // `List.rev_map (cannonical_of_root ...) occs`: applied from the
        // head of occs (the most recent), result in the order of
        // appearance
        let mut occs_c: Vec<Vec<CannonicNode>> = Vec::with_capacity(occs.len());
        for i in occs.iter().rev() {
            occs_c.push(cannonical_of_root(&bonds_map, &array, *i)?);
        }
        occs_c.reverse();
        let Some((h, t)) = occs_c.split_first() else { return Err(assert_false(FILE, 549, 22)) };
        let mut cannonic = cache.cannonic_cache.hash(h);
        let mut nauto = 1i64;
        for list in t {
            let hash = cache.cannonic_cache.hash(list);
            match cannonic.cmp(&hash) {
                Ordering::Less => {}
                Ordering::Equal => nauto += 1,
                Ordering::Greater => {
                    cannonic = hash;
                    nauto = 1;
                }
            }
        }
        match map.get(&cannonic).copied() {
            None => {
                map.insert(cannonic, (1, nauto));
            }
            Some((occ, nauto2)) if nauto == nauto2 => {
                map.insert(cannonic, (occ + 1, nauto));
            }
            Some(_) => return Err(assert_false(FILE, 568, 24)),
        }
    }
    Ok(map)
}

/// `nauto_kind nauto nocc`
fn nauto_kind(nauto: i64, nocc: i64) -> i64 {
    let mut acc = 1i64;
    let mut k = nocc;
    while k != 0 {
        acc = ocaml_compat::int63::mul(ocaml_compat::int63::mul(acc, k), nauto);
        k -= 1;
    }
    acc
}

/// `nauto_of_map map`
pub fn nauto_of_map(map: &CannonicMap<(i64, i64)>) -> i64 {
    map.values().fold(1, |acc, (nocc, nauto)| ocaml_compat::int63::mul(acc, nauto_kind(*nauto, *nocc)))
}

/// `nauto rate_convention cache rule`
pub fn nauto(rc: RateConvention, cache: &mut LCache, rule: &dyn RuleView) -> KResult<i64> {
    let map = mixture_to_species_map(rc, cache, rule)?;
    Ok(nauto_of_map(&map))
}

/// `ncc_of_map map`
pub fn ncc_of_map(map: &CannonicMap<(i64, i64)>) -> i64 {
    map.values().fold(0, |acc, (nocc, _)| acc + nocc)
}

/// `cannonic_form cache rule`
pub fn cannonic_form(cache: &mut LCache, rule: &dyn RuleView) -> KResult<RuleHash> {
    let map = mixture_to_species_map(RateConvention::Common, cache, rule)?;
    // `CannonicMap.fold` prepends: the largest key first
    let pair_list: Vec<(CannonicHash, i64)> = map.iter().rev().map(|(c, (nocc, _))| (*c, *nocc)).collect();
    Ok(cache.rule_cache.hash(&pair_list))
}

/// `n_cc cache rule`
pub fn n_cc(cache: &mut LCache, rule: &dyn RuleView) -> KResult<i64> {
    let map = mixture_to_species_map(RateConvention::NoCorrection, cache, rule)?;
    Ok(ncc_of_map(&map))
}

/// `RuleCache.int_of_hashed_list`
pub fn int_of_hashed_list(h: HashedList) -> usize {
    h
}

/// `RuleCache.empty`
pub const RULE_CACHE_EMPTY: RuleHash = hashed_list::EMPTY;
