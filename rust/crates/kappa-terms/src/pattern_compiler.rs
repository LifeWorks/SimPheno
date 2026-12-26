//! Port of `Pattern_compiler` (core/term/pattern_compiler.ml): from LKappa
//! rule mixtures to connected components, instantiation events and
//! transformations.
//!
//! **Branches own their port arrays (UB-15, fixed):** `find_implicit_infos`
//! rewrites port arrays (`LNK_TYPE` becomes `LNK_VALUE`, ...) and forks one
//! branch per contact-map partner of an `LNK_SOME` port. OCaml wrote into
//! the arrays of the agents not yet processed, which all the branches of an
//! earlier fork shared, so a later branch saw the first branch's
//! `LNK_VALUE` where there was an `LNK_TYPE`, added no implicit partner and
//! stopped with "Bug: Link N is problematic!" (`A(x[_]), B(y[s.C])` with
//! two partners of `A.x`). Each agent now starts from its own copy of its
//! ports (`aux_ags`, as `dev/oracle/known_diffs/UB-15.patch` does with
//! `Array.copy`), so every branch works on arrays that no other branch can
//! see; the branch order (and thus the mixture order) is unchanged.
//!
//! `lkappa_of_elementary_rule` (decompiling an elementary rule for the
//! printers) is at the end. The `compile_mode_on` debug print to stderr of
//! `connected_components_sum_of_ambiguous_rule` is on when
//! [`with_compile_mode`] is active (OCaml threads a `~compile_mode_on`
//! argument through every `Eval` function; it is the same for the whole
//! `Eval.compile` call, so a scoped flag is equivalent).

use crate::contact_map::ContactMap;
use crate::instantiation::{self, Action, BindingState, Event, Site, Test};
use crate::lkappa::{self, Link as L, RaPort, RuleAgent, RuleInternal, RuleMixture, Switching};
use crate::matching::Place;
use crate::pattern::{self, Cc, Id, PreEnv};
use crate::primitives::transformation::Transformation;
use crate::raw_mixture;
use kappa_ds::error::{assert_failure, KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_ds::operator::RevDep;
use kappa_sitegraph::signature::Signatures;
use std::collections::BTreeSet;
use std::rc::Rc;

type Tr = Transformation<Place>;

fn link_occurence_failure(key: i64, pos: &Loc) -> KappaError {
    KappaError::internal(
        format!("Bug: Link {key} is problematic! LKappa is either broken or unused! Please report."),
        pos,
    )
}

fn ports_from_contact_map(cm: &ContactMap, ty: usize, p: usize) -> KResult<&BTreeSet<(usize, usize)>> {
    Ok(&kappa_ds::error::get(kappa_ds::error::get(cm, ty)?, p)?.1)
}

fn dummy<T>(x: T) -> (T, Loc) {
    (x, Loc::dummy())
}

/// `(free_id, dst_info = (port, agent type), origin = (site, agent type), switch)`
pub type Todo = (i64, (usize, usize), (usize, usize), Switching);

#[derive(Clone)]
struct WAgent {
    ty: usize,
    erased: bool,
    ints: Vec<RuleInternal>,
    syntax: Option<(Vec<RaPort>, Vec<RuleInternal>)>,
    ports: Vec<RaPort>,
}

fn new_switch(s: Switching) -> Switching {
    match s {
        Switching::Maintained => Switching::Maintained,
        _ => Switching::Freed,
    }
}

type Previous = Vec<(Vec<WAgent>, Vec<Todo>)>;

/// `aux_ags`: with no agent left, the alternative `current` (kept in
/// mixture order, i.e. OCaml's `List.rev current`) is consed onto
/// `previous`; else [`aux_one`] on the next agent.
fn aux_ags(
    cm: &ContactMap,
    free_id: i64,
    mut previous: Previous,
    current: Vec<WAgent>,
    todos: Vec<Todo>,
    tail: &[WAgent],
) -> KResult<Previous> {
    match tail.split_first() {
        None => {
            previous.insert(0, (current, todos));
            Ok(previous)
        }
        // each branch of an `LNK_SOME` fork must see the unprocessed agents
        // unchanged: work on a copy of this agent's ports (UB-15)
        Some((ag, ag_tail)) => aux_one(cm, free_id, previous, current, todos, ag_tail, ag, ag.ports.clone(), 0),
    }
}

/// `aux_one`. OCaml's `aux_one` and `aux_ags` call each other in tail
/// position (one call per agent and per site); here that is a loop, so the
/// depth of the Rust stack does not grow with the number of agents (a
/// counter chain of 10^5 agents overflowed a 2 MB thread stack). Only the
/// `LNK_SOME` fork recurses (once per forking site).
#[allow(clippy::too_many_arguments)]
fn aux_one<'a>(
    cm: &ContactMap,
    mut free_id: i64,
    mut previous: Previous,
    mut current: Vec<WAgent>,
    mut todos: Vec<Todo>,
    mut ag_tail: &'a [WAgent],
    mut ag: &'a WAgent,
    mut ports: Vec<RaPort>,
    mut i: usize,
) -> KResult<Previous> {
    loop {
        let ty = ag.ty;
        if i == ports.len() {
            current.push(WAgent { ports, ..ag.clone() });
            // aux_ags, inline
            match ag_tail.split_first() {
                None => {
                    previous.insert(0, (current, todos));
                    return Ok(previous);
                }
                Some((next, rest)) => {
                    ag = next;
                    ag_tail = rest;
                    ports = next.ports.clone();
                    i = 0;
                    continue;
                }
            }
        }
        let ((link, pos), s) = ports[i].clone();
        match link {
            L::LnkType(p, a) => {
                ports[i] = (dummy(L::LnkValue(free_id, (p, a))), s);
                todos.insert(0, (free_id, (p, a), (i, ty), new_switch(s)));
                free_id += 1;
            }
            L::LnkSome => {
                let mut prev = previous;
                for &(a, p) in ports_from_contact_map(cm, ty, i)? {
                    let mut copy = ports.clone();
                    copy[i] = (dummy(L::LnkValue(free_id, (p, a))), s);
                    let mut todos2 = todos.clone();
                    todos2.insert(0, (free_id, (p, a), (i, ty), new_switch(s)));
                    prev = aux_one(
                        cm,
                        free_id + 1,
                        prev,
                        current.clone(),
                        todos2,
                        ag_tail,
                        ag,
                        copy,
                        i + 1,
                    )?;
                }
                return Ok(prev);
            }
            L::LnkValue(..) => {}
            L::LnkFree => match s {
                Switching::Maintained | Switching::Erased => {
                    if ports_from_contact_map(cm, ty, i)?.is_empty() {
                        ports[i] = ((L::LnkAny, pos), s);
                    }
                }
                Switching::Freed => return Err(KappaError::Failure("A free site cannot be freed".into())),
                Switching::Linked(_) => {}
            },
            L::LnkAny | L::AnyFree => {
                if s != Switching::Maintained && ports_from_contact_map(cm, ty, i)?.is_empty() && s == Switching::Freed {
                    ports[i] = ((L::LnkAny, pos), Switching::Maintained);
                }
            }
        }
        i += 1;
    }
}

fn materialize(a: &WAgent) -> RuleAgent {
    RuleAgent {
        ra_type: a.ty,
        ra_erased: a.erased,
        ra_ports: a.ports.clone(),
        ra_ints: a.ints.clone(),
        ra_syntax: a.syntax.clone(),
    }
}

/// `find_implicit_infos contact_map ags`
pub fn find_implicit_infos(cm: &ContactMap, ags: &[RuleAgent]) -> KResult<Vec<(RuleMixture, Vec<Todo>)>> {
    let w: Vec<WAgent> = ags
        .iter()
        .map(|a| WAgent {
            ty: a.ra_type,
            erased: a.ra_erased,
            ints: a.ra_ints.clone(),
            syntax: a.ra_syntax.clone(),
            ports: a.ra_ports.clone(),
        })
        .collect();
    let prev = aux_ags(cm, lkappa::max_link_id(ags) + 1, Vec::new(), Vec::new(), Vec::new(), &w)?;
    Ok(prev.iter().map(|(m, t)| (m.iter().map(materialize).collect(), t.clone())).collect())
}

type Work3 = (RuleMixture, Vec<Todo>, bool);

fn with_port(ag: &RuleAgent, i: usize, port: RaPort) -> RuleAgent {
    let mut ports = ag.ra_ports.clone();
    ports[i] = port;
    RuleAgent { ra_ports: ports, ..ag.clone() }
}

/// `List.rev_append prevs (ag :: ag_tail)`; `prevs` is OCaml's reversed
/// prefix, given here in mixture order.
fn rebuild(prevs: &[RuleAgent], ag: RuleAgent, ag_tail: &[RuleAgent]) -> RuleMixture {
    let mut m: RuleMixture = prevs.to_vec();
    m.push(ag);
    m.extend_from_slice(ag_tail);
    m
}

#[allow(clippy::too_many_arguments)]
fn complete_with_candidate(
    mut outs: Vec<Work3>,
    prevs: &[RuleAgent],
    ag: &RuleAgent,
    ag_tail: &[RuleAgent],
    id: i64,
    todo: &[Todo],
    p_id: usize,
    dst_info: (usize, usize),
    p_switch: Switching,
) -> KResult<Vec<Work3>> {
    let Some(((link, _), s)) = ag.ra_ports.get(p_id) else { return Ok(outs) };
    match link {
        L::LnkAny | L::AnyFree => {
            if *s == Switching::Maintained {
                let a = with_port(ag, p_id, (dummy(L::LnkValue(id, dst_info)), p_switch));
                outs.insert(0, (rebuild(prevs, a, ag_tail), todo.to_vec(), false));
            } else if *s == Switching::Erased && p_switch == Switching::Freed {
                let a = with_port(ag, p_id, (dummy(L::LnkValue(id, dst_info)), *s));
                outs.insert(0, (rebuild(prevs, a, ag_tail), todo.to_vec(), false));
            }
        }
        L::LnkValue(k, x) => {
            if *x == dst_info {
                let (yes, no): (Vec<Todo>, Vec<Todo>) = todo
                    .iter()
                    .partition(|(j, _, (p2, a2), sw2)| j == k && p_id == *p2 && *a2 == ag.ra_type && *sw2 == p_switch);
                match yes.len() {
                    0 => {}
                    1 => {
                        let a = with_port(ag, p_id, (dummy(L::LnkValue(id, *x)), *s));
                        outs.insert(0, (rebuild(prevs, a, ag_tail), no, false));
                    }
                    _ => return Err(pc_assert(174, 32)),
                }
            }
        }
        L::LnkType(..) | L::LnkFree | L::LnkSome => {}
    }
    Ok(outs)
}

fn new_agent_with_one_link(
    sigs: &Signatures,
    ty_id: usize,
    port: usize,
    link: i64,
    dst_info: (usize, usize),
    switch: Switching,
) -> KResult<RuleAgent> {
    let arity = sigs.arity(ty_id)?;
    let mut ports: Vec<RaPort> = vec![(dummy(L::LnkAny), Switching::Maintained); arity];
    *ports.get_mut(port).ok_or_else(KappaError::index_out_of_bounds)? = (dummy(L::LnkValue(link, dst_info)), switch);
    Ok(RuleAgent { ra_type: ty_id, ra_ports: ports, ra_ints: vec![RuleInternal::IAny; arity], ra_erased: false, ra_syntax: None })
}

#[allow(clippy::too_many_arguments)]
fn add_one_implicit_info(
    sigs: &Signatures,
    id: i64,
    info: ((usize, usize), (usize, usize), Switching),
    acc: &mut Vec<RuleAgent>,
    fresh_only: bool,
    out: Vec<Work3>,
    todo: &[Todo],
    list: &[RuleAgent],
) -> KResult<Vec<Work3>> {
    let ((port, ty_id), dst_info, s) = info;
    match list.split_first() {
        None => {
            let mut m: RuleMixture = acc.clone();
            m.push(new_agent_with_one_link(sigs, ty_id, port, id, dst_info, s)?);
            let mut out = out;
            out.insert(0, (m, todo.to_vec(), fresh_only));
            Ok(out)
        }
        Some((ag, ag_tail)) => {
            acc.push(ag.clone());
            let out_tail = add_one_implicit_info(sigs, id, info, acc, fresh_only, out, todo, ag_tail);
            acc.pop();
            let out_tail = out_tail?;
            if ty_id == ag.ra_type {
                complete_with_candidate(out_tail, acc, ag, ag_tail, id, todo, port, dst_info, s)
            } else {
                Ok(out_tail)
            }
        }
    }
}

/// `add_implicit_infos sigs l`: the rule mixtures and whether only fresh
/// agents were added.
pub fn add_implicit_infos(sigs: &Signatures, l: Vec<(RuleMixture, Vec<Todo>)>) -> KResult<Vec<(RuleMixture, bool)>> {
    let mut acc: Vec<(RuleMixture, bool)> = Vec::new();
    let mut work: Vec<Work3> = l.into_iter().map(|(a, b)| (a, b, true)).collect();
    while !work.is_empty() {
        let (m, todo, only_fresh) = work.remove(0);
        match todo.split_first() {
            None => acc.insert(0, (m, only_fresh)),
            Some(((id, info, dst_info, s), todo2)) => {
                let mut prefix = Vec::new();
                work = add_one_implicit_info(sigs, *id, (*info, *dst_info, *s), &mut prefix, only_fresh, work, todo2, &m)?;
            }
        }
    }
    Ok(acc)
}

fn is_linked_on_port(me: i64, i: i64, id: usize, ((l, _), _): &RaPort) -> bool {
    match l {
        L::LnkValue(j, _) if i == *j => id as i64 != me,
        _ => false,
    }
}

fn is_linked_on(i: i64, ag: &RuleAgent) -> bool {
    ag.ra_ports.iter().enumerate().any(|(k, p)| is_linked_on_port(-1, i, k, p))
}

type Transf = (Vec<Tr>, Vec<Tr>);
type LinksTransf = Map<i64, Site<Place>>;

fn define_full_transformation(
    (mut removed, mut added): Transf,
    links_transf: LinksTransf,
    place: Place,
    site: usize,
    cand: Tr,
    switch: Switching,
) -> (Transf, LinksTransf) {
    match switch {
        Switching::Freed => {
            removed.insert(0, cand);
            added.insert(0, Transformation::Freed((place, site)));
            ((removed, added), links_transf)
        }
        Switching::Maintained => ((removed, added), links_transf),
        Switching::Erased => {
            removed.insert(0, cand);
            ((removed, added), links_transf)
        }
        Switching::Linked(i) => match links_transf.find_option(&i).copied() {
            None => {
                let l = links_transf.add(i, (place, site));
                removed.insert(0, cand);
                ((removed, added), l)
            }
            Some(dst) => {
                let l = links_transf.remove(&i);
                removed.insert(0, cand);
                added.insert(0, Transformation::Linked((place, site), dst));
                ((removed, added), l)
            }
        },
    }
}

fn define_positive_transformation(
    (removed, mut added): Transf,
    links_transf: LinksTransf,
    place: Place,
    site: usize,
    switch: Switching,
) -> (Transf, LinksTransf) {
    match switch {
        Switching::Freed => {
            added.insert(0, Transformation::Freed((place, site)));
            ((removed, added), links_transf)
        }
        Switching::Erased | Switching::Maintained => ((removed, added), links_transf),
        Switching::Linked(i) => match links_transf.find_option(&i).copied() {
            None => ((removed, added), links_transf.add(i, (place, site))),
            Some(dst) => {
                added.insert(0, Transformation::Linked((place, site), dst));
                ((removed, added), links_transf.remove(&i))
            }
        },
    }
}

fn add_instantiation_free(actions: &mut Vec<Action<Place>>, pl: Place, s: usize, sw: Switching) {
    if sw == Switching::Freed {
        actions.insert(0, Action::Free((pl, s)));
    }
}

fn add_side_site(
    side: &mut Vec<(Site<Place>, BindingState<Place>)>,
    bt: BindingState<Place>,
    pl: Place,
    s: usize,
    sw: Switching,
) {
    if sw != Switching::Maintained {
        side.insert(0, ((pl, s), bt));
    }
}

fn add_freed_side_effect(side: &mut Vec<Site<Place>>, pl: Place, s: usize, ((l, _), sw): &RaPort) {
    if matches!(l, L::LnkValue(..)) && *sw == Switching::Freed {
        side.insert(0, (pl, s));
    }
}

#[allow(clippy::type_complexity)]
fn make_instantiation(
    place: Place,
    links: &Map<i64, Test<Place>>,
    event: Event<Place>,
    cur_rev: &mut Vec<Test<Place>>,
    ref_ports: &[RaPort],
    is_erased: bool,
    syntax: &Option<(Vec<RaPort>, Vec<RuleInternal>)>,
) -> KResult<Event<Place>> {
    match syntax {
        None => {
            let mut e = event;
            for site_id in (0..ref_ports.len()).rev() {
                add_freed_side_effect(&mut e.side_effects_dst, place, site_id, &ref_ports[site_id]);
            }
            Ok(e)
        }
        Some((ports, ints)) => {
            let mut e = event;
            // the head of `e.tests` (the tests of the CC being built) is
            // kept out of `e.tests`, reversed, in `cur_rev` by
            // `add_agents_in_cc`: pushing = OCaml's cons, linear on big
            // species instead of quadratic `insert(0, _)`
            if e.tests.is_empty() {
                return Err(pc_assert(322, 12));
            }
            let tests = cur_rev;
            tests.push(Test::IsHere(place));
            if is_erased {
                e.actions.insert(0, Action::Remove(place));
            }
            let mut links = links.clone();
            for (site_id, ((l, _), s)) in ports.iter().enumerate() {
                match *kappa_ds::error::get(ints, site_id)? {
                    RuleInternal::IAny | RuleInternal::IAnyErased => {}
                    RuleInternal::IAnyChanged(j) => e.actions.insert(0, Action::ModInternal((place, site_id), j)),
                    RuleInternal::IValChanged(i, j) => {
                        tests.push(Test::HasInternal((place, site_id), i));
                        if i != j {
                            e.actions.insert(0, Action::ModInternal((place, site_id), j));
                        }
                    }
                    RuleInternal::IValErased(i) => tests.push(Test::HasInternal((place, site_id), i)),
                }
                let s = *s;
                match l {
                    L::LnkAny | L::AnyFree => {
                        if s == Switching::Maintained {
                            let rp = kappa_ds::error::get(ref_ports, site_id)?;
                            add_freed_side_effect(&mut e.side_effects_dst, place, site_id, rp);
                        }
                        add_instantiation_free(&mut e.actions, place, site_id, s);
                        add_side_site(&mut e.side_effects_src, BindingState::Any, place, site_id, s);
                    }
                    L::LnkFree => {
                        tests.push(Test::IsFree((place, site_id)));
                        add_instantiation_free(&mut e.actions, place, site_id, s);
                    }
                    L::LnkSome => {
                        tests.push(Test::IsBound((place, site_id)));
                        add_instantiation_free(&mut e.actions, place, site_id, s);
                        add_side_site(&mut e.side_effects_src, BindingState::Bound, place, site_id, s);
                    }
                    L::LnkType(b, a) => {
                        tests.push(Test::HasBindingType((place, site_id), (*a, *b)));
                        add_instantiation_free(&mut e.actions, place, site_id, s);
                        add_side_site(&mut e.side_effects_src, BindingState::BoundType((*a, *b)), place, site_id, s);
                    }
                    L::LnkValue(i, _) => {
                        if let Some(x) = links.find_option(i).copied() {
                            tests.push(x);
                            links = links.remove(i);
                        }
                        add_instantiation_free(&mut e.actions, place, site_id, s);
                    }
                }
            }
            Ok(e)
        }
    }
}

struct CcBuild {
    wk: pattern::Work,
    transf: Transf,
    links_transf: LinksTransf,
    event: Event<Place>,
    remains: Vec<RuleAgent>,
}

/// `add_agents_in_cc`: builds one CC starting from `todo` (the first agent).
fn add_agents_in_cc(
    id: usize,
    mut wk: pattern::Work,
    transf: Transf,
    links_transf: LinksTransf,
    event: Event<Place>,
    remains: Vec<RuleAgent>,
    todo: Vec<RuleAgent>,
) -> KResult<CcBuild> {
    let mut r_l: Map<i64, (usize, usize, usize)> = Map::empty(); // link -> (node id, node type, site)
    let (mut transf, mut l_t, mut event, mut re, mut acc) = (transf, links_transf, event, remains, todo);
    // the head of event.tests, reversed (see make_instantiation); a
    // placeholder stays at index 0 so that `e.tests` is not empty
    let mut cur_rev: Vec<Test<Place>> = match event.tests.first_mut() {
        Some(h) => {
            let mut v = std::mem::take(h);
            v.reverse();
            v
        }
        None => Vec::new(),
    };
    loop {
        if acc.is_empty() {
            if let Some((key, _)) = r_l.root() {
                return Err(link_occurence_failure(*key, &Loc::dummy()));
            }
            if let Some(h) = event.tests.first_mut() {
                cur_rev.reverse();
                *h = cur_rev;
            }
            return Ok(CcBuild { wk, transf, links_transf: l_t, event, remains: re });
        }
        let ag = acc.remove(0);
        let node = wk.new_node(ag.ra_type)?;
        let place = Place::Existing(node, id);
        if ag.ra_erased {
            transf.0.insert(0, Transformation::Agent(place));
        }
        let mut c_l: Map<i64, Test<Place>> = Map::empty();
        for site_id in 0..ag.ra_ports.len() {
            let neg = Transformation::NegativeInternalized((place, site_id));
            match *kappa_ds::error::get(&ag.ra_ints, site_id)? {
                RuleInternal::IAny => {}
                RuleInternal::IAnyErased => transf.0.insert(0, neg),
                RuleInternal::IAnyChanged(j) => {
                    transf.0.insert(0, neg);
                    transf.1.insert(0, Transformation::PositiveInternalized(place, site_id, j));
                }
                RuleInternal::IValChanged(i, j) => {
                    wk.new_internal_state((node, site_id), i)?;
                    if i != j {
                        transf.0.insert(0, neg);
                        transf.1.insert(0, Transformation::PositiveInternalized(place, site_id, j));
                    }
                }
                RuleInternal::IValErased(i) => {
                    wk.new_internal_state((node, site_id), i)?;
                    transf.0.insert(0, neg);
                }
            }
            let ((link, pos), s) = ag.ra_ports[site_id].clone();
            match link {
                L::LnkAny | L::AnyFree => {
                    let cand = Transformation::NegativeWhatEver((place, site_id));
                    (transf, l_t) = define_full_transformation(transf, l_t, place, site_id, cand, s);
                }
                L::LnkFree => {
                    wk.new_free((node, site_id))?;
                    let cand = Transformation::Freed((place, site_id));
                    (transf, l_t) = define_full_transformation(transf, l_t, place, site_id, cand, s);
                }
                L::LnkSome | L::LnkType(..) => {
                    return Err(KappaError::internal(
                        "Try to create the connected components of an ambiguous mixture.",
                        &Loc::dummy(),
                    ))
                }
                L::LnkValue(i, _) => match r_l.find_option(&i).copied() {
                    Some((n2, t2, s2)) => {
                        let dst_place = (Place::Existing((n2, t2), id), s2);
                        wk.new_link((node, site_id), ((n2, t2), s2))?;
                        c_l = c_l.add(i, Test::IsBoundTo((place, site_id), dst_place));
                        let cand = Transformation::Linked((place, site_id), dst_place);
                        (transf, l_t) = define_full_transformation(transf, l_t, place, site_id, cand, s);
                        r_l = r_l.remove(&i);
                    }
                    None => {
                        // Tools.array_filter: indices in decreasing order
                        let mut same: Vec<usize> = ag
                            .ra_ports
                            .iter()
                            .enumerate()
                            .filter(|(k, p)| is_linked_on_port(site_id as i64, i, *k, p))
                            .map(|(k, _)| k)
                            .collect();
                        same.reverse();
                        let no_other = |l: &[RuleAgent]| l.iter().all(|x| !is_linked_on(i, x));
                        if same.len() == 1 && no_other(&acc) && no_other(&re) {
                            let site2 = same[0];
                            if site2 > site_id {
                                wk.new_link((node, site_id), (node, site2))?;
                                let cand = Transformation::Linked((place, site_id), (place, site2));
                                (transf, l_t) = define_full_transformation(transf, l_t, place, site_id, cand, s);
                            } else {
                                (transf, l_t) = define_positive_transformation(transf, l_t, place, site_id, s);
                            }
                            c_l = c_l.add(i, Test::IsBoundTo((place, site_id), (place, site2)));
                        } else if !same.is_empty() {
                            return Err(link_occurence_failure(i, &pos));
                        } else {
                            r_l = r_l.add(i, (node.0, node.1, site_id));
                            (transf, l_t) = define_positive_transformation(transf, l_t, place, site_id, s);
                            // moved, not cloned (`re` is replaced or the build fails)
                            let (yes, no): (Vec<RuleAgent>, Vec<RuleAgent>) =
                                std::mem::take(&mut re).into_iter().partition(|x| is_linked_on(i, x));
                            match yes.len() {
                                0 => {
                                    if acc.iter().filter(|x| is_linked_on(i, x)).count() == 1 {
                                        re = no;
                                    } else {
                                        return Err(link_occurence_failure(i, &pos));
                                    }
                                }
                                1 if no_other(&acc) => {
                                    re = no;
                                    acc.extend(yes);
                                    acc.rotate_right(1);
                                }
                                _ => return Err(link_occurence_failure(i, &pos)),
                            }
                        }
                    }
                },
            }
        }
        event = make_instantiation(place, &c_l, event, &mut cur_rev, &ag.ra_ports, ag.ra_erased, &ag.ra_syntax)?;
    }
}

#[allow(clippy::type_complexity)]
fn complete_with_creation(
    (removed, added): Transf,
    links_transf: LinksTransf,
    actions: Vec<Action<Place>>,
    created: &[raw_mixture::Agent],
) -> KResult<(Vec<Action<Place>>, Transf)> {
    // OCaml prepends to lists; the `*_rev` vectors hold them head last
    // (pushing = prepending) to stay linear on big initial mixtures.
    let mut create_rev: Vec<Action<Place>> = Vec::new();
    let mut actions_rev: Vec<Action<Place>> = actions;
    actions_rev.reverse();
    let mut added_rev = added;
    added_rev.reverse();
    let mut l_t = links_transf;
    for (fresh, ag) in created.iter().enumerate() {
        let place = Place::Fresh(ag.a_type, fresh);
        added_rev.push(Transformation::Agent(place));
        let mut intf: Vec<(usize, Option<usize>)> = Vec::new();
        for site_id in 0..ag.a_ports.len() {
            let point = match *kappa_ds::error::get(&ag.a_ints, site_id)? {
                None => (site_id, None),
                Some(i) => {
                    added_rev.push(Transformation::PositiveInternalized(place, site_id, i));
                    actions_rev.push(Action::ModInternal((place, site_id), i));
                    (site_id, Some(i))
                }
            };
            match ag.a_ports[site_id] {
                raw_mixture::Link::Free => {
                    added_rev.push(Transformation::Freed((place, site_id)));
                    actions_rev.push(Action::Free((place, site_id)));
                }
                raw_mixture::Link::Val(i) => match l_t.pop(&i) {
                    (Some(dst), l2) => {
                        added_rev.push(Transformation::Linked((place, site_id), dst));
                        actions_rev.push(Action::BindTo(dst, (place, site_id)));
                        actions_rev.push(Action::BindTo((place, site_id), dst));
                        l_t = l2;
                    }
                    (None, l2) => l_t = l2.add(i, (place, site_id)),
                },
            }
            intf.push(point);
        }
        create_rev.push(Action::Create(place, intf));
    }
    if let Some((i, _)) = l_t.root() {
        return Err(link_occurence_failure(*i, &Loc::dummy()));
    }
    // List.rev_append actions create_actions
    let mut out: Vec<Action<Place>> = actions_rev;
    out.extend(create_rev.into_iter().rev());
    let mut removed = removed;
    removed.reverse();
    Ok((out, (removed, added_rev)))
}

fn incr_origin(o: RevDep) -> RevDep {
    match o {
        RevDep::Rule(i) => RevDep::Rule(i + 1),
        x => x,
    }
}

/// One element of the result of `connected_components_of_mixture`:
/// `((origin, ccs, event, (removed, added)), fresh_only)`.
#[derive(Debug, Clone)]
pub struct CompiledMixture {
    pub origin: Option<RevDep>,
    pub ccs: Vec<(Id, Rc<Cc>)>,
    pub event: Event<Place>,
    pub removed: Vec<Tr>,
    pub added: Vec<Tr>,
    pub fresh_only: bool,
}

/// `connected_components_of_mixture ~debug_mode created (mix, b) (env, origin)`
pub fn connected_components_of_mixture(
    debug_mode: bool,
    created: &[raw_mixture::Agent],
    (mix, fresh_only): (RuleMixture, bool),
    env: PreEnv,
    origin: Option<RevDep>,
) -> KResult<(CompiledMixture, PreEnv, Option<RevDep>)> {
    let mut env = env;
    let mut transf: Transf = (Vec::new(), Vec::new());
    let mut event: Event<Place> = instantiation::empty_event();
    let mut l_t: LinksTransf = Map::empty();
    let mut acc: Vec<(Id, Rc<Cc>)> = Vec::new();
    let mut id = 0usize;
    let mut remains = mix;
    while !remains.is_empty() {
        let h = remains.remove(0);
        let wk = pattern::begin_new(&env)?;
        event.tests.insert(0, Vec::new());
        let b = add_agents_in_cc(id, wk, transf, l_t, event, remains, vec![h])?;
        let (env2, inj, cc, cc_id) = b.wk.finish_new(debug_mode, origin)?;
        let ren = |t: &Tr| t.rename(debug_mode, id, &inj);
        let added = b.transf.1.iter().map(ren).collect::<KResult<Vec<_>>>()?;
        let removed = b.transf.0.iter().map(ren).collect::<KResult<Vec<_>>>()?;
        event = instantiation::rename_abstract_event(debug_mode, id, &inj, &b.event)?;
        let mut err = None;
        l_t = b.links_transf.map(&mut |&(p, s): &Site<Place>| match p.rename(debug_mode, id, &inj) {
            Ok(p2) => (p2, s),
            Err(e) => {
                err.get_or_insert(e);
                (p, s)
            }
        });
        if let Some(e) = err {
            return Err(e);
        }
        transf = (removed, added);
        env = env2;
        acc.push((cc_id, cc));
        id += 1;
        remains = b.remains;
    }
    let (removed, added) = transf;
    let mut actions = event.actions.clone();
    for t in &added {
        if let Transformation::Linked(x, y) = t {
            if x.0.is_fresh() || y.0.is_fresh() {
                actions.insert(0, Action::BindTo(*x, *y));
            } else {
                actions.insert(0, Action::Bind(*x, *y));
            }
        }
    }
    let rr: Vec<Tr> = removed.into_iter().rev().collect();
    let ra: Vec<Tr> = added.into_iter().rev().collect();
    let (actions2, (removed2, added2)) = complete_with_creation((rr, ra), l_t, actions, created)?;
    event.actions = actions2;
    Ok((
        CompiledMixture { origin, ccs: acc, event, removed: removed2, added: added2, fresh_only },
        env,
        origin.map(incr_origin),
    ))
}

/// `rule_mixtures_of_ambiguous_rule contact_map sigs precomp_mixs`
pub fn rule_mixtures_of_ambiguous_rule(
    contact_map: &ContactMap,
    sigs: &Signatures,
    precomp_mixs: &[RuleAgent],
) -> KResult<Vec<(RuleMixture, bool)>> {
    let copy: Vec<RuleAgent> = precomp_mixs.iter().map(lkappa::copy_rule_agent).collect();
    add_implicit_infos(sigs, find_implicit_infos(contact_map, &copy)?)
}

thread_local! {
    static COMPILE_MODE_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn compile_mode_on() -> bool {
    COMPILE_MODE_ON.with(|c| c.get())
}

/// Run `f` with OCaml's `~compile_mode_on` set to `on` (restored after).
pub fn with_compile_mode<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let old = COMPILE_MODE_ON.with(|c| c.replace(on));
    let r = f();
    COMPILE_MODE_ON.with(|c| c.set(old));
    r
}

/// The `compile_mode_on` print of `connected_components_sum_of_ambiguous_rule`
/// (`Format.eprintf "@[<v>_____(%i)@,%a@]@."`), on `Format.err_formatter`.
/// An exception raised by the printers leaves the partial output in the
/// formatter (OCaml prints it with the next flush of stderr).
fn print_ambiguous_rule(
    debug_mode: bool,
    env: &PreEnv,
    all_mixs: &[(RuleMixture, bool)],
    created: &[raw_mixture::Agent],
) -> KResult<()> {
    let sigs = env.sigs().clone();
    let ci = env.counters_info().clone();
    let rev_created: Vec<raw_mixture::Agent> = created.iter().rev().cloned().collect();
    ocaml_compat::stdio::with_err(|f| -> KResult<()> {
        f.open_box_gen(0, ocaml_compat::format::BoxType::VBox);
        f.print_string(format!("_____({})", all_mixs.len()));
        f.print_cut();
        for (k, (x, _)) in all_mixs.iter().enumerate() {
            if k > 0 {
                f.print_cut();
            }
            f.open_box(0);
            lkappa::print_rule_mixture(f, debug_mode, &sigs, &ci, true, created, x)?;
            raw_mixture::print(f, debug_mode, true, !x.is_empty(), Some(&sigs), Some(&ci), &rev_created)?;
            f.close_box();
        }
        f.close_box();
        f.print_newline();
        Ok(())
    })
}

/// `connected_components_sum_of_ambiguous_rule ~debug_mode ~compile_mode_on
/// contact_map env ?origin precomp_mixs created`. The mixtures are compiled
/// from the **last** one (`List_util.fold_right_map`), results in order.
pub fn connected_components_sum_of_ambiguous_rule(
    debug_mode: bool,
    contact_map: &ContactMap,
    env: PreEnv,
    origin: Option<RevDep>,
    precomp_mixs: &[RuleAgent],
    created: &[raw_mixture::Agent],
) -> KResult<(Vec<CompiledMixture>, PreEnv, Option<RevDep>)> {
    let all_mixs = rule_mixtures_of_ambiguous_rule(contact_map, env.sigs(), precomp_mixs)?;
    if compile_mode_on() {
        print_ambiguous_rule(debug_mode, &env, &all_mixs, created)?;
    }
    let (mut env, mut origin) = (env, origin);
    let mut out = Vec::with_capacity(all_mixs.len());
    for m in all_mixs.into_iter().rev() {
        let (r, e, o) = connected_components_of_mixture(debug_mode, created, m, env, origin)?;
        out.push(r);
        env = e;
        origin = o;
    }
    out.reverse();
    Ok((out, env, origin))
}

/// `connected_components_sum_of_ambiguous_mixture ~debug_mode
/// ~compile_mode_on contact_map env ?origin mix`: for each disambiguated
/// mixture (**reversed** order), its CCs and tests.
#[allow(clippy::type_complexity)]
pub fn connected_components_sum_of_ambiguous_mixture(
    debug_mode: bool,
    contact_map: &ContactMap,
    env: PreEnv,
    origin: Option<RevDep>,
    mix: &[RuleAgent],
) -> KResult<(PreEnv, Vec<(Vec<(Id, Rc<Cc>)>, Vec<Vec<Test<Place>>>)>)> {
    let (rules, env, _) = connected_components_sum_of_ambiguous_rule(debug_mode, contact_map, env, origin, mix, &[])?;
    let mut out = Vec::with_capacity(rules.len());
    for r in rules.into_iter().rev() {
        if !r.removed.is_empty() || !r.added.is_empty() {
            // e.g. `|C(c{u})-|`: an observable that deletes an agent
            return Err(kappa_ds::error::ocaml_assert_failure("core/term/pattern_compiler.ml", 741, 15, 21));
        }
        out.push((r.ccs, r.event.tests));
    }
    Ok((env, out))
}

// ---------------------------------------------------------------------------
// `lkappa_of_elementary_rule` (decompilation, used by the printers)
// ---------------------------------------------------------------------------

type AgentMap = std::collections::BTreeMap<usize, RuleAgent>;

/// `aux_lkappa_of_pattern free_id p`: the agents of `p` by node id, and the
/// next free link id. The ports of an agent are shared with the map (OCaml
/// mutates the record's arrays), so every write goes through the map.
fn aux_lkappa_of_pattern(free_id: i64, p: &Cc) -> KResult<(AgentMap, i64)> {
    let mut acc = AgentMap::new();
    let mut free_id = free_id;
    let mut known_src: std::collections::BTreeMap<(usize, usize), (i64, (usize, usize))> =
        std::collections::BTreeMap::new();
    #[allow(clippy::type_complexity)]
    let mut nodes: Vec<(usize, usize, Vec<(pattern::Link, i64)>)> = Vec::new();
    pattern::fold_by_type(p, (), |pos, agent_type, intf, ()| nodes.push((pos, agent_type, intf.to_vec())));
    for (pos, agent_type, intf) in nodes {
        let out = RuleAgent {
            ra_type: agent_type,
            ra_erased: false,
            ra_syntax: None,
            ra_ports: vec![((L::LnkAny, Loc::dummy()), Switching::Maintained); intf.len()],
            ra_ints: vec![RuleInternal::IAny; intf.len()],
        };
        acc.insert(pos, out);
        for (site, (link, int)) in intf.iter().enumerate() {
            if *int != -1 {
                let a = acc.get_mut(&pos).ok_or_else(|| assert_failure("term/pattern_compiler.ml", 765))?;
                a.ra_ints[site] = RuleInternal::IValChanged(*int as usize, *int as usize);
            }
            match link {
                pattern::Link::UnSpec => {}
                pattern::Link::Free => {
                    let a = acc.get_mut(&pos).ok_or_else(|| assert_failure("term/pattern_compiler.ml", 770))?;
                    a.ra_ports[site] = ((L::LnkFree, Loc::dummy()), Switching::Maintained);
                }
                pattern::Link::Link(dst_a, dst_s) => {
                    let src_info = (site, agent_type);
                    match known_src.get(&(*dst_a, *dst_s)).copied() {
                        Some((id, dst_info)) => {
                            let a = acc.get_mut(&pos).ok_or_else(|| assert_failure("term/pattern_compiler.ml", 780))?;
                            a.ra_ports[site] = ((L::LnkValue(id, dst_info), Loc::dummy()), Switching::Maintained);
                            // `IntMap.find_default out dst_a acc'`: `out` is
                            // the agent at `pos`
                            let key = if acc.contains_key(dst_a) { *dst_a } else { pos };
                            let d = acc.get_mut(&key).ok_or_else(|| assert_failure("term/pattern_compiler.ml", 785))?;
                            let slot = d.ra_ports.get_mut(*dst_s).ok_or_else(KappaError::index_out_of_bounds)?;
                            *slot = ((L::LnkValue(id, src_info), Loc::dummy()), Switching::Maintained);
                        }
                        None => {
                            known_src.insert((pos, site), (free_id, src_info));
                            free_id += 1;
                        }
                    }
                }
            }
        }
    }
    Ok((acc, free_id))
}

/// An `assert` of `core/term/pattern_compiler.ml` at `line`, `col` (of
/// the `assert` keyword)
fn pc_assert(line: u32, col: u32) -> KappaError {
    kappa_ds::error::ocaml_assert_failure("core/term/pattern_compiler.ml", line, col, col + 6)
}

/// `match Mods.IntMap.find_option id mixs.(cc_id) with None -> assert
/// false` (at `line`)
fn mix_agent(mixs: &mut [AgentMap], id: usize, cc_id: usize, line: u32) -> KResult<&mut RuleAgent> {
    mixs.get_mut(cc_id)
        .ok_or_else(KappaError::index_out_of_bounds)?
        .get_mut(&id)
        .ok_or_else(|| pc_assert(line, 20))
}

/// `assert (edit = LKappa.Maintained)` at `line`, then `Linked fid`
fn set_linked(a: &mut RuleAgent, s: usize, fid: i64, line: u32) -> KResult<()> {
    let p = a.ra_ports.get_mut(s).ok_or_else(KappaError::index_out_of_bounds)?;
    if p.1 != Switching::Maintained {
        return Err(pc_assert(line, 21));
    }
    p.1 = Switching::Linked(fid);
    Ok(())
}

type FreshMap = std::collections::BTreeMap<usize, raw_mixture::Agent>;

/// `match Mods.IntMap.find_option id fr with None -> assert false` (at
/// `line`)
fn set_fresh_port(fr: &mut FreshMap, id: usize, s: usize, fid: i64, line: u32) -> KResult<()> {
    let a = fr.get_mut(&id).ok_or_else(|| pc_assert(line, 20))?;
    let p = a.a_ports.get_mut(s).ok_or_else(KappaError::index_out_of_bounds)?;
    *p = raw_mixture::Link::Val(fid);
    Ok(())
}

/// `register_positive_transformations sigs mixs free_id transfs`
fn register_positive_transformations(
    sigs: &Signatures,
    mixs: &mut [AgentMap],
    free_id: i64,
    transfs: &[Tr],
) -> KResult<FreshMap> {
    let mut fid = free_id;
    let mut fr = FreshMap::new();
    for t in transfs {
        match t {
            Tr::NegativeWhatEver(_) | Tr::NegativeInternalized(_) | Tr::Agent(Place::Existing(..)) => {
                return Err(pc_assert(806, 8))
            }
            Tr::Agent(Place::Fresh(a_type, id)) => {
                let si = sigs.arity(*a_type)?;
                fr.insert(
                    *id,
                    raw_mixture::Agent { a_type: *a_type, a_ports: vec![raw_mixture::Link::Free; si], a_ints: vec![None; si] },
                );
            }
            Tr::PositiveInternalized(Place::Existing((id, _), cc_id), s, i) => {
                let a = mix_agent(mixs, *id, *cc_id, 821)?;
                let x = a.ra_ints.get_mut(*s).ok_or_else(KappaError::index_out_of_bounds)?;
                match *x {
                    RuleInternal::IAnyChanged(_) | RuleInternal::IAnyErased | RuleInternal::IValErased(_) => {
                        return Err(pc_assert(826, 14))
                    }
                    RuleInternal::IValChanged(j, k) => {
                        if j != k {
                            return Err(pc_assert(828, 23));
                        }
                        *x = RuleInternal::IValChanged(j, *i);
                    }
                    RuleInternal::IAny => *x = RuleInternal::IAnyChanged(*i),
                }
            }
            Tr::PositiveInternalized(Place::Fresh(_, id), s, i) => {
                if let Some(a) = fr.get_mut(id) {
                    let x = a.a_ints.get_mut(*s).ok_or_else(KappaError::index_out_of_bounds)?;
                    *x = Some(*i);
                }
            }
            Tr::Freed((Place::Fresh(..), _)) => {}
            Tr::Freed((Place::Existing((id, _), cc_id), s)) => {
                let a = mix_agent(mixs, *id, *cc_id, 850)?;
                let p = a.ra_ports.get_mut(*s).ok_or_else(KappaError::index_out_of_bounds)?;
                if p.1 != Switching::Maintained {
                    return Err(pc_assert(848, 21));
                }
                p.1 = Switching::Freed;
            }
            Tr::Linked((Place::Existing((id1, _), cc1), s1), (Place::Existing((id2, _), cc2), s2)) => {
                set_linked(mix_agent(mixs, *id1, *cc1, 862)?, *s1, fid, 860)?;
                set_linked(mix_agent(mixs, *id2, *cc2, 870)?, *s2, fid, 868)?;
                fid += 1;
            }
            Tr::Linked((Place::Fresh(_, id), s1), (Place::Existing((eid, _), cc_id), s2))
            | Tr::Linked((Place::Existing((eid, _), cc_id), s2), (Place::Fresh(_, id), s1)) => {
                set_fresh_port(&mut fr, *id, *s1, fid, 882)?;
                set_linked(mix_agent(mixs, *eid, *cc_id, 890)?, *s2, fid, 888)?;
                fid += 1;
            }
            Tr::Linked((Place::Fresh(_, id1), s1), (Place::Fresh(_, id2), s2)) => {
                set_fresh_port(&mut fr, *id1, *s1, fid, 899)?;
                set_fresh_port(&mut fr, *id2, *s2, fid, 904)?;
                fid += 1;
            }
        }
    }
    Ok(fr)
}

/// `add_negative_transformations sigs mixs transfs`
fn add_negative_transformations(sigs: &Signatures, mixs: &mut [AgentMap], transfs: &[Tr]) -> KResult<()> {
    for t in transfs {
        match t {
            Tr::Agent(Place::Fresh(..))
            | Tr::NegativeInternalized((Place::Fresh(..), _))
            | Tr::PositiveInternalized(..)
            | Tr::Linked((Place::Fresh(..), _), _)
            | Tr::Linked(_, (Place::Fresh(..), _))
            | Tr::Freed((Place::Fresh(..), _)) => return Err(pc_assert(921, 8)),
            Tr::NegativeWhatEver(_)
            | Tr::NegativeInternalized((Place::Existing(..), _))
            | Tr::Linked((Place::Existing(..), _), (Place::Existing(..), _))
            | Tr::Freed((Place::Existing(..), _)) => {}
            Tr::Agent(Place::Existing((id, _), cc_id)) => {
                let ag = mix_agent(mixs, *id, *cc_id, 933)?;
                let e = lkappa::agent_to_erased(sigs, ag)?;
                *ag = e;
            }
        }
    }
    Ok(())
}

/// `lkappa_of_elementary_rule sigs domain r`: `(r_mix, r_created)`.
pub fn lkappa_of_elementary_rule(
    sigs: &Signatures,
    domain: &pattern::Env,
    r: &crate::primitives::ElementaryRule,
) -> KResult<(RuleMixture, raw_mixture::RawMixture)> {
    let mut mixs: Vec<AgentMap> = vec![AgentMap::new(); r.connected_components.len()];
    let mut free_id = 1;
    for (cc_id, cc) in r.connected_components.iter().enumerate() {
        let p = domain.get(*cc)?;
        let (out, f2) = aux_lkappa_of_pattern(free_id, &p.content)?;
        mixs[cc_id] = out;
        free_id = f2;
    }
    let news = register_positive_transformations(sigs, &mut mixs, free_id, &r.inserted)?;
    add_negative_transformations(sigs, &mut mixs, &r.removed)?;
    let r_mix: RuleMixture = mixs.into_iter().flat_map(|m| m.into_values()).collect();
    let r_created: raw_mixture::RawMixture = news.into_values().collect();
    Ok((r_mix, r_created))
}
