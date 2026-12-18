//! Port of core/KaSa_rep/reachability_analysis/counters_domain_static.ml:
//! the static information of the counters domain (the packs of sites that
//! a counter depends on, merged by a union-find, the restrictions (tests
//! and assignments) of each rule per agent and counter, and the views of
//! the created agents).

use kappa_kasa::frontend::cckappa_sig::{Agent, Compil, EnrichedRule, IntervalAgent, KappaHandler, Port, ProperAgent};
use kappa_kasa::frontend::ckappa_sig::{
    AgentIdMap, AgentSiteSet, AgentSiteStorage, AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif as AgentSiteQuick,
    CAgentId, CAgentName, CSiteName, CState, Interval, NearlyInf, QuickNearlyInf, SiteMap, SiteSet,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_numerical::counters_domain_type::{empty_restriction, AgentSiteQuickStorage, ComparisonOp, Restriction, Static};
use kappa_numerical::occu1::Trans;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{
    NearlyInfImperatif, NearlyInfIntIntStorageImperatifImperatif as AgentSiteNI, QuickNearlyInfImperatif, Storage,
    R,
};
use kappa_toolset::map_wrapper::{map, set};
use kappa_toolset::union_find::UnionFind;

const FILE: &str = "core/KaSa_rep/reachability_analysis/counters_domain_static.ml";

/// `EQUREL`
type Equrel = UnionFind<AgentSiteNI>;
type EquT = AgentSiteStorage<(CAgentName, CSiteName)>;

type Packs = NearlyInf<NearlyInf<SiteSet>>;
type Backward = AgentSiteStorage<SiteSet>;
pub type AgentRestriction = QuickNearlyInf<Restriction>;
pub type RuleRestriction = NearlyInf<AgentRestriction>;
type Creation = AgentSiteQuickStorage<Vec<Vec<(Trans, i64)>>>;

fn add_relation_one_step(
    parameters: &Parameters,
    error: Errors,
    agent_name: CAgentName,
    source: CSiteName,
    target: CSiteName,
    array: Backward,
) -> R<(Errors, Backward)> {
    let (error, old_set) = AgentSiteNI::unsafe_get(parameters, error, (agent_name, source), &array)?;
    let old_set = old_set.unwrap_or_else(set::empty);
    let (error, new_set) = set::add_when_not_in(parameters, error, target, &old_set);
    AgentSiteNI::set(parameters, error, (agent_name, source), new_set, array)
}

fn add_relation_two_steps(
    parameters: &Parameters,
    error: Errors,
    agent_name: CAgentName,
    source: CSiteName,
    target: CSiteName,
    array: Packs,
) -> R<(Errors, Packs)> {
    let (error, old_map) = match NearlyInfImperatif::unsafe_get(parameters, error, agent_name, &array)? {
        (error, None) => NearlyInfImperatif::create(parameters, error, 0)?,
        (error, Some(a)) => (error, a),
    };
    let (error, old_set) = NearlyInfImperatif::unsafe_get(parameters, error, source, &old_map)?;
    let old_set = old_set.unwrap_or_else(set::empty);
    let (error, new_set) = set::add_when_not_in(parameters, error, target, &old_set);
    let (error, new_map) = NearlyInfImperatif::set(parameters, error, source, new_set, old_map)?;
    NearlyInfImperatif::set(parameters, error, agent_name, new_map, array)
}

#[allow(clippy::type_complexity)]
fn add_dependence(
    parameters: &Parameters,
    error: Errors,
    agent_name: CAgentName,
    site: CSiteName,
    counter: CSiteName,
    acc: (AgentSiteSet, Packs, Backward, EquT),
) -> R<(Errors, (AgentSiteSet, Packs, Backward, EquT))> {
    let (counter_set, packs, backward_dependences, equivalence_relation) = acc;
    let (error, packs) = add_relation_two_steps(parameters, error, agent_name, counter, site, packs)?;
    let (error, counter_set) = set::add_when_not_in(parameters, error, (agent_name, counter), &counter_set);
    let (error, backward_dependences) =
        add_relation_one_step(parameters, error, agent_name, site, counter, backward_dependences)?;
    let (error, equivalence_relation) =
        Equrel::union_list(parameters, error, equivalence_relation, &[(agent_name, site), (agent_name, counter)])?;
    Ok((error, (counter_set, packs, backward_dependences, equivalence_relation)))
}

fn quotient_packs(parameters: &Parameters, error: Errors, packs: &Packs, equivalence: EquT) -> R<(Errors, EquT, Packs)> {
    let (error, agent_array) = NearlyInfImperatif::create(parameters, error, 1)?;
    let (error, (equivalence, packs)) = NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, agent_name, site_map: NearlyInf<SiteSet>, (equivalence, new_packs): (EquT, Packs)| {
            let (error, new_site_map) =
                match NearlyInfImperatif::unsafe_get(parameters, error, agent_name, &new_packs)? {
                    (error, None) => NearlyInfImperatif::create(parameters, error, 1)?,
                    (error, Some(a)) => (error, a),
                };
            let (error, (equivalence, new_site_map)) = NearlyInfImperatif::fold(
                parameters,
                error,
                &mut |parameters, error, site, pack: SiteSet, (equivalence, new_site_map): (EquT, NearlyInf<SiteSet>)| {
                    let (error, equivalence, (agent2, site2)) =
                        Equrel::get_representent(parameters, error, (agent_name, site), equivalence)?;
                    let (error, new_site_map) = if agent_name == agent2 {
                        let (error, old_pack_opt) = NearlyInfImperatif::unsafe_get(parameters, error, site2, &new_site_map)?;
                        let (error, new_pack) = match old_pack_opt {
                            None => (error, pack),
                            Some(old_pack) => set::union(parameters, error, &pack, &old_pack),
                        };
                        NearlyInfImperatif::set(parameters, error, site2, new_pack, new_site_map)?
                    } else {
                        warn(parameters, error, (FILE, 114), "", Exn::Exit, new_site_map)
                    };
                    Ok((error, (equivalence, new_site_map)))
                },
                &site_map,
                (equivalence, new_site_map),
            )?;
            let (error, new_agent_array) = NearlyInfImperatif::set(parameters, error, agent_name, new_site_map, new_packs)?;
            Ok((error, (equivalence, new_agent_array)))
        },
        packs,
        (equivalence, agent_array),
    )?;
    Ok((error, equivalence, packs))
}

fn quotient_back(parameters: &Parameters, error: Errors, back: &Backward, equivalence: EquT) -> R<(Errors, EquT, Backward)> {
    let (error, new_back) = AgentSiteNI::create(parameters, error, (1, 1))?;
    let (error, (equivalence, back)) = AgentSiteNI::fold(
        parameters,
        error,
        &mut |parameters, error, (agent_name, site), s: SiteSet, (equivalence, new_back): (EquT, Backward)| {
            let mut acc = (error, equivalence, set::empty());
            for key in set::elements(&s) {
                let (error, equivalence, new_set) = acc;
                let (error, equivalence, (agent_name2, key2)) =
                    Equrel::get_representent(parameters, error, (agent_name, key), equivalence)?;
                acc = if agent_name == agent_name2 {
                    let (error, new_set) = set::add_when_not_in(parameters, error, key2, &new_set);
                    (error, equivalence, new_set)
                } else {
                    let (error, ()) = warn(parameters, error, (FILE, 153), "", Exn::Exit, ());
                    (error, equivalence, new_set)
                };
            }
            let (error, equivalence, new_set) = acc;
            let (error, new_back) = AgentSiteNI::set(parameters, error, (agent_name, site), new_set, new_back)?;
            Ok((error, (equivalence, new_back)))
        },
        back,
        (equivalence, new_back),
    )?;
    Ok((error, equivalence, back))
}

fn quotient(parameters: &Parameters, error: Errors, packs: &Packs, backward: &Backward, equivalence: EquT) -> R<(Errors, EquT, Packs, Backward)> {
    let (error, equivalence, packs) = quotient_packs(parameters, error, packs, equivalence)?;
    let (error, equivalence, backward) = quotient_back(parameters, error, backward, equivalence)?;
    Ok((error, equivalence, packs, backward))
}

fn compute_packs(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
) -> R<(Errors, (AgentSiteSet, Packs, Backward))> {
    let (error, packs) = NearlyInfImperatif::create(parameters, error, 0)?;
    let (error, backward_dependences) = AgentSiteNI::create(parameters, error, (0, 0))?;
    let counter_set: AgentSiteSet = set::empty();
    let (error, equivalence_relation) = Equrel::create(parameters, error, (1, 1))?;
    let (error, (_counter_set_, packs, backward_dependences, equivalence_relation)) = NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, _rule_id, rule: EnrichedRule, acc: (AgentSiteSet, Packs, Backward, EquT)| {
            let rule = &rule.e_rule_c_rule;
            let actions = &rule.actions.translate_counters;
            let mut error = error;
            let mut agents_with_counters: AgentIdMap<Vec<CSiteName>> = map::empty();
            for (site_address, _) in actions {
                let (e, is_counter) =
                    handler::is_counter(parameters, error, handler, site_address.agent_type, site_address.site);
                error = e;
                if is_counter {
                    let ag_id = site_address.agent_index;
                    let (e, old) = map::find_default_without_logs(parameters, error, Vec::new(), &ag_id, &agents_with_counters);
                    let mut l = vec![site_address.site];
                    l.extend(old);
                    let (e, m) = map::add_or_overwrite(parameters, e, ag_id, l, &agents_with_counters);
                    error = e;
                    agents_with_counters = m;
                }
            }
            let mut acc = (error, acc);
            for (ag, list_of_counters) in map::bindings(&agents_with_counters) {
                let (error, a) = acc;
                acc = match QuickNearlyInfImperatif::unsafe_get(parameters, error, ag, &rule.rule_rhs.views)? {
                    (error, None) => (error, a),
                    (error, Some(Agent::Agent(ag))) => {
                        let agent_name = ag.agent_name;
                        let mut acc = (error, a);
                        for site in ag.agent_interface.keys() {
                            for counter in &list_of_counters {
                                let (error, a) = acc;
                                acc = add_dependence(parameters, error, agent_name, site, *counter, a)?;
                            }
                        }
                        acc
                    }
                    (error, Some(_)) => (error, a),
                };
            }
            Ok(acc)
        },
        &compil.rules,
        (counter_set, packs, backward_dependences, equivalence_relation),
    )?;
    let (error, _, packs, backward_dependences) =
        quotient(parameters, error, &packs, &backward_dependences, equivalence_relation)?;
    Ok((error, (_counter_set_, packs, backward_dependences)))
}

/// `fold_counter_dep backward f agent_type site remanent`
fn fold_counter_dep<A>(
    parameters: &Parameters,
    error: Errors,
    backward: &Backward,
    f: &mut dyn FnMut(&Parameters, Errors, CAgentName, CSiteName, CSiteName, A) -> R<(Errors, A)>,
    agent_type: CAgentName,
    site: CSiteName,
    remanent: A,
) -> R<(Errors, A)> {
    let (error, dep_counters) = AgentSiteNI::unsafe_get(parameters, error, (agent_type, site), backward)?;
    let dep_counters = dep_counters.unwrap_or_else(set::empty);
    let mut acc = (error, remanent);
    for counter in set::elements(&dep_counters) {
        let (error, remanent) = acc;
        acc = f(parameters, error, agent_type, counter, site, remanent)?;
    }
    Ok(acc)
}

fn add_generic_in_agent_description(
    parameters: &Parameters,
    error: Errors,
    update: &mut dyn FnMut(&mut Restriction),
    counter: CSiteName,
    agent_restriction: AgentRestriction,
) -> R<(Errors, AgentRestriction)> {
    let (error, counter_restriction) = QuickNearlyInfImperatif::unsafe_get(parameters, error, counter, &agent_restriction)?;
    let mut counter_restriction = counter_restriction.unwrap_or_else(empty_restriction);
    update(&mut counter_restriction);
    QuickNearlyInfImperatif::set(parameters, error, counter, counter_restriction, agent_restriction)
}

fn add_test_in_agent_description(
    parameters: &Parameters,
    error: Errors,
    test: (Trans, ComparisonOp, i64),
    counter: CSiteName,
    agent_restriction: AgentRestriction,
) -> R<(Errors, AgentRestriction)> {
    add_generic_in_agent_description(parameters, error, &mut |r| r.tests.insert(0, test), counter, agent_restriction)
}

fn add_invertible_action_in_agent_description(
    parameters: &Parameters,
    error: Errors,
    action: (Trans, i64),
    counter: CSiteName,
    agent_restriction: AgentRestriction,
) -> R<(Errors, AgentRestriction)> {
    add_generic_in_agent_description(
        parameters,
        error,
        &mut |r| r.invertible_assignments.insert(0, action),
        counter,
        agent_restriction,
    )
}

fn add_non_invertible_action_in_agent_description(
    parameters: &Parameters,
    error: Errors,
    action: (Trans, i64),
    counter: CSiteName,
    agent_restriction: AgentRestriction,
) -> R<(Errors, AgentRestriction)> {
    add_generic_in_agent_description(
        parameters,
        error,
        &mut |r| r.non_invertible_assignments.insert(0, action),
        counter,
        agent_restriction,
    )
}

fn get_agent_restriction(
    parameters: &Parameters,
    error: Errors,
    ag_id: CAgentId,
    restriction: &RuleRestriction,
) -> R<(Errors, AgentRestriction)> {
    match NearlyInfImperatif::unsafe_get(parameters, error, ag_id, restriction)? {
        (error, None) => QuickNearlyInfImperatif::create(parameters, error, 0),
        (error, Some(a)) => Ok((error, a)),
    }
}

/// `add_test` of `collect_tests`
fn add_test(
    parameters: &Parameters,
    error: Errors,
    backward: &Backward,
    agent_type: CAgentName,
    site: CSiteName,
    agent_restriction: AgentRestriction,
    state: CState,
    cmp: ComparisonOp,
    int: i64,
) -> R<(Errors, AgentRestriction)> {
    fold_counter_dep(
        parameters,
        error,
        backward,
        &mut |parameters, error, _agent_type, counter, site, agent_restriction| {
            let test = (Trans::Bool(site, state), cmp, int);
            add_test_in_agent_description(parameters, error, test, counter, agent_restriction)
        },
        agent_type,
        site,
        agent_restriction,
    )
}

fn add_counter_test(
    parameters: &Parameters,
    error: Errors,
    backward: &Backward,
    agent_type: CAgentName,
    site: CSiteName,
    agent_restriction: AgentRestriction,
    test: (Trans, ComparisonOp, i64),
) -> R<(Errors, AgentRestriction)> {
    fold_counter_dep(
        parameters,
        error,
        backward,
        &mut |parameters, error, _agent_type, counter, _site, agent_restriction| {
            add_test_in_agent_description(parameters, error, test, counter, agent_restriction)
        },
        agent_type,
        site,
        agent_restriction,
    )
}

fn collect_tests(
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    ag_id: CAgentId,
    ag: &IntervalAgent,
    backward: &Backward,
    restriction: RuleRestriction,
) -> R<(Errors, RuleRestriction)> {
    let agent_type = ag.agent_name;
    let (error, agent_restriction) = get_agent_restriction(parameters, error, ag_id, &restriction)?;
    let mut acc = (error, agent_restriction);
    for (site, port) in ag.agent_interface.bindings() {
        let (error, agent_restriction) = acc;
        let (error, is_counter) = handler::is_counter(parameters, error, handler, agent_type, site);
        if is_counter {
            acc = (error, agent_restriction);
            continue;
        }
        let interval = port.site_state;
        let (error, max_state) = handler::last_state_of_site(parameters, error, handler, agent_type, site);
        acc = match (interval.min, interval.max) {
            (Some(a), Some(b)) if a == b => {
                let mut k = 0;
                let mut acc = (error, agent_restriction);
                loop {
                    let (error, agent_restriction) = acc;
                    if k > max_state {
                        break add_counter_test(
                            parameters,
                            error,
                            backward,
                            agent_type,
                            site,
                            agent_restriction,
                            (Trans::Site(site), ComparisonOp::Eq, a),
                        )?;
                    }
                    acc = add_test(
                        parameters,
                        error,
                        backward,
                        agent_type,
                        site,
                        agent_restriction,
                        k,
                        ComparisonOp::Eq,
                        if k == a { 1 } else { 0 },
                    )?;
                    k += 1;
                }
            }
            (Some(a), Some(b)) if a == 1 && b == max_state => {
                let (error, agent_restriction) =
                    add_test(parameters, error, backward, agent_type, site, agent_restriction, 0, ComparisonOp::Eq, 0)?;
                add_counter_test(
                    parameters,
                    error,
                    backward,
                    agent_type,
                    site,
                    agent_restriction,
                    (Trans::Site(site), ComparisonOp::Gteq, 1),
                )?
            }
            _ => (error, agent_restriction),
        };
    }
    let (error, agent_restriction) = acc;
    NearlyInfImperatif::set(parameters, error, ag_id, agent_restriction, restriction)
}

fn add_action(
    parameters: &Parameters,
    error: Errors,
    backward: &Backward,
    agent_type: CAgentName,
    site: CSiteName,
    agent_restriction: AgentRestriction,
    state: CState,
    action: i64,
    invertible: bool,
) -> R<(Errors, AgentRestriction)> {
    fold_counter_dep(
        parameters,
        error,
        backward,
        &mut |parameters, error, _agent_type, counter, site, agent_restriction| {
            let action = (Trans::Bool(site, state), action);
            if invertible {
                add_invertible_action_in_agent_description(parameters, error, action, counter, agent_restriction)
            } else {
                add_non_invertible_action_in_agent_description(parameters, error, action, counter, agent_restriction)
            }
        },
        agent_type,
        site,
        agent_restriction,
    )
}

fn collect_updates(
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    ag_id: CAgentId,
    agl: &IntervalAgent,
    diff_agr: &ProperAgent<SiteMap<Port<Interval<CState>>>>,
    backward: &Backward,
    restriction: RuleRestriction,
) -> R<(Errors, RuleRestriction)> {
    let agent_type = agl.agent_name;
    let (error, agent_restriction) = get_agent_restriction(parameters, error, ag_id, &restriction)?;
    let (error, agent_restriction) = map::fold2(
        parameters,
        error,
        &mut |_, error, _, _: &Port<Interval<CState>>, agent_restriction: AgentRestriction| (error, agent_restriction),
        &mut |parameters, error, _, _: &Port<Interval<CState>>, agent_restriction: AgentRestriction| {
            warn(parameters, error, (FILE, 470), "", Exn::Exit, agent_restriction)
        },
        &mut |parameters,
              error,
              site: &CSiteName,
              portl: &Port<Interval<CState>>,
              portr: &Port<Interval<CState>>,
              agent_restriction: AgentRestriction| {
            let site = *site;
            let (error, is_counter) = handler::is_counter(parameters, error, handler, agent_type, site);
            if is_counter {
                return (error, agent_restriction);
            }
            let intervall = portl.site_state;
            let intervalr = portr.site_state;
            match (intervalr.min, intervalr.max) {
                (Some(ar), Some(br)) if ar == br => match (intervall.min, intervall.max) {
                    (Some(al), Some(bl)) if al == bl => {
                        let mut acc = (error, agent_restriction);
                        for (state, action) in [(ar, 1), (al, -1)] {
                            let (error, agent_restriction) = acc;
                            acc = ok(add_action(
                                parameters, error, backward, agent_type, site, agent_restriction, state, action, true,
                            ));
                        }
                        let (error, agent_restriction) = acc;
                        ok(fold_counter_dep(
                            parameters,
                            error,
                            backward,
                            &mut |parameters, error, _agent_type, counter, site, agent_restriction| {
                                let action = (Trans::Site(site), ocaml_compat::int63::sub(ar, al));
                                add_invertible_action_in_agent_description(
                                    parameters,
                                    error,
                                    action,
                                    counter,
                                    agent_restriction,
                                )
                            },
                            agent_type,
                            site,
                            agent_restriction,
                        ))
                    }
                    (Some(al), Some(bl)) => {
                        let mut list = Vec::new();
                        let mut seen = false;
                        let mut state = al;
                        while state <= bl {
                            if state == br {
                                list.insert(0, (state, 1));
                                seen = true;
                            } else {
                                list.insert(0, (state, 0));
                            }
                            state += 1;
                        }
                        let mut acc = (error, agent_restriction);
                        for (state, b) in list {
                            let (error, agent_restriction) = acc;
                            acc = ok(add_action(
                                parameters, error, backward, agent_type, site, agent_restriction, state, b, false,
                            ));
                        }
                        let (error, agent_restriction) = acc;
                        let (error, agent_restriction) = if seen {
                            (error, agent_restriction)
                        } else {
                            ok(add_action(parameters, error, backward, agent_type, site, agent_restriction, ar, 1, true))
                        };
                        ok(fold_counter_dep(
                            parameters,
                            error,
                            backward,
                            &mut |parameters, error, _agent_type, counter, site, agent_restriction| {
                                let action = (Trans::Site(site), ar);
                                add_non_invertible_action_in_agent_description(
                                    parameters,
                                    error,
                                    action,
                                    counter,
                                    agent_restriction,
                                )
                            },
                            agent_type,
                            site,
                            agent_restriction,
                        ))
                    }
                    _ => ok(add_action(parameters, error, backward, agent_type, site, agent_restriction, ar, 1, false)),
                },
                _ => warn(parameters, error, (FILE, 550), "", Exn::Exit, agent_restriction),
            }
        },
        &agl.agent_interface,
        &diff_agr.agent_interface,
        agent_restriction,
    );
    NearlyInfImperatif::set(parameters, error, ag_id, agent_restriction, restriction)
}

fn compute_rule_restrictions(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    backward: &Backward,
    compil: &Compil,
) -> R<(Errors, QuickNearlyInf<RuleRestriction>)> {
    let (error, rule_restrictions) = QuickNearlyInfImperatif::create(parameters, error, 0)?;
    NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, rule_id, rule: EnrichedRule, rule_restrictions: QuickNearlyInf<RuleRestriction>| {
            let (error, restriction) = match QuickNearlyInfImperatif::unsafe_get(parameters, error, rule_id, &rule_restrictions)? {
                (error, None) => NearlyInfImperatif::create(parameters, error, 0)?,
                (error, Some(a)) => (error, a),
            };
            let c_rule = &rule.e_rule_c_rule;
            let (error, restriction) = QuickNearlyInfImperatif::fold2(
                parameters,
                error,
                &mut |parameters, error, id, l_view: Agent, restriction: RuleRestriction| match l_view {
                    Agent::Agent(ag) => collect_tests(parameters, handler, error, id, &ag, backward, restriction),
                    _ => Ok((error, restriction)),
                },
                &mut |parameters, error, _id, _r_diff: ProperAgent<SiteMap<Port<Interval<CState>>>>, restriction| {
                    Ok(warn(parameters, error, (FILE, 591), "", Exn::Exit, restriction))
                },
                &mut |parameters, error, id, l_view: Agent, r_diff, restriction| match l_view {
                    Agent::Agent(agl) => {
                        let (error, restriction) =
                            collect_tests(parameters, handler, error, id, &agl, backward, restriction)?;
                        collect_updates(parameters, handler, error, id, &agl, &r_diff, backward, restriction)
                    }
                    _ => Ok((error, restriction)),
                },
                &c_rule.rule_lhs.views,
                &c_rule.diff_direct,
                restriction,
            )?;
            let mut acc = (error, restriction);
            for (site_address, action) in &c_rule.actions.translate_counters {
                let (error, restriction) = acc;
                let agent_id = site_address.agent_index;
                let agent_type = site_address.agent_type;
                let site = site_address.site;
                let (error, agent_restriction) = get_agent_restriction(parameters, error, agent_id, &restriction)?;
                let precondition = action.precondition;
                let translate = action.increment;
                let (error, test) = match (precondition.min, precondition.max) {
                    (None, None) => (error, None),
                    (Some(a), None) => (error, Some((ComparisonOp::Gteq, a))),
                    (None, Some(a)) => (error, Some((ComparisonOp::Lteq, a))),
                    (Some(a), Some(b)) if a == b => (error, Some((ComparisonOp::Eq, a))),
                    (Some(_), Some(_)) => warn(parameters, error, (FILE, 640), "", Exn::Exit, None),
                };
                let (error, agent_restriction) = match test {
                    None => (error, agent_restriction),
                    Some((cmp, threshold)) => add_counter_test(
                        parameters,
                        error,
                        backward,
                        agent_type,
                        site,
                        agent_restriction,
                        (Trans::Counter(site), cmp, threshold),
                    )?,
                };
                let (error, agent_restriction) = if translate == 0 {
                    (error, agent_restriction)
                } else {
                    let action = (Trans::Counter(site), translate);
                    fold_counter_dep(
                        parameters,
                        error,
                        backward,
                        &mut |parameters, error, _agent_type, counter, _site, agent_restriction| {
                            add_invertible_action_in_agent_description(parameters, error, action, counter, agent_restriction)
                        },
                        agent_type,
                        site,
                        agent_restriction,
                    )?
                };
                acc = NearlyInfImperatif::set(parameters, error, agent_id, agent_restriction, restriction)?;
            }
            let (error, restriction) = acc;
            QuickNearlyInfImperatif::set(parameters, error, rule_id, restriction, rule_restrictions)
        },
        &compil.rules,
        rule_restrictions,
    )
}

pub fn convert_view(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
    packs: &Packs,
    agent_type: CAgentName,
    ag: Option<Agent>,
) -> R<(Errors, Vec<((CAgentName, CSiteName), Vec<(Trans, i64)>)>)> {
    let ag_r = match ag {
        Some(Agent::Agent(ag_r)) => ag_r,
        _ => return Ok(warn(parameters, error, (FILE, 687), "", Exn::Exit, Vec::new())),
    };
    let (error, agent_packs) = match NearlyInfImperatif::unsafe_get(parameters, error, agent_type, packs)? {
        (error, None) => return Ok((error, Vec::new())),
        (error, Some(a)) => (error, a),
    };
    let interface_r = &ag_r.agent_interface;
    NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, counter, site_set: SiteSet, list: Vec<((CAgentName, CSiteName), Vec<(Trans, i64)>)>| {
            let mut acc = (error, Vec::new());
            for site in set::elements(&site_set) {
                let (error, interface) = acc;
                let (error, is_counter) = handler::is_counter(parameters, error, handler, agent_type, site);
                let (error, state) = match map::find_option_without_logs(parameters, error, &site, interface_r) {
                    (error, None) => {
                        if is_counter {
                            match map::find_option_without_logs(parameters, error, &(agent_type, site), &compil.counter_default) {
                                (error, None | Some(None)) => (error, 0),
                                (error, Some(Some(a))) => (error, a),
                            }
                        } else {
                            (error, 0)
                        }
                    }
                    (error, Some(port)) => match (port.site_state.min, port.site_state.max) {
                        (Some(a), Some(b)) if a == b => (error, a),
                        _ => warn(parameters, error, (FILE, 729), "", Exn::Exit, 0),
                    },
                };
                acc = if is_counter {
                    let mut interface = interface;
                    interface.insert(0, (Trans::Counter(site), state));
                    (error, interface)
                } else {
                    let (error, last_state) = handler::last_state_of_site(parameters, error, handler, agent_type, site);
                    let mut interface = interface;
                    interface.insert(0, (Trans::Site(site), state));
                    let mut k = 0;
                    while k <= last_state {
                        let pred = Trans::Bool(site, k);
                        interface.insert(0, (pred, if k == state { 1 } else { 0 }));
                        k += 1;
                    }
                    (error, interface)
                };
            }
            let (error, interface) = acc;
            let mut list = list;
            list.insert(0, ((agent_type, counter), interface));
            Ok((error, list))
        },
        &agent_packs,
        Vec::new(),
    )
}

fn compute_rule_creation(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    packs: &Packs,
    compil: &Compil,
) -> R<(Errors, QuickNearlyInf<Creation>)> {
    let (error, creation) = QuickNearlyInfImperatif::create(parameters, error, 0)?;
    NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, rule_id, rule: EnrichedRule, rule_creations: QuickNearlyInf<Creation>| {
            let (error, creation) = match QuickNearlyInfImperatif::unsafe_get(parameters, error, rule_id, &rule_creations)? {
                (error, None) => AgentSiteQuick::create(parameters, error, (0, 0))?,
                (error, Some(a)) => (error, a),
            };
            let mut acc = (error, creation);
            for (ag_id, agent_type) in &rule.e_rule_c_rule.actions.creation {
                let (error, creation) = acc;
                let (error, ag_r) =
                    QuickNearlyInfImperatif::get(parameters, error, *ag_id, &rule.e_rule_c_rule.rule_rhs.views)?;
                let (error, list) = convert_view(parameters, error, handler, compil, packs, *agent_type, ag_r)?;
                let mut acc2 = (error, creation);
                for ((agent_type, counter), interface) in list {
                    let (error, creation) = acc2;
                    let (error, old) = AgentSiteQuick::unsafe_get(parameters, error, (agent_type, counter), &creation)?;
                    let mut l = vec![interface];
                    l.extend(old.unwrap_or_default());
                    acc2 = AgentSiteQuick::set(parameters, error, (agent_type, counter), l, creation)?;
                }
                acc = acc2;
            }
            let (error, creation) = acc;
            QuickNearlyInfImperatif::set(parameters, error, rule_id, creation, rule_creations)
        },
        &compil.rules,
        creation,
    )
}

/// `compute_static`
pub fn compute_static(parameters: &Parameters, error: Errors, handler: &KappaHandler, compil: &Compil) -> (Errors, Static) {
    let (error, (counter_set, packs, backward)) = ok(compute_packs(parameters, error, handler, compil));
    let (error, rule_restrictions) = ok(compute_rule_restrictions(parameters, error, handler, &backward, compil));
    let (error, rule_creation) = ok(compute_rule_creation(parameters, error, handler, &packs, compil));
    (
        error,
        Static { counters: counter_set, packs, backward_pointers: backward, rule_restrictions, rule_creation },
    )
}
