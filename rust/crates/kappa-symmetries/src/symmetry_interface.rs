//! Port of core/symmetries/symmetry_interface.ml: the network interface
//! of the symmetries. Phase 8d ports what KaSa uses (the species of the
//! initial states, `detect_symmetries`, `print_symmetries`) and the
//! caches; the KaDE compilation record and its printers come with
//! Phase 9 (they need `Ode_args` and the KaDE command line).

use crate::lkappa_auto::{self, LCache};
use crate::symmetries::{self, SymCache};
use crate::dyn_array::DynArray;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_params::remanent_parameters_sig::RateConvention;
use kappa_sitegraph::edges::Edges;
use kappa_sitegraph::signature::Signatures;
use kappa_terms::contact_map::ContactMap;
use kappa_terms::matching::Matching;
use kappa_terms::model::Model;
use kappa_terms::pattern::{Cc, PreEnv};
use kappa_terms::pattern_decompiler;
use kappa_terms::primitives::transformation::Transformation;
use kappa_terms::primitives::ElementaryRule;
use std::rc::Rc;

/// `cache`
#[derive(Debug, Clone)]
pub struct Cache {
    pub cc_cache: PreEnv,
    pub rule_cache: LCache,
    pub representative_cache: SymCache,
    pub seen_rule: DynArray<bool>,
    pub seen_pattern: DynArray<bool>,
    pub seen_species: DynArray<bool>,
    pub correcting_coef: DynArray<Option<i64>>,
    pub n_cc: DynArray<Option<i64>>,
}

/// `empty_cache` (on the domain of `env`)
pub fn empty_cache(env: &Model) -> Cache {
    Cache {
        cc_cache: PreEnv::of_env(env.domain()),
        rule_cache: lkappa_auto::init_cache(),
        representative_cache: symmetries::empty_cache(),
        seen_pattern: DynArray::create(1, false),
        seen_rule: DynArray::create(1, false),
        seen_species: DynArray::create(1, false),
        n_cc: DynArray::create(1, None),
        correcting_coef: DynArray::create(1, None),
    }
}

/// `connected_components_of_mixture_sigs ~debug_mode sigs cache
/// contact_map_int e`
pub fn connected_components_of_mixture_sigs(
    debug_mode: bool,
    sigs: &Signatures,
    cache: PreEnv,
    contact_map_int: &ContactMap,
    e: &mut Edges,
) -> KResult<(PreEnv, Vec<Rc<Cc>>)> {
    pattern_decompiler::patterns_of_mixture(debug_mode, contact_map_int, sigs, cache, e)
}

/// `apply_sigs ~debug_mode env rule inj_nodes mix` on a dummy instance
/// store (`Rule_interpreter.apply_negative_transformation` /
/// `apply_positive_transformation` on the graph only)
pub fn apply_sigs(debug_mode: bool, env: &Model, rule: &ElementaryRule, inj_nodes: &Matching, mix: &mut Edges) -> KResult<()> {
    let empty = Map::empty();
    let mut concrete_removed = Vec::with_capacity(rule.removed.len());
    for t in &rule.removed {
        concrete_removed.push(t.concretize(debug_mode, inj_nodes, &empty)?);
    }
    // side effects: an OCaml list (head first)
    let mut side_effects: Vec<(kappa_sitegraph::agent::Agent, usize)> = Vec::new();
    for t in &concrete_removed {
        match t {
            Transformation::Agent((id, _)) => mix.remove_agent(*id)?,
            Transformation::Freed(((id, _), s)) => mix.remove_free(*id, *s)?,
            Transformation::Linked(((id, _), s), ((id2, _), s2)) => {
                mix.remove_link(*id, *s, *id2, *s2)?;
            }
            Transformation::NegativeWhatEver(n) => {
                if side_effects.contains(n) {
                    side_effects.retain(|x| x != n);
                } else {
                    let ((id, _), s) = *n;
                    match mix.link_destination(id, s)? {
                        None => mix.remove_free(id, s)?,
                        Some((nc2, s2)) => {
                            mix.remove_link(id, s, nc2.0, s2)?;
                            side_effects.insert(0, (nc2, s2));
                        }
                    }
                }
            }
            Transformation::PositiveInternalized(..) => {
                return Err(KappaError::internal("PositiveInternalized in negative update", &Loc::dummy()))
            }
            Transformation::NegativeInternalized(((id, _), s)) => {
                mix.remove_internal(*id, *s)?;
            }
        }
    }
    let mut inj_fresh: Map<usize, usize> = Map::empty();
    for t in &rule.inserted {
        match t {
            Transformation::Agent(n) => {
                let ty = n.get_type();
                let id = mix.add_agent(None, env.signatures(), ty)?;
                match n {
                    kappa_terms::matching::Place::Existing(..) => {
                        return Err(KappaError::Failure("Rule_interpreter.new_place".into()))
                    }
                    kappa_terms::matching::Place::Fresh(_, fid) => inj_fresh = inj_fresh.add(*fid, id),
                }
            }
            Transformation::Freed((n, s)) => {
                let nc = n.concretize(debug_mode, inj_nodes, &inj_fresh)?;
                mix.add_free(nc.0, *s)?;
                side_effects.retain(|x| *x != (nc, *s));
            }
            Transformation::Linked((n, s), (n2, s2)) => {
                let nc = n.concretize(debug_mode, inj_nodes, &inj_fresh)?;
                let nc2 = n2.concretize(debug_mode, inj_nodes, &inj_fresh)?;
                mix.add_link(nc, *s, nc2, *s2)?;
                side_effects.retain(|x| *x != (nc, *s) && *x != (nc2, *s2));
            }
            Transformation::NegativeWhatEver(_) => {
                return Err(KappaError::internal("NegativeWhatEver in positive update", &Loc::dummy()))
            }
            Transformation::PositiveInternalized(n, s, i) => {
                let nc = n.concretize(debug_mode, inj_nodes, &inj_fresh)?;
                mix.add_internal(nc.0, *s, *i)?;
            }
            Transformation::NegativeInternalized(_) => {
                return Err(KappaError::internal("NegativeInternalized in positive update", &Loc::dummy()))
            }
        }
    }
    for ((id, _), s) in &side_effects {
        mix.add_free(*id, *s)?;
    }
    Ok(())
}

/// `mixture_of_init_sigs ~debug_mode env c` (`disjoint_union_sigs [] `:
/// an empty matching on an empty graph without connected components)
pub fn mixture_of_init_sigs(debug_mode: bool, env: &Model, c: &ElementaryRule) -> KResult<Edges> {
    let mut m = Edges::empty(false);
    apply_sigs(debug_mode, env, c, &Matching::empty(), &mut m)?;
    Ok(m)
}

/// `species_of_initial_state_env ~debug_mode env contact_map_int cache
/// list`: the species of the initial states, as an OCaml list
pub fn species_of_initial_state_env<B>(
    debug_mode: bool,
    env: &Model,
    contact_map_int: &ContactMap,
    cache: PreEnv,
    list: &[(B, ElementaryRule)],
) -> KResult<(PreEnv, Vec<Rc<Cc>>)> {
    let sigs = env.signatures();
    let mut cache = cache;
    // OCaml list, head at the end
    let mut out: Vec<Rc<Cc>> = Vec::new();
    for (_, r) in list {
        let mut b = mixture_of_init_sigs(debug_mode, env, r)?;
        let (cache2, acc) = connected_components_of_mixture_sigs(debug_mode, sigs, cache, contact_map_int, &mut b)?;
        cache = cache2;
        // `List.rev_append acc list`
        out.extend(acc);
    }
    out.reverse();
    Ok((cache, out))
}

/// `divide_rule_rate_by` of the network interface for a rule rate
/// convention (cached per syntactic rule)
pub fn divide_rule_rate_by(cache: &mut Cache, env: &Model, rule_rate_convention: RateConvention, rule: &ElementaryRule) -> KResult<i64> {
    if let Some(n) = cache.correcting_coef.get(rule.syntactic_rule) {
        return Ok(n);
    }
    let n = match rule_rate_convention {
        RateConvention::Common => return Err(crate::assert_false("symmetry_interface.ml", 639, 38)),
        RateConvention::NoCorrection => 1,
        RateConvention::Biochemist | RateConvention::DivideByNbrOfAutosInLhs => {
            let i = rule.syntactic_rule.checked_sub(1).ok_or_else(KappaError::index_out_of_bounds)?;
            let lkappa_rule = &env.ast_rules.get(i).ok_or_else(KappaError::index_out_of_bounds)?.2 .0;
            lkappa_auto::nauto(rule_rate_convention, &mut cache.rule_cache, lkappa_rule)?
        }
    };
    cache.correcting_coef.set(rule.syntactic_rule, Some(n));
    Ok(n)
}

/// `init_bwd_bisim_info red`
pub fn init_bwd_bisim_info(red: symmetries::EquivalenceClasses) -> crate::lkappa_group_action::BwdBisimInfo {
    crate::lkappa_group_action::BwdBisimInfo { partitions: red, seen: DynArray::create(1, false), cache: lkappa_auto::init_cache() }
}
