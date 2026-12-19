//! Port of core/symmetries/patterns_extra.ml: conversions between
//! patterns (`Pattern.cc`), raw mixtures, LKappa mixtures and LKappa
//! rules, with their trace printing.

use crate::assert_false;
use crate::trace::{do_trace, pos_pe, safe_print_str, trace_print};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_terms::lkappa::{self, Link, Rule, RuleAgent, RuleInternal, Switching};
use kappa_terms::model::Model;
use kappa_terms::pattern::{self, Cc, Id, PreEnv, PrintCcOpts};
use kappa_terms::raw_mixture::{self, Agent as RawAgent};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const FILE: &str = "patterns_extra.ml";

/// `declare_bond work ag_pos site bond_id map`
fn declare_bond(
    work: &mut pattern::Work,
    ag_pos: (usize, usize),
    site: usize,
    bond_id: i64,
    map: &mut BTreeMap<i64, Vec<((usize, usize), usize)>>,
) -> KResult<()> {
    match map.get(&bond_id).cloned() {
        None => {
            map.insert(bond_id, vec![(ag_pos, site)]);
        }
        Some(old) => match old.as_slice() {
            [site2] => {
                work.new_link((ag_pos, site), *site2)?;
                let mut l = vec![(ag_pos, site)];
                l.extend(old);
                map.insert(bond_id, l);
            }
            _ => return Err(assert_false(FILE, 56, 26)),
        },
    }
    Ok(())
}

fn trace_s(parameters: Option<&Parameters>, s: &str) {
    trace_print(parameters, s.as_bytes())
}

/// `raw_mixture_to_species ?parameters ?env preenv mix unspec`
pub fn raw_mixture_to_species(
    parameters: Option<&Parameters>,
    env: Option<&Model>,
    preenv: &PreEnv,
    mix: &[RawAgent],
    unspec: &[(usize, usize)],
) -> KResult<(PreEnv, Rc<Cc>, Id)> {
    let no_counters = do_trace(parameters);
    trace_s(parameters, "Translation from raw_mixture to pattern");
    trace_s(parameters, "INPUT:");
    if let Some(env) = env {
        let sigs = env.signatures();
        safe_print_str(
            pos_pe(67, 21),
            parameters,
            &mut |f| raw_mixture::print(f, no_counters, false, false, Some(sigs), None, mix),
            &mut |f| raw_mixture::print(f, no_counters, false, false, None, None, mix),
        )?;
    }
    let unspec: BTreeSet<(usize, usize)> = unspec.iter().copied().collect();
    let mut work = pattern::begin_new(preenv)?;
    let mut bond_map = BTreeMap::new();
    for mixture_agent in mix {
        let pattern_agent = work.new_node(mixture_agent.a_type)?;
        for (site, state) in mixture_agent.a_ints.iter().enumerate() {
            if let Some(state) = state {
                work.new_internal_state((pattern_agent, site), *state)?;
            }
        }
        for (site, state) in mixture_agent.a_ports.iter().enumerate() {
            match state {
                raw_mixture::Link::Free => {
                    if !unspec.contains(&(mixture_agent.a_type, site)) {
                        work.new_free((pattern_agent, site))?;
                    }
                }
                raw_mixture::Link::Val(i) => declare_bond(&mut work, pattern_agent, site, *i, &mut bond_map)?,
            }
        }
    }
    let (a, _, b, c) = work.finish_new(no_counters, None)?;
    if let Some(env) = env {
        let sigs = env.signatures();
        let counters_info = env.counters_info();
        trace_s(parameters, "OUTPUT:");
        safe_print_str(
            pos_pe(125, 23),
            parameters,
            &mut |f| {
                pattern::print_cc(
                    f,
                    &PrintCcOpts { no_counters, sigs: Some(sigs), counters_info: Some(counters_info), ..Default::default() },
                    &b,
                )
            },
            &mut |f| pattern::print_cc(f, &PrintCcOpts { no_counters, ..Default::default() }, &b),
        )?;
    }
    Ok((a, b, c))
}

/// `mixture_to_pattern ?parameters preenv mix unspec`
pub fn mixture_to_pattern(
    parameters: Option<&Parameters>,
    preenv: &PreEnv,
    mix: &[RuleAgent],
    unspec: &[(usize, usize)],
) -> KResult<(PreEnv, Rc<Cc>, Id)> {
    let no_counters = do_trace(parameters);
    let sigs = preenv.sigs().clone();
    let counters_info = preenv.counters_info().clone();
    trace_s(parameters, "Translation from mixture to pattern");
    trace_s(parameters, "INPUT:");
    safe_print_str(
        pos_pe(142, 19),
        parameters,
        &mut |f| lkappa::print_rule_mixture(f, no_counters, &sigs, &counters_info, true, &[], mix),
        &mut |f| lkappa::print_rule_mixture(f, no_counters, &sigs, &counters_info, true, &[], mix),
    )?;
    let unspec: BTreeSet<(usize, usize)> = unspec.iter().copied().collect();
    let mut work = pattern::begin_new(preenv)?;
    let mut bond_map = BTreeMap::new();
    for mixture_agent in mix {
        let pattern_agent = work.new_node(mixture_agent.ra_type)?;
        for (site, state) in mixture_agent.ra_ints.iter().enumerate() {
            match state {
                RuleInternal::IAny => {}
                RuleInternal::IValChanged(i, j) if i == j => work.new_internal_state((pattern_agent, site), *i)?,
                _ => return Err(assert_false(FILE, 173, 14)),
            }
        }
        for (site, state) in mixture_agent.ra_ports.iter().enumerate() {
            match state {
                ((Link::AnyFree, _), Switching::Maintained) => {}
                ((Link::LnkValue(i, _), _), Switching::Maintained) => {
                    declare_bond(&mut work, pattern_agent, site, *i, &mut bond_map)?
                }
                ((Link::LnkFree, _), Switching::Maintained) => {
                    if !unspec.contains(&(mixture_agent.ra_type, site)) {
                        work.new_free((pattern_agent, site))?;
                    }
                }
                _ => return Err(assert_false(FILE, 191, 14)),
            }
        }
    }
    let (a, _, b, c) = work.finish_new(no_counters, None)?;
    trace_s(parameters, "OUTPUT:");
    safe_print_str(
        pos_pe(207, 21),
        parameters,
        &mut |f| pattern::print_cc(f, &PrintCcOpts { no_counters, sigs: Some(&sigs), with_id: true, ..Default::default() }, &b),
        &mut |f| pattern::print_cc(f, &PrintCcOpts { no_counters, with_id: true, ..Default::default() }, &b),
    )?;
    Ok((a, b, c))
}

/// `top_sort_gen get_val get_ports list`
fn top_sort_gen<T: Clone, P>(get_val: &dyn Fn(&P) -> Option<i64>, get_ports: &dyn Fn(&T) -> &[P], list: &[T]) -> Vec<T> {
    // OCaml lists built by prepending are Vecs with the head at the end
    let mut map1: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut map2: BTreeMap<usize, Vec<i64>> = BTreeMap::new();
    let mut set: Vec<usize> = Vec::new();
    let mut empty: Vec<T> = Vec::new();
    for (pos, agent) in list.iter().enumerate() {
        let intf = get_ports(agent);
        if intf.is_empty() {
            empty.push(agent.clone());
        } else {
            for value in intf {
                if let Some(i) = get_val(value) {
                    map1.entry(i).or_default().push(pos);
                    map2.entry(pos).or_default().push(i);
                }
                set.push(pos);
            }
        }
    }
    match set.last() {
        // `empty` as an OCaml list: last agent first
        None => empty.into_iter().rev().collect(),
        Some(head) => {
            let mut to_do: Vec<usize> = vec![*head];
            let mut black_listed: BTreeSet<usize> = BTreeSet::new();
            // `list` starts as `empty` (head = last); the result is its
            // reverse: the siteless agents in order, then the visit order
            let mut out: Vec<T> = empty;
            while let Some(h) = to_do.pop() {
                if black_listed.contains(&h) {
                    continue;
                }
                // `List.fold_left` over link_list (head = last pushed),
                // then over map1's lists (head = last pushed), prepending
                // to t
                if let Some(link_list) = map2.get(&h) {
                    for link in link_list.iter().rev() {
                        if let Some(l) = map1.get(link) {
                            for pos in l.iter().rev() {
                                to_do.push(*pos);
                            }
                        }
                    }
                }
                black_listed.insert(h);
                out.push(list[h].clone());
            }
            out
        }
    }
}

/// `top_sort_raw_mixture`
pub fn top_sort_raw_mixture(list: &[RawAgent]) -> Vec<RawAgent> {
    top_sort_gen(
        &|v: &raw_mixture::Link| match v {
            raw_mixture::Link::Val(i) => Some(*i),
            raw_mixture::Link::Free => None,
        },
        &|x: &RawAgent| &x.a_ports[..],
        list,
    )
}

/// `top_sort_mixture`
pub fn top_sort_mixture(list: &[RuleAgent]) -> Vec<RuleAgent> {
    top_sort_gen(
        &|v: &lkappa::RaPort| match v {
            ((Link::LnkValue(i, _), _), _) => Some(*i),
            _ => None,
        },
        &|x: &RuleAgent| &x.ra_ports[..],
        list,
    )
}

type Parsed = (BTreeMap<usize, usize>, Vec<(usize, usize, (pattern::Link, i64))>, BTreeMap<(usize, usize), i64>);

/// `parse pattern`: the agent types by position, the sites (an OCaml
/// list: the last site of the last agent first) and the bond ids
fn parse(pattern: &Cc) -> Parsed {
    let (agent_list, site_list) = pattern::fold_by_type(
        pattern,
        (Vec::new(), Vec::new()),
        |pos, agent_type, intf, (mut agent_list, mut site_list): (Vec<(usize, usize)>, Vec<_>)| {
            agent_list.push((pos, agent_type));
            for (site, state) in intf.iter().enumerate() {
                site_list.push((pos, site, *state));
            }
            (agent_list, site_list)
        },
    );
    let site_list: Vec<_> = site_list.into_iter().rev().collect();
    let mut bond_map: BTreeMap<(usize, usize), i64> = BTreeMap::new();
    let mut fresh_bond_id = 0i64;
    for (pos, site, (l, _)) in &site_list {
        if let pattern::Link::Link(ag2, s2) = l {
            match bond_map.get(&(*ag2, *s2)).copied() {
                None => {
                    bond_map.insert((*pos, *site), fresh_bond_id);
                    fresh_bond_id += 1;
                }
                Some(i) => {
                    bond_map.insert((*pos, *site), i);
                }
            }
        }
    }
    let mut agent_type_map = BTreeMap::new();
    for (pos, agent_type) in agent_list.iter().rev() {
        agent_type_map.insert(*pos, *agent_type);
    }
    (agent_type_map, site_list, bond_map)
}

fn set_at<T>(map: &mut BTreeMap<usize, Vec<T>>, pos: usize, site: usize, v: T) -> KResult<()> {
    match map.get_mut(&pos) {
        None => Err(KappaError::Exn("Stdlib.Exit".into())),
        Some(a) => {
            *a.get_mut(site).ok_or_else(KappaError::index_out_of_bounds)? = v;
            Ok(())
        }
    }
}

/// `species_to_raw_mixture ?parameters ~env pattern`
pub fn species_to_raw_mixture(
    parameters: Option<&Parameters>,
    env: &Model,
    pattern: &Cc,
) -> KResult<Option<(Vec<RawAgent>, Vec<(usize, usize)>)>> {
    let no_counters = do_trace(parameters);
    trace_s(parameters, "Translation from patten to raw_mixture");
    trace_s(parameters, "INPUT:");
    safe_print_str(
        pos_pe(322, 21),
        parameters,
        &mut |f| pattern::print_cc(f, &PrintCcOpts { no_counters, sigs: Some(env.signatures()), ..Default::default() }, pattern),
        &mut |f| pattern::print_cc(f, &PrintCcOpts { no_counters, ..Default::default() }, pattern),
    )?;
    let (agent_type_map, site_list, bond_map) = parse(pattern);
    let mut agent_map: BTreeMap<usize, Vec<(raw_mixture::Link, Option<usize>)>> = BTreeMap::new();
    for (pos, ag_type) in &agent_type_map {
        let n_site = if *ag_type == usize::MAX { 0 } else { env.signatures().arity(*ag_type)? };
        agent_map.insert(*pos, vec![(raw_mixture::Link::Free, None); n_site]);
    }
    // unspec: an OCaml list (head at the end)
    let mut unspec: Vec<(usize, usize)> = Vec::new();
    for (pos, site, (binding_state, int_state)) in &site_list {
        let int_state = if *int_state == -1 { None } else { Some(*int_state as usize) };
        match binding_state {
            pattern::Link::UnSpec => {
                set_at(&mut agent_map, *pos, *site, (raw_mixture::Link::Free, int_state))?;
                let agent_type = agent_type_map.get(pos).copied().unwrap_or(usize::MAX);
                unspec.push((agent_type, *site));
            }
            pattern::Link::Free => set_at(&mut agent_map, *pos, *site, (raw_mixture::Link::Free, int_state))?,
            pattern::Link::Link(..) => {
                let Some(i) = bond_map.get(&(*pos, *site)) else { return Err(assert_false(FILE, 376, 18)) };
                set_at(&mut agent_map, *pos, *site, (raw_mixture::Link::Val(*i), int_state))?
            }
        }
    }
    // monadic_fold2 (same keys): prepending, the last position first
    let list: Vec<RawAgent> = agent_type_map
        .iter()
        .rev()
        .map(|(pos, agent_type)| {
            let intf = agent_map.get(pos).cloned().unwrap_or_default();
            RawAgent {
                a_type: *agent_type,
                a_ports: intf.iter().map(|x| x.0).collect(),
                a_ints: intf.iter().map(|x| x.1).collect(),
            }
        })
        .collect();
    let output = top_sort_raw_mixture(&list);
    trace_s(parameters, "OUTPUT:");
    safe_print_str(
        pos_pe(419, 21),
        parameters,
        &mut |f| raw_mixture::print(f, no_counters, false, false, Some(env.signatures()), Some(env.counters_info()), &output),
        &mut |f| raw_mixture::print(f, no_counters, false, false, None, None, &output),
    )?;
    unspec.reverse();
    Ok(Some((output, unspec)))
}

/// `pattern_to_mixture ?parameters ~env pattern`
pub fn pattern_to_mixture(
    parameters: Option<&Parameters>,
    env: &Model,
    pattern: &Cc,
) -> KResult<Option<(Vec<RuleAgent>, Vec<(usize, usize)>)>> {
    let no_counters = do_trace(parameters);
    let sigs = env.signatures();
    let counters_info = env.counters_info();
    trace_s(parameters, "Translation from pattern to mixture");
    trace_s(parameters, "INPUT:");
    safe_print_str(
        pos_pe(437, 19),
        parameters,
        &mut |f| {
            pattern::print_cc(
                f,
                &PrintCcOpts { no_counters, sigs: Some(sigs), counters_info: Some(counters_info), ..Default::default() },
                pattern,
            )
        },
        &mut |f| pattern::print_cc(f, &PrintCcOpts { no_counters, ..Default::default() }, pattern),
    )?;
    let (agent_type_map, site_list, bond_map) = parse(pattern);
    let mut agent_map: BTreeMap<usize, Vec<(lkappa::RaLink, Option<usize>)>> = BTreeMap::new();
    for (pos, ag_type) in &agent_type_map {
        let n_site = if *ag_type == usize::MAX { 0 } else { sigs.arity(*ag_type)? };
        agent_map.insert(*pos, vec![(Link::AnyFree, None); n_site]);
    }
    let mut unspec: Vec<(usize, usize)> = Vec::new();
    for (pos, site, (binding_state, int_state)) in &site_list {
        let int_state = if *int_state == -1 { None } else { Some(*int_state as usize) };
        match binding_state {
            pattern::Link::UnSpec => {
                set_at(&mut agent_map, *pos, *site, (Link::AnyFree, int_state))?;
                let agent_type = agent_type_map.get(pos).copied().unwrap_or(usize::MAX);
                unspec.push((agent_type, *site));
            }
            pattern::Link::Free => set_at(&mut agent_map, *pos, *site, (Link::LnkFree, int_state))?,
            pattern::Link::Link(..) => {
                let Some(i) = bond_map.get(&(*pos, *site)) else { return Err(assert_false(FILE, 489, 18)) };
                set_at(&mut agent_map, *pos, *site, (Link::LnkValue(*i, (0, 0)), int_state))?
            }
        }
    }
    let list: Vec<RuleAgent> = agent_type_map
        .iter()
        .rev()
        .map(|(pos, agent_type)| {
            let intf = agent_map.get(pos).cloned().unwrap_or_default();
            RuleAgent {
                ra_erased: false,
                ra_syntax: None,
                ra_type: *agent_type,
                ra_ports: intf.iter().map(|(a, _)| ((a.clone(), Loc::dummy()), Switching::Maintained)).collect(),
                ra_ints: intf
                    .iter()
                    .map(|(_, b)| match b {
                        None => RuleInternal::IAny,
                        Some(b) => RuleInternal::IValChanged(*b, *b),
                    })
                    .collect(),
            }
        })
        .collect();
    let output = top_sort_mixture(&list);
    trace_s(parameters, "OUTPUT:");
    safe_print_str(
        pos_pe(541, 21),
        parameters,
        &mut |f| lkappa::print_rule_mixture(f, no_counters, sigs, counters_info, false, &[], &output),
        &mut |f| lkappa::print_rule_mixture(f, no_counters, sigs, counters_info, false, &[], &output),
    )?;
    unspec.reverse();
    Ok(Some((output, unspec)))
}

/// `pattern_id_to_cc env id`
pub fn pattern_id_to_cc(env: &Model, id: Id) -> Option<Rc<Cc>> {
    env.domain().get(id).ok().map(|p| p.content.clone())
}

/// `pattern_id_to_mixture ?parameters ~env id`
pub fn pattern_id_to_mixture(
    parameters: Option<&Parameters>,
    env: &Model,
    id: Id,
) -> KResult<Option<(Vec<RuleAgent>, Vec<(usize, usize)>)>> {
    match pattern_id_to_cc(env, id) {
        None => Ok(None),
        Some(cc) => pattern_to_mixture(parameters, env, &cc),
    }
}

fn rule_of(mix: Vec<RuleAgent>, created: Vec<RawAgent>) -> Rule {
    Rule {
        r_mix: mix,
        r_created: created,
        r_delta_tokens: Vec::new(),
        r_rate: kappa_terms::alg_expr::int(0),
        r_un_rate: None,
        r_edit_style: true,
    }
}

/// `lkappa_init`
pub fn lkappa_init() -> Rule {
    rule_of(Vec::new(), Vec::new())
}

/// `raw_mixture_to_lkappa_rule`
pub fn raw_mixture_to_lkappa_rule(raw_mixture: Vec<RawAgent>) -> Rule {
    rule_of(Vec::new(), raw_mixture)
}

/// `rule_mixture_to_lkappa_rule`
pub fn rule_mixture_to_lkappa_rule(rule_mixture: Vec<RuleAgent>) -> Rule {
    rule_of(rule_mixture, Vec::new())
}

/// `species_to_lkappa_rule_and_unspec ?parameters ~env species`
pub fn species_to_lkappa_rule_and_unspec(
    parameters: Option<&Parameters>,
    env: &Model,
    species: &Cc,
) -> KResult<(Rule, Vec<(usize, usize)>)> {
    Ok(match species_to_raw_mixture(parameters, env, species)? {
        None => (lkappa_init(), Vec::new()),
        Some((raw, unspec)) => (raw_mixture_to_lkappa_rule(raw), unspec),
    })
}

/// `species_to_lkappa_rule`
pub fn species_to_lkappa_rule(parameters: Option<&Parameters>, env: &Model, species: &Cc) -> KResult<Rule> {
    Ok(species_to_lkappa_rule_and_unspec(parameters, env, species)?.0)
}

/// `pattern_to_lkappa_rule_and_unspec`
pub fn pattern_to_lkappa_rule_and_unspec(
    parameters: Option<&Parameters>,
    env: &Model,
    cc: &Cc,
) -> KResult<(Rule, Vec<(usize, usize)>)> {
    Ok(match pattern_to_mixture(parameters, env, cc)? {
        None => (lkappa_init(), Vec::new()),
        Some((mix, unspec)) => (rule_mixture_to_lkappa_rule(mix), unspec),
    })
}

/// `pattern_to_lkappa_rule`
pub fn pattern_to_lkappa_rule(parameters: Option<&Parameters>, env: &Model, cc: &Cc) -> KResult<Rule> {
    Ok(pattern_to_lkappa_rule_and_unspec(parameters, env, cc)?.0)
}

/// `pattern_id_to_lkappa_rule`
pub fn pattern_id_to_lkappa_rule(parameters: Option<&Parameters>, env: &Model, id: Id) -> KResult<Rule> {
    match pattern_id_to_cc(env, id) {
        None => Ok(lkappa_init()),
        Some(cc) => pattern_to_lkappa_rule(parameters, env, &cc),
    }
}

/// `pattern_id_to_lkappa_rule_and_unspec`
pub fn pattern_id_to_lkappa_rule_and_unspec(
    parameters: Option<&Parameters>,
    env: &Model,
    id: Id,
) -> KResult<(Rule, Vec<(usize, usize)>)> {
    match pattern_id_to_cc(env, id) {
        None => Ok((lkappa_init(), Vec::new())),
        Some(cc) => pattern_to_lkappa_rule_and_unspec(parameters, env, &cc),
    }
}
