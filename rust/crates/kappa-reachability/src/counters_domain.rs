//! Port of core/KaSa_rep/reachability_analysis/counters_domain.ml: the
//! abstract domain of the counters, a functor over the numerical domain
//! (`Mat_inter.Mat_inter`), here generic over [`MatInter`]. Instances:
//! [`initialize_affine_equalities_and_intervalles`] (Mat_int, `mi`),
//! [`initialize_octagons`] (Octo), [`initialize_non_relational`] (Non_rel)
//! and [`initialize_abstract_multisets`] (Mat_int again, as upstream).

use crate::analyzer_domain_sig::{
    dummy_dead_rules, dummy_side_effects, DeadRulesFn, Domain, SideEffectSource, SideEffectTarget, SideEffectsFn,
};
use crate::analyzer_headers::{self as ah, GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_static::{self, SiteToRulesTmp};
use crate::communication::{self, Event, Precondition};
use crate::counters_domain_static::{compute_static, convert_view};
use crate::usual_domains::MaybeBool;
use kappa_kasa::frontend::cckappa_sig::{Agent, EnrichedRule, Mixture};
use kappa_kasa::frontend::ckappa_sig::{
    AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif as AgentSiteQuick, CAgentName, CRuleId, CSiteName,
    AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif as AgentSiteNI, SiteType, DUMMY_AGENT_NAME,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_kasa::public_data::Lemma;
use kappa_kasa::remanent_state::{self as rs, State};
use kappa_kasa::site_graphs::site_graphs as sg;
use kappa_logging::loggers::{fprintf, print_newline, Logger};
use kappa_numerical::counters_domain_type::{AgentSiteQuickStorage, ComparisonOp, Static};
use kappa_numerical::fraction::{self, FFraction, Fraction};
use kappa_numerical::mat_inter::{MatInt, MatInter};
use kappa_numerical::non_rel::NonRel;
use kappa_numerical::occu1::Trans;
use kappa_numerical::octo::Octo;
use kappa_params::exception::{catch, check_point, raise, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    get_dump_reachability_analysis_diff, get_dump_reachability_analysis_result, get_logger, get_prefix, get_symbols,
    update_prefix,
};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::set;
use ocaml_compat::format::Arg;
use std::marker::PhantomData;

const FILE: &str = "core/KaSa_rep/reachability_analysis/counters_domain.ml";
const LOCAL_TRACE: bool = false;

/// `Counters_domain.Functor (MI)`: its static information and `store_value`
pub struct CountersDomain<M: MatInter> {
    pub local_static: Static,
    pub store_value: AgentSiteQuickStorage<M::Prod>,
    _m: PhantomData<M>,
}

type Assignement = Vec<(Trans, i64)>;

fn get_rule(parameter: &Parameters, error: Errors, static_: &GlobalStatic, r_id: CRuleId) -> (Errors, Option<EnrichedRule>) {
    ok(NearlyInfImperatif::get(parameter, error, r_id, &ah::get_cc_code(static_).rules))
}

/// the `dump_title` closures (they print with the parameters they capture)
fn dump_title(parameters: &Parameters) {
    if LOCAL_TRACE || get_dump_reachability_analysis_diff(parameters) {
        fprintf(get_logger(parameters), "%sUpdate information about counters", &mut [Arg::s(get_prefix(parameters))]);
        print_newline(get_logger(parameters));
        print_newline(get_logger(parameters));
    }
}

fn agent_type_of(parameters: &Parameters, error: Errors, agent: Option<Agent>, line: i64) -> (Errors, CAgentName) {
    match agent {
        Some(Agent::Agent(ag)) => (error, ag.agent_name),
        _ => warn(parameters, error, (FILE, line), "", Exn::Exit, DUMMY_AGENT_NAME),
    }
}

/// `prod_of_assignement`
fn prod_of_assignement<M: MatInter>(parameters: &Parameters, error: Errors, assignement: &[(Trans, i64)]) -> (Errors, M::Prod) {
    let list: Vec<Trans> = assignement.iter().rev().map(|(v, _)| *v).collect();
    let (mut error, mut prod) = M::compt_of_var_list(parameters, error, &list);
    for (v, delta) in assignement {
        let (e, p) = M::push(parameters, error, &prod, *v, Fraction { num: ocaml_compat::int63::sub(*delta, 1), den: 1 });
        error = e;
        prod = p;
    }
    (error, prod)
}

/// `abstract_away`
fn abstract_away<M: MatInter>(parameters: &Parameters, error: Errors, x: &M::Prod, list: &[(Trans, i64)]) -> (Errors, M::Prod) {
    let l: Vec<Trans> = list.iter().map(|(v, _)| *v).collect();
    M::abstract_away(parameters, error, x, &l)
}

/// `set`
fn set_<M: MatInter>(parameters: &Parameters, error: Errors, x: M::Prod, list: &[(Trans, i64)]) -> (Errors, M::Prod) {
    let (error, prod) = prod_of_assignement::<M>(parameters, error, list);
    match M::merge(parameters, error, &x, &prod) {
        (error, None) => warn(parameters, error, (FILE, 605), "", Exn::Exit, x),
        (error, Some(a)) => (error, a),
    }
}

/// `translate`
fn translate<M: MatInter>(parameters: &Parameters, error: Errors, x: M::Prod, list: &[(Trans, i64)]) -> (Errors, M::Prod) {
    let mut acc = (error, x);
    for (v, delta) in list {
        let (error, x) = acc;
        acc = match catch(|| M::push(parameters, error.clone(), &x, *v, Fraction { num: *delta, den: 1 })) {
            Ok(r) => r,
            Err(Exn::NotFound) => warn(parameters, error, (FILE, 614), "", Exn::Exit, x),
            Err(e) => raise(e),
        };
    }
    acc
}

impl<M: MatInter + 'static> CountersDomain<M> {
    /// `update_event_list`
    fn update_event_list(
        &self,
        parameters: &Parameters,
        error: Errors,
        agent_type: CAgentName,
        counter: CSiteName,
        event_list: Vec<Event>,
    ) -> (Errors, Vec<Event>) {
        match ok(NearlyInfImperatif::get(parameters, error, agent_type, &self.local_static.packs)) {
            (error, None) => warn(parameters, error, (FILE, 255), "", Exn::Exit, event_list),
            (error, Some(a)) => match ok(NearlyInfImperatif::get(parameters, error, counter, &a)) {
                (error, None) => warn(parameters, error, (FILE, 261), "", Exn::Exit, event_list),
                (error, Some(a)) => {
                    let mut event_list = event_list;
                    for site in set::elements(&a) {
                        event_list.insert(0, Event::ModifiedSites((agent_type, site)));
                    }
                    (error, event_list)
                }
            },
        }
    }

    fn dump_agent_counter(
        &self,
        static_: &GlobalStatic,
        error: Errors,
        title: &dyn Fn(),
        agent_type: CAgentName,
        counter: CSiteName,
        prod: &M::Prod,
        line: i64,
    ) -> Errors {
        let parameters = ah::get_parameter(static_);
        if !get_dump_reachability_analysis_diff(parameters) {
            return error;
        }
        let kappa_handler = ah::get_kappa_handler(static_);
        let parameters = &update_prefix(parameters, "\t\t");
        title();
        let (error, agent_string) = handler::translate_agent(parameters, error, kappa_handler, agent_type);
        let (error, counter_string) = match handler::translate_site(parameters, error, kappa_handler, agent_type, counter) {
            (error, SiteType::Counter(x)) => (error, x),
            (error, SiteType::Internal(x) | SiteType::Binding(x)) => warn(parameters, error, (FILE, line), "", Exn::Exit, x),
        };
        fprintf(
            get_logger(parameters),
            "%s Agent: %s ; Counter: %s",
            &mut [Arg::s(get_prefix(parameters)), Arg::s(&agent_string), Arg::s(&counter_string)],
        );
        print_newline(get_logger(parameters));
        M::affiche_mat(parameters, error, prod)
    }

    /// `new_prod_gen bin` (`bin` = `union_incr` when `widen` is false)
    #[allow(clippy::too_many_arguments)]
    fn new_prod_gen(
        &mut self,
        widen: bool,
        static_: &GlobalStatic,
        error: Errors,
        title: &dyn Fn(),
        agent_type: CAgentName,
        counter: CSiteName,
        prod: M::Prod,
        event_list: Vec<Event>,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let store_value = self.store_value.clone();
        let ((error, store_value), event_list) =
            match ok(AgentSiteQuick::unsafe_get(parameters, error, (agent_type, counter), &store_value)) {
                (error, None) => {
                    let (error, completed_event_list) =
                        self.update_event_list(parameters, error, agent_type, counter, event_list);
                    let error = self.dump_agent_counter(static_, error, title, agent_type, counter, &prod, 304);
                    (
                        ok(AgentSiteQuick::set(parameters, error, (agent_type, counter), prod, store_value)),
                        completed_event_list,
                    )
                }
                (error, Some(old_prod)) => {
                    let (error, old) = M::copy(parameters, error, &old_prod);
                    let (error, (new_prod, var_list)) = if widen {
                        M::widen(parameters, error, &old, &prod)
                    } else {
                        M::union_incr(parameters, error, &old, &prod)
                    };
                    if !var_list {
                        ((error, store_value), event_list)
                    } else {
                        let error = self.dump_agent_counter(static_, error, title, agent_type, counter, &new_prod, 352);
                        let (error, completed_event_list) =
                            self.update_event_list(parameters, error, agent_type, counter, event_list);
                        (
                            ok(AgentSiteQuick::set(parameters, error, (agent_type, counter), new_prod, store_value)),
                            completed_event_list,
                        )
                    }
                }
            };
        self.store_value = store_value;
        (error, event_list)
    }

    /// `get_interval`
    fn get_interval(
        &self,
        parameters: &Parameters,
        error: Errors,
        agent_type: CAgentName,
        site: CSiteName,
    ) -> (Errors, Option<(FFraction, FFraction)>) {
        let (error, back_site_opt) =
            ok(AgentSiteNI::get(parameters, error, (agent_type, site), &self.local_static.backward_pointers));
        let (error, back_site) = match back_site_opt {
            None => warn(parameters, error, (FILE, 887), "", Exn::Exit, set::empty()),
            Some(s) => (error, s),
        };
        let mut acc = (error, None);
        for counter in set::elements(&back_site) {
            let (error, intervalle_opt) = acc;
            let (error, mi_opt) = ok(AgentSiteQuick::get(parameters, error, (agent_type, counter), &self.store_value));
            acc = match mi_opt {
                Some(new_mi) => {
                    let (error, interv) = M::interval_of_pro(parameters, error, &new_mi, Trans::Counter(site));
                    match (intervalle_opt, interv) {
                        (None, _) => (error, interv),
                        (_, None) => (error, intervalle_opt),
                        (Some((a, b)), Some((c, d))) => (error, Some((fraction::ffmax(a, c), fraction::ffmin(b, d)))),
                    }
                }
                None => warn(parameters, error, (FILE, 908), "", Exn::Exit, intervalle_opt),
            };
        }
        acc
    }
}

/// `initialize`
pub fn initialize<M: MatInter + 'static>(
    static_: &GlobalStatic,
    _dynamic: &mut GlobalDynamic,
    error: Errors,
) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    let parameters = ah::get_parameter(static_);
    let (error, local_static) =
        compute_static(parameters, error, ah::get_kappa_handler(static_), ah::get_cc_code(static_));
    let (error, store_value) = ok(AgentSiteQuick::create(parameters, error, (0, 0)));
    (error, Box::new(CountersDomain::<M> { local_static, store_value, _m: PhantomData }), Vec::new())
}

/// `Domain_affine_equalities_and_intervalles` (`Functor (Mat_inter.Mat_int)`)
pub fn initialize_affine_equalities_and_intervalles(
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    error: Errors,
) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    initialize::<MatInt>(static_, dynamic, error)
}

/// `Domain_octagons` (`Functor (Octo.Octo)`)
pub fn initialize_octagons(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    initialize::<Octo>(static_, dynamic, error)
}

/// `Domain_non_relational` (`Functor (Non_rel.Non_rel)`)
pub fn initialize_non_relational(
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    error: Errors,
) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    initialize::<NonRel>(static_, dynamic, error)
}

/// `Domain_abstract_multisets` (`Functor (Mat_inter.Mat_int)`, "to do" upstream)
pub fn initialize_abstract_multisets(
    static_: &GlobalStatic,
    dynamic: &mut GlobalDynamic,
    error: Errors,
) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    initialize::<MatInt>(static_, dynamic, error)
}

fn print_interval_line(parameters: &Parameters, agent_string: &str, site_string: &str, open: &str, lo: &str, hi: &str, close: &str) {
    let sy = get_symbols(parameters);
    fprintf(
        get_logger(parameters),
        "%s%s%s => %s%s%s%s%s%s%s%s%s%s%s",
        &mut [
            Arg::s(agent_string),
            Arg::s(sy.agent_open),
            Arg::s(sy.agent_close),
            Arg::s(agent_string),
            Arg::s(sy.agent_open),
            Arg::s(site_string),
            Arg::s(sy.open_counter_state),
            Arg::s(open),
            Arg::s(lo),
            Arg::s(sy.int_interval_separator),
            Arg::s(hi),
            Arg::s(close),
            Arg::s(sy.close_counter_state),
            Arg::s(sy.agent_close),
        ],
    );
    print_newline(get_logger(parameters));
}

impl<M: MatInter + 'static> Domain for CountersDomain<M> {
    fn complete_wake_up_relation(&self, static_: &GlobalStatic, error: Errors, wake_up: SiteToRulesTmp) -> (Errors, SiteToRulesTmp) {
        let parameters = ah::get_parameter(static_);
        let packs = &self.local_static.packs;
        ok(QuickNearlyInfImperatif::fold(
            parameters,
            error,
            &mut |parameters, error, rule_id, agent_map: crate::counters_domain_static::RuleRestriction, wake_up| {
                let (error, rule) = get_rule(parameters, error, static_, rule_id);
                match rule {
                    None => {
                        let (error, ()) = warn(parameters, error, (FILE, 199), "", Exn::Exit, ());
                        Ok((error, wake_up))
                    }
                    Some(rule) => {
                        let lhs = &rule.e_rule_c_rule.rule_lhs.views;
                        NearlyInfImperatif::fold(
                            parameters,
                            error,
                            &mut |parameters, error, agent_id, counter_map: crate::counters_domain_static::AgentRestriction, wake_up| {
                                let (error, agent) = QuickNearlyInfImperatif::get(parameters, error, agent_id, lhs)?;
                                let (error, agent_type) = agent_type_of(parameters, error, agent, 221);
                                match NearlyInfImperatif::unsafe_get(parameters, error, agent_type, packs)? {
                                    (error, None) => Ok((error, wake_up)),
                                    (error, Some(pack_map)) => QuickNearlyInfImperatif::fold(
                                        parameters,
                                        error,
                                        &mut |parameters, error, counter, _, wake_up| {
                                            match NearlyInfImperatif::get(parameters, error, counter, &pack_map)? {
                                                (error, None) => Ok((error, wake_up)),
                                                (error, Some(site_set)) => {
                                                    let mut acc = (error, wake_up);
                                                    for site in set::elements(&site_set) {
                                                        acc = common_static::add_dependency_site_rule(
                                                            parameters, acc.0, agent_type, site, rule_id, acc.1,
                                                        );
                                                    }
                                                    Ok(acc)
                                                }
                                            }
                                        },
                                        &counter_map,
                                        wake_up,
                                    ),
                                }
                            },
                            &agent_map,
                            wake_up,
                        )
                    }
                }
            },
            &self.local_static.rule_restrictions,
            wake_up,
        ))
    }

    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        species: &InitialState,
    ) -> (Errors, Vec<Event>) {
        let parameters = ah::get_parameter(static_);
        let compil = ah::get_cc_code(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let title = || dump_title(parameters);
        let views = species.e_init_c_mixture.views.clone();
        let (error, list) = ok(QuickNearlyInfImperatif::fold(
            parameters,
            error,
            &mut |_, error, ag_id, ag: Agent, acc: Vec<(i64, Agent)>| {
                let mut acc = acc;
                acc.push((ag_id, ag));
                Ok((error, acc))
            },
            &views,
            Vec::new(),
        ));
        let mut acc = (error, Vec::new());
        for (_, ag) in list {
            let (error, event_list) = acc;
            acc = match ag {
                Agent::Ghost | Agent::UnknownAgent(..) | Agent::DeadAgent(..) => {
                    warn(parameters, error, (FILE, 437), "", Exn::Exit, event_list)
                }
                Agent::Agent(ag) => {
                    let agent_type = ag.agent_name;
                    let (error, assignements) = ok(convert_view(
                        parameters,
                        error,
                        kappa_handler,
                        compil,
                        &self.local_static.packs,
                        agent_type,
                        Some(Agent::Agent(ag)),
                    ));
                    let mut acc = (error, event_list);
                    for ((agent_type, counter), assignement) in assignements {
                        let (error, event_list) = acc;
                        let (error, prod) = prod_of_assignement::<M>(parameters, error, &assignement);
                        acc = self.new_prod_gen(false, static_, error, &title, agent_type, counter, prod, event_list);
                    }
                    acc
                }
            };
        }
        acc
    }

    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = ah::get_parameter(static_);
        let (error, rule) = get_rule(parameters, error, static_, rule_id);
        let rule = match rule {
            None => {
                let (error, ()) = warn(parameters, error, (FILE, 477), "", Exn::Exit, ());
                return (error, None);
            }
            Some(rule) => rule,
        };
        let parameters = &update_prefix(parameters, "\t\t");
        let lhs = &rule.e_rule_c_rule.rule_lhs.views;
        let map = match ok(QuickNearlyInfImperatif::unsafe_get(parameters, error, rule_id, &self.local_static.rule_restrictions)) {
            (error, None) => return (error, None),
            (error, Some(map)) => (error, map),
        };
        let (error, map) = map;
        let store_value = &self.store_value;
        let (error, bool) = ok(NearlyInfImperatif::for_all(
            parameters,
            error,
            &mut |parameters, error, agent_id, pack_map: crate::counters_domain_static::AgentRestriction| {
                let (error, agent) = QuickNearlyInfImperatif::get(parameters, error, agent_id, lhs)?;
                let (error, agent_type) = agent_type_of(parameters, error, agent, 526);
                QuickNearlyInfImperatif::for_all(
                    parameters,
                    error,
                    &mut |parameters, error, counter, restriction: kappa_numerical::counters_domain_type::Restriction| {
                        match AgentSiteQuick::get(parameters, error, (agent_type, counter), store_value)? {
                            (error, None) => Ok(warn(parameters, error, (FILE, 538), "", Exn::Exit, true)),
                            (error, Some(x)) => {
                                let (error, x2) = M::copy(parameters, error, &x);
                                let (error, x_opt) = M::guard(parameters, error, &x2, &restriction.tests);
                                match x_opt {
                                    None => {
                                        if LOCAL_TRACE || get_dump_reachability_analysis_diff(parameters) {
                                            dump_title(parameters);
                                            fprintf(
                                                get_logger(parameters),
                                                "%sBot detected",
                                                &mut [Arg::s(get_prefix(parameters))],
                                            );
                                            let error = M::affiche_mat(parameters, error, &x2);
                                            Ok((error, false))
                                        } else {
                                            Ok((error, false))
                                        }
                                    }
                                    Some(_) => Ok((error, true)),
                                }
                            }
                        }
                    },
                    &pack_map,
                )
            },
            &map,
        ));
        if bool {
            (error, Some(precondition))
        } else {
            (error, None)
        }
    }

    fn apply_rule(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let parameters = ah::get_parameter(static_);
        let event_list = Vec::new();
        let (error, rule) = get_rule(parameters, error, static_, rule_id);
        let first_application = matches!(
            communication::is_the_rule_applied_for_the_first_time(&precondition),
            MaybeBool::SureValue(true)
        );
        let rule = match rule {
            None => {
                let (error, ()) = warn(parameters, error, (FILE, 630), "", Exn::Exit, ());
                return (error, (precondition, event_list));
            }
            Some(rule) => rule,
        };
        let parameters = &update_prefix(parameters, "\t\t");
        let title = || dump_title(parameters);
        let lhs = &rule.e_rule_c_rule.rule_lhs.views;
        // regular updates
        let (error, event_list) =
            match ok(QuickNearlyInfImperatif::unsafe_get(parameters, error, rule_id, &self.local_static.rule_restrictions)) {
                (error, None) => (error, event_list),
                (error, Some(map)) => {
                    // the fold callbacks mutate `self`: collect the pack maps first
                    // (the storage is not changed by the callbacks)
                    let (error, agents) = ok(NearlyInfImperatif::fold(
                        parameters,
                        error,
                        &mut |_, error, agent_id, pack_map: crate::counters_domain_static::AgentRestriction, mut acc: Vec<_>| {
                            acc.push((agent_id, pack_map));
                            Ok((error, acc))
                        },
                        &map,
                        Vec::new(),
                    ));
                    let mut acc = (error, event_list);
                    for (agent_id, pack_map) in agents {
                        let (error, event_list) = acc;
                        let (error, agent) = ok(QuickNearlyInfImperatif::get(parameters, error, agent_id, lhs));
                        let (error, agent_type) = agent_type_of(parameters, error, agent, 680);
                        let (error, restrictions) = ok(QuickNearlyInfImperatif::fold(
                            parameters,
                            error,
                            &mut |_, error, counter, r: kappa_numerical::counters_domain_type::Restriction, mut acc: Vec<_>| {
                                acc.push((counter, r));
                                Ok((error, acc))
                            },
                            &pack_map,
                            Vec::new(),
                        ));
                        let mut acc2 = (error, event_list);
                        for (counter, restriction) in restrictions {
                            let (error, event_list) = acc2;
                            let (error, x) =
                                match ok(AgentSiteQuick::get(parameters, error, (agent_type, counter), &self.store_value)) {
                                    (error, None) => {
                                        let d = M::create(parameters, 0);
                                        warn(parameters, error, (FILE, 696), "", Exn::Exit, d)
                                    }
                                    (error, Some(x)) => (error, x),
                                };
                            let (error, x2) = M::copy(parameters, error, &x);
                            let (error, x_opt) = M::guard(parameters, error, &x2, &restriction.tests);
                            let (error, x) = match x_opt {
                                None => warn(parameters, error, (FILE, 708), "", Exn::Exit, x2),
                                Some(x) => (error, x),
                            };
                            let (error, x) =
                                abstract_away::<M>(parameters, error, &x, &restriction.non_invertible_assignments);
                            let (error, x) = set_::<M>(parameters, error, x, &restriction.non_invertible_assignments);
                            let (error, x) = translate::<M>(parameters, error, x, &restriction.invertible_assignments);
                            acc2 = self.new_prod_gen(
                                !first_application,
                                static_,
                                error,
                                &title,
                                agent_type,
                                counter,
                                x,
                                event_list,
                            );
                        }
                        acc = acc2;
                    }
                    acc
                }
            };
        // creation
        let (error, event_list) = if first_application {
            match ok(QuickNearlyInfImperatif::unsafe_get(parameters, error, rule_id, &self.local_static.rule_creation)) {
                (error, None) => (error, event_list),
                (error, Some(map)) => {
                    let (error, creations) = ok(AgentSiteQuick::fold(
                        parameters,
                        error,
                        &mut |_, error, key, l: Vec<Assignement>, mut acc: Vec<_>| {
                            acc.push((key, l));
                            Ok((error, acc))
                        },
                        &map,
                        Vec::new(),
                    ));
                    let mut acc = (error, event_list);
                    for ((agent_type, counter), assignement_list) in creations {
                        for assignement in assignement_list {
                            let (error, event_list) = acc;
                            let (error, prod) = prod_of_assignement::<M>(parameters, error, &assignement);
                            acc = self.new_prod_gen(false, static_, error, &title, agent_type, counter, prod, event_list);
                        }
                    }
                    acc
                }
            }
        } else {
            (error, event_list)
        };
        (error, (precondition, event_list))
    }

    fn apply_one_side_effect(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        _rule_id: CRuleId,
        side_effect: (SideEffectSource, SideEffectTarget),
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let (_, (agent, site, state)) = side_effect;
        let parameters = ah::get_parameter(static_);
        let title = || dump_title(parameters);
        let event_list = Vec::new();
        let (error, event_list) =
            match ok(AgentSiteNI::unsafe_get(parameters, error, (agent, site), &self.local_static.backward_pointers)) {
                (error, None) => (error, event_list),
                (error, Some(s)) => {
                    let mut acc = (error, event_list);
                    for counter in set::elements(&s) {
                        let (error, event_list) = acc;
                        let guard = [(Trans::Bool(site, state), ComparisonOp::Eq, 1)];
                        let update = [(Trans::Bool(site, state), -1), (Trans::Bool(site, 0), 1)];
                        let (error, x) = match ok(AgentSiteQuick::get(parameters, error, (agent, counter), &self.store_value)) {
                            (error, None) => {
                                let d = M::create(parameters, 0);
                                warn(parameters, error, (FILE, 825), "", Exn::Exit, d)
                            }
                            (error, Some(x)) => (error, x),
                        };
                        let (error, x2) = M::copy(parameters, error, &x);
                        let (error, x_opt) = M::guard(parameters, error, &x2, &guard);
                        let (error, x) = match x_opt {
                            None => warn(parameters, error, (FILE, 833), "", Exn::Exit, x2),
                            Some(x) => (error, x),
                        };
                        let (error, x) = translate::<M>(parameters, error, x, &update);
                        acc = self.new_prod_gen(false, static_, error, &title, agent, counter, x, event_list);
                    }
                    acc
                }
            };
        (error, (precondition, event_list))
    }

    fn apply_event_list(
        &mut self,
        _static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        _event_list: &[Event],
    ) -> (Errors, Vec<Event>) {
        (error, Vec::new())
    }

    fn stabilize(&mut self, static_: &GlobalStatic, _dynamic: &mut GlobalDynamic, error: Errors) -> Errors {
        let parameters = ah::get_parameter(static_);
        let store_value = self.store_value.clone();
        let (error, store_value) = ok(AgentSiteQuick::fold(
            parameters,
            error,
            &mut |parameters, error, k, prod: M::Prod, store| {
                let (error, prod_opt) = M::solve_all(parameters, error, &prod);
                match prod_opt {
                    None => AgentSiteQuick::free(parameters, error, k, store),
                    Some(a) => AgentSiteQuick::set(parameters, error, k, a, store),
                }
            },
            &store_value,
            store_value.clone(),
        ));
        self.store_value = store_value;
        error
    }

    fn export(&mut self, static_: &GlobalStatic, _dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        let domain_name = "Counters";
        let (error, internal_constraints_list) = match rs::get_internal_constraints_list(&kasa_state) {
            None => warn(parameters, error, (FILE, 1058), "", Exn::Exit, Vec::new()),
            Some(l) => (error, l.clone()),
        };
        let mut acc = (error, Vec::new());
        for (agent_type, site) in set::elements(&self.local_static.counters) {
            let (error, mut current_list) = acc;
            let (error, intervalle_opt) = self.get_interval(parameters, error, agent_type, site);
            acc = match intervalle_opt {
                None
                | Some((FFraction::Infinity, _))
                | Some((_, FFraction::Minfinity))
                | Some((FFraction::Unknown, _))
                | Some((_, FFraction::Unknown)) => warn(parameters, error, (FILE, 1074), "", Exn::Exit, current_list),
                Some((FFraction::Minfinity, FFraction::Infinity)) => (error, current_list),
                Some((inf, sup)) => {
                    let t = sg::empty();
                    let (error2, agent_id, t) = sg::add_agent(parameters, error.clone(), kappa_handler, agent_type, &t);
                    let error = check_point(parameters, error, error2, (FILE, 1087), "", Exn::Exit);
                    let (error, inf) = match inf {
                        FFraction::Minfinity => (error, None),
                        FFraction::Infinity | FFraction::Unknown => warn(parameters, error, (FILE, 1093), "", Exn::Exit, None),
                        FFraction::Frac(_) => (error, Some(fraction::floor_int(inf))),
                    };
                    let (error, sup) = match sup {
                        FFraction::Infinity => (error, None),
                        FFraction::Minfinity | FFraction::Unknown => warn(parameters, error, (FILE, 1100), "", Exn::Exit, None),
                        FFraction::Frac(_) => (error, Some(fraction::cell_int(sup))),
                    };
                    let (error2, t2) =
                        sg::add_counter_range(parameters, error.clone(), kappa_handler, agent_id, site, inf, sup, &t);
                    let error = check_point(parameters, error, error2, (FILE, 1109), "", Exn::Exit);
                    current_list.insert(0, Lemma { hyp: t, refinement: vec![(t2, None)] });
                    (error, current_list)
                }
            };
        }
        let (error, mut current_list) = acc;
        current_list.reverse();
        let mut pair_list = internal_constraints_list;
        pair_list.insert(0, (domain_name.to_string(), current_list));
        (error, rs::set_internal_constraints_list(pair_list, kasa_state))
    }

    fn print(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        _dead_rules: Option<&DeadRulesFn>,
        log: &Logger,
    ) -> Errors {
        let parameters = ah::get_parameter(static_);
        let kappa_handler = ah::get_kappa_handler(static_);
        if !get_dump_reachability_analysis_result(parameters) {
            return error;
        }
        fprintf(log, "------------------------------------------------------------\n", &mut []);
        fprintf(log, "* Properties of counters\n", &mut []);
        fprintf(log, "------------------------------------------------------------\n", &mut []);
        let sy = get_symbols(parameters);
        let mut error = error;
        for (agent_type, site) in set::elements(&self.local_static.counters) {
            let (e, intervalle_opt) = self.get_interval(parameters, error, agent_type, site);
            let (e, agent_string) = handler::translate_agent(parameters, e, kappa_handler, agent_type);
            let (e, site_string) = handler::translate_site(parameters, e, kappa_handler, agent_type, site);
            let (e, site_string) = match site_string {
                SiteType::Counter(x) => (e, x),
                SiteType::Internal(_) | SiteType::Binding(_) => warn(parameters, e, (FILE, 947), "", Exn::Exit, String::new()),
            };
            error = match intervalle_opt {
                None | Some((FFraction::Minfinity, FFraction::Infinity)) => e,
                Some((FFraction::Minfinity, FFraction::Frac(f))) => {
                    print_interval_line(
                        parameters,
                        &agent_string,
                        &site_string,
                        sy.open_int_interval_infinity,
                        sy.minus_infinity,
                        &fraction::string_of(f),
                        sy.close_int_interval_inclusive,
                    );
                    e
                }
                Some((FFraction::Frac(f), FFraction::Infinity)) => {
                    print_interval_line(
                        parameters,
                        &agent_string,
                        &site_string,
                        sy.open_int_interval_inclusive,
                        &fraction::string_of(f),
                        sy.plus_infinity,
                        sy.close_int_interval_infinity,
                    );
                    e
                }
                Some((FFraction::Frac(f1), FFraction::Frac(f2))) => {
                    print_interval_line(
                        parameters,
                        &agent_string,
                        &site_string,
                        sy.open_int_interval_inclusive,
                        &fraction::string_of(f1),
                        &fraction::string_of(f2),
                        sy.close_int_interval_inclusive,
                    );
                    e
                }
                Some(_) => warn(parameters, e, (FILE, 1032), "", Exn::Exit, ()).0,
            };
        }
        error
    }

    fn maybe_reachable(
        &mut self,
        _static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        _flag: PatternMatchingFlag,
        _pattern: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        (error, Some(precondition))
    }

    fn get_dead_rules(&self, _static_: &GlobalStatic, _dynamic: &GlobalDynamic) -> DeadRulesFn {
        dummy_dead_rules()
    }

    fn get_side_effects(&self, _static_: &GlobalStatic, _dynamic: &GlobalDynamic) -> SideEffectsFn {
        dummy_side_effects()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
