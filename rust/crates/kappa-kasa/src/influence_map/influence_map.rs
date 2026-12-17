//! Port of core/KaSa_rep/influence_map/influence_map.ml (`Influence_map`):
//! the raw (Low accuracy) influence map, from the quarks.
//!
//! `generic_add fold2_common agent_diag rule_diag ... n a b map`: for every
//! key common to the two quark storages `a` (modifications) and `b`
//! (tests), every rule `r` of `a` and `r'` of `b` (shifted by `n`: `n =
//! nrules` when `b` holds variables), the labels `a(r) x b(r')` are added to
//! the couple of `(r, r' + n)` (without the diagonal when `agent_diag` is
//! false and `r = r' + n`). An empty couple is not stored.

use crate::frontend::cckappa_sig::KappaHandler;
use crate::frontend::influence_labels::{self as labels, LabelSet};
use crate::frontend::quark_type::{
    CounterMapStorage, DeadSiteMapStorage, InfluenceMap, KaSimSiteMap, Quarks, RuleLabels, RuleStorage,
    SiteMapStorage, StringMap,
};
use crate::frontend::ckappa_sig::{AgentTypeQuickNearlyInfIntStorageImperatif, CRuleId};
use crate::ok;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::Storage;
use kappa_toolset::map_wrapper::map as wmap;

/// `local_trace`
pub const LOCAL_TRACE: bool = false;

/// the body of `generic_add` for one common key: the two rule storages
fn add_rules(
    parameters: &Parameters,
    error: Errors,
    agent_diag: bool,
    rule_diag: bool,
    n: i64,
    a: &RuleLabels,
    b: &RuleLabels,
    map: InfluenceMap,
) -> Result<(Errors, InfluenceMap), Exn> {
    RuleStorage::fold(
        parameters,
        error,
        &mut |parameters, error, rule: CRuleId, a: LabelSet, map: InfluenceMap| {
            RuleStorage::fold(
                parameters,
                error,
                &mut |parameters, error, rule2: CRuleId, a2: LabelSet, map: InfluenceMap| {
                    let rule2 = rule2 + n;
                    if !rule_diag && rule == rule2 {
                        return Ok((error, map));
                    }
                    let key = (rule, rule2);
                    let old = map.find_default(labels::empty_couple(), &key);
                    let (error, couple) =
                        labels::add_couple(parameters, error, agent_diag || rule != rule2, &a, &a2, old);
                    Ok((error, if labels::is_empty_couple(&couple) { map } else { map.add_owned(key, couple) }))
                },
                b,
                map,
            )
        },
        a,
        map,
    )
}

/// `generic_add` over a storage module `S` (its `fold2_common`)
fn generic_add<S: Storage>(
    agent_diag: bool,
    rule_diag: bool,
    parameters: &Parameters,
    error: Errors,
    n: i64,
    a: &S::T<RuleLabels>,
    b: &S::T<RuleLabels>,
    map: InfluenceMap,
) -> (Errors, InfluenceMap) {
    ok(S::fold2_common(
        parameters,
        error,
        &mut |parameters, error, _k, a: RuleLabels, b: RuleLabels, map: InfluenceMap| {
            add_rules(parameters, error, agent_diag, rule_diag, n, &a, &b, map)
        },
        a,
        b,
        map,
    ))
}

/// `generic_add (StringMap.fold2_sparse_with_logs Exception.wrap)`
fn generic_add_string(
    agent_diag: bool,
    rule_diag: bool,
    parameters: &Parameters,
    error: Errors,
    n: i64,
    a: &StringMap<RuleLabels>,
    b: &StringMap<RuleLabels>,
    map: InfluenceMap,
) -> (Errors, InfluenceMap) {
    wmap::fold2_sparse(
        parameters,
        error,
        &mut |parameters, error, _k, a, b, map| {
            ok(add_rules(parameters, error, agent_diag, rule_diag, n, a, b, map))
        },
        a,
        b,
        map,
    )
}

/// `generic_add fold_site` (agent storage, then the sparse fold of the
/// site maps)
fn generic_add_site(
    agent_diag: bool,
    rule_diag: bool,
    parameters: &Parameters,
    error: Errors,
    n: i64,
    a: &<AgentTypeQuickNearlyInfIntStorageImperatif as Storage>::T<KaSimSiteMap<RuleLabels>>,
    b: &<AgentTypeQuickNearlyInfIntStorageImperatif as Storage>::T<KaSimSiteMap<RuleLabels>>,
    map: InfluenceMap,
) -> (Errors, InfluenceMap) {
    ok(AgentTypeQuickNearlyInfIntStorageImperatif::fold2_common(
        parameters,
        error,
        &mut |parameters, error, _k, a: KaSimSiteMap<RuleLabels>, b: KaSimSiteMap<RuleLabels>, map: InfluenceMap| {
            Ok(wmap::fold2_sparse(
                parameters,
                error,
                &mut |parameters, error, _k, a, b, map| {
                    ok(add_rules(parameters, error, agent_diag, rule_diag, n, a, b, map))
                },
                &a,
                &b,
                map,
            ))
        },
        a,
        b,
        map,
    ))
}

/// `compute_influence_map parameters error handler quark_maps nrules`
pub fn compute_influence_map(
    parameters: &Parameters,
    error: Errors,
    _handler: &KappaHandler,
    q: &Quarks,
    nrules: i64,
) -> (Errors, InfluenceMap, InfluenceMap) {
    type Ag = AgentTypeQuickNearlyInfIntStorageImperatif;
    type Si = SiteMapStorage;
    let p = parameters;
    let wake = InfluenceMap::empty();
    let inhib = InfluenceMap::empty();
    let (error, wake) = generic_add::<Ag>(true, true, p, error, 0, &q.agent_modif_plus, &q.agent_test, wake);
    let (error, wake) = generic_add::<Ag>(true, true, p, error, nrules, &q.agent_modif_plus, &q.agent_var_plus, wake);
    let (error, inhib) =
        generic_add::<Ag>(true, true, p, error, nrules, &q.agent_modif_plus, &q.agent_var_minus, inhib);
    let (error, wake) = generic_add::<Si>(true, true, p, error, 0, &q.site_modif_plus, &q.site_test, wake);
    let (error, wake) =
        generic_add::<Si>(true, true, p, error, 0, &q.site_modif_bound_plus, &q.site_test_bound, wake);
    let (error, wake) = generic_add::<Si>(true, true, p, error, nrules, &q.site_modif_plus, &q.site_var_plus, wake);
    let (error, wake) =
        generic_add::<Si>(true, true, p, error, nrules, &q.site_modif_bound_plus, &q.site_bound_var_plus, wake);
    let (error, inhib) =
        generic_add::<Si>(true, true, p, error, nrules, &q.site_modif_plus, &q.site_var_minus, inhib);
    let (error, inhib) =
        generic_add::<Si>(true, true, p, error, nrules, &q.site_modif_bound_plus, &q.site_bound_var_minus, inhib);
    let (error, inhib) = generic_add::<Ag>(false, true, p, error, 0, &q.agent_modif_minus, &q.agent_test, inhib);
    let (error, inhib) = generic_add::<Si>(false, true, p, error, 0, &q.site_modif_minus, &q.site_test, inhib);
    let (error, inhib) =
        generic_add::<Si>(false, true, p, error, 0, &q.site_modif_bound_minus, &q.site_test_bound, inhib);
    let (error, inhib) =
        generic_add::<Ag>(false, true, p, error, nrules, &q.agent_modif_minus, &q.agent_var_plus, inhib);
    let (error, inhib) =
        generic_add::<Si>(false, true, p, error, nrules, &q.site_modif_bound_minus, &q.site_bound_var_plus, inhib);
    let (error, inhib) =
        generic_add::<Si>(false, true, p, error, nrules, &q.site_modif_minus, &q.site_var_plus, inhib);
    let (error, wake) =
        generic_add::<Ag>(true, true, p, error, nrules, &q.agent_modif_minus, &q.agent_var_minus, wake);
    let (error, wake) =
        generic_add::<Si>(true, true, p, error, nrules, &q.site_modif_minus, &q.site_var_minus, wake);
    let (error, wake) =
        generic_add::<Si>(true, true, p, error, nrules, &q.site_modif_bound_minus, &q.site_bound_var_minus, wake);
    let (error, inhib) = generic_add_string(false, true, p, error, nrules, &q.dead_agent, &q.dead_agent_plus, inhib);
    let (error, inhib) = generic_add_string(false, true, p, error, 0, &q.dead_agent_minus, &q.dead_agent, inhib);
    let (error, wake) = generic_add_string(false, true, p, error, nrules, &q.dead_agent, &q.dead_agent_minus, wake);
    let (error, inhib) = generic_add_site(false, true, p, error, 0, &q.dead_sites_minus, &q.dead_sites, inhib);
    let (error, inhib) = generic_add_site(false, true, p, error, nrules, &q.dead_sites, &q.dead_sites_plus, inhib);
    let (error, wake) = generic_add_site(false, true, p, error, nrules, &q.dead_sites, &q.dead_sites_minus, wake);
    let (error, inhib) =
        generic_add::<DeadSiteMapStorage>(false, true, p, error, 0, &q.dead_states_minus, &q.dead_states, inhib);
    let (error, inhib) =
        generic_add::<DeadSiteMapStorage>(false, true, p, error, 0, &q.dead_states, &q.dead_states_plus, inhib);
    let (error, wake) =
        generic_add::<DeadSiteMapStorage>(false, true, p, error, 0, &q.dead_states, &q.dead_states_minus, wake);
    let (error, wake) =
        generic_add::<CounterMapStorage>(false, true, p, error, 0, &q.counter_delta_plus, &q.counter_test_leq, wake);
    let (error, wake) =
        generic_add::<CounterMapStorage>(false, true, p, error, 0, &q.counter_delta_minus, &q.counter_test_geq, wake);
    let (error, inhib) =
        generic_add::<CounterMapStorage>(false, true, p, error, 0, &q.counter_delta_minus, &q.counter_test_leq, inhib);
    let (error, inhib) =
        generic_add::<CounterMapStorage>(false, true, p, error, 0, &q.counter_delta_plus, &q.counter_test_geq, inhib);
    (error, wake, inhib)
}
