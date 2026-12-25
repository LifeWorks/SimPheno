//! Port of core/symmetries/symmetries.ml: detection of the symmetric
//! sites of a model (rules, initial states, algebraic expressions),
//! representatives and equivalence classes of species / patterns.

use crate::affine_combinations::{self, AffCombination};
use crate::assert_false;
use crate::dyn_array::DynArray;
use crate::fractions;
use crate::hashed_list::Cache;
use crate::lkappa_auto::{self, LCache};
use crate::lkappa_group_action::{self, Kind, TraceArgs};
use crate::pattern_group_action;
use crate::patterns_extra;
use crate::rule_modes::{self, Arity, Direction, RuleModeMap};
use crate::symmetries_sig::{self, SitePartition};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_logging::channel::Fmt;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, formatter_of_logger, print_newline, Logger};
use kappa_params::remanent_parameters::{get_logger, get_logger_err, get_trace};
use kappa_params::remanent_parameters_sig::{Parameters, RateConvention};
use kappa_sitegraph::signature;
use kappa_sitegraph::user_graph::{self, ConnectedComponent, Links, Site};
use kappa_terms::lkappa::Rule;
use kappa_terms::model::Model;
use kappa_terms::pattern::{Cc, Id, PreEnv};
use kappa_terms::primitives::{ElementaryRule, PAlgExpr};
use std::collections::BTreeMap;
use std::rc::Rc;

const FILE: &str = "symmetries.ml";

/// `equivalence_classes = int Symmetries_sig.site_partition array`
pub type EquivalenceClasses = Vec<SitePartition<usize>>;

/// `symmetries`
#[derive(Debug, Clone, PartialEq)]
pub struct SymmetriesT {
    pub rules: EquivalenceClasses,
    pub rules_and_initial_states: Option<EquivalenceClasses>,
    pub rules_and_alg_expr: Option<EquivalenceClasses>,
}

/// `reduction`
#[derive(Debug, Clone, PartialEq)]
pub enum Reduction {
    Ground,
    Forward(EquivalenceClasses),
    Backward(EquivalenceClasses),
}

// ---------------------------------------------------------------------------
// Partition the contact map
// ---------------------------------------------------------------------------

/// `partition_gen ... cache hash int_of_hash f list`: the site names
/// grouped by the hash of their sorted range (groups in increasing hash
/// order, each in site order)
fn partition_gen<R: PartialEq, K: Ord + Clone>(
    sites: &[user_graph::CcSite],
    f: &dyn Fn(&(Option<Vec<String>>, Links)) -> KResult<R>,
    empty_range: &R,
    hash: &mut dyn FnMut(R) -> K,
) -> KResult<Vec<Vec<String>>> {
    let mut inverse: BTreeMap<K, Vec<String>> = BTreeMap::new();
    for site in sites {
        let key = site.site_name.clone();
        let data = match &site.site_type {
            Site::Counter(_) => return Err(KappaError::Failure("KaSa does not deal with counters yet".into())),
            Site::Port(p) => (p.port_states.clone(), p.port_links.clone()),
        };
        let range = f(&data)?;
        if range == *empty_range {
            continue;
        }
        let h = hash(range);
        inverse.entry(h).or_default().push(key);
    }
    Ok(inverse.into_values().collect())
}

type BindingType = ((i64, i64), i64);

/// `collect_partitioned_contact_map contact_map`
pub fn collect_partitioned_contact_map(contact_map: &ConnectedComponent) -> KResult<BTreeMap<String, SitePartition<String>>> {
    let mut map = BTreeMap::new();
    for line in contact_map {
        for node in line.iter().flatten() {
            let ag = node.node_type.clone();
            let site_list = &node.node_sites;
            let mut cache1: Cache<String> = Cache::init();
            let mut cache2: Cache<BindingType> = Cache::init();
            let internal_state_partition = partition_gen(
                site_list,
                &|(x, _)| Ok(x.clone().unwrap_or_default()),
                &Vec::new(),
                &mut |mut r: Vec<String>| {
                    r.sort();
                    cache1.hash(&r)
                },
            )?;
            let binding_state_partition = partition_gen(
                site_list,
                &|(_, l)| match l {
                    Links::Links(l) => Ok(l.clone()),
                    _ => Err(assert_false(FILE, 126, 50)),
                },
                &Vec::new(),
                &mut |mut r: Vec<BindingType>| {
                    r.sort();
                    cache2.hash(&r)
                },
            )?;
            // OCaml restarts from the initial caches (whose cons tables
            // were filled above): the same sequence of hashes gives the
            // same ids as fresh caches
            let mut c1: Cache<String> = Cache::init();
            let mut c2: Cache<BindingType> = Cache::init();
            let full_state_partition = partition_gen(
                site_list,
                &|(x, l)| match l {
                    Links::Links(y) => Ok((x.clone().unwrap_or_default(), y.clone())),
                    _ => Err(assert_false(FILE, 140, 50)),
                },
                &(Vec::new(), Vec::new()),
                &mut |(mut a, mut b): (Vec<String>, Vec<BindingType>)| {
                    a.sort();
                    b.sort();
                    let a1 = c1.hash(&a);
                    let a2 = c2.hash(&b);
                    (a1, a2)
                },
            )?;
            map.insert(
                ag,
                SitePartition {
                    over_internal_states: internal_state_partition,
                    over_binding_states: binding_state_partition,
                    over_full_states: full_state_partition,
                },
            );
        }
    }
    Ok(map)
}

// ---------------------------------------------------------------------------
// Print
// ---------------------------------------------------------------------------

/// `print_partitioned_contact_map parameters partitioned_contact_map`
pub fn print_partitioned_contact_map(parameters: &Parameters, p: &BTreeMap<String, SitePartition<String>>) -> KResult<()> {
    let log = get_logger(parameters);
    for (agent, partition) in p {
        symmetries_sig::print(
            log,
            &|_: &String, _: &Fmt, site: &String| {
                loggers::print_string(log, site.as_str());
                Ok(())
            },
            &|_: &Fmt, agent: &String| {
                loggers::print_string(log, agent.as_str());
                Ok(())
            },
            agent,
            partition,
        )?;
    }
    Ok(())
}

/// `print_partitioned_contact_map_in_lkappa logger env partitioned_contact_map`
pub fn print_partitioned_contact_map_in_lkappa(logger: &Logger, env: &Model, p: &[SitePartition<usize>]) -> KResult<()> {
    let sigs = env.signatures();
    for (agent_id, partition) in p.iter().enumerate() {
        symmetries_sig::print(
            logger,
            &|agent: &usize, fmt: &Fmt, site: &usize| fmt.with(|f| sigs.print_site(f, *agent, *site)),
            &|fmt: &Fmt, agent: &usize| fmt.with(|f| sigs.print_agent(f, *agent)),
            &agent_id,
            partition,
        )?;
    }
    Ok(())
}

/// `print_contact_map parameters contact_map`
pub fn print_contact_map(parameters: &Parameters, contact_map: &ConnectedComponent) {
    let log = get_logger(parameters);
    for line in contact_map {
        for node in line.iter().flatten() {
            lfprintf!(log, "agent:%s\n", node.node_type.as_str());
            for site in &node.node_sites {
                lfprintf!(log, "  site:%s\n", site.site_name.as_str());
                match &site.site_type {
                    Site::Counter(i) => {
                        lfprintf!(log, "counter: %i", *i);
                        print_newline(log);
                    }
                    Site::Port(p) => {
                        match &p.port_states {
                            None => {}
                            Some(l1) if l1.is_empty() => {}
                            Some(l1) => {
                                lfprintf!(log, "internal_states:");
                                for s in l1 {
                                    lfprintf!(log, "%s;", s.as_str());
                                }
                                print_newline(log);
                            }
                        }
                        match &p.port_links {
                            Links::Links(l2) if !l2.is_empty() => {
                                lfprintf!(log, "binding_states:");
                                for ((ag_line, ag_row), s2) in l2 {
                                    lfprintf!(log, "%i.%i.%i;", *ag_line, *ag_row, *s2);
                                }
                                print_newline(log);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------

/// `translate_to_lkappa_representation env partitioned_contact_map`
pub fn translate_to_lkappa_representation(
    env: &Model,
    p: &BTreeMap<String, SitePartition<String>>,
) -> KResult<Vec<SitePartition<usize>>> {
    let sigs = env.signatures();
    let mut array = vec![SitePartition::default(); sigs.size()];
    for (agent_string, partition) in p {
        let ag_id = sigs.num_of_agent(agent_string, &Loc::dummy())?;
        let interface = sigs.get(ag_id)?;
        let partition = symmetries_sig::map(&mut |s: &String| signature::num_of_site(None, s, &Loc::dummy(), interface), partition)?;
        *array.get_mut(ag_id).ok_or_else(KappaError::index_out_of_bounds)? = partition;
    }
    Ok(array)
}

/// The predicate of a refinement: `p cache agent_type site1 site2`
pub type Pred<'a, C> = &'a mut dyn FnMut(&mut C, usize, usize, usize) -> KResult<bool>;

/// `refine_class cache p l` (the second, list-of-classes version): the new
/// classes, as an OCaml list (the last one found first)
fn refine_classes<C>(cache: &mut C, agent_type: usize, p: &mut dyn FnMut(&mut C, usize, usize, usize) -> KResult<bool>, l: &[Vec<usize>]) -> KResult<Vec<Vec<usize>>> {
    // result: OCaml list, head at the end
    let mut result: Vec<Vec<usize>> = Vec::new();
    for class in l {
        let mut to_do: Vec<usize> = class.clone();
        while let Some((&h, tail)) = to_do.split_first() {
            let tail = tail.to_vec();
            let mut yes = Vec::new();
            let mut no = Vec::new();
            for x in tail {
                if p(cache, agent_type, h, x)? {
                    yes.push(x);
                } else {
                    no.push(x);
                }
            }
            let mut c = vec![h];
            c.extend(yes);
            result.push(c);
            to_do = no;
        }
    }
    result.reverse();
    Ok(result)
}

/// `refine_partitioned_contact_map_in_lkappa_representation cache
/// p_internal_state p_binding_state p_both partitioned_contact_map`
/// (in place)
pub fn refine_partitioned_contact_map_in_lkappa_representation<C>(
    cache: &mut C,
    p_internal_state: Pred<'_, C>,
    p_binding_state: Pred<'_, C>,
    p_both: Pred<'_, C>,
    partitioned_contact_map: &mut [SitePartition<usize>],
) -> KResult<()> {
    for (agent_type, slot) in partitioned_contact_map.iter_mut().enumerate() {
        let partition = slot.clone();
        let a = refine_classes(cache, agent_type, p_internal_state, &partition.over_internal_states)?;
        let b = refine_classes(cache, agent_type, p_binding_state, &partition.over_binding_states)?;
        let c = refine_classes(cache, agent_type, p_both, &partition.over_full_states)?;
        *slot = SitePartition { over_internal_states: a, over_binding_states: b, over_full_states: c };
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Detect symmetries
// ---------------------------------------------------------------------------

struct Arrays {
    to_be_checked: Vec<bool>,
    counter: Vec<i64>,
    rate: Vec<RuleModeMap<AffCombination>>,
    correct: Vec<i64>,
}

/// `build_array_for_symmetries hashed_list`
fn build_array_for_symmetries(hashed_list: &[usize]) -> Arrays {
    let max_hash = hashed_list.iter().fold(lkappa_auto::RULE_CACHE_EMPTY, |best, h| if best >= *h { best } else { *h });
    let n = max_hash + 1;
    Arrays { to_be_checked: vec![false; n], counter: vec![0; n], rate: vec![BTreeMap::new(); n], correct: vec![1; n] }
}

/// `rate rule (_, arity, _)`
fn rate(rule: &ElementaryRule, arity: Arity) -> Option<&Annoted<PAlgExpr>> {
    match arity {
        Arity::Usual => Some(&rule.rate),
        Arity::UnaryRefinement | Arity::Unary => rule.unary_rate.as_ref().map(|x| &x.0),
    }
}

/// `valid_modes rule id`
fn valid_modes(rule: &ElementaryRule) -> Vec<(Arity, Direction)> {
    let mut l = vec![(Arity::Usual, Direction::Direct)];
    if rule.unary_rate.is_some() {
        l.push((Arity::Unary, Direction::Direct));
    }
    l
}

/// Where the rules checked by the group actions live (OCaml mutates the
/// model's own rules and restores them)
enum RuleRef {
    Ast(usize),
    Init(usize),
}

/// the rules of the model are copied when a group action needs to
/// mutate one (the copy is dropped afterwards: every action is undone)
struct Rules<'a> {
    ast: &'a [kappa_terms::model::RuleWithLabelAndGuard],
    init: Vec<Rule>,
    scratch: Option<Rule>,
}

impl Rules<'_> {
    fn get_mut(&mut self, r: &RuleRef) -> &mut Rule {
        match r {
            RuleRef::Ast(i) => self.scratch.insert(self.ast[*i].2 .0.clone()),
            RuleRef::Init(i) => &mut self.init[*i],
        }
    }

    fn ast(&self, i: usize) -> &Rule {
        &self.ast[i].2 .0
    }
}

fn ast_index(env: &Model, syntactic_rule: usize) -> KResult<usize> {
    let i = syntactic_rule.checked_sub(1).ok_or_else(KappaError::index_out_of_bounds)?;
    if i >= env.ast_rules.len() {
        return Err(KappaError::index_out_of_bounds());
    }
    Ok(i)
}

/// `detect_symmetries ~parameters ~env cache rate_convention
/// chemical_species get_rules contact_map` (`get_rules` in OCaml list
/// order)
pub fn detect_symmetries(
    parameters: &Parameters,
    env: &Model,
    cache: &mut LCache,
    rate_convention: RateConvention,
    chemical_species: &[Rc<Cc>],
    get_rules: &[&ElementaryRule],
    contact_map: &ConnectedComponent,
) -> KResult<SymmetriesT> {
    let trace = Some(get_trace(parameters));
    let fmt = formatter_of_logger(get_logger(parameters));
    let fmt_err = formatter_of_logger(get_logger_err(parameters));
    let targs = TraceArgs { trace, fmt: fmt.as_ref(), fmt_err: fmt_err.as_ref(), env: Some(env) };
    // `List.fold_left` prepending: the last species first
    let mut init_rules: Vec<Rule> = Vec::with_capacity(chemical_species.len());
    for species in chemical_species {
        init_rules.push(patterns_extra::species_to_lkappa_rule(Some(parameters), env, species)?);
    }
    init_rules.reverse();
    let mut rules = Rules { ast: &env.ast_rules, init: init_rules, scratch: None };
    // cannonic_form_from_syntactic_rules: the lists are OCaml lists built
    // by prepending (head at the end here)
    let mut cannonic: Vec<((usize, Rc<RuleModeMap<AffCombination>>, i64), (usize, Rc<RuleModeMap<AffCombination>>, i64))> = Vec::new();
    let mut hashed: Vec<((usize, usize), (usize, usize))> = Vec::new();
    for rule in get_rules {
        let ast_i = ast_index(env, rule.syntactic_rule);
        for k in 0..rules.init.len() {
            // cannonic_form_from_syntactic_rule
            let ast_i = ast_i.clone()?;
            let hashed_list = lkappa_auto::cannonic_form(cache, rules.ast(ast_i))?;
            let i = hashed_list;
            let hashed_list_init = lkappa_auto::cannonic_form(cache, &rules.init[k])?;
            let i2 = hashed_list_init;
            let mut rate_map: RuleModeMap<AffCombination> = BTreeMap::new();
            for (a, b) in valid_modes(rule) {
                if let Some(r) = rate(rule, a) {
                    rate_map.insert((a, b), affine_combinations::linearise(r)?);
                }
            }
            // divide_rule_rate_by
            let (c1, c2) = match rate_convention {
                RateConvention::Common => return Err(assert_false(FILE, 353, 38)),
                RateConvention::NoCorrection => (1, 1),
                RateConvention::Biochemist | RateConvention::DivideByNbrOfAutosInLhs => {
                    let o1 = lkappa_auto::nauto(rate_convention, cache, rules.ast(ast_i))?;
                    let o2 = lkappa_auto::nauto(rate_convention, cache, &rules.init[k])?;
                    (o1, o2)
                }
            };
            let rate_map = Rc::new(rate_map);
            cannonic.push(((i, rate_map.clone(), c1), (i2, rate_map, c2)));
            hashed.push(((hashed_list, ast_i), (hashed_list_init, k)));
        }
    }
    // to OCaml list order (the last pushed first)
    cannonic.reverse();
    hashed.reverse();
    let hash_and_rule_list: Vec<(usize, RuleRef)> = hashed.iter().map(|((h, i), _)| (*h, RuleRef::Ast(*i))).collect();
    let hash_and_rule_list_init: Vec<(usize, RuleRef)> = hashed.iter().map(|(_, (h, k))| (*h, RuleRef::Init(*k))).collect();
    let init_hashes: Vec<usize> = hash_and_rule_list_init.iter().map(|x| x.0).collect();
    let mut arrays_init = build_array_for_symmetries(&init_hashes);
    initial_value_of_arrays(cannonic.iter().map(|x| &x.1), &mut arrays_init)?;
    let rule_hashes: Vec<usize> = hash_and_rule_list.iter().map(|x| x.0).collect();
    let mut arrays = build_array_for_symmetries(&rule_hashes);
    initial_value_of_arrays(cannonic.iter().map(|x| &x.0), &mut arrays)?;
    let partitioned_contact_map = collect_partitioned_contact_map(contact_map)?;
    let partitioned_contact_map_in_lkappa = translate_to_lkappa_representation(env, &partitioned_contact_map)?;
    let mut refined = partitioned_contact_map_in_lkappa.clone();
    refine_with_rules(targs, cache, &mut rules, &hash_and_rule_list, &mut arrays, &mut refined)?;
    let refined: Vec<SitePartition<usize>> = refined.iter().map(symmetries_sig::clean).collect();
    let mut refined_init = refined.clone();
    refine_with_rules(targs, cache, &mut rules, &hash_and_rule_list_init, &mut arrays_init, &mut refined_init)?;
    let refined_init: Vec<SitePartition<usize>> = refined_init.iter().map(symmetries_sig::clean).collect();
    let mut algs = refined.clone();
    let mut err = None;
    fold_over_mixtures_in_alg_exprs(env, &mut |pid| {
        if err.is_some() {
            return;
        }
        let r = refine_partitioned_contact_map_in_lkappa_representation(
            cache,
            &mut |cache, agent_type, site1, site2| {
                pattern_group_action::is_pattern_invariant_internal_states_permutation(
                    Some(parameters),
                    env,
                    agent_type,
                    site1,
                    site2,
                    pid,
                    cache,
                )
            },
            &mut |cache, agent_type, site1, site2| {
                pattern_group_action::is_pattern_invariant_binding_states_permutation(
                    Some(parameters),
                    env,
                    agent_type,
                    site1,
                    site2,
                    pid,
                    cache,
                )
            },
            &mut |cache, agent_type, site1, site2| {
                pattern_group_action::is_pattern_invariant_full_states_permutation(
                    Some(parameters),
                    env,
                    agent_type,
                    site1,
                    site2,
                    pid,
                    cache,
                )
            },
            &mut algs,
        );
        if let Err(e) = r {
            err = Some(e);
        }
    });
    if let Some(e) = err {
        return Err(e);
    }
    let algs: Vec<SitePartition<usize>> = algs.iter().map(symmetries_sig::clean).collect();
    print_symmetries_gen(
        parameters,
        env,
        contact_map,
        &partitioned_contact_map,
        &partitioned_contact_map_in_lkappa,
        &refined,
        &refined_init,
        &algs,
    )?;
    Ok(SymmetriesT { rules: refined, rules_and_initial_states: Some(refined_init), rules_and_alg_expr: Some(algs) })
}

/// `initial_value_of_arrays cannonic_list arrays`
fn initial_value_of_arrays<'a>(
    list: impl Iterator<Item = &'a (usize, Rc<RuleModeMap<AffCombination>>, i64)>,
    arrays: &mut Arrays,
) -> KResult<()> {
    for (i, rate_map, convention_rule) in list {
        let i = *i;
        arrays.correct[i] = *convention_rule;
        arrays.rate[i] = rule_modes::sum_map(&mut |a, b| affine_combinations::sum(a, b), &arrays.rate[i], rate_map)?;
        arrays.to_be_checked[i] = true;
    }
    Ok(())
}

/// The refinement by the rules (`check_invariance_internal_states`,
/// `check_invariance_binding_states`, `check_invariance_both` with
/// `check_invariance_gen`)
fn refine_with_rules(
    targs: TraceArgs<'_>,
    cache: &mut LCache,
    rules: &mut Rules,
    hash_and_rule_list: &[(usize, RuleRef)],
    arrays: &mut Arrays,
    partition: &mut [SitePartition<usize>],
) -> KResult<()> {
    struct St<'a, 'b, 'c> {
        cache: &'a mut LCache,
        rules: &'a mut Rules<'c>,
        arrays: &'a mut Arrays,
        list: &'a [(usize, RuleRef)],
        targs: TraceArgs<'b>,
    }
    fn check(st: &mut St<'_, '_, '_>, kind: Kind, agent_type: usize, site1: usize, site2: usize) -> KResult<bool> {
        // UB-136 (fixed): the visited marks are local to this candidate
        // permutation (`check_orbit` takes the rules of a visited orbit
        // out): each orbit is checked once, and the next candidate starts
        // from the marks of `initial_value_of_arrays` again
        let mut visited = st.arrays.to_be_checked.clone();
        for (hash, rule) in st.list {
            let id = *hash;
            if *visited.get(id).ok_or_else(KappaError::index_out_of_bounds)? {
                let rule = st.rules.get_mut(rule);
                let b = lkappa_group_action::check_orbit_permutation(
                    st.targs,
                    kind,
                    agent_type,
                    site1,
                    site2,
                    rule,
                    &st.arrays.correct,
                    &st.arrays.rate,
                    st.cache,
                    &mut st.arrays.counter,
                    &mut visited,
                )?;
                if !b {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    let mut st = St { cache, rules, arrays, list: hash_and_rule_list, targs };
    refine_partitioned_contact_map_in_lkappa_representation(
        &mut st,
        &mut |st, a, s1, s2| check(st, Kind::Internal, a, s1, s2),
        &mut |st, a, s1, s2| check(st, Kind::Binding, a, s1, s2),
        &mut |st, a, s1, s2| check(st, Kind::Full, a, s1, s2),
        partition,
    )
}

/// `print_symmetries_gen`
#[allow(clippy::too_many_arguments)]
fn print_symmetries_gen(
    parameters: &Parameters,
    env: &Model,
    contact_map: &ConnectedComponent,
    partitioned_contact_map: &BTreeMap<String, SitePartition<String>>,
    partitioned_contact_map_in_lkappa: &[SitePartition<usize>],
    refined: &[SitePartition<usize>],
    refined_init: &[SitePartition<usize>],
    refined_alg: &[SitePartition<usize>],
) -> KResult<()> {
    if !get_trace(parameters) {
        return Ok(());
    }
    let logger = get_logger(parameters);
    loggers::print_string(logger, "Contact map");
    print_newline(logger);
    print_contact_map(parameters, contact_map);
    loggers::print_string(logger, "Partitioned contact map");
    print_newline(logger);
    print_partitioned_contact_map(parameters, partitioned_contact_map)?;
    loggers::print_string(logger, "Partitioned contact map (LKAPPA)");
    print_newline(logger);
    print_partitioned_contact_map_in_lkappa(logger, env, partitioned_contact_map_in_lkappa)?;
    loggers::print_string(logger, "With predicate (LKAPPA)");
    print_newline(logger);
    print_partitioned_contact_map_in_lkappa(logger, env, refined)?;
    loggers::print_string(logger, "With predicate (LKAPPA) init");
    print_newline(logger);
    print_partitioned_contact_map_in_lkappa(logger, env, refined_init)?;
    loggers::print_string(logger, "With predicate (LKAPPA) algebra expression");
    print_newline(logger);
    print_partitioned_contact_map_in_lkappa(logger, env, refined_alg)?;
    Ok(())
}

/// `Alg_expr.extract_connected_components` (an OCaml list: the last
/// mixture first)
fn extract_connected_components<'a>(e: &'a Annoted<PAlgExpr>, acc: &mut Vec<&'a Vec<Vec<Id>>>) {
    use kappa_terms::alg_expr::{AlgExpr as E, BoolExpr as B};
    fn b<'a>(x: &'a Annoted<kappa_terms::primitives::PBoolExpr>, acc: &mut Vec<&'a Vec<Vec<Id>>>) {
        match &x.0 {
            B::True | B::False => {}
            B::BinBoolOp(_, a, c) => {
                b(a, acc);
                b(c, acc);
            }
            B::UnBoolOp(_, a) => b(a, acc),
            B::CompareOp(_, a, c) => {
                extract_connected_components(a, acc);
                extract_connected_components(c, acc);
            }
        }
    }
    match &e.0 {
        E::BinAlgOp(_, a, c) => {
            extract_connected_components(a, acc);
            extract_connected_components(c, acc);
        }
        E::UnAlgOp(_, a) | E::DiffToken(a, _) | E::DiffKappaInstance(a, _) => extract_connected_components(a, acc),
        E::AlgVar(_) | E::Const(_) | E::TokenId(_) | E::StateAlgOp(_) => {}
        E::KappaInstance(i) => acc.push(i),
        E::If(cond, yes, no) => {
            b(cond, acc);
            extract_connected_components(yes, acc);
            extract_connected_components(no, acc);
        }
    }
}

/// `Alg_expr_extra.fold_over_mix_in_alg_expr f expr accu`
fn fold_over_mix_in_alg_expr(expr: &Annoted<PAlgExpr>, f: &mut dyn FnMut(Id)) {
    let mut l = Vec::new();
    extract_connected_components(expr, &mut l);
    for mix in l.iter().rev() {
        for array in mix.iter() {
            for pid in array {
                f(*pid);
            }
        }
    }
}

/// `Alg_expr_extra.fold_over_mixtures_in_alg_exprs f model accu`
pub fn fold_over_mixtures_in_alg_exprs(model: &Model, f: &mut dyn FnMut(Id)) {
    for (_, mix) in model.algs.decls() {
        fold_over_mix_in_alg_expr(mix, f);
    }
    for mix in &model.observables {
        fold_over_mix_in_alg_expr(mix, f);
    }
    for r in &model.rules {
        fold_over_mix_in_alg_expr(&r.rate, f);
        if let Some((expr, _)) = &r.unary_rate {
            fold_over_mix_in_alg_expr(expr, f);
        }
        for (expr, _) in &r.delta_tokens {
            fold_over_mix_in_alg_expr(expr, f);
        }
    }
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

/// The key of `CcMap` (OCaml's `compare` on `Pattern.cc`: its
/// `nodes_by_type`, the tree of its `nodes` and its navigation)
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct CcKey(Vec<u8>);

fn cc_key(cc: &Cc) -> CcKey {
    let mut o = Vec::new();
    o.extend_from_slice(format!("{:?}", cc.nodes_by_type).as_bytes());
    o.push(0);
    o.extend_from_slice(format!("{:?}", cc.nodes.shape()).as_bytes());
    o.push(0);
    o.extend_from_slice(format!("{:?}", cc.nodes.bindings()).as_bytes());
    o.push(0);
    o.extend_from_slice(format!("{:?}", cc.recogn_nav).as_bytes());
    CcKey(o)
}

/// `cache`
#[derive(Debug, Clone, Default)]
pub struct SymCache {
    rep: BTreeMap<CcKey, Rc<Cc>>,
    equiv_class: BTreeMap<Id, (i64, Vec<(Id, i64)>)>,
}

/// `empty_cache ()`
pub fn empty_cache() -> SymCache {
    SymCache::default()
}

/// `representative ?parameters ~env cache rule_cache preenv_cache
/// symmetries species`
pub fn representative(
    parameters: Option<&Parameters>,
    env: &Model,
    cache: &mut SymCache,
    rule_cache: &mut LCache,
    preenv_cache: PreEnv,
    symmetries: &Reduction,
    species: Rc<Cc>,
) -> KResult<(PreEnv, Rc<Cc>)> {
    match symmetries {
        Reduction::Ground => Ok((preenv_cache, species)),
        Reduction::Forward(sym) | Reduction::Backward(sym) => {
            let key = cc_key(&species);
            if let Some(s) = cache.rep.get(&key) {
                return Ok((preenv_cache, s.clone()));
            }
            let (preenv_cache, species2) =
                pattern_group_action::normalize_species(parameters, env, rule_cache, preenv_cache, sym, species)?;
            cache.rep.insert(key, species2.clone());
            Ok((preenv_cache, species2))
        }
    }
}

/// `equiv_class ?parameters ~env array cache rule_cache preenv_cache
/// symmetries pattern`
pub fn equiv_class(
    parameters: Option<&Parameters>,
    env: &Model,
    array: &mut DynArray<bool>,
    cache: &mut SymCache,
    rule_cache: &mut LCache,
    preenv_cache: PreEnv,
    symmetries: &Reduction,
    pattern: Id,
) -> KResult<(PreEnv, (i64, Vec<(Id, i64)>))> {
    match symmetries {
        Reduction::Ground => Ok((preenv_cache, (1, vec![(pattern, 1)]))),
        Reduction::Forward(partitions) | Reduction::Backward(partitions) => {
            if let Some(c) = cache.equiv_class.get(&pattern) {
                return Ok((preenv_cache, c.clone()));
            }
            let p = |i: usize| -> KResult<&SitePartition<usize>> { partitions.get(i).ok_or_else(KappaError::index_out_of_bounds) };
            let gi = |a: usize| Ok(p(a)?.over_internal_states.clone());
            let gb = |a: usize| Ok(p(a)?.over_binding_states.clone());
            let gf = |a: usize| Ok(p(a)?.over_full_states.clone());
            let (preenv_cache, equiv) = pattern_group_action::equiv_class_of_a_pattern(
                parameters,
                env,
                &gi,
                &gb,
                &gf,
                rule_cache,
                preenv_cache,
                array,
                pattern,
            )?;
            let w_list: Vec<i64> = equiv.iter().rev().map(|x| x.1).collect();
            let lcm = fractions::lcm(&w_list)?;
            // `List.rev_map (fun (a, b) -> a, lcm / b)`
            let mut equiv2: Vec<(Id, i64)> = Vec::with_capacity(equiv.len());
            for (a, b) in &equiv {
                let w = ocaml_compat::int63::div(lcm, *b).map_err(|_| KappaError::Exn("Division_by_zero".into()))?;
                equiv2.push((*a, w));
            }
            equiv2.reverse();
            let w = equiv2.iter().fold(0i64, |w2, (_, w)| w2 + w);
            let equiv_class_w = (w, equiv2.clone());
            for (id, _) in &equiv2 {
                cache.equiv_class.insert(*id, equiv_class_w.clone());
            }
            Ok((preenv_cache, (w, equiv2)))
        }
    }
}

/// `print_symmetries ~parameters ~env symmetries`
pub fn print_symmetries(parameters: &Parameters, env: &Model, symmetries: &SymmetriesT) -> KResult<()> {
    let log = get_logger(parameters);
    loggers::print_string(log, "Symmetries:");
    print_newline(log);
    loggers::print_string(log, "In rules:");
    print_newline(log);
    print_partitioned_contact_map_in_lkappa(log, env, &symmetries.rules)?;
    if let Some(sym) = &symmetries.rules_and_initial_states {
        loggers::print_string(log, "In rules and initial states:");
        print_newline(log);
        print_partitioned_contact_map_in_lkappa(log, env, sym)?;
    }
    if let Some(sym) = &symmetries.rules_and_alg_expr {
        loggers::print_string(log, "In rules and algebraic expression:");
        print_newline(log);
        print_partitioned_contact_map_in_lkappa(log, env, sym)?;
    }
    Ok(())
}
