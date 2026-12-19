//! Port of core/symmetries/pattern_group_action.ml: normal forms of
//! species and equivalence classes of patterns under the symmetries.

use crate::dyn_array::DynArray;
use crate::lkappa_auto::{self, LCache};
use crate::lkappa_group_action::{self, GetPartition};
use crate::patterns_extra;
use crate::symmetries_sig::SitePartition;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_params::remanent_parameters_sig::{Parameters, RateConvention};
use kappa_terms::model::Model;
use kappa_terms::pattern::{Cc, Id, PreEnv};
use kappa_terms::raw_mixture::{Agent as RawAgent, Internal, Link as RawLink};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

/// `int Symmetries_sig.site_partition array`
pub type Symmetries = [SitePartition<usize>];

type Which = fn(&SitePartition<usize>) -> &Vec<Vec<usize>>;

fn get_internal_state_partition(a: &SitePartition<usize>) -> &Vec<Vec<usize>> {
    &a.over_internal_states
}
fn get_binding_state_partition(a: &SitePartition<usize>) -> &Vec<Vec<usize>> {
    &a.over_binding_states
}
fn get_full_partition(a: &SitePartition<usize>) -> &Vec<Vec<usize>> {
    &a.over_full_states
}

fn idx<T>(v: &[T], i: usize) -> KResult<&T> {
    v.get(i).ok_or_else(KappaError::index_out_of_bounds)
}

fn illegal_map() -> KappaError {
    KappaError::internal("Illegal map", &Loc::dummy())
}

/// A raw agent with the binding types of its ports (`agent'`)
type Refined = (RawAgent, Vec<Option<(usize, usize)>>);

/// Accessors of a value of an agent (`get i agent`, `set i data agent`)
trait Access<Ag> {
    type V: Clone;
    fn get(&self, i: usize, ag: &Ag) -> KResult<Self::V>;
    fn set(&self, i: usize, v: Self::V, ag: &mut Ag) -> KResult<()>;
}

fn put<T>(v: &mut [T], i: usize, x: T) -> KResult<()> {
    *v.get_mut(i).ok_or_else(KappaError::index_out_of_bounds)? = x;
    Ok(())
}

struct Ints;
impl Access<RawAgent> for Ints {
    type V = Internal;
    fn get(&self, i: usize, ag: &RawAgent) -> KResult<Internal> {
        Ok(*idx(&ag.a_ints, i)?)
    }
    fn set(&self, i: usize, v: Internal, ag: &mut RawAgent) -> KResult<()> {
        put(&mut ag.a_ints, i, v)
    }
}

struct Ports;
impl Access<RawAgent> for Ports {
    type V = RawLink;
    fn get(&self, i: usize, ag: &RawAgent) -> KResult<RawLink> {
        Ok(*idx(&ag.a_ports, i)?)
    }
    fn set(&self, i: usize, v: RawLink, ag: &mut RawAgent) -> KResult<()> {
        put(&mut ag.a_ports, i, v)
    }
}

struct Both;
impl Access<RawAgent> for Both {
    type V = (Internal, RawLink);
    fn get(&self, i: usize, ag: &RawAgent) -> KResult<(Internal, RawLink)> {
        Ok((*idx(&ag.a_ints, i)?, *idx(&ag.a_ports, i)?))
    }
    fn set(&self, i: usize, (a, b): (Internal, RawLink), ag: &mut RawAgent) -> KResult<()> {
        put(&mut ag.a_ints, i, a)?;
        put(&mut ag.a_ports, i, b)
    }
}

/// `normalize_binding_states`' get1/set1 on refined agents
struct PortsRefined;
impl Access<Refined> for PortsRefined {
    type V = (RawLink, Option<(usize, usize)>);
    fn get(&self, i: usize, (ag, ag2): &Refined) -> KResult<Self::V> {
        Ok((*idx(&ag.a_ports, i)?, *idx(ag2, i)?))
    }
    fn set(&self, i: usize, (d, d2): Self::V, (ag, ag2): &mut Refined) -> KResult<()> {
        put(&mut ag.a_ports, i, d)?;
        put(ag2, i, d2)
    }
}

/// `normalize_full`'s get1/set1 on refined agents
struct BothRefined;
impl Access<Refined> for BothRefined {
    type V = ((Internal, RawLink), Option<(usize, usize)>);
    fn get(&self, i: usize, (ag, ag2): &Refined) -> KResult<Self::V> {
        Ok(((*idx(&ag.a_ints, i)?, *idx(&ag.a_ports, i)?), *idx(ag2, i)?))
    }
    fn set(&self, i: usize, ((a, b), d2): Self::V, (ag, ag2): &mut Refined) -> KResult<()> {
        put(&mut ag.a_ints, i, a)?;
        put(&mut ag.a_ports, i, b)?;
        put(ag2, i, d2)
    }
}

/// `normalize_in_agent_gen get set cmp equiv_class agent`
fn normalize_in_agent_gen<Ag, A: Access<Ag>>(
    acc: &A,
    cmp: &dyn Fn(&A::V, &A::V) -> Ordering,
    equiv_class: &[usize],
    agent: &mut Ag,
) -> KResult<()> {
    // `List.rev_map`: the last site first (get evaluated in that order)
    let mut asso: Vec<(usize, A::V)> = Vec::with_capacity(equiv_class.len());
    for x in equiv_class.iter() {
        asso.push((*x, acc.get(*x, agent)?));
    }
    asso.reverse();
    // `List.sort` is stable
    asso.sort_by(|(_, x), (_, y)| cmp(x, y));
    // `List.rev_map2 (fun k (_, value) -> k, value) equiv_class asso`,
    // then `List.iter` over that reversed list
    let pairs: Vec<(usize, A::V)> = equiv_class.iter().zip(asso).map(|(k, (_, v))| (*k, v)).collect();
    for (k, value) in pairs.into_iter().rev() {
        acc.set(k, value, agent)?;
    }
    Ok(())
}

/// `normalize_gen get_type get set cmp which symmetries raw_mixture`
fn normalize_gen<Ag, A: Access<Ag>>(
    get_type: &dyn Fn(&Ag) -> usize,
    acc: &A,
    cmp: &dyn Fn(&A::V, &A::V) -> Ordering,
    which: Which,
    symmetries: &Symmetries,
    raw_mixture: &mut [Ag],
) -> KResult<()> {
    for agent in raw_mixture.iter_mut() {
        let agent_type = get_type(agent);
        let partition: Vec<Vec<usize>> = match symmetries.get(agent_type) {
            Some(p) => which(p).clone(),
            None => Vec::new(),
        };
        for equiv_class in &partition {
            normalize_in_agent_gen(acc, cmp, equiv_class, agent)?;
        }
    }
    Ok(())
}

/// `normalize_internal_states equiv_class raw_mixture`
pub fn normalize_internal_states(symmetries: &Symmetries, raw_mixture: &mut [RawAgent]) -> KResult<()> {
    normalize_gen(&|a: &RawAgent| a.a_type, &Ints, &|a, b| a.cmp(b), get_internal_state_partition, symmetries, raw_mixture)
}

/// `enrich_binding_state raw_mixture`
fn enrich_binding_state(raw_mixture: Vec<RawAgent>) -> KResult<Vec<Refined>> {
    // bond -> OCaml list (head at the end)
    let mut map: BTreeMap<i64, Vec<(usize, usize)>> = BTreeMap::new();
    for agent in &raw_mixture {
        for (site, port) in agent.a_ports.iter().enumerate() {
            if let RawLink::Val(i) = port {
                map.entry(*i).or_default().push((agent.a_type, site));
            }
        }
    }
    let mut out = Vec::with_capacity(raw_mixture.len());
    for agent in raw_mixture {
        let mut array = vec![None; agent.a_ports.len()];
        for (site, port) in agent.a_ports.iter().enumerate() {
            if let RawLink::Val(i) = port {
                // `pop i map`
                let l = map.get_mut(i).ok_or_else(illegal_map)?;
                let a = match l.len() {
                    2 => l.remove(1),
                    1 => {
                        let a = l.remove(0);
                        map.remove(i);
                        a
                    }
                    _ => return Err(illegal_map()),
                };
                array[site] = Some(a);
            }
        }
        out.push((agent, array));
    }
    if !map.is_empty() {
        return Err(illegal_map());
    }
    Ok(out)
}

/// `refine_class equiv_class agent output` (OCaml lists, head at the end)
fn refine_class(equiv_class: &[usize], agent: &[Option<(usize, usize)>], output: &mut Vec<Vec<usize>>) -> KResult<()> {
    let Some((h, t)) = equiv_class.split_first() else { return Ok(()) };
    let mut ref_value = *idx(agent, *h)?;
    let mut current_class: Vec<usize> = vec![*h];
    for h in t {
        let v = *idx(agent, *h)?;
        if v == ref_value {
            current_class.push(*h);
        } else {
            if ref_value.is_some() {
                output.push(std::mem::take(&mut current_class));
            }
            ref_value = v;
            current_class = vec![*h];
        }
    }
    if ref_value.is_some() {
        output.push(current_class);
    }
    Ok(())
}

/// `refine_partition which symmetries refined_raw_mixture`: per agent,
/// the classes as OCaml lists (each class reversed, the last class
/// first), stored here in OCaml order
fn refine_partition(which: Which, symmetries: &Symmetries, refined: &[Refined]) -> KResult<Vec<Vec<Vec<usize>>>> {
    let mut out = Vec::with_capacity(refined.len());
    for (agent, agent2) in refined {
        let ag_type = agent.a_type;
        let mut output: Vec<Vec<usize>> = Vec::new();
        for equiv_class in which(idx(symmetries, ag_type)?) {
            refine_class(equiv_class, agent2, &mut output)?;
        }
        // to OCaml order: the last pushed class first, each class reversed
        let classes: Vec<Vec<usize>> = output.into_iter().rev().map(|c| c.into_iter().rev().collect()).collect();
        out.push(classes);
    }
    Ok(out)
}

/// `Tools.fold_over_permutations f l accu` (lists with the head first)
pub fn fold_over_permutations<A>(
    f: &mut dyn FnMut(&[usize], A) -> KResult<A>,
    l: &[usize],
    accu: A,
) -> KResult<A> {
    fn aux<A>(
        f: &mut dyn FnMut(&[usize], A) -> KResult<A>,
        to_do: &[usize],
        discarded: &[usize],
        permutation: &[usize],
        accu: A,
    ) -> KResult<A> {
        match (to_do.split_first(), discarded.is_empty()) {
            (None, true) => f(permutation, accu),
            (None, false) => Ok(accu),
            (Some((h, t)), _) => {
                // `List.fold_left (fun list a -> a :: list) t discarded`
                let mut to_do1: Vec<usize> = discarded.iter().rev().copied().collect();
                to_do1.extend_from_slice(t);
                let mut perm1 = vec![*h];
                perm1.extend_from_slice(permutation);
                let accu = aux(f, &to_do1, &[], &perm1, accu)?;
                let mut disc1 = vec![*h];
                disc1.extend_from_slice(discarded);
                aux(f, t, &disc1, permutation, accu)
            }
        }
    }
    aux(f, l, &[], &[], accu)
}

/// `apply_permutation get set perm agent` (all values read first)
fn apply_permutation<Ag, A: Access<Ag>>(acc: &A, perm: &[(usize, usize)], agent: &mut Ag) -> KResult<()> {
    // `List.rev_map` (gets in perm order, the result reversed), then
    // `List.iter` over it
    let mut assign: Vec<(usize, A::V)> = Vec::with_capacity(perm.len());
    for (i, j) in perm.iter() {
        assign.push((*j, acc.get(*i, agent)?));
    }
    for (j, data) in assign.into_iter().rev() {
        acc.set(j, data, agent)?;
    }
    Ok(())
}

/// `apply_permutation_inv`
fn apply_permutation_inv<Ag, A: Access<Ag>>(acc: &A, perm: &[(usize, usize)], agent: &mut Ag) -> KResult<()> {
    let perm_inv: Vec<(usize, usize)> = perm.iter().map(|(a, b)| (*b, *a)).rev().collect();
    apply_permutation(acc, &perm_inv, agent)
}

/// `fold_symmetries_over_raw_mixture get set f raw_mixture covering_list
/// accu` (`f` sees the whole mixture)
fn fold_symmetries_over_raw_mixture<A, X: Access<RawAgent>>(
    acc: &X,
    f: &mut dyn FnMut(&[RawAgent], A) -> KResult<A>,
    raw_mixture: &mut Vec<RawAgent>,
    covering_list: &[Vec<Vec<usize>>],
    accu: A,
) -> KResult<A> {
    if raw_mixture.len() != covering_list.len() {
        // OCaml raises when it reaches the end of the shorter list
        let n = raw_mixture.len().min(covering_list.len());
        let _ = n;
        return Err(KappaError::internal(
            "Arguments of fold_symmetries_over_rw_mixture shall have the same length",
            &Loc::dummy(),
        ));
    }
    fn over_agent<A, X: Access<RawAgent>>(
        acc: &X,
        f: &mut dyn FnMut(&[RawAgent], A) -> KResult<A>,
        raw_mixture: &mut Vec<RawAgent>,
        covering_list: &[Vec<Vec<usize>>],
        k: usize,
        covering: &[Vec<usize>],
        accu: A,
    ) -> KResult<A> {
        match covering.split_first() {
            None => aux(acc, f, raw_mixture, covering_list, k + 1, accu),
            Some((h, t)) => fold_over_permutations(
                &mut |perm, accu| {
                    // `List.rev_map2 (fun a b -> a, b) h perm`
                    let perm: Vec<(usize, usize)> = h.iter().zip(perm.iter()).map(|(a, b)| (*a, *b)).rev().collect();
                    apply_permutation(acc, &perm, &mut raw_mixture[k])?;
                    let accu = over_agent(acc, f, raw_mixture, covering_list, k, t, accu)?;
                    apply_permutation_inv(acc, &perm, &mut raw_mixture[k])?;
                    Ok(accu)
                },
                h,
                accu,
            ),
        }
    }
    fn aux<A, X: Access<RawAgent>>(
        acc: &X,
        f: &mut dyn FnMut(&[RawAgent], A) -> KResult<A>,
        raw_mixture: &mut Vec<RawAgent>,
        covering_list: &[Vec<Vec<usize>>],
        k: usize,
        accu: A,
    ) -> KResult<A> {
        if k == raw_mixture.len() {
            return f(raw_mixture, accu);
        }
        let covering = covering_list[k].clone();
        over_agent(acc, f, raw_mixture, covering_list, k, &covering, accu)
    }
    aux(acc, f, raw_mixture, covering_list, 0, accu)
}

/// `normalize_with_binding_states get1 set1 cmp get2 set2 get_partition
/// rule_cache symmetries raw_mixture`
fn normalize_with_binding_states<A1: Access<Refined>, A2: Access<RawAgent>>(
    acc1: &A1,
    cmp: &dyn Fn(&A1::V, &A1::V) -> Ordering,
    acc2: &A2,
    which: Which,
    rule_cache: &mut LCache,
    symmetries: &Symmetries,
    raw_mixture: Vec<RawAgent>,
) -> KResult<Vec<RawAgent>> {
    let mut refined = enrich_binding_state(raw_mixture)?;
    normalize_gen(&|(a, _): &Refined| a.a_type, acc1, cmp, which, symmetries, &mut refined)?;
    let covering_list = refine_partition(which, symmetries, &refined)?;
    let mut raw_mixture: Vec<RawAgent> = refined.into_iter().map(|(a, _)| a).collect();
    let hash = lkappa_auto::cannonic_form(rule_cache, &patterns_extra::raw_mixture_to_lkappa_rule(raw_mixture.clone()))?;
    let init_copy = raw_mixture.clone();
    let (_, best) = fold_symmetries_over_raw_mixture(
        acc2,
        &mut |raw, (best_hash, best): (usize, Vec<RawAgent>)| {
            let hash = lkappa_auto::cannonic_form(rule_cache, &patterns_extra::raw_mixture_to_lkappa_rule(raw.to_vec()))?;
            if hash < best_hash {
                Ok((hash, raw.to_vec()))
            } else {
                Ok((best_hash, best))
            }
        },
        &mut raw_mixture,
        &covering_list,
        (hash, init_copy),
    )?;
    Ok(best)
}

/// `normalize_binding_states rule_cache symmetries raw_mixture`
pub fn normalize_binding_states(
    rule_cache: &mut LCache,
    symmetries: &Symmetries,
    raw_mixture: Vec<RawAgent>,
) -> KResult<Vec<RawAgent>> {
    normalize_with_binding_states(
        &PortsRefined,
        &|(_, a), (_, b)| a.cmp(b),
        &Ports,
        get_binding_state_partition,
        rule_cache,
        symmetries,
        raw_mixture,
    )
}

/// `normalize_full rule_cache symmetries raw_mixture`
pub fn normalize_full(rule_cache: &mut LCache, symmetries: &Symmetries, raw_mixture: Vec<RawAgent>) -> KResult<Vec<RawAgent>> {
    normalize_with_binding_states(
        &BothRefined,
        &|((a, _), a2), ((b, _), b2)| (a, a2).cmp(&(b, b2)),
        &Both,
        get_full_partition,
        rule_cache,
        symmetries,
        raw_mixture,
    )
}

/// `normalize_raw_mixture rule_cache symmetries raw_mixture`
pub fn normalize_raw_mixture(rule_cache: &mut LCache, symmetries: &Symmetries, raw_mixture: Vec<RawAgent>) -> KResult<Vec<RawAgent>> {
    let mut raw = normalize_full(rule_cache, symmetries, raw_mixture)?;
    normalize_internal_states(symmetries, &mut raw)?;
    normalize_binding_states(rule_cache, symmetries, raw)
}

/// `normalize_species ?parameters ~env rule_cache cache symmetries cc`
pub fn normalize_species(
    parameters: Option<&Parameters>,
    env: &Model,
    rule_cache: &mut LCache,
    cache: PreEnv,
    symmetries: &Symmetries,
    cc: Rc<Cc>,
) -> KResult<(PreEnv, Rc<Cc>)> {
    match patterns_extra::species_to_raw_mixture(parameters, env, &cc)? {
        Some((raw_mixture, unspec)) => {
            let raw_mixture = normalize_raw_mixture(rule_cache, symmetries, raw_mixture)?;
            let (a, b, _) = patterns_extra::raw_mixture_to_species(parameters, Some(env), &cache, &raw_mixture, &unspec)?;
            Ok((a, b))
        }
        None => Ok((cache, cc)),
    }
}

/// `is_pattern_invariant_internal_states_permutation ?parameters ~env
/// ~agent_type ~site1 ~site2 id cache`
pub fn is_pattern_invariant_internal_states_permutation(
    parameters: Option<&Parameters>,
    env: &Model,
    agent_type: usize,
    site1: usize,
    site2: usize,
    id: Id,
    _cache: &mut LCache,
) -> KResult<bool> {
    let rule = patterns_extra::pattern_id_to_lkappa_rule(parameters, env, id)?;
    lkappa_group_action::is_invariant_internal_states_permutation(agent_type, site1, site2, &rule)
}

/// `is_pattern_invariant_binding_states_permutation`
pub fn is_pattern_invariant_binding_states_permutation(
    parameters: Option<&Parameters>,
    env: &Model,
    agent_type: usize,
    site1: usize,
    site2: usize,
    id: Id,
    cache: &mut LCache,
) -> KResult<bool> {
    let mut rule = patterns_extra::pattern_id_to_lkappa_rule(parameters, env, id)?;
    lkappa_group_action::is_invariant_binding_states_permutation(agent_type, site1, site2, &mut rule, cache)
}

/// `is_pattern_invariant_full_states_permutation`
pub fn is_pattern_invariant_full_states_permutation(
    parameters: Option<&Parameters>,
    env: &Model,
    agent_type: usize,
    site1: usize,
    site2: usize,
    id: Id,
    cache: &mut LCache,
) -> KResult<bool> {
    let mut rule = patterns_extra::pattern_id_to_lkappa_rule(parameters, env, id)?;
    lkappa_group_action::is_invariant_full_states_permutation(agent_type, site1, site2, &mut rule, cache)
}

/// `equiv_class_of_a_species ?parameters ~env ~partitions_* cache preenv
/// seen species`: the species of the class
pub fn equiv_class_of_a_species(
    parameters: Option<&Parameters>,
    env: &Model,
    get_int: GetPartition<'_>,
    get_bind: GetPartition<'_>,
    get_full: GetPartition<'_>,
    cache: &mut LCache,
    preenv: PreEnv,
    seen: &mut DynArray<bool>,
    species: &Cc,
) -> KResult<(PreEnv, Vec<Rc<Cc>>)> {
    let (rule, unspec) = patterns_extra::species_to_lkappa_rule_and_unspec(parameters, env, species)?;
    let rule_class = lkappa_group_action::equiv_class(cache, seen, rule, get_int, get_bind, get_full, RateConvention::DivideByNbrOfAutosInLhs)?;
    let mut preenv = preenv;
    let mut l = Vec::with_capacity(rule_class.len());
    for (rule, _) in rule_class.iter().rev() {
        let (p, species, _) = patterns_extra::raw_mixture_to_species(None, None, &preenv, &rule.r_created, &unspec)?;
        preenv = p;
        l.push(species);
    }
    l.reverse();
    Ok((preenv, l))
}

/// `equiv_class_of_a_pattern ?parameters ~env ~partitions_* cache preenv
/// seen pattern`: the patterns of the class with their number of
/// automorphisms
pub fn equiv_class_of_a_pattern(
    parameters: Option<&Parameters>,
    env: &Model,
    get_int: GetPartition<'_>,
    get_bind: GetPartition<'_>,
    get_full: GetPartition<'_>,
    cache: &mut LCache,
    preenv: PreEnv,
    seen: &mut DynArray<bool>,
    pattern: Id,
) -> KResult<(PreEnv, Vec<(Id, i64)>)> {
    let (rule, unspec) = patterns_extra::pattern_id_to_lkappa_rule_and_unspec(parameters, env, pattern)?;
    let rule_class = lkappa_group_action::equiv_class(cache, seen, rule, get_int, get_bind, get_full, RateConvention::DivideByNbrOfAutosInLhs)?;
    let mut preenv = preenv;
    let mut l = Vec::with_capacity(rule_class.len());
    for (rule, w) in rule_class.iter().rev() {
        let (p, _, id) = patterns_extra::mixture_to_pattern(parameters, &preenv, &rule.r_mix, &unspec)?;
        preenv = p;
        l.push((id, *w));
    }
    l.reverse();
    Ok((preenv, l))
}
