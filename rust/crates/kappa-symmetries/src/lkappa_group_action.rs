//! Port of core/symmetries/lKappa_group_action.ml: the action of site
//! permutations on LKappa rules (orbits, invariance, equivalence classes).
//!
//! The permutations are applied in place on the rule and undone, as in
//! OCaml. A position is an agent of the rule: the tested/modified agents
//! (`r_mix`) first, then the created ones (`r_created`).

use crate::affine_combinations::{self, AffCombination};
use crate::dyn_array::DynArray;
use crate::lkappa_auto::{self, LCache};
use crate::patterns_extra;
use crate::rule_modes::RuleModeMap;
use crate::symmetries_sig::SitePartition;
use kappa_ds::error::{KResult, KappaError};
use kappa_logging::channel::Fmt;
use kappa_params::remanent_parameters_sig::RateConvention;
use kappa_terms::lkappa::{self, Rule, RuleAgent, RuleInternal, Switching};
use kappa_terms::model::Model;
use kappa_terms::pattern::{Id, PreEnv};
use kappa_terms::raw_mixture::Agent as RawAgent;
use ocaml_compat::format::{Arg, Formatter};

/// The optional trace arguments (`?trace ?fmt ?fmt_err ?env`)
#[derive(Clone, Copy, Default)]
pub struct TraceArgs<'a> {
    pub trace: Option<bool>,
    pub fmt: Option<&'a Fmt>,
    pub fmt_err: Option<&'a Fmt>,
    pub env: Option<&'a Model>,
}

/// `do_print ?trace ?fmt ?env f` (`local_trace` is false)
fn do_print(trace: Option<bool>, fmt: Option<&Fmt>, env: Option<&Model>, f: &mut dyn FnMut(&Model, &mut Formatter) -> KResult<()>) -> KResult<()> {
    match (trace, fmt, env) {
        (Some(true), Some(fmt), Some(env)) => fmt.with(|ff| f(env, ff)),
        _ => Ok(()),
    }
}

fn binding_equal(a: &lkappa::RaPort, b: &lkappa::RaPort) -> bool {
    a.0 .0 == b.0 .0 && a.1 == b.1
}

fn care_binding_regular(p: &lkappa::RaPort) -> bool {
    let ((test, _), mods) = p;
    (match mods {
        Switching::Maintained | Switching::Erased => false,
        Switching::Freed | Switching::Linked(_) => true,
    }) || !matches!(test, lkappa::Link::LnkAny)
}

fn care_internal_regular(x: &RuleInternal) -> bool {
    match x {
        RuleInternal::IAny | RuleInternal::IAnyErased => false,
        RuleInternal::IAnyChanged(_) | RuleInternal::IValChanged(..) | RuleInternal::IValErased(_) => true,
    }
}

fn idx<T>(v: &[T], i: usize) -> KResult<&T> {
    v.get(i).ok_or_else(KappaError::index_out_of_bounds)
}

/// The three kinds of permutations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Internal,
    Binding,
    Full,
}

fn may_swap_internal_state_regular(ag_type: usize, s1: usize, s2: usize, ag: &RuleAgent) -> KResult<bool> {
    if ag_type != ag.ra_type {
        return Ok(false);
    }
    let a = idx(&ag.ra_ints, s1)?;
    if !care_internal_regular(a) {
        let b = idx(&ag.ra_ints, s2)?;
        if !care_internal_regular(b) {
            return Ok(false);
        }
    }
    Ok(idx(&ag.ra_ints, s1)? != idx(&ag.ra_ints, s2)?)
}

fn may_swap_binding_state_regular(ag_type: usize, s1: usize, s2: usize, ag: &RuleAgent) -> KResult<bool> {
    if ag_type != ag.ra_type {
        return Ok(false);
    }
    if !care_binding_regular(idx(&ag.ra_ports, s1)?) && !care_binding_regular(idx(&ag.ra_ports, s2)?) {
        return Ok(false);
    }
    // `binding_equal a b`: OCaml evaluates the arguments right to left
    let b = idx(&ag.ra_ports, s2)?;
    let a = idx(&ag.ra_ports, s1)?;
    Ok(!binding_equal(a, b))
}

fn may_swap_regular(kind: Kind, ag_type: usize, s1: usize, s2: usize, ag: &RuleAgent) -> KResult<bool> {
    match kind {
        Kind::Internal => may_swap_internal_state_regular(ag_type, s1, s2, ag),
        Kind::Binding => may_swap_binding_state_regular(ag_type, s1, s2, ag),
        Kind::Full => {
            Ok(may_swap_binding_state_regular(ag_type, s1, s2, ag)? || may_swap_internal_state_regular(ag_type, s1, s2, ag)?)
        }
    }
}

fn may_swap_internal_state_created(ag_type: usize, s1: usize, s2: usize, ag: &RawAgent) -> KResult<bool> {
    if ag_type != ag.a_type {
        return Ok(false);
    }
    let b = idx(&ag.a_ints, s2)?;
    let a = idx(&ag.a_ints, s1)?;
    Ok(a != b)
}

fn may_swap_binding_state_created(ag_type: usize, s1: usize, s2: usize, ag: &RawAgent) -> KResult<bool> {
    if ag_type != ag.a_type {
        return Ok(false);
    }
    let b = idx(&ag.a_ports, s2)?;
    let a = idx(&ag.a_ports, s1)?;
    Ok(a != b)
}

fn may_swap_created(kind: Kind, ag_type: usize, s1: usize, s2: usize, ag: &RawAgent) -> KResult<bool> {
    match kind {
        Kind::Internal => may_swap_internal_state_created(ag_type, s1, s2, ag),
        Kind::Binding => may_swap_binding_state_created(ag_type, s1, s2, ag),
        Kind::Full => {
            Ok(may_swap_internal_state_created(ag_type, s1, s2, ag)? || may_swap_binding_state_created(ag_type, s1, s2, ag)?)
        }
    }
}

fn swap_vec<T>(v: &mut [T], s1: usize, s2: usize) -> KResult<()> {
    if s1 >= v.len() || s2 >= v.len() {
        return Err(KappaError::index_out_of_bounds());
    }
    v.swap(s1, s2);
    Ok(())
}

/// `swap_binding_state_regular _ site1 site2 ag`
pub fn swap_binding_state_regular(s1: usize, s2: usize, ag: &mut RuleAgent) -> KResult<()> {
    swap_vec(&mut ag.ra_ports, s1, s2)
}

/// `swap_internal_state_regular`
pub fn swap_internal_state_regular(s1: usize, s2: usize, ag: &mut RuleAgent) -> KResult<()> {
    swap_vec(&mut ag.ra_ints, s1, s2)
}

/// `swap_full_regular`
pub fn swap_full_regular(s1: usize, s2: usize, ag: &mut RuleAgent) -> KResult<()> {
    swap_internal_state_regular(s1, s2, ag)?;
    swap_binding_state_regular(s1, s2, ag)
}

/// `swap_binding_state_created`
pub fn swap_binding_state_created(s1: usize, s2: usize, ag: &mut RawAgent) -> KResult<()> {
    swap_vec(&mut ag.a_ports, s1, s2)
}

/// `swap_internal_state_created`
pub fn swap_internal_state_created(s1: usize, s2: usize, ag: &mut RawAgent) -> KResult<()> {
    swap_vec(&mut ag.a_ints, s1, s2)
}

/// `swap_full_created`
pub fn swap_full_created(s1: usize, s2: usize, ag: &mut RawAgent) -> KResult<()> {
    swap_internal_state_created(s1, s2, ag)?;
    swap_binding_state_created(s1, s2, ag)
}

fn swap_regular(kind: Kind, s1: usize, s2: usize, ag: &mut RuleAgent) -> KResult<()> {
    match kind {
        Kind::Internal => swap_internal_state_regular(s1, s2, ag),
        Kind::Binding => swap_binding_state_regular(s1, s2, ag),
        Kind::Full => swap_full_regular(s1, s2, ag),
    }
}

fn swap_created(kind: Kind, s1: usize, s2: usize, ag: &mut RawAgent) -> KResult<()> {
    match kind {
        Kind::Internal => swap_internal_state_created(s1, s2, ag),
        Kind::Binding => swap_binding_state_created(s1, s2, ag),
        Kind::Full => swap_full_created(s1, s2, ag),
    }
}

/// Apply the permutation of `kind` to the agent at position `pos`
fn swap_at(kind: Kind, s1: usize, s2: usize, rule: &mut Rule, pos: usize) -> KResult<()> {
    let n = rule.r_mix.len();
    if pos < n {
        swap_regular(kind, s1, s2, &mut rule.r_mix[pos])
    } else {
        let ag = rule.r_created.get_mut(pos - n).ok_or_else(|| KappaError::InvalidArgument("core/symmetries/lKappa_group_action.ml".into()))?;
        swap_created(kind, s1, s2, ag)
    }
}

/// `filter_positions` with the `potential_positions_for_swapping_*`
/// predicates
pub fn potential_positions(kind: Kind, agent_type: usize, s1: usize, s2: usize, rule: &Rule) -> KResult<Vec<usize>> {
    let mut out = Vec::new();
    let mut pos = 0;
    for ag in &rule.r_mix {
        if may_swap_regular(kind, agent_type, s1, s2, ag)? {
            out.push(pos);
        }
        pos += 1;
    }
    for ag in &rule.r_created {
        if may_swap_created(kind, agent_type, s1, s2, ag)? {
            out.push(pos);
        }
        pos += 1;
    }
    Ok(out)
}

/// `backtrack`: undo the permutations whose counter is set
fn backtrack(kind: Kind, s1: usize, s2: usize, counter: &[bool], positions: &[usize], rule: &mut Rule) -> KResult<()> {
    for (pos_id, p) in positions.iter().enumerate() {
        if counter[pos_id] {
            swap_at(kind, s1, s2, rule, *p)?;
        }
    }
    Ok(())
}

/// `for_all_over_orbit ... positions sigma sigma_inv sigma_raw sigma_raw_inv
/// f rule init`: enumerates the subsets of `positions` as a binary
/// counter, applying `f` after each increment (and once more on the rule
/// itself when the counter wraps)
pub fn for_all_over_orbit<A>(
    kind: Kind,
    s1: usize,
    s2: usize,
    positions: &[usize],
    f: &mut dyn FnMut(&Rule, A) -> KResult<(A, bool)>,
    rule: &mut Rule,
    init: A,
) -> KResult<(A, bool)> {
    let n = positions.len();
    let mut counter = vec![false; n];
    let mut accu = init;
    'restart: loop {
        let mut pos_id = 0;
        while pos_id < n {
            let p = positions[pos_id];
            if counter[pos_id] {
                counter[pos_id] = false;
                swap_at(kind, s1, s2, rule, p)?;
                pos_id += 1;
            } else {
                counter[pos_id] = true;
                swap_at(kind, s1, s2, rule, p)?;
                let (a, b) = f(rule, accu)?;
                accu = a;
                if b {
                    continue 'restart;
                }
                backtrack(kind, s1, s2, &counter, positions, rule)?;
                return Ok((accu, false));
            }
        }
        return f(rule, accu);
    }
}

/// `fold_elt_pair f l accu`: the pairs of the first element with each
/// other one
fn fold_elt_pair<A>(l: &[usize], accu: A, f: &mut dyn FnMut(usize, usize, A) -> KResult<A>) -> KResult<A> {
    match l.split_first() {
        None => Ok(accu),
        Some((h, t)) => {
            let mut accu = accu;
            for s2 in t {
                accu = f(*h, *s2, accu)?;
            }
            Ok(accu)
        }
    }
}

/// The partition getters (`partitions_internal_states` ...)
pub type GetPartition<'a> = &'a dyn Fn(usize) -> KResult<Vec<Vec<usize>>>;

/// `fold_over_elt_transformation get_sym_internal_states
/// get_sym_binding_states get_sym_full_states rule f accu`
pub fn fold_over_elt_transformation<A>(
    get_int: GetPartition<'_>,
    get_bind: GetPartition<'_>,
    get_full: GetPartition<'_>,
    rule: &mut Rule,
    f: &mut dyn FnMut(&Rule, A) -> KResult<A>,
    accu: A,
) -> KResult<A> {
    let mut accu = accu;
    let n = rule.r_mix.len() + rule.r_created.len();
    for pos in 0..n {
        let agent_type = if pos < rule.r_mix.len() { rule.r_mix[pos].ra_type } else { rule.r_created[pos - rule.r_mix.len()].a_type };
        for (kind, get) in [(Kind::Internal, get_int), (Kind::Binding, get_bind), (Kind::Full, get_full)] {
            let partition = get(agent_type)?;
            for equ_class in &partition {
                accu = fold_elt_pair(equ_class, accu, &mut |s1, s2, accu| {
                    swap_at(kind, s1, s2, rule, pos)?;
                    let accu = f(rule, accu)?;
                    swap_at(kind, s1, s2, rule, pos)?;
                    Ok(accu)
                })?;
            }
        }
    }
    Ok(accu)
}

/// `equiv_class cache seen rule ~partitions_internal_states
/// ~partitions_binding_states ~partitions_full_states ~convention`: the
/// rules of the class (first visited first) with their number of
/// automorphisms
pub fn equiv_class(
    cache: &mut LCache,
    seen: &mut DynArray<bool>,
    rule: Rule,
    get_int: GetPartition<'_>,
    get_bind: GetPartition<'_>,
    get_full: GetPartition<'_>,
    convention: RateConvention,
) -> KResult<Vec<(Rule, i64)>> {
    // OCaml lists with the head at the end
    let mut to_visit: Vec<Rule> = vec![rule];
    let mut visited: Vec<Rule> = Vec::new();
    while let Some(mut h) = to_visit.pop() {
        let hash = lkappa_auto::cannonic_form(cache, &h)?;
        if seen.get(hash) {
            continue;
        }
        seen.set(hash, true);
        let mut copies: Vec<Rule> = Vec::new();
        fold_over_elt_transformation(get_int, get_bind, get_full, &mut h, &mut |r, ()| {
            copies.push(r.clone());
            Ok(())
        }, ())?;
        visited.push(h);
        to_visit.extend(copies);
    }
    // `List.fold_left` over visited (the last visited first), prepending
    let mut out: Vec<(Rule, i64)> = Vec::with_capacity(visited.len());
    for elt in visited.into_iter().rev() {
        let n = lkappa_auto::nauto(convention, cache, &elt)?;
        out.push((elt, n));
    }
    out.reverse();
    Ok(out)
}

/// `bwd_bisim_info`
#[derive(Debug, Clone)]
pub struct BwdBisimInfo {
    pub partitions: Vec<SitePartition<usize>>,
    pub seen: DynArray<bool>,
    /// the `LKappa_auto.cache ref`
    pub cache: LCache,
}

fn partition_getter(p: &[SitePartition<usize>], which: fn(&SitePartition<usize>) -> &Vec<Vec<usize>>) -> impl Fn(usize) -> KResult<Vec<Vec<usize>>> + '_ {
    move |i| Ok(which(idx(p, i)?).clone())
}

/// `saturate_domain_with_symmetric_patterns ~debug_mode ~compile_mode_on
/// ~env bwd_bisim_info ccs domain`
pub fn saturate_domain_with_symmetric_patterns(
    debug_mode: bool,
    compile_mode_on: bool,
    env: &Model,
    info: &mut BwdBisimInfo,
    ccs: &[Vec<Id>],
    domain: PreEnv,
) -> KResult<PreEnv> {
    let contact_map = &env.contact_map;
    let parts = info.partitions.clone();
    let gi = partition_getter(&parts, |p| &p.over_internal_states);
    let gb = partition_getter(&parts, |p| &p.over_binding_states);
    let gf = partition_getter(&parts, |p| &p.over_full_states);
    let mut domain = domain;
    for cc_array in ccs {
        for cc_id in cc_array {
            let cc = env.domain().get(*cc_id)?.content.clone();
            let rule = patterns_extra::pattern_to_lkappa_rule(None, env, &cc)?;
            let class = equiv_class(&mut info.cache, &mut info.seen, rule, &gi, &gb, &gf, RateConvention::DivideByNbrOfAutosInLhs)?;
            for (lkappa_rule, _) in &class {
                domain = kappa_terms::pattern_compiler::with_compile_mode(compile_mode_on, || {
                    kappa_terms::pattern_compiler::connected_components_sum_of_ambiguous_mixture(
                        debug_mode,
                        contact_map,
                        domain,
                        None,
                        &lkappa_rule.r_mix,
                    )
                })?
                .0;
            }
        }
    }
    Ok(domain)
}

/// The weights of a rule in `check_orbit`
type Rates = [RuleModeMap<AffCombination>];

fn print_rule_line(env: &Model, f: &mut Formatter, rule: &Rule) -> KResult<()> {
    f.print_string(" rule:   ");
    lkappa::print_rule(f, true, true, env.signatures(), env.counters_info(), &|_, _| Ok(()), &|_, _| Ok(()), &None, rule)?;
    f.print_newline();
    Ok(())
}


/// `check_orbit ~trace ~fmt ~fmt_err ~env (get_positions, sigma, ...)
/// weight agent site1 site2 rule correct rates cache counter
/// to_be_checked`. `to_be_checked` is the caller's per-candidate copy of
/// the marks: the rules of the visited orbit are taken out (`false`), so
/// the orbit is not checked again from its other rules. UB-136 (fixed):
/// OCaml marked them `true` again, and every rule of an orbit checked it
/// once more.
pub fn check_orbit(
    t: TraceArgs<'_>,
    kind: Kind,
    agent: usize,
    site1: usize,
    site2: usize,
    rule: &mut Rule,
    correct: &[i64],
    rates: &Rates,
    cache: &mut LCache,
    counter: &mut [i64],
    to_be_checked: &mut [bool],
) -> KResult<bool> {
    do_print(t.trace, t.fmt, t.env, &mut |env, f| {
        let sigs = env.signatures();
        f.printf("Check an orbit@.", &mut []).ok();
        f.print_string("Permutation of the sites ");
        sigs.print_site(f, agent, site1)?;
        f.print_string(" and ");
        sigs.print_site(f, agent, site2)?;
        f.print_string(" in agent of type  ");
        sigs.print_agent(f, agent)?;
        f.print_newline();
        print_rule_line(env, f, rule)
    })?;
    let size = to_be_checked.len();
    let positions = potential_positions(kind, agent, site1, site2, rule)?;
    // l: an OCaml list (head at the end)
    let mut l: Vec<usize> = Vec::new();
    let (_, b) = {
        let mut f = |rule: &Rule, (): ()| -> KResult<((), bool)> {
            do_print(t.trace, t.fmt, t.env, &mut |env, f| print_rule_line(env, f, rule))?;
            let hash = lkappa_auto::cannonic_form(cache, rule)?;
            let i = hash;
            if i < size && to_be_checked[i] {
                do_print(t.trace, t.fmt, t.env, &mut |_, f| {
                    f.print_string("Existing rule");
                    f.print_newline();
                    Ok(())
                })?;
                let n = counter[i];
                counter[i] = n + 1;
                if n == 0 {
                    l.push(hash);
                }
                Ok(((), true))
            } else {
                do_print(t.trace, t.fmt, t.env, &mut |_, f| {
                    f.print_string("Unknown rule");
                    f.print_newline();
                    Ok(())
                })?;
                Ok(((), false))
            }
        };
        for_all_over_orbit(kind, site1, site2, &positions, &mut f, rule, ())?
    };
    // `get_weight h` (the rates of `h` divided by `correct * counter`)
    // compared with the reference one, mode by mode
    let k_of = |i: usize| -> KResult<i64> {
        let c = *correct.get(i).ok_or_else(KappaError::index_out_of_bounds)?;
        let s = *counter.get(i).ok_or_else(KappaError::index_out_of_bounds)?;
        Ok(ocaml_compat::int63::mul(c, s))
    };
    let same = |h_ref: usize, h: usize| -> KResult<bool> {
        let r_ref = rates.get(h_ref).ok_or_else(KappaError::index_out_of_bounds)?;
        let r = rates.get(h).ok_or_else(KappaError::index_out_of_bounds)?;
        let (k_ref, k) = (k_of(h_ref)?, k_of(h)?);
        if r_ref.len() != r.len() {
            return Ok(false);
        }
        for ((m1, a), (m2, b)) in r_ref.iter().zip(r.iter()) {
            if m1 != m2 || !affine_combinations::scaled_equal(a, k_ref, b, k)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    // OCaml list order: head = last pushed
    let lo: Vec<usize> = l.iter().rev().copied().collect();
    let good_rates = b
        && match lo.split_first() {
            None => true,
            Some((h, rest)) => {
                let mut ok = true;
                for h2 in rest {
                    if !same(*h, *h2)? {
                        ok = false;
                        break;
                    }
                }
                ok
            }
        };
    for h in &lo {
        counter[*h] = 0;
        to_be_checked[*h] = false;
    }
    Ok(good_rates)
}

/// `check_orbit_internal_state_permutation ?trace ?fmt ?fmt_err ?env
/// ~agent_type ~site1 ~site2 rule ~correct rates cache ~counter
/// to_be_checked`
pub fn check_orbit_permutation(
    t: TraceArgs<'_>,
    kind: Kind,
    agent_type: usize,
    site1: usize,
    site2: usize,
    rule: &mut Rule,
    correct: &[i64],
    rates: &Rates,
    cache: &mut LCache,
    counter: &mut [i64],
    to_be_checked: &mut [bool],
) -> KResult<bool> {
    check_orbit(t, kind, agent_type, site1, site2, rule, correct, rates, cache, counter, to_be_checked)
}

/// `check_gen swap agent_type site1 site2 agent rule cache`
fn check_gen(kind: Kind, s1: usize, s2: usize, pos: usize, rule: &mut Rule, cache: &mut LCache) -> KResult<bool> {
    let i = lkappa_auto::cannonic_form(cache, rule)?;
    swap_at(kind, s1, s2, rule, pos)?;
    let i2 = lkappa_auto::cannonic_form(cache, rule)?;
    swap_at(kind, s1, s2, rule, pos)?;
    Ok(i == i2)
}

/// `is_invariant_internal_states_permutation`: no position may swap
pub fn is_invariant_internal_states_permutation(agent_type: usize, site1: usize, site2: usize, rule: &Rule) -> KResult<bool> {
    Ok(potential_positions(Kind::Internal, agent_type, site1, site2, rule)?.is_empty())
}

/// `is_invariant_binding_states_permutation` (`for_all_elt_permutation`
/// with `check_gen`)
pub fn is_invariant_binding_states_permutation(
    agent_type: usize,
    site1: usize,
    site2: usize,
    rule: &mut Rule,
    cache: &mut LCache,
) -> KResult<bool> {
    let positions = potential_positions(Kind::Binding, agent_type, site1, site2, rule)?;
    for p in positions {
        if !check_gen(Kind::Binding, site1, site2, p, rule, cache)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `is_invariant_full_states_permutation`
pub fn is_invariant_full_states_permutation(
    agent_type: usize,
    site1: usize,
    site2: usize,
    rule: &mut Rule,
    cache: &mut LCache,
) -> KResult<bool> {
    if is_invariant_internal_states_permutation(agent_type, site1, site2, rule)? {
        is_invariant_binding_states_permutation(agent_type, site1, site2, rule, cache)
    } else {
        Ok(false)
    }
}

/// `Arg` helper for traces
pub fn arg_s(s: &str) -> Arg<'_> {
    Arg::s(s)
}
