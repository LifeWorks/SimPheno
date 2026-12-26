//! Port of `Pattern` (core/term/pattern.ml): connected components (CCs), the
//! building environment [`PreEnv`] and the final domain [`Env`].
//!
//! Faithfulness notes (each one is observable):
//! * CC ids are allocated as in OCaml (`fresh_cc_id` = 1 + max id, sharing
//!   via `weight`/`coarse_hash` buckets, `saturate` in level/hash order); the
//!   hash uses 63-bit wrapping arithmetic.
//! * `Int2Set.choose` is the AVL **root** (shape-dependent), so
//!   `matchings`/`infs` use the exact `kappa_ds::set::Set`.
//! * `PreEnv.id_by_type` is a mutable array shared (OCaml aliasing) by the
//!   `PreEnv` values derived from one another, every `Work` and the final
//!   [`Env`]: `new_node` pops from it, `raw_finish_new` pushes back,
//!   `merge_compatible` (in `finalize`) rewrites it. [`IdByType`] is an
//!   `Rc<RefCell<..>>` for that reason.
//! * `used_by_a_begin_new` is shared between clones of a `PreEnv` (OCaml
//!   mutable field of one record).
//! * OCaml `int list`s are `Vec`s in list order (head first).
//! * `Env.of_yojson` rebuilds `nodes_by_type` by prepending ids in increasing
//!   order (lists come out **descending**), recomputes `recogn_nav` from that
//!   and leaves `counters_info` empty, as OCaml does. UB-17 (fixed): when a
//!   CC's per-type lists are not all descending, the writer adds a
//!   `"nodes_by_type"` field and the reader restores them (hence the same
//!   `recogn_nav`) from it; see [`cc_to_yojson`].
//!
//! Errors: OCaml exceptions are `KappaError`s; `assert false` is
//! `KappaError::Exn("Assert_failure(pattern.ml:LINE)")`.
//!
//! Not ported: `ObsMap` (a `DynArray`; [`Env::new_obs_map`] gives a `Vec`).

use crate::contact_map::ContactMap;
use kappa_ds::error::{assert_failure, KResult, KappaError};
use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_ds::operator::RevDep;
use kappa_ds::renaming::Renaming;
use kappa_ds::set::Set;
use kappa_sitegraph::counters_info::{get_counter_sig, CountersInfo};
use kappa_sitegraph::navigation::{self, Abstract, AbstractNav, Arrow, Step};
use kappa_sitegraph::signature::Signatures;
use ocaml_compat::format::{BoxType, Formatter};
use ocaml_compat::int63;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// An `assert` of `core/term/pattern.ml` at `line` (the column is that of
/// its `assert` keyword)
fn af(line: u32) -> KappaError {
    let col = match line {
        105 => 4,
        244 => 12,
        402 => 18,
        407 | 412 | 540 => 16,
        622 => 14,
        688 => 38,
        1004 | 1029 => 22,
        1008 | 1706 => 20,
        1573 => 27,
        1609 => 61,
        1632 => 45,
        1639 => 18,
        1815 => 24,
        // `List_util.pop_last []` (unreachable: `l` is not empty)
        _ => return assert_failure("pattern.ml", line),
    };
    kappa_ds::error::ocaml_assert_failure("core/term/pattern.ml", line, col, col + 6)
}

// ---------------------------------------------------------------------------
// Sharing level, DepSet
// ---------------------------------------------------------------------------

/// `Pattern.sharing_level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharingLevel {
    NoSharing,
    CompatiblePatterns,
    MaxSharing,
}

impl SharingLevel {
    pub fn to_json(self) -> Json {
        Json::str(match self {
            SharingLevel::NoSharing => "no_sharing",
            SharingLevel::CompatiblePatterns => "compatible_patterns",
            SharingLevel::MaxSharing => "max_sharing",
        })
    }

    pub fn of_json(j: &Json) -> JResult<SharingLevel> {
        match j {
            Json::String(s) if s == "no_sharing" => Ok(SharingLevel::NoSharing),
            Json::String(s) if s == "compatible_patterns" => Ok(SharingLevel::CompatiblePatterns),
            Json::String(s) if s == "max_sharing" => Ok(SharingLevel::MaxSharing),
            x => Err(type_error("Incorrect sharing_level", x)),
        }
    }
}

/// `Operator.DepSet.t`
pub type DepSet = Set<RevDep>;

/// `Operator.rev_dep_to_yojson`
pub fn rev_dep_to_yojson(d: &RevDep) -> Json {
    let (k, i) = match d {
        RevDep::Rule(i) => ("RULE", i),
        RevDep::Alg(i) => ("ALG", i),
        RevDep::Modif(i) => ("MODIF", i),
    };
    Json::List(vec![Json::str(k), Json::Int(*i)])
}

/// `Operator.rev_dep_of_yojson`
pub fn rev_dep_of_yojson(j: &Json) -> JResult<RevDep> {
    if let Json::List(l) = j {
        if let [Json::String(k), Json::Int(i)] = l.as_slice() {
            match k.as_str() {
                "RULE" => return Ok(RevDep::Rule(*i)),
                "ALG" => return Ok(RevDep::Alg(*i)),
                "MODIF" => return Ok(RevDep::Modif(*i)),
                _ => {}
            }
        }
    }
    Err(type_error("Uncorrect rev_dep", j))
}

/// `Operator.depset_to_yojson` (descending: built by a prepending fold).
pub fn depset_to_yojson(s: &DepSet) -> Json {
    let mut v: Vec<Json> = s.elements().iter().map(rev_dep_to_yojson).collect();
    v.reverse();
    Json::List(v)
}

/// `Operator.depset_of_yojson`
pub fn depset_of_yojson(j: &Json) -> JResult<DepSet> {
    match j {
        Json::Null => Ok(Set::empty()),
        Json::List(l) => l.iter().try_fold(Set::empty(), |acc, x| Ok(acc.add(rev_dep_of_yojson(x)?))),
        x => Err(type_error("Invalid depset", x)),
    }
}

/// `Operator.print_rev_dep`
pub fn print_rev_dep(f: &mut Formatter, d: &RevDep) {
    f.print_string(match d {
        RevDep::Rule(i) => format!("rate_of_rule [{i}]"),
        RevDep::Alg(i) => format!("algebraic variable [{i}]"),
        RevDep::Modif(i) => format!("intervention [{i}]"),
    });
}

// ---------------------------------------------------------------------------
// CC
// ---------------------------------------------------------------------------

/// `Pattern.link`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Link {
    UnSpec,
    Free,
    /// node id, site id
    Link(usize, usize),
}

/// The sites of one node: `(link, internal state)`, `-1` = unspecified.
pub type NodeSites = Rc<Vec<(Link, i64)>>;

/// `Pattern.id`
pub type Id = usize;

/// `Pattern.cc`
#[derive(Debug, Clone)]
pub struct Cc {
    pub nodes_by_type: Vec<Vec<usize>>,
    pub nodes: Map<usize, NodeSites>,
    pub recogn_nav: AbstractNav,
}

fn no_sites() -> NodeSites {
    Rc::new(Vec::new())
}

fn find_node(nodes: &Map<usize, NodeSites>, id: usize) -> NodeSites {
    nodes.find_option(&id).cloned().unwrap_or_else(no_sites)
}

fn at<T: Copy>(v: &[T], i: usize) -> KResult<T> {
    v.get(i).copied().ok_or_else(KappaError::index_out_of_bounds)
}

/// The total `Map.fold` collected into bindings (ascending keys).
fn bindings<K: Ord + Clone, V: Clone>(m: &Map<K, V>) -> Vec<(K, V)> {
    m.bindings()
}

/// `size_of_cc` / `length`
pub fn size_of_cc(cc: &Cc) -> usize {
    cc.nodes.size() as usize
}

pub fn length(cc: &Cc) -> usize {
    size_of_cc(cc)
}

/// `compare_canonicals`
pub fn compare_canonicals(a: Id, b: Id) -> std::cmp::Ordering {
    a.cmp(&b)
}

pub fn is_equal_canonicals(a: Id, b: Id) -> bool {
    a == b
}

fn cantor_pairing(x: i64, y: i64) -> i64 {
    let s = int63::add(x, y);
    // (succ s * s / 2) + y ; `/` truncates like OCaml
    let p = int63::mul(int63::add(s, 1), s);
    int63::add(p / 2, y)
}

const HASH_PRIME: i64 = 29;

fn coarse_hash(cc: &Cc) -> i64 {
    let plus_internal = |acc: i64, s: i64, i: i64| {
        if i < 0 {
            acc
        } else {
            int63::add(cantor_pairing(s + 1, i + 1), acc)
        }
    };
    let mut acc = 0i64;
    for (n, e) in bindings(&cc.nodes) {
        for (s, &(l, i)) in e.iter().enumerate() {
            let s64 = s as i64;
            acc = match l {
                Link::UnSpec => plus_internal(acc, s64, i),
                Link::Free => plus_internal(int63::add(int63::add(3, s64 * 3), acc), s64, i),
                Link::Link(n2, s2) => {
                    let acc2 = plus_internal(acc, s64, i);
                    let extra = cantor_pairing(1 + s.min(s2) as i64, 1 + s.max(s2) as i64);
                    if (n == n2 && s < s2) || n < n2 {
                        int63::add(int63::mul(extra, 7), acc2)
                    } else {
                        acc2
                    }
                }
            };
        }
    }
    cc.nodes_by_type
        .iter()
        .rev()
        .fold(acc, |acc, l| int63::add(l.len() as i64, int63::mul(HASH_PRIME, acc)))
}

/// `id_to_yojson`
pub fn id_to_yojson(id: Id) -> Json {
    Json::Int(id as i64)
}

/// `id_of_yojson`
pub fn id_of_yojson(j: &Json) -> JResult<Id> {
    match j {
        Json::Int(i) if *i >= 0 => Ok(*i as usize),
        x => Err(type_error("Not a pattern id", x)),
    }
}

/// `empty_cc sigs`
pub fn empty_cc(sigs: &Signatures) -> Cc {
    Cc { nodes_by_type: vec![Vec::new(); sigs.size()], recogn_nav: Vec::new(), nodes: Map::empty() }
}

fn raw_find_ty(tys: &[Vec<usize>], id: usize) -> KResult<usize> {
    for i in (0..tys.len()).rev() {
        if tys[i].contains(&id) {
            return Ok(i);
        }
    }
    Err(af(105))
}

/// `find_ty cc id` (abstraction leak)
pub fn find_ty(cc: &Cc, id: usize) -> KResult<usize> {
    raw_find_ty(&cc.nodes_by_type, id)
}

fn add_origin(deps: &DepSet, origin: Option<RevDep>) -> DepSet {
    match origin {
        None => deps.clone(),
        Some(x) => deps.add(x),
    }
}

/// `reconstruction_navigation`
pub fn reconstruction_navigation(cc: &Cc) -> &AbstractNav {
    &cc.recogn_nav
}

fn already_specified(sigs: &Signatures, (_, ty): (usize, usize), i: usize) -> KappaError {
    match (sigs.site_of_id(ty, i), sigs.agent_of_num(ty)) {
        (Ok(s), Ok(a)) => KappaError::malformed(format!("Site {s} of agent {a} already specified"), &Loc::dummy()),
        (Err(e), _) | (_, Err(e)) => e,
    }
}

fn dangling_node(sigs: &Signatures, tys: &[Vec<usize>], x: usize) -> KappaError {
    let ty = match raw_find_ty(tys, x) {
        Ok(t) => t,
        Err(e) => return e,
    };
    match sigs.agent_of_num(ty) {
        Ok(a) => KappaError::malformed(
            format!("Cannot proceed because last declared agent {a}/*{x}*/ is not linked to its connected component."),
            &Loc::dummy(),
        ),
        Err(e) => e,
    }
}

fn identity_injection(cc: &Cc) -> Renaming {
    let mut l: Vec<usize> = Vec::new();
    for y in &cc.nodes_by_type {
        // List.rev_append y x
        let mut n: Vec<usize> = y.iter().rev().copied().collect();
        n.extend(l);
        l = n;
    }
    Renaming::identity(&l)
}

fn raw_find_root(nbt: &[Vec<usize>]) -> Option<(usize, usize)> {
    nbt.iter().enumerate().find_map(|(ty, l)| l.first().map(|h| (*h, ty)))
}

/// `find_root`: the first node of the smallest type.
pub fn find_root(cc: &Cc) -> Option<(usize, usize)> {
    raw_find_root(&cc.nodes_by_type)
}

fn weight(cc: &Cc) -> i64 {
    let (mut links, mut double) = (0i64, 0i64);
    for (_, e) in bindings(&cc.nodes) {
        for &(i, s) in e.iter().rev() {
            if i != Link::UnSpec {
                links += 1 + i64::from(s != -1);
                if i != Link::Free {
                    double += 1;
                }
            } else if s != -1 {
                links += 1;
            }
        }
    }
    links - double / 2
}

/// The conflict reported by `are_compatible`: `(cc1, o, cc2, p, site, internal)`
/// without the two CCs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conflict {
    pub o: usize,
    pub p: usize,
    pub site: usize,
    pub internal: bool,
}

type Possibilities = Set<(usize, usize)>;

/// `are_compatible ~debug_mode ?possibilities ~strict root1 cc1 root2 cc2`
#[allow(clippy::too_many_arguments)]
pub fn are_compatible(
    debug_mode: bool,
    mut possibilities: Option<&mut Possibilities>,
    strict: bool,
    root1: usize,
    cc1: &Cc,
    root2: usize,
    cc2: &Cc,
) -> KResult<(Option<Renaming>, Option<Conflict>)> {
    let Some(r) = Renaming::empty().add(debug_mode, root1, root2)? else { return Err(af(244)) };
    let unspec_all = |n: &NodeSites| n.iter().all(|&(l, i)| i == -1 && l == Link::UnSpec);
    let a_single_agent = unspec_all(&find_node(&cc1.nodes, root1)) || unspec_all(&find_node(&cc2.nodes, root2));
    // todos: a stack whose top is the end of the Vec
    let mut todos: Vec<(usize, usize)> = vec![(root1, root2)];
    let mut at_least_one_edge = a_single_agent;
    let mut rename = r;
    loop {
        let Some((o, p)) = todos.pop() else {
            return Ok(if at_least_one_edge { (Some(rename), None) } else { (None, None) });
        };
        if let Some(s) = possibilities.as_deref_mut() {
            *s = s.remove(&(o, p));
        }
        let n1 = find_node(&cc1.nodes, o);
        let n2 = find_node(&cc2.nodes, p);
        if n1.len() != n2.len() {
            return Err(KappaError::InvalidArgument("array_fold_left2i".into()));
        }
        let conflict = |i, internal| Conflict { o, p, site: i, internal };
        // c = (Some (one_edge, todo, ren), conflict) / (None, conflict)
        let mut state: Option<(bool, Renaming)> = Some((at_least_one_edge, rename.clone()));
        let mut conf: Option<Conflict> = None;
        for (i, (&(lx, ix), &(ly, iy))) in n1.iter().zip(n2.iter()).enumerate() {
            let Some((one_edge, ren)) = state.take() else { break };
            if (!strict && (ix == -1 || iy == -1)) || ix == iy {
                match (lx, ly) {
                    (Link::Link(..), Link::Free) | (Link::Free, Link::Link(..)) => {
                        conf = Some(conflict(i, false));
                    }
                    (Link::UnSpec, Link::Free)
                    | (Link::Free, Link::UnSpec)
                    | (Link::Link(..), Link::UnSpec)
                    | (Link::UnSpec, Link::Link(..)) => {
                        if strict {
                            conf = Some(conflict(i, false));
                        } else {
                            state = Some((one_edge || (ix != -1 && ix == iy), ren));
                            conf = None;
                        }
                    }
                    (Link::UnSpec, Link::UnSpec) => {
                        state = Some((one_edge || (ix != -1 && ix == iy), ren));
                        conf = None;
                    }
                    (Link::Free, Link::Free) => {
                        state = Some((true, ren));
                        conf = None;
                    }
                    (Link::Link(nn1, s1), Link::Link(nn2, s2)) => {
                        if s1 == s2 {
                            if ren.mem(nn1)? {
                                if ren.apply(debug_mode, nn1)? == nn2 {
                                    state = Some((true, ren));
                                    conf = None;
                                } else {
                                    conf = Some(conflict(i, false));
                                }
                            } else {
                                match ren.add(debug_mode, nn1, nn2)? {
                                    None => conf = Some(conflict(i, false)),
                                    Some(r2) => {
                                        if find_ty(cc1, nn1)? == find_ty(cc2, nn2)? {
                                            todos.push((nn1, nn2));
                                            state = Some((true, r2));
                                            conf = None;
                                        } else {
                                            conf = Some(conflict(i, false));
                                        }
                                    }
                                }
                            }
                        } else {
                            conf = Some(conflict(i, false));
                        }
                    }
                }
            } else {
                conf = Some(conflict(i, true));
            }
        }
        match state {
            None => return Ok((None, conf)),
            Some((e, r)) => {
                at_least_one_edge = e;
                rename = r;
            }
        }
    }
}

/// `Tools.array_min_equal_not_null` on `(List.length l, l)` arrays.
fn array_min_equal_not_null<'a>(a: &'a [Vec<usize>], b: &'a [Vec<usize>]) -> Option<(&'a [usize], &'a [usize])> {
    if a.len() != b.len() {
        return None;
    }
    let mut j = 0;
    loop {
        if j == a.len() {
            return Some((&[], &[]));
        }
        let (nb1, nb2) = (a[j].len(), b[j].len());
        if nb1 != nb2 {
            return None;
        } else if nb1 == 0 {
            j += 1;
        } else {
            let mut va = nb1;
            let mut out = (a[j].as_slice(), b[j].as_slice());
            for i in j + 1..a.len() {
                let (n1, n2) = (a[i].len(), b[i].len());
                if n1 != n2 {
                    return None;
                } else if n1 > 0 && n1 < va {
                    va = n1;
                    out = (a[i].as_slice(), b[i].as_slice());
                }
            }
            return Some(out);
        }
    }
}

/// `equal ~debug_mode a b`: an injection from `a` to `b`.
fn equal(debug_mode: bool, a: &Cc, b: &Cc) -> KResult<Option<Renaming>> {
    match array_min_equal_not_null(&a.nodes_by_type, &b.nodes_by_type) {
        None => Ok(None),
        Some(([], ags)) => Ok(if ags.is_empty() { Some(Renaming::empty()) } else { None }),
        Some((l1, ags)) => {
            let h1 = l1[0];
            for &ag in ags {
                if let (Some(r), _) = are_compatible(debug_mode, None, true, h1, a, ag, b)? {
                    return Ok(Some(r));
                }
            }
            Ok(None)
        }
    }
}

/// `automorphisms ~debug_mode a`
pub fn automorphisms(debug_mode: bool, a: &Cc) -> KResult<Vec<Renaming>> {
    // Tools.min_pos_int_not_zero
    let mut best: (usize, &[usize]) = (0, &[]);
    for x in &a.nodes_by_type {
        let b = (x.len(), x.as_slice());
        best = if best.0 == 0 {
            b
        } else if b.0 == 0 || best.0 <= b.0 {
            best
        } else {
            b
        };
    }
    match best.1 {
        [] => Ok(vec![Renaming::empty()]),
        l => {
            let h = l[0];
            let mut acc = Vec::new();
            for &ag in l {
                if let (Some(r), _) = are_compatible(debug_mode, None, true, h, a, ag, a)? {
                    acc.insert(0, r);
                }
            }
            Ok(acc)
        }
    }
}

fn potential_pairing(sigs: &Signatures, a: &[Vec<usize>], b: &[Vec<usize>]) -> KResult<Possibilities> {
    if a.len() != b.len() {
        return Err(KappaError::InvalidArgument("array_fold_left2i".into()));
    }
    let mut acc = Set::empty();
    for (x, (la, lb)) in a.iter().zip(b.iter()).enumerate() {
        if !sigs.is_counter_agent(x) {
            for &bb in lb {
                for &aa in la {
                    acc = acc.add((aa, bb));
                }
            }
        }
    }
    Ok(acc)
}

/// `matchings ~debug_mode sigs a b`
pub fn matchings(debug_mode: bool, sigs: &Signatures, a: &Cc, b: &Cc) -> KResult<Vec<Renaming>> {
    let mut possibilities = potential_pairing(sigs, &a.nodes_by_type, &b.nodes_by_type)?;
    let mut acc = Vec::new();
    while let Some(&(x, y)) = possibilities.choose() {
        if let (Some(r), _) = are_compatible(debug_mode, Some(&mut possibilities), false, x, a, y, b)? {
            acc.insert(0, r);
        }
    }
    Ok(acc)
}

fn raw_to_navigation(full: bool, nbt: &[Vec<usize>], nodes: &Map<usize, NodeSites>) -> KResult<AbstractNav> {
    let Some((x, _)) = raw_find_root(nbt) else { return Ok(Vec::new()) };
    let mut first = true;
    let mut out: Vec<Step<Abstract>> = Vec::new(); // in reverse (OCaml prepends)
    let mut don: Vec<usize> = Vec::new();
    let mut todo: Vec<usize> = vec![x]; // list order, head first
    while !todo.is_empty() {
        let h = todo.remove(0);
        let mut re = todo;
        let port = |first: bool| -> KResult<Abstract> {
            Ok(if first { Abstract::Fresh((h, raw_find_ty(nbt, h)?)) } else { Abstract::Existing(h) })
        };
        for (i, &(l, s)) in find_node(nodes, h).iter().enumerate() {
            if (full || first) && s >= 0 {
                out.push(((port(first)?, i), Arrow::ToInternal(s as usize)));
                first = false;
            }
            match l {
                Link::UnSpec => {}
                Link::Free => {
                    if full || first {
                        out.push(((port(first)?, i), Arrow::ToNothing));
                        first = false;
                    }
                }
                Link::Link(n, ll) => {
                    if don.contains(&n) || (n == h && i > ll) {
                    } else if n == h || re.contains(&n) {
                        if full || first {
                            out.push(((port(first)?, i), Arrow::ToNode((Abstract::Existing(n), ll))));
                            first = false;
                        }
                    } else {
                        let p = port(first)?;
                        out.push(((p, i), Arrow::ToNode((Abstract::Fresh((n, raw_find_ty(nbt, n)?)), ll))));
                        first = false;
                        re.insert(0, n);
                    }
                }
            }
        }
        don.insert(0, h);
        todo = re;
    }
    Ok(out)
}

fn minimize_renaming(debug_mode: bool, dst_nbt: &[Vec<usize>], ref_nbt: &[Vec<usize>]) -> KResult<Renaming> {
    let mut r = Renaming::empty();
    for (ty, ids) in dst_nbt.iter().enumerate() {
        let refl = ref_nbt.get(ty).ok_or_else(KappaError::index_out_of_bounds)?;
        let mut l: Vec<usize> = ids.clone();
        let mut q2: &[usize] = refl;
        while !l.is_empty() {
            let Some((&y, rest)) = q2.split_first() else { return Err(af(402)) };
            if l[0] == y {
                let Some(r2) = r.add(debug_mode, y, y)? else { return Err(af(407)) };
                r = r2;
                l.remove(0);
            } else {
                let lst = l.pop().ok_or_else(|| af(409))?;
                let Some(r2) = r.add(debug_mode, lst, y)? else { return Err(af(412)) };
                r = r2;
            }
            q2 = rest;
        }
    }
    Ok(r)
}

fn minimize(
    debug_mode: bool,
    cand_nbt: &[Vec<usize>],
    cand_nodes: &Map<usize, NodeSites>,
    ref_nbt: &[Vec<usize>],
) -> KResult<Cc> {
    let re = minimize_renaming(debug_mode, cand_nbt, ref_nbt)?;
    let re_img = re.image();
    let nodes_by_type: Vec<Vec<usize>> =
        ref_nbt.iter().map(|l| l.iter().copied().filter(|a| re_img.mem(a)).collect()).collect();
    let mut nodes = Map::empty();
    for (id, sites) in bindings(cand_nodes) {
        let mut s2 = Vec::with_capacity(sites.len());
        for &x in sites.iter() {
            s2.push(match x {
                (Link::Link(n, s), i) => (Link::Link(re.apply(debug_mode, n)?, s), i),
                x => x,
            });
        }
        nodes = nodes.add(re.apply(debug_mode, id)?, Rc::new(s2));
    }
    let recogn_nav = raw_to_navigation(false, &nodes_by_type, &nodes)?;
    Ok(Cc { nodes_by_type, nodes, recogn_nav })
}

/// `infs ~debug_mode sigs cc1 cc2`: CCs included in `cc1`.
pub fn infs(debug_mode: bool, sigs: &Signatures, cc1: &Cc, cc2: &Cc) -> KResult<Vec<Cc>> {
    let mut possibilities = potential_pairing(sigs, &cc1.nodes_by_type, &cc2.nodes_by_type)?;
    let mut acc: Vec<Cc> = Vec::new();
    while let Some(&(root1, root2)) = possibilities.choose() {
        let Some(mut ren) = Renaming::empty().add(debug_mode, root1, root2)? else { return Err(af(540)) };
        let mut nodes: Map<usize, NodeSites> = Map::empty();
        let mut todos: Vec<(usize, usize)> = vec![(root1, root2)]; // stack, top = end
        while let Some((o, p)) = todos.pop() {
            possibilities = possibilities.remove(&(o, p));
            let lnk1 = find_node(&cc1.nodes, o);
            let mut outl = Vec::new();
            for (k, &(ly, iy)) in find_node(&cc2.nodes, p).iter().enumerate() {
                let (lx, ix) = at(&lnk1, k)?;
                let st = if ix == iy { iy } else { -1 };
                let l = match (lx, ly) {
                    (Link::Free, Link::Free) => Link::Free,
                    (x @ Link::Link(n1, s1), Link::Link(n2, s2)) => {
                        if s1 == s2 {
                            if ren.mem(n1)? {
                                if ren.apply(debug_mode, n1)? == n2 {
                                    x
                                } else {
                                    Link::UnSpec
                                }
                            } else {
                                match ren.add(debug_mode, n1, n2)? {
                                    None => Link::UnSpec,
                                    Some(r2) => {
                                        if find_ty(cc1, n1)? == find_ty(cc2, n2)? {
                                            todos.push((n1, n2));
                                            ren = r2;
                                            x
                                        } else {
                                            Link::UnSpec
                                        }
                                    }
                                }
                            }
                        } else {
                            Link::UnSpec
                        }
                    }
                    _ => Link::UnSpec,
                };
                outl.push((l, st));
            }
            if !outl.iter().all(|&(l, i)| l == Link::UnSpec && i < 0) {
                nodes = nodes.add(o, Rc::new(outl));
            }
        }
        if !nodes.is_empty() {
            let nbt: Vec<Vec<usize>> =
                cc1.nodes_by_type.iter().map(|l| l.iter().copied().filter(|a| nodes.mem(a)).collect()).collect();
            acc.insert(0, minimize(debug_mode, &nbt, &nodes, &cc1.nodes_by_type)?);
        }
    }
    Ok(acc)
}

fn intersection(renaming: &Renaming, cc1: &Cc, cc2: &Cc) -> KResult<Cc> {
    let mut nodes = Map::empty();
    let mut image: Vec<usize> = Vec::new();
    for (i, j) in renaming.to_list()? {
        let Some(nodes1) = cc1.nodes.find_option(&i) else { continue };
        let Some(nodes2) = cc2.nodes.find_option(&j) else { continue };
        let mut out = Vec::with_capacity(nodes2.len());
        for (k, &(l2, i2)) in nodes2.iter().enumerate() {
            let (l1, i1) = at(nodes1, k)?;
            out.push((if l1 == Link::UnSpec { Link::UnSpec } else { l2 }, if i1 == -1 { -1 } else { i2 }));
        }
        nodes = nodes.add(j, Rc::new(out));
        image.insert(0, j);
    }
    let nodes_by_type: Vec<Vec<usize>> =
        cc2.nodes_by_type.iter().map(|l| l.iter().copied().filter(|a| image.contains(a)).collect()).collect();
    let recogn_nav = raw_to_navigation(false, &nodes_by_type, &nodes)?;
    Ok(Cc { nodes_by_type, nodes, recogn_nav })
}

// ---------------------------------------------------------------------------
// Counters
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extremity {
    Open,
    Closed,
}

const PENDING_BONDS: &str = "pending bonds encountered when computing the length of a chain (counters)";

fn counter_value_raw(nodes: &Map<usize, NodeSites>, (mut nid, mut sid): (usize, usize)) -> KResult<(i64, Extremity)> {
    let mut count = 0i64;
    loop {
        let Some(ag) = nodes.find_option(&nid) else { return Err(KappaError::Failure(PENDING_BONDS.into())) };
        let (el, _) = at(ag, sid + 1)?;
        match el {
            Link::UnSpec => return Ok((count, Extremity::Open)),
            Link::Free => return Ok((count, Extremity::Closed)),
            Link::Link(dn, di) => {
                nid = dn;
                sid = di;
                count += 1;
            }
        }
    }
}

fn counter_value(min_value: i64, nodes: &Map<usize, NodeSites>, p: (usize, usize)) -> KResult<(i64, Extremity)> {
    let (a, b) = counter_value_raw(nodes, p)?;
    Ok((min_value + a, b))
}

fn counter_min(sigs: &Signatures, ci: &CountersInfo, ag_t: usize, p: usize, line: u32) -> KResult<i64> {
    let cs = get_counter_sig(None, sigs, ci, ag_t, p)?;
    match &cs.counter_sig_min {
        Some((Some(m), _)) => Ok(*m),
        _ => Err(af(line)),
    }
}

/// `counter_value_cc sigs counter_sig cc (nid, sid)`
pub fn counter_value_cc(
    counter_sig: &kappa_sitegraph::counters_info::CounterSig,
    cc: &Cc,
    p: (usize, usize),
) -> KResult<i64> {
    let min_value = match &counter_sig.counter_sig_min {
        Some((Some(m), _)) => *m,
        _ => return Err(af(622)),
    };
    let (count, ext) = counter_value(min_value, &cc.nodes, p)?;
    if ext == Extremity::Open {
        return Err(KappaError::Failure(PENDING_BONDS.into()));
    }
    Ok(count)
}

// ---------------------------------------------------------------------------
// Printers
// ---------------------------------------------------------------------------

fn agent_print(f: &mut Formatter, sigs: Option<&Signatures>, with_id: bool, (i, ty): (usize, usize)) -> KResult<()> {
    match sigs {
        Some(s) => {
            f.print_string(s.agent_of_num(ty)?);
            if with_id {
                f.print_string(format!("/*{i}*/"));
            }
        }
        None => f.print_string(format!("n{i}")),
    }
    Ok(())
}

fn agent_print_site(f: &mut Formatter, sigs: Option<&Signatures>, (i, ty): (usize, usize), id: usize) -> KResult<()> {
    match sigs {
        Some(s) => f.print_string(s.site_of_id(ty, id)?),
        None => f.print_string(format!("n{i}s{id}")),
    }
    Ok(())
}

fn agent_print_internal(
    f: &mut Formatter,
    sigs: Option<&Signatures>,
    (i, ty): (usize, usize),
    site: usize,
    id: usize,
) -> KResult<()> {
    match sigs {
        Some(s) => {
            let sn = s.site_of_id(ty, site)?.to_string();
            let v = s.internal_state_of_id(ty, site, id)?;
            f.print_string(format!("{sn}{{{v}}}"));
        }
        None => f.print_string(format!("n{i}s{site}~{id}")),
    }
    Ok(())
}

/// Options of `print_cc`.
#[derive(Debug, Clone, Copy, Default)]
pub struct PrintCcOpts<'a> {
    pub no_counters: bool,
    pub dotnet: bool,
    pub full_species: bool,
    pub sigs: Option<&'a Signatures>,
    pub counters_info: Option<&'a CountersInfo>,
    pub cc_id: Option<Id>,
    pub with_id: bool,
}

/// `print_cc ~noCounters ?dotnet ?full_species ?sigs ?counters_info ?cc_id ~with_id f cc`
pub fn print_cc(f: &mut Formatter, o: &PrintCcOpts<'_>, cc: &Cc) -> KResult<()> {
    if let Some(id) = o.cc_id {
        f.print_string(format!("/*cc{id}*/"));
        f.print_space();
    }
    let dotcomma = |f: &mut Formatter| {
        if o.dotnet {
            f.print_string(",");
        } else {
            f.print_space();
        }
    };
    let mut not_empty = false;
    let mut free = 1i64;
    let mut link_ids: BTreeMap<(usize, usize), i64> = BTreeMap::new();
    for (x, el) in bindings(&cc.nodes) {
        let ag = (x, find_ty(cc, x)?);
        let show = match o.sigs {
            None => true,
            Some(s) => !s.is_counter_agent(ag.1) || o.no_counters,
        };
        if !show {
            continue;
        }
        if not_empty {
            if o.dotnet {
                f.print_string(".");
            } else {
                f.print_string(",");
                f.print_space();
            }
        }
        f.open_box_gen(0, BoxType::HBox);
        agent_print(f, o.sigs, o.with_id, ag)?;
        f.print_string("(");
        // print_intf
        let mut ne = false;
        for (p, &(l, st)) in el.iter().enumerate() {
            if st >= 0 {
                if ne {
                    dotcomma(f);
                }
                agent_print_internal(f, o.sigs, ag, p, st as usize)?;
            } else if l != Link::UnSpec {
                if ne {
                    dotcomma(f);
                }
                agent_print_site(f, o.sigs, ag, p)?;
            }
            match l {
                Link::UnSpec => {
                    if st >= 0 {
                        if o.full_species {
                            f.print_string("[.]");
                        }
                        ne = true;
                    }
                }
                Link::Free => {
                    f.print_string("[.]");
                    ne = true;
                }
                Link::Link(dst_a, dst_p) => {
                    let dst_ty = find_ty(cc, dst_a)?;
                    let is_counter = match o.sigs {
                        None => false,
                        Some(s) => s.is_counter_agent(dst_ty) && !o.no_counters,
                    };
                    if is_counter {
                        let (Some(sigs), Some(ci)) = (o.sigs, o.counters_info) else { return Err(af(688)) };
                        let min_value = counter_min(sigs, ci, ag.1, p, 695)?;
                        let (counter, kind) = counter_value(min_value, &cc.nodes, (dst_a, dst_p))?;
                        f.print_string(format!(
                            "{{{}{counter}}}",
                            match kind {
                                Extremity::Closed => "=",
                                Extremity::Open => ">=",
                            }
                        ));
                    } else {
                        let i = match link_ids.get(&(dst_a, dst_p)) {
                            Some(x) => *x,
                            None => {
                                link_ids.insert((ag.0, p), free);
                                free += 1;
                                free - 1
                            }
                        };
                        f.print_string(format!("[{i}]"));
                    }
                    ne = true;
                }
            }
        }
        f.print_string(")");
        f.close_box();
        not_empty = true;
    }
    Ok(())
}

/// `print_cc_as_id sigs counters_info f cc`
pub fn print_cc_as_id(f: &mut Formatter, sigs: &Signatures, ci: &CountersInfo, cc: &Cc) -> KResult<()> {
    let mut not_empty = false;
    let mut free = 1i64;
    let mut link_ids: BTreeMap<(usize, usize), i64> = BTreeMap::new();
    for (x, el) in bindings(&cc.nodes) {
        let ag = (x, find_ty(cc, x)?);
        if sigs.is_counter_agent(ag.1) {
            continue;
        }
        if not_empty {
            f.print_string("__");
        }
        f.open_box_gen(0, BoxType::HBox);
        agent_print(f, Some(sigs), false, ag)?;
        f.print_string("__");
        let mut ne = false;
        for (p, &(l, st)) in el.iter().enumerate() {
            if l != Link::UnSpec || st >= 0 {
                if ne {
                    f.print_string("_");
                }
                agent_print_site(f, Some(sigs), ag, p)?;
            }
            if st >= 0 {
                f.print_string("~");
                f.print_string(sigs.internal_state_of_id(ag.1, p, st as usize)?);
            }
            match l {
                Link::UnSpec => ne = ne || st >= 0,
                Link::Free => ne = true,
                Link::Link(dst_a, dst_p) => {
                    let dst_ty = find_ty(cc, dst_a)?;
                    if sigs.is_counter_agent(dst_ty) {
                        let min_value = counter_min(sigs, ci, ag.1, p, 792)?;
                        let (counter, ext) = counter_value(min_value, &cc.nodes, (dst_a, dst_p))?;
                        if ext == Extremity::Open {
                            return Err(KappaError::Failure("bonds should not be opened".into()));
                        }
                        f.print_string(format!("~+{counter}"));
                    } else {
                        let i = match link_ids.get(&(dst_a, dst_p)) {
                            Some(x) => *x,
                            None => {
                                link_ids.insert((ag.0, p), free);
                                free += 1;
                                free - 1
                            }
                        };
                        f.print_string(format!("~{i}"));
                    }
                    ne = true;
                }
            }
        }
        f.close_box();
        not_empty = true;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// CC JSON
// ---------------------------------------------------------------------------

/// `to_yojson cc` (an id of `nodes_by_type` past the last node raises
/// `Invalid_argument`, as in OCaml). UB-17 (fixed): the reader rebuilds
/// each type's node list in decreasing id order, from which it computes
/// `recogn_nav`; when one of the CC's lists is in another order (built CCs
/// get their allocation order), a third field `"nodes_by_type"` (one list
/// of ids per agent type, in order) is written so that [`cc_of_yojson`]
/// restores the CC exactly. Without it the JSON is unchanged.
pub fn cc_to_yojson(cc: &Cc) -> KResult<Json> {
    let j = cc_to_yojson_base(cc)?;
    let descending = |l: &Vec<usize>| l.windows(2).all(|w| w[0] >= w[1]);
    match j {
        Json::Assoc(mut l) if l.len() == 2 && !cc.nodes_by_type.iter().all(descending) => {
            let nbt = cc
                .nodes_by_type
                .iter()
                .map(|t| Json::List(t.iter().map(|&i| Json::Int(i as i64)).collect()))
                .collect();
            l.push(("nodes_by_type".to_string(), Json::List(nbt)));
            Ok(Json::Assoc(l))
        }
        j => Ok(j),
    }
}

fn cc_to_yojson_base(cc: &Cc) -> KResult<Json> {
    let Some(&m) = cc.nodes.max_key() else { return Ok(Json::Null) };
    let s = m + 1;
    let mut sorts: Vec<Option<usize>> = vec![None; s];
    for (ty, l) in cc.nodes_by_type.iter().enumerate() {
        for &id in l {
            *sorts.get_mut(id).ok_or_else(KappaError::index_out_of_bounds)? = Some(ty);
        }
    }
    let sorts = Json::List(sorts.iter().map(|x| x.map_or(Json::Null, |i| Json::Int(i as i64))).collect());
    let nodes = Json::List(
        (0..s)
            .map(|i| match cc.nodes.find_option(&i) {
                None => Json::Null,
                Some(a) => Json::List(
                    a.iter()
                        .map(|&(l, st)| {
                            Json::List(vec![
                                match l {
                                    Link::Free => Json::Bool(true),
                                    Link::Link(n, s) => {
                                        Json::assoc(vec![("node", Json::Int(n as i64)), ("site", Json::Int(s as i64))])
                                    }
                                    Link::UnSpec => Json::Bool(false),
                                },
                                if st < 0 { Json::Null } else { Json::Int(st) },
                            ])
                        })
                        .collect(),
                ),
            })
            .collect(),
    );
    Ok(Json::assoc(vec![("sorts", sorts), ("nodes", nodes)]))
}

fn nonneg(j: &Json) -> Option<usize> {
    match j {
        Json::Int(i) if *i >= 0 => Some(*i as usize),
        _ => None,
    }
}

fn link_of_yojson(j: &Json) -> Option<Link> {
    match j {
        Json::Bool(true) => Some(Link::Free),
        Json::Bool(false) => Some(Link::UnSpec),
        Json::Assoc(l) if l.len() == 2 => {
            let (a, b) = (&l[0], &l[1]);
            let (n, s) = match (a.0.as_str(), b.0.as_str()) {
                ("node", "site") => (&a.1, &b.1),
                ("site", "node") => (&b.1, &a.1),
                _ => return None,
            };
            Some(Link::Link(link_index(n)?, link_index(s)?))
        }
        _ => None,
    }
}

/// The node or site of a link: OCaml takes any `Int`; a negative one is
/// kept as `usize::MAX`, which the consistency check rejects (UB-31)
fn link_index(j: &Json) -> Option<usize> {
    match j {
        Json::Int(i) => Some(usize::try_from(*i).unwrap_or(usize::MAX)),
        _ => None,
    }
}

/// UB-31: every node of `nodes` has a type (is in some `nodes_by_type`
/// list) and every link targets a node of `nodes` and one of its sites;
/// else `Type_error ("Invalid pattern", x)` (upstream: an untyped node hit
/// `assert (i >= 0)` in `raw_find_ty`, a bad link target other crashes)
fn check_cc_consistency(nodes_by_type: &[Vec<usize>], nodes: &Map<usize, NodeSites>, x: &Json) -> JResult<()> {
    let mut ok = true;
    nodes.iter(&mut |i, sites| {
        ok = ok && nodes_by_type.iter().any(|l| l.contains(i));
        for (l, _) in sites.iter() {
            if let Link::Link(n, s) = l {
                ok = ok && nodes.find_option(n).is_some_and(|t| *s < t.len());
            }
        }
    });
    if ok {
        Ok(())
    } else {
        Err(type_error("Invalid pattern", x))
    }
}

/// `of_yojson sig_decl j`; with the UB-17 field `"nodes_by_type"` (third,
/// after `"sorts"` and `"nodes"`, see [`cc_to_yojson`]) the CC is read from
/// the first two fields and its per-type lists are replaced by the field's,
/// which must hold the same ids per type (else `Invalid pattern`).
pub fn cc_of_yojson(sig_decl: &Signatures, j: &Json) -> JResult<Cc> {
    if let Json::Assoc(l) = j {
        if let [(k1, s), (k2, n), (k3, Json::List(t))] = l.as_slice() {
            if (k1.as_str(), k2.as_str(), k3.as_str()) == ("sorts", "nodes", "nodes_by_type") {
                let cc = cc_of_yojson_base(
                    sig_decl,
                    &Json::assoc(vec![("sorts", s.clone()), ("nodes", n.clone())]),
                )?;
                let bad = || type_error("Invalid pattern", j);
                let mut nbt = Vec::with_capacity(t.len());
                for x in t {
                    let Json::List(ids) = x else { return Err(bad()) };
                    nbt.push(ids.iter().map(|i| nonneg(i).ok_or_else(bad)).collect::<JResult<Vec<usize>>>()?);
                }
                let sorted = |v: &Vec<usize>| {
                    let mut v = v.clone();
                    v.sort_unstable();
                    v
                };
                if nbt.len() != cc.nodes_by_type.len()
                    || nbt.iter().zip(&cc.nodes_by_type).any(|(a, b)| sorted(a) != sorted(b))
                {
                    return Err(bad());
                }
                let recogn_nav = raw_to_navigation(false, &nbt, &cc.nodes).map_err(|e| e.to_string())?;
                return Ok(Cc { nodes_by_type: nbt, nodes: cc.nodes, recogn_nav });
            }
        }
    }
    cc_of_yojson_base(sig_decl, j)
}

fn cc_of_yojson_base(sig_decl: &Signatures, j: &Json) -> JResult<Cc> {
    match j {
        Json::Null => Ok(empty_cc(sig_decl)),
        Json::Assoc(l) if l.len() == 2 => {
            let (s, n) = match (l[0].0.as_str(), l[1].0.as_str()) {
                ("sorts", "nodes") => (&l[0].1, &l[1].1),
                ("nodes", "sorts") => (&l[1].1, &l[0].1),
                _ => return Err(type_error("Not a pattern", j)),
            };
            let (Json::List(s), Json::List(n)) = (s, n) else { return Err(type_error("Not a pattern", j)) };
            let mut nodes = Map::empty();
            for (i, x) in n.iter().enumerate() {
                match x {
                    Json::Null => {}
                    Json::List(sites) => {
                        let mut v = Vec::with_capacity(sites.len());
                        for site in sites {
                            let parsed = match site {
                                Json::List(p) if p.len() == 2 => {
                                    let l = link_of_yojson(&p[0]);
                                    let st = match &p[1] {
                                        Json::Null => Some(-1),
                                        Json::Int(st) => Some(*st),
                                        _ => None,
                                    };
                                    l.zip(st)
                                }
                                _ => None,
                            };
                            v.push(parsed.ok_or_else(|| type_error("Invalid node", site))?);
                        }
                        nodes = nodes.add(i, Rc::new(v));
                    }
                    x => return Err(type_error("Invalid node links", x)),
                }
            }
            let mut nodes_by_type = vec![Vec::new(); sig_decl.size()];
            for (i, x) in s.iter().enumerate() {
                match x {
                    Json::Null => {}
                    Json::Int(ty) => {
                        // UB-32: an out-of-range type is a `Wrong node type`
                        // (upstream: `Invalid_argument "index out of bounds"`)
                        let slot = usize::try_from(*ty)
                            .ok()
                            .and_then(|t| nodes_by_type.get_mut(t))
                            .ok_or_else(|| type_error("Wrong node type", x))?;
                        slot.insert(0, i);
                    }
                    x => return Err(type_error("Wrong node type", x)),
                }
            }
            check_cc_consistency(&nodes_by_type, &nodes, j)?;
            let recogn_nav = raw_to_navigation(false, &nodes_by_type, &nodes).map_err(|e| e.to_string())?;
            Ok(Cc { nodes_by_type, nodes, recogn_nav })
        }
        x => Err(type_error("Not a pattern", x)),
    }
}

// ---------------------------------------------------------------------------
// merge_compatible, build_navigation_between
// ---------------------------------------------------------------------------

/// The shared, mutable `int list array` of free node ids per agent type.
pub type IdByType = Rc<RefCell<Vec<Vec<usize>>>>;

fn merge_uniq(l1: &[usize], l2: &[usize]) -> Vec<usize> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(l1.len() + l2.len());
    loop {
        if i == l1.len() {
            out.extend_from_slice(&l2[j..]);
            return out;
        }
        if j == l2.len() {
            out.extend_from_slice(&l1[i..]);
            return out;
        }
        match l1[i].cmp(&l2[j]) {
            std::cmp::Ordering::Less => {
                out.push(l1[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(l2[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(l1[i]);
                i += 1;
                j += 1;
            }
        }
    }
}

struct MergeState<'a> {
    debug_mode: bool,
    available_ids: Vec<Vec<usize>>,
    used_ids: Vec<Vec<usize>>,
    available_in_cc1: Vec<Vec<usize>>,
    free_id_for_cc1: usize,
    cc1: &'a Cc,
    cc2: &'a Cc,
    inj1: Renaming,
    free_id: usize,
    inj2: Renaming,
    todos1: Vec<(usize, usize)>, // head first
    todos2: Vec<(usize, usize)>,
}

impl MergeState<'_> {
    fn alloc(&mut self, ty: usize) -> KResult<usize> {
        let avail = self.available_ids.get_mut(ty).ok_or_else(KappaError::index_out_of_bounds)?;
        let img = if avail.is_empty() {
            self.free_id += 1;
            self.free_id - 1
        } else {
            avail.remove(0)
        };
        self.used_ids.get_mut(ty).ok_or_else(KappaError::index_out_of_bounds)?.insert(0, img);
        Ok(img)
    }

    fn get_cc2(&mut self, j: usize) -> KResult<usize> {
        if self.inj2.mem(j)? {
            return self.inj2.apply(self.debug_mode, j);
        }
        let ty = find_ty(self.cc2, j)?;
        let img = self.alloc(ty)?;
        let a1 = self.available_in_cc1.get_mut(ty).ok_or_else(KappaError::index_out_of_bounds)?;
        let o = if a1.is_empty() {
            self.free_id_for_cc1 += 1;
            self.free_id_for_cc1 - 1
        } else {
            a1.remove(0)
        };
        self.inj1 = self.inj1.add(self.debug_mode, o, img)?.ok_or_else(|| af(1004))?;
        self.inj2 = self.inj2.add(self.debug_mode, j, img)?.ok_or_else(|| af(1008))?;
        self.todos2.insert(0, (j, img));
        Ok(img)
    }

    fn get_cc1(&mut self, i: usize) -> KResult<usize> {
        if self.inj1.mem(i)? {
            return self.inj1.apply(self.debug_mode, i);
        }
        let ty = find_ty(self.cc1, i)?;
        let img = self.alloc(ty)?;
        self.inj1 = self.inj1.add(self.debug_mode, i, img)?.ok_or_else(|| af(1029))?;
        self.todos1.insert(0, (i, img));
        Ok(img)
    }
}

/// `merge_compatible`: returns `inj1` (first component of OCaml's pack) and
/// the merged CC; rewrites `reserved_ids`.
fn merge_compatible(
    debug_mode: bool,
    reserved_ids: &IdByType,
    free_id: usize,
    inj1_to_2: &Renaming,
    cc1: &Cc,
    cc2: &Cc,
) -> KResult<(Renaming, Cc)> {
    let img = inj1_to_2.image();
    let reserved = reserved_ids.borrow().clone();
    let available_ids: Vec<Vec<usize>> =
        reserved.iter().map(|l| l.iter().copied().filter(|id| !img.mem(id)).collect()).collect();
    let mut used_ids = Vec::with_capacity(cc1.nodes_by_type.len());
    for l in &cc1.nodes_by_type {
        let mut v = Vec::new();
        for &id in l {
            if inj1_to_2.mem(id)? {
                v.push(inj1_to_2.apply(debug_mode, id)?);
            }
        }
        used_ids.push(v);
    }
    let mut available_in_cc1 = Vec::with_capacity(reserved.len());
    for (i, l) in reserved.iter().enumerate() {
        let c1 = cc1.nodes_by_type.get(i).ok_or_else(KappaError::index_out_of_bounds)?;
        available_in_cc1.push(l.iter().copied().filter(|x| !c1.contains(x)).collect::<Vec<_>>());
    }
    let mut st = MergeState {
        debug_mode,
        available_ids,
        used_ids,
        available_in_cc1,
        free_id_for_cc1: free_id,
        cc1,
        cc2,
        inj1: inj1_to_2.clone(),
        free_id,
        inj2: Renaming::identity(&img.elements()),
        todos1: inj1_to_2.to_list()?,
        todos2: Vec::new(),
    };
    let mut nodes: Map<usize, NodeSites> = Map::empty();
    loop {
        if !st.todos1.is_empty() {
            let (i, j) = st.todos1.remove(0);
            let nodesi = find_node(&cc1.nodes, i);
            let mut nodeso: Vec<(Link, i64)> = (*nodesi).clone();
            match cc2.nodes.find_option(&j).cloned() {
                None => {
                    for (k, &(l, s)) in nodesi.iter().enumerate() {
                        if let Link::Link(n, ss) = l {
                            let n2 = st.get_cc1(n)?;
                            nodeso[k] = (Link::Link(n2, ss), s);
                        }
                    }
                }
                Some(nodesj) => {
                    for (k, &(l, sti)) in nodesi.iter().enumerate() {
                        match l {
                            Link::Free => {
                                let (_, stj) = at(&nodesj, k)?;
                                if stj != -1 {
                                    nodeso[k] = (Link::Free, stj);
                                }
                            }
                            Link::Link(n, s) => {
                                let (_, stj) = at(&nodesj, k)?;
                                let sto = if stj != -1 { stj } else { sti };
                                let n2 = st.get_cc1(n)?;
                                nodeso[k] = (Link::Link(n2, s), sto);
                            }
                            Link::UnSpec => match at(&nodesj, k)? {
                                (Link::UnSpec, stj) => {
                                    if stj != -1 {
                                        nodeso[k] = (Link::UnSpec, stj);
                                    }
                                }
                                (Link::Free, stj) => {
                                    nodeso[k] = (Link::Free, if stj != -1 { stj } else { sti });
                                }
                                (Link::Link(n, s), stj) => {
                                    let sto = if stj != -1 { stj } else { sti };
                                    let n2 = st.get_cc2(n)?;
                                    nodeso[k] = (Link::Link(n2, s), sto);
                                }
                            },
                        }
                    }
                }
            }
            nodes = nodes.add(j, Rc::new(nodeso));
        } else if !st.todos2.is_empty() {
            let (i, j) = st.todos2.remove(0);
            let nodesi = find_node(&cc2.nodes, i);
            let mut nodeso: Vec<(Link, i64)> = (*nodesi).clone();
            // the fold starts with todos1 = []: get_cc2 never pushes to it
            for (k, &(l, s)) in nodesi.iter().enumerate() {
                if let Link::Link(n, ss) = l {
                    let n2 = st.get_cc2(n)?;
                    nodeso[k] = (Link::Link(n2, ss), s);
                }
            }
            nodes = nodes.add(j, Rc::new(nodeso));
        } else {
            break;
        }
    }
    let nodes_by_type: Vec<Vec<usize>> = st
        .used_ids
        .iter()
        .map(|l| {
            let mut l = l.clone();
            l.sort();
            l
        })
        .collect();
    {
        let mut r = reserved_ids.borrow_mut();
        for (i, x) in st.available_ids.iter().enumerate() {
            let merged = merge_uniq(nodes_by_type.get(i).ok_or_else(KappaError::index_out_of_bounds)?, x);
            if let Some(slot) = r.get_mut(i) {
                *slot = merged;
            }
        }
    }
    let recogn_nav = raw_to_navigation(false, &nodes_by_type, &nodes)?;
    Ok((st.inj1, Cc { nodes_by_type, nodes, recogn_nav }))
}

type LinkTodo = ((usize, usize, usize), (usize, usize));

fn build_navigation_between(debug_mode: bool, inj_d_to_o: &Renaming, cc_o: &Cc, cc_d: &Cc) -> KResult<AbstractNav> {
    let mut disc: Set<usize> = Set::empty();
    let mut links: Vec<LinkTodo> = Vec::new(); // head first
    let mut intern: Vec<Step<Abstract>> = Vec::new(); // head first
    for (j, i) in inj_d_to_o.to_list()? {
        let nodesd = find_node(&cc_d.nodes, j);
        let nodeso: NodeSites = match cc_o.nodes.find_option(&i) {
            None => Rc::new(vec![(Link::UnSpec, -1); nodesd.len()]),
            Some(n) => {
                disc = disc.add(j);
                n.clone()
            }
        };
        if nodeso.len() != nodesd.len() {
            return Err(KappaError::InvalidArgument("array_fold_left2i".into()));
        }
        for (s, (&(ol, os), &(dl, ds))) in nodeso.iter().zip(nodesd.iter()).enumerate() {
            if os == -1 && ds != -1 {
                intern.insert(0, ((Abstract::Existing(i), s), Arrow::ToInternal(ds as usize)));
            }
            if ol == Link::UnSpec {
                match dl {
                    Link::UnSpec => {}
                    Link::Free => intern.insert(0, ((Abstract::Existing(i), s), Arrow::ToNothing)),
                    Link::Link(n, s2) => {
                        if !(n > j || (n == j && s > s2)) {
                            links.insert(0, ((i, j, s), (n, s2)));
                        }
                    }
                }
            }
        }
    }
    let mut recogn: Vec<Step<Abstract>> = Vec::new(); // head first
    let mut todos = links;
    let mut next_round: Vec<LinkTodo> = Vec::new();
    let mut progress = false;
    loop {
        if todos.is_empty() {
            if next_round.is_empty() {
                let mut out: Vec<Step<Abstract>> = recogn.into_iter().rev().collect();
                out.extend(intern);
                return Ok(out);
            }
            if !progress {
                // OCaml loops forever here
                return Err(KappaError::Exn("Pattern.build_navigation_between: infinite loop".into()));
            }
            progress = false;
            todos = std::mem::take(&mut next_round);
            continue;
        }
        let h @ ((i, j, s), (n2, s2)) = todos.remove(0);
        let n = inj_d_to_o.apply(debug_mode, n2)?;
        match (disc.mem(&j), disc.mem(&n2)) {
            (false, false) => next_round.insert(0, h),
            (true, true) => {
                intern.insert(0, ((Abstract::Existing(i), s), Arrow::ToNode((Abstract::Existing(n), s2))));
                progress = true;
            }
            (true, false) => {
                recogn.insert(
                    0,
                    ((Abstract::Existing(i), s), Arrow::ToNode((Abstract::Fresh((n, find_ty(cc_d, n2)?)), s2))),
                );
                disc = disc.add(n2);
                progress = true;
            }
            (false, true) => {
                recogn.insert(
                    0,
                    ((Abstract::Existing(n), s2), Arrow::ToNode((Abstract::Fresh((i, find_ty(cc_d, j)?)), s))),
                );
                disc = disc.add(j);
                progress = true;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Env
// ---------------------------------------------------------------------------

/// `Env.transition`
#[derive(Debug, Clone)]
pub struct Transition {
    pub next: AbstractNav,
    /// id of cc and also address in the Env.domain map
    pub dst: Id,
    /// From dst To ("this" cc + extra edge)
    pub inj: Renaming,
}

/// `Env.point`
#[derive(Debug, Clone)]
pub struct Point {
    pub content: Rc<Cc>,
    /// (ids, ty)
    pub roots: Option<(Vec<usize>, usize)>,
    pub deps: DepSet,
    pub sons: Vec<Transition>,
}

/// Per agent type, per site: the elementary steps and their CC.
pub type Elementaries = Vec<Vec<Vec<(Step<Abstract>, Id)>>>;

/// `Env.t`
#[derive(Debug, Clone)]
pub struct Env {
    pub sig_decl: Rc<Signatures>,
    pub counters_info: Rc<CountersInfo>,
    pub id_by_type: IdByType,
    pub max_obs: usize,
    pub domain: Vec<Point>,
    pub elementaries: Elementaries,
    pub single_agent_points: Vec<Option<(Id, DepSet)>>,
}

fn transition_to_yojson(t: &Transition) -> KResult<Json> {
    Ok(Json::assoc(vec![
        ("dst", Json::Int(t.dst as i64)),
        ("inj", t.inj.to_yojson()?),
        ("nav", navigation::to_yojson(&t.next)),
    ]))
}

fn transition_of_yojson(j: &Json) -> JResult<Transition> {
    if let Json::Assoc(l) = j {
        if l.len() == 3 {
            let mut keys: Vec<&str> = l.iter().map(|(k, _)| k.as_str()).collect();
            keys.sort_unstable();
            if keys == ["dst", "inj", "nav"] {
                let get = |k: &str| l.iter().find(|(kk, _)| kk == k).map(|(_, v)| v);
                if let (Some(d @ Json::Int(_)), Some(r), Some(n)) = (get("dst"), get("inj"), get("nav")) {
                    let dst = nonneg(d).ok_or_else(|| type_error("Incorrect transition", j))?;
                    return Ok(Transition { dst, inj: Renaming::of_yojson(r)?, next: navigation::of_yojson(n)? });
                }
            }
        }
    }
    Err(type_error("Incorrect transition", j))
}

fn point_to_yojson(p: &Point) -> KResult<Json> {
    let roots = match &p.roots {
        None => Json::Null,
        Some((ids, ty)) => Json::List(vec![
            Json::List(ids.iter().map(|&i| Json::Int(i as i64)).collect()),
            Json::Int(*ty as i64),
        ]),
    };
    let mut sons = Vec::with_capacity(p.sons.len());
    for t in &p.sons {
        sons.push(transition_to_yojson(t)?);
    }
    Ok(Json::assoc(vec![
        ("content", cc_to_yojson(&p.content)?),
        ("roots", roots),
        ("deps", depset_to_yojson(&p.deps)),
        ("sons", Json::List(sons)),
    ]))
}

fn assoc<'a>(l: &'a [(String, Json)], k: &str) -> Option<&'a Json> {
    l.iter().find(|(kk, _)| kk == k).map(|(_, v)| v)
}

fn point_of_yojson(sig_decl: &Signatures, j: &Json) -> JResult<Point> {
    let err = || type_error("Incorrect domain point", j);
    let Json::Assoc(l) = j else { return Err(err()) };
    if l.len() != 4 {
        return Err(err());
    }
    let content = cc_of_yojson(sig_decl, assoc(l, "content").ok_or_else(err)?)?;
    let roots = match assoc(l, "roots").ok_or_else(err)? {
        Json::Null => None,
        Json::List(r) => match r.as_slice() {
            [Json::List(ids), Json::Int(ty)] => {
                let ids = ids
                    .iter()
                    .map(|x| match x {
                        Json::Int(i) if *i >= 0 => Ok(*i as usize),
                        x => Err(type_error("Expected int", x)),
                    })
                    .collect::<JResult<Vec<_>>>()?;
                Some((ids, usize::try_from(*ty).map_err(|_| err())?))
            }
            _ => return Err(err()),
        },
        _ => return Err(err()),
    };
    let deps = depset_of_yojson(assoc(l, "deps").ok_or_else(err)?)?;
    let sons = match assoc(l, "sons").ok_or_else(err)? {
        Json::List(s) => s.iter().map(transition_of_yojson).collect::<JResult<Vec<_>>>()?,
        _ => return Err(err()),
    };
    Ok(Point { content: Rc::new(content), roots, deps, sons })
}

impl Env {
    pub fn signatures(&self) -> &Signatures {
        &self.sig_decl
    }

    pub fn counters_info(&self) -> &CountersInfo {
        &self.counters_info
    }

    /// `Env.get` (`Invalid_argument` on a bad id)
    pub fn get(&self, id: Id) -> KResult<&Point> {
        self.domain.get(id).ok_or_else(KappaError::index_out_of_bounds)
    }

    /// `Env.get_single_agent`
    pub fn get_single_agent(&self, ty: usize) -> KResult<Option<&(Id, DepSet)>> {
        Ok(self.single_agent_points.get(ty).ok_or_else(KappaError::index_out_of_bounds)?.as_ref())
    }

    /// `Env.to_navigation` (full navigation of a CC)
    pub fn to_navigation(&self, id: Id) -> KResult<AbstractNav> {
        let cc = &self.get(id)?.content;
        raw_to_navigation(true, &cc.nodes_by_type, &cc.nodes)
    }

    /// `Env.new_obs_map env f` (a `DynArray` in OCaml)
    pub fn new_obs_map<T>(&self, f: impl FnMut(Id) -> T) -> Vec<T> {
        (0..self.max_obs).map(f).collect()
    }

    /// `Env.get_elementary ~debug_mode env node s arrow`
    pub fn get_elementary(
        &self,
        debug_mode: bool,
        node: (usize, usize),
        s: usize,
        arrow: &Arrow<Abstract>,
    ) -> KResult<Option<(Id, &Point, Renaming)>> {
        let sa = self.elementaries.get(node.1).ok_or_else(KappaError::index_out_of_bounds)?;
        for (st, cc_id) in sa.get(s).ok_or_else(KappaError::index_out_of_bounds)? {
            if let Some(inj) = navigation::compatible_fresh_point(debug_mode, st, node, s, arrow)? {
                return Ok(Some((*cc_id, self.get(*cc_id)?, inj)));
            }
        }
        Ok(None)
    }

    /// `Env.print ~noCounters f env`
    pub fn print(&self, f: &mut Formatter, no_counters: bool) -> KResult<()> {
        f.open_box_gen(0, BoxType::VBox);
        let n = self.domain.len();
        for (p_id, p) in self.domain.iter().enumerate() {
            f.open_box_gen(2, BoxType::HovBox);
            f.open_box_gen(0, BoxType::HBox);
            let o = PrintCcOpts {
                no_counters,
                sigs: Some(&self.sig_decl),
                counters_info: Some(&self.counters_info),
                cc_id: Some(p_id),
                with_id: true,
                ..Default::default()
            };
            print_cc(f, &o, &p.content)?;
            f.close_box();
            f.print_space();
            if p.roots.is_some() {
                f.open_box_gen(0, BoxType::Box);
                f.print_string("[");
                let deps = p.deps.elements();
                for (k, d) in deps.iter().enumerate() {
                    print_rev_dep(f, d);
                    if k + 1 < deps.len() {
                        f.print_space();
                    }
                }
                f.print_string("]");
                f.close_box();
                f.print_space();
            }
            f.print_string("-> ");
            f.open_box_gen(0, BoxType::Box);
            f.print_string("(");
            let content = p.content.clone();
            let find = move |x: usize| find_ty(&content, x);
            for (k, s) in p.sons.iter().enumerate() {
                f.open_box_gen(0, BoxType::Box);
                navigation::print(&self.sig_decl, &find, f, &s.next)?;
                f.print_string("(");
                s.inj.print(f)?;
                f.print_string(")");
                f.print_space();
                f.print_int(s.dst as i64);
                f.close_box();
                if k + 1 < p.sons.len() {
                    f.print_space();
                }
            }
            f.print_string(")");
            f.close_box();
            f.close_box();
            if p_id + 1 < n {
                f.print_space();
            }
        }
        f.close_box();
        Ok(())
    }

    /// `Env.to_yojson`
    pub fn to_yojson(&self) -> KResult<Json> {
        let single_agents = Json::List(
            self.single_agent_points.iter().map(|x| x.as_ref().map_or(Json::Null, |(id, _)| Json::Int(*id as i64))).collect(),
        );
        let elementaries = Json::List(
            self.elementaries
                .iter()
                .map(|x| {
                    Json::List(
                        x.iter()
                            .map(|x| {
                                Json::List(
                                    x.iter()
                                        .map(|(st, d)| Json::List(vec![navigation::step_to_yojson(st), Json::Int(*d as i64)]))
                                        .collect(),
                                )
                            })
                            .collect(),
                    )
                })
                .collect(),
        );
        let mut dag = Vec::with_capacity(self.domain.len());
        for p in &self.domain {
            dag.push(point_to_yojson(p)?);
        }
        let id_by_type = Json::List(
            self.id_by_type
                .borrow()
                .iter()
                .map(|x| Json::List(x.iter().map(|&i| Json::Int(i as i64)).collect()))
                .collect(),
        );
        Ok(Json::assoc(vec![
            ("signatures", self.sig_decl.to_json()),
            ("single_agents", single_agents),
            ("elementaries", elementaries),
            ("dag", Json::List(dag)),
            ("id_by_type", id_by_type),
            ("max_obs", Json::Int(self.max_obs as i64)),
        ]))
    }

    /// `Env.of_yojson` (`counters_info` is left empty, deps of single agents
    /// are empty, as in OCaml)
    pub fn of_yojson(j: &Json) -> JResult<Env> {
        let err = || type_error("Incorrect update domain", j);
        let Json::Assoc(l) = j else { return Err(err()) };
        if l.len() != 6 {
            return Err(err());
        }
        let sig_decl = Signatures::of_json(assoc(l, "signatures").ok_or("Not_found")?)?;
        let int = |x: &Json| nonneg(x).ok_or_else(err);
        let single_agent_points = match assoc(l, "single_agents").ok_or_else(err)? {
            Json::List(l) => l
                .iter()
                .map(|x| match x {
                    Json::Null => Ok(None),
                    Json::Int(_) => Ok(Some((int(x)?, Set::empty()))),
                    x => Err(type_error("Wrong single_agent", x)),
                })
                .collect::<JResult<Vec<_>>>()?,
            _ => return Err(err()),
        };
        let elementaries = match assoc(l, "elementaries").ok_or_else(err)? {
            Json::List(l) => l
                .iter()
                .map(|x| match x {
                    Json::List(l) => l
                        .iter()
                        .map(|x| match x {
                            Json::List(l) => l
                                .iter()
                                .map(|x| match x {
                                    Json::List(p) if p.len() == 2 && matches!(p[1], Json::Int(_)) => {
                                        Ok((navigation::step_of_yojson(&p[0])?, int(&p[1])?))
                                    }
                                    _ => Err(err()),
                                })
                                .collect::<JResult<Vec<_>>>(),
                            _ => Err(err()),
                        })
                        .collect::<JResult<Vec<_>>>(),
                    _ => Err(err()),
                })
                .collect::<JResult<Vec<_>>>()?,
            _ => return Err(err()),
        };
        let domain = match assoc(l, "dag").ok_or_else(err)? {
            Json::List(l) => l.iter().map(|x| point_of_yojson(&sig_decl, x)).collect::<JResult<Vec<_>>>()?,
            _ => return Err(err()),
        };
        let id_by_type = match assoc(l, "id_by_type").ok_or_else(err)? {
            Json::List(l) => l
                .iter()
                .map(|x| match x {
                    Json::List(l) => l.iter().map(int).collect::<JResult<Vec<_>>>(),
                    _ => Err(err()),
                })
                .collect::<JResult<Vec<_>>>()?,
            _ => return Err(err()),
        };
        let max_obs = match assoc(l, "max_obs").ok_or_else(err)? {
            x @ Json::Int(_) => int(x)?,
            _ => return Err(err()),
        };
        Ok(Env {
            sig_decl: Rc::new(sig_decl),
            counters_info: Rc::new(Vec::new()),
            id_by_type: Rc::new(RefCell::new(id_by_type)),
            max_obs,
            domain,
            elementaries,
            single_agent_points,
        })
    }
}

/// `print ~noCounters ?domain ~with_id f id`
pub fn print(f: &mut Formatter, no_counters: bool, domain: Option<&Env>, with_id: bool, id: Id) -> KResult<()> {
    match domain {
        None => {
            f.print_int(id as i64);
            Ok(())
        }
        Some(env) => {
            let o = PrintCcOpts {
                no_counters,
                sigs: Some(&env.sig_decl),
                counters_info: Some(&env.counters_info),
                cc_id: with_id.then_some(id),
                with_id,
                ..Default::default()
            };
            print_cc(f, &o, &env.get(id)?.content)
        }
    }
}

/// `embeddings_to_fully_specified ~debug_mode domain a_id b`
pub fn embeddings_to_fully_specified(debug_mode: bool, domain: &Env, a_id: Id, b: &Cc) -> KResult<Vec<Renaming>> {
    let a = domain.get(a_id)?.content.clone();
    match find_root(&a) {
        None => Ok(vec![Renaming::empty()]),
        Some((h, ty)) => {
            let mut acc = Vec::new();
            for &ag in b.nodes_by_type.get(ty).ok_or_else(KappaError::index_out_of_bounds)? {
                if let (Some(r), _) = are_compatible(debug_mode, None, false, h, &a, ag, b)? {
                    acc.insert(0, r);
                }
            }
            Ok(acc)
        }
    }
}

// ---------------------------------------------------------------------------
// PreEnv
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Prepoint {
    p_id: Id,
    element: Rc<Cc>,
    depending: DepSet,
    roots: Option<(Vec<usize>, usize)>,
}

/// weight -> coarse hash -> prepoints (list order)
type Domain = Map<i64, Map<i64, Rc<Vec<Prepoint>>>>;

/// `PreEnv.stat`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub stat_nodes: usize,
    pub stat_nav_steps: usize,
}

/// `PreEnv.t`
#[derive(Debug, Clone)]
pub struct PreEnv {
    sig_decl: Rc<Signatures>,
    counters_info: Rc<CountersInfo>,
    id_by_type: IdByType,
    nb_id: usize,
    domain: Domain,
    used_by_a_begin_new: Rc<Cell<bool>>,
}

/// the largest `p_id` of the domain (without copying its prepoints)
fn max_p_id(domain: &Domain) -> Id {
    domain.fold(0, &mut |_, mm, acc| mm.fold(acc, &mut |_, l: &Rc<Vec<Prepoint>>, acc| l.iter().fold(acc, |m, p| m.max(p.p_id))))
}

fn fresh_cc_id(domain: &Domain) -> Id {
    1 + max_p_id(domain)
}

/// `IntMap.fold (fun _ -> List.rev_append) m []`
fn rev_appended(m: &Map<i64, Rc<Vec<Prepoint>>>) -> Vec<Prepoint> {
    let mut acc: Vec<Prepoint> = Vec::new();
    for (_, l) in bindings(m) {
        let mut n: Vec<Prepoint> = l.iter().rev().cloned().collect();
        n.extend(acc);
        acc = n;
    }
    acc
}

fn compute_roots(debug_mode: bool, element: &Cc) -> KResult<Option<(Vec<usize>, usize)>> {
    match find_root(element) {
        None => Ok(None),
        Some((rid, rty)) => {
            let mut l = Vec::new();
            for r in automorphisms(debug_mode, element)? {
                l.push(r.apply(debug_mode, rid)?);
            }
            l.sort();
            Ok(Some((l, rty)))
        }
    }
}

/// `PreEnv.add_cc ~toplevel ?origin env p_id element`
fn add_cc(
    debug_mode: bool,
    toplevel: bool,
    origin: Option<RevDep>,
    env: &Domain,
    p_id: Id,
    element: Rc<Cc>,
) -> KResult<(Domain, Renaming, Rc<Cc>, Id)> {
    let w = weight(&element);
    let hash = coarse_hash(&element);
    let env_w = env.find_default(Map::empty(), &w);
    let list = env_w.find_default(Rc::new(Vec::new()), &hash);
    let mut new_list: Vec<Prepoint> = Vec::with_capacity(list.len() + 1);
    let mut result = None;
    for (k, h) in list.iter().enumerate() {
        if let Some(r) = equal(debug_mode, &element, &h.element)? {
            let roots =
                if h.roots.is_some() || !toplevel { h.roots.clone() } else { compute_roots(debug_mode, &element)? };
            new_list.push(Prepoint {
                p_id: h.p_id,
                element: h.element.clone(),
                depending: add_origin(&h.depending, origin),
                roots,
            });
            new_list.extend(list[k + 1..].iter().cloned());
            result = Some((r, h.element.clone(), h.p_id));
            break;
        }
        new_list.push(h.clone());
    }
    let (r, out, out_id) = match result {
        Some(x) => x,
        None => {
            let roots = if toplevel { compute_roots(debug_mode, &element)? } else { None };
            let inj = identity_injection(&element);
            new_list.push(Prepoint {
                p_id,
                element: element.clone(),
                roots,
                depending: add_origin(&Set::empty(), origin),
            });
            (inj, element, p_id)
        }
    };
    Ok((env.add(w, env_w.add(hash, Rc::new(new_list))), r, out, out_id))
}

#[allow(clippy::too_many_arguments)]
fn saturate_one(
    debug_mode: bool,
    sharing: SharingLevel,
    sigs: &Signatures,
    this: &Prepoint,
    max_l: i64,
    mut level: i64,
    mut acc: (Id, Domain),
    list: &[Prepoint],
) -> KResult<(Id, Domain)> {
    // the OCaml list being consumed: `list` then the refills, read by index
    let mut refill: Option<Vec<Prepoint>> = None;
    let mut pos = 0;
    loop {
        let cur: &[Prepoint] = refill.as_deref().unwrap_or(list);
        if pos >= cur.len() {
            if level < max_l {
                level += 1;
                refill = Some(rev_appended(&acc.1.find_default(Map::empty(), &level)));
                pos = 0;
                continue;
            }
            return Ok(acc);
        }
        let h = cur[pos].element.clone();
        pos += 1;
        let news = match sharing {
            SharingLevel::NoSharing => return Err(af(1815)),
            SharingLevel::MaxSharing => infs(debug_mode, sigs, &this.element, &h)?,
            SharingLevel::CompatiblePatterns => {
                let mut v = Vec::new();
                for r in matchings(debug_mode, sigs, &this.element, &h)? {
                    v.insert(0, intersection(&r, &this.element, &h)?);
                }
                v
            }
        };
        for cc in news {
            let (mid, dom) = acc;
            let id2 = mid + 1;
            let (x, _, _, id) = add_cc(debug_mode, false, None, &dom, id2, Rc::new(cc))?;
            acc = (if id == id2 { id } else { mid }, x);
        }
    }
}

fn saturate_level(
    debug_mode: bool,
    sharing: SharingLevel,
    sigs: &Signatures,
    max_l: i64,
    mut level: i64,
    mut acc: (Id, Domain),
) -> KResult<(Id, Domain)> {
    while level >= 2 {
        if let Some(list) = acc.1.find_option(&level).cloned() {
            let l = rev_appended(&list);
            for k in 0..l.len() {
                acc = saturate_one(debug_mode, sharing, sigs, &l[k], max_l, level, acc, &l[k + 1..])?;
            }
        }
        level -= 1;
    }
    Ok(acc)
}

fn saturate(debug_mode: bool, sharing: SharingLevel, sigs: &Signatures, domain: Domain) -> KResult<(Id, Domain)> {
    let Some(&l) = domain.max_key() else { return Ok((0, domain)) };
    let si = max_p_id(&domain);
    match sharing {
        SharingLevel::NoSharing => Ok((si, domain)),
        _ => saturate_level(debug_mode, sharing, sigs, l, l, (si, domain)),
    }
}

fn fill_elem(sigs: &Signatures, bottom: &Map<i64, Rc<Vec<Prepoint>>>) -> KResult<Elementaries> {
    let mut el: Elementaries = Vec::with_capacity(sigs.size());
    for i in 0..sigs.size() {
        el.push(vec![Vec::new(); sigs.arity(i)?]);
    }
    let slot = |el: &mut Elementaries, ty: usize, s: usize, v: (Step<Abstract>, Id)| {
        el.get_mut(ty).and_then(|x| x.get_mut(s)).ok_or_else(KappaError::index_out_of_bounds).map(|x| x.insert(0, v))
    };
    for (_, l) in bindings(bottom) {
        for p in l.iter() {
            match p.element.recogn_nav.as_slice() {
                [] | [((Abstract::Existing(_), _), _), ..] => return Err(af(1609)),
                [((Abstract::Fresh(_), _), _), _, ..] => {}
                [step @ ((Abstract::Fresh((_, ty1)), s1), arr)] => {
                    slot(&mut el, *ty1, *s1, (*step, p.p_id))?;
                    match arr {
                        Arrow::ToNode((Abstract::Fresh((_, ty2)), s2)) => {
                            if ty1 == ty2 && s1 != s2 {
                                slot(&mut el, *ty1, *s2, (*step, p.p_id))?;
                            } else {
                                slot(&mut el, *ty2, *s2, (*step, p.p_id))?;
                            }
                        }
                        Arrow::ToNode((Abstract::Existing(_), s2)) => slot(&mut el, *ty1, *s2, (*step, p.p_id))?,
                        Arrow::ToNothing | Arrow::ToInternal(_) => {}
                    }
                }
            }
        }
    }
    Ok(el)
}

fn present_in_dst(debug_mode: bool, dst: &Cc, inj2dst: &Renaming, nav: &[Step<Abstract>]) -> KResult<Option<Renaming>> {
    let mut inj = inj2dst.clone();
    for step in nav {
        let ((ag, si), arrow) = step;
        let Abstract::Existing(ag) = ag else { return Err(af(1632)) };
        let Some(n) = dst.nodes.find_option(&inj.apply(debug_mode, *ag)?).cloned() else { return Err(af(1639)) };
        let (l, st) = at(&n, *si)?;
        match arrow {
            Arrow::ToNothing => {
                if l != Link::Free {
                    return Ok(None);
                }
            }
            Arrow::ToInternal(i) => {
                if st != *i as i64 {
                    return Ok(None);
                }
            }
            Arrow::ToNode((Abstract::Existing(ag2), si2)) => {
                if l != Link::Link(inj.apply(debug_mode, *ag2)?, *si2) {
                    return Ok(None);
                }
            }
            Arrow::ToNode((Abstract::Fresh((ag2, ty2)), si2)) => match l {
                Link::Link(agl, sil) => {
                    let in_ty = dst.nodes_by_type.get(*ty2).ok_or_else(KappaError::index_out_of_bounds)?.contains(&agl);
                    if in_ty && *si2 == sil {
                        match inj.add(debug_mode, *ag2, agl)? {
                            None => return Ok(None),
                            Some(i2) => inj = i2,
                        }
                    } else {
                        return Ok(None);
                    }
                }
                Link::Free | Link::UnSpec => return Ok(None),
            },
        }
    }
    Ok(Some(inj))
}

#[allow(clippy::too_many_arguments)]
fn insert_navigation(
    debug_mode: bool,
    id_by_type: &IdByType,
    nb_id: usize,
    domain: &mut [Point],
    dst_id: Id,
    dst: &Cc,
    inj2dst: Renaming,
    p_id: Id,
) -> KResult<usize> {
    let (mut inj2dst, mut p_id) = (inj2dst, p_id);
    loop {
        if p_id == dst_id {
            return Ok(0);
        }
        // `sons` is kept last-first while `finalize` runs (see there)
        let point = domain.get(p_id).ok_or_else(KappaError::index_out_of_bounds)?;
        let mut next = None;
        for h in point.sons.iter().rev() {
            if let Some(inj_p2dst) = present_in_dst(debug_mode, dst, &inj2dst, &h.next)? {
                next = Some((Renaming::compose(debug_mode, false, &h.inj, &inj_p2dst)?, h.dst));
                break;
            }
        }
        match next {
            Some((i, d)) => {
                inj2dst = i;
                p_id = d;
            }
            None => {
                let content = point.content.clone();
                let (inj_e2sup, sup) = merge_compatible(debug_mode, id_by_type, nb_id, &inj2dst, &content, dst)?;
                let Some(inj_sup2dst) = equal(debug_mode, &sup, dst)? else { return Err(af(1706)) };
                let inj_dst2p = Renaming::compose(debug_mode, false, &inj_e2sup, &inj_sup2dst)?.inverse()?;
                let nav = build_navigation_between(debug_mode, &inj_dst2p, &content, dst)?;
                let len = nav.len();
                domain[p_id].sons.push(Transition { dst: dst_id, inj: inj_dst2p, next: nav });
                return Ok(len);
            }
        }
    }
}

impl PreEnv {
    fn fresh(sigs: Rc<Signatures>, ci: Rc<CountersInfo>, id_by_type: IdByType, nb_id: usize, domain: Domain) -> PreEnv {
        PreEnv {
            sig_decl: sigs,
            counters_info: ci,
            id_by_type,
            nb_id,
            domain,
            used_by_a_begin_new: Rc::new(Cell::new(false)),
        }
    }

    /// `PreEnv.empty sigs counters_info`
    pub fn empty(sigs: Rc<Signatures>, counters_info: Rc<CountersInfo>) -> PreEnv {
        let nbt = vec![Vec::new(); sigs.size()];
        PreEnv::fresh(sigs, counters_info, Rc::new(RefCell::new(nbt)), 1, Map::empty())
    }

    pub fn sigs(&self) -> &Rc<Signatures> {
        &self.sig_decl
    }

    pub fn counters_info(&self) -> &Rc<CountersInfo> {
        &self.counters_info
    }

    pub fn id_by_type(&self) -> &IdByType {
        &self.id_by_type
    }

    /// `env == other` (OCaml physical equality): whether `other` is this
    /// very record, i.e. no `finish_new` produced a new one in between
    pub fn same_record(&self, other: &PreEnv) -> bool {
        Rc::ptr_eq(&self.used_by_a_begin_new, &other.used_by_a_begin_new)
    }

    /// `PreEnv.of_env env`
    pub fn of_env(env: &Env) -> PreEnv {
        let mut domain: Domain = Map::empty();
        for (p_id, p) in env.domain.iter().enumerate() {
            let w = weight(&p.content);
            let hash = coarse_hash(&p.content);
            let acc_w = domain.find_default(Map::empty(), &w);
            let mut l: Vec<Prepoint> = vec![Prepoint {
                p_id,
                element: p.content.clone(),
                depending: p.deps.clone(),
                roots: p.roots.clone(),
            }];
            l.extend(acc_w.find_default(Rc::new(Vec::new()), &hash).iter().cloned());
            domain = domain.add(w, acc_w.add(hash, Rc::new(l)));
        }
        let nb_id = 1 + env.id_by_type.borrow().iter().flatten().fold(0, |m, &x| m.max(x));
        PreEnv {
            sig_decl: env.sig_decl.clone(),
            counters_info: env.counters_info.clone(),
            nb_id,
            id_by_type: env.id_by_type.clone(),
            domain,
            used_by_a_begin_new: Rc::new(Cell::new(false)),
        }
    }

    /// `PreEnv.debug_print`
    pub fn debug_print(&self, f: &mut Formatter) {
        let ibt = self.id_by_type.borrow();
        for (ty, l) in ibt.iter().enumerate() {
            f.print_string(format!("{ty}: ["));
            for (k, a) in l.iter().enumerate() {
                f.print_string(format!("{a}"));
                if k + 1 < l.len() {
                    f.print_string(",");
                    f.print_space();
                }
            }
            f.print_string("]");
            if ty + 1 < ibt.len() {
                f.print_string(",");
                f.print_space();
            }
        }
        f.print_string(format!("used_by_a_begin_new = {}", self.used_by_a_begin_new.get()));
        f.print_newline();
    }
}

// ---------------------------------------------------------------------------
// Building CCs
// ---------------------------------------------------------------------------

/// `Pattern.work`: a PreEnv during a pattern construction (use linearly).
#[derive(Debug)]
pub struct Work {
    sigs: Rc<Signatures>,
    counters: Rc<CountersInfo>,
    cc_env: Domain,
    reserved_id: IdByType,
    used_id: Vec<Vec<usize>>,
    free_id: usize,
    cc_nodes: Map<usize, NodeSites>,
    dangling: usize,
}

/// `begin_new env` (`Assert_failure` if `env` was already used)
pub fn begin_new(env: &PreEnv) -> KResult<Work> {
    if env.used_by_a_begin_new.get() {
        return Err(af(1573));
    }
    env.used_by_a_begin_new.set(true);
    let n = env.id_by_type.borrow().len();
    Ok(Work {
        sigs: env.sig_decl.clone(),
        counters: env.counters_info.clone(),
        cc_env: env.domain.clone(),
        reserved_id: env.id_by_type.clone(),
        used_id: vec![Vec::new(); n],
        free_id: env.nb_id,
        cc_nodes: Map::empty(),
        dangling: 0,
    })
}

impl Work {
    fn check_dangling(&self) -> KResult<()> {
        if self.dangling != 0 {
            return Err(dangling_node(&self.sigs, &self.used_id, self.dangling));
        }
        Ok(())
    }

    pub fn sigs(&self) -> &Signatures {
        &self.sigs
    }

    /// `new_node wk type_id`
    pub fn new_node(&mut self, type_id: usize) -> KResult<(usize, usize)> {
        self.check_dangling()?;
        let arity = self.sigs.arity(type_id)?;
        let h = {
            let mut r = self.reserved_id.borrow_mut();
            let slot = r.get_mut(type_id).ok_or_else(KappaError::index_out_of_bounds)?;
            if slot.is_empty() {
                None
            } else {
                Some(slot.remove(0))
            }
        };
        let id = match h {
            Some(h) => h,
            None => {
                self.free_id += 1;
                self.free_id - 1
            }
        };
        self.used_id.get_mut(type_id).ok_or_else(KappaError::index_out_of_bounds)?.insert(0, id);
        self.dangling = if self.cc_nodes.is_empty() { 0 } else { id };
        self.cc_nodes = self.cc_nodes.add(id, Rc::new(vec![(Link::UnSpec, -1); arity]));
        Ok((id, type_id))
    }

    /// `new_link wk (n1, i) (n2, j)`
    pub fn new_link(&mut self, (n1, i): ((usize, usize), usize), (n2, j): ((usize, usize), usize)) -> KResult<()> {
        let (x, y) = (n1.0, n2.0);
        let x_n = find_node(&self.cc_nodes, x);
        let y_n = find_node(&self.cc_nodes, y);
        let (yv, xv) = (at(&y_n, j)?, at(&x_n, i)?);
        match (xv, yv) {
            ((Link::UnSpec, stx), (Link::UnSpec, sty)) => {
                let mut xs = (*x_n).clone();
                xs[i] = (Link::Link(y, j), stx);
                if self.cc_nodes.mem(&x) {
                    self.cc_nodes = self.cc_nodes.add(x, Rc::new(xs));
                }
                let base = if x == y { find_node(&self.cc_nodes, y) } else { y_n };
                let mut ys = (*base).clone();
                ys[j] = (Link::Link(x, i), sty);
                if self.cc_nodes.mem(&y) {
                    self.cc_nodes = self.cc_nodes.add(y, Rc::new(ys));
                }
                if self.dangling == x || self.dangling == y {
                    self.dangling = 0;
                }
                Ok(())
            }
            ((Link::Free | Link::Link(..), _), _) => Err(already_specified(&self.sigs, n1, i)),
            (_, (Link::Free | Link::Link(..), _)) => Err(already_specified(&self.sigs, n2, j)),
        }
    }

    /// `new_free wk (n, i)`
    pub fn new_free(&mut self, (n, i): ((usize, usize), usize)) -> KResult<()> {
        let x_n = find_node(&self.cc_nodes, n.0);
        match at(&x_n, i)? {
            (Link::UnSpec, st) => {
                let mut v = (*x_n).clone();
                v[i] = (Link::Free, st);
                self.cc_nodes = self.cc_nodes.add(n.0, Rc::new(v));
                Ok(())
            }
            _ => Err(already_specified(&self.sigs, n, i)),
        }
    }

    /// `new_internal_state wk (n, i) va`
    pub fn new_internal_state(&mut self, (n, i): ((usize, usize), usize), va: usize) -> KResult<()> {
        let x_n = find_node(&self.cc_nodes, n.0);
        let (l, s) = at(&x_n, i)?;
        if s >= 0 {
            return Err(already_specified(&self.sigs, n, i));
        }
        let mut v = (*x_n).clone();
        v[i] = (l, va as i64);
        self.cc_nodes = self.cc_nodes.add(n.0, Rc::new(v));
        Ok(())
    }

    fn raw_finish_new(self, debug_mode: bool, toplevel: bool, origin: Option<RevDep>) -> KResult<(PreEnv, Renaming, Rc<Cc>, Id)> {
        self.check_dangling()?;
        {
            let mut r = self.reserved_id.borrow_mut();
            for (i, used) in self.used_id.iter().enumerate() {
                let slot = r.get_mut(i).ok_or_else(KappaError::index_out_of_bounds)?;
                let mut n: Vec<usize> = used.iter().rev().copied().collect();
                n.append(slot);
                *slot = n;
            }
        }
        let nodes_by_type: Vec<Vec<usize>> = self.used_id.iter().map(|l| l.iter().rev().copied().collect()).collect();
        let recogn_nav = raw_to_navigation(false, &nodes_by_type, &self.cc_nodes)?;
        let cand = Cc { nodes_by_type, nodes: self.cc_nodes.clone(), recogn_nav };
        let (preenv, r, out, out_id) =
            add_cc(debug_mode, toplevel, origin, &self.cc_env, fresh_cc_id(&self.cc_env), Rc::new(cand))?;
        Ok((PreEnv::fresh(self.sigs, self.counters, self.reserved_id, self.free_id, preenv), r, out, out_id))
    }

    /// `finish_new ~debug_mode ?origin wk`
    pub fn finish_new(self, debug_mode: bool, origin: Option<RevDep>) -> KResult<(PreEnv, Renaming, Rc<Cc>, Id)> {
        self.raw_finish_new(debug_mode, true, origin)
    }
}

fn minimal_env(debug_mode: bool, env: PreEnv, contact_map: &ContactMap) -> KResult<PreEnv> {
    let mut acc = env;
    for (ty, sites) in contact_map.iter().enumerate() {
        for (s, (ints, links)) in sites.iter().enumerate() {
            let mut w = begin_new(&acc)?;
            let n = w.new_node(ty)?;
            w.new_free((n, s))?;
            acc = w.raw_finish_new(debug_mode, false, None)?.0;
            for &i in ints {
                let mut w = begin_new(&acc)?;
                let n = w.new_node(ty)?;
                w.new_internal_state((n, s), i)?;
                acc = w.raw_finish_new(debug_mode, false, None)?.0;
            }
            for &(ty2, s2) in links {
                let mut w = begin_new(&acc)?;
                let n = w.new_node(ty)?;
                let n2 = w.new_node(ty2)?;
                w.new_link((n, s), (n2, s2))?;
                let out = w.raw_finish_new(debug_mode, false, None)?.0;
                acc = if ty == ty2 && s < s2 {
                    let mut w = begin_new(&out)?;
                    let n = w.new_node(ty)?;
                    w.new_link((n, s), (n, s2))?;
                    w.raw_finish_new(debug_mode, false, None)?.0
                } else {
                    out
                };
            }
        }
    }
    Ok(acc)
}

/// `fold_by_type f cc acc`
pub fn fold_by_type<A>(cc: &Cc, acc: A, mut f: impl FnMut(usize, usize, &[(Link, i64)], A) -> A) -> A {
    let mut acc = acc;
    for (agent_type, l) in cc.nodes_by_type.iter().enumerate() {
        for &pos in l {
            acc = f(pos, agent_type, &find_node(&cc.nodes, pos), acc);
        }
    }
    acc
}

/// `fold f cc acc`
pub fn fold<A>(cc: &Cc, acc: A, mut f: impl FnMut(usize, &[(Link, i64)], A) -> A) -> A {
    let mut acc = acc;
    for (k, v) in bindings(&cc.nodes) {
        acc = f(k, &v, acc);
    }
    acc
}

fn to_point(p: &Prepoint) -> Point {
    Point { content: p.element.clone(), sons: Vec::new(), deps: p.depending.clone(), roots: p.roots.clone() }
}

/// `finalize ~debug_mode ~sharing env contact_map`
pub fn finalize(debug_mode: bool, sharing: SharingLevel, env: PreEnv, contact_map: &ContactMap) -> KResult<(Env, Stat)> {
    let sigs = env.sig_decl.clone();
    let env = minimal_env(debug_mode, env, contact_map)?;
    let (si, complete_domain) = saturate(debug_mode, sharing, &sigs, env.domain.clone())?;
    let empty = Point { content: Rc::new(empty_cc(&env.sig_decl)), roots: None, deps: Set::empty(), sons: Vec::new() };
    let mut domain: Vec<Point> = vec![empty; si + 1];
    let singles = complete_domain.find_default(Map::empty(), &1);
    let elementaries = fill_elem(&env.sig_decl, &singles)?;
    let set = |domain: &mut Vec<Point>, p: &Prepoint| -> KResult<()> {
        *domain.get_mut(p.p_id).ok_or_else(KappaError::index_out_of_bounds)? = to_point(p);
        Ok(())
    };
    let singles_list: Vec<Prepoint> = bindings(&singles).iter().flat_map(|(_, l)| l.iter().cloned()).collect();
    for x in &singles_list {
        set(&mut domain, x)?;
    }
    let mut stat_nav_steps = 0usize;
    for (level, dl) in bindings(&complete_domain) {
        if level <= 1 {
            continue;
        }
        for (_, l) in bindings(&dl) {
            for x in l.iter() {
                set(&mut domain, x)?;
                for e in &singles_list {
                    for inj in matchings(debug_mode, &sigs, &e.element, &x.element)? {
                        stat_nav_steps += insert_navigation(
                            debug_mode,
                            &env.id_by_type,
                            env.nb_id,
                            &mut domain,
                            x.p_id,
                            &x.element,
                            inj,
                            e.p_id,
                        )?;
                    }
                }
            }
        }
    }
    // `insert_navigation` prepends to `sons` by pushing: back to list order
    for p in domain.iter_mut() {
        p.sons.reverse();
    }
    let level0 = complete_domain.find_default(Map::empty(), &0);
    let mut single_agent_points = vec![None; env.id_by_type.borrow().len()];
    for (_, l) in bindings(&level0) {
        for p in l.iter() {
            if let Some((_, ty)) = find_root(&p.element) {
                set(&mut domain, p)?;
                *single_agent_points.get_mut(ty).ok_or_else(KappaError::index_out_of_bounds)? =
                    Some((p.p_id, p.depending.clone()));
            }
        }
    }
    Ok((
        Env {
            sig_decl: env.sig_decl.clone(),
            counters_info: env.counters_info.clone(),
            id_by_type: env.id_by_type.clone(),
            max_obs: fresh_cc_id(&env.domain),
            domain,
            elementaries,
            single_agent_points,
        },
        Stat { stat_nodes: si, stat_nav_steps },
    ))
}

/// The pushout part of `merge_on_inf`: `(Some pushout, None)` or
/// `(None, conflict)`.
pub fn merge_on_inf(
    debug_mode: bool,
    env: &PreEnv,
    m: &Renaming,
    g1: &Cc,
    g2: &Cc,
) -> KResult<(Option<Cc>, Option<Conflict>)> {
    let m_list = m.to_list()?;
    let Some(&(root1, root2)) = m_list.first() else { return Err(KappaError::Failure("hd".into())) };
    let mut possibilities = m_list.iter().fold(Set::empty(), |acc, &p| acc.add(p));
    match are_compatible(debug_mode, Some(&mut possibilities), false, root1, g1, root2, g2)? {
        (Some(m2), _) => {
            let (_, pushout) = merge_compatible(debug_mode, &env.id_by_type, env.nb_id, &m2, g1, g2)?;
            Ok((Some(pushout), None))
        }
        (None, c) => Ok((None, c)),
    }
}
