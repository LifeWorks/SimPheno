//! Port of `Matching` (core/term/matching.ml): injections of the domain's
//! connected components into the graph (`Edges`), their reconstruction from
//! a root, the incremental "observables from an edge" exploration, and the
//! `Matching.Agent` places of compiled rules.
//!
//! Exact-port notes:
//! * The codomain set of a matching is a `SetMap` set merged with
//!   `disjoint_union`. OCaml's overlap detection there is shape-dependent
//!   (UB-18: a matching could be accepted although two of its CCs share an
//!   agent); [`Set::disjoint_union`] has the fix (`None` iff the CCs
//!   overlap), as the patched OCaml oracle (UB-18.patch).
//! * `observables_from_*` return the found `(cc, (root, type))` pairs as
//!   an OCaml list built by prepending: [`ObsAcc::obs`] stores them in
//!   *push* order, the OCaml list order is the reverse
//!   ([`ObsAcc::obs_in_list_order`]).

use crate::pattern::{self, DepSet, Env, Id};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_ds::map::Map;
use kappa_ds::renaming::Renaming;
use kappa_ds::set::Set;
use kappa_sitegraph::agent::{self, Agent as SAgent};
use kappa_sitegraph::edges::Edges;
use kappa_sitegraph::navigation::{self, Abstract, Arrow, Step};
use std::collections::BTreeSet;

/// `Matching.Agent.t`: `Existing (agent, cc_id)` or `Fresh (type, id)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    Existing(SAgent, usize),
    Fresh(usize, usize),
}

impl Place {
    /// `Matching.Agent.rename ~debug_mode id inj`
    pub fn rename(&self, debug_mode: bool, id: usize, inj: &Renaming) -> KResult<Place> {
        match self {
            Place::Existing((n_id, n_ty), id2) if *id2 == id => {
                Ok(Place::Existing((inj.apply(debug_mode, *n_id)?, *n_ty), *id2))
            }
            x => Ok(*x),
        }
    }

    pub fn get_type(&self) -> usize {
        match self {
            Place::Existing(n, _) => n.1,
            Place::Fresh(i, _) => *i,
        }
    }

    pub fn get_id(&self) -> usize {
        match self {
            Place::Existing(n, _) => n.0,
            Place::Fresh(_, i) => *i,
        }
    }

    pub fn is_fresh(&self) -> bool {
        matches!(self, Place::Fresh(..))
    }

    /// `Matching.Agent.concretize ~debug_mode (inj_nodes, inj_fresh)`
    pub fn concretize(&self, debug_mode: bool, inj_nodes: &Matching, inj_fresh: &Map<usize, usize>) -> KResult<SAgent> {
        match self {
            Place::Existing(n, id) => Ok((get(debug_mode, (*n, *id), inj_nodes)?, n.1)),
            Place::Fresh(ty, id) => match inj_fresh.find_option(id) {
                Some(x) => Ok((*x, *ty)),
                None => Err(KappaError::NotFound),
            },
        }
    }

    /// `Matching.Agent.to_yojson` (OCaml labels the fields of `Fresh (ty, id)`
    /// `"id"` then `"type"`, and the cc id of `Existing` `"type"`)
    pub fn to_yojson(&self) -> Json {
        match self {
            Place::Existing(n, ty) => Json::assoc(vec![(
                "Existing",
                Json::List(vec![
                    Json::assoc(vec![("agent", agent::to_json(n))]),
                    Json::assoc(vec![("type", Json::Int(*ty as i64))]),
                ]),
            )]),
            Place::Fresh(id, ty) => Json::assoc(vec![(
                "Fresh",
                Json::assoc(vec![("id", Json::Int(*id as i64)), ("type", Json::Int(*ty as i64))]),
            )]),
        }
    }

    /// `Matching.Agent.of_yojson`
    pub fn of_yojson(j: &Json) -> JResult<Place> {
        let nn = |x: &Json| match x {
            Json::Int(i) if *i >= 0 => Ok(*i as usize),
            x => Err(type_error("Invalid agent", x)),
        };
        if let Json::Assoc(l) = j {
            if let [(k, v)] = l.as_slice() {
                match (k.as_str(), v) {
                    ("Existing", Json::List(list)) => {
                        if let [Json::Assoc(a), Json::Assoc(t)] = list.as_slice() {
                            if let ([(ka, a)], [(kt, t)]) = (a.as_slice(), t.as_slice()) {
                                if ka == "agent" && kt == "type" && matches!(t, Json::Int(_)) {
                                    return Ok(Place::Existing(agent::of_json(a)?, nn(t)?));
                                }
                            }
                        }
                        return Err(type_error("Invalid agent", list.first().unwrap_or(&Json::Null)));
                    }
                    ("Fresh", Json::Assoc(a)) => {
                        if let [(ki, i), (kt, t)] = a.as_slice() {
                            if ki == "id" && kt == "type" {
                                return Ok(Place::Fresh(nn(i)?, nn(t)?));
                            }
                        }
                        return Err(type_error("Invalid agent", v));
                    }
                    _ => {}
                }
            }
        }
        Err(type_error("Invalid agent", j))
    }
}

// ---------------------------------------------------------------------------
// Matchings
// ---------------------------------------------------------------------------

/// `Matching.t`: per cc of the rule (its index), the renaming from the
/// cc's nodes to graph agents; and the union of their images.
#[derive(Debug, Clone, Default)]
pub struct Matching {
    pub map: Map<usize, Renaming>,
    pub co: Set<usize>,
}

impl Matching {
    /// `Matching.empty`
    pub fn empty() -> Matching {
        Matching { map: Map::empty(), co: Set::empty() }
    }

    /// `add_cc (inj, co) id r`
    pub fn add_cc(&self, id: usize, r: &Renaming) -> Option<Matching> {
        let c = r.image();
        Set::disjoint_union(&self.co, &c).map(|co| Matching { map: self.map.add(id, r.clone()), co })
    }
}

fn failure(s: impl Into<String>) -> KappaError {
    KappaError::Failure(s.into())
}

/// `reconstruct_renaming ~debug_mode domain graph cc_id root`
pub fn reconstruct_renaming(debug_mode: bool, domain: &Env, graph: &Edges, cc_id: Id, root: usize) -> KResult<Renaming> {
    let point = domain.get(cc_id)?;
    let Some((rids, rty)) = &point.roots else {
        return Err(failure("Matching.reconstruct cc error"));
    };
    let inj = Renaming::empty();
    let nav = pattern::reconstruction_navigation(&point.content);
    let injective = if nav.is_empty() {
        match rids.as_slice() {
            [rid] => inj.imperative_add(debug_mode, *rid, root)?,
            _ => false,
        }
    } else {
        let mut r = Some((root, *rty));
        let mut injective = true;
        for step in nav {
            injective = injective && navigation::imperative_edge_is_valid(debug_mode, r, &inj, graph, step)?;
            r = None;
        }
        injective
    };
    if injective {
        Ok(inj)
    } else {
        Err(failure(format!("Matching.reconstruct renaming error at root {root}")))
    }
}

/// `reconstruct ~debug_mode domain graph inj id cc_id root`
pub fn reconstruct(
    debug_mode: bool,
    domain: &Env,
    graph: &Edges,
    inj: &Matching,
    id: usize,
    cc_id: Id,
    root: usize,
) -> KResult<Option<Matching>> {
    let rename = reconstruct_renaming(debug_mode, domain, graph, cc_id, root)?;
    Ok(Set::disjoint_union(&rename.image(), &inj.co).map(|co| Matching { map: inj.map.add(id, rename), co }))
}

/// `is_root_of ~debug_mode domain graph root cc_id`
pub fn is_root_of(debug_mode: bool, domain: &Env, graph: &Edges, root: SAgent, cc_id: Id) -> KResult<bool> {
    let point = domain.get(cc_id)?;
    let nav = pattern::reconstruction_navigation(&point.content);
    if nav.is_empty() {
        return Ok(match &point.roots {
            Some((_, rty)) => root.1 == *rty,
            None => false,
        });
    }
    let inj = Renaming::empty();
    let mut r = Some(root);
    for step in nav {
        if !navigation::imperative_edge_is_valid(debug_mode, r, &inj, graph, step)? {
            return Ok(false);
        }
        r = None;
    }
    Ok(true)
}

/// `roots_of ~debug_mode domain graph cc`
pub fn roots_of(debug_mode: bool, domain: &Env, graph: &Edges, cc: Id) -> KResult<kappa_ds::int_collection::IntCollection> {
    graph.all_agents_where(|x| is_root_of(debug_mode, domain, graph, x, cc))
}

/// `get ~debug_mode ((node, _), id) matching`
pub fn get(debug_mode: bool, ((node, _), id): (SAgent, usize), t: &Matching) -> KResult<usize> {
    match t.map.find_option(&id) {
        Some(r) => r.apply(debug_mode, node),
        None => Renaming::empty().apply(debug_mode, node),
    }
}

/// `elements_with_types domain ccs matching`: per cc index, the graph agents
/// (in decreasing order of the cc's node ids, as OCaml's prepending fold).
pub fn elements_with_types(domain: &Env, ccs: &[Id], t: &Matching) -> KResult<Vec<Vec<SAgent>>> {
    let mut out: Vec<Vec<SAgent>> = vec![Vec::new(); t.map.size() as usize];
    let mut err = None;
    t.map.iter(&mut |id, map| {
        if err.is_some() {
            return;
        }
        let r = (|| -> KResult<Vec<SAgent>> {
            let mut acc = Vec::new();
            for (i, o) in map.to_list()? {
                let cc = *ccs.get(*id).ok_or_else(KappaError::index_out_of_bounds)?;
                let ty = pattern::find_ty(&domain.get(cc)?.content, i)?;
                acc.push((o, ty));
            }
            acc.reverse();
            Ok(acc)
        })();
        match r {
            Ok(v) => match out.get_mut(*id) {
                Some(slot) => *slot = v,
                None => err = Some(KappaError::index_out_of_bounds()),
            },
            Err(e) => err = Some(e),
        }
    });
    match err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// `Matching.cache`: the (cc, min binding) pairs already explored. Only
/// membership is observable.
pub type Cache = BTreeSet<(Id, Option<(usize, usize)>)>;

/// The accumulator of `observables_from_*`:
/// `((Pattern.id * (int * int)) list * Operator.DepSet.t) * cache`.
#[derive(Debug, Clone, Default)]
pub struct ObsAcc {
    /// found `(cc, (root, root type))`, in push order (the OCaml list is
    /// the reverse)
    pub obs: Vec<(Id, (usize, usize))>,
    pub deps: DepSet,
    pub cache: Cache,
}

impl ObsAcc {
    /// `(([], DepSet.empty), empty_cache)`
    pub fn empty() -> ObsAcc {
        ObsAcc::default()
    }

    /// The found pairs in OCaml list order (most recent first).
    pub fn obs_in_list_order(&self) -> impl Iterator<Item = &(Id, (usize, usize))> {
        self.obs.iter().rev()
    }
}

fn survive_nav(debug_mode: bool, inj: &Renaming, graph: &Edges, nav: &[Step<Abstract>]) -> KResult<Option<Renaming>> {
    let mut inj = inj.clone();
    for step in nav {
        match navigation::injection_for_one_more_edge(debug_mode, None, &inj, graph, step)? {
            None => return Ok(None),
            Some(i) => inj = i,
        }
    }
    Ok(Some(inj))
}

fn from_edge(
    debug_mode: bool,
    domain: &Env,
    graph: &Edges,
    acc: &mut ObsAcc,
    node: SAgent,
    site: usize,
    arrow: &Arrow<Abstract>,
) -> KResult<()> {
    let Some((pid, _, inj)) = domain.get_elementary(debug_mode, node, site, arrow)? else {
        return Ok(());
    };
    // `remains`: an OCaml list used as a stack (head = last element here)
    let mut remains: Vec<(Id, Renaming)> = vec![(pid, inj)];
    while let Some((pid, inj_point2graph)) = remains.pop() {
        let point = domain.get(pid)?;
        if let Some((ids, ty)) = &point.roots {
            // (fold over ids, DepSet.union): the union cannot fail
            let deps = Set::union(&acc.deps, &point.deps);
            for &id in ids {
                acc.obs.push((pid, (inj_point2graph.apply(debug_mode, id)?, *ty)));
            }
            acc.deps = deps;
        }
        // sons are folded left to right, each new one prepended to `remains`
        let mut new_heads = Vec::new();
        for son in &point.sons {
            if let Some(inj2) = survive_nav(debug_mode, &inj_point2graph, graph, &son.next)? {
                let rename = Renaming::compose(debug_mode, false, &son.inj, &inj2)?;
                let key = (son.dst, rename.min_elt()?);
                if acc.cache.insert(key) {
                    new_heads.push((son.dst, rename));
                }
            }
        }
        remains.extend(new_heads);
    }
    Ok(())
}

/// `observables_from_agent domain graph acc node`
pub fn observables_from_agent(domain: &Env, graph: &Edges, acc: &mut ObsAcc, node: SAgent) -> KResult<()> {
    if graph.is_agent(node)? {
        if let Some((cc, deps)) = domain.get_single_agent(node.1)? {
            let d = Set::union(&acc.deps, deps);
            acc.obs.push((*cc, node));
            acc.deps = d;
        }
    }
    Ok(())
}

/// `observables_from_free ~debug_mode domain graph acc node site`
pub fn observables_from_free(
    debug_mode: bool,
    domain: &Env,
    graph: &Edges,
    acc: &mut ObsAcc,
    node: SAgent,
    site: usize,
) -> KResult<()> {
    from_edge(debug_mode, domain, graph, acc, node, site, &Arrow::ToNothing)
}

/// `observables_from_internal ~debug_mode domain graph acc node site id`
pub fn observables_from_internal(
    debug_mode: bool,
    domain: &Env,
    graph: &Edges,
    acc: &mut ObsAcc,
    node: SAgent,
    site: usize,
    id: usize,
) -> KResult<()> {
    from_edge(debug_mode, domain, graph, acc, node, site, &Arrow::ToInternal(id))
}

/// `observables_from_link ~debug_mode domain graph acc n site n' site'`
#[allow(clippy::too_many_arguments)]
pub fn observables_from_link(
    debug_mode: bool,
    domain: &Env,
    graph: &Edges,
    acc: &mut ObsAcc,
    n: SAgent,
    site: usize,
    n2: SAgent,
    site2: usize,
) -> KResult<()> {
    from_edge(debug_mode, domain, graph, acc, n, site, &Arrow::ToNode((Abstract::Fresh(n2), site2)))
}
