//! Port of `Snapshot` (core/siteGraphs/snapshot.ml): connected components
//! of the mixture grouped up to isomorphism, and their conversion to
//! [`user_graph`](crate::user_graph) form.
//!
//! The grouping is order-sensitive and ported literally: a snapshot is an
//! `IntMap` from a coarse hash (`classify_by_type`, OCaml 63-bit int
//! arithmetic) to a list of `(count, classification, cc)`, new species are
//! appended at the end of their bucket (`aux_increment`), raw snapshots
//! prepend every cc.

use crate::signature::Signatures;
use crate::user_graph::{self, CcPort, Links, Site};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_ds::renaming::Renaming;
use ocaml_compat::int63;
use std::rc::Rc;

/// `Snapshot.cc_site`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CcSite {
    /// (node_id, site_id)
    pub site_link: Option<(usize, usize)>,
    pub site_state: Option<usize>,
}

/// `Snapshot.cc_node`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CcNode {
    pub node_type: usize,
    pub node_id_in_witness: usize,
    pub node_sites: Vec<CcSite>,
}

/// `Snapshot.connected_component`
pub type ConnectedComponent = Vec<CcNode>;

/// per agent type: (number of agents, their positions, most recent first)
pub type ByType = Vec<(i64, Vec<usize>)>;

/// One bucket entry: (count, classification, cc)
pub type Entry = (i64, Rc<ByType>, Rc<ConnectedComponent>);

/// `Snapshot.t`
#[derive(Debug, Clone, Default)]
pub struct Snapshot(pub Map<i64, Rc<Vec<Entry>>>);

fn idx<T>(v: &[T], i: usize) -> KResult<&T> {
    v.get(i).ok_or_else(KappaError::index_out_of_bounds)
}

/// `agents_are_compatibles a b don todo`
fn agents_are_compatibles(
    a: &ConnectedComponent,
    b: &ConnectedComponent,
    mut don: Vec<(usize, usize)>,
    mut todo: Vec<(usize, usize)>,
) -> KResult<bool> {
    // `don`/`todo` are OCaml lists, head first.
    loop {
        if todo.is_empty() {
            return Ok(true);
        }
        let (x, y) = todo.remove(0);
        let o = idx(a, x)?;
        let p = idx(b, y)?;
        if o.node_type != p.node_type {
            return Ok(false);
        }
        if o.node_sites.len() != p.node_sites.len() {
            return Err(KappaError::InvalidArgument("array_fold_left2i".into()));
        }
        let i_ok = o.node_sites.iter().zip(p.node_sites.iter()).all(|(x, y)| match (x.site_state, y.site_state) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        });
        if !i_ok {
            return Ok(false);
        }
        let mut c: Option<Vec<(usize, usize)>> = Some(todo);
        for (x, y) in o.node_sites.iter().zip(p.node_sites.iter()) {
            let Some(t) = c.take() else { break };
            c = match (x.site_link, y.site_link) {
                (None, Some(_)) | (Some(_), None) => None,
                (None, None) => Some(t),
                (Some((a, s)), Some((b, s2))) => {
                    if s != s2 {
                        None
                    } else {
                        let fd: Vec<&(usize, usize)> = don.iter().filter(|(a2, b2)| a == *a2 || b == *b2).collect();
                        let ft: Vec<&(usize, usize)> = t.iter().filter(|(a2, b2)| a == *a2 || b == *b2).collect();
                        match (fd.len(), ft.len()) {
                            (n1, n2) if n1 >= 2 || n2 >= 2 => None,
                            (1, 1) => None,
                            (1, 0) | (0, 1) => {
                                let (a2, b2) = if fd.len() == 1 { *fd[0] } else { *ft[0] };
                                if a == a2 && b == b2 {
                                    Some(t)
                                } else {
                                    None
                                }
                            }
                            _ => {
                                let mut t = t;
                                t.insert(0, (a, b));
                                Some(t)
                            }
                        }
                    }
                }
            };
        }
        match c {
            Some(todo2) => {
                don.insert(0, (x, y));
                todo = todo2;
            }
            None => return Ok(false),
        }
    }
}

/// `classify_by_type sigs mix`
fn classify_by_type(sigs: &Signatures, mix: &ConnectedComponent) -> KResult<ByType> {
    let mut out: ByType = vec![(0, Vec::new()); sigs.size()];
    for (id, ag) in mix.iter().enumerate() {
        let slot = out.get_mut(ag.node_type).ok_or_else(KappaError::index_out_of_bounds)?;
        slot.0 += 1;
        slot.1.push(id);
    }
    // OCaml prepends (`id :: ags`): ids in decreasing order. Pushed then
    // reversed: `insert(0, _)` made a species of n agents cost n^2 / 2
    // moves (81 s for a counter chain of 10^6 agents, b6)
    for slot in &mut out {
        slot.1.reverse();
    }
    Ok(out)
}

/// `Tools.array_min_equal_not_null`
fn array_min_equal_not_null(l1: &ByType, l2: &ByType) -> Option<(Vec<usize>, Vec<usize>)> {
    if l1.len() != l2.len() {
        return None;
    }
    let mut j = 0;
    loop {
        if j == l1.len() {
            return Some((Vec::new(), Vec::new()));
        }
        let (nb1, ag1) = &l1[j];
        let (nb2, ag2) = &l2[j];
        if nb1 != nb2 {
            return None;
        }
        if *nb1 == 0 {
            j += 1;
            continue;
        }
        let mut va = *nb1;
        let mut out = (ag1.clone(), ag2.clone());
        for i in j + 1..l1.len() {
            let (nb1, ag1) = &l1[i];
            let (nb2, ag2) = &l2[i];
            if nb1 != nb2 {
                return None;
            }
            if *nb1 > 0 && *nb1 < va {
                va = *nb1;
                out = (ag1.clone(), ag2.clone());
            }
        }
        return Some(out);
    }
}

/// `equal cbt_a a cbt_b b`
fn equal(cbt_a: &ByType, a: &ConnectedComponent, cbt_b: &ByType, b: &ConnectedComponent) -> KResult<bool> {
    match array_min_equal_not_null(cbt_a, cbt_b) {
        None => Ok(false),
        Some((l1, ags)) => match l1.first() {
            None => Ok(ags.is_empty()),
            Some(&h1) => {
                let mut acc = false;
                for &ag in &ags {
                    acc = acc || agents_are_compatibles(a, b, Vec::new(), vec![(h1, ag)])?;
                }
                Ok(acc)
            }
        },
    }
}

const HASH_PRIME: i64 = 29;

fn coarse_hash(cbt: &ByType) -> i64 {
    cbt.iter().rev().fold(0, |acc, (l, _)| int63::add(*l, int63::mul(HASH_PRIME, acc)))
}

impl Snapshot {
    /// `Snapshot.empty`
    pub fn empty() -> Snapshot {
        Snapshot(Map::empty())
    }

    /// `increment_in_snapshot ~raw sigs x s`
    pub fn increment_in_snapshot(&self, raw: bool, sigs: &Signatures, x: ConnectedComponent) -> KResult<Snapshot> {
        let cbt_x = Rc::new(classify_by_type(sigs, &x)?);
        let hs = coarse_hash(&cbt_x);
        let l = self.0.find_option(&hs).cloned().unwrap_or_default();
        let x = Rc::new(x);
        let new_l = if raw {
            let mut v = Vec::with_capacity(l.len() + 1);
            v.push((1, cbt_x, x));
            v.extend(l.iter().cloned());
            v
        } else {
            let mut v: Vec<Entry> = Vec::with_capacity(l.len() + 1);
            let mut found = false;
            for (k, (n, cbt_y, y)) in l.iter().enumerate() {
                if equal(&cbt_x, &x, cbt_y, y)? {
                    v.push((n + 1, cbt_y.clone(), y.clone()));
                    v.extend(l[k + 1..].iter().cloned());
                    found = true;
                    break;
                }
                v.push((*n, cbt_y.clone(), y.clone()));
            }
            if !found {
                v.push((1, cbt_x, x));
            }
            v
        };
        Ok(Snapshot(self.0.add(hs, Rc::new(new_l))))
    }

    /// A builder doing a sequence of [`increment_in_snapshot`] in place: the
    /// same buckets, without copying a bucket at every step (a raw snapshot
    /// of n agents was quadratic).
    ///
    /// [`increment_in_snapshot`]: Snapshot::increment_in_snapshot
    pub fn builder(raw: bool) -> SnapshotBuilder {
        SnapshotBuilder { raw, buckets: std::collections::BTreeMap::new() }
    }

    /// `fold f x s`: buckets in increasing hash order, each in list order.
    pub fn fold<A>(&self, acc: A, mut f: impl FnMut(A, i64, &ConnectedComponent) -> A) -> A {
        self.0.fold(acc, &mut |_, l, acc| l.iter().fold(acc, |a, (nb, _, cc)| f(a, *nb, cc)))
    }

    /// `export ~debug_mode ~raw sigs s` (the result list is reversed: last
    /// species of the fold first, as OCaml's prepending fold)
    pub fn export(
        &self,
        debug_mode: bool,
        raw: bool,
        sigs: &Signatures,
    ) -> KResult<Vec<(i64, user_graph::ConnectedComponent)>> {
        let mut items: Vec<(i64, Rc<ConnectedComponent>)> = Vec::new();
        self.0.iter(&mut |_, l| {
            for (nb, _, cc) in l.iter() {
                items.push((*nb, cc.clone()));
            }
        });
        let mut out = Vec::with_capacity(items.len());
        for (nb, cc) in items {
            out.push((nb, cc_to_user_cc(false, debug_mode, raw, sigs, &cc)?));
        }
        out.reverse();
        Ok(out)
    }
}

/// In-place [`Snapshot::increment_in_snapshot`]s (see [`Snapshot::builder`]).
/// A raw bucket is kept in insertion order and reversed at the end (OCaml
/// prepends).
pub struct SnapshotBuilder {
    raw: bool,
    buckets: std::collections::BTreeMap<i64, Vec<Entry>>,
}

impl SnapshotBuilder {
    /// `increment_in_snapshot ~raw sigs x s`, in place
    pub fn increment(&mut self, sigs: &Signatures, x: ConnectedComponent) -> KResult<()> {
        let cbt_x = Rc::new(classify_by_type(sigs, &x)?);
        let hs = coarse_hash(&cbt_x);
        let l = self.buckets.entry(hs).or_default();
        if !self.raw {
            for (n, cbt_y, y) in l.iter_mut() {
                if equal(&cbt_x, &x, cbt_y, y)? {
                    *n += 1;
                    return Ok(());
                }
            }
        }
        l.push((1, cbt_x, Rc::new(x)));
        Ok(())
    }

    /// The snapshot built
    pub fn finish(self) -> Snapshot {
        let mut m = Map::empty();
        for (hs, mut l) in self.buckets {
            if self.raw {
                l.reverse();
            }
            m = m.add(hs, Rc::new(l));
        }
        Snapshot(m)
    }
}

/// `counter_value cc (nid, sid) count`: the number of links reachable from
/// the counter agent `nid` (entered through its site `sid`), plus `count`.
/// Iterative, with a visited set (UB-19 fixed: OCaml recursed, without
/// end on a cycle of counter agents and with a stack overflow on a long
/// chain): a node reached twice is the error "Cyclic chain of counter
/// agents".
fn counter_value(cc: &ConnectedComponent, (nid, sid): (usize, usize), count: i64) -> KResult<i64> {
    let mut acc = count;
    let mut visited = std::collections::HashSet::from([nid]);
    // (node, incoming site, next site to look at)
    let mut stack: Vec<(usize, usize, usize)> = vec![(nid, sid, 0)];
    idx(cc, nid)?;
    while let Some(top) = stack.last_mut() {
        let (n, s_in, k) = *top;
        let ag = idx(cc, n)?;
        if k >= ag.node_sites.len() {
            stack.pop();
            continue;
        }
        top.2 += 1;
        if k == s_in {
            continue;
        }
        if let Some((n2, s2)) = ag.node_sites[k].site_link {
            if !visited.insert(n2) {
                return Err(KappaError::internal("Cyclic chain of counter agents", &Loc::dummy()));
            }
            acc += 1;
            idx(cc, n2)?;
            stack.push((n2, s2, 0));
        }
    }
    Ok(acc)
}

/// The declared minimum of the counter `site` of agent type `ty` (0 when
/// none is declared): the counter chain has `value - min` links (UB-150).
fn counter_min(sigs: &Signatures, ty: usize, site: usize) -> KResult<i64> {
    Ok(crate::signature::counter_of_site_id(site, sigs.get(ty)?)?.and_then(|c| c.counter_info_min).unwrap_or(0))
}

/// `cc_to_user_cc ?keep_inverted_counters ~debug_mode ~raw sigs cc`
pub fn cc_to_user_cc(
    keep_inverted_counters: bool,
    debug_mode: bool,
    raw: bool,
    sigs: &Signatures,
    cc: &ConnectedComponent,
) -> KResult<user_graph::ConnectedComponent> {
    let mut indexes = Renaming::empty();
    let mut without: Vec<&CcNode> = Vec::new();
    let mut pos = 0usize;
    for (i, ag) in cc.iter().enumerate() {
        if sigs.is_counter_agent(ag.node_type) {
            continue;
        }
        if i != pos {
            indexes = match indexes.add(debug_mode, i, pos)? {
                None => {
                    return Err(KappaError::internal("Injectivity of renaming in snapshot", &Loc::dummy()));
                }
                Some(r) => r,
            };
        }
        without.push(ag);
        pos += 1;
    }
    let mut line = Vec::with_capacity(without.len());
    for ag in without {
        let mut node_sites_all = Vec::with_capacity(ag.node_sites.len());
        for (id, si) in ag.node_sites.iter().enumerate() {
            // record fields are evaluated right to left: site_type first
            let port_states = match si.site_state {
                None => Some(Vec::new()),
                Some(s) => Some(vec![sigs.internal_state_of_id(ag.node_type, id, s)?.to_string()]),
            };
            let site_type = match si.site_link {
                None => Site::Port(CcPort { port_links: Links::Links(Vec::new()), port_states }),
                Some((dn_id, s)) => {
                    let dn_id2 = match indexes.apply(debug_mode, dn_id) {
                        Ok(x) => x,
                        Err(KappaError::InvalidArgument(_)) => dn_id,
                        Err(e) if e == kappa_ds::renaming::undefined() => dn_id,
                        Err(e) => return Err(e),
                    };
                    if sigs.is_counter_agent(idx(cc, dn_id)?.node_type) {
                        // the value: the chain length plus the declared
                        // minimum (UB-150 fixed: OCaml printed the length)
                        let v = counter_value(cc, (dn_id, s), 0)?;
                        Site::Counter(v + counter_min(sigs, ag.node_type, id)?)
                    } else {
                        Site::Port(CcPort {
                            port_links: Links::Links(vec![((0, dn_id2 as i64), s as i64)]),
                            port_states,
                        })
                    }
                }
            };
            let site_name = sigs.site_of_id(ag.node_type, id)?.to_string();
            node_sites_all.push(user_graph::CcSite { site_name, site_type });
        }
        let node_sites = if keep_inverted_counters {
            node_sites_all
        } else {
            node_sites_all
                .into_iter()
                .filter(|s| !crate::signature::is_inverted_counter(&s.site_name))
                .collect()
        };
        line.push(Some(user_graph::CcNode {
            node_id: if raw { Some(ag.node_id_in_witness as i64) } else { None },
            node_type: sigs.agent_of_num(ag.node_type)?.to_string(),
            node_sites,
        }));
    }
    Ok(vec![line])
}
